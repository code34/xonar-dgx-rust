# Premier essai matériel — Windows 10 22H2 x64

Ce package est signé pour le développement, avec un certificat éphémère,
pas par Microsoft. Ne pas l'utiliser sur le Windows quotidien. Le pilote
n'a jamais été chargé sur une DGX physique. Aucun mécanisme ne garantit
l'absence de BSOD.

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
