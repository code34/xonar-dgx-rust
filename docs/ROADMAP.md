# Roadmap

## Current verified state

- Rust formatting, workspace tests and Clippy pass in GitHub Actions.
- The x64 WDK build produces an unsigned `xonar_dgx_probe.sys`; CI verifies PE32+, AMD64 machine type and native subsystem.
- The WDK probe links the Rust `no_std` static library through a narrow C ABI.
- The PortCls ISR/DPC helper and the contiguous WaveRT DMA allocation helper compile, but neither is called by an audio miniport yet.
- No audio endpoint is registered. The driver has not been installed or exercised on the physical Xonar DGX.
- The NuGet-packaged ApiValidator step is bypassed in CI after it failed; Windows driver API validation remains open.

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
- [x] Confirm from the upstream Linux driver that CMI8788 BAR0 is a 0x100-byte I/O-port resource.
- [x] Record WMI-observed resources on the target PC (I/O 0xCF00–0xCFFF, IRQ 18).
- [ ] Capture the actual translated PortCls descriptors on the target and prove which descriptor is BAR0.
- [ ] Verify codec IDs/revisions, clocking, DMA address width, interrupts and power behavior on the physical card.
- [ ] Record source and confidence for every hardware claim.

## Phase 2 — Windows kernel feasibility

- [x] Select PortCls for the PCI/DMA audio device.
- [x] Document the PortCls StartDevice/IResourceList resource lifecycle.
- [x] Implement WDK I/O-port access helpers for the CMI8788's 0x100-byte window.
- [x] Add typed translated-interrupt resource enumeration.
- [x] Add a reusable PortCls IInterruptSync ISR and serialized DPC helper.
- [x] Build and link the Rust no_std interrupt-policy core into the x64 WDK probe through a narrow C ABI.
- [x] Add synchronized interrupt-mask/running-channel updates through IInterruptSync.
- [x] Add a WaveRT contiguous-DMA buffer allocator constrained below 4 GiB.
- [x] Validate DMA buffer limits, alignment, address range and count-register values in Rust.
- [x] Add the minimal PortCls DriverEntry/AddDevice/StartDevice resource-probe skeleton.
- [x] Compile the adapter, interrupt helper and DMA helper with the WDK in x64 CI; verify the generated PE32+ native x64 image.
- [x] Keep C++ limited to WDK/PortCls operations and call the Rust core through a narrow C ABI.
- [ ] Complete Windows driver API validation with a working ApiValidator toolchain.
- [ ] Capture actual translated resources and verify interrupt sharing/flags on Windows 10 22H2.
- [ ] Define test-signing, recovery and hardware test procedures.

## Phase 3 — WaveRT miniport and audio engine

- [x] Add an initial IMiniportWaveRT render filter and register the WaveRT port/miniport pair; NewStream is intentionally not supported yet and no endpoint is exposed.
- [ ] Implement a functional WaveRT stream and topology endpoint registration.
- [ ] Integrate the contiguous DMA helper into `IMiniportWaveRTStream::AllocateAudioBuffer` and `FreeAudioBuffer`.
- [ ] Implement hardware position reporting and stream state transitions.
- [ ] Connect the ISR/DPC helper to WaveRT stream notification events.
- [ ] Implement playback DMA start/stop and channel routing.
- [ ] Add capture miniport and ADC DMA path.
- [ ] Implement format conversion and channel mapping.
- [ ] Design bounded, real-time-safe audio processing.
- [ ] Add repeatable latency, CPU and glitch benchmarks.

## Phase 4 — hardware validation and features

- [ ] Verify codec initialization and analog output paths before enabling hardware writes.
- [ ] Validate playback, capture, supported rates and bit depths on the physical card.
- [ ] Test interrupt storms, stop/start, suspend/resume and device removal.
- [ ] Add S/PDIF and advanced controls where confirmed.
- [ ] Compare objectively with ASUS driver 8.1.8.1823; make no performance claim without measurements.

## Phase 5 — release

- [ ] Build the Rust control panel.
- [ ] Package driver, INF, catalog and installer.
- [ ] Validate Windows 10 22H2 installation, signing and rollback.
- [ ] Run long playback/capture and recovery tests.
