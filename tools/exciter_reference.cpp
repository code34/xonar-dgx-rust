// Read-only endpoint inspection and fixed, quiet exclusive PCM reference.
// No registry writes, custom IOCTLs, APOs, or kernel driver installation.
#define NOMINMAX
#include <windows.h>
#include <mmdeviceapi.h>
#include <audioclient.h>
#include <endpointvolume.h>
#include <devicetopology.h>
#include <functiondiscoverykeys_devpkey.h>
#include <wrl/client.h>
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cwchar>
#include <cwctype>
#include <cstdlib>
#include <stdexcept>
#include <string>
#include <set>
#include <vector>
using Microsoft::WRL::ComPtr;
namespace {
constexpr UINT32 Rate=48000, Frames=Rate*5, Ramp=Rate/100;
constexpr double Peak=0.015848931924611134; // -36 dBFS, intentionally quiet
void check(HRESULT h,const char* s) {
    if (FAILED(h)) { std::fprintf(stderr,"%s: HRESULT 0x%08lx\n",s,(unsigned long)h); throw std::runtime_error(s); }
}
struct Com { Com(){check(CoInitializeEx(nullptr,COINIT_MULTITHREADED),"COM");} ~Com(){CoUninitialize();} };
struct Stop { IAudioClient* p; ~Stop(){if(p)p->Stop();} };
int16_t sample(UINT32 i) {
    if(i>=Frames) return 0;
    double ramp=std::min(1.0,double(std::min(i,Frames-1-i))/Ramp);
    return static_cast<int16_t>(std::lround(32767.0*Peak*ramp*std::sin(6.283185307179586*997.0*i/Rate)));
}
WAVEFORMATEX pcm() {
    WAVEFORMATEX f{}; f.wFormatTag=WAVE_FORMAT_PCM; f.nChannels=2;
    f.nSamplesPerSec=Rate; f.wBitsPerSample=16; f.nBlockAlign=4;
    f.nAvgBytesPerSec=Rate*4; return f;
}
std::wstring name(IMMDevice* d) {
    ComPtr<IPropertyStore> s; check(d->OpenPropertyStore(STGM_READ,&s),"endpoint properties");
    PROPVARIANT v{}; check(s->GetValue(PKEY_Device_FriendlyName,&v),"endpoint name");
    std::wstring n=v.vt==VT_LPWSTR&&v.pwszVal?v.pwszVal:L"(unknown)"; PropVariantClear(&v); return n;
}
ComPtr<IMMDevice> get(IMMDeviceCollection* ds,UINT i) {
    ComPtr<IMMDevice> d; check(ds->Item(i,&d),"endpoint index"); return d;
}
ComPtr<IAudioClient> client(IMMDevice* d) {
    ComPtr<IAudioClient> c; check(d->Activate(__uuidof(IAudioClient),CLSCTX_ALL,nullptr,reinterpret_cast<void**>(c.GetAddressOf())),"activate IAudioClient"); return c;
}
void info(IMMDevice* d) {
    std::wprintf(L"%ls\n",name(d).c_str());
    LPWSTR id=nullptr;
    if(SUCCEEDED(d->GetId(&id))) {std::wprintf(L"  ID: %ls\n",id); CoTaskMemFree(id);}
    ComPtr<IAudioEndpointVolume> v;
    if(SUCCEEDED(d->Activate(__uuidof(IAudioEndpointVolume),CLSCTX_ALL,nullptr,reinterpret_cast<void**>(v.GetAddressOf())))) {
        float db=0,scalar=0,min=0,max=0,step=0; DWORD hw=0; BOOL mute=FALSE;
        if(SUCCEEDED(v->GetMasterVolumeLevel(&db))&&SUCCEEDED(v->GetMasterVolumeLevelScalar(&scalar)))
            std::wprintf(L"  Master %.2f dB; scalar %.4f\n",db,scalar);
        if(SUCCEEDED(v->GetVolumeRange(&min,&max,&step))) std::wprintf(L"  Volume range %.2f..%.2f dB, step %.2f dB\n",min,max,step);
        if(SUCCEEDED(v->QueryHardwareSupport(&hw))) std::wprintf(L"  Endpoint hardware support 0x%lx (volume bit 1)\n",hw);
        if(SUCCEEDED(v->GetMute(&mute))) std::wprintf(L"  Mute: %ls\n",mute?L"yes":L"no");
    }
    auto c=client(d); auto f=pcm();
    std::wprintf(L"  Exclusive stereo PCM16/48k support: 0x%08lx\n",(unsigned long)c->IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE,&f,nullptr));
}
// Read only the documented control topology. No vendor IOCTLs, no
// setting changes, no playback. Only follow the selected render route.
void topology(IMMDevice* d) {
    info(d);
    ComPtr<IDeviceTopology> endpoint;
    check(d->Activate(__uuidof(IDeviceTopology),CLSCTX_ALL,nullptr,
        reinterpret_cast<void**>(endpoint.GetAddressOf())),"activate device topology");
    UINT count=0; check(endpoint->GetConnectorCount(&count),"connector count");
    std::vector<ComPtr<IPart>> pending;
    for(UINT i=0;i<count && i<64;++i) {
        ComPtr<IConnector> connector, peer;
        if(FAILED(endpoint->GetConnector(i,&connector)) ||
            FAILED(connector->GetConnectedTo(&peer))) continue;
        ComPtr<IPart> part;
        if(SUCCEEDED(peer.As(&part))) pending.push_back(part);
    }
    std::set<std::wstring> seen;
    UINT volumes=0,mutes=0,visited=0;
    while(!pending.empty() && visited<256) {
        auto part=pending.back(); pending.pop_back();
        LPWSTR global=nullptr, label=nullptr;
        if(FAILED(part->GetGlobalId(&global)) || !global) {
            CoTaskMemFree(global);
            continue;
        }
        const std::wstring id=global; CoTaskMemFree(global);
        if(!seen.insert(id).second) continue;
        ++visited;
        UINT local=0; GUID subtype{};
        part->GetLocalId(&local); part->GetSubType(&subtype);
        part->GetName(&label);
        wchar_t guid[40]{};
        StringFromGUID2(subtype,guid,40);
        std::wprintf(L"  PART local=0x%08x %ls subtype=%ls\n",local,
            label?label:L"(unnamed)",guid);
        CoTaskMemFree(label);
        // Activate only interfaces explicitly advertised by the part.
        UINT controls=0;
        if(SUCCEEDED(part->GetControlInterfaceCount(&controls))) {
            for(UINT i=0;i<controls && i<64;++i) {
                ComPtr<IControlInterface> control; GUID iid{};
                if(FAILED(part->GetControlInterface(i,&control)) ||
                    FAILED(control->GetIID(&iid))) continue;
                if(iid==__uuidof(IAudioVolumeLevel)) {
                    ComPtr<IAudioVolumeLevel> v;
                    HRESULT hr=part->Activate(CLSCTX_ALL,iid,
                        reinterpret_cast<void**>(v.GetAddressOf()));
                    if(FAILED(hr)) {
                        std::wprintf(L"    VOLUME read failed: 0x%08lx\n",(unsigned long)hr);
                        continue;
                    }
                    ++volumes;
                    UINT ch=0;
                    if(SUCCEEDED(v->GetChannelCount(&ch))) {
                        for(UINT j=0;j<ch && j<32;++j) {
                            float db=0,lo=0,hi=0,step=0;
                            const HRESULT level=v->GetLevel(j,&db);
                            const HRESULT range=v->GetLevelRange(j,&lo,&hi,&step);
                            if(SUCCEEDED(level)&&SUCCEEDED(range))
                                std::wprintf(L"    VOLUME ch=%u level=%.3f dB range=%.3f..%.3f step=%.3f\n",j,db,lo,hi,step);
                            else std::wprintf(L"    VOLUME ch=%u read failed: level=0x%08lx range=0x%08lx\n",j,(unsigned long)level,(unsigned long)range);
                        }
                    }
                } else if(iid==__uuidof(IAudioMute)) {
                    ComPtr<IAudioMute> m; BOOL muted=FALSE;
                    HRESULT hr=part->Activate(CLSCTX_ALL,iid,
                        reinterpret_cast<void**>(m.GetAddressOf()));
                    if(SUCCEEDED(hr)) hr=m->GetMute(&muted);
                    if(SUCCEEDED(hr)) { ++mutes; std::wprintf(L"    MUTE %ls\n",muted?L"on":L"off"); }
                    else std::wprintf(L"    MUTE read failed: 0x%08lx\n",(unsigned long)hr);
                }
            }
        }
        ComPtr<IPartsList> upstream;
        if(SUCCEEDED(part->EnumPartsIncoming(&upstream))) {
            UINT n=0;
            if(SUCCEEDED(upstream->GetCount(&n))) for(UINT i=0;i<n&&i<64&&pending.size()<256;++i) {
                ComPtr<IPart> p;
                if(SUCCEEDED(upstream->GetPart(i,&p))) pending.push_back(p);
            }
        }
    }
    std::wprintf(L"  TOPOLOGY SUMMARY: parts=%u volume_controls=%u mute_controls=%u; %ls\n",
        visited,volumes,mutes,pending.empty()?L"upstream walk complete":L"bounded walk incomplete");
    if(!visited) std::wprintf(L"  No connected adapter parts exposed; not evidence of no hardware controls.\n");
}
void stats() {
    double sum=0; int pk=0;
    for(UINT32 i=0;i<Frames;i++){int v=sample(i);pk=std::max(pk,std::abs(v));sum+=double(v)*v;}
    std::wprintf(L"Reference: 997 Hz, 5 seconds, PCM16 stereo, 48000 Hz, peak %.3f dBFS, RMS %.3f dBFS\n",20*std::log10(double(pk)/32768),10*std::log10(sum/Frames/(32768.0*32768)));
    if(pk>520||pk<510||sample(0)!=0||sample(Frames-1)!=0||sample(Frames)!=0) throw std::runtime_error("reference sample self-test failed");
}
void play(IMMDevice* d) {
    std::wstring lower=name(d);
    for(auto& c:lower)c=static_cast<wchar_t>(towlower(c));
    if(lower.find(L"xonar dgx")==std::wstring::npos) throw std::runtime_error("Refusing non-DGX endpoint");
    info(d); stats(); std::fflush(stdout);
    auto c=client(d); auto f=pcm();
    if(c->IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE,&f,nullptr)!=S_OK) throw std::runtime_error("Exact exclusive format unsupported; no shared fallback");
    check(c->Initialize(AUDCLNT_SHAREMODE_EXCLUSIVE,0,1000000,0,&f,nullptr),"exclusive Initialize");
    UINT32 size=0; check(c->GetBufferSize(&size),"buffer size");
    if(!size||size>Rate) throw std::runtime_error("Unexpected buffer size");
    ComPtr<IAudioRenderClient> r; check(c->GetService(IID_PPV_ARGS(&r)),"render service");
    UINT32 pos=0;
    auto fill=[&](UINT32 count) {
        BYTE* p=nullptr; check(r->GetBuffer(count,&p),"GetBuffer");
        auto* s=reinterpret_cast<int16_t*>(p);
        for(UINT32 i=0;i<count;++i){int16_t v=sample(pos+i);s[2*i]=v;s[2*i+1]=v;}
        check(r->ReleaseBuffer(count,0),"ReleaseBuffer"); pos+=count;
    };
    fill(size); check(c->Start(),"start"); Stop stop{c.Get()};
    ULONGLONG deadline=GetTickCount64()+10000;
    while(pos<Frames) {
        if(GetTickCount64()>deadline) throw std::runtime_error("exclusive stream timeout");
        UINT32 pad=0; check(c->GetCurrentPadding(&pad),"padding");
        if(pad>size) throw std::runtime_error("invalid padding");
        UINT32 n=std::min(size-pad,Frames-pos); if(n)fill(n); else Sleep(2);
    }
    for(unsigned i=0;i<500;++i){UINT32 p=0;check(c->GetCurrentPadding(&p),"drain");if(!p){std::wprintf(L"Submitted %u identical reference frames.\n",pos);return;}Sleep(2);}
    throw std::runtime_error("drain timeout");
}
}
int wmain(int argc,wchar_t** argv) {
    try {
        if(argc==2&&!wcscmp(argv[1],L"--self-test")){stats();return 0;}
        Com com; ComPtr<IMMDeviceEnumerator> en;
        check(CoCreateInstance(__uuidof(MMDeviceEnumerator),nullptr,CLSCTX_ALL,IID_PPV_ARGS(&en)),"enumerator");
        ComPtr<IMMDeviceCollection> ds;check(en->EnumAudioEndpoints(eRender,DEVICE_STATE_ACTIVE,&ds),"enumerate");
        UINT count=0;check(ds->GetCount(&count),"count");
        if(argc==2&&!wcscmp(argv[1],L"--list")){for(UINT i=0;i<count;++i){std::wprintf(L"[%u] ",i);info(get(ds.Get(),i).Get());}return 0;}
        if(argc==3&&(!wcscmp(argv[1],L"--tone")||!wcscmp(argv[1],L"--topology"))){
            wchar_t* end=nullptr;unsigned long i=wcstoul(argv[2],&end,10);
            if(!end||end==argv[2]||*end||i>=count)throw std::runtime_error("Invalid endpoint index");
            auto d=get(ds.Get(),static_cast<UINT>(i));
            if(!wcscmp(argv[1],L"--tone")) play(d.Get()); else topology(d.Get());
            return 0;
        }
        std::puts("Usage: DgxExciterReference.exe --list | --topology INDEX | --tone INDEX | --self-test. Exclusive mode may bypass Windows software volume; do not wear headphones on the first trial.");
        return 2;
    } catch(const std::exception& e){std::fprintf(stderr,"%s\n",e.what());return 1;}
}
