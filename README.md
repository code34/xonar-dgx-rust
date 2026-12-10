# Xonar DGX Rust

Rust-first research project for an independent ASUS Xonar DGX audio driver and audio stack targeting Windows 10 22H2 x64.

## Download and status — 2026-12-10

**0.1.29 corrected — functional headphone playback through the ASUS Xonar DGX front-panel connector in Windows 10 22H2 x64 Test Mode, as confirmed by the operator on physical hardware.** This is a laboratory build, not a Microsoft-signed production release. The rear-panel output, capture, S/PDIF, every negotiated format, sustained stability and OEM Exciter voltage parity have not been fully qualified.

- [Download the signed 0.1.29 laboratory ZIP](https://github.com/code34/xonar-dgx-rust/actions/runs/48495546742/artifacts/16377053382) ([build and signing logs](https://github.com/code34/xonar-dgx-rust/actions/runs/48495546742)).
- Artifact: `dgx-virtual-headphone-test-signed-isolated-lab-only`, ID `16377053382`.
- Build commit: `22e61e4afd21d0814c787ab1659bb9c2785ddf46` (driver source identical to `016f1240018d7fd0be4345bcc9076e8062ac97db`; only the one-off artifact publication gate differs).
- GitHub-reported archive SHA-256: `9c710084e72f10d0da7233a906c904dfc33ad38cdcf78f1ac2091963ae3538cf`.
- Certificate thumbprint: `73101A36CA8B156B06CB8DCEFBCA77802FAB3117` (specific to this ZIP; laboratory certificates are time-limited).
- 155 Rust tests, native APO checks, Windows 10 historical INF checks, kernel build and lab signature verification passed. Modern WHQL still fails INF error 2661. Do not install unsigned artifacts.

**Quick start:** [Installation, upgrade, control panel, uninstallation and recovery (English/French)](docs/INSTALLATION-WINDOWS.md). Keep the exact ZIP and ASUS backup for rollback.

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

1. Preserve the operator-confirmed front-panel playback path while qualifying the corrected 0.1.29 controls.
2. Verify rear output, capture, S/PDIF, all formats, repeated PnP/power transitions and sustained playback.
3. Measure physical Exciter voltage, distortion and latency against ASUS; subjective listening is not a voltage measurement.
4. Keep production signing and WHQL separate from laboratory testing.

## Lab installation and removal

Use the [complete Windows guide](docs/INSTALLATION-WINDOWS.md) before running these commands. On the independent recoverable test OS, from the matching extracted signed ZIP in elevated PowerShell, with Test Mode enabled and a healthy ASUS binding:

```powershell
$thumb = '73101A36CA8B156B06CB8DCEFBCA77802FAB3117' # corrected artifact 16377053382 only
.\XonarDgxInstaller.exe lab-check
.\XonarDgxInstaller.exe backup
# Copy the recovery backup to external media before continuing.
.\install_lab_cert.ps1 -ExpectedThumbprint $thumb -IsolatedTestSystem
.\XonarDgxInstaller.exe install-lab . --isolated-test-system
```

Stop on any error. Restart when required (3010), then verify the APO and open the control panel:

```powershell
.\XonarDgxInstaller.exe activate-apo-lab
.\XonarDgxInstaller.exe apo-status
.\XonarDgxInstaller.exe control
```

Remove using the exact installed package and its own thumbprint:

```powershell
.\uninstall_lab.ps1 -ExpectedThumbprint $thumb
# Alternative: also disable Test Mode after verified ASUS restoration.
# .\uninstall_lab.ps1 -ExpectedThumbprint $thumb -ExitTestMode
```

On 3010, restart and repeat removal. Confirm ASUS playback before another installation. [LAB-TEST.md](docs/LAB-TEST.md) contains historical evidence; [INSTALLER-RECOVERY.md](docs/INSTALLER-RECOVERY.md) covers WinRE.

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
