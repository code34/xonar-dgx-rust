# DSP musical Xonar DGX : liste de réalisation

Objectif : restitution musicale au casque analogique. Le 7.1 natif et
l'expansion stéréo → 7.1 doivent rester disponibles, mais aucun profil ne
les impose. Correction du casque, HRTF et profil de restitution sont
indépendants. Le mode Direct garde un vrai trajet de référence.
« Banc » désigne un test logiciel et non un essai sur la DGX.

## Priorité 1 : apport perceptuel très élevé

| Sujet | État vérifié et suite |
| --- | --- |
| Binaural personnalisé | D1/D2/H3/H4 déjà sélectionnables à chaud. Écoute guidée hors ligne à niveau égal préparée, bouton Windows à valider ; choix manuel inchangé. Les profils mesurés sur d'autres têtes ne sont pas une mesure de l'utilisateur. |
| Reconstruction stéréo → 7.1 | L/R restent intacts dans l'expandeur, canal LFE de synthèse désactivé. Ajouts filtrés à 95 Hz pour le centre et 155 Hz pour les côtés/arrière, testés au banc. L’expansion ne s’active que sur une entrée négociée stéréo (0x3), jamais sur une entrée 7.1 (0x63F), même si les canaux arrière restent muets. Validé au banc sur 1,3 s avant et après une impulsion arrière. Reste à confirmer la négociation du SFX avec un lecteur Windows sur endpoint 7.1. |
| Externalisation | Pièces linéaires discrètes déjà présentes. Prototype pré-HRTF testé hors APO : deux arrivées directionnelles, voie centrale symétrique et atténuée, LFE intact. Raccorder sans doubler les premières réflexions de la pièce actuelle ; valider avec les quatre HRTF mesurées puis en écoute à niveau égal. |
| Correction acoustique du casque | Moteur distinct gauche/droite, marge commune. Un preset prudent Cloud Alpha filaire pour les deux oreilles, intensité enregistrée ; le chargement se fait à la création de la chaîne. Le contrat C++ → Rust est vérifié sous Linux. Il reste à exécuter le test Windows et à vérifier une vraie session ; prévoir des courbes de casque importables et un mode générique manuel. |
| Profils complets de restitution | Reference Studio / High-End Hi-Fi / Analog Luxury : EQ et précision de la pièce. Le profil actif est reconnu à la réouverture si les deux réglages correspondent ; le bouton Appliquer le DSP ne commande pas le matériel. L’ampli, le micro, les canaux, le choix de pièce et le 7.1 restent indépendants. Parcours confirmé avec registre simulé ; WinForms reste à valider. |

## Priorité 2 : apport élevé

- **Loudness psychoacoustique adaptatif.** Compensation bornée selon le niveau
  d'écoute estimé, pas selon le volume numérique de chaque morceau. Prévoir
  référence calibrable, transitions douces, contournement complet et mesure de
  la marge avant écrêtage. Sans calibration, ne pas afficher de niveau SPL.
- **Optimisation dynamique des graves.** Limiter les corrections des crêtes
  dans le sous-grave sans aplatir l'attaque du kick. Vérifier distorsion, impact
  et stabilité sur grave continu et transitoires, avec et sans correction casque.
- **Salles audiophiles.** Faire évoluer les pièces existantes avec les réflexions
  précoces directionnelles, puis comparer à niveau égal. Séparer profondeur et
  queue de pièce ; ne pas appeler « mesurées » les réponses synthétiques.

## Priorité 3 : sur preuve d'un bénéfice

- **Temps et phase :** égaliser les délais seulement sur mesures fiables ; ne
  pas corriger linéairement ce qui allonge la latence sans amélioration audible.
- **Transitoires :** traitement borné et facultatif ; comparer l'attaque et le
  pompage, pas seulement la crête.
- **Restauration spectrale :** facultative, signaler qu'elle estime du contenu
  manquant et ne recrée pas l'original.
- **Harmoniques :** coloration volontaire, indépendante du mode de référence,
  désactivée par défaut.
- **Suréchantillonnage :** à envisager pour des étapes non linéaires, pas de 96 kHz
  imposé. L'APO actuel accepte 48 kHz ; seuil de latence et budget CPU avant
  extension des formats.

## Livraison

1. Banc : pas de changement dans le trajet Direct établi, 8 canaux audibles
   et identifiables, aucune synthèse de LFE, niveaux comparables à l'écoute,
   pas d'allocations dans le rappel temps réel.
2. Windows : compiler DLL et panneaux natifs, exécuter le smoke test et
   vérifier qu'un réglage sauvegardé agit réellement sur le flux.
3. DGX physique : vérifier stéréo, 7.1 natif et expansion séparément, sans
   coupure ni régression. L'Exciter et sa mesure sur la prise restent un
   chantier distinct, non validé par le DSP.

### Vérification du format en lecture partagée Windows

Le composant est enregistré comme SFX, donc avant le mélange des flux selon
[Microsoft](https://learn.microsoft.com/en-us/windows-hardware/drivers/audio/audio-processing-object-architecture).
L'APO accepte séparément les formats entrée/sortie : la configuration de la
sortie à 7.1 ne suffit pas à déclarer la source multicanale. Sur le même
endpoint 7.1, exécuter `tools/trace_apo.ps1` deux fois dans des répertoires
distincts : avec `-StereoOn71` pour demander 2/0x3, puis sans ce commutateur
pour demander 8/0x63F. Les événements `Lock input format` et
`Lock output format` donnent les formats réellement négociés. Vérifier
aussi le vumètre avant HRTF, puis lire un contenu stéréo depuis le navigateur
et depuis VLC séparément. Si une application présente déjà huit canaux, on
les respecte : aucun indice dans la description de ce flux ne permet de
distinguer stéréo remplie de zéros d'un mix 7.1 voulu. Le test COM natif teste
la négociation, pas le comportement de ces applications.

### Banc d'externalisation

Le prototype `early_reflections.rs` ajoute des arrivées à 6,5 et 13,5 ms
sans retarder le son direct, et ne modifie pas le LFE. Une impulsion et une
HRTF synthétique donnent une énergie réfléchie de 0,259 % de l'énergie
directe (−25,9 dB) ; les deux oreilles sont différentes dans ce témoin
directionnel, et identiques dans un témoin ramené à la même énergie. Ce
n'est ni une mesure HRTF individuelle ni une preuve d'externalisation
perçue. L'importance des différences interaurales motive le témoin
[Leclère et al., JASA 2019](https://pubmed.ncbi.nlm.nih.gov/31671981/).
Prochaine étape : mesurer les résultats avec D1/D2/H3/H4 et comparer
à la pièce existante en gardant le même niveau. Ne pas additionner sans
contrôle deux jeux d'arrivées précoces.

### Profils mesurés : comparaison hors pilote

`cargo run -p dgx-dsp --release --example early_reflections_ab -- RÉPERTOIRE`
utilise les huit profils bruts exportés par `tools/import_hrtf.py`, nommés
`D1-51.raw` à `H4-71.raw`. Source : [SADIE II](https://www.york.ac.uk/sadie-project/database.html).
Le SHA des SOFA D1/D2 correspond aux empreintes verrouillées du workflow ;
celui de H3/H4 est relevé au téléchargement, sans référence indépendante.

Sur 40 impulsions (D1/D2/H3/H4 × 5.1/7.1 × 5 directions), les 312 premiers
échantillons sont identiques au son direct. Avant égalisation de l'énergie
réfléchie, le nouveau prototype est 13,6 à 21,7 dB sous la grande pièce
actuelle sur les premières 30 ms. À énergie réfléchie égale, le canal central
crée moins de différence interaurale que la grande pièce, sur 8 cas sur 8.
Pour les 32 autres cas, les plages se recouvrent. Le témoin double mono
est à zéro partout. Ce résultat ne dit pas quel rendu sera préféré : il
justifie de comparer aussi des variantes directionnelles à énergie réglée,
sans augmenter d'un bloc toutes les réflexions ni perdre le centre. Les
profils mesurés sont des HRTF, pas des salles mesurées.

### Raccord d'essai et pièce hybride

L'ABI Rust propose maintenant `dgx_apo_prepare_directional_room_v1`,
à appeler avant l'activation du flux, pour les essais. Sans cet appel,
la pièce existante reste inchangée. Avec lui, une pièce active remplace
ses arrivées post-HRTF antérieures à 16 ms par les arrivées directionnelles
et réintroduit progressivement les taps d'origine entre 16 et 30 ms.
Pas d'allocation dans le rappel. Pas de changement du routage 5.1/7.1.
Le chemin Direct revient aux échantillons secs exacts une fois établi ;
un test avec HRTF mesurée a détecté et corrigé un arrondi d'un ULP
dans l'ancienne interpolation à 100 % sec.

Sur les 40 mêmes cas, la version hybride à gain directionnel 1× a
7,3 à 8,6 dB d'énergie précoce en moins que la grande pièce d'origine,
et la 2×, 5,0 à 7,7 dB de moins. Après 30 ms, l'énergie varie d'au
plus 0,21 dB à ces deux réglages. Ces variantes ne sont pas déclarées
meilleures à l'écoute. Dans le code du panneau Windows, Casque → Profondeur de la pièce propose
la pièce d’origine (par défaut), une version directionnelle discrète (1×)
et une version renforcée (2×). Sauvegarder puis rouvrir le flux. Le réglage
est indépendant du 7.1 et ne change rien en mode Direct ou Sans pièce.
Le contrat PowerShell et le raccord C++ → Rust passent sur le banc Linux ;
l’APO Windows et le panneau WinForms restent à exécuter sur Windows.
Prochaine vérification : signaux musicaux communs et niveaux égalisés.

### Écoute anatomique à l'aveugle

Le banc `tools/make_hrtf_test.py` produit un fichier HTML hors ligne de
28 essais (quatre profils × sept directions, hors LFE). Il utilise le
même rendu Rust et les 7.1 SADIE II importées. Niveau RMS stéréo commun,
réglé avec un seul gain par clip pour préserver les écarts entre les
oreilles. Le test masque le profil et l'ordre, autorise la réécoute et
affiche les réponses exactes et les inversions avant/arrière. Il
n'applique aucun réglage et ne prétend pas mesurer une HRTF individuelle.

Le bouton Scène → Test à l’aveugle ouvre le fichier local
`diagnostics/DgxHrtfTest.html` dans le paquet prévu par le workflow. Aucun
serveur ni accès réseau pendant le test. Désactiver les effets du pilote
pendant l’écoute, puis sélectionner manuellement le profil choisi.
Le générateur et les 28 WAV ont été vérifiés ; les contrôles ont été
simulés sous Node. Lecture sur casque et ouverture depuis WinForms
restent à vérifier.

### Comparaison musicale à niveau égal

L'exemple `audition_music` de `dgx-apo-ffi` rend du PCM stéréo avec les
mêmes appels que l'APO, en blocs de 96. `tools/make_music_ab.py` crée
deux boucles originales (sub glissé + accents larges ; basse filtrée +
caisse claire sèche) et les rend avec trois variantes : grande pièce
d'origine, directionnelle discrète et renforcée. Même mix source, même
D1, même expansion stéréo, seuls les réglages de pièce changent.
Les lettres diffèrent entre les deux boucles. Le niveau RMS stéréo est
aligné à ±0,01 dB entre variantes d'une même boucle, sans correction par
oreille, avec crêtes sous −10,4 dBFS et aucune réduction du limiteur.
Comparer la profondeur, le centre et l'attaque du kick au casque.
Les mesures de rapport latéral ne sont pas un score de préférence.
