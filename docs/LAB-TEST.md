# Start here

Use the [current 0.1.29 installation and removal guide](INSTALLATION-WINDOWS.md).

2026-12-10: the operator confirms functional front-panel headphone playback on the physical ASUS Xonar DGX in Windows 10 22H2 x64 Test Mode. The corrected signed artifact is [16377053382](https://github.com/code34/xonar-dgx-rust/actions/runs/48495546742/artifacts/16377053382); see the guide for exact installation, removal, certificate and recovery commands. This is partial hardware evidence, not full format, rear-panel, capture, long-duration or WHQL qualification.

The sections below are historical engineering notes, not the current install sequence.

# 0.1.18 audio quality and metering (development)

Keep the known-working kernel unchanged. The new Scène slider blends measured SADIE II HRTF and conventional downmix from 0 to 100%; Direct ignores the slider. HRTF common reference recovery and EQ headroom are documented in [GAIN-AUDIT-0.1.15.md](GAIN-AUDIT-0.1.15.md) and [EQ-PROFILES.md](EQ-PROFILES.md). Begin at 0 dB gain, neutral EQ and low Windows volume.

The control panel displays actual input peaks per APO channel and the post-DSP stereo pair (maximum block peak/RMS across active streams, not a sum or integrated loudness). The flower displays channel activity, the orb stereo level balance, not inferred directions or externalization. Limiter/near-full-scale indicators are digital, not true-peak or analog-distortion measurements. If no graph reports, the UI labels this and shows a separate Windows endpoint peak when available. Capture meter uses Windows endpoint peak and may be silent when no capture stream is open.

Mic page: apply bounded hardware PGA first; use low headphone volume, never speakers. Test + replay captures five seconds in RAM and plays them back only after capture stops; the return level is attenuated to at most 0.25 linear amplitude. Live software monitor is limited to 30 seconds, requires 48 kHz float mono/stereo capture, can be stopped and may show clock drift/latency. Neither mode writes files, enables AEC, or changes the default endpoint. Close the panel to stop the helpers. Capture RMS and near-full-scale count are reported by the five-second test.

Meters share only fixed-size level statistics. The elevated panel creates a random global mapping and mutex with restricted ACL, publishes a 16-byte nonce; APO control timers merge private atomics outside the audio thread, and the mapping expires without UI heartbeat. The token is removed on close and cleanup. If unavailable, the panel reports missing measurements rather than inventing them. Full physical validation and objective distortion/latency comparisons remain pending. Exciter and 24-bit kernel investigation are separate.

# Version 0.1.16 recovery update

The 0.1.15 physical start failed with Kernel-PnP event 411 / STATUS_NOT_SUPPORTED. This build restores the 0.1.14 kernel source, retains the APO fixes, and defers the 24-bit negotiation and extended hardware snapshot. No physical validation is implied.

The signed lab executable now checks healthy ASUS binding and an exported verified recovery backup, inventories all DGX parent/component packages rather than relying on stale OEM numbers, matches preserved INF bytes by SHA-256 and pinned lab catalog signers, removes only verified DGX component nodes and packages, and checks for remaining packages and global registrations. A global registry key is removed only if it matches a verified local component and signed DLL; ambiguous orphan keys stop cleanup for manual review. No /force, no boot-policy changes. Pending PnP removal returns 3010; reboot and rerun. Explicit uninstall revokes known lab certificates only after all matching packages and global registrations are gone and no other installed package uses the signer. The final verification includes the xonar_dgx_probe kernel service; residual service registration requests a reboot instead of being deleted manually. Unknown or unverifiable residues are reported, not deleted. ASUS backup files and recovery manifests are intentionally retained. The certificate preparation script runs cleanup of previous builds before preflight and keeps the new signer trusted for installation. The direct cleanup command is `XonarDgxInstaller.exe cleanup-residues` (ASUS must be healthy). Only use this on the independent recoverable lab OS. For current 0.1.16, use the exact signed package's uninstall_lab.ps1. Do not retry 0.1.15.

# Historical version 0.1.14 laboratory update

This update retains the 0.1.13 verified codec controls and Windows 10 global
COM compatibility. EQ, digital gain and stereo-only direct bypass now use
one versioned registry snapshot. An event-driven non-real-time registry watcher
publishes a single atomic settings word to the processing owner. All EQ
coefficients and gain scalars are prepared at graph lock. Changes crossfade
over 480 frames (10 ms at 48 kHz), without extra audio buffering, registry I/O,
allocation or blocking waits on the processing path. The registry watcher is
disarmed and drained before the APO is destroyed. The installer creates the
settings key before first binding; uninstall removes the new settings value.
Actual graph activation, hardware gain response, notification delivery and
audible transitions must still be verified on a recoverable Windows 10 test OS.
The final 0.1.14 revision added acknowledgment after a processed stream completed the settings transition. It does not confirm every active graph.

# Historical version 0.1.13 laboratory update

The 0.1.13 Windows 10 22H2 **test-signed laboratory** route verifies the signed
component and duplicates its exact project-owned local COM and AudioEngine keys
in the global 64-bit registry. This preserves the activation demonstrated on
0.1.10/0.1.12. This is not a production or Windows 11 isolation strategy.
Ordinary installation remains disabled. No protected audio or code integrity
policy is changed by this registration. On a PnP reboot-required result,
complete the reboot, then run `XonarDgxInstaller.exe activate-apo-lab` before
testing; `apo-status` is read-only. Uninstall compares the global keys with the
verified local signed component and removes only those matching keys before
removing the component. A mismatched key stops automatic removal.

Migration from the exact 0.1.12 lab build used for the manual global-registration
test: run `cleanup_012_global.ps1` from the new extracted package while 0.1.12
is still bound, then use the **old** package's uninstall script with its own
certificate thumbprint. Do not upgrade over an active experimental package.

Control panel: mode, balance and mic gain are sent through a bounded private
topology KS property. The driver serializes the SPI operation with power/stream
state changes, verifies four codec registers and attempts to restore their
previous values on failure. No DMA restart is requested. The GUI displays the
hardware readback. The physical response, anti-pop behaviour and live gain
changes still require testing with low listening volume in an isolated lab.
EQ and digital gain still require a new audio graph in this version.

The historical instructions below predate this compatibility change; where
they conflict with this update, use the version-specific notes above.

# Premier essai matériel — Windows 10 22H2 x64

Ce package est signé pour le développement, avec un certificat éphémère,
pas par Microsoft. Ne pas l'utiliser sur le Windows quotidien. Le pilote
a été chargé sur une DGX physique pour des essais partiels (voir
PHYSICAL-TEST-PLAN.md). Aucun mécanisme ne garantit l'absence de BSOD.

## Préconditions
- Installation Windows de test indépendante sur un disque dédié, avec accès
  physique à la DGX. Une VM sans accès PCI à la carte ne suffit pas.
- Image système restaurable, sauvegarde des données et support de récupération
  accessible indépendamment du Windows testé. Conserver les clés de récupération
  nécessaires hors du PC. Vérifier la restauration avant la modification.
- Windows de test déjà configuré pour accepter les pilotes test-signés
  selon la documentation Microsoft. Ne pas modifier le démarrage sécurisé,
  BitLocker, la stratégie de signature ou le BCD du Windows quotidien.
- Pilote ASUS signé, installé et fonctionnel sur le Windows de test.
- Certificat DGX-LAB.cer vérifié contre le thumbprint du package et le SHA256
  de l'archive GitHub Actions. Aucun fichier PFX ni clé privée à importer.

Documentation Microsoft :
https://learn.microsoft.com/windows-hardware/drivers/install/test-signing
https://learn.microsoft.com/windows-hardware/drivers/install/configuring-the-test-computer-to-support-test-signing

## Avant le chargement du pilote

Ouvrir PowerShell administrateur sur le Windows de test.
Exécuter depuis le répertoire décompressé :

    .\XonarDgxInstaller.exe lab-check
    .\XonarDgxInstaller.exe backup

Copier la sauvegarde ASUS vers un support externe. Vérifier que le dossier
contient le package exporté, le manifeste et restore-from-winre.cmd.
Le programme ne change pas les paramètres de sécurité. Il exige que le noyau
en cours d'exécution ait activé la signature de test et l'intégrité du code.
Le certificat public doit être approuvé selon la procédure Microsoft sur ce
Windows de test uniquement. Le contrôle Authenticode doit ensuite réussir :

    .\XonarDgxInstaller.exe preflight .

## Installation expérimentale

Seulement si toutes les préconditions sont satisfaites et que la machine
est bien le système de test indépendant :

    .\XonarDgxInstaller.exe install-lab . --isolated-test-system

Cette option est exclusivement présente dans le build de laboratoire lié
au certificat de ce package. Elle vérifie les quatre signatures et réalise
une nouvelle sauvegarde avant de mettre en place les deux INF. La commande
ordinaire install reste bloquée. Ne pas forcer l'association si PnP refuse.

## Premier essai
1. Vérifier que le périphérique et le composant APO sont démarrés sans erreur.
2. Casque débranché pendant l'installation et volume très faible avant écoute.
3. Vérifier que Windows propose 7.1, 48 kHz ; tester le son stéréo, puis les
   canaux surround et un jeu. Aucun gain Exciter n'est appliqué.
4. Si le son est absent, déformé ou instable, arrêter l'essai et restaurer.
5. Suspendre/reprendre uniquement après une lecture stable. Noter les éventuels
   défauts et codes d'erreur.

## Restauration

    .\XonarDgxInstaller.exe uninstall

Le programme tente de remettre le package ASUS exact avant de retirer le
composant APO. En cas d'échec de démarrage, utiliser l'environnement WinRE
et le script du dernier manifeste enregistré, ou restaurer l'image système
indépendante. Le script ne doit pas être considéré comme validé physiquement.
Retirer la confiance accordée au certificat de test après désinstallation
selon la procédure Microsoft, uniquement sur l'OS de test.

Limites : le WHQL moderne rejette toujours la classe SoftwareComponent de
l'APO (erreur 2661) ; le WDK historique Windows 10 valide les INF. Il ne
s'agit ni d'une certification WHQL ni d'une garantie de compatibilité.

## Signature Microsoft et retour au Windows quotidien

Le mode test a été désactivé après restauration ASUS et les jeux de
l'opérateur fonctionnent de nouveau. Ne pas réactiver le mode test pour
un usage quotidien, ni tenter de contourner les anti-cheats.

La documentation Microsoft (mise à jour le 14 avril 2026) indique que
l'attestation pour Windows 10 Desktop peut traiter PETrust et les DLL,
sans campagne HLK complète. Elle nécessite cependant un compte développeur
matériel et un certificat EV pour signer le CAB. Une signature d'attestation
ne constitue pas une certification WHQL ni une garantie de compatibilité
avec un anti-cheat. Elle ne permet pas la publication grand public sur
Windows Update. Les conditions exactes du portail restent à vérifier.

- https://learn.microsoft.com/windows-hardware/drivers/dashboard/driver-signing-offerings
- https://learn.microsoft.com/windows-hardware/drivers/dashboard/code-signing-attestation

Le workflow Windows native APO construit désormais un candidat CAB non signé
avec deux dossiers (pilote et composant APO), INF, binaires, catalogues et
symboles PDB correspondants. Il vérifie l'extraction et les SHA-256 des
membres. Ce candidat est uniquement destiné à préparer une éventuelle
soumission, pas à l'installation. Le contrôle WHQL moderne reste obligatoire
pour une version publiée. Aucun compte, certificat EV ni paiement n'est
fourni par ce processus CI; aucune soumission externe n'est effectuée.
Les modes KS Default/Media/Movie sont implémentés en source. La version 0.1.7 ajoute une trace ETW de l'activation COM et de la négociation des formats, non encore validée sur la carte physique.

## Diagnostic APO v0.1.7 (après installation sur OS de test uniquement)

Le test précédent a accepté les huit canaux, mais seuls les canaux 1 et 2 étaient audibles. Le test autonome de la DLL installée était positif. Utiliser les exécutables de diagnostic du même build. À faible volume :

    .\diagnostics\DgxLive.exe --list
    .\diagnostics\trace_apo.ps1 -EndpointIndex INDEX

Remplacer INDEX par le numéro de l'unique sortie DGX de test. Le script collecte WASAPI, événements ETW du fournisseur DGX et Code Integrity dans un dossier distinct; il ne change ni registre, ni services, ni certificats, ni démarrage. Une absence d'événements ne prouve pas un rejet PETrust; corréler avec la trace de chargement des images. Distinguer une activation COM, une initialisation de découverte et un LockForProcess réussi. Aucun événement n'est écrit dans APOProcess : les compteurs de blocs traités et d'erreurs sont restitués lors d'UnlockForProcess. Une suggestion S_FALSE est possible si le format proposé par l'autre connexion conserve exactement la disposition de canaux. Aucun repli silencieux du 7.1 vers une entrée stéréo. Ne pas relâcher la protection audio pour obtenir un résultat.

## Scripts de preparation et de restauration

Sur le Windows de laboratoire isolé, vérifier le SHA256 de l'archive téléchargée contre celui publié par GitHub Actions avant d'exécuter un script. Relever l'empreinte du certificat dans le journal CI de signature du build correspondant (source indépendante du contenu extrait). Depuis PowerShell administrateur, remplacer EMPREINTE_CI par les 40 caractères hexadécimaux :

    .\install_lab_cert.ps1 -ExpectedThumbprint EMPREINTE_CI -IsolatedTestSystem

Ce script vérifie les identités de signature, importe le même certificat dans Root et TrustedPublisher, vérifie les signatures, exécute lab-check, backup et preflight. En cas d'échec, il retire les entrées de confiance qu'il vient d'ajouter. Il n'installe pas le pilote. Conserver la sauvegarde et suivre la procédure install-lab ci-dessus.

Après les essais, depuis le package exact installé :

    .\uninstall_lab.ps1 -ExpectedThumbprint EMPREINTE_CI

Le script restaure ASUS via l'installateur existant, vérifie l'association PnP et refuse de retirer la confiance tant qu'un autre package de pilote utilise ce certificat. Il retire uniquement le certificat du build indiqué, même si importé manuellement auparavant. Le mode test reste inchangé par défaut ; ajouter -ExitTestMode pour le désactiver au prochain démarrage après restauration réussie. Aucun redémarrage forcé. Les entrées COM globales temporaires du diagnostic précédent doivent être retirées séparément avant restauration. Ces scripts sont réservés au laboratoire et ne remplacent pas une image système restaurable.

## Audio control panel (v0.1.11)
On the isolated lab machine, after installing the matching package, use an administrator PowerShell and run:

    .\XonarDgxInstaller.exe control

The Windows Forms panel saves a digital makeup gain (0 to +24 dB; default 0) in the project-owned HKLM 64-bit software key. It is read at the next APO LockForProcess, not during the real-time callback. Close and reopen audio applications; a new graph may require an audio-service restart. Start with Windows volume low, especially after raising the setting. The +9/+16 dB buttons are digital makeup presets, separate from the DAC mode dropdown. The dropdown selects CS4245 DAC attenuation: original -4 dB, VOIP -16 dB, Pro-gaming -7 dB, Exciter 0 dB. It is read at device start and cached for D0 restoration; restart Windows to apply. Ten EQ bands are saved as a validated 40-byte vector of signed dB values (-12..12), applied at next graph creation in stereo and surround. The optional linked sample-peak guard has no lookahead, and is not an acoustic hearing-safety guarantee. The DAC values correspond to the CS4245 attenuation scale and the historical Linux DG/DGX headphone volume offsets; exact equivalence with the proprietary ASUS analog path is not yet physically measured. The uninstaller removes the three audio setting values after successful restoration. This does not resolve native component-local APO activation; do not retain diagnostic global COM entries between builds.

## Native APO registration migration (v0.1.12)
The COM class changes to {B71D4A28-7C95-4B5F-9A2E-D1C60F8843AB}. The new class is declared only under device-relative HKR in the SoftwareComponent INF, and referenced by the parent endpoint INF and test host. Microsoft requires a fresh class ID on transition from global to device-relative registration: https://learn.microsoft.com/windows-hardware/drivers/audio/implementing-audio-processing-objects#requirement-to-update-clsids-when-moving-from-hkcr-to-hkr . Windows 10 uses SoftwareComponent: https://learn.microsoft.com/windows-hardware/drivers/dashboard/deploying-audio-processing-objects .

The installer resolves the active child using its hardware ID and exact PnP parent, resolves the actual device software key (not a hardcoded 0000), verifies local COM and AudioEngine entries, checks the installed DriverStore DLL signature against the lab signer and refuses a global registration of the new class. An invalid registration triggers the existing ASUS restoration procedure. No global registration is created, and no protected-audio policy is modified. After installation, restart Windows manually to allow endpoint rediscovery. Run:

    .\XonarDgxInstaller.exe apo-status
    .\diagnostics\DgxLive.exe --list
    .\diagnostics\trace_apo.ps1 -EndpointIndex INDEX

The first command verifies registry state only; the native trace must show successful LockForProcess and nonzero processed blocks within audiodg, and all eight channels must be audible. No temporary global keys for the new class. For migration only, while the previous experimental DGX driver and its lab certificate are still active, the new installer provides the administrator command below. It deletes only the two old global CLSID trees if they exactly match the old component-local registration and the active DLL has a valid lab signature. If ownership cannot be established, it refuses rather than deleting unknown registry data.

    .\XonarDgxInstaller.exe cleanup-legacy-apo

Then use the previous package's verified uninstall script to restore ASUS and remove its certificate before installing the new package. Do not copy them to the new class. A fresh CLSID is a testable mitigation, not proof of the root cause or Microsoft PETrust signing.

## Pending PnP operations
The installer treats PnPUtil exit codes 3010 and 1641 as a pending reboot, not a rejected package. It does not initiate a competing rollback after a pending install. Reboot manually, then check status and apo-status before using the experimental audio path. For pending removal, reboot and rerun the same package's uninstall_lab.ps1; certificate trust and boot policy are retained until ASUS binding and package removal are verified. No automatic reboot. This behavior applies to builds containing the correction, not the earlier v0.1.12 archive.
