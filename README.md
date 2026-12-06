# Xonar DGX Rust

Rust-first research project for an independent ASUS Xonar DGX audio driver and audio stack targeting Windows 10 22H2 x64.

**Status: WaveRT render/capture source implementation in progress. CI builds a recovery-aware installer and an unsigned INF/CAT/SYS package for signing. The driver is not yet installable under normal Windows security policy and has not been validated on the physical Xonar DGX. Do not install the unsigned package.**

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

The current hardware module only describes register offsets, GPIO masks and codec transactions. It does not touch the card.

A real Windows PCI audio driver must implement Plug and Play, resource mapping, interrupts, DMA, streaming, power management, packaging and signing. PortCls/WaveRT and the exact supported Windows driver model must be validated. A user-mode WASAPI program cannot replace the kernel driver.

Do not uninstall the working ASUS driver or test unverified register writes on the daily-use system. Early kernel tests require a recovery plan and preferably a separate test machine.

See [AUDIO-PERFORMANCE.md](docs/AUDIO-PERFORMANCE.md) for the low-latency DSP architecture and measurement plan, and [ROADMAP.md](docs/ROADMAP.md), [WAVERT-IMPLEMENTATION.md](docs/WAVERT-IMPLEMENTATION.md), [INSTALLER-RECOVERY.md](docs/INSTALLER-RECOVERY.md), [HARDWARE.md](docs/HARDWARE.md), [CMI8786-DATASHEET.md](docs/CMI8786-DATASHEET.md), [PCI-RESOURCES.md](docs/PCI-RESOURCES.md) and [WINDOWS-DRIVER.md](docs/WINDOWS-DRIVER.md).

## Windows PCI resource inspection

On the target Windows 10 22H2 machine, run the read-only resource report before attempting hardware access:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\tools\inspect-xonar-resources.ps1
```

It reports the PnP device and WMI-allocated resources; it does not touch device registers or alter the installed driver. See [PCI-RESOURCES.md](docs/PCI-RESOURCES.md).
