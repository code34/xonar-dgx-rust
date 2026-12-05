# Windows driver architecture

Target: Windows 10 22H2 x64.

## What a real replacement requires

A kernel-mode PCI audio driver must correctly handle Plug and Play, resource assignment and mapping, interrupts, DMA, audio streaming and position reporting, power transitions, device removal, recovery, INF packaging and signing.

A user-mode WASAPI program cannot replace the kernel driver or perform the full hardware initialization.

## Driver model

Investigate documented Windows audio models and their support on Windows 10 22H2 before committing to one. PortCls/WaveRT is a candidate for a conventional PCI audio miniport. Do not select ACX solely because it is newer; verify framework and OS support.

## Rust approach

Rust is preferred for new code. Prove that required WDK/DDI entry points, callbacks, IRQL rules, memory ownership and ABI requirements can be met safely and maintainably. If a small C/C++ WDK bridge is required by the supported toolchain/framework, isolate it to ABI glue; keep DSP, policy, protocol and UI in Rust.

## Safety

- Do not uninstall the working ASUS driver before a tested recovery path exists.
- Use a disposable test environment or separate test machine for early kernel work.
- Do not disable Secure Boot or kernel signature enforcement as a normal installation procedure.
- Test signing is development-only; distribution requires applicable Microsoft signing.
- Provide recovery instructions before hardware tests.
