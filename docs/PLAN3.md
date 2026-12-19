# MiniVilleAuto — plan de la phase 3 (P51 à P80)

Révision : 19/12/2026. Plans précédents : `PLAN.md` (phase 1) et `PLAN2.md` (phase 2). But de la phase : faire mieux que GTA-Times-Square.

## 0. Contexte

L'humain a montré un reel Instagram (@patsunrick, 95 s) et son dépôt `pattssun/GTA-Times-Square` (three.js, MIT pour le code). On y voit un GTA-like en navigateur, piloté par une **manette sur téléphone** : inclinaison pour braquer, boutons qui changent selon le mode, retour vibrant, vie/étoiles/vitesse sur le téléphone. Le **rendu** est très étalonné : coucher de soleil rose-orangé, bloom, route mouillée qui reflète, néons, **voitures détaillées**, ralenti et désaturation à la mort. But : lister ce qui manque à notre jeu et planifier une phase 3 qui fasse mieux.

Sources analysées :
- la vidéo entière (planches de 48 images) ;
- le code du dépôt : manette `phone/`, rendu `src/render/`, générateur de voitures `src/vehicles/`, personnages, FX, HUD, gameplay, audio ;
- nos modules `crates/game/src/*`, `crates/mapgen/src/*` et `tools/phone_pad.py`.

**Choix de l'humain (19/12/2026)** :
- Réseau local autorisé pour la manette.
- Limites graphiques levées : bloom, SSAO, plusieurs ombres sont permis, même sous 45 fps sur l'Iris Xe.
- Environ 25 prompts. Le plan en compte 30, à cause des voitures, des armes et du profil de ville.
- **La carte changera plus tard de ville.** La ville n'est pas choisie, ni son pays. La phase 3 doit rendre ce changement facile, sans le faire.
- **Voitures et armes réalistes générées par le code**, comme le dépôt. Pas de modèles téléchargés. La règle « assets CC0 uniquement » de CLAUDE.md §9 ne change pas.

## Préparer le changement de ville

**Ce qui est propre à Libourne aujourd'hui** (relevé dans le code) :

| Où | Quoi |
|---|---|
| `tools/fetch_data.sh` | Zone de récupération W, E, S et N |
| `crates/mapgen/src/main.rs` | `PLAY_BBOX`, `DATA_BBOX`, `GARAGE_LATLON`, `HOSPITAL_LATLON` |
| `crates/mapgen/src/projection.rs` | `ORIGIN_LON` et `ORIGIN_LAT` |
| `crates/mapgen/src/osm.rs` | `SPAWN_SQUARE` (place Abel-Surchamp) |
| Une quinzaine de fichiers du jeu et de mapgen, tests compris | Le chemin `assets/map/libourne.json` |
| `crates/game/src/hud/bench.rs` | Les 15 endroits du banc |
| `crates/game/src/mission/jobs.rs` | Le circuit de course autour de la bastide |
| `assets/missions/*.json` | Les 6 missions et leurs coordonnées |
| `interior/props.rs`, `session/estate.rs` | Les planques, dont « loft_bastide » |
| `tools/package.sh` | Le texte de l'archive |
| Sources de données | BD TOPO (IGN), France seulement |

**Règle pour tous les prompts P51 à P80** :
- Aucune valeur propre à une ville dans le code Rust : ni coordonnée, ni nom de lieu, ni style local.
- Tout ce qui dépend de la ville va dans le profil de ville (P55). Sinon, on le déduit des tags OSM : `amenity=pharmacy`, `cafe`, `restaurant`, `place=neighbourhood`…
- La vérification de chaque prompt cherche les chaînes de caractères, pas les commentaires :
  `grep -rniE '"[^"]*(libourne|abel.surchamp|bastide|dordogne)[^"]*"' crates/game/src crates/mapgen/src`
  - De P51 à P54 : le nombre de lignes trouvées (`| wc -l`) ne dépasse pas 57, le compte du 19/12/2026.
  - À partir de P55 : il ne trouve que la constante `DEFAULT_CITY`.
- Le motif dit `abel.surchamp` et pas `abel` seul : sinon il attrape `label`.
- Les 57 lignes du 19/12/2026 sont dans 21 fichiers. P55 les traite toutes :
  - le chemin `map/libourne.json`, dans le code et dans les tests ;
  - les endroits du banc (`hud/bench.rs`) ;
  - la planque `loft_bastide` (`interior/props.rs`, tests de `session/estate.rs`) ;
  - les enseignes inventées `BANQUE BASTIDE`, `CAISSE DORDOGNE` et `ARMURERIE DE LA BASTIDE` (`map/shops.rs`, `mission/bank.rs`, `interior/mod.rs`, `interior/shop.rs`, `interior/venues.rs`) ;
  - `SPAWN_SQUARE` et ses tests (mapgen `osm.rs` et `main.rs`).
- Le grep ne voit pas tout : « Cours Tourny » ou « Quais » dans le banc, les coordonnées en dur. La règle s'applique quand même.

**Source des hauteurs hors de France** : non codée en phase 3, puisque la ville n'est pas choisie. Le profil a un champ `buildings_source` (`"bdtopo"` aujourd'hui). Si la ville est hors de France, le prompt de changement de ville ajoutera la source OSM (`height`, `building:levels`).

## Se servir du code du dépôt (accord de l'humain, 19/12/2026)

- Le code du dépôt est sous licence MIT (« Copyright (c) 2026 Patrick Sun »). On peut porter en Rust ses algorithmes et ses fiches de proportions pour les voitures et les armes.
- Il faut copier sa notice MIT dans `assets/CREDITS.md`, et citer le fichier d'origine en commentaire de doc du module porté.
- Version de référence : commit `46247fd70c84b1059c1e2bbf3e3291f36e0c8fdb` (30/11/2026).
- Les prompts qui s'en servent commencent par un clone en lecture seule, hors du dépôt :
  `[ -d /tmp/gta-ts ] || git clone https://github.com/pattssun/GTA-Times-Square /tmp/gta-ts; git -C /tmp/gta-ts checkout 46247fd`
- Ce qui ne passe pas :
  - leurs noms de marques et de modèles (Orsini, Furia…) : on affiche les nôtres (P31) ;
  - leurs assets (textures, `.glb`, art du titre) : la licence MIT ne les couvre pas.

## Voitures générées par le code : comment fait le dépôt

Le dépôt n'a aucun modèle 3D de voiture : `meshy.js` dit « This edition ships none ». Tout est calculé, en environ 2 200 lignes (`src/vehicles/body.js`, `details.js`, `materials.js`, `specs.js`). On le porte en Rust, en s'appuyant sur ce code.

1. **Fiche de proportions** (`specs.js`) : environ 35 nombres en mètres par type.
   - longueur, largeur, hauteur ;
   - empattement, porte-à-faux, rayon de roue ;
   - hauteur du capot, pied et haut du pare-brise, sommet et fin du toit, base de la lunette ;
   - bombés du capot, du toit et du coffre ;
   - rentrée des vitres, arrondis du nez et de l'arrière.
   Taxi et police reprennent la fiche de la berline avec quelques changements.
2. **Courbes de profil** : la ligne de caisse, le toit, la demi-largeur et le bas de caisse sont des fonctions de la position le long de la voiture. Le capot s'enroule vers le nez.
3. **Demi-coupe à chaque station** : environ 25 points. Elle part du dessous au centre, passe par le bas de caisse, le flanc et l'épaule, monte par les vitres inclinées vers l'intérieur, et finit par le toit en superellipse. L'autre moitié est le reflet de la première.
4. **Stations** :
   - placées aux endroits qui comptent : pied du pare-brise, montant central, bords des portes, et 26 autour de chaque passage de roue ;
   - puis une tous les 8,5, 20 ou 55 cm selon le niveau de détail ;
   - les passages de roue sont découpés par un vrai cercle.
5. **Une seule surface classée en pièces** : peinture, vitre, garniture, zones de feux. Les fenêtres et les montants sortent de la même surface. Les arêtes de plus de 25° environ restent vives.
6. **Détails** (`details.js`) :
   - feux, calandre, plaques, échappements ;
   - lignes de portes, poignées, rétroviseurs, essuie-glaces ;
   - habitacle (tableau de bord, volant, sièges) ;
   - jantes à 5, 6 ou 10 branches avec étriers ;
   - équipement de police et de taxi.
   Les portes avant sont découpées au montant central et montées sur charnières.
7. **Matériaux** : peinture vernie métallisée (chez nous, `clearcoat` de `StandardMaterial`, présent en 0.20), vitre teintée, chrome, caoutchouc, feux émissifs.
8. **Perf** : 3 niveaux de détail. Les voitures garées sont dessinées en lots : modèle détaillé à moins de 20 m, moyen à moins de 66 m, simple à moins de 240 m.

**Ce qu'on gagne** :
- aucun asset ni aucune licence ;
- nos marques inventées (P31) ;
- un habitacle, donc une vraie vue intérieure (P69) ;
- des portes séparées, donc une entrée en voiture mise en scène (P74) ;
- des emplacements de feux connus, pour la nuit (P61).

## Armes générées par le code : comment fait le dépôt

`src/characters/guns.js` (340 lignes) construit ses 8 armes par le code. Ce sont des dessins génériques, sans marque ni marquage.

- **Formes de base :**
  - profil vu de côté, extrudé dans l'épaisseur, avec un chanfrein découpé exactement ;
  - section extrudée le long du canon ;
  - tubes, pièces tournées (« lathe »), rail à crans, bague striée.
- **Un repère commun :** canon vers l'avant. La poignée, la détente et le pontet sont au même endroit sur toutes les armes, donc une seule prise de main droite convient à toutes.
- **Pièces séparées :**
  - le corps fixe ;
  - la glissière ou la culasse, qui recule au tir ;
  - le chargeur, qui sort au rechargement ;
  - les organes de visée avant et arrière, pour aligner l'œil en première personne.
- **Usure :** les faces chanfreinées sont marquées, et leurs arêtes ressortent plus claires.
- **Armes :** couteau (tenu comme un marteau), pistolet, fusil à pompe, fusil d'assaut, fusil de précision à verrou, lance-roquettes, grenade.

On le porte en Rust, en s'appuyant sur `guns.js`.

## Constat : vidéo et dépôt comparés à notre jeu

| Vu dans la vidéo ou le dépôt | Chez nous aujourd'hui | Prompt |
|---|---|---|
| Joystick analogique, sprint en poussant au-delà de l'anneau | Le joystick est tout ou rien (touches WASD via uinput) | P52, P53 |
| Inclinaison du téléphone pour braquer, dessin du volant avec l'horizon | Absent | P53 |
| Disposition par mode : à pied, voiture (pédales gaz et frein, frein à main), menu, titre, mort | 16 boutons fixes | P53 |
| Retour du jeu : vie, étoiles, km/h, arme et munitions, vibration, ping | Absent : le jeu ne parle pas au téléphone | P54 |
| QR code d'appairage, HTTPS, un seul téléphone à la fois (« Reprendre ») | URL avec jeton affichée dans le terminal, HTTP | P52, P54 |
| Manette physique (Xbox) et table de touches unique | Aucun `Gamepad`. Les touches sont lues en direct dans chaque module (E à 18 endroits) | P51 |
| Ville interchangeable (le dépôt a plusieurs niveaux de données) | Libourne écrite en dur à une vingtaine d'endroits | P55 |
| HDR, tonemapping AgX, étalonnage par heure, bloom, vignette, grain, netteté | Brouillard linéaire, pas de HDR ni de bloom | P56 |
| SSAO, ombres en 3 ou 4 cascades, carte d'environnement, rayons de soleil | Une cascade, pas d'ombre en qualité Basse | P57 |
| Voitures détaillées générées par le code : carrosserie lisse, feux, habitacle, portes, peinture vernie | 10 modèles « jouets » du Kenney Car Kit, colorés par une seule texture | P58, P59, P60 |
| Lampadaires en vraies lumières avec halos, feux stop et de recul, warnings, gyrophares qui éclairent la route | Phares de la voiture du joueur, fenêtres et enseignes émissives | P61 |
| Écrans et néons plus brillants que le blanc, pubs qui tournent, lumière colorée sur le trottoir | Enseignes génériques peu lumineuses | P62 |
| Route mouillée qui reflète, flaques, ronds de pluie, gerbes derrière les voitures | Sol assombri et moins rugueux | P63 |
| Usure de la chaussée, plaques d'égout, marquages usés | Absent | P64 |
| Fenêtres avec pièces en profondeur (parallaxe), rideaux, télé qui clignote | Atlas de fenêtres allumées plat | P65 |
| Horizon de ville et lumières lointaines, brouillard aérien | Fin nette à 220 m | P66 |
| Piétons réalistes et variés, foule lointaine en instances | Personnage Kenney « blocky » | P67 |
| Marche, trot et sprint mélangés, pieds posés au sol (IK), inclinaison, recul, sursaut, saut | Clips Kenney, pas de saut | P68 |
| Caméra à ressorts, visée à l'épaule, vue à la première personne (V) | FOV selon la vitesse et secousses seulement | P69 |
| Armes détaillées générées par le code : glissière, chargeur, organes de visée, arêtes usées | 3 armes en cuboïdes collés à l'os `arm-right` | P70 |
| 8 armes, roue des armes avec ralenti, recul, rechargement, lunette, tir à la tête, marqueur d'impact | Ni recul ni rechargement | P71 |
| Particules en un seul appel de dessin, impacts selon la surface, explosion complète, trace de fumée de roquette | Éclair, 3 traceurs, poussière, explosion simple | P72 |
| Modèle de pneus (« bicyclette »), braquage selon la vitesse, aides au pilotage, son de moteur avec rapports | Conduite arcade | P73 |
| Monter en voiture en 2,6 s : marcher à la porte, l'ouvrir, s'asseoir, la fermer. Le conducteur est éjecté | Entrée instantanée. Le crime `CrimeKind::CarJack` existe déjà | P74 |
| HUD : minimap rectangulaire qui tourne, barre de vie dessous, rue et quartier en bas à droite, arme en haut à droite | Minimap P33, rue en bas au centre | P75 |
| Mort : ralenti 0,6 puis 0,2, image désaturée, son étouffé, bandeau | « HORS SERVICE » puis fondu au noir | P76 |
| Écran titre avec travellings, pause floutée avec onglets, écran de chargement | Menus en liste (P23) | P77 |
| Trafic qui se range pour les sirènes, piétons en groupes, parapluies | Trafic et piétons de base (P34, P35) | P78 |
| Réverbération de rue, échos des tirs, musique de poursuite par niveau de recherche | Radio, ambiances, sirènes | P79 |
| Résolution dynamique, shaders compilés au chargement | Qualité fixe | P80 |

**Déjà meilleur chez nous, à ne pas refaire** :
- Une vraie carte générée depuis OSM et la BD TOPO.
- Six missions en arc, avec scènes et sous-titres.
- Braquages de boutique et de banque.
- Trois activités avec records, et le téléphone en jeu.
- Magasins, intérieurs, propriétés et garage, et la sauvegarde.
- La radio.
- Les traces de pneus et la fumée de dérapage : le dépôt n'en a pas.
- Les barrages, l'hélicoptère et l'élite.
- Les voyous qui ripostent : leurs piétons ne font que fuir.

**À ne pas copier** :
- Les mots « WASTED » et « BUSTED », le logo GTA, l'art du titre, les textures Port Authority et le style de police des noms de quartier : ils sont sous droits.
- Les `.glb` de piétons et la mocap CMU : leur licence n'est pas confirmée CC0, donc la règle de CLAUDE.md §9 s'applique.
- Les noms de marques et de modèles de leurs voitures (Orsini, Furia…).
- Pour tout code MIT porté (`phone.js`, `tilt.js`, `body.js`, `guns.js`…), la notice MIT va dans `assets/CREDITS.md` (voir « Se servir du code du dépôt »).

## Étape 0 (avant P51)

- **Humain** : donner « OK merge » pour la branche `outil-manette-telephone`, puis pour `phase3-plan` (ce plan), dans cet ordre. P52 et P53 réécrivent `tools/phone_pad.py`.
- **Fait avec ce plan (19/12/2026)** :
  - `.gitignore` : `.playwright-mcp/` et `tools/__pycache__/` ;
  - `CLAUDE.md` : §6 nouveaux dossiers (avec le prompt qui les crée), §7 règle « ville », §8 limites levées, §9 code MIT porté, §10 exception réseau de la manette, §11 avancement sur 80 ;
  - `docs/PROMPTS.md` : prompts P51 à P80 ;
  - `docs/PROGRESS.md` : tableau P51 à P80.

## Architecture de la manette (P51 à P54), sans nouvelle dépendance Rust

```
Téléphone (page HTTPS, tools/phone/)
   │ POST /s toutes les 33 ms, et tout de suite à chaque appui : axes, boutons, inclinaison
   ▼
tools/phone_pad.py (Python, bibliothèque standard, ssl + certificat via `openssl`)
   │ UDP 127.0.0.1 : paquet JSON d'entrées           ▲ UDP : état du jeu et vibrations
   ▼                                                  │
Jeu Bevy : src/input/ (std::net::UdpSocket non bloquant, serde_json)
   → table d'actions unique (clavier, souris, manette gilrs, téléphone)
```

- La réponse au POST, aujourd'hui un `204` vide, renvoie le dernier état du jeu et les vibrations en attente. On évite ainsi une WebSocket.
- La voie uinput et la règle udev sudo disparaissent.
- HTTPS est obligatoire, sinon le navigateur bloque `DeviceOrientationEvent`.
- La vibration (`navigator.vibrate`) ne marche que sur Android, pas sur iOS Safari.
- Bevy compile déjà `bevy_gilrs-0.20.1`, donc les manettes physiques ne coûtent aucune dépendance.

## Prompts

Chaque prompt suit le protocole §11 et vérifie dans la source 0.20.1 toute API Bevy nouvelle. Un prompt qui a besoin d'un asset ou d'un crate commence par « ARRÊTE-TOI, l'humain télécharge » ou « demande l'accord ». Chaque prompt respecte la règle « aucune valeur propre à une ville ».

### M9 — Manette de nouvelle génération (P51 à P54)

**P51 — Entrées unifiées.**
- `src/input/` : une table d'actions (id, touches, boutons souris, boutons manette, libellé) et une ressource d'état. Elle donne des axes analogiques : déplacement, regard, braquage, accélérateur, frein.
- Remplacer toutes les lectures directes de `KeyCode` dans les modules (signalé, hors périmètre).
- `VehicleInput` (`core.rs`) est déjà en `f32` (`throttle` et `steer` de -1 à 1). P51 y envoie les vrais axes au lieu de -1, 0 et 1. Le contrat ne change pas.
- Manette gilrs :
  - zone morte radiale 0,16 avec remise à l'échelle ;
  - gâchettes : zone morte 0,06, appui à 0,3 ;
  - stick droit vers le regard à 1000 px/s, Y ×0,68, courbe 1,8.
- Le dernier appareil utilisé choisit les icônes d'aide.
- Régler le conflit sur R : aujourd'hui R débloque (`vehicle/mod.rs` `rescue`, et la télémétrie `unstuck_R`), et P71 veut R pour recharger. La table décide : R recharge quand on est à pied avec une arme, et le déblocage passe sur une autre touche, notée dans la table.
- Une action future (sauter, recharger, roue des armes) s'ajoute plus tard par une ligne dans la table et un bouton sur le téléphone.
- Tests : zone morte, courbe, table sans doublon.

**P52 — Relais téléphone v2** (`tools/phone_pad.py`).
- HTTPS : certificat auto-signé créé par `openssl`, avec les IP du réseau local. Il est refait quand l'IP change.
- Code d'appairage de 8 caractères, gardé entre deux lancements.
- Un seul téléphone à la fois : le plus récent gagne, l'ancien reçoit « remplacé ».
- Relais UDP vers le jeu, sur loopback. Les entrées sont relâchées après 450 ms sans paquet.
- Chaque paquet a un numéro de séquence. Le jeu ignore un paquet plus vieux que le dernier reçu, car deux POST peuvent se croiser.
- La page, aujourd'hui en dur dans `phone_pad.py` (`PAGE`), sort dans `tools/phone/`. P53 refait son design.
- Seuls les fichiers statiques de `tools/phone/` sont servis.
- Les valeurs sont bornées et les noms passent par une liste blanche.
- QR dans le terminal via `qrencode` s'il est installé (commande apt donnée à l'humain), sinon l'URL.
- Suppression de la voie uinput.
- Tests Python mis à jour.

**P53 — Page téléphone v2, le design** (`tools/phone/index.html`, `phone.css`, `phone.js`, `tilt.js`, textes en français).
- Surface toujours en paysage. Elle tourne d'elle-même si le téléphone est verrouillé en portrait.
- Barre du haut : réglages, ping, vie, étoiles, km/h, pause.
- À pied :
  - stick flottant analogique, sprint au-delà de 1,5 fois l'anneau ;
  - zone de regard dont le gain dépend de la vitesse du glissé, ralentie en visée ;
  - boutons Tir (glisser dessus vise aussi), Viser, Monter (allumé si possible), Frapper, Soins ;
  - pastille d'arme : un appui passe à l'arme suivante ;
  - seules les actions qui existent déjà sont présentes : Sauter arrive en P68, Recharger et l'appui long pour la roue en P71.
- En voiture :
  - inclinaison avec zone morte 2,5°, braquage complet à 34, 25 ou 17° ;
  - pas de boussole, donc pas de dérive ; l'angle de repos est réappris doucement ;
  - dessin du volant avec horizon et arc ;
  - glissé en secours ;
  - Gaz à droite ; Frein puis marche arrière, et frein à main, à gauche ; Sortir ; Klaxon.
- Menu : croix, onglets, Valider, Retour. Écrans titre et mort.
- Feuille de réglages gardée dans `localStorage` :
  - vitesse du regard ;
  - braquage Calme, Normal ou Vif ;
  - inclinaison ou glissé ;
  - inversion ;
  - vibration.
- Divers :
  - écran gardé allumé (wake lock), plein écran ;
  - garde contre le geste « retour » de Safari ;
  - aides de la première minute.
- Palette sombre avec un accent ambre, et nos propres icônes.

**P54 — Retour du jeu vers le téléphone, et appairage en jeu.**
- Le jeu envoie un état à chaque changement, au plus toutes les 60 ms et au moins une fois par seconde. Champs :
  - commun : mode (titre, menu, pied, voiture, mort), vie, étoiles ;
  - voiture : km/h, peut sortir ;
  - à pied : arme, munitions, peut monter ;
  - mort : mot affiché.
- Vibrations :
  - choc : 20 + km/h ms, au plus 140, au-dessus de 8 km/h ;
  - mort : [180, 70, 180] ;
  - tir : 12 ms ;
  - plus de 3 dégâts : 35 ms.
- Les mêmes vibrations partent vers la manette physique (`GamepadRumbleRequest`, à vérifier dans la source).
- Ping mesuré toutes les 2 s.
- Messages « Téléphone connecté » et « Téléphone déconnecté ».
- Touche K : panneau d'appairage avec URL et code. Le QR en jeu demande l'accord pour le crate `qrcode` ; sinon, le texte seul.

### M10 — Ville interchangeable et rendu « carte postale » (P55 à P57)

**P55 — Profil de ville.** C'est un refactor : le jeu ne doit pas changer.
- `assets/cities/libourne.json`, lu par serde. Il est sous `assets/` pour partir dans l'archive (`tools/package.sh` copie `assets/`). Il contient :
  - id et nom affiché ;
  - `play_bbox`, `data_bbox`, origine lon/lat ;
  - nom de la place d'apparition, garage et hôpital (lat/lon) ;
  - `buildings_source`, `raw_dir` (`data/raw`, rien n'est déplacé), `missions_dir`, texte d'attribution, pays (`FR`) ;
  - endroits du banc, points du circuit de course ;
  - planques : id et nom affiché, aujourd'hui dans `interior/props.rs`, dont « loft_bastide ». Les tests de `session/estate.rs` prennent un id neutre ;
  - enseignes inventées à saveur locale : `BANQUE BASTIDE`, `CAISSE DORDOGNE`, `ARMURERIE DE LA BASTIDE`. Les tests prennent un nom neutre.
- La ville choisie : `--city=` pour le jeu et pour mapgen, sinon la constante `DEFAULT_CITY = "libourne"`, seul endroit du code qui nomme la ville.
- Champs vides à remplir par les prompts suivants : style des façades (P65), relief de l'horizon (P66), plans de l'écran titre (P77).
- `mapgen --city libourne` lit le profil. `mapgen --city libourne --print-bbox` donne la zone à `tools/fetch_data.sh <ville>`.
- Le jeu charge le profil dans une ressource `City` (petit ajout dans `core.rs`, signalé).
  - Le chemin de la carte vient d'une seule fonction, qui remplace la quinzaine de `"libourne.json"` du code et des tests.
  - Le banc et le circuit de course lisent le profil.
- `docs/CHANGER_DE_VILLE.md` : la liste des étapes pour changer de ville :
  1. Copier le profil.
  2. Récupérer les données.
  3. Lancer mapgen.
  4. Réécrire les missions et les planques.
  5. Choisir la source des hauteurs hors de France.
  6. Mettre à jour l'attribution.
- Tests :
  - le profil est lu, et une zone invalide est refusée ;
  - **`libourne.json` régénéré octet pour octet identique** (`git diff --exit-code assets/map`) ;
  - le grep de la règle « ville » ne trouve que `DEFAULT_CITY`.

**P56 — Chaîne HDR et étalonnage.**
- Caméra HDR, tonemapping AgX.
- `ColorGrading` par heure, avec trois points clés interpolés :

| | Exposition | Saturation | Contraste | Bloom |
|---|---|---|---|---|
| Nuit | 1,06 | 1,16 | 1,10 | 0,32 |
| Coucher | 1,13 | 1,12 | 1,10 | 0,28 |
| Jour | 1,30 | 1,10 | 1,10 | 0,15 |

- Vérifié dans la source 0.20.1 :
  - `Hdr`, `Tonemapping::AgX`, `Bloom`, `ContrastAdaptiveSharpening` et `Vignette` existent ;
  - il n'y a pas de grain ;
  - `ColorGradingSection` n'a que des valeurs simples (saturation, contraste, gamma, gain, lift), sans teinte par zone.
- Donc **une seule passe plein écran à nous**, en WESL (lire l'exemple `post_processing` de la v0.20.1). Elle fait :
  - les ombres teintées bleu et les hautes lumières chaudes ;
  - le grain ;
  - un flou activable, qui servira à la pause en P77.
- Cette passe lit `main_pass_viewport`, pour rester compatible avec la résolution dynamique de P80.
- Nouvelles qualités Haute et Ultra ; Haute devient la qualité par défaut.

**P57 — Lumière et ombres.**
- 3 ou 4 cascades jusqu'à environ 230 m, carte de 4096 en Ultra.
- SSAO : elle exige les prépasses de profondeur et de normales, et Bevy l'ignore si le MSAA est actif (vérifié). On passe donc à `Msaa::Off`, avec TAA ou SMAA. Le TAA a besoin des vecteurs de mouvement : vérifier qu'il ne laisse pas de traînées sur nos matériaux maison.
- Carte d'environnement, à décider au début du prompt :
  - soit `Atmosphere` avec `AtmosphereEnvironmentMapLight` (existent en 0.20). Ce ciel remplace celui de P30 (`sky_at`), qui pilote aujourd'hui la nuit, la pluie et le brouillard ;
  - soit un HDRI Poly Haven CC0 avec `GeneratedEnvironmentMapLight`, qui garde notre ciel.
- La carte d'environnement est aussi ce qui fera briller la peinture vernie des voitures (P60).
- `DistanceFog` atmosphérique, plus chaud vers le soleil (`directional_light_color`).
- Brouillard volumétrique (`VolumetricFog`) et rayons de soleil au coucher, en Ultra.

### M11 — Voitures générées par le code (P58 à P60)

Le générateur est fait de fonctions pures, sans Bevy, dans `src/vehicle/body/`. Elles sortent un `MeshData` par pièce (type existant, `map/geometry.rs`), et sont testées. Les fiches de proportions sont en JSON dans `assets/vehicles/<type>.json`, modifiables sans recompiler. Elles couvrent nos 10 types : citadine, berline, berline sportive, SUV, SUV de luxe, course, taxi, police, camionnette, camion.

On part du code du dépôt : `body.js` (`buildBody`, `creaseNormals`), `details.js` (`buildCar`, `buildWheel`), `specs.js` (fiches berline, citadine, SUV, pick-up), `supercar_v2.js` (formes à arêtes vives), `index.js` (lots et niveaux de détail).
- Leurs fiches servent de point de départ pour les types qu'ils ont.
- La camionnette, le camion et le SUV de luxe sont à créer.

**P58 — Carrosserie.**
- Fiche de proportions (environ 35 nombres) et sa validation : une valeur hors limites est refusée avec un message clair.
- Courbes de profil, demi-coupe d'environ 25 points, stations aux endroits critiques puis tous les 8,5, 20 ou 55 cm, passages de roue découpés par un cercle, reflet de l'autre moitié.
- Chaque quad est classé : peinture, vitre, garniture, zones de feux.
- Normales lisses, arêtes vives au-delà d'environ 25° (utile pour la course et la berline sportive).
- Formes par style :
  - berline, citadine et SUV : une seule surface ;
  - camionnette : toit long et haut ;
  - camion : une cabine sur la même surface, plus une caisse en boîte.
- 3 niveaux de détail.
- Mode `--showroom` : les 10 types côte à côte, sur un plateau qui tourne, pour que l'humain juge à l'œil.
- Tests :
  - la voiture est symétrique ;
  - les dimensions de la fiche sont tenues à 1 cm près ;
  - la roue tient dans son passage avec du jeu ;
  - il n'y a pas de triangle dégénéré ;
  - le nombre de triangles est borné pour chaque niveau.

**P59 — Détails, habitacle, portes et roues.**
- Roues :
  - pneu avec flanc, jante à 5, 6 ou 10 branches, disque et étrier ;
  - rayon tiré de la fiche ;
  - les roues sont des entités `Wheel`, déjà animées par `vehicle/visual.rs`. Aujourd'hui elles viennent des nœuds glTF `wheel-*`.
- Feux posés sur la surface : phares, feux arrière, stop, recul, clignotants. Chacun a son propre emplacement de matériau, pour la nuit (P61).
- Calandre, plaques au format inventé, échappements, poignées, rétroviseurs, essuie-glaces, lignes de portes creusées au niveau détaillé.
- Habitacle : tableau de bord, volant, sièges.
- Portes avant découpées au montant central, en pièces à part avec leur charnière, pour P74.
- Police : rampe de gyrophares et livrée générique « POLICE » (CLAUDE.md §9). Taxi : enseigne de toit.
- Tests :
  - chaque type a ses 4 roues, 2 portes et ses emplacements de feux ;
  - la charnière est sur le bord avant de la porte.

**P60 — Matériaux, niveaux de détail et remplacement des Kenney.**
- Matériaux :
  - peinture vernie (`clearcoat` et `clearcoat_perceptual_roughness`, présents en 0.20), métallisée ou non selon la fiche ;
  - vitre teintée, chrome, caoutchouc, plastique ;
  - feux émissifs éteints par défaut.
- Couleurs au hasard par `vehicle/paint.rs` (`repaint`), adapté aux nouvelles pièces.
- Niveaux de détail avec `VisibilityRange` (existe en 0.20.1) : détaillé à moins de 20 m, moyen à moins de 66 m, simple au-delà.
- Les maillages sont générés une fois par type et par niveau au chargement, puis partagés. Bevy regroupe tout seul en lots les voitures qui ont le même maillage et le même matériau : une palette de couleurs limitée garde peu de lots.
- `vehicle/model.rs` (`CarModel` : chemin glTF, boîte, échelle) est remplacé par les dimensions de la fiche. Les colliders gardent leur taille, mesurée sur la fiche.
- On supprime `assets/models/cars/` et sa ligne dans `assets/CREDITS.md`.
- Mesure au banc avec le trafic plein. Les triangles visibles sont notés.

### M12 — La nuit, la ville et ses détails (P61 à P66)

**P61 — La nuit en vraie lumière.**
- Réserve de 24 lumières ponctuelles et 32 spots, réattribués à chaque image aux plus proches, avec un fondu pour qu'aucune n'apparaisse d'un coup.
- Lampadaires au sodium `0xffb469`. Halos en quads instanciés : cœur, halo, voile qui grandit dans le brouillard.
- Sur toutes les voitures, par les emplacements de feux de P59 : phares, feux stop, de recul, warnings, clignotants du trafic.
- Gyrophares qui éclairent la route en couleur. Faisceaux visibles sous la pluie.

**P62 — Enseignes, néons et écrans.**
- Émissifs plus forts que le blanc, pour que le bloom les prenne.
- Néons choisis par tag OSM et par pays du profil : croix de pharmacie verte animée en `FR`, néons de bars, marquise de cinéma.
- Panneaux d'affichage et abribus avec des pubs inventées qui tournent toutes les 4 à 9 s (décalage d'UV, aucun redessin).
- Lumière colorée sur la chaussée et taches de lumière des vitrines sur le trottoir.
- Toutes les marques sont inventées.

**P63 — Route mouillée et pluie v2.**
- Flaques : un masque de bruit dans un `ExtendedMaterial` pour la route, que le CPU peut aussi interroger.
- Reflets :
  - de base, des traînées verticales étirées sous chaque source lumineuse ;
  - en Ultra, SSR seulement si le passage au rendu différé marche. La source 0.20.1 dit que la SSR n'existe qu'en différé (`#[require(DepthPrepass, DeferredPrepass)]`). Il faut aussi que le matériau de route passe en différé. Sinon, on n'a que les traînées.
- Peinture des voitures mouillée : vernis plus brillant, et saleté qui ressort.
- Ronds de pluie, gerbes derrière les voitures au-delà de 40 km/h.
- La pluie arrive en 6 s, le sol mouille en 25 s et sèche en 60 s. Adhérence ×0,85 sur sol mouillé.

**P64 — Détails de rue.**
- Décalques (`ForwardDecal`, à vérifier en 0.20) : fissures, rustines, taches d'huile, plaques d'égout et grilles. Textures ambientCG CC0.
- Marquages usés dans le shader.
- Sacs-poubelles, affiches.
- Terrasses de cafés et restaurants, à partir des tags OSM.

**P65 — Façades v3.**
- Fenêtres à pièce en profondeur (« interior mapping ») : plafonnier, rideaux, télé qui clignote la nuit.
- Volets, balcons en fer forgé, vitrines en creux : ce sont des options du champ `facade_style` du profil, réglées pour Libourne.

**P66 — Horizon et lointain.**
- Aujourd'hui, `data_bbox` ne dépasse `play_bbox` que d'environ 150 m. C'est trop peu pour un horizon à 600 m.
- Le profil reçoit une zone `horizon_bbox`, environ 1 km plus large que `data_bbox`. `tools/fetch_data.sh --horizon` ne récupère que l'anneau extérieur, dans des fichiers à part (`data/raw/horizon_*.json`). Le script écrit dans `data/raw/` ; ce n'est pas une modification à la main.
- Les fichiers bruts de la zone de jeu ne bougent pas. Tout récupérer de nouveau ferait bouger magasins, routes et coordonnées des missions, car OSM a changé depuis le 15/12/2026. Dans la carte régénérée, seul le bloc de l'horizon est nouveau.
- mapgen écrit ces bâtiments lointains en boîtes simplifiées, et le jeu les dessine en instances.
- Relief en silhouette, décrit dans le champ `horizon` du profil (pour Libourne : les coteaux à l'est).
- La nuit, un nuage de points pour les lumières lointaines.
- Cellules LOD avec 24 m d'hystérésis. Le brouillard recule à environ 600 m.

### M13 — Personnages, armes et sensations (P67 à P74)

**P67 — Personnages réalistes CC0.**
- ARRÊTE-TOI : l'humain télécharge des personnages et une bibliothèque d'animations CC0, par exemple Quaternius Universal. Il vérifie la licence sur la page.
- Héros et plus de 10 variantes de piétons. Échelle aléatoire : hauteur ×0,965 à 1,035, largeur ×0,95 à 1,05.
- Chaque pose de `core.rs` (`Pose::*`) et chaque clip Kenney utilisé aujourd'hui doit retrouver un équivalent : joueur, combat (P41 à P43), police, voyous, piétons, scènes des missions. On fait la table de correspondance avant de remplacer quoi que ce soit.
- Coût réduit avec la distance :
  - modèle animé jusqu'à 46 m, puis foule lointaine instanciée ;
  - animation mise à jour toutes les 1, 2 ou 3 images selon la distance ;
  - ombre de contact au-delà de 22 m.

**P68 — Animation procédurale.**
- Marche 1,5, trot 3,4 et sprint 6,4 m/s, mélangés selon la vitesse. Un appui bref sur Shift bascule le trot, le maintenir fait sprinter.
- IK à deux os, écrite par nous : `bevy_animation` 0.20.1 n'a pas d'IK. Le pied posé se replace au-delà de 8,5 cm ou 0,5 rad.
- Inclinaison dans les virages (±0,26), buste qui suit la visée, recul, sursaut selon la direction du coup, chute selon le coup.
- Saut : gravité 24, bond de 0,5 m, purement visuel. Il a une ligne dans la table de P51 et un bouton Sauter sur le téléphone.
- Tests : solveur IK, règle du pas.

**P69 — Caméra et visée v2.**
- Ressorts critiquement amortis.
- FOV de 57° plus jusqu'à 7° en courbe en S. Recul de 0,3 m à l'accélération, rapprochement de 0,5 m au freinage. Recentrage après 1 s sans souris. Vue arrière.
- Épaule : 4,0 m et 0,55 m, FOV 58°. En visée : 2,3 m et 0,9 m, FOV 46°.
- Contournement des murs (±0,8 rad).
- Première personne sur V : à pied, et en voiture depuis le siège conducteur, grâce à l'habitacle de P59.
- La lunette et la visée le long des organes de visée viennent en P71, avec les modèles d'armes de P70.
- Reprendre `fov_for_speed` et `shake_offset` (`player/feel.rs`).

**P70 — Armes générées par le code.**
- On part de `src/characters/guns.js` du dépôt (voir « Se servir du code du dépôt »).
- Formes de base, en fonctions pures sans Bevy dans `src/combat/model/`. Elles sortent un `MeshData` (`map/geometry.rs`) :
  - profil vu de côté extrudé dans l'épaisseur, avec un chanfrein exact ;
  - section extrudée le long du canon ;
  - tubes, pièces tournées, rail à crans, bague striée.
- Repère commun : canon vers l'avant, poignée et détente au même endroit sur toutes les armes. Des points nommés :
  - la prise de la main droite ;
  - le garde-main pour la main gauche, posée par l'IK de P68 ;
  - la bouche du canon, pour l'éclair et les traceurs ;
  - l'œil, pour la visée en première personne.
- Pièces séparées : corps, glissière ou culasse, chargeur, organes de visée avant et arrière.
- Usure : arêtes chanfreinées éclaircies en couleur de sommet. Matériaux : polymère, acier bruni, alu, bois pour le fusil à pompe.
- 8 modèles :
  - couteau ;
  - pistolet, pistolet-mitrailleur, fusil à pompe : ils remplacent les cuboïdes de P42 ;
  - fusil d'assaut ;
  - fusil de précision avec lunette ;
  - lance-roquettes et sa roquette ;
  - grenade.
- Dessins génériques, sans marque ni marquage.
- Les armes s'affichent dans le `--showroom` de P58, sur un râtelier.
- Tests :
  - la poignée est au même point pour toutes ;
  - la bouche est devant ;
  - chaque arme à feu a sa glissière, son chargeur et ses organes de visée ;
  - le nombre de triangles est borné ;
  - il n'y a pas de triangle dégénéré.

**P71 — Arsenal v2.**
- 8 armes :
  - poings, couteau ;
  - pistolet, pistolet-mitrailleur, fusil à pompe (les trois existent) ;
  - fusil d'assaut ;
  - fusil de précision avec lunette ;
  - lance-roquettes : 39 m/s, rayon 8 m ;
  - grenades : 15 m/s, mèche de 2,6 s, rebonds.
- Recul : une montée permanente plus un à-coup qui retombe. Rechargement sur R. Tir à la tête au-dessus de 1,5 m.
- Marqueur d'impact 0,15 s, vignette de dégâts, recul de la cible. Les explosions poussent les voitures et secouent l'écran jusqu'à 45 m.
- Roue des armes avec ralenti à ×0,2, sur Q à pied. Q ne sert aujourd'hui que pour la radio, en voiture (`audio/radio.rs`), donc pas de conflit.
- Sur le téléphone : un bouton Recharger, et l'appui long sur la pastille d'arme pour ouvrir la roue.
- Armurerie et sauvegarde étendues.
- Avec les modèles de P70 :
  - la glissière recule au tir et le chargeur sort au rechargement ;
  - la main gauche tient le garde-main.
- Lunette du fusil de précision : FOV 11°, sensibilité ×0,2.
- En première personne, la visée suit les organes de visée.

**P72 — Particules v2.**
- Une réserve de particules instanciées. Étendre l'approche de `vehicle/visual.rs` et `vehicle/explosion.rs`. Un crate de particules ne passe que par l'accord de l'humain.
- Impacts selon la surface : métal (étincelles), verre (éclats et décalque de fissure), béton, asphalte.
- Éclair de bouche en étoile, traînée et lueur, avec une lumière de 70 ms. Traceurs à 300 m/s.
- Explosion complète : lumière, boule de feu, étincelles, gravats, poussière, fumée, brûlure au sol pendant 90 s.
- Fumée derrière les roquettes, traits de vitesse.

**P73 — Conduite v3.**
- Modèle « bicyclette » : force de pneu `peak·sin(1,4·atan(14α))` et transfert de charge.
- Braquage limité selon la vitesse : verrou complet en 0,17 s au pas, en 0,75 s à 150 km/h.
- Contrôle de traction, aide au lacet au-delà de 5°, frein à main qui laisse 0,4 d'adhérence à l'arrière.
- Le stick braque en |x|^1,5, l'inclinaison arrive analogique.
- Son de moteur : 5 rapports virtuels, coupure de 85 ms au passage, seulement pour les 6 voitures les plus proches.
- On garde l'adhérence ×0,85 sur sol mouillé (P63).
- La police et le trafic conduisent avec le même modèle (`VehicleInput`). Leur conduite (`police/ai.rs`, `traffic/`) est à régler de nouveau, avec un test de poursuite au banc.
- Tests : fonctions pures de pneu et de braquage.

**P74 — Monter en voiture, mis en scène.**
- Marcher jusqu'à la porte, l'ouvrir, s'asseoir, la fermer, en 2,6 à 2,9 s. Un nouvel appui raccourcit.
- La porte tourne sur sa charnière de P59.
- Car-jacking : le conducteur est éjecté et fuit. On réutilise le crime `CrimeKind::CarJack` (au moins 1 étoile, `police/rules.rs`).

### M14 — Interface et mise en scène (P75 à P77)

**P75 — HUD v2.**
- Tailles en unités d'écran (vh).
- Minimap rectangulaire en bas à gauche, barre de vie dessous.
- Arme et munitions en haut à droite. Étoiles blanches qui clignotent en gris quand on n'est pas vu.
- Rue et quartier en bas à droite, 5 s à chaque changement, avec notre propre typographie. Le quartier vient d'OSM (`place=neighbourhood` ou `quarter`), sinon du profil.
- Messages de 1,6 s. Sous-titres : 1,2 s plus 0,34 s par mot, entre 2,2 et 8 s.
- Vignette de dégâts. Icônes selon l'appareil.

**P76 — Mort et arrestation mises en scène.**
- Ralenti à 0,6 puis 0,2, son baissé de 85 %.
- Désaturation par la saturation globale de `ColorGrading`, sans passe en plus.
- Bandeau puis mot : « HORS SERVICE » ou « ARRÊTÉ ». Durées 2, 2, 6 et 2,5 s.
- Réapparition à l'hôpital (existant), ou au commissariat après une arrestation.

**P77 — Titre, pause et chargement.**
- Titre avec travellings lents de 10 à 11 s chacun. Les plans sont dans le champ `title_shots` du profil. Notre propre logo, « Présenté par ».
- Pause sur le jeu flouté (avec le flou de la passe de P56) et assombri, avec les onglets Carte, Réglages et Commandes (générés depuis la table de P51). Fps moyen et 1 % bas.
- Chargement avec barre et étape en cours. Shaders compilés et voitures générées pendant le chargement.

### M15 — Ville plus vivante (P78 et P79)

**P78 — Trafic, piétons et police v2.**
- Trafic :
  - il se range pour les sirènes à moins de 55 m ;
  - les voitures apparaissent et disparaissent hors de vue ;
  - une voiture heurtée passe en warnings ;
  - virages en Bézier (5,5 et 8,5 m) ;
  - au feu orange, arrêt si la distance dépasse v²/7.
- Piétons : groupes de 2 à 4, attente au feu piéton, parapluies sous la pluie, fuite de 10 à 16 s avec au plus 6 cris.
- Police : elle file à 2 étoiles et moins, percute à 3 et plus, tire en anticipant. Les étoiles décroissent après 9 s puis toutes les 6 s quand on n'est pas vu. Comparer d'abord avec `police/rules.rs`.

**P79 — Audio v2.**
- Réverbération de rue. Échos des tirs sur les façades, entre 83 et 470 ms, en copies retardées.
- Musique de poursuite en couches selon les étoiles (stems CC0 : ARRÊTE-TOI).
- Ambiance qui dérive, klaxons toutes les 14 à 38 s, radio de police près des voitures arrêtées.
- Sirènes : effet Doppler entre 0,88 et 1,12.
- Limite de 28 voix.

### M16 — Livraison (P80)

**P80 — Perf, résolution dynamique, playtest n°4, v3.0.0.**
- Résolution dynamique avec `MainPassResolutionOverride`, qui existe en 0.20.1. Contraintes lues dans la source :
  - le composant se pose dans le monde de rendu ;
  - il ne touche pas le post-traitement ;
  - les shaders maison doivent lire `main_pass_viewport`.
- Si ça ne marche pas : rendu vers une texture puis agrandissement.
- On baisse de 0,25 sous 28,5 fps et on remonte au-dessus de 45.
- Banc à toutes les qualités.
- README (manette, QR, sudo `qrencode`, changer de ville), archive avec un texte tiré du profil.
- Protocole de playtest avec le téléphone, sur Android et iPhone.

## Fichiers clés

- La phase 3 touchera :
  - ville : `assets/cities/libourne.json` (nouveau), `crates/mapgen/src/{main,projection,osm}.rs`, `tools/fetch_data.sh`, `interior/props.rs`, `hud/bench.rs`, `mission/jobs.rs` ;
  - voitures : `src/vehicle/body/` (nouveau), `assets/vehicles/*.json` (nouveau), `vehicle/{model,catalog,paint,visual,parked}.rs`, `assets/models/cars/` (supprimé), `assets/CREDITS.md` ;
  - entrées et manette : `crates/game/src/core.rs`, `src/input/` (nouveau), `tools/phone_pad.py`, `tools/phone/` (nouveau) ;
  - rendu : `src/map/quality.rs`, `src/world/` ;
  - personnages et sensations : `src/player/`, `src/combat/`, `src/combat/model/` (nouveau, armes générées) ;
  - interface : `src/hud/`.
- À réutiliser :
  - `map/geometry.rs` (`MeshData`) pour les pièces de voiture ;
  - `vehicle/visual.rs` (`Wheel`, `animate_wheels`, traces, fumée) ;
  - `vehicle/paint.rs` (`repaint`) ;
  - `vehicle/catalog.rs` (`Spec`, `Brand`) ;
  - `player/feel.rs` (`fov_for_speed`, `shake_offset`) ;
  - `world/sky.rs` (`sky_at`, qui pilote nuit et pluie) ;
  - `map/quality.rs` (`apply_quality`) ;
  - `combat/rules.rs` (`WEAPONS`) ;
  - `hud/minimap/` ;
  - `osm::find_spawn` et `osm::nearest` (mapgen) ;
  - `tools/phone_pad.py` (`stick_keys`, `parse_snapshot`, garde de 300 ms).

## Vérification

- Chaque prompt :
  - `cargo fmt --all`, clippy `-D warnings`, `cargo test --workspace` ;
  - `cargo run -p game --release -- --bench --no-vsync` en Moyenne et en Haute (Haute à partir de P56), les fps sont notés ;
  - captures avant et après aux mêmes endroits du banc, à midi, au coucher, la nuit et sous la pluie (`--hour=`, `--rain`) ;
  - le grep de la règle « ville » : au plus 57 lignes jusqu'à P54, puis `DEFAULT_CITY` seul à partir de P55.
- P55 en plus : la carte régénérée est identique octet pour octet ; le jeu se lance et le banc donne les mêmes fps.
- P58 à P60 en plus :
  - `cargo run -p game --features dev -- --showroom` : les 10 types sont jugés à l'œil par l'humain, de jour et de nuit ;
  - en jeu, les roues tournent et braquent, la couleur change d'une voiture à l'autre, et les portes s'ouvrent au showroom ;
  - le banc avec le trafic plein est noté avant et après le remplacement des Kenney.
- P70 en plus : le `--showroom` montre les 8 armes. La glissière et le chargeur bougent en P71.
- P58 à P60 et P70 : la notice MIT du dépôt est dans `assets/CREDITS.md`, et chaque module porté cite son fichier d'origine.
- Manette :
  - `python3 -m unittest tools/test_phone_pad.py` ;
  - essai réel sur un Android (vibration) et un iPhone (inclinaison après autorisation) ;
  - latence affichée sous 30 ms sur le Wi-Fi ;
  - téléphone coupé : tout est relâché en moins de 0,5 s.
