#pragma once

#include <ntddk.h>
#include <portcls.h>

#include "../port_io/oxygen_interrupt.h"
#include "../port_io/oxygen_port_io.h"

typedef UCHAR (NTAPI *DGX_RUST_READ8)(PVOID Context, UCHAR Register);
typedef ULONG (NTAPI *DGX_RUST_READ32)(PVOID Context, UCHAR Register);
typedef VOID (NTAPI *DGX_RUST_WRITE8)(PVOID Context, UCHAR Register, UCHAR Value);
typedef VOID (NTAPI *DGX_RUST_WRITE16)(PVOID Context, UCHAR Register, USHORT Value);
typedef VOID (NTAPI *DGX_RUST_WRITE32)(PVOID Context, UCHAR Register, ULONG Value);
typedef VOID (NTAPI *DGX_RUST_DELAY)(PVOID Context, ULONG Duration);

typedef struct _DGX_REGISTER_IO_CALLBACKS {
    PVOID Context;
    DGX_RUST_READ8 Read8;
    DGX_RUST_READ32 Read32;
    DGX_RUST_WRITE8 Write8;
    DGX_RUST_WRITE16 Write16;
    DGX_RUST_WRITE32 Write32;
    DGX_RUST_DELAY DelayUs;
    DGX_RUST_DELAY DelayMs;
} DGX_REGISTER_IO_CALLBACKS;

#ifdef __cplusplus
extern "C" {
#endif

ULONG dgx_oxygen_initialize(DGX_REGISTER_IO_CALLBACKS Callbacks, ULONG HeadphoneMode, ULONG Balance, ULONG MicGain, ULONG MicSource);
ULONG dgx_oxygen_read_levels(DGX_REGISTER_IO_CALLBACKS Callbacks);
ULONG dgx_oxygen_read_mic_source(DGX_REGISTER_IO_CALLBACKS Callbacks);
ULONG dgx_oxygen_select_mic(DGX_REGISTER_IO_CALLBACKS Callbacks, ULONG Source);
ULONG dgx_oxygen_read_playback_path(DGX_REGISTER_IO_CALLBACKS Callbacks);
ULONG dgx_oxygen_read_codec_state(DGX_REGISTER_IO_CALLBACKS Callbacks);
ULONG dgx_oxygen_set_headphone_levels(DGX_REGISTER_IO_CALLBACKS Callbacks, ULONG HeadphoneMode, ULONG Balance);
ULONG dgx_oxygen_set_levels(DGX_REGISTER_IO_CALLBACKS Callbacks, ULONG HeadphoneMode, ULONG Balance, ULONG MicGain);
ULONG dgx_oxygen_set_mic_gain(DGX_REGISTER_IO_CALLBACKS Callbacks, ULONG MicGain);
ULONG dgx_oxygen_select_output(DGX_REGISTER_IO_CALLBACKS Callbacks, ULONG FrontPanel);
ULONG dgx_oxygen_reapply_headphone(DGX_REGISTER_IO_CALLBACKS Callbacks, ULONG HeadphoneMode, ULONG Balance);
ULONG dgx_oxygen_configure_dac_rate(DGX_REGISTER_IO_CALLBACKS Callbacks, ULONG RateHz);
ULONG dgx_oxygen_configure_adc_rate(DGX_REGISTER_IO_CALLBACKS Callbacks, ULONG RateHz);

VOID NTAPI DgxWaveRtInterruptCallback(
    PVOID Context,
    ULONG PendingStatus,
    ULONG ElapsedChannels
);

#ifdef __cplusplus
}
#endif

typedef struct _DGX_ADAPTER_CONTEXT {
    PUCHAR PortBase;
    ULONG PortLength;
    CM_PARTIAL_RESOURCE_DESCRIPTOR Interrupt;
    BOOLEAN ResourcesValidated;
    ULONG HeadphoneMode;
    ULONG HeadphoneOutput; // 0 front (existing baseline), 1 rear; next graph
    ULONG DacBalance;
    ULONG MicGain;
    ULONG MicSource;
    BOOLEAN HardwareReady;
    BOOLEAN PowerManagementRegistered;
    DEVICE_POWER_STATE PowerState;
    PDEVICE_OBJECT DeviceObject;

    DGX_INTERRUPT_STATE InterruptState;
    PINTERRUPTSYNC InterruptSync;

    KSPIN_LOCK RegisterLock;
    KMUTEX StreamStateMutex;
    ULONG RunningChannels;
    USHORT InterruptMask;
    volatile LONG RenderStreamActive;
    volatile LONG CaptureStreamActive;
    PVOID ActiveRenderStream;
    PVOID ActiveCaptureStream;
} DGX_ADAPTER_CONTEXT, *PDGX_ADAPTER_CONTEXT;

#ifdef __cplusplus
extern "C" {
#endif
ULONG DgxConfigureDacRate(PDGX_ADAPTER_CONTEXT Context, ULONG RateHz);
ULONG DgxConfigureAdcRate(PDGX_ADAPTER_CONTEXT Context, ULONG RateHz);
DGX_REGISTER_IO_CALLBACKS DgxBuildRegisterIo(PDGX_ADAPTER_CONTEXT Context);
NTSTATUS DgxAdapterPowerChangeState(
    PDGX_ADAPTER_CONTEXT Context,
    DEVICE_POWER_STATE NewState
);
#ifdef __cplusplus
}
#endif
