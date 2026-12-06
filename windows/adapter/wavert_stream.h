#pragma once

#include <ntddk.h>
#include <portcls.h>
#include <ksmedia.h>

#include "dgx_adapter_context.h"
#include "../port_io/oxygen_dma_buffer.h"

class DgxWaveMiniport;

class DgxWaveRtStream final :
    public IMiniportWaveRTStreamNotification {
public:
    DgxWaveRtStream(
        DgxWaveMiniport* Miniport,
        PPORTWAVERTSTREAM PortStream,
        PDGX_ADAPTER_CONTEXT Context,
        BOOLEAN Capture) noexcept;
    ~DgxWaveRtStream();

    static void* operator new(size_t Size, POOL_FLAGS PoolFlags, ULONG Tag) noexcept;
    static void operator delete(void* Memory) noexcept;
    static void operator delete(void* Memory, POOL_FLAGS PoolFlags, ULONG Tag) noexcept;

    STDMETHODIMP QueryInterface(REFIID InterfaceId, PVOID* Object) override;
    STDMETHODIMP_(ULONG) AddRef() override;
    STDMETHODIMP_(ULONG) Release() override;

    STDMETHODIMP_(NTSTATUS) SetFormat(PKSDATAFORMAT DataFormat) override;
    STDMETHODIMP_(NTSTATUS) SetState(KSSTATE State) override;
    STDMETHODIMP_(NTSTATUS) GetPosition(PKSAUDIO_POSITION Position) override;
    STDMETHODIMP_(NTSTATUS) GetPositionRegister(PKSRTAUDIO_HWREGISTER Register) override;
    STDMETHODIMP_(NTSTATUS) GetClockRegister(PKSRTAUDIO_HWREGISTER Register) override;
    STDMETHODIMP_(VOID) GetHWLatency(PKSRTAUDIO_HWLATENCY Latency) override;
    STDMETHODIMP_(NTSTATUS) AllocateAudioBuffer(
        ULONG RequestedSize,
        PMDL* AudioBufferMdl,
        ULONG* ActualSize,
        ULONG* OffsetFromFirstPage,
        MEMORY_CACHING_TYPE* CacheType) override;
    STDMETHODIMP_(VOID) FreeAudioBuffer(PMDL AudioBufferMdl, ULONG BufferSize) override;

    STDMETHODIMP_(NTSTATUS) AllocateBufferWithNotification(
        ULONG NotificationCount,
        ULONG RequestedSize,
        PMDL* AudioBufferMdl,
        ULONG* ActualSize,
        ULONG* OffsetFromFirstPage,
        MEMORY_CACHING_TYPE* CacheType) override;
    STDMETHODIMP_(VOID) FreeBufferWithNotification(PMDL AudioBufferMdl, ULONG BufferSize) override;
    STDMETHODIMP_(NTSTATUS) RegisterNotificationEvent(PKEVENT NotificationEvent) override;
    STDMETHODIMP_(NTSTATUS) UnregisterNotificationEvent(PKEVENT NotificationEvent) override;

    VOID OnDmaInterrupt(ULONG ElapsedChannels);
    BOOLEAN TryAddRef() noexcept;
    NTSTATUS RestoreHardware();

private:
    struct NotificationEntry {
        LIST_ENTRY Link;
        PKEVENT Event;
    };

    NTSTATUS AllocateDmaBuffer(
        ULONG NotificationCount,
        BOOLEAN UseNotifications,
        ULONG RequestedSize,
        PMDL* AudioBufferMdl,
        ULONG* ActualSize,
        ULONG* OffsetFromFirstPage,
        MEMORY_CACHING_TYPE* CacheType);
    NTSTATUS StopDma();
    BOOLEAN ValidateFormat(
        PKSDATAFORMAT DataFormat,
        ULONG* SampleRate,
        ULONG* Channels,
        ULONG* BlockAlign,
        UCHAR* PlayFormat,
        USHORT* I2sBits) const;

    volatile LONG m_References;
    DgxWaveMiniport* m_Miniport;
    PPORTWAVERTSTREAM m_PortStream;
    PDGX_ADAPTER_CONTEXT m_Context;
    BOOLEAN m_Capture;
    DGX_WAVE_RT_DMA_BUFFER m_DmaBuffer;
    LIST_ENTRY m_NotificationEvents;
    KSSTATE m_State;
    ULONG m_SampleRate;
    ULONG m_Channels;
    ULONG m_BlockAlign;
    ULONG m_NotificationCount;
};
