# MiniVilleAuto — plan de la phase 2 (P26 à P50)

Révision : 17/12/2026. Le plan de la phase 1 reste dans `PLAN.md` (historique).

## 0. Contexte

La v1.0.0 est livrée (25/25 prompts). Tout marche, mais le jeu est pauvre :
- Une nuit de 12 min, puis le score repart à zéro.
- La ville est vide : ni trafic, ni piétons.
- 3 modèles de voitures, et une seule activité : voler puis livrer.
- Pas de minimap, d'argent durable, de sauvegarde, d'intérieurs, de combat ni de jour/nuit.
- Le rendu est sobre : routes en rubans gris, sol beige, aucun marquage, trottoir, arbre ni mobilier.

Le but est un jeu plus plaisant et plus proche de GTA, sur la même carte de Libourne.

**Choix de l'humain (17/12/2026)** :
- Monde libre seul, avec sauvegarde. La session de 12 min disparaît.
- Armes et corps à corps.
- Le graphisme en premier.
- Environ 25 prompts, soit 100 h (P26 à P50).

**Ce que l'exploration a trouvé** :
- `data/raw/osm_000.json` vient de l'API `map.json` et contient déjà : 297 magasins, 13 banques, 6 distributeurs, 44 restaurants, 357 arbres, 15 alignements d'arbres, 358 passages piétons, 14 feux, 40 arrêts de bus, 259 bancs, 199 trottoirs ou chemins (`footway`) et 25 espaces verts. `crates/mapgen/src/osm.rs` jette tout cela aujourd'hui (il ne garde que les `highway` carrossables et 5 types de repères). Il n'y a rien à retélécharger.
- Les `.glb` Kenney ont leurs roues en nœuds séparés (`wheel-front-left`…). Faire tourner et braquer les roues coûte donc peu.
- `character.glb` contient déjà les clips `attack-melee-*`, `attack-kick-*`, `holding-right-shoot`, `holding-both-shoot`, `die`, `interact-*`, `pick-up` et `drive`. Le combat n'a pas besoin de nouvelles animations.
- Il n'y a pas d'hôpital dans la zone OSM (seulement 2 `doctors` et 1 `fuel`). Le point de réapparition sera choisi à la main, comme le garage de recel.
- Le contrat `VehicleInput` est déjà partagé par le joueur et l'IA. La conduite de l'IA (`police/ai.rs`) et l'A* sur `RoadGraph` (qui connaît `oneway`) sont réutilisables pour le trafic.

## Contraintes posées d'emblée

- **Marques de voitures inventées.** On ne prend aucune vraie marque, aucun logo, aucun nom de modèle (droit des marques), comme pour la police. On ne reprend pas non plus les marques, lieux ou personnages fictifs de GTA. Chaque nom est à nous. Une voiture se reconnaît « de luxe » à sa silhouette, à sa peinture, à son prix et à ses performances.
- **Magasins et banques réels** : on garde leur position et leur catégorie OSM, mais pas leur nom. Les enseignes sont génériques (« BOULANGERIE », « PHARMACIE ») ou inventées (« Banque de la Bastide »). Pas question de braquer une vraie enseigne nommée.
- **Le réalisme visuel reste borné** par les assets CC0 low-poly et par l'Iris Xe (CLAUDE.md §8 : 45 fps, moins de 500 draw calls, une seule ombre, ni SSAO ni bloom). On vise une ville lisible et vivante, pas la fidélité de GTA 6.
- **Assets** : chaque prompt qui en a besoin commence par « ARRÊTE-TOI, l'humain télécharge » (même format que P19, P20 et P22). CC0 seulement, listés dans `assets/CREDITS.md`.
- **Aucune nouvelle dépendance prévue** : serde_json, petgraph, avian et Bevy suffisent. Une dépendance devenue nécessaire passe par l'accord de l'humain.
- **Contrôle de perf à chaque prompt** : `cargo run -p game --release -- --bench --no-vsync` (mêmes options qu'en P24 et P25 : avec la vsync, le plafond à 60 fps masque les régressions) donne au moins 45 fps de moyenne et jamais moins de 30.
- **Le contrat `core.rs` change de règle.** `core.rs` et PLAN §6 disent qu'il « n'évolue que par ajouts ». P37 retire `AppState::SessionEnd` et le chrono. C'est un changement de règle, validé par l'humain le 17/12/2026 avec ce plan.

## Ce qui manque par rapport à GTA (et ce que le plan en fait)

| Domaine | Aujourd'hui | Dans GTA | Plan |
|---|---|---|---|
| Routes | rubans gris, disques aux sommets | marquages, trottoirs, feux, passages piétons | P27, P28 |
| Ville | blocs extrudés, façade en atlas | arbres, mobilier, vitrines, enseignes, éclairage | P28, P29 |
| Ambiance | crépuscule figé, brouillard | jour/nuit, météo, ciel | P30 |
| Véhicules | 3 civils et 1 police, même conduite | des dizaines de modèles, classes, luxe, couleurs | P31 |
| Conduite | boîte arcade, roues figées | roues, roulis, dérapage, dégâts, fumée | P32 |
| Orientation | distance du garage en texte | minimap, carte, GPS, icônes | P33 |
| Vie | aucune | trafic, piétons, réactions | P34, P35 |
| Son | moteur, sirène, choc, alarme | radio, ambiance, klaxons, armes | P36 |
| Structure | session de 12 min | monde libre, argent, sauvegarde | P37 |
| Lieux | aucun intérieur | magasins, maisons, garages, banques | P38 à P40 |
| Combat | aucun | poings, armes, santé, mort, hôpital | P41 à P43 |
| Police | 3 étoiles, voitures | 5 étoiles, barrages, hélicoptère, tirs | P44 |
| Activités | vol puis livraison | braquages, missions, courses, à-côtés | P45 à P49 |
| Hors phase 2 | — | 2 héros, carte géante, nage, avions, bateaux, ragdoll, déformation de carrosserie, réseaux sociaux, multijoueur, doublage | non prévu (coût et budget GPU) |

## Étape 0 (humain, 30 min, avant P26)

Jouer une vraie session de 12 min en `--release` et noter les 3 frustrations principales dans `playtests/<date>/notes.md`. Les CSV de P24 ne contenaient aucune vraie partie. Ces notes serviront aux réglages de P32 (conduite) et P37 (économie).

## Jalons et prompts

Chaque prompt suit le protocole de CLAUDE.md §11. La limite de 400 lignes de diff reste retirée (décision de l'humain, P12), mais on garde des diffs lisibles, rangés en commits par étape. Chaque prompt indique son périmètre et ses critères d'acceptation, et se termine par la vérification de perf.

### M4 — Une ville qui ressemble à une ville (P26 à P32)

- **P26 — mapgen v4 : données urbaines OSM.**
  - Périmètre : `crates/mapgen/`, `assets/map/`, la vérification de version dans `map/mod.rs`.
  - Exporter les éléments suivants :
    - magasins (catégorie seule), banques, distributeurs, restaurants et bars ;
    - arbres et alignements d'arbres, bancs, arrêts de bus ;
    - passages piétons et feux, rattachés au nœud du graphe le plus proche ;
    - `footway`/`pedestrian` (pour les piétons) et espaces verts.
  - `MAP_VERSION` passe de 3 à 4, et la map est régénérée dans le même prompt. Tests sur les filtres de tags, sur le modèle des tests actuels de `osm.rs`.
  - Acceptation : le SVG d'aperçu montre arbres, magasins et feux ; le jeu se charge sans changement visible.
- **P27 — Routes réalistes.**
  - Périmètre : `src/map/` (nouveau `roads.rs`), `assets/textures/`.
  - Asphalte et pavés : textures ambientCG CC0 (l'humain télécharge), UV en mètres comme les façades.
  - Trottoirs : bande surélevée de 0,15 m, visuelle seulement (le terrain reste plat physiquement), avec bordure.
  - Marquages : axe discontinu selon la largeur et la classe, lignes de rive, zébras aux passages OSM, ligne d'arrêt aux feux.
  - Tout est fusionné par chunk (`geometry.rs`, `MeshData`, `chunk_of`).
  - Mesure des draw calls : lire dans la source de Bevy 0.20.1 comment obtenir le compte (diagnostics de rendu), puis l'ajouter à la sortie de `--bench`. Les prompts suivants s'en servent.
  - Acceptation : cours Tourny, place Joffre et quais reconnaissables, moins de 500 draw calls.
- **P28 — Végétation et mobilier.**
  - Périmètre : `src/map/` (nouveau `props.rs`), `assets/models/props/`.
  - Les 357 arbres OSM et leurs alignements, des lampadaires générés tous les 25 m environ, les 14 feux tricolores (cycle rouge/vert exposé dans une ressource, lu par le trafic en P34), les bancs et les abribus.
  - Assets : Kenney City Kit (Roads) et un kit d'arbres CC0 (Kenney Nature Kit ou Quaternius). L'humain télécharge.
  - Un même mesh avec un même matériau est regroupé automatiquement par Bevy : à vérifier dans les draw calls, sinon fusion par chunk.
- **P29 — Vitrines, enseignes, police de caractères.**
  - Périmètre : `src/map/facade.rs`, `src/hud/`, `assets/fonts/`.
  - Le rez-de-chaussée des bâtiments qui portent un magasin OSM reçoit une vitrine et une enseigne. L'enseigne est un pictogramme par catégorie dans l'atlas (croix verte, pain, banque…), plus un texte rastérisé sur CPU dans l'atlas, comme `facade_atlas()`.
  - Les banques ont une façade distincte.
  - Police de caractères CC0 avec accents, téléchargée par l'humain (Kenney Fonts : vérifier d'abord la présence des accents et de « ★ »). Les accents reviennent dans le HUD, et « ★ » remplace les losanges.
- **P30 — Jour/nuit et météo.**
  - Périmètre : nouveau plugin `src/world/` (ou `map/quality.rs`), `core.rs` (ressource `TimeOfDay`).
  - Une journée de 24 min. Le soleil tourne (il reste la seule lumière à ombre). Le ciel, le brouillard et l'ambiante sont interpolés.
  - La nuit, les fenêtres, les vitrines et les lampadaires deviennent émissifs. Les phares de la voiture du joueur sont deux spots sans ombre.
  - Pluie : traits instanciés autour de la caméra, et rugosité du sol baissée pour le reflet mouillé.
  - Acceptation : 45 fps de nuit sous la pluie.
- **P31 — Catalogue de véhicules et marques inventées.**
  - Périmètre : `src/vehicle/`, `core.rs` (`VehicleKind` étendu), `assets/models/cars/`, `CREDITS.md`.
  - ARRÊTE-TOI : l'humain télécharge à nouveau le Car Kit Kenney (le dépôt n'en a que 4 `.glb`), liste ses `.glb` et copie ceux qu'on choisit ensemble. Le but : sportive, SUV de luxe, voiture de course, taxi, camionnette, camion, ambulance. Une moto CC0 s'il en trouve une.
  - 5 à 6 marques fictives avec un nom et une couleur signature. Peintures : copies recolorées de `colormap.png` au démarrage (d'abord vérifier la zone « carrosserie » de l'atlas).
  - `VehicleTuning` devient un composant `Handling` par modèle (une supercar bien plus rapide qu'une camionnette). La valeur de recel dépend de la rareté.
  - Les voitures garées sont tirées selon le quartier : plus de luxe près des quais et de la place.
- **P32 — Sensations de conduite et dégâts.**
  - Périmètre : `src/vehicle/`, `src/player/` (caméra), `src/audio/`.
  - Roues qui tournent et braquent (nœuds `wheel-*`). Roulis et tangage visuels de la scène enfant (la physique reste verrouillée).
  - Traces de pneus et fumée au frein à main. La caméra élargit son champ avec la vitesse et tremble aux chocs. Klaxon.
  - `VehicleHealth` : fumée, puis feu, puis la voiture devient inutilisable (l'explosion viendra en P43).
  - Réglages tirés des notes de l'Étape 0.

### M5 — Une ville vivante (P33 à P36)

- **P33 — Minimap, carte plein écran, GPS.**
  - Périmètre : `src/hud/` (nouveau `minimap.rs`).
  - L'image de la carte (routes, eau, bâtiments) est rastérisée sur CPU au démarrage, comme `facade_atlas()`. Pas de seconde caméra : trop coûteux pour l'Iris Xe.
  - La minimap tourne avec le joueur et affiche les icônes (garage, banques, magasins, commissariat, objectif) et les étoiles.
  - Touche M : carte plein écran, clic pour poser un point de passage. Itinéraire A* sur `RoadGraph`, dessiné sur la minimap.
  - Remplace la distance du garage affichée en texte.
- **P34 — Trafic.**
  - Périmètre : nouveau plugin `src/traffic/`.
  - 25 à 40 voitures civiles dans un anneau autour du joueur, qui apparaissent et disparaissent hors de vue. Elles roulent à droite (décalage d'un quart de largeur), respectent `oneway` et s'arrêtent au rouge (ressource de P28) et derrière la voiture de devant (lancer de rayon avian).
  - Elles conduisent via `VehicleInput` et les fonctions pures de `police/ai.rs`.
  - Car-jacking : E près d'une voiture de trafic arrêtée sort le conducteur et commet un crime.
  - Tests purs : choix de voie, règle d'arrêt.
- **P35 — Piétons.**
  - Périmètre : nouveau plugin `src/npc/`.
  - ARRÊTE-TOI : le dépôt n'a que `texture-a.png`. L'humain récupère d'autres textures ou personnages du pack Blocky Characters (CC0).
  - Environ 40 piétons sur les trottoirs (bords de route décalés) et les `footway`. Ils réutilisent le personnage animé de `player/`, avec plusieurs textures.
  - Ils fuient un véhicule rapide ou un danger. Un piéton renversé est projeté et tombe (crime).
  - Le budget de perf impose une population plafonnée.
- **P36 — Audio vivant et radio.**
  - Périmètre : `src/audio/`, `assets/sounds/`, `assets/music/`.
  - Ambiance de jour et de nuit, klaxons du trafic, pas, pluie.
  - Radio en voiture : 2 ou 3 stations de morceaux CC0 (l'humain télécharge depuis OpenGameArt filtré CC0), changement de station avec une touche.

### M6 — Monde libre, argent, lieux (P37 à P40)

- **P37 — Monde libre et sauvegarde.**
  - Périmètre : `src/session/`, `core.rs`, `src/hud/` (y compris le test de parcours des menus de P23 dans `hud/menu.rs`, qui couvre l'écran de fin et la relance).
  - Retirer le chrono, l'état `SessionEnd` et le meilleur score (le changement de règle de `core.rs` validé avec ce plan). Ajouter :
    - `Money`, persistant ;
    - un fichier de sauvegarde JSON (position, argent, heure, propriétés, véhicules du garage), sur le modèle de `hud/settings.rs` (`parse`/`to_json`) ;
    - au menu : « Continuer » et « Nouvelle partie ».
  - Le receleur passe des commandes : il demande un modèle précis, avec une prime.
  - Arrestation : perte d'un pourcentage de l'argent.
  - Télémétrie adaptée : `session_end` devient un échantillon périodique.
- **P38 — Intérieurs (le système).**
  - Périmètre : nouveau plugin `src/interior/`, `CREDITS.md`.
  - Une porte marquée sur la façade côté rue, E, fondu, puis un intérieur générique par type (magasin, banque, maison, garage), construit hors de la carte avec le Kenney Furniture Kit (CC0).
  - Ressortir ramène devant la porte. Le niveau de recherche continue à l'intérieur.
  - On ne promet pas 5 600 intérieurs : seulement les lieux marqués.
- **P39 — Maison et garage du joueur.**
  - Périmètre : `src/interior/`, `src/session/`.
  - Planques à acheter (icônes sur la carte). Dormir fait avancer l'heure et sauvegarde.
  - Le garage stocke N véhicules (modèle et peinture sauvegardés) et les fait réapparaître devant la porte.
- **P40 — Magasins, concession, carrosserie.**
  - Périmètre : `src/interior/`, `src/session/`, `src/hud/` (menus d'achat).
  - Supérette (soins), vêtements (texture du personnage), concession (acheter une voiture fictive), carrosserie (repeindre la voiture fait retomber les étoiles si on n'est pas vu), armurerie fictive placée à la main.

### M7 — Combat et police complète (P41 à P44)

- **P41 — Santé, corps à corps, mort.**
  - Périmètre : nouveau plugin `src/combat/`, `core.rs` (`Health`, `Damage`, nouveaux `CrimeKind`).
  - Coups de poing et de pied avec les clips `attack-melee-*` et `attack-kick-*`. Santé du joueur et des PNJ.
  - À 0 PV, clip `die`, « Hors service », fondu, puis réapparition à l'hôpital (point placé à la main dans mapgen), avec perte d'argent.
- **P42 — Armes à feu et visée.**
  - Périmètre : `src/combat/`, `src/player/` (caméra par-dessus l'épaule), `assets/models/weapons/`, `assets/sounds/`.
  - Pistolet, pistolet-mitrailleur, fusil à pompe (Quaternius Ultimate Guns, CC0), tenus avec les clips `holding-*-shoot`. Clic droit pour viser, clic gauche pour tirer.
  - Tir instantané par `SpatialQuery` d'avian (lire la source 0.8.0 avant), éclair de bouche, impacts, munitions, roue des armes. Tir depuis la voiture.
- **P43 — IA de combat.**
  - Périmètre : `src/npc/`, `src/police/`, `src/combat/`, `src/vehicle/`.
  - Les piétons fuient les coups de feu. La police descend de voiture et tire à 3 étoiles ou plus.
  - Une voiture à 0 PV explose (dégâts de zone).
- **P44 — Police 5 étoiles.**
  - Périmètre : `src/police/`, `police/rules.rs`, `src/hud/`.
  - `MAX_STARS` passe à 5 et les règles pures sont étendues, avec leurs tests. Barrages sur le chemin A* à 3 étoiles. Hélicoptère avec projecteur (spot sans ombre) à 4 étoiles. Unités d'élite à 5 étoiles.
  - Zone de recherche dessinée sur la minimap.
  - Modèle d'hélicoptère CC0 si l'humain en trouve un, sinon boîtes et rotor générés.

### M8 — Braquages et missions (P45 à P50)

- **P45 — Braquage de magasin.**
  - Viser le caissier, la caisse se remplit sur un chrono, l'alarme se déclenche au bout d'un délai aléatoire, et les étoiles dépendent du temps passé.
  - Fonctionne pour toutes les catégories OSM de P26.
- **P46 — Braquage de banque.**
  - Plusieurs phases : entrée, otages maîtrisés, coffre percé sur un chrono, alarme, fuite à 3 étoiles minimum, gros butin. Unique par jour de jeu.
- **P47 — Moteur de missions et 3 missions.**
  - Périmètre : nouveau plugin `src/mission/`, `assets/missions/*.json`.
  - Étapes décrites en données : aller à, voler tel modèle, livrer, éliminer, semer la police, chrono. Un PNJ donne la mission, avec marqueurs et texte.
- **P48 — 3 missions de plus et mise en scène.**
  - Caméra scriptée, sous-titres, un petit arc narratif à Libourne.
- **P49 — Activités annexes.**
  - Courses de rue chronométrées dans la bastide, livraisons et taxi, et un téléphone simplifié (contacts qui proposent les missions et activités).
- **P50 — Perf, playtest n°3, réglages, v2.0.0.**
  - Passe de perf sur l'Iris Xe, protocole de `PLAYTEST.md` adapté au monde libre, réglages tirés des CSV, archive de livraison.

## Architecture de la phase 2

Nouveaux plugins, un par dossier de `crates/game/src/` :

| Dossier | Contenu | Prompts |
|---|---|---|
| `world/` | heure (`TimeOfDay`), soleil, ciel, météo | P30 |
| `traffic/` | voitures civiles sur le graphe, feux | P34 |
| `npc/` | piétons, réactions, IA de combat civile | P35, P43 |
| `combat/` | santé, dégâts, corps à corps, armes, explosions | P41 à P43 |
| `interior/` | portes, intérieurs, propriétés, magasins | P38 à P40 |
| `mission/` | missions en données, braquages, activités | P45 à P49 |

`session/` devient la progression : argent, sauvegarde, receleur (P37). `hud/` reçoit la minimap (P33).

**Règle du contrat `core.rs` (modifiée le 17/12/2026).** Il évolue toujours par petits changements signalés dans le résumé du prompt. Une suppression est désormais permise si le plan la prévoit : `AppState::SessionEnd`, `SessionClock` et le meilleur score en P37.

Ajouts prévus à `core.rs` : `TimeOfDay` (P30), `VehicleKind` étendu et composant `Handling` (P31), `VehicleHealth` (P32), `Money` et état de sauvegarde (P37), `Health`, message `Damage`, nouveaux `CrimeKind` (P41), étoiles max 5 (P44).

## Risques

- **Perf** : le trafic, les piétons, les props et la nuit s'additionnent. Les populations sont plafonnées par des constantes, avec un repli sur `Quality::Low` (moins de props, moins de PNJ), et le banc est lancé à chaque prompt.
- **Taille de diff** : P27, P34, P37 et P42 seront gros. Ils sont rangés en plusieurs commits pour rester relisibles, sans prompt supplémentaire.
- **`core.rs`** évolue beaucoup (`Handling`, `Health`, `Money`, `TimeOfDay`, étoiles max 5, suppression de `SessionEnd`). Chaque changement est signalé dans le résumé du prompt.
- **Assets** : pas d'hélicoptère, de moto ni d'armes CC0 réalistes garantis. Repli : formes générées, ou on retire l'élément.

## Vérification

- Chaque prompt : `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, puis `cargo run -p game --release -- --bench --no-vsync` (45 fps de moyenne au moins, jamais moins de 30, moins de 500 draw calls), puis la section « À tester toi-même ».
- Fin de M5 : un playtest court (la ville paraît-elle vivante ?). Fin de M8 : le playtest n°3 complet (P50).
