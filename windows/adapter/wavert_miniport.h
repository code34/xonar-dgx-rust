#pragma once

#include <ntddk.h>
#include <portcls.h>
#include "dgx_adapter_context.h"

class DgxWaveMiniport final : public IMiniportWaveRT
#ifdef DGX_VIRTUAL_HEADPHONE
    , public IMiniportAudioSignalProcessing
#endif
{
public:
    explicit DgxWaveMiniport(PDGX_ADAPTER_CONTEXT Context) noexcept;
    ~DgxWaveMiniport();

    static void* operator new(size_t Size, POOL_FLAGS PoolFlags, ULONG Tag) noexcept;
    static void operator delete(void* Memory) noexcept;
    static void operator delete(void* Memory, POOL_FLAGS PoolFlags, ULONG Tag) noexcept;

    STDMETHODIMP QueryInterface(REFIID InterfaceId, PVOID* Object) override;
    STDMETHODIMP_(ULONG) AddRef() override;
    STDMETHODIMP_(ULONG) Release() override;

    STDMETHODIMP_(NTSTATUS) GetDescription(PPCFILTER_DESCRIPTOR* Description) override;
    STDMETHODIMP_(NTSTATUS) DataRangeIntersection(
        ULONG PinId,
        PKSDATARANGE DataRange,
        PKSDATARANGE MatchingDataRange,
        ULONG OutputBufferLength,
        PVOID ResultantFormat,
        PULONG ResultantFormatLength) override;

    STDMETHODIMP_(NTSTATUS) Init(
        PUNKNOWN UnknownAdapter,
        PRESOURCELIST ResourceList,
        PPORTWAVERT Port) override;

    STDMETHODIMP_(NTSTATUS) GetDeviceDescription(
        PDEVICE_DESCRIPTION DeviceDescription) override;

    STDMETHODIMP_(NTSTATUS) NewStream(
        PMINIPORTWAVERTSTREAM* Stream,
        PPORTWAVERTSTREAM PortStream,
        ULONG Pin,
        BOOLEAN Capture,
        PKSDATAFORMAT DataFormat) override;

#ifdef DGX_VIRTUAL_HEADPHONE
    STDMETHODIMP_(NTSTATUS) GetModes(ULONG Pin, GUID* SignalProcessingModes,
        ULONG* NumSignalProcessingModes) override;
#endif

private:
    volatile LONG m_References;
    PDGX_ADAPTER_CONTEXT m_Context;
    PUNKNOWN m_UnknownAdapter;
};

NTSTATUS DgxInstallWaveFilter(
    PDEVICE_OBJECT DeviceObject,
    PIRP Irp,
    PRESOURCELIST ResourceList,
    PDGX_ADAPTER_CONTEXT Context);
