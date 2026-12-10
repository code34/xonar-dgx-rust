#include <ntddk.h>
#include <portcls.h>
#include <ksmedia.h>

#include "wavert_stream.h"
#include "wavert_miniport.h"

namespace {
constexpr ULONG kStreamPoolTag = 'sGxD';
constexpr UCHAR kDmaCaptureAMask = 0x01;
constexpr UCHAR kDmaMultichannelMask = 0x10;
constexpr UCHAR kDmaAAddressRegister = 0x00;
constexpr UCHAR kDmaACountRegister = 0x04;
constexpr UCHAR kDmaATCountRegister = 0x06;
constexpr UCHAR kDmaMultichannelAddressRegister = 0x20;
constexpr UCHAR kDmaMultichannelCountRegister = 0x24;
constexpr UCHAR kDmaMultichannelTCountRegister = 0x28;
constexpr UCHAR kRecordFormatRegister = 0x4A;
constexpr UCHAR kRecordRoutingRegister = 0xC2;
constexpr UCHAR kI2sAFormatRegister = 0x62;
constexpr USHORT kI2sLeftJustified = 0x0008;
constexpr USHORT kI2sMaster = 0x0100;
// Oxygen PLAY_ROUTING layout: DAC0..DAC3 source selectors occupy bits
// 9:8, 11:10, 13:12 and 15:14. DGX wiring is I2S1/DAC0 -> CS4245
// headphones; I2S2/DAC1 -> CS4361 center/LFE; I2S3/DAC2 -> surround;
// I2S4/DAC3 -> front. The 5.1 source permutation is therefore 0,2,1,0.
// The low nibble controls per-pair mute: 0x0E mutes DAC1..3 for
// headphones, while 0x01 mutes DAC0 for 5.1 speaker playback.
constexpr USHORT kDgxDacSourceRouting = 0x1800;
constexpr USHORT kDgxHeadphoneRouting =
    kDgxDacSourceRouting | 0x000E;
constexpr USHORT kDgxMultichannelRouting =
    kDgxDacSourceRouting | 0x0001;
constexpr UCHAR kDmaStatusRegister = 0x40;
constexpr UCHAR kDmaPauseRegister = 0x41;
constexpr UCHAR kPlayChannelsRegister = 0x43;
constexpr UCHAR kInterruptMaskRegister = 0x44;
constexpr UCHAR kGpioDataRegister = 0xA6;
constexpr USHORT kGpioOutputEnable = 0x0100;
constexpr USHORT kGpioHeadphoneRear = 0x0080;
constexpr UCHAR kPlayFormatRegister = 0x4B;
constexpr UCHAR kI2sMultichannelFormatRegister = 0x60;
constexpr UCHAR kPlayRoutingRegister = 0xC0;
constexpr UCHAR kDmaFlushRegister = 0xE1;

// Caller holds StreamStateMutex and the playback DMA is stopped.
// Board routing follows the DG/DGX codec/relay wiring. Physical anti-pop
// timing is not yet validated; never increase gain in this routine.
BOOLEAN SelectAnalogOutput(PDGX_ADAPTER_CONTEXT Context, BOOLEAN Headphone)
{
    USHORT gpio = 0;
    if (!DgxPortRead16(Context->PortBase, Context->PortLength, kGpioDataRegister, &gpio)) {
        return FALSE;
    }
    const USHORT muted = static_cast<USHORT>(gpio & ~kGpioOutputEnable);
#ifdef DGX_VIRTUAL_HEADPHONE
    // Retain original front route by default. Explicit rear selection
    // is applied only here, with stopped DMA and the existing mute sequence.
    const BOOLEAN frontPanel = Headphone && Context->HeadphoneOutput == 0;
#else
    const BOOLEAN frontPanel = FALSE;
#endif
    const USHORT target = Headphone && !frontPanel
        ? static_cast<USHORT>(muted | kGpioHeadphoneRear)
        : static_cast<USHORT>(muted & ~kGpioHeadphoneRear);
    // Mute even when the relay is unchanged: AUXOUT selection can change.
    if (!DgxPortWrite16(Context->PortBase, Context->PortLength, kGpioDataRegister, muted)) {
        return FALSE;
    }
    LARGE_INTEGER delay;
    delay.QuadPart = -1000000; // 100 ms settling; not in the audio callback.
    (void)KeDelayExecutionThread(KernelMode, FALSE, &delay);
    if (!DgxPortWrite16(Context->PortBase, Context->PortLength, kGpioDataRegister, target) ||
        dgx_oxygen_select_output(DgxBuildRegisterIo(Context), frontPanel ? 1 : 0) == 0 ||
        (Headphone && dgx_oxygen_reapply_headphone(
            DgxBuildRegisterIo(Context), Context->HeadphoneMode, Context->DacBalance) == 0)) {
        return FALSE; // output remains disabled
    }
    (void)KeDelayExecutionThread(KernelMode, FALSE, &delay);
    return DgxPortWrite16(
        Context->PortBase, Context->PortLength, kGpioDataRegister,
        static_cast<USHORT>(target | (gpio & kGpioOutputEnable)));
}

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
    PDGX_ADAPTER_CONTEXT Context,
    BOOLEAN Capture) noexcept
    : m_References(1),
      m_Miniport(Miniport),
      m_PortStream(PortStream),
      m_Context(Context),
      m_Capture(Capture),
      m_State(KSSTATE_STOP),
      m_SampleRate(0),
      m_Channels(0),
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
    NTSTATUS stopStatus =
        (m_Context != nullptr &&
         m_Context->PowerState != PowerDeviceD0 &&
         !m_Context->InterruptState.HardwareAccessible &&
         m_Context->RunningChannels == 0)
            ? STATUS_SUCCESS
            : StopDma();

    // Remove the stream from the DPC-visible list and detach its MDL under
    // the same lock used by GetPosition and the interrupt callback.
    DGX_WAVE_RT_DMA_BUFFER releasedBuffer = {};
    if (m_Context != nullptr) {
        KIRQL oldIrql;
        KeAcquireSpinLock(&m_Context->RegisterLock, &oldIrql);
        if (!NT_SUCCESS(stopStatus) &&
            m_Context->PowerState != PowerDeviceD0 &&
            !m_Context->InterruptState.HardwareAccessible &&
            m_Context->RunningChannels == 0) {
            // A concurrent D-state transition stopped the engines while
            // this destructor was waiting for StreamStateMutex.
            stopStatus = STATUS_SUCCESS;
        }
        if (m_Capture) {
            if (m_Context->ActiveCaptureStream == this) {
                m_Context->ActiveCaptureStream = nullptr;
            }
        } else if (m_Context->ActiveRenderStream == this) {
            m_Context->ActiveRenderStream = nullptr;
        }
        if (NT_SUCCESS(stopStatus)) {
            releasedBuffer = m_DmaBuffer;
            RtlZeroMemory(&m_DmaBuffer, sizeof(m_DmaBuffer));
        }
        KeReleaseSpinLock(&m_Context->RegisterLock, oldIrql);
        InterlockedExchange(
            m_Capture ? &m_Context->CaptureStreamActive : &m_Context->RenderStreamActive,
            0);
    } else if (NT_SUCCESS(stopStatus)) {
        releasedBuffer = m_DmaBuffer;
        RtlZeroMemory(&m_DmaBuffer, sizeof(m_DmaBuffer));
    }

    // Never release pages that the controller might still be reading or
    // writing. A failed hardware stop is a deliberate leak rather than DMA
    // into freed physical memory during teardown.
    if (releasedBuffer.Mdl != nullptr && m_PortStream != nullptr) {
        DgxFreeContiguousDmaBuffer(m_PortStream, &releasedBuffer);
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
    ULONG* Channels,
    ULONG* BlockAlign,
    UCHAR* PlayFormat,
    USHORT* I2sBits) const
{
    if (DataFormat == nullptr || SampleRate == nullptr || Channels == nullptr ||
        BlockAlign == nullptr || PlayFormat == nullptr || I2sBits == nullptr ||
        DataFormat->FormatSize < sizeof(KSDATAFORMAT_WAVEFORMATEX) ||
        !IsEqualGUIDAligned(DataFormat->MajorFormat, KSDATAFORMAT_TYPE_AUDIO) ||
        !IsEqualGUIDAligned(DataFormat->SubFormat, KSDATAFORMAT_SUBTYPE_PCM) ||
        !IsEqualGUIDAligned(DataFormat->Specifier, KSDATAFORMAT_SPECIFIER_WAVEFORMATEX)) {
        return FALSE;
    }

    auto* waveFormat = &reinterpret_cast<PKSDATAFORMAT_WAVEFORMATEX>(DataFormat)->WaveFormatEx;
    const ULONG channels = waveFormat->nChannels;
#ifdef DGX_VIRTUAL_HEADPHONE
    const bool renderSupported = (channels == 2 || channels == 8) &&
        (waveFormat->nSamplesPerSec == 48000 || waveFormat->nSamplesPerSec == 96000);
#else
    const bool renderSupported = channels == 2 || channels == 6;
#endif
    if ((m_Capture && channels != 2) ||
        (!m_Capture && !renderSupported) ||
        (channels > 2 && waveFormat->wFormatTag != WAVE_FORMAT_EXTENSIBLE) ||
        static_cast<ULONGLONG>(waveFormat->nAvgBytesPerSec) !=
            static_cast<ULONGLONG>(waveFormat->nSamplesPerSec) * waveFormat->nBlockAlign ||
        (waveFormat->wFormatTag != WAVE_FORMAT_PCM &&
         waveFormat->wFormatTag != WAVE_FORMAT_EXTENSIBLE)) {
        return FALSE;
    }

    UCHAR playFormat = 0;
    USHORT i2sBits = 0;
    if (waveFormat->wFormatTag == WAVE_FORMAT_PCM) {
        if (waveFormat->wBitsPerSample != 16 ||
            waveFormat->nBlockAlign != channels * sizeof(SHORT)) {
            return FALSE;
        }
    } else {
        constexpr ULONG extensibleSize =
            sizeof(KSDATAFORMAT_WAVEFORMATEX) +
            sizeof(WAVEFORMATEXTENSIBLE) - sizeof(WAVEFORMATEX);
        if (DataFormat->FormatSize < extensibleSize ||
            waveFormat->cbSize < sizeof(WAVEFORMATEXTENSIBLE) - sizeof(WAVEFORMATEX)) {
            return FALSE;
        }
        auto* extensible = reinterpret_cast<PWAVEFORMATEXTENSIBLE>(waveFormat);
        if (!IsEqualGUIDAligned(extensible->SubFormat, KSDATAFORMAT_SUBTYPE_PCM)) {
            return FALSE;
        }
        if ((channels == 6 && extensible->dwChannelMask != KSAUDIO_SPEAKER_5POINT1) ||
            (channels == 8 && extensible->dwChannelMask != KSAUDIO_SPEAKER_7POINT1_SURROUND)) {
            return FALSE;
        }
        if (waveFormat->wBitsPerSample == 16 &&
            waveFormat->nBlockAlign == channels * sizeof(SHORT) &&
            extensible->Samples.wValidBitsPerSample == 16) {
            // 16-bit PCM in a 16-bit container.
        } else if (waveFormat->wBitsPerSample == 32 &&
                   waveFormat->nBlockAlign == channels * sizeof(ULONG) &&
                   extensible->Samples.wValidBitsPerSample == 24) {
            // The CMI8786 transports 24 significant bits in 32-bit slots.
            playFormat = 0x01;
            i2sBits = 0x0080;
        } else {
            return FALSE;
        }
    }

    if (RateRegisterValue(waveFormat->nSamplesPerSec) == MAXULONG) {
        return FALSE;
    }

    *SampleRate = waveFormat->nSamplesPerSec;
    *Channels = channels;
    *BlockAlign = waveFormat->nBlockAlign;
    *PlayFormat = playFormat;
    *I2sBits = i2sBits;
    return TRUE;
}

STDMETHODIMP_(NTSTATUS) DgxWaveRtStream::SetFormat(PKSDATAFORMAT DataFormat)
{
    PAGED_CODE();

    ULONG sampleRate = 0;
    ULONG channels = 0;
    ULONG blockAlign = 0;
    UCHAR playFormat = 0;
    USHORT i2sBits = 0;
    if (!ValidateFormat(DataFormat, &sampleRate, &channels, &blockAlign, &playFormat, &i2sBits)) {
        return STATUS_NO_MATCH;
    }
    if (m_Context == nullptr || m_Context->PowerState != PowerDeviceD0 ||
        !m_Context->HardwareReady || !m_Context->InterruptState.HardwareAccessible) {
        return STATUS_DEVICE_NOT_READY;
    }

    (void)KeWaitForSingleObject(
        &m_Context->StreamStateMutex, Executive, KernelMode, FALSE, nullptr);
    if (m_Context->PowerState != PowerDeviceD0 || !m_Context->HardwareReady ||
        !m_Context->InterruptState.HardwareAccessible) {
        KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);
        return STATUS_DEVICE_NOT_READY;
    }
    if (m_State != KSSTATE_STOP || m_DmaBuffer.Mdl != nullptr) {
        KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);
        return STATUS_DEVICE_BUSY;
    }

    const ULONG codecConfigured = m_Capture
        ? DgxConfigureAdcRate(m_Context, sampleRate)
        : DgxConfigureDacRate(m_Context, sampleRate);
    if (codecConfigured == 0) {
        KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);
        return STATUS_IO_TIMEOUT;
    }

    const UCHAR rate = static_cast<UCHAR>(RateRegisterValue(sampleRate));
    const USHORT mclk = sampleRate <= 48000 ? 0x0010 : 0x0000;
    // The DGX CS4245 uses left-justified serial audio and is clocked as I2S
    // master. The Oxygen formatter must use the same framing and master mode.
    const USHORT i2sFormat = static_cast<USHORT>(
        rate | mclk | i2sBits | kI2sLeftJustified | kI2sMaster);

    BOOLEAN configured = FALSE;
    if (m_Capture) {
        // Recording engine A receives the CS4245's first I2S ADC pair.
        configured =
            DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                          kRecordFormatRegister, playFormat) &&
            DgxPortWrite16(m_Context->PortBase, m_Context->PortLength,
                           kI2sAFormatRegister, i2sFormat) &&
            DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                          kRecordRoutingRegister, 0x00);
    } else {
        // Stereo output uses the multichannel playback DMA engine. The DGX
        // headphone DAC is the first I2S pair; the remaining DAC pairs mute.
        const UCHAR playChannels = channels == 8 ? 0x03 : (channels == 6 ? 0x02 : 0x00);
        // Windows 5.1 order is FL, FR, FC, LFE, BL, BR. The DGX board
        // wires I2S2 to center/LFE, I2S3 to surround, and I2S4 to front;
        // Six-channel mode routes physical speakers. Eight-channel virtual
        // mode uses DMA width 8 but only the first DAC pair is audible.
        const USHORT playRouting = channels == 6
            ? kDgxMultichannelRouting
            : kDgxHeadphoneRouting;
        configured =
            DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                          kPlayChannelsRegister, playChannels) &&
            DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                          kPlayFormatRegister, static_cast<UCHAR>(playFormat << 2)) &&
            DgxPortWrite16(m_Context->PortBase, m_Context->PortLength,
                           kI2sMultichannelFormatRegister, i2sFormat) &&
            DgxPortWrite16(m_Context->PortBase, m_Context->PortLength,
                           kPlayRoutingRegister, playRouting) &&
            SelectAnalogOutput(m_Context, channels != 6);
    }

    if (!configured) {
        KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }

    m_SampleRate = sampleRate;
    m_Channels = channels;
    m_BlockAlign = blockAlign;
    KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);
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
        m_Context->PowerState != PowerDeviceD0 || !m_Context->HardwareReady ||
        !m_Context->InterruptState.HardwareAccessible ||
        AudioBufferMdl == nullptr || ActualSize == nullptr ||
        OffsetFromFirstPage == nullptr || CacheType == nullptr ||
        RequestedSize == 0 || m_BlockAlign == 0 ||
        RequestedSize < m_BlockAlign ||
        m_DmaBuffer.Mdl != nullptr ||
        NotificationCount == 0) {
        return STATUS_INVALID_PARAMETER;
    }

    // The physical allocation is page-rounded, while every DMA period must
    // also end on a complete interleaved audio-frame boundary.
    const ULONGLONG periodAlignment =
        static_cast<ULONGLONG>(m_BlockAlign) * NotificationCount;
    auto gcd = [](ULONGLONG left, ULONGLONG right) noexcept {
        while (right != 0) {
            const ULONGLONG remainder = left % right;
            left = right;
            right = remainder;
        }
        return left;
    };
    const ULONGLONG alignment =
        (static_cast<ULONGLONG>(PAGE_SIZE) / gcd(PAGE_SIZE, periodAlignment)) *
        periodAlignment;
    if (alignment == 0 || alignment > MAXULONG ||
        RequestedSize > MAXULONG - static_cast<ULONG>(alignment - 1)) {
        return STATUS_INTEGER_OVERFLOW;
    }
    const ULONG roundedSize = static_cast<ULONG>(
        ((static_cast<ULONGLONG>(RequestedSize) + alignment - 1) / alignment) * alignment);
    const ULONG periodBytes = roundedSize / NotificationCount;
    if (periodBytes < 64 || (periodBytes & 3) != 0 ||
        (periodBytes % m_BlockAlign) != 0) {
        return STATUS_INVALID_PARAMETER;
    }

    const UCHAR dmaMask = m_Capture ? kDmaCaptureAMask : kDmaMultichannelMask;
    const UCHAR dmaEngine = m_Capture
        ? DGX_DMA_ENGINE_STEREO
        : DGX_DMA_ENGINE_MULTICHANNEL;
    NTSTATUS status = DgxAllocateContiguousDmaBuffer(
        m_PortStream,
        dmaEngine,
        roundedSize,
        periodBytes,
        &m_DmaBuffer);
    if (!NT_SUCCESS(status)) {
        return status;
    }

    if (m_DmaBuffer.BufferBytes != roundedSize ||
        (m_DmaBuffer.BufferBytes % (static_cast<ULONGLONG>(NotificationCount) * m_BlockAlign)) != 0 ||
        m_DmaBuffer.BufferBytes % NotificationCount != 0 ||
        m_DmaBuffer.PeriodBytes != periodBytes) {
        DgxFreeContiguousDmaBuffer(m_PortStream, &m_DmaBuffer);
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }

    if (m_Capture &&
        (m_DmaBuffer.BufferCountDwordsMinusOne > MAXUSHORT ||
         m_DmaBuffer.PeriodCountDwordsMinusOne > MAXUSHORT)) {
        DgxFreeContiguousDmaBuffer(m_PortStream, &m_DmaBuffer);
        return STATUS_INVALID_BUFFER_SIZE;
    }

    // Serialize all engine register programming and the shared flush-register
    // transaction with stream start/stop and the other engine's allocation.
    (void)KeWaitForSingleObject(
        &m_Context->StreamStateMutex, Executive, KernelMode, FALSE, nullptr);
    if (m_Context->PowerState != PowerDeviceD0 || !m_Context->HardwareReady ||
        !m_Context->InterruptState.HardwareAccessible) {
        KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);
        DgxFreeContiguousDmaBuffer(m_PortStream, &m_DmaBuffer);
        return STATUS_DEVICE_NOT_READY;
    }

    BOOLEAN programmed = FALSE;
    if (m_Capture) {
        programmed =
            DgxPortWrite32(m_Context->PortBase, m_Context->PortLength,
                           kDmaAAddressRegister, m_DmaBuffer.PhysicalAddress.LowPart) &&
            DgxPortWrite16(m_Context->PortBase, m_Context->PortLength,
                           kDmaACountRegister,
                           static_cast<USHORT>(m_DmaBuffer.BufferCountDwordsMinusOne)) &&
            DgxPortWrite16(m_Context->PortBase, m_Context->PortLength,
                           kDmaATCountRegister,
                           static_cast<USHORT>(m_DmaBuffer.PeriodCountDwordsMinusOne));
    } else {
        programmed =
            DgxPortWrite32(m_Context->PortBase, m_Context->PortLength,
                           kDmaMultichannelAddressRegister, m_DmaBuffer.PhysicalAddress.LowPart) &&
            DgxPortWrite32(m_Context->PortBase, m_Context->PortLength,
                           kDmaMultichannelCountRegister,
                           m_DmaBuffer.BufferCountDwordsMinusOne) &&
            DgxPortWrite32(m_Context->PortBase, m_Context->PortLength,
                           kDmaMultichannelTCountRegister,
                           m_DmaBuffer.PeriodCountDwordsMinusOne);
    }
    if (!programmed) {
        KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);
        DgxFreeContiguousDmaBuffer(m_PortStream, &m_DmaBuffer);
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }

    UCHAR flush = 0;
    BOOLEAN flushOk =
        DgxPortRead8(m_Context->PortBase, m_Context->PortLength,
                     kDmaFlushRegister, &flush) &&
        DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                      kDmaFlushRegister, static_cast<UCHAR>(flush | dmaMask));
    if (flushOk) {
        // Re-read after setting our bit so unrelated engine bits are preserved.
        UCHAR currentFlush = 0;
        flushOk =
            DgxPortRead8(m_Context->PortBase, m_Context->PortLength,
                         kDmaFlushRegister, &currentFlush) &&
            DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                          kDmaFlushRegister,
                          static_cast<UCHAR>(currentFlush & ~dmaMask));
    }

    KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);
    if (!flushOk) {
        DgxFreeContiguousDmaBuffer(m_PortStream, &m_DmaBuffer);
        return STATUS_DEVICE_CONFIGURATION_ERROR;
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

    if (AudioBufferMdl == nullptr || m_DmaBuffer.Mdl != AudioBufferMdl ||
        m_Context == nullptr || m_PortStream == nullptr) {
        return;
    }
    const BOOLEAN alreadyPoweredDown =
        m_Context != nullptr &&
        m_Context->PowerState != PowerDeviceD0 &&
        !m_Context->InterruptState.HardwareAccessible &&
        m_Context->RunningChannels == 0;
    if (!alreadyPoweredDown && !NT_SUCCESS(StopDma())) {
        // Keep the MDL alive if the hardware could not be proven stopped.
        return;
    }

    (void)KeWaitForSingleObject(
        &m_Context->StreamStateMutex, Executive, KernelMode, FALSE, nullptr);
    if (m_Context->PowerState != PowerDeviceD0 &&
        (m_Context->InterruptState.HardwareAccessible ||
         m_Context->RunningChannels != 0)) {
        KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);
        return;
    }

    DGX_WAVE_RT_DMA_BUFFER releasedBuffer = {};
    KIRQL oldIrql;
    KeAcquireSpinLock(&m_Context->RegisterLock, &oldIrql);
    releasedBuffer = m_DmaBuffer;
    RtlZeroMemory(&m_DmaBuffer, sizeof(m_DmaBuffer));
    m_NotificationCount = 0;
    KeReleaseSpinLock(&m_Context->RegisterLock, oldIrql);
    KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);

    DgxFreeContiguousDmaBuffer(m_PortStream, &releasedBuffer);
}

STDMETHODIMP_(NTSTATUS) DgxWaveRtStream::AllocateBufferWithNotification(
    ULONG NotificationCount,
    ULONG RequestedSize,
    PMDL* AudioBufferMdl,
    ULONG* ActualSize,
    ULONG* OffsetFromFirstPage,
    MEMORY_CACHING_TYPE* CacheType)
{
    if (NotificationCount == 0) {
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

BOOLEAN DgxWaveRtStream::TryAddRef() noexcept
{
    LONG current = InterlockedCompareExchange(&m_References, 0, 0);
    while (current > 0 && current < MAXLONG) {
        const LONG observed = InterlockedCompareExchange(
            &m_References, current + 1, current);
        if (observed == current) {
            return TRUE;
        }
        current = observed;
    }
    return FALSE;
}

// Called at PASSIVE_LEVEL with Context->StreamStateMutex held. The controller
// has just been reinitialized; restore the codec clock, stream format and DMA
// descriptors, but leave every engine stopped and paused for PortCls to resume.
NTSTATUS DgxWaveRtStream::RestoreHardware()
{
    PAGED_CODE();
    if (m_Context == nullptr || m_Context->PowerState != PowerDeviceD0 ||
        !m_Context->InterruptState.HardwareAccessible || m_SampleRate == 0 ||
        m_Channels == 0 || m_BlockAlign == 0) {
        return STATUS_DEVICE_NOT_READY;
    }

    const ULONG codecConfigured = m_Capture
        ? DgxConfigureAdcRate(m_Context, m_SampleRate)
        : DgxConfigureDacRate(m_Context, m_SampleRate);
    if (codecConfigured == 0) {
        return STATUS_IO_TIMEOUT;
    }

    const ULONG rateValue = RateRegisterValue(m_SampleRate);
    if (rateValue == MAXULONG) {
        return STATUS_NOT_SUPPORTED;
    }
    const UCHAR rate = static_cast<UCHAR>(rateValue);
    const USHORT mclk = m_SampleRate <= 48000 ? 0x0010 : 0x0000;
    const USHORT i2sFormat = static_cast<USHORT>(
        rate | mclk | (m_BlockAlign / m_Channels == 4 ? 0x0080 : 0) |
        kI2sLeftJustified | kI2sMaster);

    BOOLEAN configured = FALSE;
    if (m_Capture) {
        configured =
            DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                          kRecordFormatRegister,
                          m_BlockAlign / m_Channels == 4 ? 0x01 : 0x00) &&
            DgxPortWrite16(m_Context->PortBase, m_Context->PortLength,
                           kI2sAFormatRegister, i2sFormat) &&
            DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                          kRecordRoutingRegister, 0x00);
    } else {
        const UCHAR playChannels = m_Channels == 8 ? 0x03 : (m_Channels == 6 ? 0x02 : 0x00);
        const USHORT routing = m_Channels == 6
            ? kDgxMultichannelRouting
            : kDgxHeadphoneRouting;
        const UCHAR playFormat = m_BlockAlign / m_Channels == 4 ? 0x04 : 0x00;
        configured =
            DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                          kPlayChannelsRegister, playChannels) &&
            DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                          kPlayFormatRegister, playFormat) &&
            DgxPortWrite16(m_Context->PortBase, m_Context->PortLength,
                           kI2sMultichannelFormatRegister, i2sFormat) &&
            DgxPortWrite16(m_Context->PortBase, m_Context->PortLength,
                           kPlayRoutingRegister, routing) &&
            SelectAnalogOutput(m_Context, m_Channels != 6);
    }
    if (!configured) {
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }

    if (m_DmaBuffer.Mdl == nullptr) {
        return STATUS_SUCCESS;
    }

    const UCHAR dmaMask = m_Capture ? kDmaCaptureAMask : kDmaMultichannelMask;
    BOOLEAN programmed = FALSE;
    if (m_Capture) {
        if (m_DmaBuffer.BufferCountDwordsMinusOne > MAXUSHORT ||
            m_DmaBuffer.PeriodCountDwordsMinusOne > MAXUSHORT) {
            return STATUS_INVALID_BUFFER_SIZE;
        }
        programmed =
            DgxPortWrite32(m_Context->PortBase, m_Context->PortLength,
                           kDmaAAddressRegister, m_DmaBuffer.PhysicalAddress.LowPart) &&
            DgxPortWrite16(m_Context->PortBase, m_Context->PortLength,
                           kDmaACountRegister,
                           static_cast<USHORT>(m_DmaBuffer.BufferCountDwordsMinusOne)) &&
            DgxPortWrite16(m_Context->PortBase, m_Context->PortLength,
                           kDmaATCountRegister,
                           static_cast<USHORT>(m_DmaBuffer.PeriodCountDwordsMinusOne));
    } else {
        programmed =
            DgxPortWrite32(m_Context->PortBase, m_Context->PortLength,
                           kDmaMultichannelAddressRegister,
                           m_DmaBuffer.PhysicalAddress.LowPart) &&
            DgxPortWrite32(m_Context->PortBase, m_Context->PortLength,
                           kDmaMultichannelCountRegister,
                           m_DmaBuffer.BufferCountDwordsMinusOne) &&
            DgxPortWrite32(m_Context->PortBase, m_Context->PortLength,
                           kDmaMultichannelTCountRegister,
                           m_DmaBuffer.PeriodCountDwordsMinusOne);
    }
    if (!programmed) {
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }

    UCHAR flush = 0;
    if (!DgxPortRead8(m_Context->PortBase, m_Context->PortLength,
                      kDmaFlushRegister, &flush) ||
        !DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                       kDmaFlushRegister, static_cast<UCHAR>(flush | dmaMask))) {
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }
    UCHAR currentFlush = 0;
    if (!DgxPortRead8(m_Context->PortBase, m_Context->PortLength,
                      kDmaFlushRegister, &currentFlush) ||
        !DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                       kDmaFlushRegister,
                       static_cast<UCHAR>(currentFlush & ~dmaMask))) {
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }
    return STATUS_SUCCESS;
}

VOID DgxWaveRtStream::OnDmaInterrupt(ULONG ElapsedChannels)
{
    const ULONG dmaMask = m_Capture ? kDmaCaptureAMask : kDmaMultichannelMask;
    if ((ElapsedChannels & dmaMask) == 0) {
        return;
    }
    for (PLIST_ENTRY link = m_NotificationEvents.Flink;
         link != &m_NotificationEvents; link = link->Flink) {
        auto* entry = CONTAINING_RECORD(link, NotificationEntry, Link);
        KeSetEvent(entry->Event, IO_NO_INCREMENT, FALSE);
    }
}

NTSTATUS DgxWaveRtStream::StopDma()
{
    if (m_Context == nullptr || m_Context->PortBase == nullptr ||
        m_Context->PowerState != PowerDeviceD0 || !m_Context->HardwareReady ||
        !m_Context->InterruptState.HardwareAccessible ||
        m_Context->InterruptSync == nullptr) {
        return STATUS_DEVICE_NOT_READY;
    }

    (void)KeWaitForSingleObject(
        &m_Context->StreamStateMutex, Executive, KernelMode, FALSE, nullptr);
    if (m_Context->PowerState != PowerDeviceD0 || !m_Context->HardwareReady ||
        !m_Context->InterruptState.HardwareAccessible ||
        m_Context->InterruptSync == nullptr) {
        KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);
        return STATUS_DEVICE_NOT_READY;
    }

    const UCHAR dmaMask = m_Capture ? kDmaCaptureAMask : kDmaMultichannelMask;
    const ULONG nextRunning = m_Context->RunningChannels & ~dmaMask;
    const USHORT nextInterruptMask = static_cast<USHORT>(
        m_Context->InterruptMask & ~dmaMask);

    // First mask this engine's interrupt source under IInterruptSync so the
    // ISR cannot report progress while its DMA buffer is being released.
    NTSTATUS status = DgxUpdateInterruptState(
        m_Context->InterruptSync,
        &m_Context->InterruptState,
        nextInterruptMask,
        static_cast<USHORT>(nextRunning));
    if (!NT_SUCCESS(status)) {
        KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);
        return status;
    }
    m_Context->RunningChannels = nextRunning;
    m_Context->InterruptMask = nextInterruptMask;

    // Stop only this engine; preserve the other engine's run bit. Set the
    // pause bit as well so the engine remains quiescent after STOP.
    const BOOLEAN runBitCleared = DgxPortWrite8(
        m_Context->PortBase, m_Context->PortLength,
        kDmaStatusRegister, static_cast<UCHAR>(nextRunning));
    UCHAR paused = 0;
    const BOOLEAN pauseRead = DgxPortRead8(
        m_Context->PortBase, m_Context->PortLength,
        kDmaPauseRegister, &paused);
    const BOOLEAN pauseSet = pauseRead && DgxPortWrite8(
        m_Context->PortBase, m_Context->PortLength,
        kDmaPauseRegister, static_cast<UCHAR>(paused | dmaMask));
    if (!runBitCleared || !pauseSet) {
        KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }

    UCHAR flush = 0;
    BOOLEAN flushOk =
        DgxPortRead8(m_Context->PortBase, m_Context->PortLength,
                     kDmaFlushRegister, &flush) &&
        DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                      kDmaFlushRegister, static_cast<UCHAR>(flush | dmaMask));
    if (flushOk) {
        UCHAR currentFlush = 0;
        flushOk =
            DgxPortRead8(m_Context->PortBase, m_Context->PortLength,
                         kDmaFlushRegister, &currentFlush) &&
            DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                          kDmaFlushRegister,
                          static_cast<UCHAR>(currentFlush & ~dmaMask));
    }

    KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);
    return flushOk ? STATUS_SUCCESS : STATUS_DEVICE_CONFIGURATION_ERROR;
}

STDMETHODIMP_(NTSTATUS) DgxWaveRtStream::SetState(KSSTATE State)
{
    PAGED_CODE();
    if (State > KSSTATE_RUN || m_Context == nullptr) {
        return STATUS_INVALID_PARAMETER;
    }
    if (m_Context->PowerState != PowerDeviceD0 ||
        !m_Context->InterruptState.HardwareAccessible) {
        if (State == KSSTATE_STOP || State == KSSTATE_ACQUIRE || State == KSSTATE_PAUSE) {
            m_State = State;
            return STATUS_SUCCESS;
        }
        return STATUS_DEVICE_NOT_READY;
    }
    if (!m_Context->HardwareReady || m_Context->InterruptSync == nullptr) {
        return STATUS_DEVICE_NOT_READY;
    }
    if (State == m_State) {
        return STATUS_SUCCESS;
    }

    const USHORT dmaMask = m_Capture ? kDmaCaptureAMask : kDmaMultichannelMask;

    if (State == KSSTATE_RUN) {
        if (m_DmaBuffer.Mdl == nullptr) {
            return STATUS_DEVICE_NOT_READY;
        }

        (void)KeWaitForSingleObject(
            &m_Context->StreamStateMutex, Executive, KernelMode, FALSE, nullptr);
        if (m_Context->PowerState != PowerDeviceD0 || !m_Context->HardwareReady ||
            !m_Context->InterruptState.HardwareAccessible) {
            KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);
            return STATUS_DEVICE_NOT_READY;
        }

        const ULONG nextRunning = m_Context->RunningChannels | dmaMask;
        const USHORT nextInterruptMask = static_cast<USHORT>(
            m_Context->InterruptMask |
            (m_NotificationCount != 0 ? dmaMask : 0));
        NTSTATUS status = DgxUpdateInterruptState(
            m_Context->InterruptSync,
            &m_Context->InterruptState,
            nextInterruptMask,
            static_cast<USHORT>(nextRunning));
        if (!NT_SUCCESS(status)) {
            KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);
            return status;
        }

        UCHAR paused = 0;
        if (!DgxPortRead8(m_Context->PortBase, m_Context->PortLength,
                          kDmaPauseRegister, &paused) ||
            !DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                           kDmaPauseRegister,
                           static_cast<UCHAR>(paused & ~dmaMask)) ||
            !DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                           kDmaStatusRegister,
                           static_cast<UCHAR>(nextRunning))) {
            // Keep the controller and interrupt policy quiescent on a failed
            // start rather than leaving a half-enabled stream behind.
            (void)DgxUpdateInterruptState(
                m_Context->InterruptSync,
                &m_Context->InterruptState,
                m_Context->InterruptMask,
                static_cast<USHORT>(m_Context->RunningChannels));
            KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);
            return STATUS_DEVICE_CONFIGURATION_ERROR;
        }

        m_Context->RunningChannels = nextRunning;
        m_Context->InterruptMask = nextInterruptMask;
        KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);
        m_State = KSSTATE_RUN;
        return STATUS_SUCCESS;
    }

    if (State == KSSTATE_PAUSE && m_State == KSSTATE_RUN) {
        (void)KeWaitForSingleObject(
            &m_Context->StreamStateMutex, Executive, KernelMode, FALSE, nullptr);
        if (m_Context->PowerState != PowerDeviceD0 || !m_Context->HardwareReady ||
            !m_Context->InterruptState.HardwareAccessible) {
            KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);
            return STATUS_DEVICE_NOT_READY;
        }

        UCHAR paused = 0;
        if (!DgxPortRead8(m_Context->PortBase, m_Context->PortLength,
                          kDmaPauseRegister, &paused) ||
            !DgxPortWrite8(m_Context->PortBase, m_Context->PortLength,
                           kDmaPauseRegister,
                           static_cast<UCHAR>(paused | dmaMask))) {
            KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);
            return STATUS_DEVICE_CONFIGURATION_ERROR;
        }

        const USHORT nextInterruptMask = static_cast<USHORT>(
            m_Context->InterruptMask & ~dmaMask);
        NTSTATUS status = DgxUpdateInterruptState(
            m_Context->InterruptSync,
            &m_Context->InterruptState,
            nextInterruptMask,
            static_cast<USHORT>(m_Context->RunningChannels));
        if (!NT_SUCCESS(status)) {
            (void)DgxPortWrite8(
                m_Context->PortBase, m_Context->PortLength,
                kDmaPauseRegister, static_cast<UCHAR>(paused & ~dmaMask));
            KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);
            return status;
        }

        m_Context->InterruptMask = nextInterruptMask;
        KeReleaseMutex(&m_Context->StreamStateMutex, FALSE);
        m_State = State;
        return STATUS_SUCCESS;
    }

    if (State == KSSTATE_ACQUIRE || State == KSSTATE_STOP) {
        const NTSTATUS status = StopDma();
        if (!NT_SUCCESS(status)) {
            return status;
        }
        m_State = State;
        return STATUS_SUCCESS;
    }

    m_State = State;
    return STATUS_SUCCESS;
}

STDMETHODIMP_(NTSTATUS) DgxWaveRtStream::GetPosition(PKSAUDIO_POSITION Position)
{
    if (Position == nullptr || m_Context == nullptr) {
        return STATUS_DEVICE_NOT_READY;
    }

    KIRQL oldIrql;
    KeAcquireSpinLock(&m_Context->RegisterLock, &oldIrql);
    if (m_DmaBuffer.Mdl == nullptr ||
        m_Context->PowerState != PowerDeviceD0 ||
        !m_Context->HardwareReady ||
        !m_Context->InterruptState.HardwareAccessible) {
        KeReleaseSpinLock(&m_Context->RegisterLock, oldIrql);
        return STATUS_DEVICE_NOT_READY;
    }

    ULONG currentAddress = 0;
    const UCHAR addressRegister = m_Capture
        ? kDmaAAddressRegister
        : kDmaMultichannelAddressRegister;
    if (!DgxPortRead32(m_Context->PortBase, m_Context->PortLength,
                       addressRegister, &currentAddress)) {
        KeReleaseSpinLock(&m_Context->RegisterLock, oldIrql);
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }

    const ULONGLONG base = m_DmaBuffer.PhysicalAddress.QuadPart;
    const ULONGLONG current = currentAddress;
    const ULONGLONG end = base + m_DmaBuffer.BufferBytes;
    if (current < base || current > end) {
        KeReleaseSpinLock(&m_Context->RegisterLock, oldIrql);
        return STATUS_DEVICE_DATA_ERROR;
    }

    const ULONGLONG offset = current == end ? 0 : current - base;
    Position->PlayOffset = offset;
    Position->WriteOffset = offset;
    KeReleaseSpinLock(&m_Context->RegisterLock, oldIrql);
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
    // Upstream Oxygen PCM code reports 1024 bytes for multichannel
    // playback and 256 bytes for the stereo recording engines.
    Latency->ChipsetDelay = 0;
    Latency->CodecDelay = 0;
    Latency->FifoSize = m_Capture ? 256 : 1024;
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
    auto* render = static_cast<DgxWaveRtStream*>(adapter->ActiveRenderStream);
    auto* capture = static_cast<DgxWaveRtStream*>(adapter->ActiveCaptureStream);
    if (render != nullptr) {
        render->OnDmaInterrupt(ElapsedChannels);
    }
    if (capture != nullptr) {
        capture->OnDmaInterrupt(ElapsedChannels);
    }
    KeReleaseSpinLockFromDpcLevel(&adapter->RegisterLock);
}


extern "C"
NTSTATUS DgxAdapterPowerChangeState(
    PDGX_ADAPTER_CONTEXT Context,
    DEVICE_POWER_STATE NewState)
{
    PAGED_CODE();
    if (Context == nullptr || NewState < PowerDeviceD0 ||
        NewState > PowerDeviceD3 || Context->PortBase == nullptr) {
        return STATUS_INVALID_PARAMETER;
    }
    if (NewState == Context->PowerState &&
        (NewState != PowerDeviceD0 || Context->HardwareReady)) {
        return STATUS_SUCCESS;
    }

    (void)KeWaitForSingleObject(
        &Context->StreamStateMutex, Executive, KernelMode, FALSE, nullptr);

    if (NewState != PowerDeviceD0) {
        NTSTATUS status = STATUS_SUCCESS;
        if (Context->HardwareReady && Context->InterruptSync != nullptr) {
            status = DgxUpdateInterruptState(
                Context->InterruptSync, &Context->InterruptState, 0, 0);
        }

        // PortCls pauses active streams before this callback. Stop both DGX
        // engines, mask controller interrupts and leave the engines paused
        // before the device enters a state in which register I/O is forbidden.
        BOOLEAN quiesced = TRUE;
        if (Context->InterruptState.HardwareAccessible) {
            // Mirror the upstream DGX suspend sequence: disable the speaker
            // amplifier GPIO before the controller leaves D0.
            USHORT gpioData = 0;
            const BOOLEAN gpioRead = DgxPortRead16(
                Context->PortBase, Context->PortLength,
                kGpioDataRegister, &gpioData);
            const BOOLEAN outputDisabled = gpioRead && DgxPortWrite16(
                Context->PortBase, Context->PortLength,
                kGpioDataRegister,
                static_cast<USHORT>(gpioData & ~kGpioOutputEnable));

            // Attempt every independent quiesce operation even if one fails.
            const BOOLEAN dmaStopped = DgxPortWrite8(
                Context->PortBase, Context->PortLength,
                kDmaStatusRegister, 0);
            UCHAR paused = 0;
            const BOOLEAN pauseRead = DgxPortRead8(
                Context->PortBase, Context->PortLength,
                kDmaPauseRegister, &paused);
            const BOOLEAN enginesPaused = pauseRead && DgxPortWrite8(
                Context->PortBase, Context->PortLength,
                kDmaPauseRegister,
                static_cast<UCHAR>(paused |
                    kDmaCaptureAMask | kDmaMultichannelMask));
            const BOOLEAN interruptsMasked = DgxPortWrite16(
                Context->PortBase, Context->PortLength,
                kInterruptMaskRegister, 0);
            quiesced = outputDisabled && dmaStopped &&
                enginesPaused && interruptsMasked;
        }

        KIRQL powerIrql;
        KeAcquireSpinLock(&Context->RegisterLock, &powerIrql);
        Context->RunningChannels = 0;
        Context->InterruptMask = 0;
        Context->HardwareReady = FALSE;
        Context->PowerState = NewState;
        Context->InterruptState.HardwareAccessible = FALSE;
        KeReleaseSpinLock(&Context->RegisterLock, powerIrql);
        KeReleaseMutex(&Context->StreamStateMutex, FALSE);

        if (!quiesced && NT_SUCCESS(status)) {
            return STATUS_DEVICE_CONFIGURATION_ERROR;
        }
        return status;
    }

    // D0 is the only state in which controller or codec registers may be
    // touched. Reinitialize the controller/CS4245 before restoring stream
    // formats and DMA descriptors.
    KIRQL powerIrql;
    KeAcquireSpinLock(&Context->RegisterLock, &powerIrql);
    Context->PowerState = PowerDeviceD0;
    Context->HardwareReady = FALSE;
    Context->InterruptState.HardwareAccessible = FALSE;
    KeReleaseSpinLock(&Context->RegisterLock, powerIrql);
    if (!Context->ResourcesValidated || Context->InterruptSync == nullptr) {
        KeReleaseMutex(&Context->StreamStateMutex, FALSE);
        return STATUS_DEVICE_NOT_READY;
    }

    const ULONG initializeResult =
        dgx_oxygen_initialize(DgxBuildRegisterIo(Context), Context->HeadphoneMode,
                              Context->DacBalance, Context->MicGain, Context->MicSource);
    if (initializeResult != 1) {
        KeReleaseMutex(&Context->StreamStateMutex, FALSE);
        return initializeResult == 2
            ? STATUS_DEVICE_NOT_CONNECTED
            : STATUS_IO_TIMEOUT;
    }

    // Initialization resets the pause register. Keep every DMA engine stopped
    // and paused while the cached stream configuration is being restored.
    const BOOLEAN dmaStopped = DgxPortWrite8(
        Context->PortBase, Context->PortLength, kDmaStatusRegister, 0);
    const BOOLEAN enginesPaused = DgxPortWrite8(
        Context->PortBase, Context->PortLength, kDmaPauseRegister,
        static_cast<UCHAR>(kDmaCaptureAMask | kDmaMultichannelMask));
    const BOOLEAN interruptsMasked = DgxPortWrite16(
        Context->PortBase, Context->PortLength, kInterruptMaskRegister, 0);
    if (!dmaStopped || !enginesPaused || !interruptsMasked) {
        KeReleaseMutex(&Context->StreamStateMutex, FALSE);
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }

    KeAcquireSpinLock(&Context->RegisterLock, &powerIrql);
    Context->InterruptState.HardwareAccessible = TRUE;
    KeReleaseSpinLock(&Context->RegisterLock, powerIrql);
    NTSTATUS status = DgxUpdateInterruptState(
        Context->InterruptSync, &Context->InterruptState, 0, 0);
    if (!NT_SUCCESS(status)) {
        KeAcquireSpinLock(&Context->RegisterLock, &powerIrql);
        Context->HardwareReady = FALSE;
        Context->InterruptState.HardwareAccessible = FALSE;
        KeReleaseSpinLock(&Context->RegisterLock, powerIrql);
        KeReleaseMutex(&Context->StreamStateMutex, FALSE);
        return status;
    }

    DgxWaveRtStream* render = nullptr;
    DgxWaveRtStream* capture = nullptr;
    KIRQL oldIrql;
    KeAcquireSpinLock(&Context->RegisterLock, &oldIrql);
    auto* renderCandidate =
        static_cast<DgxWaveRtStream*>(Context->ActiveRenderStream);
    auto* captureCandidate =
        static_cast<DgxWaveRtStream*>(Context->ActiveCaptureStream);
    if (renderCandidate != nullptr && renderCandidate->TryAddRef()) {
        render = renderCandidate;
    }
    if (captureCandidate != nullptr && captureCandidate->TryAddRef()) {
        capture = captureCandidate;
    }
    KeReleaseSpinLock(&Context->RegisterLock, oldIrql);

    if (render != nullptr) {
        status = render->RestoreHardware();
    }
    if (NT_SUCCESS(status) && capture != nullptr) {
        status = capture->RestoreHardware();
    }

    if (NT_SUCCESS(status)) {
        KeAcquireSpinLock(&Context->RegisterLock, &powerIrql);
        Context->RunningChannels = 0;
        Context->InterruptMask = 0;
        Context->HardwareReady = TRUE;
        KeReleaseSpinLock(&Context->RegisterLock, powerIrql);
    } else {
        // Fail closed: never let PortCls resume a stream against a partially
        // restored controller or a descriptor set that may be incomplete.
        (void)DgxPortWrite8(Context->PortBase, Context->PortLength,
                            kDmaStatusRegister, 0);
        (void)DgxPortWrite8(Context->PortBase, Context->PortLength,
                            kDmaPauseRegister,
                            static_cast<UCHAR>(kDmaCaptureAMask | kDmaMultichannelMask));
        (void)DgxPortWrite16(Context->PortBase, Context->PortLength,
                             kInterruptMaskRegister, 0);
        (void)DgxUpdateInterruptState(
            Context->InterruptSync, &Context->InterruptState, 0, 0);
        KeAcquireSpinLock(&Context->RegisterLock, &powerIrql);
        Context->RunningChannels = 0;
        Context->InterruptMask = 0;
        Context->HardwareReady = FALSE;
        Context->InterruptState.HardwareAccessible = FALSE;
        KeReleaseSpinLock(&Context->RegisterLock, powerIrql);
    }

    KeReleaseMutex(&Context->StreamStateMutex, FALSE);

    // Release outside StreamStateMutex: a final Release can run the stream
    // destructor, which also takes that mutex to stop its DMA engine.
    if (render != nullptr) {
        render->Release();
    }
    if (capture != nullptr) {
        capture->Release();
    }
    return status;
}
