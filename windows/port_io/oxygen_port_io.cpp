#include "oxygen_port_io.h"

static BOOLEAN DgxPortRangeValid(
    PUCHAR PortBase,
    ULONG PortLength,
    UCHAR Offset,
    ULONG Width
)
{
    if (PortBase == nullptr || Width == 0) {
        return FALSE;
    }

    if ((((ULONG)Offset) & (Width - 1)) != 0) {
        return FALSE;
    }

    return ((ULONG)Offset + Width) <= PortLength;
}

extern "C"
NTSTATUS DgxFindBar0Port(
    PRESOURCELIST ResourceList,
    PUCHAR* PortBase,
    ULONG* PortLength
)
{
    if (ResourceList == nullptr || PortBase == nullptr || PortLength == nullptr) {
        return STATUS_INVALID_PARAMETER;
    }

    *PortBase = nullptr;
    *PortLength = 0;

    PCM_RESOURCE_LIST translated = ResourceList->TranslatedList();
    if (translated == nullptr) {
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }

    /*
     * Windows preserves PCI BAR resource order. Ignore non-address resources
     * (for example interrupts); the first Port/Memory descriptor is BAR0.
     * The Linux Oxygen driver independently confirms BAR0 is an I/O resource.
     * If Windows reports memory for BAR0, fail closed instead of guessing that
     * a later I/O resource is the register window.
     */
    for (ULONG fullIndex = 0; fullIndex < translated->Count; ++fullIndex) {
        PCM_FULL_RESOURCE_DESCRIPTOR full = &translated->List[fullIndex];
        PCM_PARTIAL_RESOURCE_LIST partial = &full->PartialResourceList;

        for (ULONG index = 0; index < partial->Count; ++index) {
            PCM_PARTIAL_RESOURCE_DESCRIPTOR descriptor = &partial->PartialDescriptors[index];

            if (descriptor->Type == CmResourceTypeMemory ||
                descriptor->Type == CmResourceTypeMemoryLarge) {
                return STATUS_DEVICE_CONFIGURATION_ERROR;
            }

            if (descriptor->Type == CmResourceTypePort) {
                if (descriptor->u.Port.Length < DGX_OXYGEN_IO_WINDOW_BYTES) {
                    return STATUS_DEVICE_CONFIGURATION_ERROR;
                }

                const LONGLONG signedStart = descriptor->u.Port.Start.QuadPart;
                const ULONGLONG start = static_cast<ULONGLONG>(signedStart);
                const ULONGLONG lastOffset = descriptor->u.Port.Length - 1;

                if (signedStart < 0 ||
                    start > static_cast<ULONGLONG>(MAXULONG_PTR) ||
                    lastOffset > static_cast<ULONGLONG>(MAXULONG_PTR) - start) {
                    return STATUS_DEVICE_CONFIGURATION_ERROR;
                }

                *PortBase = reinterpret_cast<PUCHAR>(static_cast<ULONG_PTR>(start));
                *PortLength = descriptor->u.Port.Length;
                return STATUS_SUCCESS;
            }
        }
    }

    return STATUS_DEVICE_CONFIGURATION_ERROR;
}


extern "C"
ULONG DgxGetInterruptCount(PRESOURCELIST ResourceList)
{
    if (ResourceList == nullptr) {
        return 0;
    }

    return ResourceList->NumberOfEntriesOfType(CmResourceTypeInterrupt);
}

extern "C"
NTSTATUS DgxGetTranslatedInterrupt(
    PRESOURCELIST ResourceList,
    ULONG InterruptIndex,
    PCM_PARTIAL_RESOURCE_DESCRIPTOR Descriptor
)
{
    if (ResourceList == nullptr || Descriptor == nullptr) {
        return STATUS_INVALID_PARAMETER;
    }

    const ULONG interruptCount =
        ResourceList->NumberOfEntriesOfType(CmResourceTypeInterrupt);
    if (InterruptIndex >= interruptCount) {
        return STATUS_NOT_FOUND;
    }

    PCM_PARTIAL_RESOURCE_DESCRIPTOR translated =
        ResourceList->FindTranslatedEntry(CmResourceTypeInterrupt, InterruptIndex);
    if (translated == nullptr || translated->Type != CmResourceTypeInterrupt) {
        return STATUS_DEVICE_CONFIGURATION_ERROR;
    }

    /*
     * Copy the translated descriptor while StartDevice owns the resource list.
     * The caller can inspect Vector, Level, Affinity, Flags and ShareDisposition
     * without retaining a pointer into a resource list that may later be freed.
     * Do not infer edge/level mode from WMI's TriggerType field.
     */
    *Descriptor = *translated;
    return STATUS_SUCCESS;
}

extern "C"
BOOLEAN DgxPortRead8(PUCHAR PortBase, ULONG PortLength, UCHAR Offset, UCHAR* Value)
{
    if (Value == nullptr || !DgxPortRangeValid(PortBase, PortLength, Offset, sizeof(UCHAR))) {
        return FALSE;
    }
    *Value = READ_PORT_UCHAR(PortBase + Offset);
    return TRUE;
}

extern "C"
BOOLEAN DgxPortRead16(PUCHAR PortBase, ULONG PortLength, UCHAR Offset, USHORT* Value)
{
    if (Value == nullptr || !DgxPortRangeValid(PortBase, PortLength, Offset, sizeof(USHORT))) {
        return FALSE;
    }
    *Value = READ_PORT_USHORT(reinterpret_cast<PUSHORT>(PortBase + Offset));
    return TRUE;
}

extern "C"
BOOLEAN DgxPortRead32(PUCHAR PortBase, ULONG PortLength, UCHAR Offset, ULONG* Value)
{
    if (Value == nullptr || !DgxPortRangeValid(PortBase, PortLength, Offset, sizeof(ULONG))) {
        return FALSE;
    }
    *Value = READ_PORT_ULONG(reinterpret_cast<PULONG>(PortBase + Offset));
    return TRUE;
}

extern "C"
BOOLEAN DgxPortWrite8(PUCHAR PortBase, ULONG PortLength, UCHAR Offset, UCHAR Value)
{
    if (!DgxPortRangeValid(PortBase, PortLength, Offset, sizeof(UCHAR))) {
        return FALSE;
    }
    WRITE_PORT_UCHAR(PortBase + Offset, Value);
    return TRUE;
}

extern "C"
BOOLEAN DgxPortWrite16(PUCHAR PortBase, ULONG PortLength, UCHAR Offset, USHORT Value)
{
    if (!DgxPortRangeValid(PortBase, PortLength, Offset, sizeof(USHORT))) {
        return FALSE;
    }
    WRITE_PORT_USHORT(reinterpret_cast<PUSHORT>(PortBase + Offset), Value);
    return TRUE;
}

extern "C"
BOOLEAN DgxPortWrite32(PUCHAR PortBase, ULONG PortLength, UCHAR Offset, ULONG Value)
{
    if (!DgxPortRangeValid(PortBase, PortLength, Offset, sizeof(ULONG))) {
        return FALSE;
    }
    WRITE_PORT_ULONG(reinterpret_cast<PULONG>(PortBase + Offset), Value);
    return TRUE;
}
