#pragma once
#include <windows.h>
#include <mmreg.h>
#include <audioenginebaseapo.h>
#include <audiomediatype.h>
#include <cstdio>
#include <cmath>
#include <cstring>
#include <initializer_list>

static const GUID clsid = {0x87a9fa55,0x136b,0x4e77,{0x93,0x33,0x27,0xd3,0x97,0xaa,0x61,0x06}};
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

