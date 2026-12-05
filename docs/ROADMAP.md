# Roadmap

## Phase 0 — baseline
- [x] Create repository and Rust workspace scaffold.
- [x] Record Windows-reported PCI identity and ASUS driver version.
- [ ] Obtain and inspect the ASUS INF/package (optional comparison, not a dependency).

## Phase 1 — hardware research
- [x] Match the exact PCI/subsystem ID against the upstream Linux Oxygen driver.
- [x] Inspect DG/DGX board-specific initialization, GPIO and codec paths.
- [x] Record the CS4245 register map and SPI transaction layout.
- [x] Implement mock-testable SPI reads/writes and CS4245 shadow initialization in Rust.
- [x] Model DAC/ADC clock-family and MCLK selection from the DGX driver.
- [x] Model Oxygen DMA register offsets, 32-bit base address and counter limits.
- [x] Implement mock-testable DMA register programming and channel flush operations.
- [x] Model DMA prepare, interrupt-mask updates, start/stop/pause/resume and position reporting.
- [ ] Verify runtime codec IDs/revisions and clocking on the physical card.
- [x] Confirm from the upstream Linux driver that CMI8788 BAR0 is a 0x100-byte I/O-port resource.
- [x] Record WMI-observed device resources on the target PC (I/O 0xCF00–0xCFFF, IRQ 18); direct translated BAR index and interrupt descriptor still pending.
- [ ] Confirm DMA address width, interrupts and power behavior on Windows.
- [ ] Prototype WaveRT contiguous-buffer allocation below 4 GiB.
- [ ] Record source and confidence for every hardware claim.

## Phase 2 — Windows kernel feasibility
- [x] Select the PortCls adapter architecture for the PCI/DMA audio device.
- [ ] Prove WaveRT contiguous-buffer allocation and position reporting on this 32-bit-DMA controller; compare WaveCyclic if it cannot meet the hardware constraints.
- [x] Document the PortCls StartDevice/IResourceList resource lifecycle.
- [x] Add an unbuilt WDK port-I/O helper scaffold for CMI8788 BAR0.
- [x] Add typed PortCls translated-interrupt enumeration helper and reusable IInterruptSync ISR plus serialized DPC helper; Rust no_std status decoding is linked into the WDK probe (not yet connected to a miniport).
- [x] Add minimal PortCls DriverEntry/AddDevice/StartDevice resource-probe skeleton (WDK-compiled; no audio subdevices and no ISR connection yet).
- [x] Model CMI8788 interrupt status decoding and acknowledgement plan in tested Rust code.
- [x] Compile the adapter and interrupt helper with the WDK in x64 CI; verify the generated PE32+ native x64 image.\n- [ ] Complete Windows driver API validation with a working ApiValidator toolchain; the NuGet-packaged ApiValidator step currently fails in CI and is bypassed.
- [x] Build and link the no_std Rust kernel core into the x64 WDK probe through a narrow C ABI; the adapter still does not connect the ISR helper.
- [x] Add a WaveRT contiguous-DMA buffer allocator constrained below 4 GiB and validate its register counts through Rust; not yet called by a WaveRT miniport.
- [x] Add a reusable PortCls IInterruptSync helper and Oxygen ISR decode/ack path (not yet connected to a miniport or hardware-tested).\n- [ ] Verify PnP, resource mapping, interrupt and DMA requirements.
- [ ] Determine whether a narrow C ABI/WDK shim is necessary; isolate it if so.
- [ ] Define test-signing, recovery and hardware test procedures.

## Phase 3 — audio engine
- [ ] Implement format conversion and channel mapping.
- [ ] Design bounded, real-time-safe audio processing.
- [ ] Add EQ, gain, bass management and routing.
- [ ] Add repeatable latency, CPU and glitch benchmarks.
- [ ] Evaluate an independent surround/spatializer.

## Phase 4 — hardware streaming
- [ ] Implement initialization only after register behavior is verified.
- [ ] Implement DMA buffers and position reporting.
- [ ] Implement interrupt/DPC completion handling.
- [ ] Validate playback, capture, rates and analog outputs.
- [ ] Add S/PDIF and advanced controls where confirmed.

## Phase 5 — UI and release
- [ ] Build Rust control panel.
- [ ] Package driver, INF, catalog and installer.
- [ ] Validate Windows 10 22H2 install and signing.
- [ ] Run long playback/capture and recovery tests.
- [ ] Compare objectively with ASUS 8.1.8.1823.
