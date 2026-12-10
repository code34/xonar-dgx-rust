#include <initguid.h>
#include "wavert_miniport.h"
#include "wavert_stream.h"
#include <ksmedia.h>

namespace {
constexpr ULONG kPoolTag = 'wGxD';
#ifdef DGX_VIRTUAL_HEADPHONE
constexpr wchar_t kWaveReference[] = L"DgxVirtualWave";
constexpr wchar_t kTopologyReference[] = L"DgxVirtualTopology";
#else
constexpr wchar_t kWaveReference[] = L"Wave";
constexpr wchar_t kTopologyReference[] = L"Topology";
#endif

// Advertise the DGX's documented 2-channel headphone and 6-channel speaker
// modes. Rates are listed separately to avoid unsupported intermediate rates.
UCHAR NTAPI DgxRustRead8(PVOID Context, UCHAR Register)
{
    auto* adapter = static_cast<PDGX_ADAPTER_CONTEXT>(Context);
    UCHAR value = 0;
    (void)DgxPortRead8(adapter->PortBase, adapter->PortLength, Register, &value);
    return value;
}

ULONG NTAPI DgxRustRead32(PVOID Context, UCHAR Register)
{
    auto* adapter = static_cast<PDGX_ADAPTER_CONTEXT>(Context);
    ULONG value = 0;
    (void)DgxPortRead32(adapter->PortBase, adapter->PortLength, Register, &value);
    return value;
}

VOID NTAPI DgxRustWrite8(PVOID Context, UCHAR Register, UCHAR Value)
{
    auto* adapter = static_cast<PDGX_ADAPTER_CONTEXT>(Context);
    (void)DgxPortWrite8(adapter->PortBase, adapter->PortLength, Register, Value);
}

VOID NTAPI DgxRustWrite16(PVOID Context, UCHAR Register, USHORT Value)
{
    auto* adapter = static_cast<PDGX_ADAPTER_CONTEXT>(Context);
    (void)DgxPortWrite16(adapter->PortBase, adapter->PortLength, Register, Value);
}

VOID NTAPI DgxRustWrite32(PVOID Context, UCHAR Register, ULONG Value)
{
    auto* adapter = static_cast<PDGX_ADAPTER_CONTEXT>(Context);
    (void)DgxPortWrite32(adapter->PortBase, adapter->PortLength, Register, Value);
}

VOID NTAPI DgxRustDelayUs(PVOID Context, ULONG Duration)
{
    UNREFERENCED_PARAMETER(Context);
    KeStallExecutionProcessor(Duration);
}

VOID NTAPI DgxRustDelayMs(PVOID Context, ULONG Duration)
{
    UNREFERENCED_PARAMETER(Context);
    LARGE_INTEGER interval;
    interval.QuadPart = -static_cast<LONGLONG>(Duration) * 10000;
    (void)KeDelayExecutionThread(KernelMode, FALSE, &interval);
}

extern "C" DGX_REGISTER_IO_CALLBACKS DgxBuildRegisterIo(PDGX_ADAPTER_CONTEXT Context)
{
    return { Context, DgxRustRead8, DgxRustRead32, DgxRustWrite8,
             DgxRustWrite16, DgxRustWrite32, DgxRustDelayUs, DgxRustDelayMs };
}

#define DGX_PCM_RANGE(Channels, Bits, Rate) \
    { \
        {sizeof(KSDATARANGE_AUDIO), 0, 0, 0, STATICGUIDOF(KSDATAFORMAT_TYPE_AUDIO), \
         STATICGUIDOF(KSDATAFORMAT_SUBTYPE_PCM), STATICGUIDOF(KSDATAFORMAT_SPECIFIER_WAVEFORMATEX)}, \
        Channels, Bits, Bits, Rate, Rate \
    }

static KSDATARANGE_AUDIO g_DgxPcmRanges[] = {
    DGX_PCM_RANGE(2, 16, 44100),
    DGX_PCM_RANGE(2, 16, 48000),
    DGX_PCM_RANGE(2, 16, 96000),
    DGX_PCM_RANGE(2, 32, 44100),
    DGX_PCM_RANGE(2, 32, 48000),
    DGX_PCM_RANGE(2, 32, 96000),
    DGX_PCM_RANGE(6, 16, 44100),
    DGX_PCM_RANGE(6, 16, 48000),
    DGX_PCM_RANGE(6, 16, 96000),
    DGX_PCM_RANGE(6, 32, 44100),
    DGX_PCM_RANGE(6, 32, 48000),
    DGX_PCM_RANGE(6, 32, 96000)
#ifdef DGX_VIRTUAL_HEADPHONE
    , DGX_PCM_RANGE(8, 16, 48000)
    , DGX_PCM_RANGE(8, 32, 48000)
#endif
};

#undef DGX_PCM_RANGE

#ifdef DGX_VIRTUAL_HEADPHONE
// A dedicated headphone endpoint: 48 kHz stereo or virtual 7.1 only.
// Capture is independent, and the baseline build keeps physical 5.1.
// Prefer the eight-channel ranges for broad intersection requests.
// KS PCM range bit counts describe valid precision, not transport width.
// Retain the existing PortCls 16-bit stereo path; negotiate 24 valid bits
// explicitly in the 32-bit Oxygen DMA slots.
static KSDATARANGE_AUDIO g_DgxModeRanges[] = {
    {{sizeof(KSDATARANGE_AUDIO), KSDATARANGE_ATTRIBUTES, 0, 0,
        STATICGUIDOF(KSDATAFORMAT_TYPE_AUDIO), STATICGUIDOF(KSDATAFORMAT_SUBTYPE_PCM),
        STATICGUIDOF(KSDATAFORMAT_SPECIFIER_WAVEFORMATEX)}, 8, 24, 24, 48000, 48000},
    {{sizeof(KSDATARANGE_AUDIO), KSDATARANGE_ATTRIBUTES, 0, 0,
        STATICGUIDOF(KSDATAFORMAT_TYPE_AUDIO), STATICGUIDOF(KSDATAFORMAT_SUBTYPE_PCM),
        STATICGUIDOF(KSDATAFORMAT_SPECIFIER_WAVEFORMATEX)}, 8, 16, 16, 48000, 48000},
    {{sizeof(KSDATARANGE_AUDIO), KSDATARANGE_ATTRIBUTES, 0, 0,
        STATICGUIDOF(KSDATAFORMAT_TYPE_AUDIO), STATICGUIDOF(KSDATAFORMAT_SUBTYPE_PCM),
        STATICGUIDOF(KSDATAFORMAT_SPECIFIER_WAVEFORMATEX)}, 2, 24, 24, 48000, 48000},
    {{sizeof(KSDATARANGE_AUDIO), KSDATARANGE_ATTRIBUTES, 0, 0,
        STATICGUIDOF(KSDATAFORMAT_TYPE_AUDIO), STATICGUIDOF(KSDATAFORMAT_SUBTYPE_PCM),
        STATICGUIDOF(KSDATAFORMAT_SPECIFIER_WAVEFORMATEX)}, 2, 16, 16, 48000, 48000}, 
    {{sizeof(KSDATARANGE_AUDIO), KSDATARANGE_ATTRIBUTES, 0, 0,
        STATICGUIDOF(KSDATAFORMAT_TYPE_AUDIO), STATICGUIDOF(KSDATAFORMAT_SUBTYPE_PCM),
        STATICGUIDOF(KSDATAFORMAT_SPECIFIER_WAVEFORMATEX)}, 8, 24, 24, 96000, 96000},
    {{sizeof(KSDATARANGE_AUDIO), KSDATARANGE_ATTRIBUTES, 0, 0,
        STATICGUIDOF(KSDATAFORMAT_TYPE_AUDIO), STATICGUIDOF(KSDATAFORMAT_SUBTYPE_PCM),
        STATICGUIDOF(KSDATAFORMAT_SPECIFIER_WAVEFORMATEX)}, 8, 16, 16, 96000, 96000},
    {{sizeof(KSDATARANGE_AUDIO), KSDATARANGE_ATTRIBUTES, 0, 0,
        STATICGUIDOF(KSDATAFORMAT_TYPE_AUDIO), STATICGUIDOF(KSDATAFORMAT_SUBTYPE_PCM),
        STATICGUIDOF(KSDATAFORMAT_SPECIFIER_WAVEFORMATEX)}, 2, 24, 24, 96000, 96000},
    {{sizeof(KSDATARANGE_AUDIO), KSDATARANGE_ATTRIBUTES, 0, 0,
        STATICGUIDOF(KSDATAFORMAT_TYPE_AUDIO), STATICGUIDOF(KSDATAFORMAT_SUBTYPE_PCM),
        STATICGUIDOF(KSDATAFORMAT_SPECIFIER_WAVEFORMATEX)}, 2, 16, 16, 96000, 96000}
};
static KSATTRIBUTE g_DgxModeAttribute = {
    sizeof(KSATTRIBUTE), 0, STATICGUIDOF(KSATTRIBUTEID_AUDIOSIGNALPROCESSING_MODE)
};
static PKSATTRIBUTE g_DgxModeAttributes[] = { &g_DgxModeAttribute };
static KSATTRIBUTE_LIST g_DgxModeAttributeList = {
    RTL_NUMBER_OF(g_DgxModeAttributes), g_DgxModeAttributes
};
static PKSDATARANGE g_DgxPcmRangePointers[] = {
    reinterpret_cast<PKSDATARANGE>(&g_DgxModeRanges[0]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxModeAttributeList),
    reinterpret_cast<PKSDATARANGE>(&g_DgxModeRanges[1]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxModeAttributeList),
    reinterpret_cast<PKSDATARANGE>(&g_DgxModeRanges[2]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxModeAttributeList),
    reinterpret_cast<PKSDATARANGE>(&g_DgxModeRanges[3]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxModeAttributeList),
    reinterpret_cast<PKSDATARANGE>(&g_DgxModeRanges[4]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxModeAttributeList),
    reinterpret_cast<PKSDATARANGE>(&g_DgxModeRanges[5]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxModeAttributeList),
    reinterpret_cast<PKSDATARANGE>(&g_DgxModeRanges[6]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxModeAttributeList),
    reinterpret_cast<PKSDATARANGE>(&g_DgxModeRanges[7]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxModeAttributeList)
};
#else
static PKSDATARANGE g_DgxPcmRangePointers[] = {
    reinterpret_cast<PKSDATARANGE>(&g_DgxPcmRanges[0]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxPcmRanges[1]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxPcmRanges[2]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxPcmRanges[3]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxPcmRanges[4]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxPcmRanges[5]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxPcmRanges[6]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxPcmRanges[7]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxPcmRanges[8]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxPcmRanges[9]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxPcmRanges[10]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxPcmRanges[11])
};
#endif

static PKSDATARANGE g_DgxCapturePcmRangePointers[] = {
    reinterpret_cast<PKSDATARANGE>(&g_DgxPcmRanges[0]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxPcmRanges[1]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxPcmRanges[2]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxPcmRanges[3]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxPcmRanges[4]),
    reinterpret_cast<PKSDATARANGE>(&g_DgxPcmRanges[5])
};


static KSDATARANGE g_DgxAnalogBridgeRange = {
    sizeof(KSDATARANGE),
    0,
    0,
    0,
    STATICGUIDOF(KSDATAFORMAT_TYPE_AUDIO),
    STATICGUIDOF(KSDATAFORMAT_SUBTYPE_ANALOG),
    STATICGUIDOF(KSDATAFORMAT_SPECIFIER_NONE)
};
static PKSDATARANGE g_DgxAnalogBridgeRanges[] = {
    &g_DgxAnalogBridgeRange
};

static PCPIN_DESCRIPTOR g_DgxWavePins[] = {
    // Render stream pin.
    {
        1, 1, 0, nullptr,
        {
            0, nullptr, 0, nullptr,
            RTL_NUMBER_OF(g_DgxPcmRangePointers), g_DgxPcmRangePointers,
            KSPIN_DATAFLOW_IN, KSPIN_COMMUNICATION_SINK,
            &KSCATEGORY_AUDIO, nullptr, 0
        }
    },
    // Render bridge pin connected to the topology speaker path.
    {
        0, 0, 0, nullptr,
        {
            0, nullptr, 0, nullptr,
            RTL_NUMBER_OF(g_DgxAnalogBridgeRanges), g_DgxAnalogBridgeRanges,
            KSPIN_DATAFLOW_OUT, KSPIN_COMMUNICATION_NONE,
            &KSCATEGORY_AUDIO, nullptr, 0
        }
    },
    // Capture stream pin.
    {
        1, 1, 0, nullptr,
        {
            0, nullptr, 0, nullptr,
            RTL_NUMBER_OF(g_DgxCapturePcmRangePointers), g_DgxCapturePcmRangePointers,
            KSPIN_DATAFLOW_OUT, KSPIN_COMMUNICATION_SINK,
            &KSCATEGORY_AUDIO, nullptr, 0
        }
    },
    // Capture bridge pin connected to the topology microphone path.
    {
        0, 0, 0, nullptr,
        {
            0, nullptr, 0, nullptr,
            RTL_NUMBER_OF(g_DgxAnalogBridgeRanges), g_DgxAnalogBridgeRanges,
            KSPIN_DATAFLOW_IN, KSPIN_COMMUNICATION_NONE,
            &KSCATEGORY_AUDIO, nullptr, 0
        }
    }
};

static PCCONNECTION_DESCRIPTOR g_DgxWaveConnections[] = {
    { PCFILTER_NODE, 0, PCFILTER_NODE, 1 },
    { PCFILTER_NODE, 3, PCFILTER_NODE, 2 }
};

static PCFILTER_DESCRIPTOR g_DgxWaveFilterDescriptor = {
    0,
    nullptr,
    sizeof(PCPIN_DESCRIPTOR),
    RTL_NUMBER_OF(g_DgxWavePins),
    g_DgxWavePins,
    sizeof(PCNODE_DESCRIPTOR),
    0,
    nullptr,
    RTL_NUMBER_OF(g_DgxWaveConnections),
    g_DgxWaveConnections,
    0,
    nullptr
};

static PCPIN_DESCRIPTOR g_DgxTopologyPins[] = {
    // Playback bridge from the WaveRT filter.
    {
        0, 0, 0, nullptr,
        {
            0, nullptr, 0, nullptr,
            RTL_NUMBER_OF(g_DgxAnalogBridgeRanges), g_DgxAnalogBridgeRanges,
            KSPIN_DATAFLOW_IN, KSPIN_COMMUNICATION_NONE,
            &KSCATEGORY_AUDIO, nullptr, 0
        }
    },
    // Physical speaker output.
    {
        0, 0, 0, nullptr,
        {
            0, nullptr, 0, nullptr,
            RTL_NUMBER_OF(g_DgxAnalogBridgeRanges), g_DgxAnalogBridgeRanges,
            KSPIN_DATAFLOW_OUT, KSPIN_COMMUNICATION_NONE,
            &KSNODETYPE_SPEAKER, nullptr, 0
        }
    },
    // Physical microphone input (DGX default input route).
    {
        0, 0, 0, nullptr,
        {
            0, nullptr, 0, nullptr,
            RTL_NUMBER_OF(g_DgxAnalogBridgeRanges), g_DgxAnalogBridgeRanges,
            KSPIN_DATAFLOW_IN, KSPIN_COMMUNICATION_NONE,
            &KSNODETYPE_MICROPHONE, nullptr, 0
        }
    },
    // Capture bridge to the WaveRT filter.
    {
        0, 0, 0, nullptr,
        {
            0, nullptr, 0, nullptr,
            RTL_NUMBER_OF(g_DgxAnalogBridgeRanges), g_DgxAnalogBridgeRanges,
            KSPIN_DATAFLOW_OUT, KSPIN_COMMUNICATION_NONE,
            &KSCATEGORY_AUDIO, nullptr, 0
        }
    }
};

static PCCONNECTION_DESCRIPTOR g_DgxTopologyConnections[] = {
    { PCFILTER_NODE, 0, PCFILTER_NODE, 1 },
    { PCFILTER_NODE, 2, PCFILTER_NODE, 3 }
};

// Private bounded audio-control property; no raw register addresses exposed.
static const GUID kDgxLevelsProperty = {0xa3eb9481, 0x31a7, 0x4c58, {0xa7,0x2d,0x8c,0x55,0xd1,0x9a,0xf2,0x60}};
static NTSTATUS DgxLevelsProperty(PPCPROPERTY_REQUEST Request);
static PCPROPERTY_ITEM g_DgxLevelProperties[] = {
    { &kDgxLevelsProperty, 0, PCPROPERTY_ITEM_FLAG_GET | PCPROPERTY_ITEM_FLAG_SET |
        PCPROPERTY_ITEM_FLAG_BASICSUPPORT, DgxLevelsProperty },
    { &kDgxLevelsProperty, 1, PCPROPERTY_ITEM_FLAG_GET |
        PCPROPERTY_ITEM_FLAG_BASICSUPPORT, DgxLevelsProperty },
    { &kDgxLevelsProperty, 2, PCPROPERTY_ITEM_FLAG_GET | PCPROPERTY_ITEM_FLAG_SET |
        PCPROPERTY_ITEM_FLAG_BASICSUPPORT, DgxLevelsProperty },
    { &kDgxLevelsProperty, 3, PCPROPERTY_ITEM_FLAG_GET | PCPROPERTY_ITEM_FLAG_SET |
        PCPROPERTY_ITEM_FLAG_BASICSUPPORT, DgxLevelsProperty },
    { &kDgxLevelsProperty, 4, PCPROPERTY_ITEM_FLAG_GET | PCPROPERTY_ITEM_FLAG_SET |
        PCPROPERTY_ITEM_FLAG_BASICSUPPORT, DgxLevelsProperty },
    { &kDgxLevelsProperty, 5, PCPROPERTY_ITEM_FLAG_GET | PCPROPERTY_ITEM_FLAG_SET |
        PCPROPERTY_ITEM_FLAG_BASICSUPPORT, DgxLevelsProperty }
};
DEFINE_PCAUTOMATION_TABLE_PROP(g_DgxLevelsAutomation, g_DgxLevelProperties);

static PCFILTER_DESCRIPTOR g_DgxTopologyFilterDescriptor = {
    0,
    &g_DgxLevelsAutomation,
    sizeof(PCPIN_DESCRIPTOR),
    RTL_NUMBER_OF(g_DgxTopologyPins),
    g_DgxTopologyPins,
    sizeof(PCNODE_DESCRIPTOR),
    0,
    nullptr,
    RTL_NUMBER_OF(g_DgxTopologyConnections),
    g_DgxTopologyConnections,
    0,
    nullptr
};
}

class DgxAdapterUnknown final : public IAdapterPowerManagement {
public:
    explicit DgxAdapterUnknown(PDGX_ADAPTER_CONTEXT Context) noexcept
        : m_References(1), m_Context(Context) {}

    static void* operator new(size_t Size, POOL_FLAGS PoolFlags, ULONG Tag) noexcept
    {
        return ExAllocatePool2(PoolFlags, Size, Tag);
    }
    static void operator delete(void* Memory) noexcept
    {
        if (Memory != nullptr) {
            ExFreePoolWithTag(Memory, kPoolTag);
        }
    }
    static void operator delete(void* Memory, POOL_FLAGS PoolFlags, ULONG Tag) noexcept
    {
        UNREFERENCED_PARAMETER(PoolFlags);
        if (Memory != nullptr) {
            ExFreePoolWithTag(Memory, Tag);
        }
    }

    STDMETHODIMP QueryInterface(REFIID InterfaceId, PVOID* Object) override
    {
        if (Object == nullptr) {
            return STATUS_INVALID_PARAMETER;
        }
        *Object = nullptr;
        if (IsEqualGUIDAligned(InterfaceId, IID_IUnknown) ||
            IsEqualGUIDAligned(InterfaceId, IID_IAdapterPowerManagement)) {
            *Object = static_cast<IAdapterPowerManagement*>(this);
        } else {
            return STATUS_NOINTERFACE;
        }
        AddRef();
        return STATUS_SUCCESS;
    }
    STDMETHODIMP_(ULONG) AddRef() override
    {
        return static_cast<ULONG>(InterlockedIncrement(&m_References));
    }
    STDMETHODIMP_(ULONG) Release() override
    {
        const LONG references = InterlockedDecrement(&m_References);
        if (references == 0) {
            delete this;
            return 0;
        }
        return static_cast<ULONG>(references);
    }

    STDMETHODIMP_(NTSTATUS) QueryPowerChangeState(POWER_STATE NewStateQuery) override;
    STDMETHODIMP_(VOID) PowerChangeState(POWER_STATE NewState) override;
    STDMETHODIMP_(NTSTATUS) QueryDeviceCapabilities(
        PDEVICE_CAPABILITIES PowerDeviceCaps) override;

private:
    volatile LONG m_References;
    PDGX_ADAPTER_CONTEXT m_Context;
};

#pragma code_seg("PAGE")
STDMETHODIMP_(NTSTATUS) DgxAdapterUnknown::QueryPowerChangeState(POWER_STATE NewStateQuery)
{
    PAGED_CODE();
    if (NewStateQuery.DeviceState < PowerDeviceD0 ||
        NewStateQuery.DeviceState > PowerDeviceD3) {
        return STATUS_INVALID_PARAMETER;
    }
    return STATUS_SUCCESS;
}

STDMETHODIMP_(VOID) DgxAdapterUnknown::PowerChangeState(POWER_STATE NewState)
{
    PAGED_CODE();
    if (m_Context != nullptr) {
        (void)DgxAdapterPowerChangeState(m_Context, NewState.DeviceState);
    }
}

STDMETHODIMP_(NTSTATUS) DgxAdapterUnknown::QueryDeviceCapabilities(
    PDEVICE_CAPABILITIES PowerDeviceCaps)
{
    PAGED_CODE();
    return PowerDeviceCaps != nullptr
        ? STATUS_SUCCESS
        : STATUS_INVALID_PARAMETER;
}
#pragma code_seg()

class DgxTopologyMiniport final : public IMiniportTopology {
public:
    explicit DgxTopologyMiniport(PDGX_ADAPTER_CONTEXT Context) noexcept
        : m_References(1), m_UnknownAdapter(nullptr), m_Context(Context) {}

    NTSTATUS Levels(PPCPROPERTY_REQUEST request)
    {
        if (KeGetCurrentIrql() != PASSIVE_LEVEL || !m_Context)
            return STATUS_INVALID_DEVICE_STATE;
        if (!request->PropertyItem || request->PropertyItem->Id > 5)
            return STATUS_INVALID_PARAMETER;
        const bool snapshot = request->PropertyItem->Id == 1;
        const bool micSource = request->PropertyItem->Id == 2;
        const bool hpOutput = request->PropertyItem->Id == 3;
        const bool hpLevel = request->PropertyItem->Id == 4;
        const bool micGain = request->PropertyItem->Id == 5;
        if (request->Verb & KSPROPERTY_TYPE_BASICSUPPORT) {
            if (request->ValueSize == 0) {
                request->ValueSize = sizeof(ULONG);
                return STATUS_BUFFER_OVERFLOW;
            }
            if (!request->Value || request->ValueSize < sizeof(ULONG))
                return STATUS_BUFFER_TOO_SMALL;
            const ULONG flags = KSPROPERTY_TYPE_GET | KSPROPERTY_TYPE_BASICSUPPORT |
                (snapshot ? 0 : KSPROPERTY_TYPE_SET);
            RtlCopyMemory(request->Value, &flags, sizeof(flags));
            request->ValueSize = sizeof(flags);
            return STATUS_SUCCESS;
        }
        const bool set = (request->Verb & KSPROPERTY_TYPE_SET) != 0;
        const bool get = (request->Verb & KSPROPERTY_TYPE_GET) != 0;
        if (set == get || (snapshot && set)) return STATUS_INVALID_DEVICE_REQUEST;
        const ULONG needed = snapshot ? 8 * sizeof(ULONG) :
            (hpLevel && set ? 2 * sizeof(ULONG) :
            (set && !micSource && !hpOutput && !micGain ? 3 * sizeof(ULONG) : sizeof(ULONG)));
        if (!request->ValueSize) { request->ValueSize = needed; return STATUS_BUFFER_OVERFLOW; }
        if (!request->Value || request->ValueSize < needed) return STATUS_BUFFER_TOO_SMALL;
        ULONG values[3] = {};
        if (set) {
            RtlCopyMemory(values, request->Value, needed);
            if ((micSource || hpOutput) ? values[0] > 1 : micGain ? values[0] > 48 : (values[0] > 3 || values[1] > 48 || (!hpLevel && values[2] > 48)))
                return STATUS_INVALID_PARAMETER;
        }
        auto* context = m_Context;
        KeWaitForSingleObject(&context->StreamStateMutex, Executive, KernelMode, FALSE, nullptr);
        NTSTATUS status = STATUS_DEVICE_NOT_READY;
        if (context->ResourcesValidated && context->HardwareReady &&
            context->PowerState == PowerDeviceD0 && context->InterruptState.HardwareAccessible) {
            if (hpLevel) {
                if (set) {
                    if (dgx_oxygen_set_headphone_levels(DgxBuildRegisterIo(context),values[0],values[1])==1) {
                        context->HeadphoneMode=values[0]; context->DacBalance=values[1]; status=STATUS_SUCCESS;
                    } else status=STATUS_IO_DEVICE_ERROR;
                } else {
                    const ULONG levels=dgx_oxygen_read_levels(DgxBuildRegisterIo(context));
                    if (levels!=MAXULONG) {
                        RtlCopyMemory(request->Value,&levels,sizeof(levels));
                        request->ValueSize=sizeof(levels);status=STATUS_SUCCESS;
                    } else status=STATUS_IO_DEVICE_ERROR;
                }
            } else if (micGain) {
                if (set) {
                    if (dgx_oxygen_set_mic_gain(DgxBuildRegisterIo(context), values[0]) == 1) {
                        context->MicGain = values[0];
                        status = STATUS_SUCCESS;
                    } else status = STATUS_IO_DEVICE_ERROR;
                } else {
                    const ULONG levels = dgx_oxygen_read_levels(DgxBuildRegisterIo(context));
                    if (levels != MAXULONG) {
                        RtlCopyMemory(request->Value, &levels, sizeof(levels));
                        request->ValueSize = sizeof(levels);
                        status = STATUS_SUCCESS;
                    } else status = STATUS_IO_DEVICE_ERROR;
                }
            } else if (hpOutput) {
                // A preference only. Relay and codec output selection occur
                // at stopped-stream format configuration, never here.
                if (set) context->HeadphoneOutput = values[0];
                else {
                    RtlCopyMemory(request->Value, &context->HeadphoneOutput, sizeof(ULONG));
                    request->ValueSize = sizeof(ULONG);
                }
                status = STATUS_SUCCESS;
            } else if (micSource) {
                if (set) {
                    // Do not change the analog input while a capture stream owns it.
                    if (InterlockedCompareExchange(&context->CaptureStreamActive, 0, 0) != 0) {
                        // A readback is permitted, but never write the mux during capture.
                        const ULONG actual = dgx_oxygen_read_mic_source(DgxBuildRegisterIo(context));
                        status = actual == values[0] ? STATUS_SUCCESS : STATUS_DEVICE_BUSY;
                        if (NT_SUCCESS(status)) context->MicSource = values[0];
                    } else if (dgx_oxygen_select_mic(DgxBuildRegisterIo(context), values[0]) == 1) {
                        context->MicSource = values[0];
                        status = STATUS_SUCCESS;
                    } else status = STATUS_IO_DEVICE_ERROR;
                } else {
                    const ULONG actual = dgx_oxygen_read_mic_source(DgxBuildRegisterIo(context));
                    if (actual != MAXULONG) {
                        RtlCopyMemory(request->Value, &actual, sizeof(actual));
                        request->ValueSize = sizeof(actual);
                        status = STATUS_SUCCESS;
                    } else status = STATUS_IO_DEVICE_ERROR;
                }
            } else if (set) {
                if (dgx_oxygen_set_levels(DgxBuildRegisterIo(context), values[0], values[1], values[2]) == 1) {
                    context->HeadphoneMode = values[0];
                    context->DacBalance = values[1];
                    context->MicGain = values[2];
                    status = STATUS_SUCCESS;
                } else status = STATUS_IO_DEVICE_ERROR;
            } else if (snapshot) {
                // Fixed offsets only; never read interrupt/status registers
                // with destructive read semantics. No register writes other
                // than the SPI command transactions used for codec reads.
                ULONG result[8] = {};
                result[0] = 1;
                result[1] = dgx_oxygen_read_levels(DgxBuildRegisterIo(context));
                result[2] = dgx_oxygen_read_playback_path(DgxBuildRegisterIo(context));
                result[3] = dgx_oxygen_read_codec_state(DgxBuildRegisterIo(context));
                USHORT gpio = 0, direction = 0, route = 0, serial = 0;
                UCHAR channels = 0, format = 0, function = 0, misc = 0;
                if (result[1] != MAXULONG && result[2] != MAXULONG &&
                    result[3] != MAXULONG && (result[3] & 0xF0) == 0xC0 &&
                    DgxPortRead16(context->PortBase, context->PortLength, 0xA6, &gpio) &&
                    DgxPortRead16(context->PortBase, context->PortLength, 0xA8, &direction) &&
                    DgxPortRead16(context->PortBase, context->PortLength, 0xC0, &route) &&
                    DgxPortRead16(context->PortBase, context->PortLength, 0x60, &serial) &&
                    DgxPortRead8(context->PortBase, context->PortLength, 0x43, &channels) &&
                    DgxPortRead8(context->PortBase, context->PortLength, 0x4B, &format) &&
                    DgxPortRead8(context->PortBase, context->PortLength, 0x50, &function) &&
                    DgxPortRead8(context->PortBase, context->PortLength, 0x48, &misc)) {
                    result[4] = static_cast<ULONG>(gpio) | (static_cast<ULONG>(direction) << 16);
                    result[5] = static_cast<ULONG>(route) | (static_cast<ULONG>(serial) << 16);
                    result[6] = static_cast<ULONG>(channels) | (static_cast<ULONG>(format) << 8) |
                        (static_cast<ULONG>(function) << 16) | (static_cast<ULONG>(misc) << 24);
                    result[7] = context->HeadphoneMode | (context->DacBalance << 8) |
                        (context->MicGain << 16) | (context->MicSource << 24);
                    RtlCopyMemory(request->Value, result, sizeof(result));
                    request->ValueSize = sizeof(result);
                    status = STATUS_SUCCESS;
                } else status = STATUS_IO_DEVICE_ERROR;
            } else {
                const ULONG levels = dgx_oxygen_read_levels(DgxBuildRegisterIo(context));
                if (levels != MAXULONG) {
                    RtlCopyMemory(request->Value, &levels, sizeof(levels));
                    request->ValueSize = sizeof(levels);
                    status = STATUS_SUCCESS;
                } else status = STATUS_IO_DEVICE_ERROR;
            }
        }
        KeReleaseMutex(&context->StreamStateMutex, FALSE);
        return status;
    }

    virtual ~DgxTopologyMiniport()
    {
        if (m_UnknownAdapter != nullptr) {
            m_UnknownAdapter->Release();
            m_UnknownAdapter = nullptr;
        }
    }

    static void* operator new(size_t Size, POOL_FLAGS PoolFlags, ULONG Tag) noexcept
    {
        return ExAllocatePool2(PoolFlags, Size, Tag);
    }
    static void operator delete(void* Memory) noexcept
    {
        if (Memory != nullptr) {
            ExFreePoolWithTag(Memory, kPoolTag);
        }
    }
    static void operator delete(void* Memory, POOL_FLAGS PoolFlags, ULONG Tag) noexcept
    {
        UNREFERENCED_PARAMETER(PoolFlags);
        if (Memory != nullptr) {
            ExFreePoolWithTag(Memory, Tag);
        }
    }

    STDMETHODIMP QueryInterface(REFIID InterfaceId, PVOID* Object) override
    {
        if (Object == nullptr) {
            return STATUS_INVALID_PARAMETER;
        }
        *Object = nullptr;
        if (IsEqualGUIDAligned(InterfaceId, IID_IUnknown) ||
            IsEqualGUIDAligned(InterfaceId, IID_IMiniport) ||
            IsEqualGUIDAligned(InterfaceId, IID_IMiniportTopology)) {
            *Object = static_cast<IMiniportTopology*>(this);
            AddRef();
            return STATUS_SUCCESS;
        }
        return STATUS_NOINTERFACE;
    }

    STDMETHODIMP_(ULONG) AddRef() override
    {
        return static_cast<ULONG>(InterlockedIncrement(&m_References));
    }

    STDMETHODIMP_(ULONG) Release() override
    {
        const LONG references = InterlockedDecrement(&m_References);
        if (references == 0) {
            delete this;
            return 0;
        }
        return static_cast<ULONG>(references);
    }

    STDMETHODIMP_(NTSTATUS) GetDescription(PPCFILTER_DESCRIPTOR* Description) override
    {
        PAGED_CODE();
        if (Description == nullptr) {
            return STATUS_INVALID_PARAMETER;
        }
        *Description = &g_DgxTopologyFilterDescriptor;
        return STATUS_SUCCESS;
    }

    STDMETHODIMP_(NTSTATUS) DataRangeIntersection(
        ULONG PinId,
        PKSDATARANGE DataRange,
        PKSDATARANGE MatchingDataRange,
        ULONG OutputBufferLength,
        PVOID ResultantFormat,
        PULONG ResultantFormatLength) override
    {
        PAGED_CODE();
        UNREFERENCED_PARAMETER(PinId);
        UNREFERENCED_PARAMETER(DataRange);
        UNREFERENCED_PARAMETER(MatchingDataRange);
        UNREFERENCED_PARAMETER(OutputBufferLength);
        UNREFERENCED_PARAMETER(ResultantFormat);
        UNREFERENCED_PARAMETER(ResultantFormatLength);
        return STATUS_NOT_IMPLEMENTED;
    }

    STDMETHODIMP_(NTSTATUS) Init(
        PUNKNOWN UnknownAdapter,
        PRESOURCELIST ResourceList,
        PPORTTOPOLOGY Port) override
    {
        PAGED_CODE();
        UNREFERENCED_PARAMETER(ResourceList);
        if (Port == nullptr || UnknownAdapter == nullptr) {
            return STATUS_INVALID_PARAMETER;
        }
        UnknownAdapter->AddRef();
        m_UnknownAdapter = UnknownAdapter;
        return STATUS_SUCCESS;
    }

private:
    volatile LONG m_References;
    PUNKNOWN m_UnknownAdapter;
    PDGX_ADAPTER_CONTEXT m_Context;
};

namespace {
static NTSTATUS DgxLevelsProperty(PPCPROPERTY_REQUEST Request)
{
    if (!Request || !Request->MajorTarget) return STATUS_INVALID_PARAMETER;
    return static_cast<DgxTopologyMiniport*>(
        static_cast<IMiniportTopology*>(Request->MajorTarget))->Levels(Request);
}
}

static NTSTATUS DgxInstallTopologyFilter(
    PDEVICE_OBJECT DeviceObject,
    PIRP Irp,
    PRESOURCELIST ResourceList,
    PPORT WavePort,
    PUNKNOWN AdapterUnknown,
    PDGX_ADAPTER_CONTEXT Context)
{
    PAGED_CODE();
    if (DeviceObject == nullptr || Irp == nullptr ||
        ResourceList == nullptr || WavePort == nullptr || AdapterUnknown == nullptr) {
        return STATUS_INVALID_PARAMETER;
    }

    PPORT topologyPort = nullptr;
    NTSTATUS status = PcNewPort(&topologyPort, CLSID_PortTopology);
    if (!NT_SUCCESS(status)) {
        return status;
    }

    auto* miniport = new (POOL_FLAG_NON_PAGED, kPoolTag) DgxTopologyMiniport(Context);
    if (miniport == nullptr) {
        topologyPort->Release();
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    status = topologyPort->Init(DeviceObject, Irp, miniport, AdapterUnknown, ResourceList);
    if (NT_SUCCESS(status)) {
        status = PcRegisterSubdevice(
            DeviceObject, const_cast<PWSTR>(kTopologyReference), topologyPort);
    }
    if (NT_SUCCESS(status)) {
        status = PcRegisterPhysicalConnection(
            DeviceObject, WavePort, 1, topologyPort, 0);
    }
    if (NT_SUCCESS(status)) {
        status = PcRegisterPhysicalConnection(
            DeviceObject, topologyPort, 3, WavePort, 3);
    }

    miniport->Release();
    topologyPort->Release();
    return status;
}

extern "C" ULONG DgxConfigureDacRate(PDGX_ADAPTER_CONTEXT Context, ULONG RateHz)
{
    if (Context == nullptr) {
        return 0;
    }
    return dgx_oxygen_configure_dac_rate(DgxBuildRegisterIo(Context), RateHz);
}

extern "C" ULONG DgxConfigureAdcRate(PDGX_ADAPTER_CONTEXT Context, ULONG RateHz)
{
    if (Context == nullptr) {
        return 0;
    }
    return dgx_oxygen_configure_adc_rate(DgxBuildRegisterIo(Context), RateHz);
}

void* DgxWaveMiniport::operator new(
    size_t Size,
    POOL_FLAGS PoolFlags,
    ULONG Tag) noexcept
{
    return ExAllocatePool2(PoolFlags, Size, Tag);
}

void DgxWaveMiniport::operator delete(void* Memory) noexcept
{
    if (Memory != nullptr) {
        ExFreePoolWithTag(Memory, kPoolTag);
    }
}

void DgxWaveMiniport::operator delete(
    void* Memory,
    POOL_FLAGS PoolFlags,
    ULONG Tag) noexcept
{
    UNREFERENCED_PARAMETER(PoolFlags);
    if (Memory != nullptr) {
        ExFreePoolWithTag(Memory, Tag);
    }
}

DgxWaveMiniport::DgxWaveMiniport(PDGX_ADAPTER_CONTEXT Context) noexcept
    : m_References(1), m_Context(Context), m_UnknownAdapter(nullptr)
{
}

DgxWaveMiniport::~DgxWaveMiniport()
{
    if (m_Context != nullptr) {
        if (m_Context->PowerManagementRegistered && m_Context->DeviceObject != nullptr) {
            (void)PcUnregisterAdapterPowerManagement(m_Context->DeviceObject);
            m_Context->PowerManagementRegistered = FALSE;
        }
        if (m_Context->PowerState == PowerDeviceD0 && m_Context->HardwareReady &&
            m_Context->InterruptState.HardwareAccessible) {
            (void)DgxPortWrite8(
                m_Context->PortBase, m_Context->PortLength, 0x40, 0);
            (void)DgxPortWrite8(
                m_Context->PortBase, m_Context->PortLength, 0x41, 0x11);
        }
        DgxDisconnectInterruptSync(&m_Context->InterruptSync, &m_Context->InterruptState);
        m_Context->HardwareReady = FALSE;
        m_Context->InterruptState.HardwareAccessible = FALSE;
        m_Context->ResourcesValidated = FALSE;
    }
    if (m_UnknownAdapter != nullptr) {
        m_UnknownAdapter->Release();
        m_UnknownAdapter = nullptr;
    }
}

STDMETHODIMP DgxWaveMiniport::QueryInterface(REFIID InterfaceId, PVOID* Object)
{
    if (Object == nullptr) {
        return STATUS_INVALID_PARAMETER;
    }
    *Object = nullptr;

    if (IsEqualGUIDAligned(InterfaceId, IID_IUnknown) ||
        IsEqualGUIDAligned(InterfaceId, IID_IMiniport) ||
        IsEqualGUIDAligned(InterfaceId, IID_IMiniportWaveRT)) {
        *Object = static_cast<IMiniportWaveRT*>(this);
        AddRef();
        return STATUS_SUCCESS;
    }

#ifdef DGX_VIRTUAL_HEADPHONE
    if (IsEqualGUIDAligned(InterfaceId, IID_IMiniportAudioSignalProcessing)) {
        *Object = static_cast<IMiniportAudioSignalProcessing*>(this);
        AddRef();
        return STATUS_SUCCESS;
    }
#endif

    return STATUS_NOINTERFACE;
}

#ifdef DGX_VIRTUAL_HEADPHONE
// PortCls calls this interface for KSPROPERTY_AUDIOSIGNALPROCESSING_MODES.
// These software processing categories share the same PCM hardware path.
// Capture and bridge pins remain non-mode-aware; no hardware effects claimed.
STDMETHODIMP_(NTSTATUS) DgxWaveMiniport::GetModes(
    ULONG Pin, GUID* SignalProcessingModes, ULONG* NumSignalProcessingModes)
{
    PAGED_CODE();
    if (NumSignalProcessingModes == nullptr || Pin >= RTL_NUMBER_OF(g_DgxWavePins)) {
        return STATUS_INVALID_PARAMETER;
    }
    if (Pin != 0) {
        *NumSignalProcessingModes = 0;
        return STATUS_NOT_SUPPORTED;
    }
    const GUID modes[] = {
        AUDIO_SIGNALPROCESSINGMODE_DEFAULT,
        AUDIO_SIGNALPROCESSINGMODE_MEDIA,
        AUDIO_SIGNALPROCESSINGMODE_MOVIE
    };
    constexpr ULONG count = RTL_NUMBER_OF(modes);
    if (SignalProcessingModes != nullptr && *NumSignalProcessingModes < count) {
        *NumSignalProcessingModes = count;
        return STATUS_BUFFER_TOO_SMALL;
    }
    if (SignalProcessingModes != nullptr) {
        RtlCopyMemory(SignalProcessingModes, modes, sizeof(modes));
    }
    *NumSignalProcessingModes = count;
    return STATUS_SUCCESS;
}
#endif

STDMETHODIMP_(ULONG) DgxWaveMiniport::AddRef()
{
    return static_cast<ULONG>(InterlockedIncrement(&m_References));
}

STDMETHODIMP_(ULONG) DgxWaveMiniport::Release()
{
    const LONG references = InterlockedDecrement(&m_References);
    if (references == 0) {
        delete this;
        return 0;
    }
    return static_cast<ULONG>(references);
}

STDMETHODIMP_(NTSTATUS) DgxWaveMiniport::GetDescription(
    PPCFILTER_DESCRIPTOR* Description)
{
    PAGED_CODE();
    if (Description == nullptr) {
        return STATUS_INVALID_PARAMETER;
    }
    *Description = &g_DgxWaveFilterDescriptor;
    return STATUS_SUCCESS;
}

STDMETHODIMP_(NTSTATUS) DgxWaveMiniport::DataRangeIntersection(
    ULONG PinId,
    PKSDATARANGE DataRange,
    PKSDATARANGE MatchingDataRange,
    ULONG OutputBufferLength,
    PVOID ResultantFormat,
    PULONG ResultantFormatLength)
{
    PAGED_CODE();

    if (DataRange == nullptr || MatchingDataRange == nullptr ||
        ResultantFormatLength == nullptr ||
        DataRange->FormatSize < sizeof(KSDATARANGE_AUDIO) ||
        MatchingDataRange->FormatSize < sizeof(KSDATARANGE_AUDIO)) {
        return STATUS_INVALID_PARAMETER;
    }

    // Capture remains stereo and is handled by PortCls' default PCM handler.
    if (PinId == 2) {
        return STATUS_NOT_IMPLEMENTED;
    }
    if (PinId != 0) {
        return STATUS_NOT_IMPLEMENTED;
    }

    if (!IsEqualGUIDAligned(DataRange->MajorFormat, KSDATAFORMAT_TYPE_AUDIO) ||
        !IsEqualGUIDAligned(DataRange->SubFormat, KSDATAFORMAT_SUBTYPE_PCM) ||
        !IsEqualGUIDAligned(DataRange->Specifier, KSDATAFORMAT_SPECIFIER_WAVEFORMATEX) ||
        !IsEqualGUIDAligned(MatchingDataRange->MajorFormat, KSDATAFORMAT_TYPE_AUDIO) ||
        !IsEqualGUIDAligned(MatchingDataRange->SubFormat, KSDATAFORMAT_SUBTYPE_PCM) ||
        !IsEqualGUIDAligned(MatchingDataRange->Specifier, KSDATAFORMAT_SPECIFIER_WAVEFORMATEX)) {
        return STATUS_NO_MATCH;
    }

    const auto* client = reinterpret_cast<const KSDATARANGE_AUDIO*>(DataRange);
    const auto* supported = reinterpret_cast<const KSDATARANGE_AUDIO*>(MatchingDataRange);

    // KSDATARANGE_AUDIO exposes MaximumChannels only. For multichannel
    // ranges negotiate the actual discrete channel count; no eight-channel
    // hardware speaker mode is advertised in the baseline build.
    const ULONG channels = supported->MaximumChannels;
    if (channels == 2) {
#ifdef DGX_VIRTUAL_HEADPHONE
        if (supported->MinimumBitsPerSample != 24 || supported->MaximumBitsPerSample != 24)
            return STATUS_NOT_IMPLEMENTED; // unchanged 16-bit stereo path
#else
        return STATUS_NOT_IMPLEMENTED;
#endif
    }
    if (channels != 6
#ifdef DGX_VIRTUAL_HEADPHONE
        && channels != 8 && channels != 2
#endif
    ) {
        return STATUS_NO_MATCH;
    }
    if (client->MaximumChannels < channels) {
        return STATUS_NO_MATCH;
    }

    const ULONG minimumRate = max(
        client->MinimumSampleFrequency, supported->MinimumSampleFrequency);
    const ULONG maximumRate = min(
        client->MaximumSampleFrequency, supported->MaximumSampleFrequency);
    if (minimumRate > maximumRate) {
        return STATUS_NO_MATCH;
    }

    const ULONG minimumBits = max(
        client->MinimumBitsPerSample, supported->MinimumBitsPerSample);
    const ULONG maximumBits = min(
        client->MaximumBitsPerSample, supported->MaximumBitsPerSample);

#ifdef DGX_VIRTUAL_HEADPHONE
    // Microsoft PCM high-bitdepth ranges express valid bits, while
    // WAVEFORMATEXTENSIBLE expresses both valid bits and container width.
    const ULONG validBits = (minimumBits <= 24 && maximumBits >= 24) ? 24 :
        ((minimumBits <= 16 && maximumBits >= 16) ? 16 : 0);
#else
    // Leave the baseline physical-speaker and capture paths unchanged.
    const ULONG validBits = (minimumBits <= 16 && maximumBits >= 16) ? 16 :
        ((minimumBits <= 32 && maximumBits >= 32) ? 24 : 0);
#endif
    const ULONG bits = validBits == 24 ? 32 : validBits;
    if (bits == 0) {
        return STATUS_NO_MATCH;
    }

    // Each advertised DGX range is discrete (minimum == maximum). Keep that
    // exact hardware rate rather than inventing a rate inside a broad range.
    const ULONG rate = supported->MinimumSampleFrequency;
    if (rate < minimumRate || rate > maximumRate) {
        return STATUS_NO_MATCH;
    }

    const ULONG requiredSize = sizeof(KSDATAFORMAT_WAVEFORMATEXTENSIBLE);
    if (OutputBufferLength == 0) {
        *ResultantFormatLength = requiredSize;
        return STATUS_BUFFER_OVERFLOW;
    }
    if (OutputBufferLength < requiredSize) {
        return STATUS_BUFFER_TOO_SMALL;
    }
    if (ResultantFormat == nullptr) {
        return STATUS_INVALID_PARAMETER;
    }

    auto* result = static_cast<PKSDATAFORMAT_WAVEFORMATEXTENSIBLE>(ResultantFormat);
    RtlZeroMemory(result, requiredSize);

    result->DataFormat.FormatSize = requiredSize;
    result->DataFormat.Flags = 0;
    result->DataFormat.SampleSize = 0;
    result->DataFormat.Reserved = 0;
    result->DataFormat.MajorFormat = KSDATAFORMAT_TYPE_AUDIO;
    result->DataFormat.SubFormat = KSDATAFORMAT_SUBTYPE_PCM;
    result->DataFormat.Specifier = KSDATAFORMAT_SPECIFIER_WAVEFORMATEX;

    result->WaveFormatExt.Format.wFormatTag = WAVE_FORMAT_EXTENSIBLE;
    result->WaveFormatExt.Format.nChannels = static_cast<WORD>(channels);
    result->WaveFormatExt.Format.nSamplesPerSec = rate;
    result->WaveFormatExt.Format.wBitsPerSample = static_cast<WORD>(bits);
    result->WaveFormatExt.Format.nBlockAlign =
        static_cast<WORD>(channels * (bits / 8));
    result->WaveFormatExt.Format.nAvgBytesPerSec =
        rate * result->WaveFormatExt.Format.nBlockAlign;
    result->WaveFormatExt.Format.cbSize =
        sizeof(WAVEFORMATEXTENSIBLE) - sizeof(WAVEFORMATEX);
    result->WaveFormatExt.Samples.wValidBitsPerSample =
        static_cast<WORD>(validBits);
    result->WaveFormatExt.dwChannelMask = channels == 2 ? KSAUDIO_SPEAKER_STEREO :
        (channels == 8 ? KSAUDIO_SPEAKER_7POINT1_SURROUND : KSAUDIO_SPEAKER_5POINT1);
    result->WaveFormatExt.SubFormat = KSDATAFORMAT_SUBTYPE_PCM;

    *ResultantFormatLength = requiredSize;
    return STATUS_SUCCESS;
}

STDMETHODIMP_(NTSTATUS) DgxWaveMiniport::Init(
    PUNKNOWN UnknownAdapter,
    PRESOURCELIST ResourceList,
    PPORTWAVERT Port)
{
    PAGED_CODE();
    if (Port == nullptr || UnknownAdapter == nullptr) {
        return STATUS_INVALID_PARAMETER;
    }
    if (m_Context == nullptr || ResourceList == nullptr) {
        return STATUS_INVALID_PARAMETER;
    }
    UnknownAdapter->AddRef();
    m_UnknownAdapter = UnknownAdapter;

    m_Context->InterruptState.PortBase = m_Context->PortBase;
    m_Context->InterruptState.PortLength = m_Context->PortLength;
    m_Context->InterruptState.DeferredCallback = DgxWaveRtInterruptCallback;
    m_Context->InterruptState.DeferredContext = m_Context;

    NTSTATUS status = DgxConnectInterruptSync(
        ResourceList, 0, &m_Context->InterruptState, &m_Context->InterruptSync);
    if (!NT_SUCCESS(status)) {
        m_UnknownAdapter->Release();
        m_UnknownAdapter = nullptr;
        return status;
    }

    const ULONG initializeResult =
        dgx_oxygen_initialize(DgxBuildRegisterIo(m_Context), m_Context->HeadphoneMode,
                              m_Context->DacBalance, m_Context->MicGain, m_Context->MicSource);
    if (initializeResult != 1) {
        DgxDisconnectInterruptSync(&m_Context->InterruptSync, &m_Context->InterruptState);
        m_UnknownAdapter->Release();
        m_UnknownAdapter = nullptr;
        return initializeResult == 2
            ? STATUS_DEVICE_NOT_CONNECTED
            : STATUS_IO_TIMEOUT;
    }

    m_Context->PowerState = PowerDeviceD0;
    m_Context->HardwareReady = TRUE;
    return STATUS_SUCCESS;
}

STDMETHODIMP_(NTSTATUS) DgxWaveMiniport::GetDeviceDescription(
    PDEVICE_DESCRIPTION DeviceDescription)
{
    PAGED_CODE();
    if (DeviceDescription == nullptr) {
        return STATUS_INVALID_PARAMETER;
    }

    RtlZeroMemory(DeviceDescription, sizeof(*DeviceDescription));
    DeviceDescription->Version = DEVICE_DESCRIPTION_VERSION;
    DeviceDescription->Master = TRUE;
    DeviceDescription->ScatterGather = FALSE;
    DeviceDescription->Dma32BitAddresses = TRUE;
    DeviceDescription->InterfaceType = PCIBus;
    DeviceDescription->DmaWidth = Width32Bits;
    DeviceDescription->DmaSpeed = Compatible;
    DeviceDescription->MaximumLength = 64 * 1024 * 1024;
    return STATUS_SUCCESS;
}

STDMETHODIMP_(NTSTATUS) DgxWaveMiniport::NewStream(
    PMINIPORTWAVERTSTREAM* Stream,
    PPORTWAVERTSTREAM PortStream,
    ULONG Pin,
    BOOLEAN Capture,
    PKSDATAFORMAT DataFormat)
{
    PAGED_CODE();
    if (Stream == nullptr || PortStream == nullptr || DataFormat == nullptr ||
        m_Context == nullptr || (Capture ? Pin != 2 : Pin != 0)) {
        return STATUS_INVALID_PARAMETER;
    }
    *Stream = nullptr;

    volatile LONG* activeFlag = Capture
        ? &m_Context->CaptureStreamActive
        : &m_Context->RenderStreamActive;
    if (InterlockedCompareExchange(activeFlag, 1, 0) != 0) {
        return STATUS_DEVICE_BUSY;
    }

    auto* stream = new (POOL_FLAG_NON_PAGED, kPoolTag)
        DgxWaveRtStream(this, PortStream, m_Context, Capture);
    if (stream == nullptr) {
        InterlockedExchange(activeFlag, 0);
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    NTSTATUS status = stream->SetFormat(DataFormat);
    if (!NT_SUCCESS(status)) {
        stream->Release();
        InterlockedExchange(activeFlag, 0);
        return status;
    }

    KIRQL oldIrql;
    KeAcquireSpinLock(&m_Context->RegisterLock, &oldIrql);
    if (Capture) {
        m_Context->ActiveCaptureStream = stream;
    } else {
        m_Context->ActiveRenderStream = stream;
    }
    KeReleaseSpinLock(&m_Context->RegisterLock, oldIrql);

    *Stream = static_cast<IMiniportWaveRTStream*>(stream);
    return STATUS_SUCCESS;
}

NTSTATUS DgxInstallWaveFilter(
    PDEVICE_OBJECT DeviceObject,
    PIRP Irp,
    PRESOURCELIST ResourceList,
    PDGX_ADAPTER_CONTEXT Context)
{
    PAGED_CODE();

    if (DeviceObject == nullptr || Irp == nullptr || ResourceList == nullptr || Context == nullptr) {
        return STATUS_INVALID_PARAMETER;
    }

    PPORT port = nullptr;
    NTSTATUS status = PcNewPort(&port, CLSID_PortWaveRT);
    if (!NT_SUCCESS(status)) {
        return status;
    }

    auto* adapterUnknown = new (POOL_FLAG_NON_PAGED, kPoolTag) DgxAdapterUnknown(Context);
    if (adapterUnknown == nullptr) {
        port->Release();
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    auto* miniport = new (POOL_FLAG_NON_PAGED, kPoolTag) DgxWaveMiniport(Context);
    if (miniport == nullptr) {
        adapterUnknown->Release();
        port->Release();
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    status = port->Init(DeviceObject, Irp, static_cast<IMiniportWaveRT*>(miniport), adapterUnknown, ResourceList);
    if (NT_SUCCESS(status)) {
        status = PcRegisterAdapterPowerManagement(adapterUnknown, DeviceObject);
        if (NT_SUCCESS(status)) {
            Context->PowerManagementRegistered = TRUE;
        }
    }
    if (NT_SUCCESS(status)) {
        status = PcRegisterSubdevice(DeviceObject, const_cast<PWSTR>(kWaveReference), port);
    }
    if (NT_SUCCESS(status)) {
        status = DgxInstallTopologyFilter(
            DeviceObject, Irp, ResourceList, port, adapterUnknown, Context);
    }

    miniport->Release();
    port->Release();
    adapterUnknown->Release();
    return status;
}
