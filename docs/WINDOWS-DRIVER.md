# Windows driver architecture

Target: Windows 10 22H2 x64.

## Current WaveRT implementation status

The later WaveRT implementation supersedes the earlier "Minimal PortCls adapter probe", "interrupt helper not connected", "DMA helper not called", and "initial WaveRT filter registration" status notes further down this document. Those sections are retained as development history, not the current source state.

The current source registers a render/capture WaveRT filter and a topology filter, supports stereo headphone render, six-channel 5.1 render and stereo microphone capture, and connects separate Oxygen DMA engines to a shared PortCls ISR/DPC notification path. Render and capture can run concurrently. DMA buffers are physically contiguous and constrained below 4 GiB; playback uses the 24-bit multichannel counter and capture uses DMA A's 16-bit counter. Supported rates are 44.1/48/96 kHz; 24 valid bits are carried in a 32-bit container.

See [WAVERT-IMPLEMENTATION.md](WAVERT-IMPLEMENTATION.md). The virtual headphone build uses a bounded private KS control for DAC attenuation, balance and mic PGA. No standard topology mixer/source-selection nodes. 0.1.14 ran on a physical DGX: stereo and virtual 7.1, live DSP acknowledgment and manual EQ were reported working. 0.1.15 failed kernel start (Kernel-PnP 411, `0x15 / 0xC00000BB`, STATUS_NOT_SUPPORTED); the installer restored ASUS but left older APO packages. 0.1.16 restores the 0.1.14 kernel source, retains EQ/limiter/Direct downmix fixes and adds verified cross-version cleanup. Physical startup and full cleanup of 0.1.16 remain unvalidated. The capture input is fixed to the default microphone route; physical 5.1 channel mapping remains unverified.

## Candidate audio stack: PortCls + WaveRT

Microsoft documents PortCls as the normal architecture for PCI/DMA audio adapters. A WaveRT miniport supplies the hardware-specific rendering/capture functions while PortCls provides the common audio port implementation. WaveRT supports Windows Vista and later.

The Oxygen controller exposes cyclic DMA engines with one base address per ring buffer, a buffer count and a period/interrupt count. The Linux driver writes the base address as a 32-bit value. Its normal stereo engines use 16-bit dword counters (maximum 256 KiB); its multichannel engine uses 24-bit counters (maximum 64 MiB). The Linux driver advertises a 64-byte minimum period. The base-address register is written with a 32-bit DMA address; the Windows driver must therefore constrain the complete buffer below 4 GiB unless further hardware documentation proves a wider addressing mode.

This means the Windows implementation must allocate a physically contiguous cyclic buffer whose entire DMA range is below 4 GiB, then program the corresponding base/count registers. PortCls WaveRT exposes `AllocateContiguousPagesForMdl` for exactly the case where the device requires contiguous physical pages. We must verify on Windows 10 22H2 that the returned MDL's physical range can be constrained below 4 GiB and that the actual allocation size meets the Oxygen engine's limits.

WaveRT remains the leading candidate, not yet a final decision. Microsoft documents both page-based and physically contiguous page allocation for WaveRT buffers; the latter matches the Oxygen engine's single-base cyclic DMA model. However, Microsoft's WaveRT overview describes scatter/gather-capable devices as the typical target, so the exact contiguous-buffer path, 32-bit address ceiling and WaveRT position reporting must be proven in a WDK prototype. If that path cannot satisfy the device, compare the legacy WaveCyclic path before deciding. Do not select WaveRT merely because it is newer.

## Required PortCls subdevices

A complete adapter will likely expose at least:
- WaveRT render miniport(s) for stereo/headphone and multichannel output;
- WaveRT capture miniport for analog input;
- topology miniport for volume, routing, jack and hardware controls.

Exact pin/format/channel descriptors must follow the actual DGX wiring and tested hardware capabilities, not assumed generic Xonar features.

## Streaming and latency

The hardware exposes DMA status, pause/reset and period counters. The miniport must implement reliable position reporting, start/stop/pause transitions, interrupt handling, power transitions and buffer teardown. Register stream resources with PortCls where applicable; Windows 10 supports `PcAddStreamResource` / `PcRemoveStreamResource` for WaveRT miniports. This is relevant to low-latency scheduling but does not itself guarantee lower latency.

## Rust approach

Rust remains preferred for protocol, DMA validation, DSP, policy and control logic. Microsoft documents PortCls miniports as C++ COM implementations, so a Rust implementation must prove ABI/COM vtable compatibility, correct IRQL behavior, lifetime rules and WDK integration. A narrow C++ shim for DriverEntry/COM/PortCls glue may be required; keep it minimal and keep the substantive implementation in Rust. Do not assume a fully Rust-only kernel driver is straightforward or supported by the standard WDK toolchain.

## Required lifecycle and safety

A kernel-mode PCI audio driver must correctly handle:
- Plug and Play start, stop, surprise removal and resource rebalance;
- BAR/resource mapping and safe register access;
- DMA allocation, address-width constraints, cache coherency and buffer lifetime;
- interrupts and deferred work at correct IRQL;
- stream state, position reporting and underrun/overrun behavior;
- D0/Dx power transitions and codec anti-pop sequencing;
- INF packaging, catalog signing, test-signing and recovery.

Do not uninstall the working ASUS driver before a tested recovery path exists. Use a disposable test environment or separate test machine for early kernel work. Do not disable Secure Boot or kernel signature enforcement as a normal installation procedure.

## Oxygen BAR0: I/O-port resource, not MMIO

The Linux PCI probe for the Oxygen controller requires BAR0 to carry the I/O-resource flag and to be at least OXYGEN_IO_SIZE. The Linux header defines OXYGEN_IO_SIZE as 0x100. This means the Oxygen register interface used by the DGX is a 256-byte PCI I/O-port range in the upstream implementation, not a memory-mapped BAR.

The Windows PnP adapter must identify the translated descriptor for BAR0 and require CmResourceTypePort with length >= 0x100. Use READ_PORT_UCHAR/USHORT/ULONG and WRITE_PORT_UCHAR/USHORT/ULONG for register access. Do not map this resource with MmMapIoSpace; that routine is for translated memory resources. If Windows does not provide the expected port resource, stop initialization and investigate rather than selecting another BAR.

This BAR0 port window is separate from the audio DMA buffers. DMA buffer memory must be allocated independently, and its bus address must fit the Oxygen engine's 32-bit base-address register.

References and implementation checks are in [PCI-RESOURCES.md](PCI-RESOURCES.md).

## PortCls resource ownership and adapter startup

The selected architecture is the PortCls adapter model, so resource discovery belongs in the adapter's StartDevice routine, which receives the PortCls IResourceList. The list exposes translated and untranslated resources. The adapter can retain BAR0 itself and partition other resources into child lists for the WaveRT and topology miniports using PcNewResourceSublist/AddEntryFromParent.

The new windows/port_io helper is a narrow WDK C++ boundary: it scans translated resources and accepts exactly one I/O-port descriptor of at least 0x100 bytes, rejecting ambiguity and memory resources as BAR0 candidates. This does not independently prove the descriptor's BAR index; the target PC's WMI inventory reports a single 0x100-byte port range, but the actual translated descriptor still needs to be logged on the target. The helper provides width-specific port access functions and remains separate from the Rust protocol/DMA logic. The adapter and helper compile with the WDK in x64 CI; runtime resource identity and hardware access remain unverified.


## Historical development notes: initial PortCls adapter probe (not an audio driver yet)

`windows/adapter/adapter.cpp` now contains the smallest adapter entry path: `DriverEntry` binds to PortCls with `PcInitializeAdapterDriver`; `AddDevice` calls `PcAddAdapterDevice`; and `StartDevice` validates the translated BAR0 I/O-port range plus the translated interrupt descriptor. It stores a copy of the assigned resources in the adapter's extension.

This is a PnP/resource-probe skeleton only. It registers no WaveRT, WaveCyclic or topology subdevices, creates no audio endpoints, connects no ISR, performs no register reads/writes, and does not initialize the codecs or DMA engines. The one-interrupt check is intentionally fail-closed for this first DGX probe; if the actual translated list reports a different layout, inspect it before changing the policy. The C++ files remain uncompiled against the Windows 10 22H2 WDK.

## PortCls interrupt synchronization helper

`windows/port_io/oxygen_interrupt.cpp` adds a reusable interrupt helper for a WaveRT miniport. It creates an `IInterruptSync` with `PcNewInterruptSync`, registers an ISR, and connects it. The ISR reads the 16-bit Oxygen interrupt-status register at 0x46, returns unclaimed for zero status on a shared line, applies the upstream Oxygen mask-toggle acknowledgement for the channel/SPDIF-detect/GPIO/AC97 sources, captures elapsed running-channel bits, and records deferred source bits for a later DPC/service-group path. SPDIF W1C bits are acknowledged separately.

The helper is not connected by the adapter probe yet. The future miniport must allocate `DGX_INTERRUPT_STATE` from nonpaged memory, provide a nonpaged/nonblocking deferred callback, keep the state alive until disconnect and DPC flush complete, and serialize updates to `InterruptMask` and `RunningChannels` with the same `IInterruptSync`. For WaveRT, the callback will feed the stream notification-event path; it must schedule PASSIVE_LEVEL work for GPIO/codec and MIDI handling, then re-arm SPDIF input detection only after its worker completes. MIDI UART draining and GPIO/AC97 deferred handling are not implemented. Do not enable those interrupt sources until their consumers exist.

The reference behavior is the upstream Linux Oxygen ISR in [oxygen_lib.c](https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen_lib.c). Microsoft documents the PortCls interrupt synchronization contract in [Interrupt Sync Objects](https://learn.microsoft.com/en-us/windows-hardware/drivers/audio/interrupt-sync-objects) and [PcNewInterruptSync](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/portcls/nf-portcls-pcnewinterruptsync).


## Rust no_std interrupt-policy boundary

The shared protocol and hardware-model crates are `no_std`. The new `dgx-kernel-ffi` static library exports `dgx_oxygen_interrupt_plan` through a C ABI, with no allocator and an abort-only panic strategy. The PortCls ISR in `oxygen_interrupt.cpp` reads the controller status through WDK port-I/O helpers, calls this Rust function to decode the status and acknowledgement plan, then performs the register writes and records deferred flags. The x64 WDK CI build links this Rust static library into `xonar_dgx_probe.sys`; the generated PE32+ native x64 image has been verified.

This is not yet a running audio interrupt path: the adapter's StartDevice routine does not call `DgxConnectInterruptSync`, no WaveRT miniport owns the interrupt state, and no DPC/service-group consumer drains the pending flags. The helper must remain disconnected until those consumers and teardown ownership exist. The NuGet-packaged ApiValidator is still bypassed in CI; a separate working API-validation path remains required.


## WaveRT DMA buffer allocation boundary

`windows/port_io/oxygen_dma_buffer.cpp` provides the allocation helper intended for `IMiniportWaveRTStream::AllocateAudioBuffer`: it asks `IPortWaveRTStream::AllocateContiguousPagesForMdl` for contiguous nonpaged pages constrained to the physical range 0..0xFFFFFFFF, obtains the base address and page count, and verifies the entire allocation fits the Oxygen controller's 32-bit DMA window. It returns the MDL, page-rounded actual size, zero page offset, and cached mapping type; freeing uses `FreePagesFromMdl`. The buffer is not mapped into kernel virtual space because the DMA engine consumes its physical address and WaveRT maps the MDL for the audio client.

The helper calls the Rust no_std `dgx_oxygen_dma_plan` function, which validates the engine's buffer limit, 32-bit address range, dword alignment, minimum period, and period/buffer relationship, then returns the buffer and period count-register values. This matches the Oxygen controller's single-base, contiguous cyclic DMA model; it does not use scatter/gather. The helper is WDK build code only at this stage: no WaveRT miniport calls it yet, and no stream is exposed to Windows.

References: [IPortWaveRTStream::AllocateContiguousPagesForMdl](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/portcls/nf-portcls-iportwavertstream-allocatecontiguouspagesformdl), [GetPhysicalPageAddress and GetPhysicalPagesCount](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/portcls/nn-portcls-iportwavertstream), [IMiniportWaveRTStream::AllocateAudioBuffer](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/portcls/nf-portcls-iminiportwavertstream-allocateaudiobuffer).


## Initial WaveRT filter registration

`windows/adapter/wavert_miniport.cpp` now supplies a minimal `IMiniportWaveRT` implementation and registers a WaveRT port/miniport pair from `StartDevice`. The filter currently advertises only two-channel PCM at the DGX's documented 44.1, 48 and 96 kHz rates, with 16- and 24-bit samples. Its `DataRangeIntersection` delegates to PortCls' default handler.

This is deliberately an enumeration scaffold, not a working audio endpoint: `NewStream` returns `STATUS_NOT_SUPPORTED`; no topology miniport/bridge pin is registered; no DMA buffer is allocated by a stream; and no hardware register is programmed. Do not expect playback or capture to work. The next implementation step is the WaveRT stream object, with its allocation, state, position and notification methods, before enabling any DMA channel.

Microsoft references: [IMiniportWaveRT](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/portcls/nn-portcls-iminiportwavert), [IPort::Init](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/portcls/nf-portcls-iport-init), [WaveRT miniport driver](https://learn.microsoft.com/en-us/windows-hardware/drivers/audio/wavert-miniport-driver).
