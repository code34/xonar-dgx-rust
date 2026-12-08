# Xonar DGX Rust

Rust-first research project for an independent ASUS Xonar DGX audio driver and audio stack targeting Windows 10 22H2 x64.

**Integrated candidate 0.1.21 — 2026-12-08. Laboratory only; compilation and physical validation pending.** See [integration notes](docs/INTEGRATION-0.1.21.md). 0.1.16 preparation physically removed both old APO packages; operator's screenshot confirms preset sliders move. 0.1.18 adds calibrated HRTF reference level, live spatial blend, revised genre EQ curves, automatic EQ headroom, real per-channel APO meters and bounded microphone return; physical retest pending. See [EQ profiles](docs/EQ-PROFILES.md). 0.1.14 ran on a physical DGX: stereo and virtual 7.1, live DSP acknowledgment and manual EQ were reported working. 0.1.15 failed kernel start (Kernel-PnP 411, `0x15 / 0xC00000BB`, STATUS_NOT_SUPPORTED); the installer restored ASUS but left older APO packages. 0.1.16 restores the 0.1.14 kernel source, retains EQ/limiter/Direct downmix fixes and adds verified cross-version cleanup. Physical startup was reached in 0.1.16 (control panel and preset selection); complete uninstall of an active 0.1.16 remains unvalidated.

| Capability | Status |
|---|---|
| Stereo and virtual 7.1, front-panel headphones | Reported working on 0.1.14 |
| Live DSP and manual EQ | Reported working on 0.1.14 |
| Scène / meters | 0.1.18 measures pre-DSP channel peaks, post-DSP L/R and limiter activity; capture endpoint peak and microphone replay/monitor; physical tests pending |
| Ten EQ presets and Direct downmix | Implemented and automated-tested; physical retest needed |
| Digital gain and limiter | Ceiling 0.95, 30 ms peak hold, 200 ms release; no extra lookahead buffer |
| Exciter | DAC attenuation readback works; ASUS absolute output level not reproduced or measured |
| 24-bit PCM | 24 valid bits in 32-bit slots; revised format intersection included, physical negotiation pending |
| Virtual speaker positioning | Independent live 5.1/7.1 speaker matrix, rotation, distance attenuation and optional front redistribution; physical listening pending |
| Microphone | Verified rear/front mux control, capture-only measurement and silence detection; physical recording pending |
| Installation / removal | ASUS restoration observed; 0.1.16 complete cleanup still needs physical validation |
| WHQL / production signing | Not obtained; modern INF gate rejects APO (2661) |

See [audio measurement procedure](docs/AUDIO-MEASUREMENT.md) and [CHANGELOG.md](CHANGELOG.md), [physical evidence](docs/PHYSICAL-TEST-PLAN.md) and [laboratory procedure](docs/LAB-TEST.md). Do not reinstall 0.1.15, install unsigned artifacts or use lab builds on daily-use Windows. No measured latency advantage or guarantee against bugchecks.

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

1. Confirm 0.1.16 startup and complete ASUS rollback/residue cleanup after reboot.
2. Physically retest EQ presets, Direct/DSP switching, 7.1 and digital gain.
3. Investigate actual Exciter output with documented register evidence and electrical measurements.
4. Validate the integrated 24-bit negotiation and extended readback on a recoverable lab installation; do not infer startup from source or compilation.
5. Measure latency, CPU, glitches and power/removal stability; resolve Microsoft signing separately.

## Lab installation and removal

Only use a separate recoverable Windows 10 22H2 x64 test installation. Verify the archive SHA-256 and exact certificate thumbprint from the matching GitHub Actions run. Close audio applications, keep listening volume low and preserve external recovery media.

The matching signed package's `install_lab_cert.ps1` checks prerequisites and removes verified remnants of earlier DGX builds before preflight. `XonarDgxInstaller.exe cleanup-residues` is the explicit migration cleanup command when ASUS is healthy. Use the exact package's `uninstall_lab.ps1` for full removal. If PnP returns 3010, reboot and rerun cleanup; do not force removal. ASUS backups are retained. See [LAB-TEST.md](docs/LAB-TEST.md) and [INSTALLER-RECOVERY.md](docs/INSTALLER-RECOVERY.md).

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
