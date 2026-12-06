# Installer and recovery procedure

Target: Windows 10 22H2 x64, ASUS Xonar DGX hardware ID
`PCI\VEN_13F6&DEV_8788&SUBSYS_85211043`.

## Important status

The Rust recovery utility is built as `XonarDgxInstaller.exe` by Windows CI. It is not a driver-signing tool. The current experimental `.sys` is unsigned and the repository does not yet contain a signed catalog. The utility deliberately refuses to install a package unless its catalog reports a valid Authenticode signature. Do not enable test-signing mode or disable Secure Boot to bypass this check.

A kernel driver can still cause a bugcheck even when signed. No installer can guarantee zero blue screens. The safeguards here are package backup, strict device/provider checks, a recorded staged-package identifier, an online restore command and an offline WinRE rollback script.

## Utility commands

Run from an elevated Command Prompt or right-click the executable and select **Run as administrator**:

```powershell
XonarDgxInstaller.exe status
XonarDgxInstaller.exe backup
XonarDgxInstaller.exe install C:\path\to\xonar_dgx.inf
XonarDgxInstaller.exe uninstall
```

`restore` is retained as an alias for `uninstall`. With no arguments, the executable prints its command usage; it does not open an interactive menu.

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
