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
- [x] Add typed PortCls translated-interrupt enumeration helper (descriptor inspection only; ISR not implemented).
- [x] Add minimal PortCls DriverEntry/AddDevice/StartDevice resource-probe skeleton (not yet WDK-compiled; no audio subdevices or ISR).
- [x] Model CMI8788 interrupt status decoding and acknowledgement plan in tested Rust code.
- [ ] Complete WDK build and API validation; CI currently compiles the probe but the NuGet ApiValidator step is bypassed pending a working validator path.
- [ ] Prototype the smallest Rust kernel integration against documented WDK interfaces.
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
