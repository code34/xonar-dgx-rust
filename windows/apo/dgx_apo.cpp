// Experimental SFX. No self-registration or endpoint modification.
#include <windows.h>
#include <mmreg.h>
#include <ks.h>
#include <ksmedia.h>
#include <audioenginebaseapo.h>
#include <audiomediatype.h>
#include <new>
#include <memory>
#include <cstring>
#include "dgx_apo_ffi.h"
#include "dgx_profiles.h"

namespace {
const GUID kClass = {0x87a9fa55, 0x136b, 0x4e77, {0x93,0x33,0x27,0xd3,0x97,0xaa,0x61,0x06}};
const GUID kFloat = {3,0,0x0010,{0x80,0,0,0xaa,0,0x38,0x9b,0x71}};
volatile LONG g_objects = 0;
volatile LONG g_locks = 0;

bool format(IAudioMediaType* type, UNCOMPRESSEDAUDIOFORMAT& f, bool input) noexcept {
    if (!type || FAILED(type->GetUncompressedAudioFormat(&f)) ||
        f.guidFormatType != kFloat || f.dwBytesPerSampleContainer != 4 ||
        f.dwValidBitsPerSample != 32 || f.fFramesPerSecond != 48000.0f)
        return false;
    if (f.dwSamplesPerFrame == 2) return f.dwChannelMask == 3;
    return (input && f.dwSamplesPerFrame == 6 && (f.dwChannelMask == 0x3f || f.dwChannelMask == 0x60f)) ||
        (f.dwSamplesPerFrame == 8 && f.dwChannelMask == 0x63f);
}

class DgxApo final : public IAudioProcessingObject,
                     public IAudioProcessingObjectRT,
                     public IAudioProcessingObjectConfiguration,
                     public IAudioSystemEffects2 {
    volatile LONG refs_ = 1;
    DgxContext* context_ = nullptr;
    std::unique_ptr<float[]> silence_;
    std::unique_ptr<float[]> stereo_;
    UINT32 channels_ = 0;
    UINT32 output_channels_ = 0;
    UINT32 capacity_ = 0;
    bool initialized_ = false;
    bool locked_ = false;
    bool discovery_only_ = false;
    bool raw_mode_ = false;

    void clear() noexcept {
        dgx_apo_destroy(context_);
        context_ = nullptr;
        silence_.reset();
        stereo_.reset();
        channels_ = output_channels_ = capacity_ = 0;
        locked_ = false;
    }

    HRESULT negotiate(IAudioMediaType* opposite, IAudioMediaType* requested,
                      IAudioMediaType** supported, bool input) noexcept {
        if (!supported) return E_POINTER;
        *supported = nullptr;
        UNCOMPRESSEDAUDIOFORMAT a{}, b{};
        if (!format(requested, a, input) ||
            (opposite && !format(opposite, b, !input)))
            return APOERR_FORMAT_NOT_SUPPORTED;
        requested->AddRef();
        *supported = requested;
        return S_OK;
    }

public:
    DgxApo() noexcept { InterlockedIncrement(&g_objects); }
    ~DgxApo() { clear(); InterlockedDecrement(&g_objects); }
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void** out) override {
        if (!out) return E_POINTER;
        *out = nullptr;
        if (iid == __uuidof(IUnknown) || iid == __uuidof(IAudioProcessingObject))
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
        AddRef();
        return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return InterlockedIncrement(&refs_); }
    ULONG STDMETHODCALLTYPE Release() override {
        ULONG n = InterlockedDecrement(&refs_);
        if (!n) delete this;
        return n;
    }
    HRESULT STDMETHODCALLTYPE Initialize(UINT32 size, BYTE* data) override {
        if (initialized_) return E_UNEXPECTED;
        if (size < sizeof(APOInitBaseStruct) || !data) return E_INVALIDARG;
        APOInitBaseStruct header{};
        std::memcpy(&header, data, sizeof(header));
        if (header.cbSize != size || header.clsid != kClass) return E_INVALIDARG;
        // Windows 8.1+ supplies processing mode and discovery-only context.
        // Base initialization remains supported by the standalone test host.
        if (size == sizeof(APOInitSystemEffects2)) {
            APOInitSystemEffects2 init{};
            std::memcpy(&init, data, sizeof(init));
            raw_mode_ = init.AudioProcessingMode == AUDIO_SIGNALPROCESSINGMODE_RAW;
            discovery_only_ = init.InitializeForDiscoveryOnly != FALSE;
        } else if (size != sizeof(APOInitBaseStruct) && size != sizeof(APOInitSystemEffects)) {
            return E_INVALIDARG;
        }
        initialized_ = true;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE GetEffectsList(LPGUID* effects, UINT* count, HANDLE event) override {
        // The configured effects are immutable for this instance. There are
        // no changes to notify; the caller retains ownership of its handle.
        (void)event;
        if (!effects || !count) return E_POINTER;
        *effects = nullptr;
        *count = 0;
        if (!initialized_) return E_UNEXPECTED;
        if (raw_mode_) return S_OK;
        auto list = static_cast<GUID*>(CoTaskMemAlloc(sizeof(GUID)));
        if (!list) return E_OUTOFMEMORY;
        *list = AUDIO_EFFECT_TYPE_VIRTUAL_HEADPHONES;
        *effects = list;
        *count = 1;
        return S_OK;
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
        if (!out) return E_POINTER;
        *out = nullptr;
        auto p = static_cast<APO_REG_PROPERTIES*>(CoTaskMemAlloc(sizeof(APO_REG_PROPERTIES)));
        if (!p) return E_OUTOFMEMORY;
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
        return S_OK;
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
        return locked_ ? S_OK : E_UNEXPECTED;
    }
    HRESULT STDMETHODCALLTYPE LockForProcess(UINT32 ni, APO_CONNECTION_DESCRIPTOR** in,
        UINT32 no, APO_CONNECTION_DESCRIPTOR** out) override {
        if (!initialized_ || locked_ || discovery_only_) return E_UNEXPECTED;
        // SFX is not registered for RAW. Do not silently process a RAW graph.
        if (raw_mode_) return APOERR_FORMAT_NOT_SUPPORTED;
        if (ni != 1 || no != 1 || !in || !out || !in[0] || !out[0]) return E_INVALIDARG;
        UNCOMPRESSEDAUDIOFORMAT a{}, b{};
        if (!format(in[0]->pFormat, a, true) || !format(out[0]->pFormat, b, false))
            return APOERR_FORMAT_NOT_SUPPORTED;
        UINT32 cap = in[0]->u32MaxFrameCount;
        if (!cap || cap > 16384 || out[0]->u32MaxFrameCount < cap) return E_INVALIDARG;
        const UINT32 ch = a.dwSamplesPerFrame;
        const UINT32 outputCh = b.dwSamplesPerFrame;
        std::unique_ptr<float[]> stereo;
        if (outputCh == 8) {
            stereo.reset(new (std::nothrow) float[cap * 2]{});
            if (!stereo) return E_OUTOFMEMORY;
        }
        if (ch != 2) {
            std::unique_ptr<float[]> zero(new (std::nothrow) float[cap * ch]{});
            if (!zero) return E_OUTOFMEMORY;
            const float gains[10]{};
            const auto* profile = ch == 6 ? kProfile51 : kProfile71;
            const size_t size = ch == 6 ? sizeof(kProfile51) : sizeof(kProfile71);
            context_ = dgx_apo_create(48000, ch, a.dwChannelMask, cap, profile, size, gains, 0.0f);
            if (!context_) return E_FAIL;
            silence_ = std::move(zero);
        }
        stereo_ = std::move(stereo);
        channels_ = ch;
        output_channels_ = outputCh;
        capacity_ = cap;
        locked_ = true;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE UnlockForProcess() override {
        if (!locked_) return E_UNEXPECTED;
        clear();
        return S_OK;
    }
    UINT32 STDMETHODCALLTYPE CalcInputFrames(UINT32 n) override { return n; }
    UINT32 STDMETHODCALLTYPE CalcOutputFrames(UINT32 n) override { return n; }

    void STDMETHODCALLTYPE APOProcess(UINT32 ni, APO_CONNECTION_PROPERTY** in,
        UINT32 no, APO_CONNECTION_PROPERTY** out) override {
        if (no != 1 || !out || !out[0]) return;
        auto& dst = *out[0];
        dst.u32ValidFrameCount = 0;
        dst.u32BufferFlags = BUFFER_INVALID;
        if (!locked_ || ni != 1 || !in || !in[0]) return;
        const auto& src = *in[0];
        const UINT32 n = src.u32ValidFrameCount;
        if (n > capacity_ || !dst.pBuffer ||
            (src.u32BufferFlags != BUFFER_VALID && src.u32BufferFlags != BUFFER_SILENT)) return;
        auto* output = reinterpret_cast<float*>(dst.pBuffer);
        auto* binaural = output_channels_ == 8 ? stereo_.get() : output;
        if (src.u32BufferFlags == BUFFER_VALID && !src.pBuffer) return;
        const auto* input = reinterpret_cast<const float*>(src.pBuffer);
        if (channels_ == 2) {
            if (src.u32BufferFlags == BUFFER_SILENT) {
                dst.u32BufferFlags = BUFFER_SILENT;
                dst.u32ValidFrameCount = n;
                return;
            }
            std::memmove(binaural, input, n * 2 * sizeof(float));
        } else {
            if (src.u32BufferFlags == BUFFER_SILENT) input = silence_.get();
            if (dgx_apo_process(context_, input, binaural, n) < 0) {
                dst.u32ValidFrameCount = n;
                dst.u32BufferFlags = BUFFER_SILENT;
                return;
            }
        }
        if (output_channels_ == 8) {
            // Preserve the game's 7.1 endpoint format while carrying only
            // the binaural pair. The virtual headphone DMA route mutes DAC1..3.
            for (UINT32 i = 0; i < n; ++i) {
                output[i * 8] = binaural[i * 2];
                output[i * 8 + 1] = binaural[i * 2 + 1];
                for (UINT32 j = 2; j < 8; ++j) output[i * 8 + j] = 0.0f;
            }
        }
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
        if (!out) return E_POINTER;
        *out = nullptr;
        if (outer) return CLASS_E_NOAGGREGATION;
        auto obj = new (std::nothrow) DgxApo();
        if (!obj) return E_OUTOFMEMORY;
        HRESULT hr = obj->QueryInterface(iid, out);
        obj->Release();
        return hr;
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
    if (clsid != kClass) return CLASS_E_CLASSNOTAVAILABLE;
    auto factory = new (std::nothrow) Factory();
    if (!factory) return E_OUTOFMEMORY;
    HRESULT hr = factory->QueryInterface(iid, out);
    factory->Release();
    return hr;
}
extern "C" HRESULT WINAPI DgxDllCanUnloadNow() {
    return InterlockedCompareExchange(&g_objects, 0, 0) == 0 &&
           InterlockedCompareExchange(&g_locks, 0, 0) == 0 ? S_OK : S_FALSE;
}
