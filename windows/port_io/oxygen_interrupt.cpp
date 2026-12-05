#include "oxygen_interrupt.h"

static NTSTATUS NTAPI DgxOxygenInterruptServiceRoutine(
    PINTERRUPTSYNC InterruptSync,
    PVOID DynamicContext
)
{
    UNREFERENCED_PARAMETER(InterruptSync);

    auto* state = static_cast<PDGX_INTERRUPT_STATE>(DynamicContext);
    if (state == nullptr || state->PortBase == nullptr) {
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

    // PortCls may share this interrupt. Claim only a non-zero device status.
    if (status == 0) {
        return STATUS_UNSUCCESSFUL;
    }

    const USHORT clear = static_cast<USHORT>(status & DGX_INT_CLEAR_MASK);
    if (clear != 0) {
        if ((clear & DGX_INT_SPDIF_INPUT_DETECT) != 0) {
            // The deferred SPDIF worker must re-enable this source later.
            state->InterruptMask = static_cast<USHORT>(
                state->InterruptMask & ~DGX_INT_SPDIF_INPUT_DETECT);
        }

        // Match the upstream Oxygen driver's mask-toggle acknowledgement.
        (void)DgxPortWrite16(
            state->PortBase,
            state->PortLength,
            DGX_OXYGEN_INTERRUPT_MASK,
            static_cast<USHORT>(state->InterruptMask & ~clear));
        (void)DgxPortWrite16(
            state->PortBase,
            state->PortLength,
            DGX_OXYGEN_INTERRUPT_MASK,
            state->InterruptMask);
    }

    const USHORT elapsed = static_cast<USHORT>(
        status & state->RunningChannels);
    if (elapsed != 0) {
        InterlockedOr(
            &state->PendingElapsedChannels,
            static_cast<LONG>(elapsed));
    }

    // These flags are consumed later by the miniport's DPC/service-group path.
    const USHORT deferred = static_cast<USHORT>(
        status & (DGX_INT_SPDIF_INPUT_DETECT | DGX_INT_GPIO |
                  DGX_INT_MIDI | DGX_INT_AC97));
    if (deferred != 0) {
        InterlockedOr(&state->PendingStatus, static_cast<LONG>(deferred));
    }

    if ((status & DGX_INT_SPDIF_INPUT_DETECT) != 0) {
        ULONG spdifControl = 0;
        if (DgxPortRead32(
                state->PortBase,
                state->PortLength,
                DGX_OXYGEN_SPDIF_CONTROL,
                &spdifControl)) {
            if ((spdifControl & DGX_SPDIF_W1C_MASK) != 0) {
                // Write back the sampled value: this acknowledges asserted
                // W1C status bits while preserving the register's RW controls.
                (void)DgxPortWrite32(
                    state->PortBase,
                    state->PortLength,
                    DGX_OXYGEN_SPDIF_CONTROL,
                    spdifControl);
            }
        }
    }

    // As in the upstream handler, a non-zero controller status is claimed.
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
        State->PortBase == nullptr || InterruptSync == nullptr) {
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
    InterlockedExchange(&State->PendingStatus, 0);
    InterlockedExchange(&State->PendingElapsedChannels, 0);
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
        return status;
    }
    if (sync == nullptr) {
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
        return status;
    }

    *InterruptSync = sync;
    return STATUS_SUCCESS;
}

VOID DgxDisconnectInterruptSync(PINTERRUPTSYNC* InterruptSync)
{
    if (InterruptSync == nullptr || *InterruptSync == nullptr) {
        return;
    }

    (*InterruptSync)->Disconnect();
    (*InterruptSync)->Release();
    *InterruptSync = nullptr;
}
