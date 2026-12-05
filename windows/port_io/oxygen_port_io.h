#pragma once

#include <ntddk.h>
#include <portcls.h>

#ifdef __cplusplus
extern "C" {
#endif

#define DGX_OXYGEN_IO_WINDOW_BYTES 0x100

NTSTATUS DgxFindBar0Port(
    PRESOURCELIST ResourceList,
    PUCHAR* PortBase,
    ULONG* PortLength
);

BOOLEAN DgxPortRead8(PUCHAR PortBase, ULONG PortLength, UCHAR Offset, UCHAR* Value);
BOOLEAN DgxPortRead16(PUCHAR PortBase, ULONG PortLength, UCHAR Offset, USHORT* Value);
BOOLEAN DgxPortRead32(PUCHAR PortBase, ULONG PortLength, UCHAR Offset, ULONG* Value);
BOOLEAN DgxPortWrite8(PUCHAR PortBase, ULONG PortLength, UCHAR Offset, UCHAR Value);
BOOLEAN DgxPortWrite16(PUCHAR PortBase, ULONG PortLength, UCHAR Offset, USHORT Value);
BOOLEAN DgxPortWrite32(PUCHAR PortBase, ULONG PortLength, UCHAR Offset, ULONG Value);

#ifdef __cplusplus
}
#endif
