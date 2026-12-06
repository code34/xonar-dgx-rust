# Roadmap

## Current verified state

- Rust formatting, workspace tests and Clippy pass on the latest completed test job (commit `e5df1e0`).
- The x64 WDK job successfully built and linked the WaveRT render/capture implementation through commit `820609e`; CI verified a PE32+, AMD64, native-subsystem image. A final small 5.1 format-validation guard is being rebuilt in the latest WDK run.
- The CI builds `XonarDgxInstaller.exe` with backup/restore and WinRE rollback support. It also produces an unsigned INF/CAT/SYS package for signing; the installer refuses unsigned catalogs. The driver is not yet installable under normal Windows security policy.
- The PortCls adapter registers a WaveRT render/capture filter and a topology filter in source.
- Render supports stereo headphone PCM and six-channel 5.1 PCM; capture supports stereo from the CS4245 ADC's default microphone route. Supported rates are 44.1/48/96 kHz; 24-bit samples use a 32-bit container.
- Playback and capture use separate Oxygen DMA engines and can run simultaneously. The ISR/DPC notification path and shared DMA-state serialization are connected in source.
- The miniport has not been installed or exercised on the physical Xonar DGX. No audio quality, latency or stability claim is validated.
- The package catalog is generated but unsigned. Do not install the package on the daily-use system.
- The NuGet-packaged ApiValidator step remains bypassed in CI; Windows driver API validation remains open.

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
- [ ] Define test-signing, recovery and hardware test procedures.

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
- [ ] Add software conversion/DSP only if needed; the current stream path transfers native PCM without conversion.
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
