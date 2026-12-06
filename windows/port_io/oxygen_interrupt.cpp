#include "oxygen_interrupt.h"

typedef struct _DGX_INTERRUPT_UPDATE_CONTEXT {
    PDGX_INTERRUPT_STATE State;
    USHORT InterruptMask;
    USHORT RunningChannels;
} DGX_INTERRUPT_UPDATE_CONTEXT, *PDGX_INTERRUPT_UPDATE_CONTEXT;

static NTSTATUS NTAPI DgxApplyInterruptState(
    PINTERRUPTSYNC InterruptSync,
    PVOID DynamicContext
)
{
    UNREFERENCED_PARAMETER(InterruptSync);

    auto* update = static_cast<PDGX_INTERRUPT_UPDATE_CONTEXT>(DynamicContext);
    if (update == nullptr || update->State == nullptr) {
        return STATUS_INVALID_PARAMETER;
    }

    if (!DgxPortWrite16(
            update->State->PortBase,
            update->State->PortLength,
            DGX_OXYGEN_INTERRUPT_MASK,
            update->InterruptMask)) {
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }

    update->State->InterruptMask = update->InterruptMask;
    update->State->RunningChannels = update->RunningChannels;
    return STATUS_SUCCESS;
}

NTSTATUS DgxUpdateInterruptState(
    PINTERRUPTSYNC InterruptSync,
    PDGX_INTERRUPT_STATE State,
    USHORT InterruptMask,
    USHORT RunningChannels
)
{
    if (InterruptSync == nullptr || State == nullptr ||
        State->PortBase == nullptr || !State->HardwareAccessible ||
        (RunningChannels & ~0x003F) != 0) {
        return STATUS_INVALID_PARAMETER;
    }

    DGX_INTERRUPT_UPDATE_CONTEXT update = {
        State,
        InterruptMask,
        RunningChannels
    };
    return InterruptSync->CallSynchronizedRoutine(
        DgxApplyInterruptState,
        &update);
}

static VOID NTAPI DgxOxygenDeferredProcedure(
    PKDPC Dpc,
    PVOID DeferredContext,
    PVOID SystemArgument1,
    PVOID SystemArgument2
)
{
    UNREFERENCED_PARAMETER(Dpc);
    UNREFERENCED_PARAMETER(SystemArgument1);
    UNREFERENCED_PARAMETER(SystemArgument2);

    auto* state = static_cast<PDGX_INTERRUPT_STATE>(DeferredContext);
    if (state == nullptr) {
        return;
    }

    // The same KDPC can be queued on another CPU while this invocation is
    // running. Serialize callbacks and drain again if an ISR races this pass.
    if (InterlockedCompareExchange(&state->DeferredDpcActive, 1, 0) != 0) {
        return;
    }

    for (;;) {
        const ULONG pendingStatus = static_cast<ULONG>(
            InterlockedExchange(&state->PendingStatus, 0));
        const ULONG elapsedChannels = static_cast<ULONG>(
            InterlockedExchange(&state->PendingElapsedChannels, 0));

        if (state->DeferredCallback != nullptr &&
            (pendingStatus != 0 || elapsedChannels != 0)) {
            state->DeferredCallback(
                state->DeferredContext,
                pendingStatus,
                elapsedChannels);
        }

        InterlockedExchange(&state->DeferredDpcActive, 0);
        KeMemoryBarrier();

        if (InterlockedCompareExchange(&state->PendingStatus, 0, 0) == 0 &&
            InterlockedCompareExchange(&state->PendingElapsedChannels, 0, 0) == 0) {
            break;
        }

        if (InterlockedCompareExchange(&state->DeferredDpcActive, 1, 0) != 0) {
            break;
        }
    }
}

static NTSTATUS NTAPI DgxOxygenInterruptServiceRoutine(
    PINTERRUPTSYNC InterruptSync,
    PVOID DynamicContext
)
{
    UNREFERENCED_PARAMETER(InterruptSync);

    auto* state = static_cast<PDGX_INTERRUPT_STATE>(DynamicContext);
    if (state == nullptr || state->PortBase == nullptr ||
        !state->HardwareAccessible) {
        return STATUS_UNSUCCESSFUL;
    }

    USHORT status = 0;
    if (!DgxPortRead16(
            state->PortBase,
            state->PortLength,
            DGX_OXYGEN_INTERRUPT_STATUS,
            &status)) {
        return STATUS_UNSUCCESSFUL;
    }

    // The Rust no_std core owns the status decode and mask policy. This call
    // performs no allocation, locking, port I/O or deferred work.
    const ULONGLONG plan = dgx_oxygen_interrupt_plan(
        status,
        static_cast<UCHAR>(state->RunningChannels & 0x00FF),
        state->InterruptMask);

    // PortCls may share this interrupt. A zero status is not ours.
    if ((plan & DGX_PLAN_CLAIMED) == 0) {
        return STATUS_UNSUCCESSFUL;
    }

    const USHORT clear = static_cast<USHORT>(
        (plan & DGX_PLAN_ACK_MASK) >> 24);
    const USHORT nextMask = static_cast<USHORT>(
        (plan & DGX_PLAN_NEXT_MASK) >> 8);
    state->InterruptMask = nextMask;

    if (clear != 0) {
        // Match the upstream Oxygen driver's mask-toggle acknowledgement.
        (void)DgxPortWrite16(
            state->PortBase,
            state->PortLength,
            DGX_OXYGEN_INTERRUPT_MASK,
            static_cast<USHORT>(nextMask & ~clear));
        (void)DgxPortWrite16(
            state->PortBase,
            state->PortLength,
            DGX_OXYGEN_INTERRUPT_MASK,
            nextMask);
    }

    const USHORT elapsed = static_cast<USHORT>(
        plan & DGX_PLAN_ELAPSED_MASK);
    if (elapsed != 0) {
        InterlockedOr(
            &state->PendingElapsedChannels,
            static_cast<LONG>(elapsed));
    }

    USHORT deferred = 0;
    if ((plan & DGX_PLAN_FLAG_SPDIF) != 0) {
        deferred |= DGX_INT_SPDIF_INPUT_DETECT;
    }
    if ((plan & DGX_PLAN_FLAG_GPIO) != 0) {
        deferred |= DGX_INT_GPIO;
    }
    if ((plan & DGX_PLAN_FLAG_MIDI) != 0) {
        deferred |= DGX_INT_MIDI;
    }
    if ((plan & DGX_PLAN_FLAG_AC97) != 0) {
        deferred |= DGX_INT_AC97;
    }
    if (deferred != 0) {
        InterlockedOr(&state->PendingStatus, static_cast<LONG>(deferred));
    }

    if ((plan & DGX_PLAN_FLAG_SPDIF) != 0) {
        ULONG spdifControl = 0;
        if (DgxPortRead32(
                state->PortBase,
                state->PortLength,
                DGX_OXYGEN_SPDIF_CONTROL,
                &spdifControl) &&
            (spdifControl & DGX_SPDIF_W1C_MASK) != 0) {
            // Write back the sampled value: acknowledge asserted W1C bits
            // while preserving the register's read/write control fields.
            (void)DgxPortWrite32(
                state->PortBase,
                state->PortLength,
                DGX_OXYGEN_SPDIF_CONTROL,
                spdifControl);
        }
    }

    // Defer stream/event notification and any work that cannot run at DIRQL.
    if (elapsed != 0 || deferred != 0) {
        (void)KeInsertQueueDpc(&state->DeferredDpc, nullptr, nullptr);
    }

    // A non-zero controller status is claimed, including unknown status bits.
    return STATUS_SUCCESS;
}

NTSTATUS DgxConnectInterruptSync(
    PRESOURCELIST ResourceList,
    ULONG InterruptResourceIndex,
    PDGX_INTERRUPT_STATE State,
    PINTERRUPTSYNC* InterruptSync
)
{
    if (ResourceList == nullptr || State == nullptr ||
        State->PortBase == nullptr || State->DeferredCallback == nullptr ||
        InterruptSync == nullptr) {
        return STATUS_INVALID_PARAMETER;
    }

    *InterruptSync = nullptr;

    const ULONG interruptCount =
        ResourceList->NumberOfEntriesOfType(CmResourceTypeInterrupt);
    if (InterruptResourceIndex >= interruptCount) {
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }

    // Start from a quiescent controller state. No DMA or deferred source is
    // enabled until a miniport has installed its consumer path.
    State->InterruptMask = 0;
    State->RunningChannels = 0;
    State->HardwareAccessible = TRUE;
    InterlockedExchange(&State->PendingStatus, 0);
    InterlockedExchange(&State->PendingElapsedChannels, 0);
    InterlockedExchange(&State->DeferredDpcActive, 0);
    KeInitializeDpc(
        &State->DeferredDpc,
        DgxOxygenDeferredProcedure,
        State);
    if (!DgxPortWrite16(
            State->PortBase,
            State->PortLength,
            DGX_OXYGEN_INTERRUPT_MASK,
            0)) {
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }

    PINTERRUPTSYNC sync = nullptr;
    NTSTATUS status = PcNewInterruptSync(
        &sync,
        nullptr,
        ResourceList,
        InterruptResourceIndex,
        InterruptSyncModeNormal);
    if (!NT_SUCCESS(status)) {
        State->HardwareAccessible = FALSE;
        return status;
    }
    if (sync == nullptr) {
        State->HardwareAccessible = FALSE;
        return STATUS_INSUFFICIENT_RESOURCES;
    }

    status = sync->RegisterServiceRoutine(
        DgxOxygenInterruptServiceRoutine,
        State,
        TRUE);
    if (NT_SUCCESS(status)) {
        status = sync->Connect();
    }

    if (!NT_SUCCESS(status)) {
        sync->Disconnect();
        sync->Release();
        (void)KeRemoveQueueDpc(&State->DeferredDpc);
        KeFlushQueuedDpcs();
        State->DeferredCallback = nullptr;
        State->DeferredContext = nullptr;
        State->HardwareAccessible = FALSE;
        return status;
    }

    *InterruptSync = sync;
    return STATUS_SUCCESS;
}

VOID DgxDisconnectInterruptSync(
    PINTERRUPTSYNC* InterruptSync,
    PDGX_INTERRUPT_STATE State
)
{
    PAGED_CODE();

    if (InterruptSync == nullptr || *InterruptSync == nullptr) {
        return;
    }

    if (State != nullptr) {
        // Stop DMA before calling this routine. Do not touch the controller
        // after a D-state transition has made its registers inaccessible.
        if (State->HardwareAccessible) {
            (void)DgxUpdateInterruptState(*InterruptSync, State, 0, 0);
        }
    }

    (*InterruptSync)->Disconnect();
    (*InterruptSync)->Release();
    *InterruptSync = nullptr;

    if (State != nullptr) {
        (void)KeRemoveQueueDpc(&State->DeferredDpc);
    }
    // This is a teardown-only global barrier. It guarantees that no DPC can
    // still dereference its context when the owning miniport frees the state.
    KeFlushQueuedDpcs();
    if (State != nullptr) {
        State->DeferredCallback = nullptr;
        State->DeferredContext = nullptr;
        State->HardwareAccessible = FALSE;
    }
}
