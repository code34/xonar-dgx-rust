// Diagnostic user-mode host. Never changes endpoint settings or installs an APO.
#include "test_media.h"
#include <mmdeviceapi.h>
#include <audioclient.h>
#include <endpointvolume.h>
#include <functiondiscoverykeys_devpkey.h>
#include <avrt.h>
#include <wrl/client.h>
#include <array>
#include <algorithm>
#include <vector>
#include <string>
#include <memory>
#include <stdexcept>
#include <cwchar>
#include <iterator>
#include <cmath>
#include <cstring>
#include <cstdint>
using Microsoft::WRL::ComPtr;

namespace {
constexpr UINT32 Rate = 48000;
constexpr UINT32 Capacity = 4800;
constexpr UINT32 Lead = 960;
using Frame = std::array<float, 2>;
volatile LONG stopped = 0;
BOOL WINAPI stop_handler(DWORD code) {
    if (code != CTRL_C_EVENT && code != CTRL_BREAK_EVENT) return FALSE;
    InterlockedExchange(&stopped, 1);
    return TRUE;
}
void require(HRESULT hr, const char* where) {
    if (FAILED(hr)) {
        char msg[256];
        std::snprintf(msg, sizeof(msg), "%s: HRESULT 0x%08lx", where, static_cast<unsigned long>(hr));
        throw std::runtime_error(msg);
    }
}
struct ComScope {
    ComScope() { require(CoInitializeEx(nullptr, COINIT_MULTITHREADED), "COM"); }
    ~ComScope() { CoUninitialize(); }
};
struct CoFree { void operator()(WAVEFORMATEX* p) const { CoTaskMemFree(p); } };
using Wave = std::unique_ptr<WAVEFORMATEX, CoFree>;
struct Event {
    HANDLE value = CreateEventW(nullptr, FALSE, FALSE, nullptr);
    Event() { if (!value) throw std::runtime_error("CreateEvent"); }
    ~Event() { CloseHandle(value); }
};
struct AudioStop {
    IAudioClient* client;
    ~AudioStop() { if (client) client->Stop(); }
};
struct Mmcss {
    HANDLE handle = nullptr;
    Mmcss() { DWORD index = 0; handle = AvSetMmThreadCharacteristicsW(L"Pro Audio", &index); }
    ~Mmcss() { if (handle) AvRevertMmThreadCharacteristics(handle); }
};
struct Module {
    HMODULE value = nullptr;
    Module() {
        wchar_t path[32768]{};
        DWORD n = GetModuleFileNameW(nullptr, path, static_cast<DWORD>(std::size(path)));
        if (!n || n >= std::size(path)) throw std::runtime_error("Executable path");
        std::wstring file(path, n);
        file.resize(file.find_last_of(L"\\/") + 1);
        file += L"DgxApo.dll";
        value = LoadLibraryExW(file.c_str(), nullptr, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
        if (!value) throw std::runtime_error("Cannot load adjacent DgxApo.dll");
    }
    ~Module() { FreeLibrary(value); }
};
struct Queue {
    std::array<Frame, Capacity> data{};
    UINT32 read = 0, write = 0, count = 0;
    bool push(Frame f) {
        if (count == Capacity) return false;
        data[write] = f;
        write = (write + 1) % Capacity;
        ++count;
        return true;
    }
    bool pop(Frame& f) {
        if (!count) { f = {}; return false; }
        f = data[read];
        read = (read + 1) % Capacity;
        --count;
        return true;
    }
};
ComPtr<IAudioClient> client(IMMDevice* dev) {
    ComPtr<IAudioClient> c;
    require(dev->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr, reinterpret_cast<void**>(c.GetAddressOf())), "Activate IAudioClient");
    return c;
}
Wave mix(IAudioClient* c) {
    WAVEFORMATEX* raw = nullptr;
    require(c->GetMixFormat(&raw), "GetMixFormat");
    return Wave(raw);
}
DWORD mask(const WAVEFORMATEX& f) {
    if (f.wFormatTag == WAVE_FORMAT_EXTENSIBLE && f.cbSize >= 22) {
        const auto& ext = reinterpret_cast<const WAVEFORMATEXTENSIBLE&>(f);
        if (ext.SubFormat == ieeeFloat && ext.Samples.wValidBitsPerSample == 32)
            return ext.dwChannelMask;
    }
    if (f.wFormatTag == WAVE_FORMAT_IEEE_FLOAT && f.nChannels == 2) return 3;
    return 0;
}
bool native_rate(UINT32 rate) {
    return rate == 48000 || rate == 96000;
}
bool float_native(const WAVEFORMATEX& f) {
    return native_rate(f.nSamplesPerSec) && f.wBitsPerSample == 32
        && f.nBlockAlign == f.nChannels * 4
        && f.nAvgBytesPerSec == f.nSamplesPerSec * f.nBlockAlign && mask(f);
}
bool float48(const WAVEFORMATEX& f) {
    return f.nSamplesPerSec == Rate && float_native(f);
}
WAVEFORMATEXTENSIBLE native_pcm(UINT32 rate, UINT channels, UINT valid) {
    if (!native_rate(rate) || (channels != 2 && channels != 8) || (valid != 16 && valid != 24))
        throw std::runtime_error("PCM probe requires 48/96 kHz, 2/8 channels and 16/24 valid bits.");
    const UINT bits = valid == 24 ? 32 : 16;
    WAVEFORMATEXTENSIBLE f{};
    f.Format.wFormatTag = WAVE_FORMAT_EXTENSIBLE;
    f.Format.nChannels = static_cast<WORD>(channels);
    f.Format.nSamplesPerSec = rate;
    f.Format.wBitsPerSample = static_cast<WORD>(bits);
    f.Format.nBlockAlign = static_cast<WORD>(channels * (bits / 8));
    f.Format.nAvgBytesPerSec = rate * f.Format.nBlockAlign;
    f.Format.cbSize = 22;
    f.Samples.wValidBitsPerSample = static_cast<WORD>(valid);
    f.dwChannelMask = channels == 8 ? 0x63f : 3;
    const GUID pcm = {1,0,0x0010,{0x80,0,0xaa,0,0x38,0x9b,0x71}};
    f.SubFormat = pcm;
    return f;
}
ComPtr<IMMDevice> device(IMMDeviceCollection* devices, UINT index) {
    ComPtr<IMMDevice> d;
    require(devices->Item(index, &d), "Endpoint index");
    return d;
}
std::wstring name(IMMDevice* d) {
    ComPtr<IPropertyStore> store;
    require(d->OpenPropertyStore(STGM_READ, &store), "Endpoint properties");
    PROPVARIANT v{};
    require(store->GetValue(PKEY_Device_FriendlyName, &v), "Endpoint name");
    std::wstring result = v.vt == VT_LPWSTR && v.pwszVal ? v.pwszVal : L"(unknown)";
    PropVariantClear(&v);
    return result;
}
void print_format(const wchar_t* label, const WAVEFORMATEX& f, size_t bytes) {
    if (bytes < sizeof(WAVEFORMATEX)) return;
    UINT valid = f.wBitsPerSample;
    DWORD speakerMask = 0;
    if (f.wFormatTag == WAVE_FORMAT_EXTENSIBLE && f.cbSize >= 22 &&
        bytes >= sizeof(WAVEFORMATEXTENSIBLE)) {
        const auto& ext = reinterpret_cast<const WAVEFORMATEXTENSIBLE&>(f);
        valid = ext.Samples.wValidBitsPerSample;
        speakerMask = ext.dwChannelMask;
    }
    std::wprintf(L"   %ls: %u ch %lu Hz, %u valid / %u container bits, tag 0x%x, mask 0x%lx\n",
        label, f.nChannels, f.nSamplesPerSec, valid, f.wBitsPerSample, f.wFormatTag, speakerMask);
}
// Read-only format probes: do not Initialize or Start an audio stream.
// An exclusive-mode refusal may also mean that the device is busy.
void report_gain(IMMDevice* d) {
    ComPtr<IAudioEndpointVolume> volume;
    if (FAILED(d->Activate(__uuidof(IAudioEndpointVolume), CLSCTX_ALL, nullptr,
        reinterpret_cast<void**>(volume.GetAddressOf())))) {
        std::wprintf(L"   Endpoint volume: unavailable\n");
        return;
    }
    float scalar = 0, db = 0, low = 0, high = 0, step = 0;
    BOOL muted = FALSE;
    DWORD hardware = 0;
    if (SUCCEEDED(volume->GetMasterVolumeLevelScalar(&scalar)) &&
        SUCCEEDED(volume->GetMasterVolumeLevel(&db)) && SUCCEEDED(volume->GetMute(&muted)))
        std::wprintf(L"   Endpoint master: %.2f%%, %.2f dB, mute=%u (Windows reported)\n",
            scalar*100.0, double(db), muted ? 1u : 0u);
    if (SUCCEEDED(volume->GetVolumeRange(&low, &high, &step)))
        std::wprintf(L"   Endpoint volume range %.2f..%.2f dB, step %.2f dB\n",
            double(low), double(high), double(step));
    if (SUCCEEDED(volume->QueryHardwareSupport(&hardware)))
        std::wprintf(L"   Endpoint hardware support: volume=%u mute=%u meter=%u\n",
            (hardware & ENDPOINT_HARDWARE_SUPPORT_VOLUME) ? 1u : 0u,
            (hardware & ENDPOINT_HARDWARE_SUPPORT_MUTE) ? 1u : 0u,
            (hardware & ENDPOINT_HARDWARE_SUPPORT_METER) ? 1u : 0u);
    UINT channels = 0;
    if (SUCCEEDED(volume->GetChannelCount(&channels)) && channels <= 32) {
        for (UINT i=0; i<channels; ++i) {
            float level = 0;
            if (SUCCEEDED(volume->GetChannelVolumeLevel(i, &level)))
                std::wprintf(L"   Channel %u level %.2f dB (Windows reported)\n", i, double(level));
        }
    }
}
void report_formats(IMMDevice* d, IAudioClient* c) {
    const PROPERTYKEY physical = {{0x1da5d803,0xd492,0x4edd,
        {0x8c,0x23,0xe0,0xc0,0xff,0xee,0x7f,0x0e}},3};
    ComPtr<IPropertyStore> store;
    if (SUCCEEDED(d->OpenPropertyStore(STGM_READ, &store))) {
        PROPVARIANT value{};
        const HRESULT hr = store->GetValue(physical, &value);
        if (SUCCEEDED(hr) && value.vt == VT_UI4)
            std::wprintf(L"   Speaker configuration mask: 0x%lx\n", value.ulVal);
        else
            std::wprintf(L"   Speaker configuration mask unavailable (0x%08lx, type %u)\n",
                static_cast<unsigned long>(hr), static_cast<unsigned>(value.vt));
        PropVariantClear(&value);
        const PROPERTYKEY configured = {{0xf19f064d,0x082c,0x4e27,
            {0xbc,0x73,0x68,0x82,0xa1,0xbb,0x8e,0x4c}},0};
        const PROPERTYKEY oem = {{0xe4870e26,0x3cc5,0x4cd2,
            {0xba,0x46,0xca,0x0a,0x9a,0x70,0xed,0x04}},3};
        const PROPERTYKEY keys[] = {configured, oem};
        const wchar_t* labels[] = {L"Configured endpoint PCM", L"OEM default"};
        for (unsigned i=0; i<2; ++i) {
            PROPVARIANT blob{};
            if (SUCCEEDED(store->GetValue(keys[i], &blob)) && blob.vt == VT_BLOB &&
                blob.blob.pBlobData && blob.blob.cbSize >= sizeof(WAVEFORMATEX)) {
                WAVEFORMATEXTENSIBLE copy{};
                std::memcpy(&copy, blob.blob.pBlobData,
                    (std::min)(size_t(blob.blob.cbSize), sizeof(copy)));
                print_format(labels[i], copy.Format, blob.blob.cbSize);
            } else std::wprintf(L"   %ls: unavailable\n", labels[i]);
            PropVariantClear(&blob);
        }
    }
    REFERENCE_TIME nominal = 0, minimum = 0;
    if (SUCCEEDED(c->GetDevicePeriod(&nominal, &minimum)))
        std::wprintf(L"   Engine period %.3f ms; minimum %.3f ms (not measured latency)\n",
            nominal/10000.0, minimum/10000.0);
    for (UINT32 rate : {48000u, 96000u}) {
        for (UINT channels : {2u, 8u}) {
            for (UINT valid : {16u, 24u}) {
                auto candidate = native_pcm(rate, channels, valid);
                WAVEFORMATEX* alternative = nullptr;
                const HRESULT shared = c->IsFormatSupported(AUDCLNT_SHAREMODE_SHARED,
                    &candidate.Format, &alternative);
                if (alternative) print_format(L"Closest shared format", *alternative,
                    sizeof(WAVEFORMATEX) + alternative->cbSize);
                CoTaskMemFree(alternative);
                const HRESULT exclusive = c->IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE,
                    &candidate.Format, nullptr);
                std::wprintf(L"   PCM %u Hz %u ch %u/%u bits: shared=0x%08lx exclusive=0x%08lx\n",
                    rate, channels, valid, candidate.Format.wBitsPerSample,
                    static_cast<unsigned long>(shared), static_cast<unsigned long>(exclusive));
            }
        }
    }
}

void list(IMMDeviceCollection* devices, UINT count) {
    for (UINT i=0; i<count; ++i) {
        try {
            auto d = device(devices, i);
            auto c = client(d.Get());
            auto f = mix(c.Get());
            std::wprintf(L"%u: %ls | %u channels %lu Hz | mask 0x%lx | %ls\n", i,
                name(d.Get()).c_str(), f->nChannels, f->nSamplesPerSec,
                mask(*f), float48(*f) ? L"float48" : L"not supported");
            print_format(L"Engine mix", *f, sizeof(WAVEFORMATEX) + f->cbSize);
            report_formats(d.Get(), c.Get());
            report_gain(d.Get());
        } catch (const std::exception& e) { std::fprintf(stderr, "%u: %s\n", i, e.what()); }
    }
}
UINT number(const wchar_t* s, UINT maximum) {
    wchar_t* end = nullptr;
    if (!*s || *s == L'-') throw std::runtime_error("Invalid numeric argument");
    unsigned long n = std::wcstoul(s, &end, 10);
    if (*end || n > maximum) throw std::runtime_error("Invalid numeric argument");
    return static_cast<UINT>(n);
}
// Play two or eight separate, quiet identification tones through the actual shared
// audio graph. No raw/exclusive flags, no endpoint changes, no direct APO load.
// Hearing all channels proves they reach the headset, not HRTF fidelity.
int test_shared_layout(IMMDevice* d, bool stereo) {
    const auto friendly = name(d);
    if (friendly.find(L"Xonar DGX Rust") == std::wstring::npos)
        throw std::runtime_error("Select the experimental Xonar DGX Rust endpoint.");
    auto c = client(d);
    auto f = mix(c.Get());
    std::wprintf(L"Endpoint: %ls | mix %u channels %lu Hz mask 0x%lx\n",
        friendly.c_str(), f->nChannels, f->nSamplesPerSec, mask(*f));
    if (!float_native(*f) || f->nChannels != 8 || mask(*f) != 0x63f)
        throw std::runtime_error("Configure Windows for float32 7.1 at 48 or 96 kHz first.");
    const UINT32 rate = f->nSamplesPerSec;
    const UINT32 channels = stereo ? 2 : 8;
    WAVEFORMATEXTENSIBLE stereoFormat{};
    const WAVEFORMATEX* request = f.get();
    if (stereo) {
        stereoFormat.Format = *f;
        stereoFormat.Format.nChannels = 2;
        stereoFormat.Format.nBlockAlign = static_cast<WORD>(2 * sizeof(float));
        stereoFormat.Format.cbSize = 22;
        stereoFormat.Format.nAvgBytesPerSec = rate * stereoFormat.Format.nBlockAlign;
        stereoFormat.Samples.wValidBitsPerSample = 32;
        stereoFormat.dwChannelMask = 0x3;
        stereoFormat.SubFormat = ieeeFloat;
        request = &stereoFormat.Format;
    }
    ComPtr<IAudioClient2> c2;
    require(c.As(&c2), "IAudioClient2");
    AudioClientProperties props{};
    props.cbSize = sizeof(props);
    props.bIsOffload = FALSE;
    props.eCategory = AudioCategory_Media;
    props.Options = AUDCLNT_STREAMOPTIONS_NONE;
    require(c2->SetClientProperties(&props), "SetClientProperties (Media, non-RAW)");
    WAVEFORMATEX* alternative = nullptr;
    HRESULT supported = c->IsFormatSupported(AUDCLNT_SHAREMODE_SHARED, request, &alternative);
    CoTaskMemFree(alternative);
    std::wprintf(L"Shared input %u channels mask 0x%lx, support HRESULT=0x%08lx\n", channels, mask(*request), static_cast<unsigned long>(supported));
    if (supported != S_OK) throw std::runtime_error("Exact requested shared float format not supported; no fallback.");
    Event event;
    require(c->Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
        1000000, 0, request, nullptr), "Initialize shared layout");
    require(c->SetEventHandle(event.value), "SetEventHandle");
    UINT32 size = 0;
    require(c->GetBufferSize(&size), "GetBufferSize");
    if (!size) throw std::runtime_error("Zero buffer size.");
    ComPtr<IAudioRenderClient> render;
    require(c->GetService(IID_PPV_ARGS(&render)), "GetService render");
    BYTE* initial = nullptr;
    require(render->GetBuffer(size, &initial), "Initial buffer");
    require(render->ReleaseBuffer(size, AUDCLNT_BUFFERFLAGS_SILENT), "Initial silence");
    const UINT32 slot = rate * 2;
    const UINT32 tone = rate;
    const UINT32 ramp = rate / 100;
    const UINT32 total = channels * slot;
    const wchar_t* labels[] = {L"Front left",L"Front right",L"Center",L"LFE",
        L"Back left",L"Back right",L"Side left",L"Side right"};
    std::wprintf(L"Shared MEDIA stream, non-RAW. %u seconds, one channel at a time, -36 dBFS peak.\n", channels * 2);
    std::fflush(stdout);
    require(c->Start(), "Start shared layout");
    AudioStop stop{c.Get()};
    UINT32 written = 0, last = 8;
    while (written < total && !InterlockedCompareExchange(&stopped,0,0)) {
        const DWORD wait = WaitForSingleObject(event.value, 2000);
        if (wait != WAIT_OBJECT_0) throw std::runtime_error("Audio render event timeout/failure");
        UINT32 padding = 0;
        require(c->GetCurrentPadding(&padding), "GetCurrentPadding");
        if (padding > size) throw std::runtime_error("Invalid render padding");
        const UINT32 frames = (std::min)(size - padding, total - written);
        if (!frames) continue;
        BYTE* data = nullptr;
        require(render->GetBuffer(frames, &data), "GetBuffer");
        auto* samples = reinterpret_cast<float*>(data);
        for (UINT32 i=0; i<frames; ++i) {
            const UINT32 ch = (written+i)/slot, p = (written+i)%slot;
            if (ch != last) {
                std::wprintf(L"%u/%u: %ls\n", ch+1, channels, labels[ch]);
                std::fflush(stdout);
                last = ch;
            }
            float sample = 0.0f;
            if (p < tone) {
                const double envelope = (std::min)(1.0, static_cast<double>((std::min)(p,tone-1-p))/ramp);
                const double hz = ch == 3 ? 80.0 : 440.0;
                sample = static_cast<float>(0.015 * envelope * std::sin(6.283185307179586 * hz * p / rate));
            }
            for (UINT32 j=0; j<channels; ++j) samples[channels*i+j] = j == ch ? sample : 0.0f;
        }
        require(render->ReleaseBuffer(frames,0), "ReleaseBuffer");
        written += frames;
    }
    // Drain queued samples without an unbounded wait.
    for (unsigned i=0; i<100 && !InterlockedCompareExchange(&stopped,0,0); ++i) {
        UINT32 padding = 0;
        require(c->GetCurrentPadding(&padding), "Drain padding");
        if (!padding) break;
        Sleep(20);
    }
    std::wprintf(L"Submitted %u frames at %u Hz. Report which of the %u tones were audible.\n",written,rate,channels);
    return written == total ? 0 : 3;
}

// Unique active DGX endpoints only; refuse ambiguity instead of playing on
// the system default or capturing a different microphone.
ComPtr<IMMDevice> unique_dgx(IMMDeviceEnumerator* enumerator, EDataFlow flow) {
    ComPtr<IMMDeviceCollection> devices;
    require(enumerator->EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE, &devices), "Enumerate DGX endpoints");
    UINT count = 0;
    require(devices->GetCount(&count), "Endpoint count");
    ComPtr<IMMDevice> selected;
    for (UINT i = 0; i < count; ++i) {
        auto d = device(devices.Get(), i);
        if (name(d.Get()).find(L"Xonar DGX Rust") == std::wstring::npos) continue;
        if (selected) throw std::runtime_error("Multiple DGX endpoints; cannot select safely.");
        selected = d;
    }
    if (!selected) throw std::runtime_error("No active Xonar DGX Rust endpoint.");
    return selected;
}

struct ProcessHandle {
    HANDLE value;
    explicit ProcessHandle(DWORD pid) : value(OpenProcess(SYNCHRONIZE, FALSE, pid)) {
        if (!value) throw std::runtime_error("Control panel process unavailable.");
    }
    ~ProcessHandle() { CloseHandle(value); }
};

ComPtr<IAudioMeterInformation> endpoint_meter(IMMDeviceEnumerator* e, EDataFlow flow) {
    try {
        auto d = unique_dgx(e, flow);
        ComPtr<IAudioMeterInformation> meter;
        require(d->Activate(__uuidof(IAudioMeterInformation), CLSCTX_ALL, nullptr,
            reinterpret_cast<void**>(meter.GetAddressOf())), "Endpoint meter");
        return meter;
    } catch (...) { return {}; }
}
double endpoint_peak(IAudioMeterInformation* meter) {
    float peak = 0;
    if (!meter || FAILED(meter->GetPeakValue(&peak)) || !std::isfinite(peak)) return -1.0;
    return (std::min)(1.0, (std::max)(0.0, double(peak)));
}
int meters(IMMDeviceEnumerator* e, DWORD parent) {
    ProcessHandle owner(parent);
    auto render = endpoint_meter(e, eRender), capture = endpoint_meter(e, eCapture);
    unsigned tick = 0;
    for (;;) {
        if ((tick++ % 10) == 0) {
            if (!render) render = endpoint_meter(e, eRender);
            if (!capture) capture = endpoint_meter(e, eCapture);
        }
        const double r = endpoint_peak(render.Get()), c = endpoint_peak(capture.Get());
        if (r < 0) render.Reset();
        if (c < 0) capture.Reset();
        std::printf("METER %.6f %.6f\n", r, c);
        std::fflush(stdout);
        const DWORD wait = WaitForSingleObject(owner.value, 100);
        if (wait == WAIT_OBJECT_0) return 0;
        if (wait != WAIT_TIMEOUT) return 3;
    }
}

WAVEFORMATEXTENSIBLE stereo_float_format(UINT32 rate) {
    WAVEFORMATEXTENSIBLE f{};
    f.Format.wFormatTag = WAVE_FORMAT_EXTENSIBLE;
    f.Format.nChannels = 2;
    f.Format.nSamplesPerSec = rate;
    f.Format.nBlockAlign = 8;
    f.Format.nAvgBytesPerSec = rate * 8;
    f.Format.wBitsPerSample = 32;
    f.Format.cbSize = 22;
    f.Samples.wValidBitsPerSample = 32;
    f.dwChannelMask = 3;
    f.SubFormat = ieeeFloat;
    return f;
}
Frame capture_frame(const float* pcm, UINT channels) noexcept {
    const auto clean = [](float x) {
        return std::isfinite(x) ? std::clamp(x, -1.0f, 1.0f) : 0.0f;
    };
    if (!pcm) return {};
    return {clean(pcm[0]), clean(pcm[channels == 1 ? 0 : 1])};
}
// Decode the actual shared capture mix, including PCM used by some
// Windows endpoint configurations. PCM24 in 32-bit slots is left-aligned.
enum class MicEncoding { Float32, Pcm16, Pcm24, Pcm32 };
MicEncoding mic_encoding(const WAVEFORMATEX& f) {
    if (f.nChannels < 1 || f.nChannels > 2 || f.nSamplesPerSec < 8000 ||
        f.nSamplesPerSec > 96000 || f.nBlockAlign != f.nChannels * (f.wBitsPerSample / 8))
        throw std::runtime_error("Unsupported microphone layout/rate.");
    static const GUID pcm = {1,0,0x0010,{0x80,0,0,0xaa,0,0x38,0x9b,0x71}};
    bool isFloat = f.wFormatTag == WAVE_FORMAT_IEEE_FLOAT;
    bool isPcm = f.wFormatTag == WAVE_FORMAT_PCM;
    unsigned valid = f.wBitsPerSample;
    if (f.wFormatTag == WAVE_FORMAT_EXTENSIBLE && f.cbSize >= 22) {
        const auto& ext = reinterpret_cast<const WAVEFORMATEXTENSIBLE&>(f);
        isFloat = ext.SubFormat == ieeeFloat;
        isPcm = ext.SubFormat == pcm;
        valid = ext.Samples.wValidBitsPerSample;
    }
    if (isFloat && f.wBitsPerSample == 32 && valid == 32) return MicEncoding::Float32;
    if (isPcm && f.wBitsPerSample == 16 && valid == 16) return MicEncoding::Pcm16;
    if (isPcm && f.wBitsPerSample == 24 && valid == 24) return MicEncoding::Pcm24;
    if (isPcm && f.wBitsPerSample == 32 && (valid == 24 || valid == 32)) return MicEncoding::Pcm32;
    throw std::runtime_error("Unsupported microphone sample encoding.");
}
float mic_sample(const BYTE* p, MicEncoding encoding) noexcept {
    if (!p) return 0.0f;
    if (encoding == MicEncoding::Float32) {
        float v; std::memcpy(&v,p,4);
        return std::isfinite(v) ? std::clamp(v,-1.0f,1.0f) : 0.0f;
    }
    if (encoding == MicEncoding::Pcm16) {
        int16_t v; std::memcpy(&v,p,2); return float(v)/32768.0f;
    }
    if (encoding == MicEncoding::Pcm24) {
        const int32_t v = int32_t(p[0]) + (int32_t(p[1]) << 8) +
            (int32_t(p[2]) << 16);
        return float(v >= 0x800000 ? v - 0x1000000 : v)/8388608.0f;
    }
    int32_t v; std::memcpy(&v,p,4); return float(double(v)/2147483648.0);
}
Frame mic_frame(const BYTE* p, const WAVEFORMATEX& f, MicEncoding encoding) noexcept {
    if (!p) return {};
    const float l = mic_sample(p,encoding);
    return {l, f.nChannels == 1 ? l : mic_sample(p + f.wBitsPerSample/8,encoding)};
}
void init_mic_render(IAudioClient* play, Event& event, UINT32 rate, UINT32& size, REFERENCE_TIME duration = 1000000) {
    auto f = stereo_float_format(rate);
    require(play->Initialize(AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM |
        AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, duration, 0, &f.Format, nullptr),
        "Initialize DGX microphone return");
    require(play->SetEventHandle(event.value), "Microphone return event");
    require(play->GetBufferSize(&size), "Microphone return buffer size");
    if (!size || size > 32768) throw std::runtime_error("Unsupported microphone return buffer.");
}
void replay_mic(IMMDeviceEnumerator* e, const std::vector<Frame>& recorded, UINT32 rate, UINT level) {
    auto output = unique_dgx(e, eRender);
    auto play = client(output.Get());
    Event event;
    UINT32 size = 0;
    init_mic_render(play.Get(), event, rate, size);
    ComPtr<IAudioRenderClient> render;
    require(play->GetService(IID_PPV_ARGS(&render)), "Microphone replay service");
    const float gain = float(level) * 0.0025f; // maximum -12.04 dB diagnostic attenuation
    BYTE* initial = nullptr;
    require(render->GetBuffer(size, &initial), "Initial replay buffer");
    require(render->ReleaseBuffer(size, AUDCLNT_BUFFERFLAGS_SILENT), "Initial replay silence");
    require(play->Start(), "Start microphone replay");
    AudioStop stop{play.Get()};
    const ULONGLONG deadline = GetTickCount64() + 10000;
    size_t cursor = 0;
    while (cursor < recorded.size()) {
        if (GetTickCount64() >= deadline || WaitForSingleObject(event.value, 1000) != WAIT_OBJECT_0)
            throw std::runtime_error("Microphone replay timed out.");
        UINT32 padding = 0;
        require(play->GetCurrentPadding(&padding), "Replay padding");
        if (padding > size) throw std::runtime_error("Invalid replay padding.");
        const UINT32 frames = static_cast<UINT32>((std::min)(size_t(size - padding), recorded.size() - cursor));
        if (!frames) continue;
        BYTE* data = nullptr;
        require(render->GetBuffer(frames, &data), "Replay buffer");
        auto* samples = reinterpret_cast<float*>(data);
        for (UINT32 i = 0; i < frames; ++i) {
            samples[2*i] = recorded[cursor+i][0] * gain;
            samples[2*i+1] = recorded[cursor+i][1] * gain;
        }
        require(render->ReleaseBuffer(frames, 0), "Replay release");
        cursor += frames;
    }
    for (unsigned i = 0; i < 100; ++i) {
        UINT32 padding = 0;
        require(play->GetCurrentPadding(&padding), "Replay drain");
        if (!padding) return;
        Sleep(20);
    }
    throw std::runtime_error("Microphone replay did not drain.");
}

// Live mic monitoring: 30 s maximum, no files, stereo shared-mode return,
// bounded ring, no feedback cancellation or claim of hardware sidetone.
int monitor_mic(IMMDeviceEnumerator* e, UINT level, DWORD parent) {
    ProcessHandle owner(parent);
    auto input = unique_dgx(e, eCapture), output = unique_dgx(e, eRender);
    auto cap = client(input.Get()), play = client(output.Get());
    auto f = mix(cap.Get());
    const auto encoding = mic_encoding(*f);
    Event ce, pe;
    require(cap->Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
        200000, 0, f.get(), nullptr), "Initialize monitor capture");
    require(cap->SetEventHandle(ce.value), "Monitor capture event");
    UINT32 size = 0;
    // Match the capture stream clock rate; the shared render engine converts
    // to the active DGX mix rate/format (including the virtual 7.1 endpoint).
    init_mic_render(play.Get(), pe, f->nSamplesPerSec, size, 200000);
    ComPtr<IAudioCaptureClient> capture;
    ComPtr<IAudioRenderClient> render;
    require(cap->GetService(IID_PPV_ARGS(&capture)), "Monitor capture service");
    require(play->GetService(IID_PPV_ARGS(&render)), "Monitor render service");
    Queue q;
    const UINT32 lead = f->nSamplesPerSec / 100; // 10 ms, not 20 ms at every rate
    for (UINT32 i=0; i<lead; ++i) q.push({});
    BYTE* initial = nullptr;
    require(render->GetBuffer(size, &initial), "Monitor initial buffer");
    require(render->ReleaseBuffer(size, AUDCLNT_BUFFERFLAGS_SILENT), "Monitor initial silence");
    const float gain = float(level) * 0.0025f;
    UINT64 under = 0, over = 0, captured = 0, rendered = 0;
    double peak = 0.0, sum = 0.0;
    Mmcss mmcss;
    require(cap->Start(), "Start monitor capture");
    AudioStop cs{cap.Get()};
    require(play->Start(), "Start monitor render");
    AudioStop ps{play.Get()};
    HANDLE handles[] = {owner.value, ce.value, pe.value};
    const ULONGLONG deadline = GetTickCount64() + 30000;
    ULONGLONG nextReport = GetTickCount64() + 1000;
    std::printf("MIC_MONITOR_STARTED rate=%u capture_channels=%u render_buffer=%u\n", f->nSamplesPerSec, f->nChannels, size);
    std::fflush(stdout);
    while (GetTickCount64() < deadline) {
        const DWORD event = WaitForMultipleObjects(3, handles, FALSE, 10);
        if (event == WAIT_OBJECT_0) break;
        // Poll on timeout too, so missing event notifications cannot silently
        // prevent the host from servicing otherwise available WASAPI packets.
        if (event != WAIT_TIMEOUT && event != WAIT_OBJECT_0+1 && event != WAIT_OBJECT_0+2)
            throw std::runtime_error("Monitor wait failed.");
        UINT32 n = 0;
        require(capture->GetNextPacketSize(&n), "Monitor packet");
        while (n && GetTickCount64() < deadline) {
            BYTE* bytes = nullptr; UINT32 frames = 0; DWORD flags = 0;
            require(capture->GetBuffer(&bytes, &frames, &flags, nullptr, nullptr), "Monitor capture buffer");
            const auto* pcm = (flags & AUDCLNT_BUFFERFLAGS_SILENT) ? nullptr : bytes;
            for (UINT32 i=0; i<frames; ++i) {
                Frame frame = mic_frame(pcm ? pcm + size_t(i)*f->nBlockAlign : nullptr, *f, encoding);
                for (float v : frame) {
                    peak = (std::max)(peak, std::abs(double(v)));
                    sum += double(v)*v;
                }
                if (!q.push(frame)) {
                    Frame stale{}; q.pop(stale); q.push(frame); ++over;
                }
            }
            captured += frames;
            require(capture->ReleaseBuffer(frames), "Monitor capture release");
            require(capture->GetNextPacketSize(&n), "Monitor next packet");
        }
        UINT32 padding = 0;
        require(play->GetCurrentPadding(&padding), "Monitor render padding");
        if (padding > size) throw std::runtime_error("Invalid monitor padding.");
        UINT32 available = size-padding;
        if (available) {
            BYTE* bytes = nullptr;
            require(render->GetBuffer(available, &bytes), "Monitor render buffer");
            auto* pcm = reinterpret_cast<float*>(bytes);
            for (UINT32 i=0; i<available; ++i) {
                Frame frame{};
                if (!q.pop(frame)) ++under;
                pcm[i*2] = frame[0]*gain; pcm[i*2+1] = frame[1]*gain;
            }
            require(render->ReleaseBuffer(available, 0), "Monitor render release");
            rendered += available;
        }
        const auto now = GetTickCount64();
        if (now >= nextReport) {
            std::printf("MIC_MONITOR_LIVE frames=%llu rendered=%llu peak=%.1f dBFS underflow=%llu overflow=%llu\n",
                captured, rendered, 20.0*std::log10((std::max)(peak,1e-8)), under, over);
            std::fflush(stdout);
            nextReport = now + 1000;
        }
    }
    std::printf("MIC_MONITOR frames=%llu rendered=%llu peak=%.1f dBFS rms=%.1f dBFS underflow=%llu overflow=%llu\n",
        captured, rendered, 20.0*std::log10((std::max)(peak,1e-8)),
        20.0*std::log10((std::max)(captured ? std::sqrt(sum/(2.0*double(captured))) : 0.0,1e-8)), under, over);
    if (!captured || !rendered) return 3;
    if (peak < 0.0000316228) { std::puts("MIC_NO_SIGNAL: peak below -90 dBFS"); return 4; }
    return 0;
}

// Explicit operator-initiated measurement and optional RAM-only playback.
int test_mic(IMMDeviceEnumerator* enumerator, bool replay = false, UINT level = 50) {
    auto selected = unique_dgx(enumerator, eCapture);
    auto c = client(selected.Get());
    auto f = mix(c.Get());
    const auto encoding = mic_encoding(*f);
    Event event;
    require(c->Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
        1000000, 0, f.get(), nullptr), "Initialize microphone");
    require(c->SetEventHandle(event.value), "Microphone event");
    ComPtr<IAudioCaptureClient> capture;
    require(c->GetService(IID_PPV_ARGS(&capture)), "Capture service");
    require(c->Start(), "Start microphone");
    AudioStop stop{c.Get()};
    const ULONGLONG deadline = GetTickCount64() + 5000;
    UINT64 frames = 0, samples = 0, discontinuities = 0, near_full = 0;
    double sum = 0.0, peak = 0.0;
    const size_t max_frames = size_t(f->nSamplesPerSec) * 5;
    std::vector<Frame> recorded;
    if (replay) recorded.reserve(max_frames);
    while (GetTickCount64() < deadline) {
        const DWORD wait = WaitForSingleObject(event.value, 20);
        if (wait != WAIT_TIMEOUT && wait != WAIT_OBJECT_0) throw std::runtime_error("Microphone wait failed.");
        UINT32 next = 0;
        require(capture->GetNextPacketSize(&next), "Next microphone packet");
        while (next && GetTickCount64() < deadline) {
            BYTE* bytes = nullptr; UINT32 n = 0; DWORD flags = 0;
            require(capture->GetBuffer(&bytes, &n, &flags, nullptr, nullptr), "Microphone buffer");
            frames += n;
            const size_t total = size_t(n) * f->nChannels;
            samples += total;
            if (flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY) ++discontinuities;
            const BYTE* pcm = (flags & AUDCLNT_BUFFERFLAGS_SILENT) ? nullptr : bytes;
            for (UINT32 i=0; i<n; ++i) {
                const Frame frame = mic_frame(pcm ? pcm + size_t(i)*f->nBlockAlign : nullptr,*f,encoding);
                for (UINT j=0; j<f->nChannels; ++j) {
                    const double v=frame[j];
                    peak=(std::max)(peak,std::abs(v));
                    if (std::abs(v)>=0.999) ++near_full;
                    sum+=v*v;
                }
                if (replay && recorded.size()<max_frames) recorded.push_back(frame);
            }
            require(capture->ReleaseBuffer(n), "Release microphone packet");
            require(capture->GetNextPacketSize(&next), "Next microphone packet");
        }
    }
    require(c->Stop(), "Stop microphone capture");
    stop.client = nullptr;
    std::printf("MIC_TEST frames=%llu peak=%.1f dBFS rms=%.1f dBFS near_full=%llu discontinuities=%llu\n",
        frames, 20.0*std::log10((std::max)(peak,1e-8)),
        20.0*std::log10((std::max)(samples ? std::sqrt(sum/double(samples)) : 0.0,1e-8)),
        near_full, discontinuities);
    std::fflush(stdout);
    if (!frames) return 3;
    if (peak < 0.0000316228) { std::puts("MIC_NO_SIGNAL: peak below -90 dBFS; replay skipped"); return 4; }
    if (replay && !recorded.empty()) {
        std::puts("MIC_REPLAY"); std::fflush(stdout);
        replay_mic(enumerator, recorded, f->nSamplesPerSec, level);
    }
    return 0;
}

int run(IMMDevice* source, IMMDevice* sink, UINT seconds) {
    auto cap = client(source), play = client(sink);
    auto in = mix(cap.Get()), out = mix(play.Get());
    const UINT ch = in->nChannels;
    const DWORD m = mask(*in);
    if (!float48(*in) || !((ch == 6 && (m == 0x3f || m == 0x60f)) || (ch == 8 && m == 0x63f)))
        throw std::runtime_error("Source must already be configured as 5.1/7.1, float 48 kHz.");
    if (!float48(*out) || out->nChannels != 2 || mask(*out) != 3)
        throw std::runtime_error("Output must already be configured as stereo, float 48 kHz.");
    std::wprintf(L"Source: %ls\nHeadphones: %ls\n", name(source).c_str(), name(sink).c_str());
    Event ce, pe;
    require(cap->Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK, 0, 0, in.get(), nullptr), "Loopback initialize");
    require(play->Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, 0, 0, out.get(), nullptr), "Render initialize");
    require(cap->SetEventHandle(ce.value), "Capture event");
    require(play->SetEventHandle(pe.value), "Render event");
    UINT32 csize=0, psize=0;
    require(cap->GetBufferSize(&csize), "Capture size");
    require(play->GetBufferSize(&psize), "Render size");
    if (!csize || csize > 16384 || !psize || psize > 16384) throw std::runtime_error("Unsupported WASAPI buffer size");
    ComPtr<IAudioCaptureClient> capture;
    ComPtr<IAudioRenderClient> render;
    require(cap->GetService(IID_PPV_ARGS(&capture)), "Capture client");
    require(play->GetService(IID_PPV_ARGS(&render)), "Render client");
    Module dll;
    using GetFactory = HRESULT (WINAPI*)(REFCLSID, REFIID, void**);
    auto get = reinterpret_cast<GetFactory>(GetProcAddress(dll.value, "DllGetClassObject"));
    if (!get) throw std::runtime_error("APO factory missing");
    ComPtr<IClassFactory> factory;
    require(get(clsid, IID_PPV_ARGS(&factory)), "APO factory");
    ComPtr<IAudioProcessingObject> apo;
    require(factory->CreateInstance(nullptr, IID_PPV_ARGS(&apo)), "APO instance");
    ComPtr<IAudioProcessingObjectConfiguration> cfg;
    ComPtr<IAudioProcessingObjectRT> rt;
    require(apo.As(&cfg), "APO configuration");
    require(apo.As(&rt), "APO real time");
    APOInitBaseStruct init{sizeof(APOInitBaseStruct), clsid};
    require(apo->Initialize(sizeof(init), reinterpret_cast<BYTE*>(&init)), "APO initialize");
    Media im(ch, m), om(2, 3);
    APO_CONNECTION_DESCRIPTOR id{}, od{};
    id.pFormat=&im; od.pFormat=&om;
    id.u32MaxFrameCount=od.u32MaxFrameCount=csize;
    APO_CONNECTION_DESCRIPTOR* ip[]={&id}; APO_CONNECTION_DESCRIPTOR* op[]={&od};
    require(cfg->LockForProcess(1, ip, 1, op), "APO lock");
    struct Unlock { IAudioProcessingObjectConfiguration* p; ~Unlock(){ p->UnlockForProcess(); } } unlock{cfg.Get()};
    std::vector<Frame> stereo(csize);
    Queue queue;
    for (UINT i=0;i<Lead;++i) queue.push({});
    BYTE* initial=nullptr;
    require(render->GetBuffer(psize,&initial), "Initial render buffer");
    require(render->ReleaseBuffer(psize,AUDCLNT_BUFFERFLAGS_SILENT), "Initial render release");
    LARGE_INTEGER freq{}, begin{};
    QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&begin);
    UINT64 packets=0, captured=0, under=0, over=0, discontinuities=0, late=0, timeouts=0;
    double worst=0;
    Mmcss mmcss;
    require(cap->Start(),"Capture start");
    AudioStop cstop{cap.Get()};
    require(play->Start(),"Render start");
    AudioStop pstop{play.Get()};
    HANDLE handles[]={ce.value,pe.value};
    while (!InterlockedCompareExchange(&stopped,0,0)) {
        LARGE_INTEGER now{}; QueryPerformanceCounter(&now);
        if (now.QuadPart-begin.QuadPart >= freq.QuadPart*seconds) break;
        DWORD event = WaitForMultipleObjects(2, handles, FALSE, 500);
        if (event == WAIT_TIMEOUT) { ++timeouts; continue; }
        if (event != WAIT_OBJECT_0 && event != WAIT_OBJECT_0+1) throw std::runtime_error("Audio wait failed");
        // Drain capture before each render. Both endpoints retain their own clock.
        UINT32 n=0;
        require(capture->GetNextPacketSize(&n),"Next packet");
        while (n && !InterlockedCompareExchange(&stopped,0,0)) {
            BYTE* bytes=nullptr; DWORD flags=0; UINT32 frames=0;
            require(capture->GetBuffer(&bytes,&frames,&flags,nullptr,nullptr),"Capture buffer");
            if (frames>csize) { capture->ReleaseBuffer(frames); throw std::runtime_error("Capture packet exceeds capacity"); }
            if (flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY) ++discontinuities;
            APO_CONNECTION_PROPERTY src{}, dst{};
            src.pBuffer=reinterpret_cast<UINT_PTR>(bytes);
            src.u32ValidFrameCount=frames;
            src.u32BufferFlags=(flags & AUDCLNT_BUFFERFLAGS_SILENT)?BUFFER_SILENT:BUFFER_VALID;
            dst.pBuffer=reinterpret_cast<UINT_PTR>(stereo.data());
            APO_CONNECTION_PROPERTY* si[]={&src}; APO_CONNECTION_PROPERTY* so[]={&dst};
            LARGE_INTEGER a{},b{};
            QueryPerformanceCounter(&a);
            rt->APOProcess(1,si,1,so);
            QueryPerformanceCounter(&b);
            require(capture->ReleaseBuffer(frames),"Capture release");
            if (dst.u32ValidFrameCount!=frames || dst.u32BufferFlags==BUFFER_INVALID) throw std::runtime_error("APO rejected live buffer");
            double us=1e6*static_cast<double>(b.QuadPart-a.QuadPart)/freq.QuadPart;
            worst=(std::max)(worst,us);
            if (us>1e6*frames/Rate) ++late;
            ++packets; captured+=frames;
            for (UINT i=0;i<frames;++i) {
                Frame f=dst.u32BufferFlags==BUFFER_SILENT?Frame{}:stereo[i];
                // Conservative diagnostic attenuation, not a production gain setting.
                f[0]*=0.25f; f[1]*=0.25f;
                if (!queue.push(f)) ++over;
            }
            require(capture->GetNextPacketSize(&n),"Next packet");
        }
        UINT32 padding=0;
        require(play->GetCurrentPadding(&padding),"Render padding");
        if (padding>psize) throw std::runtime_error("Invalid render padding");
        UINT32 available=psize-padding;
        if (available) {
            BYTE* data=nullptr;
            require(render->GetBuffer(available,&data),"Render buffer");
            auto* floats=reinterpret_cast<float*>(data);
            for (UINT i=0;i<available;++i) {
                Frame f{};
                if (!queue.pop(f)) ++under;
                floats[2*i]=f[0]; floats[2*i+1]=f[1];
            }
            require(render->ReleaseBuffer(available,0),"Render release");
        }
    }
    std::fprintf(stderr, "Live packets=%llu frames=%llu DSP max=%.1f us late=%llu discontinuities=%llu queue_underflow_frames=%llu queue_overflow_frames=%llu timeouts=%llu MMCSS=%s\n",
        packets,captured,worst,late,discontinuities,under,over,timeouts,mmcss.handle?"yes":"no");
    std::fputs("Diagnostic only: separate clocks can drift. Queue counts are not measured end-to-end latency.\n", stderr);
    return packets ? 0 : 3;
}
}
// Deliberate, silent exclusive-mode format trial. Not a measurement of
// effective analog bit depth, and no endpoint settings are changed.
int probe_pcm(IMMDevice* d, UINT channels, UINT valid, UINT32 rate) {
    auto f = native_pcm(rate, channels, valid);
    const UINT bits = f.Format.wBitsPerSample;
    auto c = client(d);
    const HRESULT support = c->IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, &f.Format, nullptr);
    if (support != S_OK) {
        std::printf("Exclusive format not accepted: 0x%08lx\n", static_cast<unsigned long>(support));
        return 3;
    }
    require(c->Initialize(AUDCLNT_SHAREMODE_EXCLUSIVE, 0, 1000000, 0, &f.Format, nullptr),
        "Initialize exclusive PCM");
    UINT32 frames = 0;
    require(c->GetBufferSize(&frames), "PCM buffer size");
    if (!frames || frames > rate) throw std::runtime_error("Unexpected probe buffer size.");
    REFERENCE_TIME reported = 0;
    const HRESULT latency = c->GetStreamLatency(&reported);
    ComPtr<IAudioRenderClient> render;
    require(c->GetService(IID_PPV_ARGS(&render)), "PCM render service");
    BYTE* bytes = nullptr;
    require(render->GetBuffer(frames, &bytes), "PCM initial buffer");
    require(render->ReleaseBuffer(frames, AUDCLNT_BUFFERFLAGS_SILENT), "PCM silence");
    require(c->Start(), "Start silent PCM trial");
    AudioStop stop{c.Get()};
    Sleep(20);
    require(c->Stop(), "Stop silent PCM trial");
    stop.client = nullptr;
    std::printf("PCM trial: %u Hz, %u ch, %u valid / %u container bits, %u frames; opened and started with silence\n",
        rate, channels, valid, bits, frames);
    if (SUCCEEDED(latency)) std::printf("Reported maximum stream latency %.3f ms (not measured)\n", reported / 10000.0);
    return 0;
}

int wmain(int argc, wchar_t** argv) {
    try {
        if (argc==2 && !std::wcscmp(argv[1],L"--self-test")) {
            Queue q; Frame f{};
            for (UINT i=0;i<Capacity;++i) if (!q.push({float(i),-float(i)})) return 1;
            if (q.push({})) return 1;
            for (UINT i=0;i<Capacity;++i) if (!q.pop(f)||f[0]!=float(i)||f[1]!=-float(i)) return 1;
            if (q.pop(f)||f!=Frame{}||!q.push({1,2})||!q.pop(f)||f!=Frame{1,2}) return 1;
            const auto format = stereo_float_format(48000);
            if (format.Format.nAvgBytesPerSec != 384000 || mask(format.Format) != 3 || !float48(format.Format)) return 1;
            const auto format96 = stereo_float_format(96000);
            if (!float_native(format96.Format) || float48(format96.Format) ||
                format96.Format.nAvgBytesPerSec != 768000) return 1;
            for (UINT32 rate : {48000u,96000u}) {
                for (UINT channels : {2u,8u}) {
                    for (UINT valid : {16u,24u}) {
                        const auto pcm = native_pcm(rate,channels,valid);
                        const UINT bytes = valid == 24 ? 4 : 2;
                        if (pcm.Format.nSamplesPerSec != rate || pcm.Format.nChannels != channels ||
                            pcm.Samples.wValidBitsPerSample != valid || pcm.Format.wBitsPerSample != bytes*8 ||
                            pcm.Format.nBlockAlign != channels*bytes || pcm.Format.nAvgBytesPerSec != rate*channels*bytes ||
                            pcm.dwChannelMask != (channels==8 ? 0x63f : 3)) return 1;
                    }
                }
            }
            bool badRateRejected = false;
            try { (void)native_pcm(44100,2,24); } catch (const std::runtime_error&) { badRateRejected = true; }
            if (!badRateRejected) return 1;
            const float mono[] = {0.5f};
            const float stereo[] = {2.0f, -2.0f};
            if (capture_frame(mono,1) != Frame{0.5f,0.5f} ||
                capture_frame(stereo,2) != Frame{1.0f,-1.0f} ||
                capture_frame(nullptr,2) != Frame{}) return 1;
            const BYTE pcm16[] = {0,0x40,0,0xc0};
            const BYTE pcm24[] = {0,0,0x40,0,0,0xc0};
            const BYTE pcm32[] = {0,0,0,0x40,0,0,0,0xc0};
            WAVEFORMATEX mic{};
            mic.wFormatTag=WAVE_FORMAT_PCM; mic.nChannels=2; mic.nSamplesPerSec=44100;
            mic.wBitsPerSample=16; mic.nBlockAlign=4;
            if (mic_frame(pcm16,mic,mic_encoding(mic))!=Frame{0.5f,-0.5f}) return 1;
            mic.wBitsPerSample=24; mic.nBlockAlign=6;
            if (mic_frame(pcm24,mic,mic_encoding(mic))!=Frame{0.5f,-0.5f}) return 1;
            mic.wBitsPerSample=32; mic.nBlockAlign=8;
            if (mic_frame(pcm32,mic,mic_encoding(mic))!=Frame{0.5f,-0.5f}) return 1;
            if (mic_frame(nullptr,mic,mic_encoding(mic))!=Frame{}) return 1;
            Module dll;
            if (!GetProcAddress(dll.value,"DllGetClassObject")) return 1;
            std::puts("Live host queue and DLL loading: OK");
            return 0;
        }
        ComScope com;
        ComPtr<IMMDeviceEnumerator> enumerator;
        require(CoCreateInstance(__uuidof(MMDeviceEnumerator),nullptr,CLSCTX_ALL,IID_PPV_ARGS(&enumerator)),"Endpoint enumerator");
        if (argc==2 && !std::wcscmp(argv[1],L"--test-mic")) return test_mic(enumerator.Get());
        if (argc==3 && !std::wcscmp(argv[1],L"--replay-mic")) return test_mic(enumerator.Get(), true, number(argv[2],100));
        if (argc==3 && !std::wcscmp(argv[1],L"--meters")) return meters(enumerator.Get(), number(argv[2],MAXDWORD));
        if (argc==4 && !std::wcscmp(argv[1],L"--monitor-mic")) return monitor_mic(enumerator.Get(), number(argv[2],100), number(argv[3],MAXDWORD));
        ComPtr<IMMDeviceCollection> devices;
        require(enumerator->EnumAudioEndpoints(eRender,DEVICE_STATE_ACTIVE,&devices),"Enumerate outputs");
        UINT count=0; require(devices->GetCount(&count),"Endpoint count");
        if (argc==1 || (argc==2&&!std::wcscmp(argv[1],L"--list"))) { list(devices.Get(),count); return 0; }
        if ((argc==5 || argc==6) && !std::wcscmp(argv[1],L"--probe-pcm")) {
            if (!count) throw std::runtime_error("No active endpoints");
            return probe_pcm(device(devices.Get(),number(argv[2],count-1)).Get(),
                number(argv[3],8),number(argv[4],24),argc==6 ? number(argv[5],96000) : Rate);
        }
        if (argc==3 && (!std::wcscmp(argv[1],L"--test-71") || !std::wcscmp(argv[1],L"--test-stereo-on-71"))) {
            if (!count) throw std::runtime_error("No active endpoints");
            SetConsoleCtrlHandler(stop_handler,TRUE);
            return test_shared_layout(device(devices.Get(),number(argv[2],count-1)).Get(),
                !std::wcscmp(argv[1],L"--test-stereo-on-71"));
        }
        if (argc!=4 || count<2) { std::puts("Usage: DgxLive.exe SOURCE_INDEX OUTPUT_INDEX SECONDS (1..120). Use --list first; --probe-pcm INDEX CHANNELS VALID_BITS [48000|96000] is a silent exclusive trial; --test-71 INDEX plays quiet 7.1 tones at the configured 48/96 kHz; --test-stereo-on-71 INDEX requests stereo on the 7.1 endpoint; --test-mic measures capture; --replay-mic LEVEL replays five seconds from RAM; --monitor-mic LEVEL PARENT_PID returns audio for at most 30 seconds; --meters PARENT_PID reads endpoint peaks."); return 2; }
        UINT a=number(argv[1],count-1),b=number(argv[2],count-1),seconds=number(argv[3],120);
        if (a==b||!seconds) throw std::runtime_error("Distinct source and output required.");
        SetConsoleCtrlHandler(stop_handler,TRUE);
        return run(device(devices.Get(),a).Get(),device(devices.Get(),b).Get(),seconds);
    } catch (const std::exception& e) { std::fprintf(stderr,"%s\n",e.what()); return 1; }
}
