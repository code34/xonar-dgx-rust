# Roadmap

## Current verified state

- Rust formatting, workspace tests and Clippy passed on the last completed CI run before the newest WaveRT changes; the latest WaveRT commits are being rebuilt in GitHub Actions.
- The x64 WDK job has previously produced an unsigned `xonar_dgx_probe.sys` with PE32+, AMD64 and native-subsystem verification. The latest playback/capture changes still require a green WDK run.
- The PortCls adapter registers a WaveRT render/capture filter and a topology filter in source.
- Render supports stereo headphone PCM and six-channel 5.1 PCM; capture supports stereo from the CS4245 ADC's default microphone route. Supported rates are 44.1/48/96 kHz; 24-bit samples use a 32-bit container.
- Playback and capture use separate CMI8788 DMA engines and can run simultaneously. The ISR/DPC notification path and shared DMA-state serialization are connected in source.
- The miniport has not been installed or exercised on the physical Xonar DGX. No audio quality, latency or stability claim is validated.
- The driver is unsigned and no installable INF/catalog package is produced. Do not install the CI artifact on the daily-use system.
- The NuGet-packaged ApiValidator step remains bypassed in CI; Windows driver API validation remains open.

## Phase 3 — WaveRT miniport and audio engine

- [x] Implement the WaveRT render/capture stream object and topology endpoint registration in source.
- [x] Integrate the contiguous DMA helper into `AllocateAudioBuffer`, `AllocateBufferWithNotification` and their free paths.
- [x] Implement cyclic DMA position reporting and STOP/ACQUIRE/PAUSE/RUN transitions.
- [x] Connect the PortCls ISR/DPC helper to WaveRT notification events.
- [x] Implement playback DMA start/stop, interrupt masks and headphone/5.1 routing.
- [x] Add stereo CS4245 ADC capture on DMA A, including its own clock configuration and interrupt path.
- [x] Advertise stereo and six-channel 16-bit PCM plus 24-valid-bit/32-container PCM at 44.1/48/96 kHz.
- [ ] Verify 5.1 channel identification and the Windows channel-mask-to-DGX-DAC mapping on physical hardware.
- [ ] Implement input source selection, volume/mute controls, headphone jack detection and power-resume behavior.
- [ ] Add software conversion/DSP only if needed; the current stream path transfers native PCM without conversion.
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
