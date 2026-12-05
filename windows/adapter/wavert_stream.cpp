#include <ntddk.h>
#include <portcls.h>
#include <ksmedia.h>

#include "wavert_stream.h"
#include "wavert_miniport.h"

namespace {
constexpr ULONG kStreamPoolTag = 'sGxD';
constexpr UCHAR kDmaMultichannelMask = 0x10;
constexpr UCHAR kDmaStatusRegister = 0x40;
constexpr UCHAR kDmaPauseRegister = 0x41;
constexpr UCHAR kPlayChannelsRegister = 0x43;
constexpr UCHAR kInterruptMaskRegister = 0x44;
constexpr UCHAR kPlayFormatRegister = 0x4B;
constexpr UCHAR kI2sMultichannelFormatRegister = 0x60;
constexpr UCHAR kPlayRoutingRegister = 0xC0;
constexpr UCHAR kDmaFlushRegister = 0xE1;

ULONG RateRegisterValue(ULONG Rate)
{
    switch (Rate) {
    case 44100: return 0x01;
    case 48000: return 0x02;
    case 96000: return 0x05;
    default: return MAXULONG;
    }
}
}

DgxWaveRtStream::DgxWaveRtStream(
    DgxWaveMiniport* Miniport,
    PPORTWAVERTSTREAM PortStream,
    PDGX_ADAPTER_CONTEXT Context) noexcept
    : m_References(1),
      m_Miniport(Miniport),
      m_PortStream(PortStream),
      m_Context(Context),
      m_State(KSSTATE_STOP),
      m_SampleRate(0),
      m_BlockAlign(0),
      m_NotificationCount(0)
{
    RtlZeroMemory(&m_DmaBuffer, sizeof(m_DmaBuffer));
    InitializeListHead(&m_NotificationEvents);
    if (m_Miniport != nullptr) {
        m_Miniport->AddRef();
    }
    if (m_PortStream != nullptr) {
        m_PortStream->AddRef();
    }
}

DgxWaveRtStream::~DgxWaveRtStream()
{
    PAGED_CODE();
    StopDma();

    if (m_DmaBuffer.Mdl != nullptr && m_PortStream != nullptr) {
        DgxFreeContiguousDmaBuffer(m_PortStream, &m_DmaBuffer);
    }

    if (m_Context != nullptr) {
        KIRQL oldIrql;
        KeAcquireSpinLock(&m_Context->RegisterLock, &oldIrql);
        if (m_Context->ActiveStream == this) {
            m_Context->ActiveStream = nullptr;
        }
        KeReleaseSpinLock(&m_Context->RegisterLock, oldIrql);
        InterlockedExchange(&m_Context->StreamActive, 0);
    }

    while (!IsListEmpty(&m_NotificationEvents)) {
        auto* entry = CONTAINING_RECORD(
            RemoveHeadList(&m_NotificationEvents), NotificationEntry, Link);
        ExFreePoolWithTag(entry, kStreamPoolTag);
    }

    if (m_PortStream != nullptr) {
        m_PortStream->Release();
        m_PortStream = nullptr;
    }
    if (m_Miniport != nullptr) {
        m_Miniport->Release();
        m_Miniport = nullptr;
    }
}

void* DgxWaveRtStream::operator new(
    size_t Size,
    POOL_FLAGS PoolFlags,
    ULONG Tag) noexcept
{
    return ExAllocatePool2(PoolFlags, Size, Tag);
}

void DgxWaveRtStream::operator delete(void* Memory) noexcept
{
    if (Memory != nullptr) {
        ExFreePoolWithTag(Memory, kStreamPoolTag);
    }
}

void DgxWaveRtStream::operator delete(
    void* Memory,
    POOL_FLAGS PoolFlags,
    ULONG Tag) noexcept
{
    UNREFERENCED_PARAMETER(PoolFlags);
    if (Memory != nullptr) {
        ExFreePoolWithTag(Memory, Tag);
    }
}

STDMETHODIMP DgxWaveRtStream::QueryInterface(REFIID InterfaceId, PVOID* Object)
{
    if (Object == nullptr) {
        return STATUS_INVALID_PARAMETER;
    }
    *Object = nullptr;

    if (IsEqualGUIDAligned(InterfaceId, IID_IUnknown) ||
        IsEqualGUIDAligned(InterfaceId, IID_IMiniportWaveRTStream)) {
        *Object = static_cast<IMiniportWaveRTStream*>(this);
    } else if (IsEqualGUIDAligned(InterfaceId, IID_IMiniportWaveRTStreamNotification)) {
        *Object = static_cast<IMiniportWaveRTStreamNotification*>(this);
    } else {
        return STATUS_NOINTERFACE;
    }

    AddRef();
    return STATUS_SUCCESS;
}

STDMETHODIMP_(ULONG) DgxWaveRtStream::AddRef()
{
    return static_cast<ULONG>(InterlockedIncrement(&m_References));
}

STDMETHODIMP_(ULONG) DgxWaveRtStream::Release()
{
    const LONG references = InterlockedDecrement(&m_References);
    if (references == 0) {
        delete this;
        return 0;
    }
    return static_cast<ULONG>(references);
}

BOOLEAN DgxWaveRtStream::ValidateFormat(
    PKSDATAFORMAT DataFormat,
    ULONG* SampleRate,
    ULONG* BlockAlign,
    UCHAR* PlayFormat,
    USHORT* I2sBits) const
{
    if (DataFormat == nullptr || SampleRate == nullptr || BlockAlign == nullptr ||
        PlayFormat == nullptr || I2sBits == nullptr ||
        DataFormat->FormatSize < sizeof(KSDATAFORMAT_WAVEFORMATEX) ||
        !IsEqualGUIDAligned(DataFormat->MajorFormat, KSDATAFORMAT_TYPE_AUDIO) ||
        !IsEqualGUIDAligned(DataFormat->SubFormat, KSDATAFORMAT_SUBTYPE_PCM) ||
        !IsEqualGUIDAligned(DataFormat->Specifier, KSDATAFORMAT_SPECIFIER_WAVEFORMATEX)) {
        return FALSE;
    }

    auto* waveFormat = &reinterpret_cast<PKSDATAFORMAT_WAVEFORMATEX>(DataFormat)->WaveFormatEx;
    if (waveFormat->nChannels != 2 ||
        waveFormat->nAvgBytesPerSec != waveFormat->nSamplesPerSec * waveFormat->nBlockAlign ||
        (waveFormat->wFormatTag != WAVE_FORMAT_PCM &&
         waveFormat->wFormatTag != WAVE_FORMAT_EXTENSIBLE)) {
        return FALSE;
    }

    UCHAR playFormat = 0;
    USHORT i2sBits = 0;
    if (waveFormat->wFormatTag == WAVE_FORMAT_PCM) {
        if (waveFormat->wBitsPerSample != 16 || waveFormat->nBlockAlign != 4) {
            return FALSE;
        }
    } else {
        constexpr ULONG extensibleSize =
            sizeof(KSDATAFORMAT_WAVEFORMATEX) +
            sizeof(WAVEFORMATEXTENSIBLE) - sizeof(WAVEFORMATEX);
        if (DataFormat->FormatSize < extensibleSize) {
            return FALSE;
        }
        auto* extensible = reinterpret_cast<PWAVEFORMATEXTENSIBLE>(waveFormat);
        if (!IsEqualGUIDAligned(extensible->SubFormat, KSDATAFORMAT_SUBTYPE_PCM)) {
            return FALSE;
        }
        if (waveFormat->wBitsPerSample == 16 &&
            waveFormat->nBlockAlign == 4 &&
            extensible->Samples.wValidBitsPerSample == 16) {
            // 16-bit PCM in a 16-bit container.
        } else if (waveFormat->wBitsPerSample == 32 &&
                   waveFormat->nBlockAlign == 8 &&
                   extensible->Samples.wValidBitsPerSample == 24) {
            // The CMI8788 transports 24 significant bits in a 32-bit slot.
            playFormat = 0x04;
            i2sBits = 0x0080;
        } else {
            return FALSE;
        }
    }

    if (RateRegisterValue(waveFormat->nSamplesPerSec) == MAXULONG) {
        return FALSE;
    }

    *SampleRate = waveFormat->nSamplesPerSec;
    *BlockAlign = waveFormat->nBlockAlign;
    *PlayFormat = playFormat;
    *I2sBits = i2sBits;
    return TRUE;
}

STDMETHODIMP_(NTSTATUS) DgxWaveRtStream::SetFormat(PKSDATAFORMAT DataFormat)
{
    PAGED_CODE();

    ULONG sampleRate = 0;
    ULONG blockAlign = 0;
    UCHAR playFormat = 0;
    USHORT i2sBits = 0;
    if (!ValidateFormat(DataFormat, &sampleRate, &blockAlign, &playFormat, &i2sBits)) {
        return STATUS_NO_MATCH;
    }
    if (m_State != KSSTATE_STOP || m_DmaBuffer.Mdl != nullptr) {
        return STATUS_DEVICE_BUSY;
    }

    if (DgxConfigureDacRate(m_Context, sampleRate) == 0) {
        return STATUS_IO_TIMEOUT;
    }

    const UCHAR rate = static_cast<UCHAR>(RateRegisterValue(sampleRate));
    const USHORT mclk = sampleRate <= 48000 ? 0x0010 : 0x0000;
    const USHORT i2sFormat = static_cast<USHORT>(rate | mclk | i2sBits);

    if (!DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                       kPlayChannelsRegister, 0x00) ||
        !DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                       kPlayFormatRegister, playFormat) ||
        !DgxPortWrite16(m_Context->PortBase, m_Context->PortLength,
                        kI2sMultichannelFormatRegister, i2sFormat) ||
        !DgxPortWrite16(m_Context->PortBase, m_Context->PortLength,
                        kPlayRoutingRegister, 0x000E)) {
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }

    m_SampleRate = sampleRate;
    m_BlockAlign = blockAlign;
    return STATUS_SUCCESS;
}

NTSTATUS DgxWaveRtStream::AllocateDmaBuffer(
    ULONG NotificationCount,
    BOOLEAN UseNotifications,
    ULONG RequestedSize,
    PMDL* AudioBufferMdl,
    ULONG* ActualSize,
    ULONG* OffsetFromFirstPage,
    MEMORY_CACHING_TYPE* CacheType)
{
    PAGED_CODE();

    if (m_PortStream == nullptr || m_Context == nullptr ||
        AudioBufferMdl == nullptr || ActualSize == nullptr ||
        OffsetFromFirstPage == nullptr || CacheType == nullptr ||
        RequestedSize == 0 || m_BlockAlign == 0 ||
        RequestedSize < m_BlockAlign ||
        m_DmaBuffer.Mdl != nullptr ||
        NotificationCount == 0) {
        return STATUS_INVALID_PARAMETER;
    }

    if (RequestedSize > MAXULONG - (PAGE_SIZE - 1)) {
        return STATUS_INTEGER_OVERFLOW;
    }
    const ULONG roundedSize = (RequestedSize + PAGE_SIZE - 1) & ~(PAGE_SIZE - 1);
    if (roundedSize < RequestedSize || roundedSize % NotificationCount != 0) {
        return STATUS_INVALID_PARAMETER;
    }

    const ULONG periodBytes = roundedSize / NotificationCount;
    if (periodBytes < 64 || (periodBytes & 3) != 0 ||
        (roundedSize % m_BlockAlign) != 0) {
        return STATUS_INVALID_PARAMETER;
    }

    NTSTATUS status = DgxAllocateContiguousDmaBuffer(
        m_PortStream,
        DGX_DMA_ENGINE_MULTICHANNEL,
        roundedSize,
        periodBytes,
        &m_DmaBuffer);
    if (!NT_SUCCESS(status)) {
        return status;
    }

    if (m_DmaBuffer.BufferBytes < RequestedSize ||
        m_DmaBuffer.BufferBytes % NotificationCount != 0 ||
        m_DmaBuffer.PeriodBytes != periodBytes) {
        DgxFreeContiguousDmaBuffer(m_PortStream, &m_DmaBuffer);
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }

    if (!DgxPortWrite32(m_Context->PortBase, m_Context->PortLength,
                        0x20, m_DmaBuffer.PhysicalAddress.LowPart) ||
        !DgxPortWrite32(m_Context->PortBase, m_Context->PortLength,
                        0x24, m_DmaBuffer.BufferCountDwordsMinusOne) ||
        !DgxPortWrite32(m_Context->PortBase, m_Context->PortLength,
                        0x28, m_DmaBuffer.PeriodCountDwordsMinusOne)) {
        DgxFreeContiguousDmaBuffer(m_PortStream, &m_DmaBuffer);
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }

    UCHAR flush = 0;
    if (DgxPortRead8(m_Context->PortBase, m_Context->PortLength,
                     kDmaFlushRegister, &flush)) {
        (void)DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                            kDmaFlushRegister, static_cast<UCHAR>(flush | kDmaMultichannelMask));
        (void)DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                            kDmaFlushRegister, static_cast<UCHAR>(flush & ~kDmaMultichannelMask));
    }

    *AudioBufferMdl = m_DmaBuffer.Mdl;
    *ActualSize = m_DmaBuffer.BufferBytes;
    *OffsetFromFirstPage = m_DmaBuffer.OffsetFromFirstPage;
    *CacheType = m_DmaBuffer.CacheType;
    m_NotificationCount = UseNotifications ? NotificationCount : 0;
    return STATUS_SUCCESS;
}

STDMETHODIMP_(NTSTATUS) DgxWaveRtStream::AllocateAudioBuffer(
    ULONG RequestedSize,
    PMDL* AudioBufferMdl,
    ULONG* ActualSize,
    ULONG* OffsetFromFirstPage,
    MEMORY_CACHING_TYPE* CacheType)
{
    return AllocateDmaBuffer(1, FALSE, RequestedSize, AudioBufferMdl, ActualSize,
                             OffsetFromFirstPage, CacheType);
}

STDMETHODIMP_(VOID) DgxWaveRtStream::FreeAudioBuffer(PMDL AudioBufferMdl, ULONG BufferSize)
{
    UNREFERENCED_PARAMETER(BufferSize);
    PAGED_CODE();

    if (AudioBufferMdl == nullptr || m_DmaBuffer.Mdl != AudioBufferMdl) {
        return;
    }
    StopDma();
    DgxFreeContiguousDmaBuffer(m_PortStream, &m_DmaBuffer);
    m_NotificationCount = 0;
}

STDMETHODIMP_(NTSTATUS) DgxWaveRtStream::AllocateBufferWithNotification(
    ULONG NotificationCount,
    ULONG RequestedSize,
    PMDL* AudioBufferMdl,
    ULONG* ActualSize,
    ULONG* OffsetFromFirstPage,
    MEMORY_CACHING_TYPE* CacheType)
{
    if (NotificationCount < 1 || NotificationCount > 2) {
        return STATUS_INVALID_PARAMETER;
    }
    return AllocateDmaBuffer(NotificationCount, TRUE, RequestedSize, AudioBufferMdl,
                             ActualSize, OffsetFromFirstPage, CacheType);
}

STDMETHODIMP_(VOID) DgxWaveRtStream::FreeBufferWithNotification(
    PMDL AudioBufferMdl,
    ULONG BufferSize)
{
    FreeAudioBuffer(AudioBufferMdl, BufferSize);
}

STDMETHODIMP_(NTSTATUS) DgxWaveRtStream::RegisterNotificationEvent(PKEVENT NotificationEvent)
{
    PAGED_CODE();
    if (NotificationEvent == nullptr || m_NotificationCount == 0) {
        return STATUS_INVALID_PARAMETER;
    }

    auto* entry = static_cast<NotificationEntry*>(
        ExAllocatePool2(POOL_FLAG_NON_PAGED, sizeof(NotificationEntry), kStreamPoolTag));
    if (entry == nullptr) {
        return STATUS_INSUFFICIENT_RESOURCES;
    }
    entry->Event = NotificationEvent;

    KIRQL oldIrql;
    KeAcquireSpinLock(&m_Context->RegisterLock, &oldIrql);
    for (PLIST_ENTRY link = m_NotificationEvents.Flink;
         link != &m_NotificationEvents; link = link->Flink) {
        auto* current = CONTAINING_RECORD(link, NotificationEntry, Link);
        if (current->Event == NotificationEvent) {
            KeReleaseSpinLock(&m_Context->RegisterLock, oldIrql);
            ExFreePoolWithTag(entry, kStreamPoolTag);
            return STATUS_OBJECT_NAME_COLLISION;
        }
    }
    InsertTailList(&m_NotificationEvents, &entry->Link);
    KeReleaseSpinLock(&m_Context->RegisterLock, oldIrql);
    return STATUS_SUCCESS;
}

STDMETHODIMP_(NTSTATUS) DgxWaveRtStream::UnregisterNotificationEvent(PKEVENT NotificationEvent)
{
    PAGED_CODE();
    if (NotificationEvent == nullptr) {
        return STATUS_INVALID_PARAMETER;
    }

    NotificationEntry* found = nullptr;
    KIRQL oldIrql;
    KeAcquireSpinLock(&m_Context->RegisterLock, &oldIrql);
    for (PLIST_ENTRY link = m_NotificationEvents.Flink;
         link != &m_NotificationEvents; link = link->Flink) {
        auto* current = CONTAINING_RECORD(link, NotificationEntry, Link);
        if (current->Event == NotificationEvent) {
            RemoveEntryList(link);
            found = current;
            break;
        }
    }
    KeReleaseSpinLock(&m_Context->RegisterLock, oldIrql);

    if (found == nullptr) {
        return STATUS_NOT_FOUND;
    }
    ExFreePoolWithTag(found, kStreamPoolTag);
    return STATUS_SUCCESS;
}

VOID DgxWaveRtStream::OnDmaInterrupt(ULONG ElapsedChannels)
{
    if ((ElapsedChannels & kDmaMultichannelMask) == 0) {
        return;
    }
    for (PLIST_ENTRY link = m_NotificationEvents.Flink;
         link != &m_NotificationEvents; link = link->Flink) {
        auto* entry = CONTAINING_RECORD(link, NotificationEntry, Link);
        KeSetEvent(entry->Event, IO_NO_INCREMENT, FALSE);
    }
}

VOID DgxWaveRtStream::StopDma()
{
    if (m_Context == nullptr || m_Context->PortBase == nullptr) {
        return;
    }

    UCHAR running = 0;
    if (DgxPortRead8(m_Context->PortBase, m_Context->PortLength,
                     kDmaStatusRegister, &running)) {
        (void)DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                            kDmaStatusRegister,
                            static_cast<UCHAR>(running & ~kDmaMultichannelMask));
    }

    UCHAR paused = 0;
    if (DgxPortRead8(m_Context->PortBase, m_Context->PortLength,
                     kDmaPauseRegister, &paused)) {
        (void)DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                            kDmaPauseRegister,
                            static_cast<UCHAR>(paused & ~kDmaMultichannelMask));
    }

    m_Context->RunningChannels &= ~kDmaMultichannelMask;
    if (m_Context->InterruptSync != nullptr) {
        (void)DgxUpdateInterruptState(
            m_Context->InterruptSync, &m_Context->InterruptState, 0,
            static_cast<USHORT>(m_Context->RunningChannels));
    }
    m_Context->InterruptMask = 0;

    UCHAR flush = 0;
    if (DgxPortRead8(m_Context->PortBase, m_Context->PortLength,
                     kDmaFlushRegister, &flush)) {
        (void)DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                            kDmaFlushRegister, static_cast<UCHAR>(flush | kDmaMultichannelMask));
        (void)DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                            kDmaFlushRegister, static_cast<UCHAR>(flush & ~kDmaMultichannelMask));
    }
}

STDMETHODIMP_(NTSTATUS) DgxWaveRtStream::SetState(KSSTATE State)
{
    PAGED_CODE();
    if (State > KSSTATE_RUN || m_Context == nullptr || m_Context->InterruptSync == nullptr) {
        return STATUS_INVALID_PARAMETER;
    }
    if (State == m_State) {
        return STATUS_SUCCESS;
    }

    if (State == KSSTATE_RUN) {
        if (m_DmaBuffer.Mdl == nullptr) {
            return STATUS_DEVICE_NOT_READY;
        }

        const USHORT interruptMask = m_NotificationCount != 0 ? kDmaMultichannelMask : 0;
        const USHORT runningMask = kDmaMultichannelMask;
        NTSTATUS status = DgxUpdateInterruptState(
            m_Context->InterruptSync, &m_Context->InterruptState,
            interruptMask, runningMask);
        if (!NT_SUCCESS(status)) {
            return status;
        }

        UCHAR paused = 0;
        (void)DgxPortRead8(m_Context->PortBase, m_Context->PortLength,
                           kDmaPauseRegister, &paused);
        if (!DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                           kDmaPauseRegister,
                           static_cast<UCHAR>(paused & ~kDmaMultichannelMask))) {
            return STATUS_DEVICE_CONFIGURATION_ERROR;
        }

        UCHAR running = 0;
        (void)DgxPortRead8(m_Context->PortBase, m_Context->PortLength,
                           kDmaStatusRegister, &running);
        if (!DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                           kDmaStatusRegister,
                           static_cast<UCHAR>(running | kDmaMultichannelMask))) {
            return STATUS_DEVICE_CONFIGURATION_ERROR;
        }

        m_Context->RunningChannels = kDmaMultichannelMask;
        m_Context->InterruptMask = interruptMask;
        m_State = KSSTATE_RUN;
        return STATUS_SUCCESS;
    }

    if (State == KSSTATE_PAUSE && m_State == KSSTATE_RUN) {
        UCHAR paused = 0;
        (void)DgxPortRead8(m_Context->PortBase, m_Context->PortLength,
                           kDmaPauseRegister, &paused);
        if (!DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                           kDmaPauseRegister,
                           static_cast<UCHAR>(paused | kDmaMultichannelMask))) {
            return STATUS_DEVICE_CONFIGURATION_ERROR;
        }
        NTSTATUS status = DgxUpdateInterruptState(
            m_Context->InterruptSync, &m_Context->InterruptState, 0,
            kDmaMultichannelMask);
        if (!NT_SUCCESS(status)) {
            return status;
        }
        m_Context->InterruptMask = 0;
        m_State = State;
        return STATUS_SUCCESS;
    }

    if (State == KSSTATE_ACQUIRE) {
        StopDma();
        m_State = State;
        return STATUS_SUCCESS;
    }

    if (State == KSSTATE_STOP) {
        StopDma();
        m_State = State;
        return STATUS_SUCCESS;
    }

    m_State = State;
    return STATUS_SUCCESS;
}

STDMETHODIMP_(NTSTATUS) DgxWaveRtStream::GetPosition(PKSAUDIO_POSITION Position)
{
    if (Position == nullptr || m_DmaBuffer.Mdl == nullptr) {
        return STATUS_DEVICE_NOT_READY;
    }

    ULONG currentAddress = 0;
    if (!DgxPortRead32(m_Context->PortBase, m_Context->PortLength,
                       0x20, &currentAddress)) {
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }

    const ULONGLONG base = m_DmaBuffer.PhysicalAddress.QuadPart;
    const ULONGLONG current = currentAddress;
    const ULONGLONG end = base + m_DmaBuffer.BufferBytes;
    if (current < base || current > end) {
        return STATUS_DEVICE_DATA_ERROR;
    }

    const ULONGLONG offset = current == end ? 0 : current - base;
    Position->PlayOffset = offset;
    Position->WriteOffset = offset;
    return STATUS_SUCCESS;
}

STDMETHODIMP_(NTSTATUS) DgxWaveRtStream::GetPositionRegister(PKSRTAUDIO_HWREGISTER Register)
{
    UNREFERENCED_PARAMETER(Register);
    PAGED_CODE();
    return STATUS_NOT_SUPPORTED;
}

STDMETHODIMP_(NTSTATUS) DgxWaveRtStream::GetClockRegister(PKSRTAUDIO_HWREGISTER Register)
{
    UNREFERENCED_PARAMETER(Register);
    PAGED_CODE();
    return STATUS_NOT_SUPPORTED;
}

STDMETHODIMP_(VOID) DgxWaveRtStream::GetHWLatency(PKSRTAUDIO_HWLATENCY Latency)
{
    if (Latency == nullptr) {
        return;
    }
    Latency->ChipsetDelay = 0;
    Latency->CodecDelay = 0;
    Latency->FifoSize = 0;
}

extern "C"
VOID NTAPI DgxWaveRtInterruptCallback(
    PVOID Context,
    ULONG PendingStatus,
    ULONG ElapsedChannels)
{
    UNREFERENCED_PARAMETER(PendingStatus);
    auto* adapter = static_cast<PDGX_ADAPTER_CONTEXT>(Context);
    if (adapter == nullptr) {
        return;
    }

    KeAcquireSpinLockAtDpcLevel(&adapter->RegisterLock);
    auto* stream = static_cast<DgxWaveRtStream*>(adapter->ActiveStream);
    if (stream != nullptr) {
        stream->OnDmaInterrupt(ElapsedChannels);
    }
    KeReleaseSpinLockFromDpcLevel(&adapter->RegisterLock);
}
