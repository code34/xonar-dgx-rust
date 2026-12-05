#pragma once

#include <ntddk.h>
#include <portcls.h>

#include "oxygen_port_io.h"

#ifdef __cplusplus
extern "C" {
#endif

#define DGX_OXYGEN_INTERRUPT_STATUS       0x46
#define DGX_OXYGEN_INTERRUPT_MASK         0x44
#define DGX_OXYGEN_SPDIF_CONTROL          0x70

#define DGX_INT_CHANNEL_MASK              0x003F
#define DGX_INT_SPDIF_INPUT_DETECT        0x0100
#define DGX_INT_GPIO                      0x0800
#define DGX_INT_MIDI                      0x1000
#define DGX_INT_AC97                      0x4000

#define DGX_INT_CLEAR_MASK (DGX_INT_CHANNEL_MASK | DGX_INT_SPDIF_INPUT_DETECT | DGX_INT_GPIO | DGX_INT_AC97)
#define DGX_SPDIF_W1C_MASK 0xE000

/*
 * Allocate this state from nonpaged memory and keep it alive until after
 * DgxDisconnectInterruptSync returns. Mutations of InterruptMask and
 * RunningChannels must be serialized with the same IInterruptSync object.
 */
typedef struct _DGX_INTERRUPT_STATE {
    PUCHAR PortBase;
    ULONG PortLength;
    USHORT InterruptMask;
    USHORT RunningChannels;
    volatile LONG PendingStatus;
    volatile LONG PendingElapsedChannels;
} DGX_INTERRUPT_STATE, *PDGX_INTERRUPT_STATE;

NTSTATUS DgxConnectInterruptSync(
    PRESOURCELIST ResourceList,
    ULONG InterruptResourceIndex,
    PDGX_INTERRUPT_STATE State,
    PINTERRUPTSYNC* InterruptSync
);

VOID DgxDisconnectInterruptSync(PINTERRUPTSYNC* InterruptSync);

#ifdef __cplusplus
}
#endif
