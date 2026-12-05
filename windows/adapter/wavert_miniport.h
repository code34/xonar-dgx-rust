#pragma once

#include <ntddk.h>
#include <portcls.h>

class DgxWaveMiniport final : public IMiniportWaveRT {
public:
    DgxWaveMiniport() noexcept;
    ~DgxWaveMiniport();

    STDMETHODIMP QueryInterface(REFIID InterfaceId, PVOID* Object) override;
    STDMETHODIMP_(ULONG) AddRef() override;
    STDMETHODIMP_(ULONG) Release() override;

    STDMETHODIMP_(NTSTATUS) GetDescription(PPCFILTER_DESCRIPTOR Description) override;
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

private:
    volatile LONG m_References;
    PPORTWAVERT m_Port;
};

NTSTATUS DgxInstallWaveFilter(
    PDEVICE_OBJECT DeviceObject,
    PIRP Irp,
    PRESOURCELIST ResourceList);
