# Xonar DGX Rust 0.1.27: Windows lab installation and removal

[Français](#français). **Windows 10 22H2 x64, ASUS Xonar DGX, an independent,
recoverable test installation only.** Earlier builds played stereo and
virtual 7.1 on a physical DGX in Test Mode. This is not a hardware result
for 0.1.27. The driver is not Microsoft-signed and no test guarantees
that a kernel driver cannot cause a blue screen.

## Before you start

- Confirm the ASUS DGX is working with its original driver (service
  `cmudaxp`). Have a restorable Windows image, external backup and WinRE
  media. Keep any drive recovery keys available.
- Use only the artifact named **dgx-virtual-headphone-test-signed-isolated-lab-only**
  from the matching [Windows native APO run](https://github.com/code34/xonar-dgx-rust/actions/workflows/apo.yml).
  Confirm the run commit, archive integrity and certificate thumbprint.
  The extracted package has `README.txt` (commit and thumbprint),
  `SHA256SUMS.txt` (file hashes), and `DGX-LAB.cer` (public certificate).
  If only an unsigned or attestation candidate exists, **stop**.
- Test signing must already be enabled on this test installation, with a
  restart completed. See [Microsoft's Test Mode documentation](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/the-testsigning-boot-configuration-option).
  If your policy blocks it, stop. Do not alter Secure Boot, BitLocker, or
  signing policy on your everyday Windows installation. Close audio
  applications and start at low volume.

## Installation

In an elevated PowerShell, from the extracted signed package:

```powershell
$thumb = 'REPLACE_WITH_THE_VERIFIED_40_CHARACTER_THUMBPRINT'
.\XonarDgxInstaller.exe lab-check
.\XonarDgxInstaller.exe backup
.\install_lab_cert.ps1 -ExpectedThumbprint $thumb -IsolatedTestSystem
.\XonarDgxInstaller.exe install-lab . --isolated-test-system
```

Stop at any error. Copy the ASUS export, manifest and
`restore-from-winre.cmd` from `%ProgramData%\XonarDgxRust\Recovery` to an
external disk before installing. The certificate script verifies the signer,
checks the lab OS, handles verified residues and runs preflight; it does not
install the new driver. If upgrading from another active lab package, first
uninstall it using that exact old package.

A restart-required installer result (code 3010) is not success yet. Restart
the test OS, then run `.\XonarDgxInstaller.exe activate-apo-lab` and
`.\XonarDgxInstaller.exe apo-status`. Do the same read-only APO status check
after a successful ordinary lab installation. Start with stereo at low
volume, then check native 7.1 and stereo expansion separately at 48 kHz.
The control panel opens with `.\XonarDgxInstaller.exe control`.

## Uninstall and return to ASUS

Close audio apps. From the **same signed package**, in elevated PowerShell:

```powershell
.\uninstall_lab.ps1 -ExpectedThumbprint $thumb
```

If it returns 3010, restart and rerun the same command with the same
thumbprint. Do not force package removal. Confirm that the ASUS binding
(`cmudaxp`) and sound are back. To have the successful uninstall also turn
off Test Mode for the next boot, add `-ExitTestMode`; the script does not
remove trust or change boot policy if restoration cannot be verified.
Restart after changing boot mode. If Windows cannot boot, use WinRE,
the backed-up `restore-from-winre.cmd`, or your system image. See
[recovery details](INSTALLER-RECOVERY.md).

## Français

**Pour essayer :** Windows 10 22H2 x64 de test, DGX physique, pilote ASUS
fonctionnel, image restaurable et support WinRE. Des versions antérieures
ont fait fonctionner la stéréo et le 7.1 virtuel en mode Test. Cela ne
valide pas la 0.1.27 sur une carte. Il n’y a pas de version signée par
Microsoft.

1. Télécharge uniquement l’artefact de labo **test-signed** du bon run GitHub.
   Vérifie le commit, les sommes SHA-256 et l’empreinte du certificat.
   N’installe ni le ZIP non signé ni le candidat à l’attestation.
2. Sur le Windows de test en mode Test, ouvre PowerShell en administrateur.
   Lance `lab-check`, puis `backup`. Copie la sauvegarde ASUS, le manifeste
   et le script WinRE sur un autre disque. Suis ensuite les deux dernières
   commandes de la section Installation, avec l’empreinte vérifiée.
3. Si l’installation demande un redémarrage (3010), redémarre, lance
   `activate-apo-lab` puis vérifie `apo-status`. Teste la stéréo à faible
   volume avant le 7.1. Si le son est instable, arrête l’essai.
4. Pour désinstaller, utilise `uninstall_lab.ps1 -ExpectedThumbprint $thumb`
   **du même paquet**. Sur 3010, redémarre puis relance le script. Vérifie
   que le son et le pilote ASUS sont revenus. L’option `-ExitTestMode`
   désactive le mode Test pour le démarrage suivant après une restauration
   vérifiée. En cas d’échec, ne force pas la suppression : passe par WinRE
   ou restaure l’image.
