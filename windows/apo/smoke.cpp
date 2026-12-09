#include <windows.h>
#include <mmreg.h>
#include <ks.h>
#include <ksmedia.h>
#include <audioenginebaseapo.h>
#include <audiomediatype.h>
#include <cstdio>
#include <cmath>
#include <cstring>
#include <initializer_list>
#include <cwchar>
#include <string>

static const GUID clsid = {0xb71d4a28,0x7c95,0x4b5f,{0x9a,0x2e,0xd1,0xc6,0x0f,0x88,0x43,0xab}};
static const GUID ieeeFloat = {3,0,0x0010,{0x80,0,0,0xaa,0,0x38,0x9b,0x71}};
#define CHECK(x) do { if (!(x)) { std::fprintf(stderr, "Failed: %s (%d)\n", #x, __LINE__); return 1; } } while (0)

class Media final : public IAudioMediaType {
    ULONG refs = 1;
    UNCOMPRESSEDAUDIOFORMAT fmt{};
    WAVEFORMATEXTENSIBLE wave{};
public:
    Media(DWORD ch, DWORD mask, DWORD rate = 48000) {
        fmt.guidFormatType = ieeeFloat;
        fmt.dwSamplesPerFrame = ch;
        fmt.dwBytesPerSampleContainer = 4;
        fmt.dwValidBitsPerSample = 32;
        fmt.fFramesPerSecond = static_cast<float>(rate);
        fmt.dwChannelMask = mask;
        wave.Format.wFormatTag = WAVE_FORMAT_EXTENSIBLE;
        wave.Format.nChannels = static_cast<WORD>(ch);
        wave.Format.nSamplesPerSec = rate;
        wave.Format.wBitsPerSample = 32;
        wave.Format.nBlockAlign = static_cast<WORD>(ch * 4);
        wave.Format.nAvgBytesPerSec = rate * ch * 4;
        wave.Format.cbSize = 22;
        wave.Samples.wValidBitsPerSample = 32;
        wave.dwChannelMask = mask;
        wave.SubFormat = ieeeFloat;
    }
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** out) override {
        if (!out) return E_POINTER;
        *out = nullptr;
        if (iid != __uuidof(IUnknown) && iid != __uuidof(IAudioMediaType)) return E_NOINTERFACE;
        *out = static_cast<IAudioMediaType*>(this);
        AddRef();
        return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return ++refs; }
    ULONG STDMETHODCALLTYPE Release() override { return --refs; }
    HRESULT STDMETHODCALLTYPE IsCompressedFormat(BOOL* p) override {
        if (!p) return E_POINTER;
        *p = FALSE;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE IsEqual(IAudioMediaType*, DWORD*) override { return E_NOTIMPL; }
    const WAVEFORMATEX* STDMETHODCALLTYPE GetAudioFormat() override { return &wave.Format; }
    HRESULT STDMETHODCALLTYPE GetUncompressedAudioFormat(UNCOMPRESSEDAUDIOFORMAT* out) override {
        if (!out) return E_POINTER;
        *out = fmt;
        return S_OK;
    }
};

// The audio engine may supply a controlling unknown. Reproduce the COM
// identity and lifetime contract without any system registry changes.
class AggregateHost final : public IUnknown {
public:
    ULONG refs = 1;
    IUnknown* inner = nullptr;
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** out) override {
        if (!out) return E_POINTER;
        *out = nullptr;
        if (iid == __uuidof(IUnknown)) {
            *out = static_cast<IUnknown*>(this);
            AddRef();
            return S_OK;
        }
        return inner ? inner->QueryInterface(iid, out) : E_NOINTERFACE;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return ++refs; }
    ULONG STDMETHODCALLTYPE Release() override { return --refs; }
};

int wmain(int argc, wchar_t** argv) {
    // Diagnostic only: load the exact installed DLL in this ordinary process,
    // without COM registration, injection or changes to protected audio.
    wchar_t full[32768]{};
    const wchar_t* file = argc == 2 ? argv[1] : L".\\DgxApo.dll";
    if (argc > 2) { std::puts("Usage: DgxApoSmoke.exe [absolute installed DLL path]"); return 2; }
    DWORD n = GetFullPathNameW(file, 32768, full, nullptr);
    if (!n || n >= 32768) { std::fprintf(stderr,"Invalid DLL path: %lu\n",GetLastError()); return 1; }
    std::wprintf(L"Loading exact DLL: %ls\n",full);
    HMODULE dll = LoadLibraryExW(full, nullptr, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!dll) { std::fprintf(stderr,"LoadLibraryExW Win32 error: %lu\n",GetLastError()); return 1; }
    std::puts("LoadLibraryExW: OK");
    using GetFactory = HRESULT (WINAPI*)(REFCLSID, REFIID, void**);
    using CanUnload = HRESULT (WINAPI*)();
    auto get = reinterpret_cast<GetFactory>(GetProcAddress(dll, "DllGetClassObject"));
    auto unload = reinterpret_cast<CanUnload>(GetProcAddress(dll, "DllCanUnloadNow"));
    CHECK(get && unload && unload() == S_OK);
    IClassFactory* factory = nullptr;
    HRESULT hr = get(clsid, __uuidof(IClassFactory), reinterpret_cast<void**>(&factory));
    std::printf("DllGetClassObject HRESULT=0x%08lx\n",static_cast<unsigned long>(hr));
    CHECK(SUCCEEDED(hr) && factory);
    {
        AggregateHost host;
        void* rejected = nullptr;
        CHECK(factory->CreateInstance(&host, __uuidof(IAudioProcessingObject),
            &rejected) == CLASS_E_NOAGGREGATION && !rejected);
        CHECK(host.refs == 1);
        CHECK(factory->CreateInstance(&host, __uuidof(IUnknown),
            reinterpret_cast<void**>(&host.inner)) == S_OK && host.inner);
        CHECK(host.refs == 1);
        CHECK(host.inner != static_cast<IUnknown*>(&host));
        IUnknown* innerIdentity = nullptr;
        CHECK(host.inner->QueryInterface(__uuidof(IUnknown),
            reinterpret_cast<void**>(&innerIdentity)) == S_OK);
        CHECK(innerIdentity == host.inner && host.refs == 1);
        innerIdentity->Release();
        IAudioProcessingObject* apo = nullptr;
        CHECK(host.QueryInterface(__uuidof(IAudioProcessingObject),
            reinterpret_cast<void**>(&apo)) == S_OK && apo && host.refs == 2);
        IUnknown* identity = nullptr;
        CHECK(apo->QueryInterface(__uuidof(IUnknown),
            reinterpret_cast<void**>(&identity)) == S_OK);
        CHECK(identity == static_cast<IUnknown*>(&host) && host.refs == 3);
        identity->Release();
        IAudioProcessingObjectRT* rt = nullptr;
        CHECK(apo->QueryInterface(__uuidof(IAudioProcessingObjectRT),
            reinterpret_cast<void**>(&rt)) == S_OK && host.refs == 3);
        APOInitSystemEffects2 init{};
        init.APOInit.cbSize = sizeof(init);
        init.APOInit.clsid = clsid;
        init.AudioProcessingMode = AUDIO_SIGNALPROCESSINGMODE_MEDIA;
        CHECK(apo->Initialize(sizeof(init), reinterpret_cast<BYTE*>(&init)) == S_OK);
        rt->Release();
        apo->Release();
        CHECK(host.refs == 1);
        IUnknown* inner = host.inner;
        host.inner = nullptr;
        CHECK(inner->Release() == 0);
        CHECK(host.refs == 1);
        std::puts("COM aggregation identity and lifetime: OK");
    }
    // Exercise the real Windows initialization structures in addition to
    // the base structure used by the standalone processing test.
    for (const GUID& mode : {AUDIO_SIGNALPROCESSINGMODE_DEFAULT,
                            AUDIO_SIGNALPROCESSINGMODE_MEDIA,
                            AUDIO_SIGNALPROCESSINGMODE_MOVIE,
                            AUDIO_SIGNALPROCESSINGMODE_RAW}) {
        IAudioProcessingObject* apo = nullptr;
        CHECK(SUCCEEDED(factory->CreateInstance(nullptr, __uuidof(IAudioProcessingObject),
            reinterpret_cast<void**>(&apo))));
        IAudioSystemEffects2* fx = nullptr;
        CHECK(SUCCEEDED(apo->QueryInterface(__uuidof(IAudioSystemEffects2),
            reinterpret_cast<void**>(&fx))));
        IAudioSystemEffects* fx1 = nullptr;
        CHECK(SUCCEEDED(fx->QueryInterface(__uuidof(IAudioSystemEffects),
            reinterpret_cast<void**>(&fx1))));
        fx1->Release();
        GUID* effects = nullptr;
        UINT count = 0;
        CHECK(FAILED(fx->GetEffectsList(&effects, &count, nullptr)));
        APOInitSystemEffects2 init{};
        init.APOInit.cbSize = sizeof(init);
        init.APOInit.clsid = clsid;
        init.AudioProcessingMode = mode;
        init.InitializeForDiscoveryOnly = TRUE;
        CHECK(SUCCEEDED(apo->Initialize(sizeof(init), reinterpret_cast<BYTE*>(&init))));
        CHECK(SUCCEEDED(fx->GetEffectsList(&effects, &count, nullptr)));
        if (mode == AUDIO_SIGNALPROCESSINGMODE_RAW) {
            CHECK(count == 0 && !effects);
        } else {
            CHECK(count == 1 && effects && effects[0] == AUDIO_EFFECT_TYPE_VIRTUAL_HEADPHONES);
        }
        CoTaskMemFree(effects);
        IAudioProcessingObjectConfiguration* cfg = nullptr;
        CHECK(SUCCEEDED(apo->QueryInterface(__uuidof(IAudioProcessingObjectConfiguration),
            reinterpret_cast<void**>(&cfg))));
        CHECK(FAILED(cfg->LockForProcess(0, nullptr, 0, nullptr)));
        cfg->Release();
        fx->Release();
        apo->Release();
        std::puts("Windows APOInitSystemEffects2 discovery: OK");
    }
    for (UINT32 rate : {48000u,96000u}) {
    for (UINT32 channels : {2u, 6u, 8u}) {
      for (UINT32 outputChannels : {2u, 8u}) {
        IAudioProcessingObject* apo = nullptr;
        CHECK(SUCCEEDED(factory->CreateInstance(nullptr, __uuidof(IAudioProcessingObject),
            reinterpret_cast<void**>(&apo))));
        IAudioProcessingObjectConfiguration* cfg = nullptr;
        IAudioProcessingObjectRT* rt = nullptr;
        CHECK(SUCCEEDED(apo->QueryInterface(__uuidof(IAudioProcessingObjectConfiguration),
            reinterpret_cast<void**>(&cfg))));
        CHECK(SUCCEEDED(apo->QueryInterface(__uuidof(IAudioProcessingObjectRT),
            reinterpret_cast<void**>(&rt))));
        APOInitSystemEffects2 init{};
        init.APOInit.cbSize = sizeof(init);
        init.APOInit.clsid = clsid;
        init.AudioProcessingMode = AUDIO_SIGNALPROCESSINGMODE_MEDIA;
        hr = apo->Initialize(sizeof(init), reinterpret_cast<BYTE*>(&init));
        std::printf("Initialize %u -> %u HRESULT=0x%08lx\n",channels,outputChannels,static_cast<unsigned long>(hr));
        CHECK(SUCCEEDED(hr));
        Media input(channels, channels == 2 ? 3 : channels == 6 ? 0x3f : 0x63f,rate);
        Media output(outputChannels, outputChannels == 8 ? 0x63f : 3,rate), bad(2, 3, 44100);
        Media mismatch(outputChannels,outputChannels==8?0x63f:3,rate==48000?96000:48000);
        CHECK(apo->IsOutputFormatSupported(&input,&mismatch,nullptr)==APOERR_FORMAT_NOT_SUPPORTED);
        IAudioMediaType* supported = nullptr;
        // Exact-support probes need not request an output media-type pointer.
        CHECK(apo->IsInputFormatSupported(&output, &input, nullptr) == S_OK);
        Media frontWide(8, 0xff,rate); // FLC/FRC is not the supported side pair
        CHECK(apo->IsInputFormatSupported(&output, &frontWide, nullptr) == APOERR_FORMAT_NOT_SUPPORTED);
        CHECK(apo->IsOutputFormatSupported(&input, &output, nullptr) == S_OK);
        CHECK(apo->IsInputFormatSupported(nullptr, &input, nullptr) == S_OK);
        CHECK(apo->IsOutputFormatSupported(nullptr, &output, nullptr) == S_OK);
        IAudioMediaType* unchanged = &input;
        CHECK(apo->IsInputFormatSupported(&output, nullptr, &unchanged) == APOERR_FORMAT_NOT_SUPPORTED);
        CHECK(unchanged == &input);
        APO_REG_PROPERTIES* properties = nullptr;
        CHECK(apo->GetRegistrationProperties(&properties) == S_OK && properties);
        CHECK(properties->clsid == clsid && properties->u32NumAPOInterfaces == 1);
        CHECK(properties->iidAPOInterfaceList[0] == __uuidof(IAudioProcessingObject));
        CoTaskMemFree(properties);
        CHECK(apo->IsInputFormatSupported(&output, &input, &supported) == S_OK);
        CHECK(supported == &input);
        supported->Release();
        supported = nullptr;
        // A 44.1 kHz request can use the engine's offered 48 kHz media
        // type only when the layout is identical. Never collapse surround.
        if (channels == 2) {
            CHECK(apo->IsOutputFormatSupported(&input, &bad, &supported) == S_FALSE);
            CHECK(supported == &input);
            supported->Release();
        } else {
            CHECK(apo->IsOutputFormatSupported(&input, &bad, &supported) == APOERR_FORMAT_NOT_SUPPORTED);
            CHECK(!supported);
        }
        Media badInput(channels, channels == 2 ? 3 : channels == 6 ? 0x3f : 0x63f, 44100);
        supported = nullptr;
        if (channels == outputChannels) {
            CHECK(apo->IsInputFormatSupported(&output, &badInput, &supported) == S_FALSE);
            CHECK(supported == &output);
            supported->Release();
        } else {
            CHECK(apo->IsInputFormatSupported(&output, &badInput, &supported) == APOERR_FORMAT_NOT_SUPPORTED);
            CHECK(!supported);
        }
        // Confirm exact format negotiation still succeeds after suggestions.
        supported = nullptr;
        CHECK(apo->IsOutputFormatSupported(&input, &output, &supported) == S_OK);
        CHECK(supported == &output);
        supported->Release();
        APO_CONNECTION_DESCRIPTOR id{}, od{};
        id.pFormat = &input; id.u32MaxFrameCount = 96;
        od.pFormat = &output; od.u32MaxFrameCount = 96;
        APO_CONNECTION_DESCRIPTOR* ip[] = {&id};
        APO_CONNECTION_DESCRIPTOR* op[] = {&od};
        hr = cfg->LockForProcess(1, ip, 1, op);
        std::printf("LockForProcess HRESULT=0x%08lx\n",static_cast<unsigned long>(hr));
        CHECK(SUCCEEDED(hr));
        CHECK(FAILED(cfg->LockForProcess(1, ip, 1, op)));
        float samples[96*8]{}, result[96*8]{}, reference[96*8]{};
        for (UINT32 i=0; i<96*outputChannels; ++i) result[i] = 123.0f;
        samples[0] = 0.25f;
        APO_CONNECTION_PROPERTY src{}, dst{};
        src.pBuffer = reinterpret_cast<UINT_PTR>(samples);
        src.u32ValidFrameCount = 96; src.u32BufferFlags = BUFFER_VALID;
        dst.pBuffer = reinterpret_cast<UINT_PTR>(result);
        APO_CONNECTION_PROPERTY* si[] = {&src};
        APO_CONNECTION_PROPERTY* so[] = {&dst};
        rt->APOProcess(1, si, 1, so);
        CHECK(dst.u32ValidFrameCount == 96 && dst.u32BufferFlags == BUFFER_VALID);
        bool nonzero = false;
        for (UINT32 frame=0; frame<96; ++frame) {
            for (UINT32 ch=0; ch<outputChannels; ++ch) {
                float v=result[frame*outputChannels+ch];
                CHECK(std::isfinite(v) && std::abs(v)<=1.0f);
                if (ch>=2) CHECK(v==0.0f);
                nonzero |= v!=0;
            }
        }
        // The 96 kHz filters have longer sample delays. Continue the
        // response with zero input rather than requiring energy by 1 ms.
        if (rate==96000 && !nonzero) {
            std::memset(samples,0,sizeof(samples));
            for (unsigned block=0;block<8;++block) {
                rt->APOProcess(1,si,1,so);
                for (UINT32 i=0;i<96*outputChannels;++i) nonzero|=result[i]!=0;
            }
            CHECK(SUCCEEDED(apo->Reset()));samples[0]=0.25f;
            rt->APOProcess(1,si,1,so);
        }
        CHECK(nonzero);
        // Check every multichannel input independently, not only front-left.
        if (channels > 2) {
            for (UINT32 source=0; source<channels; ++source) {
                CHECK(SUCCEEDED(apo->Reset()));
                double energy = 0.0;
                for (unsigned block=0; block<8; ++block) {
                    std::memset(samples,0,sizeof(samples));
                    if (!block) samples[source]=0.25f;
                    rt->APOProcess(1,si,1,so);
                    CHECK(dst.u32ValidFrameCount==96 && dst.u32BufferFlags==BUFFER_VALID);
                    for (UINT32 frame=0; frame<96; ++frame) {
                        for (UINT32 ch=0; ch<outputChannels; ++ch) {
                            float v=result[frame*outputChannels+ch];
                            CHECK(std::isfinite(v) && std::abs(v)<=1.0f);
                            if (ch>=2) CHECK(v==0.0f);
                            energy+=double(v)*v;
                        }
                    }
                }
                std::printf("  Input %u stereo energy %.9g\n",source+1,energy);
                CHECK(energy>0.0);
            }
            CHECK(SUCCEEDED(apo->Reset()));
            std::memset(samples,0,sizeof(samples));
            samples[0]=0.25f;
            rt->APOProcess(1,si,1,so);
        }
        // Default surround now spatializes native stereo. A left-channel
        // impulse must reach both ears rather than pass through unchanged.
        if (channels == 2) {
            double left = 0.0, right = 0.0;
            for (UINT32 i=0; i<96; ++i) {
                left += double(result[i*outputChannels])*result[i*outputChannels];
                right += double(result[i*outputChannels+1])*result[i*outputChannels+1];
            }
            if (rate==96000) {
                std::memset(samples,0,sizeof(samples));
                for(unsigned block=0;block<8;++block){
                    rt->APOProcess(1,si,1,so);
                    for(UINT32 i=0;i<96;++i){left+=double(result[i*outputChannels])*result[i*outputChannels];right+=double(result[i*outputChannels+1])*result[i*outputChannels+1];}
                }
                CHECK(SUCCEEDED(apo->Reset())); samples[0]=0.25f;rt->APOProcess(1,si,1,so);
            }
            CHECK(left > 0.0 && right > 0.0);
            CHECK(result[0] != 0.25f || result[1] != 0.0f || right > 0.0);
        }
        std::memcpy(reference, result, sizeof(result));
        CHECK(SUCCEEDED(apo->Reset()));
        rt->APOProcess(1, si, 1, so);
        CHECK(std::memcmp(reference, result, sizeof(result)) == 0);
        src.u32BufferFlags = BUFFER_SILENT;
        src.pBuffer = 0;
        rt->APOProcess(1, si, 1, so);
        CHECK(dst.u32ValidFrameCount == 96);
        if (channels != 2) CHECK(dst.u32BufferFlags == BUFFER_VALID);
        src.u32ValidFrameCount = 97;
        rt->APOProcess(1, si, 1, so);
        CHECK(dst.u32ValidFrameCount == 0 && dst.u32BufferFlags == BUFFER_INVALID);
        CHECK(SUCCEEDED(cfg->UnlockForProcess()));
        rt->Release(); cfg->Release(); apo->Release();
        std::printf("APO COM smoke %u Hz %u -> %u channels: OK\n", rate,channels, outputChannels);
      }
    }
    }
    factory->Release();
    CHECK(unload() == S_OK);
    FreeLibrary(dll);
    return 0;
}
