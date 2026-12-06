# Roadmap

## Current verified state (2026-12-07)

- Physical Windows 10 22H2: experimental driver loaded, stereo headphone playback and Windows volume reported working; manual ASUS restoration recovered audio after reboot.
- Virtual headphone endpoint: 8-channel float32 / 48 kHz / mask 0x63f negotiated, 768000 frames submitted in shared MEDIA mode; only front left/right audible.
- Installed DLL passed standalone COM initialization and per-channel DSP tests; kernel image-load ETW did not observe DgxApo.dll in audiodg.exe. PnP binding and ordinary Authenticode are not evidence of protected APO activation.
- Current branch contains IMiniportAudioSignalProcessing and Default/Media/Movie support; verify runtime enumeration rather than reimplementing the interface.
- Development version 0.1.7 adds non-realtime activation/format tracing, processing-block counters emitted at unlock, and a closest-format suggestion only when the offered format preserves the exact channel layout. Smoke regressions cover matching and differing layouts. CI and physical tests for the new version are outstanding.
- v0.1.7 physical diagnostics confirmed standalone processing (244 blocks, zero DSP errors). Temporary global COM registration exposed CLASS_E_NOAGGREGATION on shared-mode format queries, with successful class factory lookup. v0.1.8 implements proper COM aggregation and adds identity/lifetime regressions; CI and hardware retest outstanding.
- PETrust and Microsoft signing remain open. No modification of protected audio, BCD or anti-cheat policy; no production release. The working hardware routing and rollback safeguards are retained.
- See [PHYSICAL-TEST-PLAN.md](PHYSICAL-TEST-PLAN.md) for precise evidence and limitations. No complete physical test matrix or latency improvement is established.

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
- [x] Confirm from the upstream Linux driver that Oxygen controller BAR0 is a 0x100-byte I/O-port resource.
- [x] Record WMI-observed resources on the target PC (I/O 0xCF00–0xCFFF, IRQ 18).
- [ ] Capture the actual translated PortCls descriptors on the target and prove which descriptor is BAR0.
- [ ] Verify codec IDs/revisions, clocking, DMA address width, interrupts and power behavior on the physical card.
- [ ] Record source and confidence for every hardware claim.

## Phase 2 — Windows kernel feasibility

- [x] Select PortCls for the PCI/DMA audio device.
- [x] Document the PortCls StartDevice/IResourceList resource lifecycle.
- [x] Implement WDK I/O-port access helpers for the Oxygen controller's 0x100-byte window.
- [x] Add typed translated-interrupt resource enumeration.
- [x] Add a reusable PortCls IInterruptSync ISR and serialized DPC helper.
- [x] Build and link the Rust no_std interrupt-policy core into the x64 WDK probe through a narrow C ABI.
- [x] Add synchronized interrupt-mask/running-channel updates through IInterruptSync.
- [x] Add a WaveRT contiguous-DMA buffer allocator constrained below 4 GiB.
- [x] Validate DMA buffer limits, alignment, address range and count-register values in Rust.
- [x] Add the PortCls DriverEntry/AddDevice/StartDevice resource and subdevice registration path.
- [x] Compile the adapter, WaveRT stream, interrupt helper and DMA helper with the WDK in x64 CI; verify the generated PE32+ native x64 image through commit `820609e`.
- [x] Keep C++ focused on WDK/PortCls COM and register-I/O operations, with protocol, clock policy and DMA validation in Rust.
- [ ] Complete Windows driver API validation with a working ApiValidator toolchain.
- [ ] Capture actual translated resources and verify interrupt sharing/flags on Windows 10 22H2.
- [x] Define test-signing, recovery and hardware test procedures (validation remains open).

## Phase 3 — WaveRT miniport and audio engine

- [x] Implement the WaveRT render/capture stream object and topology endpoint registration in source.
- [x] Integrate the contiguous DMA helper into `AllocateAudioBuffer`, `AllocateBufferWithNotification` and their free paths.
- [x] Implement cyclic DMA position reporting and STOP/ACQUIRE/PAUSE/RUN transitions.
- [x] Connect the PortCls ISR/DPC helper to WaveRT notification events.
- [x] Implement playback DMA start/stop, interrupt masks and headphone/5.1 routing.
- [x] Add stereo CS4245 ADC capture on DMA A, including its own clock configuration and interrupt path.
- [x] Advertise stereo and six-channel 16-bit PCM plus 24-valid-bit/32-container PCM at 44.1/48/96 kHz.
- [ ] Verify 5.1 channel identification and the Windows channel-mask-to-DGX-DAC mapping on physical hardware.
- [x] Implement PortCls IAdapterPowerManagement D0/Dx gating, output-amplifier GPIO shutdown and stream format/DMA descriptor restoration.
- [ ] Validate D0/D3 resume, CS4361 behavior, output mute and anti-pop sequencing on physical DGX hardware.
- [ ] Implement input source selection, volume/mute controls and headphone jack detection.
- [x] Implement standalone Rust binaural DSP and experimental SFX COM integration.
- [ ] Confirm SFX discovery, activation and 8-channel processing in audiodg.exe on the isolated target.
- [ ] Validate configurable equalizer and hardware headphone gain on the physical card.
- [ ] Add repeatable latency, CPU and glitch benchmarks.

## Phase 4 — hardware validation and features

- [ ] Verify codec initialization and analog output paths on physical DGX hardware before any installation.
- [ ] Validate playback, capture, supported rates and bit depths on the physical card.
- [ ] Test interrupt storms, stop/start, suspend/resume and device removal.
- [ ] Add S/PDIF and advanced controls where confirmed.
- [ ] Compare objectively with ASUS driver 8.1.8.1823; make no performance claim without measurements.

## Phase 5 — release

- [ ] Build the Rust control panel.
- [ ] Package driver, INF, catalog and installer.
- [ ] Validate Windows 10 22H2 installation, signing and rollback.
- [ ] Run long playback/capture and recovery tests.
