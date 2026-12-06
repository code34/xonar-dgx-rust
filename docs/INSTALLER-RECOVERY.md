# Installer and recovery procedure

Target: Windows 10 22H2 x64, ASUS Xonar DGX hardware ID
`PCI\VEN_13F6&DEV_8788&SUBSYS_85211043`.

## Important status

The Rust recovery utility is built as `XonarDgxInstaller.exe` by Windows CI. It is not a driver-signing tool. CI produces unsigned submission candidates and separate test-signed laboratory packages with an ephemeral certificate. There is no Microsoft-signed release. Normal installation remains locked; a dedicated lab installer accepts only its matching test-signed package on an isolated test system. Never weaken the daily-use system's security settings. See [LAB-TEST.md](LAB-TEST.md).

A kernel driver can still cause a bugcheck even when signed. No installer can guarantee zero blue screens. The safeguards here are package backup, strict device/provider checks, a recorded staged-package identifier, an online restore command and an offline WinRE rollback script.

## Utility commands

Run from an elevated Command Prompt or right-click the executable and select **Run as administrator**:

```powershell
XonarDgxInstaller.exe status
XonarDgxInstaller.exe backup
XonarDgxInstaller.exe preflight C:\path\to\integrated
# Future signed release only; current builds refuse these commands:
XonarDgxInstaller.exe install C:\path\to\xonar_dgx.inf
XonarDgxInstaller.exe install-integrated C:\path\to\integrated
XonarDgxInstaller.exe uninstall
```

`restore` is retained as an alias for `uninstall`. With no arguments (or `gui`), the executable opens the embedded Windows Forms interface. This is a graphical frontend to the same Rust CLI; it does not elevate privileges automatically.

Before installation, it requires the exact DGX device, a currently active signed ASUS driver, a matching INF and a present catalog with a valid signature. It exports the ASUS package with `pnputil /export-driver` to:

`%ProgramData%\XonarDgxRust\Recovery\backup-<timestamp>\`

It then stages the experimental package, records its published `oemNN.inf` name in the recovery manifest, and only then asks PnP to bind it. It verifies that the exact published experimental INF is active after installation. If that verification query fails or reports a different package, it attempts to restore ASUS automatically. The ASUS package is never deleted.

The restore/uninstall command removes only a currently active package whose provider is `code34`, reinstalls the exported ASUS INF, rescans devices and verifies that the ASUS provider is active. If ASUS is already active, it removes the staged experimental package without touching ASUS.

## Recovery if Windows will not boot

The backup directory contains `restore-from-winre.cmd`. If Windows repeatedly blue-screens:

1. Enter Windows Recovery Environment (WinRE) and open **Troubleshoot → Advanced options → Command Prompt**.
2. Identify the Windows volume letter and the backup volume letter; WinRE can assign different letters. Locate the backup under `ProgramData\XonarDgxRust\Recovery`.
3. Run the script from the backup folder, passing the backup directory as its argument. It asks for the offline Windows volume root (for example `D:\`).
4. The script reads the recorded experimental `oemNN.inf`, removes that package from the offline Windows image with DISM, then adds the preserved ASUS package recursively.
5. Restart and verify that the ASUS driver loads.

The script fails closed if the experimental package identifier or backup is missing. Do not guess an INF name. The exported ASUS package remains in the recovery directory.

## Release gate still outstanding

The CI-built driver image is not yet a signed installable release. The INF catalog must be generated and signed through an accepted Windows kernel-driver signing route (for example Microsoft attestation/WHQL signing) before the utility will permit installation under normal Windows security policy. The driver also needs physical testing for PnP start/stop, playback, capture, interrupts, suspend/resume and removal. Until then, do not install it on the daily-use system.


## Current release lock (2026-12-06)

Installation is deliberately disabled in both CLI install entry points and
the graphical interface. Unsigned integrated artifacts are not approved for hardware testing;
the separate signed lab package is restricted to the isolated test procedure. The GUI offers status, signature preflight, ASUS export and explicit
rollback of a recorded installation; its visual behavior has not been tested
on Windows 10 hardware.

The dual-package design stores the exact published INF identities and copies
the INF bytes before binding the parent. Recovery checks the identities
before removing packages; WinRE stages ASUS first, then removes only matching
recorded experimental packages. These safeguards have source-level and CI checks. The operator reported one successful manual ASUS recovery after reboot; automatic and offline recovery are not proven. Old manifests without the new saved
INF copies will fail closed and need manual investigation.

The current WDK's InfVerif /h validation with Windows build 19045 rules
rejects the APO's SoftwareComponent registry entries with error 2661.
Microsoft's deployment guidance requires SoftwareComponent for Windows 10
and AudioProcessingObject for Windows 11; device-relative HKR APO registration
is supported starting in Windows 10 1809.
References:
- https://learn.microsoft.com/windows-hardware/drivers/dashboard/deploying-audio-processing-objects
- https://learn.microsoft.com/windows-hardware/drivers/audio/implementing-audio-processing-objects

The historical WDK workflow is an independent compatibility diagnostic, not
an override for the strict integrated-package gate. Run 47631204936 produced
catalogs but its InfVerif invocation printed "Invalid build string"; that
artifact must not be used. The modern gate now requires an explicit positive
result and the expected OS build. Test-signed packages and partial physical installations have been performed; neither constitutes a Microsoft signature or a complete release qualification.
