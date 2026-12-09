# Xonar DGX Rust

Rust-first research project for an independent ASUS Xonar DGX audio driver and audio stack targeting Windows 10 22H2 x64.

**0.1.27 · Windows 10 22H2 x64 · test-signed laboratory candidate.**

Earlier builds were tried on a physical ASUS Xonar DGX in Windows Test Mode.
Stereo and virtual 7.1, live DSP and manual EQ were reported working in
0.1.14. A return to the ASUS driver was also observed. This is partial
hardware evidence for older builds, not a claim that 0.1.27 has passed on
hardware. The new candidate has no Microsoft production signature.
See the [physical test record](docs/PHYSICAL-TEST-PLAN.md).

| Area | 0.1.27 |
|---|---|
| Stereo and virtual 7.1 at 48 kHz | A stereo stream can be expanded; native 7.1 is not expanded again. |
| Direct and 5.1/7.1 downmix | Stereo Direct returns the settled dry signal. The dry surround mixer keeps the front pair at unity and limits actual overload. |
| Music DSP | Three listening profiles, independent headphone correction, optional directional reflections and four HRTFs with an offline blind test. |
| Headphone amplification | ASUS Exciter output parity is not established. DSP fixes are not hardware gain measurements. |
| Windows status | Lab/Test Mode only. Do not install unsigned artifacts. The modern WHQL gate has a known INF 2661 issue. |

**Want to try it?** Start with the [installation and uninstallation guide](docs/INSTALLATION-WINDOWS.md) ([français](docs/INSTALLATION-WINDOWS.md#français)).
Keep the matching ASUS backup and the laboratory package for rollback.
See also the [DSP notes](docs/DSP-MUSIQUE.md) and [changelog](CHANGELOG.md).

## Confirmed target identity

From the owner's Windows Device Manager:

- Hardware ID: `PCI\\VEN_13F6&DEV_8788&SUBSYS_85211043&REV_00`
- PCI vendor/device: `13F6:8788`
- ASUS subsystem: `85211043`
- Revision: `00`
- OS: Windows 10 22H2 x64
- Reference ASUS driver: `8.1.8.1823`, dated 2015-06-02

The upstream Linux Oxygen driver matches ASUS subsystem `1043:8521` to the Xonar DGX and documents the board-specific CS4245/CS4361 codec topology and GPIO wiring.

## Goals

- Replace the ASUS driver rather than merely wrap its user-mode control panel.
- Preserve playback, capture, headphone output/amplifier control, analog routing and S/PDIF where supported.
- Recreate software controls and effects where technically and legally possible.
- Reduce latency and glitch rate based on repeatable measurements, not assumptions.
- Keep the DSP engine, diagnostics and control panel in Rust.
- Investigate a Rust-first Windows kernel integration; isolate any unavoidable WDK ABI bridge.

Proprietary Dolby Headphone, GX/EAX and other licensed technology must not be copied or claimed as reproduced without a lawful implementation or license. An independently implemented spatializer can be evaluated separately.

## Workspace

- `crates/dgx-protocol`: shared hardware-independent types.
- `crates/dgx-dsp`: safe binaural, EQ and audio pipeline primitives.
- `crates/dgx-hw`: Oxygen/CS4245 register model, clock and DMA policies.
- `crates/dgx-kernel-ffi`: Rust no_std kernel integration.
- `crates/dgx-apo-ffi`: prepared DSP and live settings ABI.
- `crates/dgx-installer`: Rust installer, embedded Windows Forms control panel and verified recovery.
- `windows/adapter`, `windows/port_io`, `windows/apo`: WDK/PortCls bridge, physical port I/O and native APO.
- `tools`, `docs`: diagnostics, automated checks and engineering records.

## Current engineering focus

1. Verify 0.1.27 on recoverable Windows 10 22H2 x64: PnP, APO activation, stereo and native/expanded 7.1.
2. Check the music controls against the live Windows audio graph, then test removal and an ASUS rollback.
3. Measure real Exciter output and investigate PCM negotiation, glitches and latency separately.
4. Keep production signing and WHQL separate from laboratory testing.

## Lab installation and removal

Use only the matching test-signed GitHub Actions artifact, after verifying
its integrity and certificate. Start on a recoverable test OS with working
ASUS audio. Follow the [step-by-step Windows guide](docs/INSTALLATION-WINDOWS.md)
for installation, a restart-required result, full removal and return to ASUS.
[LAB-TEST.md](docs/LAB-TEST.md) contains historical evidence and engineering details.

## Build

```powershell
cargo test --workspace
```

## Important engineering constraints

The portable hardware model is separate from the WDK adapter, which performs physical I/O in the experimental kernel driver. The first hardware observations are recorded in [PHYSICAL-TEST-PLAN.md](docs/PHYSICAL-TEST-PLAN.md).

A real Windows PCI audio driver must implement Plug and Play, resource mapping, interrupts, DMA, streaming, power management, packaging and signing. PortCls/WaveRT and the exact supported Windows driver model must be validated. A user-mode WASAPI program cannot replace the kernel driver.

Do not uninstall the working ASUS driver or test unverified register writes on the daily-use system. Kernel lab tests require a separate recoverable test OS and external recovery media.

See [AUDIO-PERFORMANCE.md](docs/AUDIO-PERFORMANCE.md) for the low-latency DSP architecture and measurement plan, and [ROADMAP.md](docs/ROADMAP.md), [WAVERT-IMPLEMENTATION.md](docs/WAVERT-IMPLEMENTATION.md), [INSTALLER-RECOVERY.md](docs/INSTALLER-RECOVERY.md), [HARDWARE.md](docs/HARDWARE.md), [CMI8786-DATASHEET.md](docs/CMI8786-DATASHEET.md), [PCI-RESOURCES.md](docs/PCI-RESOURCES.md) and [WINDOWS-DRIVER.md](docs/WINDOWS-DRIVER.md).

## Windows PCI resource inspection

On the target Windows 10 22H2 machine, run the read-only resource report before attempting hardware access:

```powershell
powershell -NoProfile -File .\tools\inspect-xonar-resources.ps1
```

It reports the PnP device and WMI-allocated resources; it does not touch device registers or alter the installed driver. See [PCI-RESOURCES.md](docs/PCI-RESOURCES.md).
