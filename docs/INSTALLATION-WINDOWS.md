# Xonar DGX Rust 0.1.29 — Windows installation and removal

[Français](#français) | [Recovery details](INSTALLER-RECOVERY.md)

## Download and status — 2026-12-10

**0.1.29 corrected — functional headphone playback through the ASUS Xonar DGX front-panel connector in Windows 10 22H2 x64 Test Mode, as confirmed by the operator on physical hardware.** This is a laboratory build, not a Microsoft-signed production release. The rear-panel output, capture, S/PDIF, every negotiated format, sustained stability and OEM Exciter voltage parity have not been fully qualified.

- [Download the signed 0.1.29 laboratory ZIP](https://github.com/code34/xonar-dgx-rust/actions/runs/48495546742/artifacts/16377053382) ([build and signing logs](https://github.com/code34/xonar-dgx-rust/actions/runs/48495546742)).
- Artifact: `dgx-virtual-headphone-test-signed-isolated-lab-only`, ID `16377053382`.
- Build commit: `22e61e4afd21d0814c787ab1659bb9c2785ddf46` (driver source identical to `016f1240018d7fd0be4345bcc9076e8062ac97db`; only the one-off artifact publication gate differs).
- GitHub-reported archive SHA-256: `9c710084e72f10d0da7233a906c904dfc33ad38cdcf78f1ac2091963ae3538cf`.
- Certificate thumbprint: `73101A36CA8B156B06CB8DCEFBCA77802FAB3117` (specific to this ZIP; laboratory certificates are time-limited).
- 155 Rust tests, native APO checks, Windows 10 historical INF checks, kernel build and lab signature verification passed. Modern WHQL still fails INF error 2661. Do not install unsigned artifacts.


## Before installation

Use an independent, recoverable Windows 10 22H2 x64 test installation with the physical DGX and healthy ASUS driver (service `cmudaxp`). Have a restorable Windows image, external backup, WinRE media and recovery keys available. Keep the exact old and new signed ZIPs in separate folders, with their own certificates. Close audio applications and reduce headphone volume. A signed kernel driver may still cause a blue screen.

Verify the downloaded ZIP against the GitHub-reported SHA-256 above (for example `Get-FileHash -Algorithm SHA256 -LiteralPath 'C:\Downloads\dgx-virtual-headphone-test-signed-isolated-lab-only.zip'`). Check `README.txt` for the build commit, certificate thumbprint and validity period; independently compare the thumbprint with the build signing log. Verify extracted files against `SHA256SUMS.txt` before executing them. Never use an expired or unverified package to install a new driver. Do not import a certificate from an unsigned artifact.

## Enable Test Mode (only if not already enabled)

On the isolated test OS, open PowerShell as Administrator:

```powershell
bcdedit.exe /set testsigning on
```

Only after success, restart Windows. If the command is blocked by policy, stop. Do not change Secure Boot, BitLocker, code integrity or signing policy on the everyday OS. See [Microsoft Test Mode instructions](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/the-testsigning-boot-configuration-option).

## Replace an earlier build

**First uninstall the currently installed package using its own extracted folder and its own verified certificate thumbprint**, as in [Uninstall](#uninstall-and-return-to-asus) below. Builds with the same version number may have different certificates. Do not pass the new thumbprint to the old uninstaller. For the earlier 0.1.29 artifact 16352775141, the thumbprint was `D16A9D4FECF5C2B0D57FE7FF14C9297337E5B137`. Keep Test Mode enabled during an upgrade. Restart if requested, rerun uninstall after code 3010, and confirm ASUS playback before continuing.

## Install corrected 0.1.29

Run each command separately in **elevated PowerShell**, from the new extracted signed ZIP. Stop on any error; do not paste all steps blindly. The following thumbprint applies only to artifact 16377053382:

```powershell
$thumb = '73101A36CA8B156B06CB8DCEFBCA77802FAB3117'
.\XonarDgxInstaller.exe lab-check
.\XonarDgxInstaller.exe backup
```

Copy the ASUS export, manifest and `restore-from-winre.cmd` from `%ProgramData%\XonarDgxRust\Recovery` to an external disk before proceeding. Check the original ASUS device is still healthy. Then:

```powershell
.\install_lab_cert.ps1 -ExpectedThumbprint $thumb -IsolatedTestSystem
.\XonarDgxInstaller.exe install-lab . --isolated-test-system
```

The first command verifies the signer and preflight, imports the matching public certificate and handles verified residues; it does not install the new driver. Ordinary `install` and `install-integrated` routes remain disabled. A return code of 3010 means a restart is required, not completed installation. After a successful install or requested restart, run:

```powershell
.\XonarDgxInstaller.exe activate-apo-lab
.\XonarDgxInstaller.exe apo-status
.\XonarDgxInstaller.exe status
```

If activation or status verification fails, stop and use the recovery procedure. Start playback at low volume on the **front-panel headphone jack**, using 48 kHz first (24-bit where offered); 96 kHz is optional, not an audible-quality guarantee. Native 7.1 and stereo expansion are distinct modes. Do not assume every mode is hardware-validated.

## Control panel and diagnostics

```powershell
.\XonarDgxInstaller.exe control
```

Choose Front Panel / front headphone output. If changing connector routing, restart at low volume as prompted. Start with neutral EQ and limiter enabled. Use **Apply hardware levels** for headphone mode/balance, **Apply DSP** for DSP-only settings, or **Apply all** for both. The corrected build separates microphone PGA from the headphone transaction. DSP confirmation requires a processed stream; play audio to confirm changes. Hardware register readback is not an output-voltage measurement.

```powershell
mmsys.cpl
.\diagnostics\DgxLive.exe --list
```

## Uninstall and return to ASUS

Close audio apps. From the **same signed package that is currently installed**, in elevated PowerShell:

```powershell
$thumb = '73101A36CA8B156B06CB8DCEFBCA77802FAB3117' # only for corrected artifact 16377053382
.\uninstall_lab.ps1 -ExpectedThumbprint $thumb
```

This invokes the installer rollback, verifies healthy ASUS binding, removes verified experimental settings and removes the matching lab certificate only when unused. On code 3010, restart and rerun the same command with the same certificate. If any step fails, stop: do not force package removal, delete arbitrary INF files or remove certificate trust manually. Verify ASUS audio and the `cmudaxp` service. Keep Test Mode enabled for another lab build.

To restore ASUS **and** disable Test Mode, use this alternative instead of the preceding uninstall command, while the matching package is still installed:

```powershell
.\uninstall_lab.ps1 -ExpectedThumbprint $thumb -ExitTestMode
```

Only after successful restoration, restart. If ASUS has already been restored and the uninstall completed without `-ExitTestMode`, the separate command is `bcdedit.exe /set testsigning off`, followed by restart. Never disable Test Mode while the lab driver is still bound. If Windows cannot boot, use WinRE and the backed-up `restore-from-winre.cmd` or restore the system image. See [recovery details](INSTALLER-RECOVERY.md).

## Français

**Pilote 0.1.29 corrigé : fonctionnement du casque sur la prise Front Panel confirmé par l'utilisateur sur une ASUS Xonar DGX physique, sous Windows 10 22H2 x64 en mode Test.** Ce n'est pas une certification complète du matériel ni une signature Microsoft.

[Télécharger le ZIP signé](https://github.com/code34/xonar-dgx-rust/actions/runs/48495546742/artifacts/16377053382) · [Journal de compilation](https://github.com/code34/xonar-dgx-rust/actions/runs/48495546742). Vérifier le SHA-256 et l'empreinte du certificat indiqués ci-dessus. L'empreinte est propre à ce ZIP. Ne jamais installer les artefacts non signés. Utiliser uniquement un Windows de test indépendant, restaurable, avec sauvegarde externe, pilote ASUS fonctionnel, support WinRE et clés de récupération disponibles.

### Désinstaller l'ancienne version avant la mise à jour

Ouvrir PowerShell administrateur dans le dossier de **l'ancien package**. Pour l'ancienne 0.1.29 (artefact 16352775141) uniquement :

```powershell
.\uninstall_lab.ps1 -ExpectedThumbprint D16A9D4FECF5C2B0D57FE7FF14C9297337E5B137
```

Pour tout autre build, employer l'empreinte vérifiée de son propre certificat. Sur code 3010, redémarrer puis relancer la même désinstallation. Vérifier le retour du pilote ASUS et du son. Conserver le mode Test pour installer le nouveau package.

### Installer la 0.1.29 corrigée

Dans PowerShell administrateur, activer le mode Test uniquement s'il ne l'est pas déjà, sur le Windows de test :

```powershell
bcdedit.exe /set testsigning on
```

Redémarrer après succès. Si Windows refuse, ne pas contourner les protections de démarrage. Décompresser le ZIP corrigé dans un nouveau dossier, vérifier son intégrité et exécuter les commandes une par une :

```powershell
$thumb = '73101A36CA8B156B06CB8DCEFBCA77802FAB3117'
.\XonarDgxInstaller.exe lab-check
.\XonarDgxInstaller.exe backup
```

Copier la sauvegarde ASUS, le manifeste et le script WinRE depuis `%ProgramData%\XonarDgxRust\Recovery` vers un support externe. Puis :

```powershell
.\install_lab_cert.ps1 -ExpectedThumbprint $thumb -IsolatedTestSystem
.\XonarDgxInstaller.exe install-lab . --isolated-test-system
```

Arrêter à la moindre erreur. En cas de redémarrage demandé (3010), redémarrer avant de poursuivre. Une fois l'installation réussie :

```powershell
.\XonarDgxInstaller.exe activate-apo-lab
.\XonarDgxInstaller.exe apo-status
.\XonarDgxInstaller.exe status
.\XonarDgxInstaller.exe control
```

Tester la prise casque Front Panel à faible volume. Commencer en 48 kHz / 24 bits si proposé. Le 96 kHz reste facultatif. Le bouton « Appliquer les niveaux matériels » pilote le casque ; « Appliquer DSP » ne modifie pas les registres du codec ; « Tout appliquer » combine les deux. La confirmation DSP nécessite un flux audio traité. Pour modifier la configuration audio Windows : `mmsys.cpl`.

### Désinstaller la 0.1.29 corrigée

Dans le dossier du ZIP corrigé installé, PowerShell administrateur :

```powershell
$thumb = '73101A36CA8B156B06CB8DCEFBCA77802FAB3117'
.\uninstall_lab.ps1 -ExpectedThumbprint $thumb
```

Pour désinstaller **et** quitter le mode Test, utiliser à la place :

```powershell
.\uninstall_lab.ps1 -ExpectedThumbprint $thumb -ExitTestMode
```

Sur 3010, redémarrer et relancer la même commande. Si la restauration ASUS échoue, ne pas forcer : conserver le certificat et utiliser la sauvegarde WinRE. Une fois la restauration ASUS vérifiée, redémarrer si nécessaire. Pour quitter le mode Test après une désinstallation déjà réussie, exécuter `bcdedit.exe /set testsigning off` puis redémarrer. Ne jamais désactiver le mode Test tant que le pilote expérimental est lié à la carte.
