#pragma once
#include <windows.h>
#include <cmath>
#include <algorithm>
#include <cstdint>
#include <cstring>

// Optional level-only telemetry. Audio thread touches only private fixed-size
// atomics, never the mapping, registry, mutex, timer, or a file. The control
// timer merges stream maxima under a nonblocking cross-process mutex.
class DgxMeters {
    static constexpr unsigned Slots = 25;
    SRWLOCK lock_ = SRWLOCK_INIT;
    volatile LONG enabled_ = 0;
    volatile LONG values_[Slots]{};
    PTP_TIMER timer_ = nullptr;
    HANDLE mapping_ = nullptr;
    HANDLE mutex_ = nullptr;
    LONG* view_ = nullptr;
    BYTE token_[16]{};
    UINT32 last_limited_ = 0;
    static LONG fixed(double value) noexcept {
        return static_cast<LONG>((std::min)(8.0, value) * 1000000.0 + 0.5);
    }
    static void maximum(volatile LONG* slot, LONG value) noexcept {
        LONG current = InterlockedCompareExchange(slot, 0, 0);
        while (value > current) {
            const LONG seen = InterlockedCompareExchange(slot, value, current);
            if (seen == current) break;
            current = seen;
        }
    }
    void detach() noexcept {
        InterlockedExchange(&enabled_, 0);
        if (timer_) SetThreadpoolTimer(timer_, nullptr, 0, 0);
        if (view_) { UnmapViewOfFile(view_); view_ = nullptr; }
        if (mutex_) { CloseHandle(mutex_); mutex_ = nullptr; }
        if (mapping_) { CloseHandle(mapping_); mapping_ = nullptr; }
        ZeroMemory(token_, sizeof(token_));
        for (auto& v : values_) InterlockedExchange(&v, 0);
    }
    static void CALLBACK tick(PTP_CALLBACK_INSTANCE, PVOID context, PTP_TIMER) noexcept {
        auto* self = static_cast<DgxMeters*>(context);
        AcquireSRWLockExclusive(&self->lock_);
        if (self->view_) {
            const DWORD wait = WaitForSingleObject(self->mutex_, 0);
            if (wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED) {
                const DWORD age = GetTickCount() - static_cast<DWORD>(self->view_[Slots]);
                if (age > 10000) {
                    ReleaseMutex(self->mutex_);
                    self->detach();
                    ReleaseSRWLockExclusive(&self->lock_);
                    return;
                }
                for (unsigned i = 0; i < Slots; ++i) {
                    const LONG v = InterlockedExchange(&self->values_[i], 0);
                    self->view_[i] = (std::max)(self->view_[i], v);
                }
                ReleaseMutex(self->mutex_);
            }
        }
        ReleaseSRWLockExclusive(&self->lock_);
    }
public:
    void refresh(HKEY key) noexcept {
        BYTE token[16]{};
        DWORD size = sizeof(token), type = 0;
        const bool present = RegQueryValueExW(key, L"MeterToken", nullptr, &type,
            token, &size) == ERROR_SUCCESS && type == REG_BINARY && size == sizeof(token);
        AcquireSRWLockExclusive(&lock_);
        if (present && view_ && memcmp(token, token_, sizeof(token_)) == 0) {
            ReleaseSRWLockExclusive(&lock_);
            return;
        }
        detach();
        if (present) {
            // Fixed prefix plus 128-bit GUI nonce. No arbitrary paths.
            wchar_t mapName[64] = L"Global\\DgxMetersV4-";
            wchar_t mutexName[64] = L"Global\\DgxMeterLockV4-";
            constexpr size_t mp = sizeof(L"Global\\DgxMetersV4-") / sizeof(wchar_t) - 1;
            constexpr size_t mx = sizeof(L"Global\\DgxMeterLockV4-") / sizeof(wchar_t) - 1;
            const wchar_t digits[] = L"0123456789abcdef";
            for (unsigned i = 0; i < 16; ++i) {
                mapName[mp + 2*i] = mutexName[mx + 2*i] = digits[token[i] >> 4];
                mapName[mp + 2*i+1] = mutexName[mx + 2*i+1] = digits[token[i] & 15];
            }
            mapping_ = OpenFileMappingW(FILE_MAP_WRITE, FALSE, mapName);
            mutex_ = OpenMutexW(SYNCHRONIZE | MUTEX_MODIFY_STATE, FALSE, mutexName);
            if (mapping_ && mutex_) view_ = static_cast<LONG*>(MapViewOfFile(mapping_, FILE_MAP_WRITE, 0, 0, (Slots + 1) * sizeof(LONG)));
            if (!timer_ && view_) timer_ = CreateThreadpoolTimer(tick, this, nullptr);
            if (view_ && timer_) {
                CopyMemory(token_, token, sizeof(token_));
                FILETIME due{};
                ULARGE_INTEGER relative{};
                relative.QuadPart = static_cast<ULONGLONG>(-1000000LL);
                due.dwLowDateTime = relative.LowPart;
                due.dwHighDateTime = relative.HighPart;
                InterlockedExchange(&enabled_, 1);
                SetThreadpoolTimer(timer_, &due, 100, 0);
            } else detach();
        }
        ReleaseSRWLockExclusive(&lock_);
    }
    void stop() noexcept {
        AcquireSRWLockExclusive(&lock_);
        detach();
        ReleaseSRWLockExclusive(&lock_);
        if (timer_) {
            WaitForThreadpoolTimerCallbacks(timer_, TRUE);
            CloseThreadpoolTimer(timer_);
            timer_ = nullptr;
        }
        last_limited_ = 0;
    }
    bool enabled() noexcept { return InterlockedCompareExchange(&enabled_, 0, 0) != 0; }
    // Wall-clock elapsed time of the callback (including preemption).
    // Compare with the duration represented by its frame count, not a
    // measured engine deadline. No kernel event, I/O or allocation.
    void timing(double elapsed_us, UINT32 frames, UINT32 rate, bool error) noexcept {
        if (!enabled() || !frames || (rate!=48000 && rate!=96000) || !std::isfinite(elapsed_us) || elapsed_us < 0.0) return;
        const double budget_us = static_cast<double>(frames) * (1000000.0 / static_cast<double>(rate));
        const double permille = elapsed_us * 1000.0 / budget_us;
        maximum(&values_[19],static_cast<LONG>((std::min)(2147483647.0,elapsed_us+0.5)));
        maximum(&values_[20],static_cast<LONG>((std::min)(2147483647.0,permille+0.5)));
        if (elapsed_us >= budget_us) maximum(&values_[21],1);
        if (error) maximum(&values_[22],1);
    }
    void sample(const float* input, const float* stereo, UINT32 frames, UINT32 channels, UINT32 limited, const float* virtual_peaks, UINT32 virtual_channels, const float* quality) noexcept {
        const UINT32 delta = limited >= last_limited_ ? limited - last_limited_ : limited;
        last_limited_ = limited;
        if (!enabled() || !frames || (channels != 2 && channels != 6 && channels != 8)) return;
        double peaks[10]{}, energy[2]{};
        LONG inputFull = 0, outputFull = 0;
        double nativeInputPeak = 0.0;
        for (UINT32 i = 0; i < frames; ++i) {
            for (UINT32 ch = 0; ch < channels; ++ch) {
                const double v = std::abs(input[i * channels + ch]);
                if (!std::isfinite(v)) continue;
                // Native input is used only for the overload indicator.
                nativeInputPeak=(std::max)(nativeInputPeak,v);
                if (v >= 0.999) inputFull = 1;
            }
            for (unsigned ear = 0; ear < 2; ++ear) {
                const double v = std::abs(stereo[i * 2 + ear]);
                if (!std::isfinite(v)) continue;
                peaks[8 + ear] = (std::max)(peaks[8 + ear], v);
                energy[ear] += v * v;
                if (v >= 0.999) outputFull = 1;
            }
        }
        if (virtual_channels == 2 || virtual_channels == 6 || virtual_channels == 8) {
            for (unsigned i = 0; i < virtual_channels; ++i) {
                const double v = virtual_peaks[i];
                if (std::isfinite(v) && v >= 0.0) peaks[i] = v;
            }
        }
        for (unsigned i = 0; i < 10; ++i) maximum(&values_[i], fixed(peaks[i]));
        for (unsigned i = 0; i < 2; ++i) maximum(&values_[10 + i], fixed(energy[i] / frames));
        maximum(&values_[12], delta ? 1 : 0); // limiter active in at least one block
        maximum(&values_[13], outputFull);
        maximum(&values_[14], static_cast<LONG>(virtual_channels));
        maximum(&values_[15], 1); // fresh processed block
        maximum(&values_[16], inputFull);
        if (std::isfinite(quality[0]) && quality[0]>=0.0f) maximum(&values_[17],fixed(quality[0]));
        if (std::isfinite(quality[1]) && quality[1]>=0.0f) maximum(&values_[18],fixed(quality[1]));
        maximum(&values_[23],fixed(nativeInputPeak));
        if (std::isfinite(quality[2]) && quality[2]>=0.0f && quality[2]<=120.0f) maximum(&values_[24],static_cast<LONG>(quality[2]));
    }
};
