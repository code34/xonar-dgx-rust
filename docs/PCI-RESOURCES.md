# CMI8788 PCI resource and register access

## Confirmed hardware access model

The upstream Linux Oxygen PCI probe explicitly requires:

- PCI BAR0 to have the I/O-resource flag (not a memory BAR);
- BAR0 length to be at least OXYGEN_IO_SIZE;
- the register base to be taken from PCI resource 0.

The Linux header defines OXYGEN_IO_SIZE as 0x100 bytes. The Xonar DGX therefore uses a 256-byte PCI I/O-port register window in the upstream driver model. This is stronger evidence than a generic assumption based on the controller being a PCI device.

Sources:
- Linux oxygen_lib.c, BAR0 type and length check: https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen_lib.c
- Linux oxygen.h, OXYGEN_IO_SIZE = 0x100: https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen.h
- Linux oxygen_io.c, byte/word/dword port access: https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen_io.c

## Windows translation

The Windows PnP start path inspects the translated resource list and accepts exactly one I/O-port descriptor of at least 0x100 bytes. It ignores memory descriptors belonging to other resources and fails if there are no qualifying port descriptors or more than one (ambiguous allocation). The Linux Oxygen driver independently establishes that CMI8788 BAR0 is the I/O-port register window. The Windows helper does not claim that descriptor ordering alone proves a BAR number; it uses the known device model plus the uniqueness check. A production adapter should still compare this assumption against the actual translated descriptors on the target machine before enabling register access.

The Windows register layer should use the port access primitives READ_PORT_UCHAR, READ_PORT_USHORT, READ_PORT_ULONG and corresponding WRITE_PORT_* with the translated port range. Do not call MmMapIoSpace for this I/O-port BAR. Microsoft documents MmMapIoSpace for translated memory resources; WDF's resource guidance says port resources do not require memory mapping.

Relevant Microsoft documentation:
- Resource lists and BAR ordering: https://learn.microsoft.com/en-us/windows-hardware/drivers/wdf/raw-and-translated-resources
- Mapping translated memory resources: https://learn.microsoft.com/en-us/windows-hardware/drivers/wdf/finding-and-mapping-hardware-resources
- READ_PORT_UCHAR: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/nf-wdm-read_port_uchar
- WRITE_PORT_UCHAR: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/wdm/nf-wdm-write_port_uchar

## Rust validation added

crates/dgx-hw/src/pci.rs models the selected translated BAR0 descriptor and validates:
- resource kind is port I/O;
- resource length is nonzero and at least 0x100;
- base plus resource length does not overflow;
- each byte/word/dword register access stays inside the assigned range.

This is a pure validation layer. It does not claim the resource, enumerate Windows PnP descriptors, issue port I/O, or replace the PortCls adapter driver's Plug and Play lifecycle. The Windows WDM/PortCls bridge still has to supply the correctly identified translated BAR0 descriptor.

## Observed Windows allocation (target PC, 2026-12-05)

The read-only WMI query returned the following resources associated with the Xonar DGX PnP device (PCI ID 13F6:8788, subsystem 1043:8521):

| Resource | Windows-reported value |
|---|---|
| I/O port range | 0xCF00–0xCFFF |
| I/O port length | 0x100 bytes (256 bytes) |
| IRQ | 18 |
| WMI Status | OK |

The reported port range has exactly the 0x100-byte size required by the CMI8788 register window, and is consistent with the BAR0 I/O-port model confirmed in the Linux driver. The WMI association output does not itself identify the PCI BAR number, however, so this is a strong consistency check rather than a direct BAR-index proof. The PortCls StartDevice implementation must still inspect the actual translated resource descriptors and select the descriptor corresponding to BAR0.

WMI also returned TriggerLevel=2 and TriggerType=2 for IRQ 18. Microsoft documents value 2 as Unknown for both fields; these values therefore do not establish active polarity or edge/level triggering. Shareability was not populated in the output. The WMI Vector field was also 18, but the translated interrupt descriptor remains authoritative for the interrupt vector, IRQL, affinity and flags. These details must be obtained from the PortCls resource list before implementing ISR registration. PortCls provides PcNewInterruptSync, whose ResourceIndex is an index among interrupt resources (0 through NumberOfEntriesOfType(CmResourceTypeInterrupt)-1), not an arbitrary index into all descriptors.

This observation is specific to the tested machine and its current PnP allocation; do not hard-code 0xCF00 or IRQ 18 in the driver. The driver must use the resources assigned at each device start.

## CMI8788 interrupt-status handling reference

The upstream Linux handler reads the 16-bit status register at offset 0x46. A zero status is treated as an unclaimed shared interrupt. For a nonzero status, DMA period events are restricted to the intersection of the asserted channel bits and the driver's running-channel mask.

The Linux acknowledgement sequence is not a write-one-to-clear write to the status register. It temporarily writes the interrupt mask with the relevant asserted bits disabled, then restores the persistent mask. If SPDIF input-detect is asserted, the persistent mask first drops that source while deferred SPDIF status work runs; that work re-enables it afterwards. GPIO handling is deferred, MIDI is serviced by draining the UART path, and AC97 waiters are awakened. SPDIF control has its own three write-one-to-clear event bits (sense, lock and rate) at offset 0x70.

The Rust module `crates/dgx-hw/src/interrupt.rs` now models the status decode, running-channel filter, mask-toggle acknowledgement values, and SPDIF W1C bit selection with unit tests. It deliberately does not implement a Windows ISR, DPC, synchronization or register I/O. Those require the actual translated interrupt descriptor and a WDK/PortCls build.

Source: upstream Linux `oxygen_interrupt()` in [oxygen_lib.c](https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen_lib.c), with register definitions in [oxygen_regs.h](https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen_regs.h).

## Do not confuse register access with DMA

BAR0 is the controller's CPU-visible register interface. Audio DMA buffers are a separate system-memory resource. The DMA engine is programmed with 32-bit bus addresses, so the Windows audio implementation must independently allocate and validate DMA buffers that the controller can address. Mapping BAR0 does not allocate or make an audio DMA buffer valid.

## WDK bridge scaffold

The initial WDK-facing helper is in windows/port_io/:
- oxygen_port_io.h declares the C ABI.
- oxygen_port_io.cpp reads the PortCls IResourceList translated list, selects exactly one I/O-port descriptor of at least 0x100 bytes, ignores unrelated memory descriptors, and fails closed if the port descriptor is missing or ambiguous. It does not infer a BAR number from a raw descriptor index.
- The six accessors use READ_PORT_UCHAR/USHORT/ULONG and WRITE_PORT_UCHAR/USHORT/ULONG, with bounds and alignment checks.
- `DgxGetInterruptCount` and `DgxGetTranslatedInterrupt` enumerate interrupt resources using `IResourceList::NumberOfEntriesOfType(CmResourceTypeInterrupt)` and `FindTranslatedEntry(CmResourceTypeInterrupt, index)`. The index is therefore an interrupt-resource ordinal, matching the contract required by `PcNewInterruptSync`; the returned descriptor is copied so callers do not retain a pointer into the resource list.

The helper is a source scaffold, not yet built against a locally installed WDK or loaded in Windows. The new interrupt accessor only retrieves the translated descriptor; it does not register an ISR, acknowledge the Oxygen interrupt source, or prove that IRQ 18 is the resource index. It must be integrated into the PortCls adapter's StartDevice lifecycle and its port base retained only for the lifetime of the assigned resources. The current repository does not yet include DriverEntry, AddDevice, the PortCls miniport COM objects, INF or a .sys binary.

## Inspect the actual Windows allocation

A read-only PowerShell helper is available at tools/inspect-xonar-resources.ps1. Run it from the repository root on the Windows 10 22H2 machine:

    powershell -NoProfile -ExecutionPolicy Bypass -File .\tools\inspect-xonar-resources.ps1

It queries the PnP device and WMI's Win32_PnPAllocatedResource association. It does not read or write device registers and does not change driver state. The resulting port and interrupt ranges will let us compare the Windows allocation with the Linux-derived BAR0 expectation. If WMI does not expose the resources on that machine, use Device Manager > Xonar DGX > Properties > Resources and report the displayed I/O range and IRQ.
