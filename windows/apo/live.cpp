// Diagnostic user-mode host. Never changes endpoint settings or installs an APO.
#include "test_media.h"
#include <mmdeviceapi.h>
#include <audioclient.h>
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
bool float48(const WAVEFORMATEX& f) {
    return f.nSamplesPerSec == Rate && f.wBitsPerSample == 32
        && f.nBlockAlign == f.nChannels * 4 && f.nAvgBytesPerSec == Rate * f.nBlockAlign && mask(f);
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
// Read-only format probes: do not Initialize or Start an audio stream.
// An exclusive-mode refusal may also mean that the device is busy.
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
    }
    const GUID pcm = {1,0,0x0010,{0x80,0,0,0xaa,0,0x38,0x9b,0x71}};
    for (UINT16 channels : {UINT16(2),UINT16(8)}) {
        for (UINT16 bits : {UINT16(16),UINT16(32)}) {
            WAVEFORMATEXTENSIBLE candidate{};
            candidate.Format.wFormatTag = WAVE_FORMAT_EXTENSIBLE;
            candidate.Format.nChannels = channels;
            candidate.Format.nSamplesPerSec = Rate;
            candidate.Format.wBitsPerSample = bits;
            candidate.Format.nBlockAlign = static_cast<WORD>(channels * (bits / 8));
            candidate.Format.nAvgBytesPerSec = Rate * candidate.Format.nBlockAlign;
            candidate.Format.cbSize = 22;
            candidate.Samples.wValidBitsPerSample = bits == 32 ? 24 : 16;
            candidate.dwChannelMask = channels == 8 ? 0x63f : 3;
            candidate.SubFormat = pcm;
            WAVEFORMATEX* alternative = nullptr;
            const HRESULT shared = c->IsFormatSupported(AUDCLNT_SHAREMODE_SHARED,
                &candidate.Format, &alternative);
            CoTaskMemFree(alternative);
            const HRESULT exclusive = c->IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE,
                &candidate.Format, nullptr);
            std::wprintf(L"   PCM %u ch %u/%u bits: shared=0x%08lx exclusive=0x%08lx\n",
                channels, candidate.Samples.wValidBitsPerSample, bits,
                static_cast<unsigned long>(shared), static_cast<unsigned long>(exclusive));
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
            report_formats(d.Get(), c.Get());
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
int wmain(int argc, wchar_t** argv) {
    try {
        if (argc==2 && !std::wcscmp(argv[1],L"--self-test")) {
            Queue q; Frame f{};
            for (UINT i=0;i<Capacity;++i) if (!q.push({float(i),-float(i)})) return 1;
            if (q.push({})) return 1;
            for (UINT i=0;i<Capacity;++i) if (!q.pop(f)||f[0]!=float(i)||f[1]!=-float(i)) return 1;
            if (q.pop(f)||f!=Frame{}||!q.push({1,2})||!q.pop(f)||f!=Frame{1,2}) return 1;
            Module dll;
            if (!GetProcAddress(dll.value,"DllGetClassObject")) return 1;
            std::puts("Live host queue and DLL loading: OK");
            return 0;
        }
        ComScope com;
        ComPtr<IMMDeviceEnumerator> enumerator;
        require(CoCreateInstance(__uuidof(MMDeviceEnumerator),nullptr,CLSCTX_ALL,IID_PPV_ARGS(&enumerator)),"Endpoint enumerator");
        ComPtr<IMMDeviceCollection> devices;
        require(enumerator->EnumAudioEndpoints(eRender,DEVICE_STATE_ACTIVE,&devices),"Enumerate outputs");
        UINT count=0; require(devices->GetCount(&count),"Endpoint count");
        if (argc==1 || (argc==2&&!std::wcscmp(argv[1],L"--list"))) { list(devices.Get(),count); return 0; }
        if (argc!=4 || count<2) { std::puts("Usage: DgxLive.exe SOURCE_INDEX OUTPUT_INDEX SECONDS (1..120). Use --list first."); return 2; }
        UINT a=number(argv[1],count-1),b=number(argv[2],count-1),seconds=number(argv[3],120);
        if (a==b||!seconds) throw std::runtime_error("Distinct source and output required.");
        SetConsoleCtrlHandler(stop_handler,TRUE);
        return run(device(devices.Get(),a).Get(),device(devices.Get(),b).Get(),seconds);
    } catch (const std::exception& e) { std::fprintf(stderr,"%s\n",e.what()); return 1; }
}
