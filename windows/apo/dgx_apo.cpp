// Experimental SFX. No self-registration or endpoint modification.
#include <windows.h>
#include <mmreg.h>
#include <ks.h>
#include <ksmedia.h>
#include <audioenginebaseapo.h>
#include <audiomediatype.h>
#include <evntprov.h>
#include <new>
#include <memory>
#include <cstring>
#include <cwchar>
#include "dgx_apo_ffi.h"
#include "headphone_config.h"
#include "room_config.h"
#include "dgx_profiles.h"
#include "meter_telemetry.h"

namespace {
// Project COM identity. Global registration is restricted to the verified Win10 lab installer.
const GUID kClass = {0xb71d4a28, 0x7c95, 0x4b5f, {0x9a,0x2e,0xd1,0xc6,0x0f,0x88,0x43,0xab}};
const GUID kFloat = {3,0,0x0010,{0x80,0,0,0xaa,0,0x38,0x9b,0x71}};
const GUID kPcm = {1,0,0x0010,{0x80,0,0,0xaa,0,0x38,0x9b,0x71}};
volatile LONG g_objects = 0;
volatile LONG g_locks = 0;

// Diagnostic provider: {0D0E0A69-94D7-48EC-82E5-B99255E65E6D}.
// Register/write/unregister only on non-real-time COM/control paths. Failure
// to emit telemetry must never change the audio result or security policy.
const GUID kDiagnosticProvider = {0x0d0e0a69,0x94d7,0x48ec,{0x82,0xe5,0xb9,0x92,0x55,0xe6,0x5e,0x6d}};
HRESULT diagnostic(const wchar_t* stage, HRESULT hr, UINT32 a = 0, UINT32 b = 0) noexcept {
    REGHANDLE provider = 0;
    if (EventRegister(&kDiagnosticProvider, nullptr, nullptr, &provider) == ERROR_SUCCESS) {
        if (EventProviderEnabled(provider, 4, 0)) {
            wchar_t message[192]{};
            if (swprintf_s(message, L"DGX APO %ls hr=0x%08lX a=%u b=%u", stage,
                           static_cast<unsigned long>(hr), a, b) > 0) {
                EventWriteString(provider, 4, 0, message);
            }
        }
        EventUnregister(provider);
    }
    return hr;
}

// Read only at graph preparation. No registry I/O in APOProcess.
DWORD configured_makeup_db() noexcept {
    DWORD db = 0, size = sizeof(db);
    if (RegGetValueW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\code34\\XonarDgxRust", L"MakeupGainDb",
        RRF_RT_REG_DWORD | RRF_SUBKEY_WOW6464KEY, nullptr, &db, &size) != ERROR_SUCCESS || db > 24)
        return 0;
    return db;
}

bool configured_direct() noexcept {
    DWORD value = 0, size = sizeof(value);
    return RegGetValueW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\code34\\XonarDgxRust", L"DirectStereo",
        RRF_RT_REG_DWORD | RRF_SUBKEY_WOW6464KEY, nullptr, &value, &size) == ERROR_SUCCESS && value == 1;
}

bool configured_eq(float (&gains)[10]) noexcept {
    LONG values[10]{};
    DWORD size = sizeof(values);
    if (RegGetValueW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\code34\\XonarDgxRust", L"EqBands",
        RRF_RT_REG_BINARY | RRF_SUBKEY_WOW6464KEY, nullptr, values, &size) != ERROR_SUCCESS ||
        size != sizeof(values)) return false;
    for (LONG v : values) if (v < -12 || v > 12) return false;
    bool active = false;
    for (unsigned i = 0; i < 10; ++i) {
        gains[i] = static_cast<float>(values[i]);
        active |= values[i] != 0;
    }
    return active;
}

// One versioned, atomic registry value is published by the control panel.
uint64_t pack_settings(bool direct, DWORD db, const float (&gains)[10], DWORD strength = 100) noexcept {
    uint64_t p = (static_cast<uint64_t>(strength + 1) << 56) |
        (static_cast<uint64_t>(direct) << 55) | (static_cast<uint64_t>(db) << 50);
    for (unsigned i = 0; i < 10; ++i) {
        p |= static_cast<uint64_t>(static_cast<int>(gains[i]) + 12) << (5 * i);
    }
    return p;
}

bool valid_scene(uint64_t word) noexcept {
    for (unsigned ch = 0; ch < 8; ++ch) {
        const auto angle = (word >> (7 * ch)) & 31;
        if (angle >= 24 || (ch == 3 && angle)) return false;
    }
    return true;
}

class LiveSettings {
    DgxMeters meters_;
    alignas(8) volatile LONG64 published_ = 0;
    alignas(8) volatile LONG64 published_scene_ = 0;
    alignas(8) volatile LONG64 published_seq_ = 0;
    volatile LONG headphone_strength_ = 0;
    volatile LONG room_depth_ = 0;
    volatile LONG settled_casque_ = -1;
    SRWLOCK lock_ = SRWLOCK_INIT;
    HKEY key_ = nullptr;
    HANDLE event_ = nullptr;
    PTP_WAIT wait_ = nullptr;
    bool closing_ = true;
    alignas(8) volatile LONG64 settled_ = -1;
    alignas(8) volatile LONG64 settled_scene_ = -1;
    alignas(8) volatile LONG64 completed_ = 0;
    PTP_TIMER ack_timer_ = nullptr;
    HANDLE ack_event_ = nullptr;
    uint64_t ack_target_ = 0;
    uint64_t ack_scene_ = 0;
    uint32_t ack_casque_ = 0;
    LONG64 ack_baseline_ = 0;
    ULONGLONG ack_deadline_ = 0;

    // Control thread only: no kernel calls or logging in APOProcess.
    void cancel_ack() noexcept {
        if (ack_timer_) SetThreadpoolTimer(ack_timer_, nullptr, 0, 0);
        if (ack_event_) { CloseHandle(ack_event_); ack_event_ = nullptr; }
    }
    static void CALLBACK check_ack(PTP_CALLBACK_INSTANCE, PVOID context, PTP_TIMER) noexcept {
        auto* self = static_cast<LiveSettings*>(context);
        AcquireSRWLockExclusive(&self->lock_);
        if (!self->closing_ && self->ack_event_) {
            const auto first = InterlockedCompareExchange64(&self->completed_, 0, 0);
            const auto actual = static_cast<uint64_t>(InterlockedCompareExchange64(&self->settled_, 0, 0));
            const auto scene = static_cast<uint64_t>(InterlockedCompareExchange64(&self->settled_scene_, 0, 0));
            const auto casque = static_cast<uint32_t>(InterlockedCompareExchange(&self->settled_casque_,0,0));
            const auto last = InterlockedCompareExchange64(&self->completed_, 0, 0);
            const bool fresh = !(first & 1) && first == last && first != self->ack_baseline_;
            if (fresh && actual == self->ack_target_ && scene == self->ack_scene_ && casque == self->ack_casque_) {
                SetEvent(self->ack_event_);
                self->cancel_ack();
            } else if (GetTickCount64() >= self->ack_deadline_) {
                self->cancel_ack();
            }
        }
        ReleaseSRWLockExclusive(&self->lock_);
    }
    void request_ack(const BYTE* token, uint64_t target, uint64_t scene, uint32_t casque) noexcept {
        cancel_ack();
        if (!ack_timer_) return;
        wchar_t name[64] = L"Global\\DgxDspAck-";
        const wchar_t digits[] = L"0123456789abcdef";
        constexpr size_t prefix = 17;
        static_assert(sizeof(L"Global\\DgxDspAck-") / sizeof(wchar_t) - 1 == prefix);
        for (size_t i = 0; i < 16; ++i) {
            name[prefix + 2*i] = digits[token[i] >> 4];
            name[prefix + 2*i + 1] = digits[token[i] & 15];
        }
        ack_event_ = OpenEventW(EVENT_MODIFY_STATE, FALSE, name);
        if (!ack_event_) return;
        ack_target_ = target;
        ack_scene_ = scene;
        ack_casque_ = casque;
        ack_baseline_ = InterlockedCompareExchange64(&completed_, 0, 0);
        ack_deadline_ = GetTickCount64() + 10000;
        FILETIME due{};
        ULARGE_INTEGER relative{};
        relative.QuadPart = static_cast<ULONGLONG>(-1000000LL);
        due.dwLowDateTime = relative.LowPart;
        due.dwHighDateTime = relative.HighPart;
        SetThreadpoolTimer(ack_timer_, &due, 100, 0);
    }

    void read() noexcept {
        meters_.refresh(key_);
        DWORD correction=0, correctionSize=sizeof(correction), correctionType=0;
        const auto status=RegQueryValueExW(key_, L"HeadphoneCorrectionV1", nullptr,
            &correctionType, reinterpret_cast<BYTE*>(&correction), &correctionSize);
        const LONG correctionStrength=status==ERROR_SUCCESS && correctionType==REG_DWORD &&
            correctionSize==sizeof(correction) && (correction&255u)==1 &&
            (correction>>8)<=100 ? static_cast<LONG>(correction>>8) : 0;
        DWORD room=0, roomSize=sizeof(room), roomType=0;
        if (RegQueryValueExW(key_, L"DirectionalRoomV1", nullptr, &roomType, reinterpret_cast<BYTE*>(&room), &roomSize)!=ERROR_SUCCESS || roomType!=REG_DWORD || roomSize!=sizeof(room) || room>3) room=0;
        InterlockedIncrement64(&published_seq_);
        InterlockedExchange(&headphone_strength_,correctionStrength);
        InterlockedExchange(&room_depth_,static_cast<LONG>(room));
        InterlockedIncrement64(&published_seq_);
        LONG settings[20]{};
        DWORD size = sizeof(settings), type = 0;
        if (RegQueryValueExW(key_, L"LiveDspSettings", nullptr, &type,
            reinterpret_cast<BYTE*>(settings), &size) != ERROR_SUCCESS ||
            type != REG_BINARY || !((size == 52 && settings[0] == 1) ||
                (size == 68 && settings[0] == 2) ||
                (size == 72 && settings[0] == 3) || (size == sizeof(settings) && settings[0] == 4)) ||
            (settings[0] >= 3 && (settings[17] < 0 || settings[17] > 100)) ||
            settings[1] < 0 || settings[1] > 1 || settings[2] < 0 || settings[2] > 24) return;
        float gains[10]{};
        for (unsigned i = 0; i < 10; ++i) {
            if (settings[i + 3] < -12 || settings[i + 3] > 12) return;
            gains[i] = static_cast<float>(settings[i + 3]);
        }
        const DWORD strength = settings[0] >= 3 ? static_cast<DWORD>(settings[17]) : 100;
        uint64_t scene = 0;
        if (settings[0] == 4) std::memcpy(&scene, &settings[18], sizeof(scene));
        if (!valid_scene(scene)) return;
        const auto value = pack_settings(settings[1] != 0, static_cast<DWORD>(settings[2]), gains, strength) |
            ((scene & (1ull << 60)) ? (1ull << 63) : 0ull);
        if (settings[0] >= 2) request_ack(reinterpret_cast<const BYTE*>(&settings[13]), value, scene, (settings[1]?0u:static_cast<uint32_t>(correctionStrength)) | (room<<8));
        else cancel_ack();
        // One nonblocking read attempt on the audio owner: mixed snapshots
        // are rejected and retried on its next buffer. Writers are serialized.
        InterlockedIncrement64(&published_seq_);
        const auto old = InterlockedExchange64(&published_, static_cast<LONG64>(value));
        InterlockedExchange64(&published_scene_, static_cast<LONG64>(scene));
        InterlockedIncrement64(&published_seq_);
        if (static_cast<uint64_t>(old) != value)
            diagnostic(L"Live settings published", S_OK, static_cast<UINT32>(value), static_cast<UINT32>(value >> 32));
    }
    bool arm() noexcept {
        return RegNotifyChangeKeyValue(key_, FALSE,
            REG_NOTIFY_CHANGE_LAST_SET | 0x10000000u /* REG_NOTIFY_THREAD_AGNOSTIC */,
            event_, TRUE) == ERROR_SUCCESS;
    }
    static void CALLBACK changed(PTP_CALLBACK_INSTANCE, PVOID context, PTP_WAIT, TP_WAIT_RESULT reason) noexcept {
        auto* self = static_cast<LiveSettings*>(context);
        AcquireSRWLockExclusive(&self->lock_);
        if (!self->closing_ && reason == WAIT_OBJECT_0 && self->arm()) {
            self->read();
            SetThreadpoolWait(self->wait_, self->event_, nullptr);
        }
        ReleaseSRWLockExclusive(&self->lock_);
    }
public:
    bool start(uint64_t initial) noexcept {
        stop();
        InterlockedExchange(&headphone_strength_,0);
        InterlockedExchange(&room_depth_,0);
        InterlockedExchange(&settled_casque_,-1);
        InterlockedExchange64(&published_, static_cast<LONG64>(initial));
        InterlockedExchange64(&published_scene_, 0);
        InterlockedExchange64(&published_seq_, 0);
        InterlockedExchange64(&settled_, -1);
        InterlockedExchange64(&settled_scene_, -1);
        InterlockedExchange64(&completed_, 0);
        if (RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\code34\\XonarDgxRust", 0,
            KEY_QUERY_VALUE | KEY_NOTIFY | KEY_WOW64_64KEY, &key_) != ERROR_SUCCESS) return false;
        event_ = CreateEventW(nullptr, FALSE, FALSE, nullptr);
        wait_ = event_ ? CreateThreadpoolWait(changed, this, nullptr) : nullptr;
        if (!wait_) { read(); stop(); return false; }
        ack_timer_ = CreateThreadpoolTimer(check_ack, this, nullptr);
        closing_ = false;
        if (!arm()) { read(); stop(); return false; }
        read();
        SetThreadpoolWait(wait_, event_, nullptr);
        return true;
    }
    bool snapshot(uint64_t& value, uint64_t& scene, uint32_t& hp, uint32_t& room) noexcept {
        const auto first = InterlockedCompareExchange64(&published_seq_, 0, 0);
        if (first & 1) return false;
        const auto a = static_cast<uint64_t>(InterlockedCompareExchange64(&published_, 0, 0));
        const auto b = static_cast<uint64_t>(InterlockedCompareExchange64(&published_scene_, 0, 0));
        const auto h=static_cast<uint32_t>(InterlockedCompareExchange(&headphone_strength_,0,0));
        const auto r=static_cast<uint32_t>(InterlockedCompareExchange(&room_depth_,0,0));
        if (InterlockedCompareExchange64(&published_seq_, 0, 0) != first) return false;
        hp=h;room=r;
        value = a;
        scene = b;
        return true;
    }
    bool metering() noexcept { return meters_.enabled(); }
    void measure_timing(double us, UINT32 frames, UINT32 rate, bool error) noexcept { meters_.timing(us, frames, rate, error); }
    void measure(const float* input, const float* output, UINT32 n, UINT32 ch, UINT32 limited, DgxContext* context) noexcept {
        float virtual_peaks[8]{};
        const UINT32 virtual_channels = dgx_apo_scene_peaks(context, virtual_peaks);
        float quality[3]{};
        dgx_apo_quality_metrics(context, quality);
        meters_.sample(input, output, n, ch, limited, virtual_peaks, virtual_channels, quality);
    }
    void mark_processed(uint64_t settled, uint64_t scene, uint32_t casque) noexcept {
        InterlockedIncrement64(&completed_);
        InterlockedExchange64(&settled_, static_cast<LONG64>(settled));
        InterlockedExchange64(&settled_scene_, static_cast<LONG64>(scene));
        InterlockedExchange(&settled_casque_,static_cast<LONG>(casque));
        InterlockedIncrement64(&completed_);
    }
    void stop() noexcept {
        AcquireSRWLockExclusive(&lock_);
        closing_ = true;
        if (wait_) SetThreadpoolWait(wait_, nullptr, nullptr);
        cancel_ack();
        ReleaseSRWLockExclusive(&lock_);
        if (wait_) {
            WaitForThreadpoolWaitCallbacks(wait_, TRUE);
            CloseThreadpoolWait(wait_);
            wait_ = nullptr;
        }
        meters_.stop();
        if (ack_timer_) {
            WaitForThreadpoolTimerCallbacks(ack_timer_, TRUE);
            CloseThreadpoolTimer(ack_timer_);
            ack_timer_ = nullptr;
        }
        if (key_) { RegCloseKey(key_); key_ = nullptr; }
        if (event_) { CloseHandle(event_); event_ = nullptr; }
    }
};

bool format(IAudioMediaType* type, UNCOMPRESSEDAUDIOFORMAT& f, bool input) noexcept {
    if (!type || FAILED(type->GetUncompressedAudioFormat(&f)) ||
        f.guidFormatType != kFloat || f.dwBytesPerSampleContainer != 4 ||
        f.dwValidBitsPerSample != 32 || (f.fFramesPerSecond != 48000.0f && f.fFramesPerSecond != 96000.0f))
        return false;
    if (f.dwSamplesPerFrame == 2) return f.dwChannelMask == 3;
    return (input && f.dwSamplesPerFrame == 6 && (f.dwChannelMask == 0x3f || f.dwChannelMask == 0x60f)) ||
        (f.dwSamplesPerFrame == 8 && f.dwChannelMask == 0x63f);
}

class DgxApo final : public IAudioProcessingObject,
                     public IAudioProcessingObjectRT,
                     public IAudioProcessingObjectConfiguration,
                     public IAudioSystemEffects2 {
    // COM aggregation: the inner unknown owns this object's lifetime;
    // all exposed APO interfaces delegate identity/refcount to the controller.
    class InnerUnknown final : public IUnknown {
        DgxApo* owner_;
    public:
        explicit InnerUnknown(DgxApo* owner) noexcept : owner_(owner) {}
        HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** out) override {
            return owner_->inner_query(iid, out);
        }
        ULONG STDMETHODCALLTYPE AddRef() override { return owner_->inner_add_ref(); }
        ULONG STDMETHODCALLTYPE Release() override { return owner_->inner_release(); }
    };
    volatile LONG refs_ = 1;
    InnerUnknown inner_{this};
    IUnknown* controller_; // borrowed; the outer owns the inner, not vice versa
    DgxContext* context_ = nullptr;
    LiveSettings settings_;
    std::unique_ptr<float[]> silence_;
    std::unique_ptr<float[]> stereo_;
    UINT32 channels_ = 0;
    UINT32 output_channels_ = 0;
    UINT32 capacity_ = 0;
    UINT32 sample_rate_ = 48000;
    bool initialized_ = false;
    bool locked_ = false;
    bool discovery_only_ = false;
    bool raw_mode_ = false;
    UINT32 processed_blocks_ = 0;
    UINT32 processing_errors_ = 0;
    double qpc_us_per_tick_ = 0.0;

    void clear() noexcept {
        settings_.stop();
        dgx_apo_destroy(context_);
        context_ = nullptr;
        silence_.reset();
        stereo_.reset();
        channels_ = output_channels_ = capacity_ = 0;
        locked_ = false;
    }

    HRESULT negotiate(IAudioMediaType* opposite, IAudioMediaType* requested,
                      IAudioMediaType** supported, bool input) noexcept {
        // The SDK marks ppSupportedFormat optional: an exact-support
        // query must succeed even if the caller does not want a media type.
        UNCOMPRESSEDAUDIOFORMAT a{}, b{};
        const wchar_t* stage = input ? L"InputFormat" : L"OutputFormat";
        diagnostic(input ? L"InputFormat enter" : L"OutputFormat enter", S_OK,
                   (opposite ? 1u : 0u) | (requested ? 2u : 0u) | (supported ? 4u : 0u));
        if (opposite && !format(opposite, b, !input))
            return diagnostic(stage, APOERR_FORMAT_NOT_SUPPORTED, a.dwSamplesPerFrame, b.dwSamplesPerFrame);
        if (!format(requested, a, input)) {
            // Return a closest supported format when the engine already offers
            // one on the opposite connection with exactly the same layout.
            // Never silently reduce a 5.1/7.1 request to a stereo suggestion.
            UNCOMPRESSEDAUDIOFORMAT offered{};
            if (requested && opposite && SUCCEEDED(requested->GetUncompressedAudioFormat(&a)) &&
                (a.guidFormatType == kFloat || a.guidFormatType == kPcm) &&
                a.dwSamplesPerFrame == b.dwSamplesPerFrame && a.dwChannelMask == b.dwChannelMask &&
                format(opposite, offered, input)) {
                if (supported) {
                    opposite->AddRef();
                    *supported = opposite;
                }
                return diagnostic(stage, S_FALSE, a.dwSamplesPerFrame, b.dwSamplesPerFrame);
            }
            return diagnostic(stage, APOERR_FORMAT_NOT_SUPPORTED, a.dwSamplesPerFrame, b.dwSamplesPerFrame);
        }
        // APO is not a sample-rate converter. Both negotiated connections
        // must agree on rate; do not silently halve the sample rate.
        if (opposite && a.fFramesPerSecond != b.fFramesPerSecond)
            return diagnostic(stage, APOERR_FORMAT_NOT_SUPPORTED, a.dwSamplesPerFrame, b.dwSamplesPerFrame);
        if (supported) {
            requested->AddRef();
            *supported = requested;
        }
        return diagnostic(input ? L"InputFormat" : L"OutputFormat", S_OK,
                          a.dwSamplesPerFrame, b.dwSamplesPerFrame);
    }

    HRESULT inner_query(REFIID iid, void** out) noexcept {
        if (!out) return E_POINTER;
        *out = nullptr;
        if (iid == __uuidof(IUnknown)) {
            *out = static_cast<IUnknown*>(&inner_);
            inner_add_ref();
            return S_OK;
        }
        if (iid == __uuidof(IAudioProcessingObject))
            *out = static_cast<IAudioProcessingObject*>(this);
        else if (iid == __uuidof(IAudioProcessingObjectRT))
            *out = static_cast<IAudioProcessingObjectRT*>(this);
        else if (iid == __uuidof(IAudioProcessingObjectConfiguration))
            *out = static_cast<IAudioProcessingObjectConfiguration*>(this);
        else if (iid == __uuidof(IAudioSystemEffects2))
            *out = static_cast<IAudioSystemEffects2*>(this);
        else if (iid == __uuidof(IAudioSystemEffects))
            *out = static_cast<IAudioSystemEffects*>(this);
        else return E_NOINTERFACE;
        controller_->AddRef();
        return S_OK;
    }
    ULONG inner_add_ref() noexcept { return InterlockedIncrement(&refs_); }
    ULONG inner_release() noexcept {
        ULONG n = InterlockedDecrement(&refs_);
        if (!n) delete this;
        return n;
    }

public:
    explicit DgxApo(IUnknown* outer) noexcept
        : controller_(outer ? outer : static_cast<IUnknown*>(&inner_)) {
        InterlockedIncrement(&g_objects);
    }
    ~DgxApo() { clear(); InterlockedDecrement(&g_objects); }
    IUnknown* inner_unknown() noexcept { return &inner_; }
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** out) override {
        return controller_->QueryInterface(iid, out);
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return controller_->AddRef(); }
    ULONG STDMETHODCALLTYPE Release() override { return controller_->Release(); }
    HRESULT STDMETHODCALLTYPE Initialize(UINT32 size, BYTE* data) override {
        if (initialized_) return diagnostic(L"Initialize duplicate", E_UNEXPECTED, size);
        if (size < sizeof(APOInitBaseStruct) || !data) return diagnostic(L"Initialize size", E_INVALIDARG, size);
        APOInitBaseStruct header{};
        std::memcpy(&header, data, sizeof(header));
        if (header.cbSize != size || header.clsid != kClass)
            return diagnostic(L"Initialize header", E_INVALIDARG, size, header.cbSize);
        // Windows 8.1+ supplies processing mode and discovery-only context.
        // Base initialization remains supported by the standalone test host.
        if (size == sizeof(APOInitSystemEffects2)) {
            APOInitSystemEffects2 init{};
            std::memcpy(&init, data, sizeof(init));
            raw_mode_ = init.AudioProcessingMode == AUDIO_SIGNALPROCESSINGMODE_RAW;
            discovery_only_ = init.InitializeForDiscoveryOnly != FALSE;
        } else if (size != sizeof(APOInitBaseStruct) && size != sizeof(APOInitSystemEffects)) {
            return diagnostic(L"Initialize unsupported structure", E_INVALIDARG, size);
        }
        initialized_ = true;
        return diagnostic(L"Initialize", S_OK, size, (discovery_only_ ? 1u : 0u) | (raw_mode_ ? 2u : 0u));
    }
    HRESULT STDMETHODCALLTYPE GetEffectsList(LPGUID* effects, UINT* count, HANDLE event) override {
        // The configured effects are immutable for this instance. There are
        // no changes to notify; the caller retains ownership of its handle.
        (void)event;
        if (!effects || !count) return diagnostic(L"GetEffectsList", E_POINTER);
        *effects = nullptr;
        *count = 0;
        if (!initialized_) return diagnostic(L"GetEffectsList", E_UNEXPECTED);
        if (raw_mode_) return diagnostic(L"GetEffectsList", S_OK, 0);
        auto list = static_cast<GUID*>(CoTaskMemAlloc(sizeof(GUID)));
        if (!list) return diagnostic(L"GetEffectsList", E_OUTOFMEMORY);
        *list = AUDIO_EFFECT_TYPE_VIRTUAL_HEADPHONES;
        *effects = list;
        *count = 1;
        return diagnostic(L"GetEffectsList", S_OK, 1, discovery_only_ ? 1u : 0u);
    }
    HRESULT STDMETHODCALLTYPE Reset() override {
        return !context_ || dgx_apo_reset(context_) == 0 ? S_OK : E_FAIL;
    }
    HRESULT STDMETHODCALLTYPE GetLatency(HNSTIME* time) override {
        if (!time) return E_POINTER;
        // No block/lookahead delay; measured HRIR propagation remains in the filters.
        *time = 0;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetRegistrationProperties(APO_REG_PROPERTIES** out) override {
        diagnostic(L"GetRegistrationProperties enter", S_OK);
        if (!out) return diagnostic(L"GetRegistrationProperties", E_POINTER);
        *out = nullptr;
        auto p = static_cast<APO_REG_PROPERTIES*>(CoTaskMemAlloc(sizeof(APO_REG_PROPERTIES)));
        if (!p) return diagnostic(L"GetRegistrationProperties", E_OUTOFMEMORY);
        *p = {};
        p->clsid = kClass;
        p->Flags = static_cast<APO_FLAG>(APO_FLAG_FRAMESPERSECOND_MUST_MATCH |
                                         APO_FLAG_BITSPERSAMPLE_MUST_MATCH);
        wcscpy_s(p->szFriendlyName, L"DGX Binaural SFX (experimental)");
        wcscpy_s(p->szCopyrightInfo, L"Xonar DGX Rust project; SADIE II");
        p->u32MajorVersion = 1;
        p->u32MinInputConnections = p->u32MaxInputConnections = 1;
        p->u32MinOutputConnections = p->u32MaxOutputConnections = 1;
        p->u32MaxInstances = 0xffffffffu;
        p->u32NumAPOInterfaces = 1;
        p->iidAPOInterfaceList[0] = __uuidof(IAudioProcessingObject);
        *out = p;
        return diagnostic(L"GetRegistrationProperties", S_OK,
                          static_cast<UINT32>(p->Flags), p->u32NumAPOInterfaces);
    }
    HRESULT STDMETHODCALLTYPE IsInputFormatSupported(IAudioMediaType* opposite,
        IAudioMediaType* requested, IAudioMediaType** supported) override {
        return negotiate(opposite, requested, supported, true);
    }
    HRESULT STDMETHODCALLTYPE IsOutputFormatSupported(IAudioMediaType* opposite,
        IAudioMediaType* requested, IAudioMediaType** supported) override {
        return negotiate(opposite, requested, supported, false);
    }
    HRESULT STDMETHODCALLTYPE GetInputChannelCount(UINT32* count) override {
        if (!count) return E_POINTER;
        *count = channels_;
        // Once locked this may be queried on the real-time path; do not
        // call EventRegister/EventWriteString there.
        return locked_ ? S_OK : diagnostic(L"GetInputChannelCount before lock", E_UNEXPECTED);
    }
    HRESULT STDMETHODCALLTYPE LockForProcess(UINT32 ni, APO_CONNECTION_DESCRIPTOR** in,
        UINT32 no, APO_CONNECTION_DESCRIPTOR** out) override {
        diagnostic(L"LockForProcess enter", S_OK, ni, no);
        if (!initialized_ || locked_ || discovery_only_) return diagnostic(L"Lock state", E_UNEXPECTED);
        // SFX is not registered for RAW. Do not silently process a RAW graph.
        if (raw_mode_) return diagnostic(L"Lock RAW", APOERR_FORMAT_NOT_SUPPORTED);
        if (ni != 1 || no != 1 || !in || !out || !in[0] || !out[0])
            return diagnostic(L"Lock connections", E_INVALIDARG, ni, no);
        diagnostic(L"Lock descriptors validated", S_OK, in[0]->u32MaxFrameCount, out[0]->u32MaxFrameCount);
        UNCOMPRESSEDAUDIOFORMAT a{}, b{};
        diagnostic(L"Lock input format enter", S_OK);
        const bool inputOk = format(in[0]->pFormat, a, true);
        diagnostic(L"Lock input format", inputOk ? S_OK : APOERR_FORMAT_NOT_SUPPORTED, a.dwSamplesPerFrame, a.dwChannelMask);
        diagnostic(L"Lock output format enter", S_OK);
        if (!inputOk || !format(out[0]->pFormat, b, false) || a.fFramesPerSecond != b.fFramesPerSecond)
            return diagnostic(L"Lock format", APOERR_FORMAT_NOT_SUPPORTED, a.dwSamplesPerFrame, b.dwSamplesPerFrame);
        diagnostic(L"Lock output format", S_OK, b.dwSamplesPerFrame, b.dwChannelMask);
        UINT32 cap = in[0]->u32MaxFrameCount;
        if (!cap || cap > 16384 || out[0]->u32MaxFrameCount < cap)
            return diagnostic(L"Lock capacity", E_INVALIDARG, cap, out[0]->u32MaxFrameCount);
        const UINT32 ch = a.dwSamplesPerFrame;
        const UINT32 outputCh = b.dwSamplesPerFrame;
        // Keep a prepared context even when stereo EQ/gain are neutral, so
        // live controls never need to create an engine on the audio thread.
        float oldGains[10]{};
        configured_eq(oldGains);
        const uint64_t initial = pack_settings(configured_direct(), configured_makeup_db(), oldGains);
        float flat[10]{};
        std::unique_ptr<float[]> stereo(new (std::nothrow) float[cap * 2]{});
        if (!stereo) return diagnostic(L"Lock stereo allocation", E_OUTOFMEMORY);
        std::unique_ptr<float[]> zero(new (std::nothrow) float[cap * ch]{});
        if (!zero) return diagnostic(L"Lock silence allocation", E_OUTOFMEMORY);
        const UINT32 rate=static_cast<UINT32>(a.fFramesPerSecond);
        const bool hi=rate==96000;
        const auto* profile = hi ? (ch==6 ? kProfile51R96 : kProfile71R96) : (ch==6 ? kProfile51 : kProfile71);
        const size_t size=hi?sizeof(kProfile71R96):sizeof(kProfile71);
        diagnostic(L"Lock DSP create enter", S_OK, ch, cap);
        context_ = dgx_apo_create(rate, ch, a.dwChannelMask, cap, profile, size, flat, 0.0f);
        diagnostic(L"Lock DSP create return", context_ ? S_OK : E_FAIL, ch, cap);
        if (!context_) return diagnostic(L"Lock DSP creation", E_FAIL, ch, outputCh);
        const auto* alternate=hi?(ch==6?kProfile51D2R96:kProfile71D2R96):(ch==6?kProfile51D2:kProfile71D2);
        const size_t alternateSize=size;
        if (dgx_apo_prepare_alternate(context_, alternate, alternateSize) != 0) {
            clear(); return diagnostic(L"Lock alternate HRTF preparation", E_FAIL);
        }
        const auto* human3=hi?(ch==6?kProfile51H3R96:kProfile71H3R96):(ch==6?kProfile51H3:kProfile71H3);
        const auto* human4=hi?(ch==6?kProfile51H4R96:kProfile71H4R96):(ch==6?kProfile51H4:kProfile71H4);
        const size_t human3Size=size, human4Size=size;
        if (dgx_apo_prepare_profile(context_,2,human3,human3Size)!=0 ||
            dgx_apo_prepare_profile(context_,3,human4,human4Size)!=0) {
            clear(); return diagnostic(L"Lock human HRTF preparation", E_FAIL);
        }
        // Preallocate once for every graph. The audio owner ramps depth
        // changes without allocations, registry operations or graph rebuilds.
        if (dgx_apo_prepare_directional_room_v1(context_,2.0f)!=0) {
            clear(); return diagnostic(L"Lock room preparation",E_FAIL);
        }
        // Recover 0.1.25 behavior by default. Some Windows graphs deliver
        // stereo padded to 7.1, so channel count alone is not sufficient.
        // Strict native-only and bass-filtered mode remains an opt-in.
        DWORD expansionPolicy = 1, expansionSize = sizeof(expansionPolicy);
        const auto readExpansion = RegGetValueW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\code34\\XonarDgxRust",
            L"ExpansionPolicyV1", RRF_RT_REG_DWORD | RRF_SUBKEY_WOW6464KEY,
            nullptr, &expansionPolicy, &expansionSize);
        if (readExpansion != ERROR_SUCCESS || expansionSize != sizeof(expansionPolicy) || expansionPolicy > 1)
            expansionPolicy = 1;
        if (dgx_apo_set_expansion_policy_v1(context_, expansionPolicy) != 0) {
            clear(); return diagnostic(L"Lock expansion policy", E_FAIL);
        }
        diagnostic(L"Expansion policy", S_OK, expansionPolicy);
        const bool watching = settings_.start(initial);
        uint64_t control = initial, scene = 0;
        uint32_t hp=0, room=0;
        (void)settings_.snapshot(control, scene, hp, room);
        if (dgx_apo_enable_live(context_, control) != 0 || dgx_apo_update_scene(context_, scene) != 0) {
            clear();
            return diagnostic(L"Lock live control preparation", E_FAIL);
        }
        // Prepare the full curve once, even when the setting is off.
        // The registry watcher publishes only a bounded mix value.
        const auto correctionSetup=setup_headphone(context_,1u|(100u<<8));
        if (correctionSetup!=HeadphoneSetup::enabled) {
            clear(); return diagnostic(L"Lock headphone correction preparation",E_FAIL);
        }
        if (dgx_apo_set_headphone_strength_v1(context_,hp)!=0 || dgx_apo_set_room_depth_v1(context_,room)!=0) {
            clear(); return diagnostic(L"Lock casque controls",E_FAIL);
        }
        diagnostic(L"Live settings watch", watching ? S_OK : S_FALSE);
        silence_ = std::move(zero);
        stereo_ = std::move(stereo);
        sample_rate_=rate;
        channels_ = ch;
        output_channels_ = outputCh;
        capacity_ = cap;
        processed_blocks_ = processing_errors_ = 0;
        LARGE_INTEGER frequency{};
        qpc_us_per_tick_ = QueryPerformanceFrequency(&frequency) && frequency.QuadPart > 0 ? 1000000.0 / static_cast<double>(frequency.QuadPart) : 0.0;
        locked_ = true;
        return diagnostic(L"LockForProcess", S_OK, ch, outputCh);
    }
    HRESULT STDMETHODCALLTYPE UnlockForProcess() override {
        if (!locked_) return E_UNEXPECTED;
        // Lock/Unlock are control calls; the engine has stopped APOProcess.
        diagnostic(L"ProcessedBlocks", S_OK, processed_blocks_, processing_errors_);
        if (context_) diagnostic(L"GainLimitedFrames", S_OK, dgx_apo_limited_frames(context_));
        clear();
        return diagnostic(L"UnlockForProcess", S_OK);
    }
    UINT32 STDMETHODCALLTYPE CalcInputFrames(UINT32 n) override { return n; }
    UINT32 STDMETHODCALLTYPE CalcOutputFrames(UINT32 n) override { return n; }

    void STDMETHODCALLTYPE APOProcess(UINT32 ni, APO_CONNECTION_PROPERTY** in,
        UINT32 no, APO_CONNECTION_PROPERTY** out) override {
        if (no != 1 || !out || !out[0]) return;
        auto& dst = *out[0];
        // Snapshot metadata first even if a host supplies the same connection
        // descriptor on both sides. No allocation, logging or lock here.
        const bool validInput = locked_ && ni == 1 && in && in[0];
        const APO_CONNECTION_PROPERTY src = validInput ? *in[0] : APO_CONNECTION_PROPERTY{};
        dst.u32ValidFrameCount = 0;
        dst.u32BufferFlags = BUFFER_INVALID;
        if (!validInput) return;
        const UINT32 n = src.u32ValidFrameCount;
        if (n > capacity_ || !dst.pBuffer ||
            (src.u32BufferFlags != BUFFER_VALID && src.u32BufferFlags != BUFFER_SILENT)) return;
        auto* output = reinterpret_cast<float*>(dst.pBuffer);
        auto* binaural = stereo_ ? stereo_.get() : output;
        if (src.u32BufferFlags == BUFFER_VALID && !src.pBuffer) return;
        const auto* input = reinterpret_cast<const float*>(src.pBuffer);
        LARGE_INTEGER started{};
        const bool metering = settings_.metering();
        const bool timed = metering && n != 0 && qpc_us_per_tick_ > 0.0 && QueryPerformanceCounter(&started);
        auto finish_timing = [&](bool error) noexcept {
            LARGE_INTEGER ended{};
            if (timed && QueryPerformanceCounter(&ended))
                settings_.measure_timing(static_cast<double>(ended.QuadPart - started.QuadPart) * qpc_us_per_tick_, n, sample_rate_, error);
        };
        if (!context_) {
            if (src.u32BufferFlags == BUFFER_SILENT) {
                dst.u32BufferFlags = BUFFER_SILENT;
                dst.u32ValidFrameCount = n;
                return;
            }
            std::memmove(binaural, input, n * 2 * sizeof(float));
        } else {
            if (src.u32BufferFlags == BUFFER_SILENT) input = silence_.get();
            // Consistent atomic pair; the watcher never touches DSP state.
            uint64_t control = 0, scene = 0;
            uint32_t hp=0, room=0;
            if (settings_.snapshot(control, scene, hp, room)) {
                (void)dgx_apo_update_live(context_, control);
                (void)dgx_apo_update_scene(context_, scene);
                (void)dgx_apo_set_headphone_strength_v1(context_,hp);
                (void)dgx_apo_set_room_depth_v1(context_,room);
            }
            dgx_apo_set_scene_metering(context_, metering ? 1 : 0);
            if (dgx_apo_process(context_, input, binaural, n) < 0) {
                if (processing_errors_ != UINT32_MAX) ++processing_errors_;
                finish_timing(true);
                dst.u32ValidFrameCount = n;
                dst.u32BufferFlags = BUFFER_SILENT;
                return;
            }
        }
        if (context_ && n != 0 && metering)
            settings_.measure(input, binaural, n, channels_, dgx_apo_limited_frames(context_), context_);
        if (output_channels_ == 8) {
            // Preserve the game's 7.1 endpoint format while carrying only
            // the binaural pair. The virtual headphone DMA route mutes DAC1..3.
            for (UINT32 i = 0; i < n; ++i) {
                output[i * 8] = binaural[i * 2];
                output[i * 8 + 1] = binaural[i * 2 + 1];
                for (UINT32 j = 2; j < 8; ++j) output[i * 8 + j] = 0.0f;
            }
        }
        if (output_channels_ == 2 && binaural != output) {
            std::memmove(output, binaural, n * 2 * sizeof(float));
        }
        if (context_ && n != 0) settings_.mark_processed(dgx_apo_live_settled(context_), dgx_apo_scene_settled(context_), dgx_apo_casque_settled_v1(context_));
        if (processed_blocks_ != UINT32_MAX) ++processed_blocks_;
        finish_timing(false);
        dst.u32ValidFrameCount = n;
        dst.u32BufferFlags = BUFFER_VALID;
    }
};

class Factory final : public IClassFactory {
    volatile LONG refs_ = 1;
public:
    Factory() noexcept { InterlockedIncrement(&g_objects); }
    ~Factory() { InterlockedDecrement(&g_objects); }
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** out) override {
        if (!out) return E_POINTER;
        *out = nullptr;
        if (iid != __uuidof(IUnknown) && iid != __uuidof(IClassFactory)) return E_NOINTERFACE;
        *out = static_cast<IClassFactory*>(this);
        AddRef();
        return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return InterlockedIncrement(&refs_); }
    ULONG STDMETHODCALLTYPE Release() override {
        ULONG n = InterlockedDecrement(&refs_);
        if (!n) delete this;
        return n;
    }
    HRESULT STDMETHODCALLTYPE CreateInstance(IUnknown* outer, REFIID iid, void** out) override {
        if (!out) return diagnostic(L"CreateInstance null output", E_POINTER);
        *out = nullptr;
        const UINT32 aggregated = outer ? 1u : 0u;
        // An aggregating caller must initially request the nondelegating
        // IUnknown. Do not ignore pUnkOuter or create a reference cycle.
        if (outer && iid != __uuidof(IUnknown))
            return diagnostic(L"CreateInstance aggregation IID", CLASS_E_NOAGGREGATION, aggregated);
        auto obj = new (std::nothrow) DgxApo(outer);
        if (!obj) return diagnostic(L"CreateInstance allocation", E_OUTOFMEMORY, aggregated);
        IUnknown* inner = obj->inner_unknown();
        HRESULT hr = inner->QueryInterface(iid, out);
        inner->Release();
        return diagnostic(L"CreateInstance", hr, aggregated);
    }
    HRESULT STDMETHODCALLTYPE LockServer(BOOL lock) override {
        if (lock) InterlockedIncrement(&g_locks);
        else InterlockedDecrement(&g_locks);
        return S_OK;
    }
};
}

// x64 export aliases avoid the SDK declarations of the standard COM entry points.
#pragma comment(linker, "/EXPORT:DllGetClassObject=DgxDllGetClassObject")
#pragma comment(linker, "/EXPORT:DllCanUnloadNow=DgxDllCanUnloadNow")
extern "C" HRESULT WINAPI DgxDllGetClassObject(REFCLSID clsid, REFIID iid, void** out) {
    if (!out) return E_POINTER;
    *out = nullptr;
    if (clsid != kClass) return diagnostic(L"DllGetClassObject CLSID", CLASS_E_CLASSNOTAVAILABLE);
    auto factory = new (std::nothrow) Factory();
    if (!factory) return E_OUTOFMEMORY;
    HRESULT hr = factory->QueryInterface(iid, out);
    factory->Release();
    return diagnostic(L"DllGetClassObject", hr);
}
extern "C" HRESULT WINAPI DgxDllCanUnloadNow() {
    return InterlockedCompareExchange(&g_objects, 0, 0) == 0 &&
           InterlockedCompareExchange(&g_locks, 0, 0) == 0 ? S_OK : S_FALSE;
}
