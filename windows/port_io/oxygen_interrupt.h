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

#define DGX_INT_SPDIF_INPUT_DETECT        0x0100
#define DGX_INT_GPIO                      0x0800
#define DGX_INT_MIDI                      0x1000
#define DGX_INT_AC97                      0x4000

#define DGX_SPDIF_W1C_MASK 0xE000

/*
 * The callback runs at DISPATCH_LEVEL. It must be nonpaged and nonblocking;
 * schedule PASSIVE_LEVEL work separately when required.
 */
typedef VOID (NTAPI *DGX_INTERRUPT_DEFERRED_CALLBACK)(
    PVOID Context,
    ULONG PendingStatus,
    ULONG ElapsedChannels
);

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
    volatile LONG DeferredDpcActive;
    BOOLEAN HardwareAccessible;
    KDPC DeferredDpc;
    DGX_INTERRUPT_DEFERRED_CALLBACK DeferredCallback;
    PVOID DeferredContext;
} DGX_INTERRUPT_STATE, *PDGX_INTERRUPT_STATE;

NTSTATUS DgxConnectInterruptSync(
    PRESOURCELIST ResourceList,
    ULONG InterruptResourceIndex,
    PDGX_INTERRUPT_STATE State,
    PINTERRUPTSYNC* InterruptSync
);

// Call at PASSIVE_LEVEL. Disconnects the ISR, removes a queued DPC, and waits
// for queued DPCs to finish before the caller frees State.
NTSTATUS DgxUpdateInterruptState(
    PINTERRUPTSYNC InterruptSync,
    PDGX_INTERRUPT_STATE State,
    USHORT InterruptMask,
    USHORT RunningChannels
);

// Call at PASSIVE_LEVEL after stopping DMA. Masks device interrupts before
// disconnecting the ISR and flushing the deferred callback.
VOID DgxDisconnectInterruptSync(
    PINTERRUPTSYNC* InterruptSync,
    PDGX_INTERRUPT_STATE State
);

/* Pure no_std Rust policy function; the C++ layer retains all WDK I/O. */
ULONGLONG dgx_oxygen_interrupt_plan(
    USHORT InterruptStatus,
    UCHAR RunningChannels,
    USHORT CurrentInterruptMask
);

#define DGX_PLAN_CLAIMED       (1ULL << 63)
#define DGX_PLAN_ELAPSED_MASK  0x00000000000000FFULL
#define DGX_PLAN_NEXT_MASK     0x0000000000FFFF00ULL
#define DGX_PLAN_ACK_MASK      0x000000FFFF000000ULL
#define DGX_PLAN_FLAG_SPDIF    (1ULL << 40)
#define DGX_PLAN_FLAG_GPIO     (1ULL << 41)
#define DGX_PLAN_FLAG_MIDI     (1ULL << 42)
#define DGX_PLAN_FLAG_AC97     (1ULL << 43)

#ifdef __cplusplus
}
#endif
