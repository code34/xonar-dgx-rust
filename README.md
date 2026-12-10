# Xonar DGX Rust

Rust-first research project for an independent ASUS Xonar DGX audio driver and audio stack targeting Windows 10 22H2 x64.

**Current project status (2026-12-10): 0.1.29 corrected — functional headphone playback on the physical ASUS Xonar DGX front-panel connector in Windows 10 22H2 x64 Test Mode, as reported by the operator.** This is a test-signed laboratory build, not a Microsoft-signed production release. Rear output, capture, S/PDIF, the full format matrix, long-duration stability and OEM Exciter voltage parity remain to be qualified.

The current driver source is on the [0.1.29 development branch](https://github.com/code34/xonar-dgx-rust/tree/feat/native-96k-exciter-v0.1.29), not merged into this historical main source tree. No official release has been published.

## Download / Téléchargement

- [Signed corrected 0.1.29 ZIP](https://github.com/code34/xonar-dgx-rust/actions/runs/48495546742/artifacts/16377053382) (artifact 16377053382; [verified CI run](https://github.com/code34/xonar-dgx-rust/actions/runs/48495546742)).
- [Installation, upgrade, control panel, uninstallation and recovery](https://github.com/code34/xonar-dgx-rust/blob/02e9ba6151f839b8a686e006a90038aaa66689fe/docs/INSTALLATION-WINDOWS.md) · [Guide en français](https://github.com/code34/xonar-dgx-rust/blob/02e9ba6151f839b8a686e006a90038aaa66689fe/docs/INSTALLATION-WINDOWS.md#français).
- Certificate thumbprint for this exact ZIP: `73101A36CA8B156B06CB8DCEFBCA77802FAB3117`.
- GitHub-reported ZIP SHA-256: `9c710084e72f10d0da7233a906c904dfc33ad38cdcf78f1ac2091963ae3538cf`.
- 155 Rust tests, native APO, kernel build and lab signing checks passed. Modern WHQL still fails INF error 2661. **Never install unsigned artifacts.**

## Quick commands (laboratory only)

Read the [complete guide](https://github.com/code34/xonar-dgx-rust/blob/02e9ba6151f839b8a686e006a90038aaa66689fe/docs/INSTALLATION-WINDOWS.md) before installing. Use an independent recoverable Windows test OS, a healthy ASUS binding, verified ZIP/certificate and external recovery backup. From the extracted signed package in elevated PowerShell, enable Test Mode if needed (`bcdedit.exe /set testsigning on`, then restart; stop if blocked by policy). Uninstall any previous build from its own package and with its own thumbprint first.

```powershell
$thumb = '73101A36CA8B156B06CB8DCEFBCA77802FAB3117'
.\XonarDgxInstaller.exe lab-check
.\XonarDgxInstaller.exe backup
# Save the ASUS recovery files to external media before continuing.
.\install_lab_cert.ps1 -ExpectedThumbprint $thumb -IsolatedTestSystem
.\XonarDgxInstaller.exe install-lab . --isolated-test-system
```

Stop on any error; restart when required (3010), then:

```powershell
.\XonarDgxInstaller.exe activate-apo-lab
.\XonarDgxInstaller.exe apo-status
.\XonarDgxInstaller.exe control
```

Start on Front Panel at low volume, 48 kHz / 24-bit where offered. To uninstall and restore ASUS, from the exact installed signed package:

```powershell
.\uninstall_lab.ps1 -ExpectedThumbprint $thumb
# Alternative: also turn off Test Mode after successful restoration.
# .\uninstall_lab.ps1 -ExpectedThumbprint $thumb -ExitTestMode
```

On 3010, restart and rerun uninstall. If the uninstall fails, keep the certificate and use the recovery instructions; do not force removal. Confirm ASUS playback before the next install. Certificate values change between builds, even if the version number is unchanged.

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
- `crates/dgx-dsp`: safe DSP primitives.
- `crates/dgx-hw`: device identity, Oxygen/CS4245 protocol model, tested SPI sequencing, codec shadow initialization, clock configuration, validated DMA rings and DMA stream-control models.
- `docs`: evidence, hardware research, Windows driver architecture and roadmap.

## Build

```powershell
cargo test --workspace
```

## Important engineering constraints

The portable hardware module in this historical main source tree only describes register offsets, GPIO masks and codec transactions. The 0.1.29 development branch contains the experimental WDK adapter performing physical I/O. See the development-branch documentation for the current implementation.

A real Windows PCI audio driver must implement Plug and Play, resource mapping, interrupts, DMA, streaming, power management, packaging and signing. PortCls/WaveRT and the exact supported Windows driver model must be validated. A user-mode WASAPI program cannot replace the kernel driver.

Do not uninstall the working ASUS driver or test unverified register writes on the daily-use system. Early kernel tests require a recovery plan and preferably a separate test machine.

See [ROADMAP.md](docs/ROADMAP.md), [WAVERT-IMPLEMENTATION.md](docs/WAVERT-IMPLEMENTATION.md), [INSTALLER-RECOVERY.md](docs/INSTALLER-RECOVERY.md), [HARDWARE.md](docs/HARDWARE.md), [CMI8786-DATASHEET.md](docs/CMI8786-DATASHEET.md), [PCI-RESOURCES.md](docs/PCI-RESOURCES.md) and [WINDOWS-DRIVER.md](docs/WINDOWS-DRIVER.md).

## Windows PCI resource inspection

On the target Windows 10 22H2 machine, run the read-only resource report before attempting hardware access:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\tools\inspect-xonar-resources.ps1
```

It reports the PnP device and WMI-allocated resources; it does not touch device registers or alter the installed driver. See [PCI-RESOURCES.md](docs/PCI-RESOURCES.md).
