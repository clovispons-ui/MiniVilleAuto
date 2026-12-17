# Prompts Claude Code — MiniVilleAuto

## Mode d'emploi

- Un prompt = **une nouvelle session** Claude Code ouverte dans le dossier du projet. Copie le bloc entier.
- `CLAUDE.md` est lu automatiquement. Il contient les versions, les règles et le protocole de fin de session. Les prompts ne les répètent pas.
- Après chaque prompt : lis le résumé, fais les tests de la section « À tester toi-même », puis envoie **R5 « OK merge »** dans la même session. Si un test échoue, envoie R2 (bug) dans la même session.
- Si tu ne comprends pas le diff : envoie **R3** avant de merger.
- Durée indicative : environ 3 h par prompt, relecture et tests compris. Deux à trois prompts par semaine.
- Ordre de coupe en cas de retard : P21, P22, P20, P18, P17.

| Semaine | Prompts | Jalon |
|---|---|---|
| S1 | P01 P02 P03 P04 | M0 |
| S2 | P05 P06 P07 | **M1** |
| S3 | P08 P09 | |
| S4 | P10 P11 P12 | |
| S5 | P13 P14 | |
| S6 | P15 P16 + playtest n°1 | **M2** |
| S7 | P17 P18 | |
| S8 | P19 P20 P21 | |
| S9 | P22 P23 + playtest n°2 | |
| S10 | P24 P25 | M3 |

---

## Prompts réutilisables

### R1 — Déblocage (compilation ou API introuvable)

```text
Prompt R1 — déblocage. Ne modifie AUCUN fichier pendant ce prompt.
On est bloqué sur cette erreur (je colle la sortie de cargo) :
<COLLE ICI LES 30 PREMIÈRES LIGNES DE L'ERREUR>
1. Identifie l'API Bevy/avian concernée et trouve sa définition réelle dans ~/.cargo/registry/src/*/ (version 0.20.1 pour Bevy, 0.8.0 pour avian3d). Cite le chemin et les lignes.
2. Cherche un exemple officiel de la même version qui l'utilise (bevy v0.20.1/examples ou les exemples d'avian3d 0.8.0).
3. Explique en français pourquoi notre code ne compile pas : ce qui a changé par rapport à ce que tu croyais.
4. Propose le correctif minimal sous forme de description (fichier, fonction, changement). Attends mon accord avant de l'appliquer.
```

### R2 — Bug

```text
Prompt R2 — bug. Branche courante, même périmètre que le prompt en cours.
Ce que je fais : <ÉTAPES>
Ce que je vois : <OBSERVÉ>
Ce que j'attends : <ATTENDU>
1. Reproduis ou explique comment le reproduire. Lis le code concerné avant de modifier quoi que ce soit.
2. Trouve la cause racine, pas le symptôme. Explique-la en 3 phrases.
3. Applique le correctif minimal. Si la logique est pure, ajoute un test qui échouait avant.
4. fmt, clippy, tests, commit, puis les 4 parties de fin de session de CLAUDE.md.
```

### R3 — Explique-moi le diff

```text
Prompt R3 — explication. Ne modifie aucun fichier.
Explique-moi le diff de la branche courante par rapport à main (git diff main...HEAD), pour un débutant Rust.
1. Pour chaque fichier : son rôle en 1 phrase.
2. Les 5 concepts Rust ou Bevy les plus importants du diff (ownership, Query, Resource, Message, système, plugin…), chacun illustré par une ligne précise du diff.
3. Le chemin d'exécution d'une frame pour la fonctionnalité ajoutée, du clavier jusqu'à l'écran.
4. Trois questions de quiz pour vérifier que j'ai compris, avec les réponses cachées tout en bas.
```

### R4 — Analyse de playtest

```text
Prompt R4 — analyse de playtest. Ne modifie pas le code.
Lis les CSV de playtests/<DATE>/ et mes notes dans playtests/<DATE>/notes.md.
1. Calcule par testeur et au total : temps avant le premier vol, nombre de poursuites, taux d'évasion, durée médiane des poursuites, arrestations, livraisons, utilisations de R (blocages), fps min et moyen.
2. Compare aux 3 piliers de docs/PLAN.md §1 : atteint ou non, avec les chiffres.
3. Propose au maximum 5 réglages concrets (constante, valeur actuelle, nouvelle valeur, effet attendu), classés par impact.
4. Écris le tout dans playtests/<DATE>/analyse.md et commite sur une branche pNN-analyse-playtest.
```

### R5 — OK merge

```text
Prompt R5 — OK merge. J'ai testé, les critères d'acceptation passent.
1. Relance cargo fmt --check, clippy et les tests. Arrête-toi si quelque chose échoue.
2. Merge la branche courante sur main en fast-forward (rebase sur main avant si besoin, puis relance les tests).
3. git push origin main, puis supprime la branche locale.
4. Donne-moi le lien de l'exécution CI (gh run list --limit 1) et dis-moi quel est le prochain prompt d'après docs/PROGRESS.md.
```

---

## S1 — M0 : setup et données

### P01 — Toolchain, workspace, CI

```text
Prompt P01 — setup du dépôt. Exception au protocole : le dépôt n'a encore aucun commit, donc travaille directement sur main pour ce prompt.
Le dépôt contient déjà CLAUDE.md, docs/PLAN.md et docs/PROMPTS.md (non commités). Lis-les entièrement.
1. Vérifie la toolchain : rustc --version (≥ 1.97.1 attendu), présence de clang, mold et vulkaninfo. S'il manque quelque chose, affiche les commandes rustup et apt de CLAUDE.md §3 et ARRÊTE-TOI jusqu'à ce que je confirme les avoir lancées.
2. Crée le workspace Cargo (resolver 3, edition 2024) avec :
   - crates/mapgen : lib + bin, sans Bevy, dépendances serde/serde_json seulement pour l'instant ; le bin affiche "mapgen ok".
   - crates/game : bin, bevy = "0.20.1", avian3d = "0.8.0", feature `dev` = bevy/dynamic_linking + bevy-inspector-egui 0.38.0 (optionnelle) ; affiche une fenêtre avec un cube éclairé et une caméra.
   - Profils : opt-level 1 pour nos crates en dev, 3 pour les dépendances.
   - .cargo/config.toml : linker clang + mold pour x86_64-unknown-linux-gnu.
3. .gitignore (target/, dist/), LICENSE (MIT), assets/CREDITS.md (vide, avec en-tête), docs/PROGRESS.md (tableau des prompts P01–P25 avec statut).
4. .github/workflows/ci.yml : ubuntu-24.04, apt des libs de CLAUDE.md §3 (sans mesa ni vulkan-tools), toolchain stable, cache Swatinem/rust-cache, puis cargo build --workspace --locked, clippy -D warnings, cargo test --workspace. Pas de feature dev en CI.
5. Mesure et note dans PROGRESS.md : la durée de la première compilation et celle d'une recompilation après une modif triviale de main.rs (avec --features dev).
6. Commit initial sur main. Ne pousse pas : le remote origin existe déjà, attends mon « OK merge ».
Acceptation : `cargo run -p game --features dev` ouvre une fenêtre avec un cube. Les logs montrent l'adaptateur Intel en Vulkan. Une recompilation incrémentale prend moins de 15 s. Après le push, la CI est verte.
```

### P02 — Récupération des données brutes

```text
Prompt P02 — script de données. Périmètre : tools/, data/raw/, docs/PROGRESS.md.
Écris tools/fetch_data.sh (bash, curl uniquement, set -euo pipefail). Zone de données = zone jouable + marge : lon -0.2520 à -0.2340, lat 44.9087 à 44.9213.
1. OSM → data/raw/osm_000.json (et osm_001.json si on coupe la zone). Format unique = celui de l'API OSM : une liste `elements` avec des nœuds (lat, lon) et des ways (ids de nœuds + tags).
   - Source 1 : Overpass, une requête [out:json] avec way["highway"] et nwr amenity=police|townhall|place_of_worship, railway=station, place=square, terminée par `out body; >; out skel qt;` (même format que l'API). Essaie overpass-api.de puis overpass.kumi.systems, avec curl --retry 4 --retry-delay 30. Échec si la réponse ne commence pas par '{'. Le 15/12/2026, les deux étaient en panne.
   - Source 2 (secours vérifié le 15/12/2026) : l'API principale https://api.openstreetmap.org/api/0.6/map.json?bbox=-0.2520,44.9087,-0.2340,44.9213 (ordre ouest,sud,est,nord). Elle a renvoyé 44 616 éléments, dont 795 ways highway. C'est proche de sa limite de 50 000 nœuds : si elle répond 400, coupe la bbox en deux (osm_000 et osm_001). mapgen fusionnera les fichiers. Usage ponctuel uniquement.
   - Pas d'eau dans OSM : elle vient de la BD TOPO.
2. WFS IGN → data/raw/bdtopo_batiment_000.json, _001.json… : URL de CLAUDE.md §9 avec la BBOX de données (ordre lat,lon !), COUNT=5000, SORTBY=cleabs, STARTINDEX incrémenté jusqu'à ce qu'une page renvoie moins de 5000 objets.
   Même chose pour la couche BDTOPO_V3:surface_hydrographique → data/raw/bdtopo_eau_000.json (4 MultiPolygon le 15/12/2026 : Dordogne, Isle, retenues).
3. data/raw/SOURCES.md : date, URLs exactes, licences (ODbL, Licence Ouverte 2.0), et le nombre d'objets par fichier (compte avec grep, pas de jq).
4. Lance le script et commite les données.
Acceptation : les fichiers existent, sont du JSON valide (`python3 -m json.tool fichier > /dev/null`), et osm_000.json contient des "highway". SOURCES.md indique plus de 4 392 bâtiments, car la marge en ajoute.
```

### P03 — mapgen : bâtiments

```text
Prompt P03 — mapgen, bâtiments. Périmètre : crates/mapgen/ uniquement. Dépendances autorisées : geo 0.34, serde, serde_json.
1. src/projection.rs : projection équirectangulaire locale (origine lon -0.2430, lat 44.9150, R = 6 371 000 m, X = est, Z = sud). Tests : l'origine donne (0,0) ; +0,001° de latitude donne Z ≈ -111,2 m (±0,5).
2. src/types.rs : structures sérialisables partagées avec le jeu. MapFile { version, origin, play_bbox (en mètres), data_bbox, buildings: Vec<Building> }. Building { id: String, outer: Vec<[f32;2]>, holes: Vec<Vec<[f32;2]>>, wall_h: f32, roof_h: f32 }.
3. src/buildings.rs : lecture de tous les data/raw/bdtopo_batiment_*.json (MultiPolygon → un Building par polygone). Nettoyage : sommets dupliqués consécutifs, simplification à 0,2 m, suppression sous 4 m², extérieur en sens anti-horaire et trous en sens horaire (vu de dessus, X est / Z sud : précise la convention dans un commentaire et teste-la).
   Hauteurs : wall_h = `hauteur`, ou 7,0 si absente. roof_h = (altitude_maximale_toit − altitude_minimale_sol − hauteur) borné entre 0 et 6, ou 2,0 si une valeur manque.
   Tests : chaque règle de hauteur, le filtre d'aire et le sens des sommets.
4. src/main.rs : écrit assets/map/libourne.json et affiche des stats (nombre de bâtiments, hauteurs absentes, médianes de wall_h et roof_h, nombre total de sommets, taille du fichier).
Acceptation : `cargo run -p mapgen --release` affiche environ 4 400 bâtiments ou plus et une médiane de wall_h proche de 7 m. Le fichier fait moins de 15 Mo. Les tests passent.
```

### P04 — mapgen : routes, eau, sol, points de jeu, aperçu SVG

```text
Prompt P04 — mapgen, routes et eau. Périmètre : crates/mapgen/ uniquement. Dépendance autorisée en plus : earcut 0.4 (ou earcutr 0.5) si tu en as besoin ici.
1. src/osm.rs : lecture de tous les data/raw/osm_*.json (format API OSM, fusion et dédoublonnage par (type, id)). La position d'un repère tracé comme way = centroïde de ses nœuds.
   Roads : ways highway carrossables (trunk, primary, secondary, tertiary, leurs _link, unclassified, residential, living_street, service ; pas footway, path, steps, cycleway, pedestrian). Pour chacune : id, nœuds OSM, polyligne projetée, classe, nom, oneway (yes, -1, ou rien), largeur (lanes × 3 m si présent, sinon 8 m primary→tertiary, 6 m residential/unclassified, 4 m service/living_street).
2. Eau : polygones de data/raw/bdtopo_eau_*.json, découpés sur data_bbox avec geo. Sol : data_bbox moins l'eau (geo BooleanOps), stocké comme polygones avec trous.
3. Points de jeu : spawn = centre de place=square nommée « Abel-Surchamp » (correspondance partielle insensible à la casse), sinon l'hôtel de ville ; police = amenity=police ; landmarks (type, nom, position). Le garage de recel est une constante GARAGE_LATLON en haut de main.rs : choisis un point de route des quais au bord de la Dordogne, dans la zone jouable, et justifie ton choix dans le résumé.
4. Étends MapFile (roads, water, ground, landmarks, spawn, police_station, garage) et incrémente `version`.
5. Écris aussi target/map_debug.svg : sol, eau en bleu, bâtiments en gris, routes en noir (largeur réelle), oneway en rouge, points de jeu en couleur avec leur nom. Génère le SVG à la main en texte, sans nouvelle dépendance.
6. Tests : filtre des classes, largeurs, détection du spawn sur des données synthétiques.
Acceptation : j'ouvre target/map_debug.svg dans un navigateur et je reconnais la bastide en damier, la Dordogne et l'Isle à l'ouest et au nord, et les points spawn, police et garage aux bons endroits. Les stats affichent un nombre de routes carrossables dans la zone jouable proche des 387 constatées. Explique l'écart s'il dépasse 10 %.
```

---

## S2 — M1 : tranche verticale

### P05 — Contrat partagé et rendu de la map

```text
Prompt P05 — rendu de la map. Périmètre : crates/game/ (création de src/core.rs et src/map/). Le crate game dépend de mapgen pour ses types (pas de duplication).
1. src/core.rs : le contrat de docs/PLAN.md §6. AppState (Loading, Playing), GameSet, et MapData (Resource contenant le MapFile). Ajoute seulement ce qui sert maintenant, avec un commentaire de doc par élément.
2. src/map/ : MapPlugin. Au démarrage, lis assets/map/libourne.json (expect avec message clair), insère MapData, puis passe en Playing.
   Construis les meshes en les FUSIONNANT par chunk de 100 m (chunk choisi par le centroïde du bâtiment) : murs (un quad par arête de l'anneau extérieur, normales vers l'extérieur), toit plat à wall_h (earcut). Les cours intérieures (holes) sont ignorées pour M1 : on ne les voit pas depuis la rue. Un mesh par chunk et par matériau. Géométrie pure (sans Bevy) dans map/geometry.rs, testée (nombre de triangles d'un cube, normales).
   Sol : triangulé depuis MapData.ground, beige pierre, y = 0. Routes : un quad par segment à y = 0,02, plus un disque (8 à 12 côtés) à chaque sommet pour boucher les joints et les carrefours. Pas de joints en onglet. Même matériau asphalte pour toutes les routes. Eau : polygones bleus triangulés à y = -1,5 (les parois de quai viendront en P09).
   Couleurs provisoires : murs gris clair, toits gris foncé.
3. Lumière directionnelle sans ombres pour l'instant, lumière ambiante.
4. Caméra libre en feature dev : utilise la feature `free_camera` de Bevy 0.20 si elle convient (lis la source), sinon une caméra volante minimale.
Acceptation : `cargo run -p game --features dev`, je survole la ville et je reconnais le damier de la bastide, les quais et l'eau. En `--release`, le compteur de fps du log (FrameTimeDiagnosticsPlugin + LogDiagnosticsPlugin) affiche ≥ 30 fps.
```

### P06 — Colliders et voiture arcade

```text
Prompt P06 — voiture. Périmètre : src/core.rs (ajouts), src/map/ (colliders), src/vehicle/ (nouveau), main.rs.
1. Collisions avian : un collider trimesh statique par chunk, avec les murs seulement. Couches de collision dans core.rs : Building, Vehicle, Player, Police. Lis la doc d'avian 0.8.0 pour CollisionLayers et Collider::trimesh.
2. core.rs : composants Vehicle { kind, value } et VehicleInput { throttle: f32 (-1..1), steer: f32 (-1..1), handbrake: bool }. VehicleInput est rempli par le joueur ou par l'IA ; le contrôleur ne lit QUE ça.
3. src/vehicle/ : contrôleur arcade sur un RigidBody dynamique (cuboid 1,8 × 1,4 × 4,2 m). LockedAxes : translation Y et rotations X/Z verrouillées. Gravité nulle pour ces corps. CCD activée (vérifie le nom du composant dans avian 0.8.0).
   Dans le pas fixe : force moteur, freinage puis marche arrière, traînée, adhérence latérale (on retire une fraction de la vitesse latérale, plus faible avec le frein à main), rotation proportionnelle à steer × vitesse, bornée. Vitesse max 22 m/s, 8 m/s en arrière. Vérifie dans la source d'avian 0.8.0 comment appliquer forces et vitesses.
   Tous les réglages dans une Resource VehicleTuning (Reflect, éditable dans l'inspecteur).
   Logique pure (calcul de l'adhérence latérale, bornes) dans des fonctions testées.
4. Temporaire : une voiture-boîte rouge apparaît au spawn, orientée le long de la route la plus proche. Les touches physiques KeyW/KeyA/KeyS/KeyD (= ZQSD sur AZERTY, Bevy lit la position physique) et les flèches remplissent son VehicleInput, Espace = frein à main. Caméra de suivi simple derrière la voiture.
Acceptation : je roule dans la bastide. Je tape un mur à pleine vitesse sans le traverser. La voiture ne se retourne pas et ne tremble pas à l'arrêt. Je fais un demi-tour au frein à main dans un carrefour. ≥ 30 fps en release.
```

### P07 — Joueur à pied, monter/descendre, caméra 3e personne

```text
Prompt P07 — joueur à pied. Périmètre : src/core.rs (ajouts), src/player/ (nouveau), src/vehicle/ (réaction aux messages seulement), main.rs.
1. core.rs : Player, State PlayerMode { OnFoot, Driving }, DrivenBy(Entity) sur le véhicule, messages EnterVehicleRequest { vehicle } et ExitVehicleRequest (vérifie l'API Message de Bevy 0.20).
2. Joueur : capsule (rayon 0,35, hauteur 1,8), corps dynamique, rotations et translation Y verrouillées. Déplacement relatif à la caméra : vitesse 4 m/s, 7 m/s avec Maj. On règle la vitesse directement, sans force.
3. E à moins de 3 m d'un véhicule → EnterVehicleRequest. Le joueur est caché et son collider désactivé (lis avian 0.8 : ColliderDisabled ou RigidBodyDisabled), PlayerMode passe à Driving, et le clavier remplit le VehicleInput de ce véhicule.
   E dans un véhicule à moins de 3 m/s → sortie côté gauche si la place est libre (shape cast), sinon côté droit, sinon refus avec un message dans le log.
4. Caméra 3e personne : orbite à la souris (lacet et tangage bornés), curseur capturé, Échap libère le curseur. Distance 4 m à pied et 7 m en voiture, suivi lissé. Pas encore d'anti-murs.
5. Supprime la caméra de suivi temporaire de P06. Le joueur apparaît à pied au spawn, à côté de la voiture-boîte.
Acceptation (= M1) : en release sur l'Iris Xe, j'apparais sur la place, je monte dans la voiture, je roule dans une vraie rue de la bastide, je descends, je marche, je remonte. ≥ 30 fps. Mets à jour PROGRESS.md avec « M1 atteint » et la date.
```

---

## S3 — Consolidation

### P08 — Performance, éclairage, qualité

```text
Prompt P08 — perf. Périmètre : src/map/, src/hud/ (nouveau : overlay fps seulement), main.rs.
1. Overlay fps (moyen et min sur 1 s) en haut à gauche, F3 pour l'afficher ou le masquer. F1 bascule l'inspecteur (feature dev). Attribution permanente discrète en bas à gauche : « © OpenStreetMap contributors (ODbL) · BD TOPO® IGN (Licence Ouverte 2.0) ».
2. Ressource Quality { Low, Medium }. Low : pas d'ombres, brouillard à 150 m. Medium : une lumière directionnelle avec ombres, une seule cascade, distance d'ombre ≈ 80 m, brouillard à 220 m. Plan lointain de la caméra juste après le brouillard. Vérifie DistanceFog et la config des cascades dans Bevy 0.20.1.
3. Ciel uni de nuit tombante (couleur de fond = couleur du brouillard), lumière chaude, ambiante bleutée.
4. Mesure en --release, Medium puis Low, vsync coupée (PresentMode à vérifier) : à 3 endroits (place Abel-Surchamp, quais, bord est), fps moyen et minimum, nombre de draw calls si tu peux l'obtenir. Écris le tableau dans PROGRESS.md.
5. Si Medium < 45 fps : propose et applique la réduction la moins visible (distance d'ombre, brouillard, MSAA…). Justifie-la avec les mesures.
Acceptation : ≥ 45 fps moyens en Medium (sinon en Low, avec explication) aux 3 endroits. Tableau dans PROGRESS.md.
```

### P09 — Caméra anti-murs, bords de la map, déblocage

```text
Prompt P09 — caméra et bords. Périmètre : src/player/ (caméra), src/map/ (bords), src/vehicle/ (touche R).
1. Caméra à ressort : shape cast (sphère de 0,2 m) de la cible vers la position voulue, contre la couche Building seulement. La caméra se place juste avant l'impact, se rapproche vite et repart lentement. Rien ne doit clignoter dans les ruelles étroites.
2. Quais : parois verticales en pierre entre y = -1,5 et 0 le long des bords de l'eau.
   Bords : murs invisibles (colliders statiques) sur les 4 côtés de play_bbox et le long des bords de l'eau (en retrait de 0,5 m du quai). Barrières rouge et blanc générées (simples boîtes) là où une route coupe play_bbox. Les bâtiments hors play_bbox restent visibles, derrière le mur.
3. Touche R (à pied ou en voiture) : téléporte au point de route le plus proche (projection sur les segments de MapData.roads), orienté selon la route, vitesse remise à zéro. Fonction pure « point le plus proche sur une polyligne » testée.
Acceptation : je ne peux sortir ni de la zone ni tomber à l'eau, ni à pied ni en voiture. Dans les rues les plus étroites, la caméra ne traverse aucun mur. R me remet sur la route si je suis coincé.
```

---

## S4 — Graphe, vol, recherche

### P10 — Graphe routier

```text
Prompt P10 — graphe routier. Périmètre : crates/mapgen/ (graphe + A*, dépendance petgraph 0.8 autorisée), src/core.rs (RoadGraph), src/map/ (debug).
1. mapgen : construis le graphe à partir des roads. Nœuds = extrémités + nœuds OSM partagés par au moins 2 voies carrossables. Arêtes = morceaux de polyligne entre deux nœuds (longueur, nom, oneway, largeur, classe). Ajoute-le au MapFile (version +1) et régénère la map.
2. mapgen lib : nearest_node(pos), astar(from, to) sur un graphe non orienté pondéré par la longueur (la police ignore les sens uniques), path_polyline(path).
   Tests : découpage sur des données synthétiques, plus une vérification que la plus grande composante connexe de la vraie map contient ≥ 90 % des nœuds (affiche le pourcentage).
3. Jeu : Resource RoadGraph. F2 (dev) dessine le graphe en gizmos (arêtes, nœuds, oneway en rouge) et le chemin A* du joueur vers le commissariat.
Acceptation : avec F2, le graphe suit les rues et le chemin vers le commissariat est plausible. Le test de connexité passe.
```

### P11 — Voitures garées et vol

```text
Prompt P11 — voitures garées. Périmètre : crates/mapgen/ (fonction pure de stationnement), src/core.rs (ajouts), src/vehicle/, src/player/ (si nécessaire pour E).
1. core.rs : composants Parked et Stolen. Message CrimeCommitted { kind: CrimeKind, pos, alarm: bool }. CrimeKind = CarTheft | PoliceCollision. Pas de crate rand : un petit générateur xorshift64 dans core.rs, avec une graine, testé.
2. mapgen lib : parking_spots(graph, seed) sur les arêtes residential, unclassified et tertiary. Un côté sur deux en alternance, décalage = largeur/2 − 1,1 m, pas de 11 m, rien à moins de 12 m d'un nœud, 25 % de remplissage, 80 places maximum, déterministe. Tests : distance aux nœuds et décalage.
3. Jeu : au lancement, une voiture-boîte par place. 3 types (citadine 800 €, berline 1 500 €, SUV 2 500 €) avec tailles et couleurs différentes. Corps dynamiques avec un fort amortissement : on peut les pousser. Aucune ne doit chevaucher un bâtiment : au besoin, supprime celles qui intersectent (requête spatiale).
4. Monter dans une voiture Parked = vol : Parked est retiré, Stolen ajouté, CrimeCommitted envoyé avec alarm = 50 %. Une alarme fait clignoter la voiture en orange pendant 3 s. La voiture de départ du joueur (P06) disparaît : il commence à pied.
Acceptation : environ 60 à 80 voitures garées le long des rues, aucune dans un mur. Monter dans l'une d'elles affiche « crime: CarTheft alarm=… » dans le log, et l'alarme clignote environ une fois sur deux.
```

### P12 — Niveau de recherche et HUD

```text
Prompt P12 — recherche. Périmètre : src/core.rs (WantedLevel), src/police/ (nouveau : règles + ligne de vue), src/hud/.
1. src/police/rules.rs, SANS Bevy : les règles de docs/PLAN.md §2 (vol, alarme, vu par la police à ≤ 60 m, collision avec la police, +1 toutes les 45 s de vue, décroissance après 15 s × niveau sans vue, maximum 3). API : apply_crime(state, crime, police_saw) et tick(state, dt, seen) → nouvel état. Un test par règle.
2. Ligne de vue : rayon avian d'une voiture de police vers le joueur (ou son véhicule), bloqué par la couche Building seulement.
3. Collision du véhicule du joueur avec une entité Police → CrimeCommitted(PoliceCollision). Vérifie le nom des évènements de collision dans avian 0.8.0.
4. Dev uniquement : F4 fait apparaître une voiture-boîte bleue « Police » immobile à 15 m devant le joueur, pour tester.
5. HUD : 3 étoiles en haut à droite (pleines ou vides), qui clignotent quand le niveau monte.
Acceptation : un vol avec alarme donne 1 étoile, qui disparaît après 15 s. Avec F4, voler devant la police donne 1 étoile garantie, et percuter la police en ajoute une. Les tests de rules.rs passent.
```

---

## S5 — Police

### P13 — Apparition et poursuite

```text
Prompt P13 — IA police. Périmètre : src/police/, src/core.rs (Police si absent). Réutilise le contrôleur de src/vehicle/ : l'IA ne remplit que VehicleInput.
1. Apparition : nombre de voitures de police = nombre d'étoiles. Elles apparaissent sur un nœud du graphe à 120–220 m du joueur, derrière la caméra (angle > 100° avec la direction de vue), orientées le long d'une arête. Elles disparaissent si le niveau vaut 0 et qu'elles sont à plus de 150 m et hors de vue. Gyrophare : deux petites boîtes émissives rouge et bleu qui alternent.
2. Poursuite :
   - toutes les 1,5 s, A* du nœud le plus proche de la police vers celui du joueur ;
   - suivi du chemin avec une visée 8 m devant, sur la polyligne ;
   - à moins de 40 m avec ligne de vue : poursuite directe vers la position prédite (pos + vitesse × 0,5) ;
   - steer = angle vers la cible borné, throttle réduit dans les virages serrés.
   Logique pure (point de visée sur une polyligne, calcul de steer et throttle) dans police/ai.rs avec tests.
3. Dev : F2 dessine aussi le chemin courant de chaque police.
Acceptation : avec 1 étoile, une police arrive en moins de 20 s environ et me suit dans les rues sans couper à travers les bâtiments. Avec 3 étoiles, 3 voitures. Elles ne restent pas bloquées plus de 5 s (sinon, noter le cas dans PROGRESS.md pour P14).
```

### P14 — Arrestation, évasion, déblocage de l'IA

```text
Prompt P14 — arrestation. Périmètre : src/police/, src/core.rs (message PlayerBusted), src/hud/ (messages à l'écran), src/player/ (respawn).
1. Règles pures et testées : en voiture, arrêté si vitesse < 2 m/s avec une police à moins de 5 m pendant 2 s. À pied, arrêté si une police passe à moins de 4 m.
2. PlayerBusted : fondu au noir de 1 s, véhicule volé supprimé, joueur à pied devant le commissariat, étoiles à 0, polices supprimées. Bandeau « ARRÊTÉ » pendant 2 s. (La perte de 50 % du butin viendra en P15 : laisse un TODO dans core.rs.)
3. Évasion : quand le niveau tombe à 0 après une poursuite, bandeau « SEMÉ ! ».
4. Déblocage de l'IA : si vitesse < 1 m/s pendant 2,5 s alors que throttle > 0 → marche arrière avec le volant inversé pendant 1,2 s. Si bloquée plus de 10 s et hors de vue → téléportation sur le nœud suivant de son chemin.
Acceptation : je peux me faire arrêter en voiture et à pied, et je réapparais au commissariat. Je peux semer 1 étoile en cassant la ligne de vue dans les ruelles. Aucune police ne reste coincée plus de 10 s sur 5 minutes de jeu.
```

---

## S6 — M2 : boucle de session et playtest n°1

### P15 — Session, garage de recel, score

```text
Prompt P15 — session. Périmètre : src/session/ (nouveau), src/core.rs (SessionClock, SessionScore, CarDelivered, AppState::SessionEnd), src/hud/.
1. SessionClock : 12 min, affiché en haut au centre (mm:ss). SessionScore : butin, livraisons, arrestations, évasions.
2. Garage : cylindre lumineux semi-transparent au point garage de MapData, rayon 6 m. Une voiture Stolen dans la zone à moins de 4 m/s :
   - si étoiles = 0 → CarDelivered { value } : la voiture disparaît, le joueur se retrouve à pied à côté, bandeau « +1 500 € » ;
   - sinon → bandeau « Le receleur refuse : sème la police ».
3. PlayerBusted retire 50 % du butin (traite le TODO de P14).
4. Fin du chrono → AppState::SessionEnd. Écran : butin, livraisons, arrestations, évasions et meilleur score, stocké dans $HOME/.local/share/minivilleauto/best.txt (std::fs uniquement). Entrée relance une session complète : map gardée, voitures garées et police réinitialisées.
5. HUD : butin en haut à droite sous les étoiles. Flèche ou distance vers le garage quand on conduit une voiture volée.
Acceptation (= M2) : je joue 12 minutes complètes, avec vols, poursuites, au moins une arrestation, des livraisons refusées puis acceptées, et l'écran de fin avec mon meilleur score. Relancer fonctionne. Mets à jour PROGRESS.md avec « M2 atteint ».
```

### P16 — Télémétrie, build de playtest, protocole

```text
Prompt P16 — playtest. Périmètre : src/session/telemetry.rs (nouveau), tools/package.sh, docs/PLAYTEST.md.
1. Télémétrie : un CSV par session dans playtests/<date>/session_<horodatage>.csv, colonnes t, event, x, z, stars, fps, detail.
   Évènements : session_start/end, theft (alarm), stars_changed, pursuit_start, pursuit_end (escaped|busted), delivery (value), delivery_refused, unstuck_R, fps_sample toutes les 5 s.
   Écriture bufferisée et vidée à la fin de session. Aucune donnée personnelle.
2. tools/package.sh : cargo build -p game --release, puis une archive tar.gz (binaire + assets + README court avec les commandes) dans dist/. dist/ est dans .gitignore.
3. docs/PLAYTEST.md :
   - le protocole de PLAN.md §10 ;
   - la consigne lue au testeur (30 s, les contrôles, rien d'autre) ;
   - ce que j'observe sans aider ;
   - les 5 questions de fin (notes de 1 à 5 : conduite, tension de la fuite, envie de rejouer ; « Où étais-tu quand… ? » pour tester la reconnaissance des lieux ; « Qu'est-ce qui t'a frustré ? ») ;
   - le modèle de playtests/<date>/notes.md.
Acceptation : une session produit un CSV lisible. package.sh produit une archive qui se lance depuis un autre dossier. Ensuite, playtest n°1 avec 3 à 5 personnes, puis R4.
```

---

## S7 — Polish visuel

### P17 — Façades

```text
Prompt P17 — façades. Périmètre : src/map/ (géométrie des murs, matériaux).
Objectif : que la bastide ne fasse pas « blocs gris » vue de la rue, sans géométrie de façade.
1. Génère au démarrage, dans le code, une texture-atlas de façade (Image Bevy, environ 512 × 512) avec 2 rangées :
   - rez-de-chaussée : porte, vitrine ou porte cochère ;
   - étages : fenêtres hautes à volets.
   Style pierre blonde girondine. Pas de téléchargement.
2. UV des murs en mètres : u = abscisse le long du mur / 4 m (une travée), v = hauteur / 3 m (un étage), rez-de-chaussée sur la première rangée. Les UV ne doivent pas être étirés sur les murs courts ou en biais.
3. Couleur de sommet = teinte par bâtiment (hash de l'id → 5 nuances crème, ocre, gris clair), multipliée par la texture. Bandeau de corniche plus clair en haut du mur.
4. Les fonctions pures de calcul des UV sont testées.
5. Mesure les fps (méthode de P08) et mets le tableau à jour.
Acceptation : vue de la rue, on voit des travées de fenêtres régulières et des rez-de-chaussée différents, avec des couleurs variées. fps toujours ≥ 45 en Medium.
```

### P18 — Toits

```text
Prompt P18 — toits. Périmètre : src/map/ (géométrie des toits) ou mapgen (si le calcul se fait hors ligne : à toi de justifier).
1. Si l'emprise remplit au moins 90 % de son rectangle orienté minimal, que son aire est sous 600 m² et que roof_h ≥ 1 m : toit à deux pans dont le faîtage suit le grand axe, avec des pignons triangulaires. Couleur tuile, et teinte légèrement variée.
2. Sinon : toit plat à wall_h avec un acrotère de 0,4 m et une couleur tuile foncée.
   Réintègre les cours intérieures ignorées en P05 : toit triangulé avec trous et murs des cours.
3. Fonctions pures testées : rectangle orienté, taux de remplissage, hauteur du faîtage = wall_h + roof_h.
4. fps mesurés.
Acceptation : depuis la place, on voit des toits en pente sur une bonne partie des immeubles, sans trou ni triangle inversé. fps ≥ 45 en Medium.
```

---

## S8 — Assets et repères

### P19 — Voitures CC0

```text
Prompt P19 — modèles de voitures. Périmètre : src/vehicle/, src/police/ (apparence), assets/, assets/CREDITS.md.
1. Ne télécharge rien. Dis-moi précisément quoi récupérer : le « Car Kit » de Kenney (CC0, kenney.nl). Quels fichiers glTF, et où les mettre dans assets/models/cars/.
   ARRÊTE-TOI jusqu'à ce que je confirme.
2. Associe un modèle à chaque type (citadine, berline, SUV) et un modèle police. La scène glTF est un enfant visuel du corps physique ; le collider cuboid est recalé sur les dimensions du modèle.
3. Police : livrée générique « POLICE », gyrophares émissifs gardés. Aucun logo réel.
4. Crédits ajoutés dans assets/CREDITS.md. fps mesurés avec 80 voitures.
Acceptation : les voitures garées et la police ont de vrais modèles, les roues touchent le sol, les collisions correspondent au visuel. fps ≥ 45 en Medium.
```

### P20 — Personnage animé CC0

```text
Prompt P20 — personnage. Périmètre : src/player/, assets/models/character/, assets/CREDITS.md.
1. Ne télécharge rien. Propose-moi 2 packs de personnages CC0 animés en glTF (Kenney, Quaternius) avec idle, walk et run, et dis où les placer. ARRÊTE-TOI jusqu'à ma confirmation.
2. Le modèle remplace le visuel de la capsule (le collider reste une capsule). Lis l'API d'animation de Bevy 0.20.1 et un exemple officiel de cette version avant d'écrire quoi que ce soit.
3. Animation selon la vitesse (idle < 0,2 m/s, walk, run avec Maj), avec transitions douces. Le personnage s'oriente vers sa direction de déplacement.
4. Monter et descendre : fondu rapide, sans animation dédiée.
Acceptation : le personnage marche et court de façon crédible, sans glisser. fps inchangés.
```

### P21 — Repères et noms de rues

```text
Prompt P21 — repères. Périmètre : src/map/landmarks.rs (nouveau), src/hud/.
1. Église Saint-Jean-Baptiste : clocher carré et flèche pyramidale générés à la position OSM, en pierre plus claire. Hauteur de la flèche : utilise altitude_maximale_toit − altitude_minimale_sol du bâtiment BD TOPO qui contient le point si c'est cohérent, sinon demande-moi.
2. Hôtel de ville et gare : matériau distinct (pierre claire, horloge simple pour la gare) sur le bâtiment BD TOPO qui contient le point OSM.
3. HUD : nom de la rue courante (arête la plus proche) en bas au centre quand on conduit. Fondu à chaque changement.
Acceptation : depuis la place, on repère la flèche de l'église au-dessus des toits. Le nom de rue affiché correspond au SVG de P04.
```

---

## S9 — Son, menus, playtest n°2

### P22 — Audio

```text
Prompt P22 — audio. Périmètre : src/audio/ (nouveau plugin), assets/sounds/, assets/CREDITS.md.
1. Ne télécharge rien. Indique-moi les sons CC0 à récupérer (packs audio Kenney, ou OpenGameArt / freesound filtrés en CC0) : boucle moteur, sirène, choc, alarme de voiture, musique d'ambiance facultative. ARRÊTE-TOI jusqu'à ma confirmation.
2. Moteur : boucle dont la hauteur suit la vitesse. Sirène spatialisée par voiture de police. Choc si l'impulsion de collision dépasse un seuil. Alarme sur vol avec alarm = true.
3. Volume général réglable (Resource). Vérifie l'API audio de Bevy 0.20.1 (vitesse de lecture, audio spatial).
Acceptation : on entend la police approcher avant de la voir. Le moteur monte dans les tours. Rien ne sature.
```

### P23 — Menus, pause, crédits, options

```text
Prompt P23 — menus. Périmètre : src/hud/, src/core.rs (AppState::MainMenu, Paused).
1. Menu principal : Jouer, Options (qualité Low/Medium, volume, sensibilité de la souris), Crédits, Quitter. Navigable au clavier et à la souris.
2. Pause sur Échap (la physique est figée), avec Reprendre, Options et Menu principal.
3. Crédits : OpenStreetMap (ODbL, avec lien), BD TOPO® IGN (Licence Ouverte 2.0), tous les assets de assets/CREDITS.md, et les auteurs.
4. Vérifie que l'attribution permanente (ajoutée en P08) reste visible en jeu et masquée dans les menus.
5. Options sauvegardées dans $HOME/.local/share/minivilleauto/settings.json.
Acceptation : tout le parcours menu → jeu → pause → options → crédits → quitter fonctionne sans souris. Ensuite, playtest n°2 avec de nouveaux testeurs, puis R4.
```

---

## S10 — Réglages et livraison

### P24 — Réglages après playtest

```text
Prompt P24 — réglages. Périmètre : les constantes et ressources de réglage seulement, plus les correctifs listés.
Lis playtests/<DATE>/analyse.md (produit par R4).
1. Applique les réglages retenus : <COLLE ICI LA LISTE QUE TU VALIDES>.
2. Corrige les 3 bugs les plus fréquents de mes notes : <LISTE>.
3. Mets à jour les valeurs et leur justification dans PROGRESS.md.
Acceptation : je rejoue une session de 12 min. Les problèmes cités ne se reproduisent pas et fps ≥ 45.
```

### P25 — Livraison

```text
Prompt P25 — release. Périmètre : README.md, tools/package.sh, Cargo.toml (version), docs/.
1. README.md en français : pitch, capture d'écran (je la fournis dans docs/screenshot.png), installation (dépendances apt), contrôles, licences (code MIT, données ODbL et Licence Ouverte, assets CC0), crédits.
2. Version 1.0.0. Archive via package.sh. Teste l'archive dans un dossier vierge : lancement, menus, une session.
3. Bilan dans PROGRESS.md : ce qui a été livré par rapport à PLAN.md §3, ce qui a été coupé et pourquoi.
4. Tag v1.0.0 en local. Je pousserai le tag moi-même.
Acceptation : l'archive se lance sur une machine propre (seulement les dépendances apt). La CI est verte. Le README suffit à un inconnu pour jouer.
```

---

# Phase 2 — vers un monde libre (P26 à P50)

Plan détaillé : `docs/PLAN2.md`. Mêmes règles que la phase 1 : une session par prompt, R1 à R5 réutilisables.
Chaque prompt se termine par le banc de perf : `cargo run -p game --release -- --bench --no-vsync` doit donner ≥ 45 fps de moyenne, jamais < 30, et < 500 draw calls (mesure ajoutée en P27).
Marques, enseignes et noms : toujours inventés par nous. Ni vraie marque ou enseigne, ni nom repris de GTA.

**Étape 0 (humain, avant P26).** Joue une vraie session de 12 min en `--release` et note tes 3 frustrations principales dans `playtests/<date>/notes.md`.

## M4 — Une ville qui ressemble à une ville

### P26 — mapgen v4 : données urbaines OSM

```text
Prompt P26 — données urbaines. Périmètre : crates/mapgen/, assets/map/, la vérification de version dans src/map/mod.rs.
1. Exporte de data/raw/osm_000.json (sans rien retélécharger) : magasins (catégorie `shop` seule, jamais le nom), banques, distributeurs, restaurants et bars ; arbres et alignements d'arbres ; bancs ; arrêts de bus ; passages piétons et feux, rattachés au nœud du graphe le plus proche ; footway/pedestrian ; espaces verts (landuse=grass, leisure=park…).
2. Place à la main un point « hôpital » (il n'y en a pas dans OSM), comme le garage de recel.
3. MAP_VERSION 3 → 4, map régénérée dans ce prompt. Le SVG d'aperçu montre les nouveaux éléments.
4. Tests des filtres de tags, sur le modèle des tests existants de osm.rs.
Acceptation : le SVG montre arbres, magasins et feux. Le jeu se charge sans changement visible.
```

### P27 — Routes réalistes

```text
Prompt P27 — routes. Périmètre : src/map/ (nouveau roads.rs), src/hud/bench.rs (draw calls), assets/textures/, assets/CREDITS.md.
1. Ne télécharge rien. Indique-moi les textures ambientCG CC0 (asphalte, pavés de trottoir, en 1K) et où les mettre. ARRÊTE-TOI jusqu'à ma confirmation.
2. Asphalte avec UV en mètres. Trottoirs : bande visuelle surélevée de 0,15 m avec bordure (pas de collider, le terrain reste plat).
3. Marquages : axe discontinu selon la largeur et la classe, lignes de rive, zébras aux passages OSM, ligne d'arrêt aux feux. Tout est fusionné par chunk (MeshData, chunk_of).
4. Lis dans la source de Bevy 0.20.1 comment compter les draw calls (diagnostics de rendu), puis affiche le compte dans la sortie de --bench.
Acceptation : cours Tourny, place Joffre et les quais sont reconnaissables. < 500 draw calls.
```

### P28 — Végétation et mobilier

```text
Prompt P28 — props. Périmètre : src/map/ (nouveau props.rs), src/core.rs (ressource des feux), assets/models/props/, assets/CREDITS.md.
1. Ne télécharge rien. Propose les modèles CC0 (Kenney City Kit Roads : lampadaire, feu, banc, abribus ; Kenney Nature Kit ou Quaternius : 2-3 arbres) et où les mettre. ARRÊTE-TOI jusqu'à ma confirmation.
2. Arbres OSM et alignements, lampadaires tous les ~25 m le long des routes, feux tricolores aux 14 nœuds OSM, bancs et abribus.
3. Cycle des feux (rouge/orange/vert par carrefour) dans une ressource de core.rs, que le trafic lira en P34. La logique du cycle est une fonction pure testée.
4. Vérifie que Bevy regroupe bien les instances (même mesh et même matériau) dans le compte des draw calls. Sinon, fusionne par chunk.
Acceptation : les rues bordées d'arbres de la carte en ont en jeu. Les feux changent de couleur. < 500 draw calls.
```

### P29 — Vitrines, enseignes, police de caractères

```text
Prompt P29 — vitrines. Périmètre : src/map/facade.rs, src/map/mod.rs, src/hud/, assets/fonts/, assets/CREDITS.md.
1. Ne télécharge rien. Propose une police CC0 qui a les accents français et « ★ » (vérifie d'abord dans Kenney Fonts) et où la mettre. ARRÊTE-TOI jusqu'à ma confirmation.
2. Le rez-de-chaussée des bâtiments qui portent un magasin (P26) reçoit une vitrine et une enseigne : un pictogramme par catégorie dans l'atlas, plus un texte générique (« BOULANGERIE ») rastérisé sur CPU comme facade_atlas(). Banques : façade distincte, nom inventé.
3. HUD : la nouvelle police rend les accents et les étoiles « ★ ».
Acceptation : depuis la rue, on repère une pharmacie, une boulangerie, une banque. fps inchangés.
```

### P30 — Jour/nuit et météo

```text
Prompt P30 — ambiance. Périmètre : nouveau plugin src/world/, src/map/quality.rs, src/core.rs (TimeOfDay), src/vehicle/ (phares).
1. TimeOfDay : journée de 24 min, réglable dans l'inspecteur. Le soleil tourne et reste la seule lumière à ombre. Le ciel, le brouillard et l'ambiante sont interpolés par une fonction pure testée.
2. Nuit : fenêtres, vitrines et lampadaires émissifs ; phares de la voiture du joueur en deux spots sans ombre.
3. Pluie aléatoire : traits instanciés autour de la caméra, sol moins rugueux pour l'effet mouillé.
Acceptation : un cycle complet aube → nuit est crédible. ≥ 45 fps de nuit sous la pluie.
```

### P31 — Catalogue de véhicules et marques inventées

```text
Prompt P31 — véhicules. Périmètre : src/vehicle/, src/police/ (Handling), src/core.rs (VehicleKind, Handling), assets/models/cars/, assets/CREDITS.md.
1. Ne télécharge rien. Le dépôt n'a que 4 .glb du Car Kit Kenney. Demande-moi de retélécharger le pack et de te lister ses .glb, puis choisissons ensemble : sportive, SUV de luxe, voiture de course, taxi, camionnette, camion, ambulance (et une moto CC0 si j'en trouve une). ARRÊTE-TOI jusqu'à ma confirmation.
2. 5 à 6 marques fictives inventées, avec un nom et une couleur signature. Peintures : copies recolorées de colormap.png au démarrage (vérifie d'abord la zone de carrosserie de l'atlas).
3. VehicleTuning devient un composant Handling par modèle. La valeur de recel dépend de la rareté.
4. Voitures garées tirées selon le quartier : plus de luxe près des quais et de la place.
Acceptation : on reconnaît une supercar d'une camionnette à l'œil et au volant. fps ≥ 45 avec 80 voitures.
```

### P32 — Sensations de conduite et dégâts

```text
Prompt P32 — sensations. Périmètre : src/vehicle/, src/player/ (caméra), src/audio/, src/core.rs (VehicleHealth).
Lis playtests/<date>/notes.md (Étape 0) avant de régler la conduite.
1. Roues qui tournent et braquent (nœuds wheel-* des .glb). Roulis et tangage visuels de la scène enfant : la physique reste verrouillée.
2. Traces de pneus et fumée au frein à main. Caméra : champ de vision qui suit la vitesse, tremblement aux chocs. Klaxon.
3. VehicleHealth : fumée, puis feu, puis voiture inutilisable. La perte de santé est une fonction pure testée.
Acceptation : la conduite est notée ≥ 4/5 par l'humain. fps inchangés.
```

## M5 — Une ville vivante

### P33 — Minimap, carte, GPS

```text
Prompt P33 — minimap. Périmètre : src/hud/ (nouveau minimap.rs).
1. Carte (routes, eau, bâtiments) rastérisée sur CPU au démarrage dans une Image, comme facade_atlas(). Pas de seconde caméra.
2. Minimap ronde qui tourne avec le joueur : icônes garage, banques, magasins, commissariat, objectif, polices proches.
3. Touche M : carte plein écran, clic pour poser un point de passage. Itinéraire A* sur RoadGraph, tracé sur la minimap.
4. La distance du garage affichée en texte disparaît.
Acceptation : on trouve le garage et un point choisi avec la seule minimap. fps inchangés.
```

### P34 — Trafic

```text
Prompt P34 — trafic. Périmètre : nouveau plugin src/traffic/, src/core.rs (marqueur Traffic), src/vehicle/ (car-jacking).
1. 25 à 40 voitures civiles dans un anneau autour du joueur, qui apparaissent et disparaissent hors de vue (constantes en haut du plugin).
2. Conduite à droite (décalage d'un quart de largeur), sens uniques respectés, arrêt au rouge (ressource de P28), distance gardée avec la voiture de devant (lancer de rayon avian, lis l'API 0.8.0). Elles conduisent via VehicleInput et les fonctions pures de police/ai.rs.
3. Car-jacking : E près d'une voiture arrêtée sort le conducteur, crime CarJack.
4. Tests purs : voie choisie à un carrefour, règle d'arrêt.
Acceptation : un carrefour à feux fonctionne. Pas de bouchon permanent ni de voiture coincée sur 5 min. ≥ 45 fps.
```

### P35 — Piétons

```text
Prompt P35 — piétons. Périmètre : nouveau plugin src/npc/, assets/models/character/, assets/CREDITS.md.
1. Ne télécharge rien. Le dépôt n'a que texture-a.png. Indique-moi quelles autres textures ou quels personnages du pack Blocky Characters (CC0) récupérer. ARRÊTE-TOI jusqu'à ma confirmation.
2. Environ 40 piétons sur les trottoirs (bords de route décalés) et les footway de P26. Ils réutilisent le modèle animé de player/.
3. Ils fuient un véhicule rapide. Un piéton renversé est projeté et tombe : crime.
Acceptation : les rues du centre paraissent habitées. ≥ 45 fps.
```

### P36 — Audio vivant et radio

```text
Prompt P36 — audio. Périmètre : src/audio/, assets/sounds/, assets/music/, assets/CREDITS.md.
1. Ne télécharge rien. Indique-moi les sons CC0 (ambiance de ville jour et nuit, klaxon, pas, pluie) et 6 à 9 morceaux CC0 (OpenGameArt filtré CC0) pour 2 ou 3 stations de radio. ARRÊTE-TOI jusqu'à ma confirmation.
2. Ambiance selon TimeOfDay et la météo. Klaxons du trafic. Pas du joueur.
3. Radio en voiture, changement de station avec une touche, nom de la station affiché.
Acceptation : la ville s'entend sans la regarder. Rien ne sature.
```

## M6 — Monde libre, argent, lieux

### P37 — Monde libre et sauvegarde

```text
Prompt P37 — monde libre. Périmètre : src/session/, src/core.rs, src/hud/ (y compris le test de parcours des menus de hud/menu.rs).
La suppression dans core.rs est autorisée par PLAN2.md (architecture).
1. Retire le chrono, AppState::SessionEnd, SessionClock et le meilleur score. Mets à jour le test de parcours des menus.
2. Money persistant. Sauvegarde JSON (position, argent, heure, propriétés, véhicules du garage) sur le modèle de hud/settings.rs (parse, to_json), avec tests. Menu : Continuer, Nouvelle partie.
3. Le receleur passe des commandes : un modèle précis, avec une prime. Arrestation : perte d'un pourcentage de l'argent.
4. Télémétrie : session_end devient un échantillon périodique. Mets PLAYTEST.md à jour.
Acceptation : je quitte, je relance, « Continuer » me remet au même endroit avec le même argent.
```

### P38 — Intérieurs

```text
Prompt P38 — intérieurs. Périmètre : nouveau plugin src/interior/, assets/models/furniture/, assets/CREDITS.md.
1. Ne télécharge rien. Indique-moi les modèles du Kenney Furniture Kit (CC0) utiles et où les mettre. ARRÊTE-TOI jusqu'à ma confirmation.
2. Porte marquée sur la façade côté rue des lieux choisis. E → fondu → intérieur générique par type (magasin, banque, maison, garage), construit hors de la carte. Ressortir ramène devant la porte.
3. Le niveau de recherche continue à l'intérieur. Seuls les lieux marqués ont un intérieur.
Acceptation : j'entre et je sors d'un magasin et d'une banque sans bug de caméra ni de collision.
```

### P39 — Maison et garage du joueur

```text
Prompt P39 — propriétés. Périmètre : src/interior/, src/session/, src/hud/.
1. Planques à acheter, avec icônes sur la minimap. Dormir fait avancer l'heure et sauvegarde.
2. Le garage stocke N véhicules (modèle et peinture sauvegardés) et les fait réapparaître devant la porte.
Acceptation : j'achète une planque, j'y gare une supercar, je relance le jeu : elle est toujours là.
```

### P40 — Magasins, concession, carrosserie

```text
Prompt P40 — achats. Périmètre : src/interior/, src/session/, src/hud/ (menus d'achat), src/player/ (tenue).
1. Supérette (soins), vêtements (texture du personnage), concession (acheter une voiture fictive), carrosserie (repeindre fait retomber les étoiles si aucune police ne voit), armurerie fictive placée à la main (achats activés en P42).
2. Prix dans des constantes, logique d'achat pure et testée.
Acceptation : chaque magasin vend quelque chose. L'argent baisse et la sauvegarde le garde.
```

## M7 — Combat et police complète

### P41 — Santé, corps à corps, mort

```text
Prompt P41 — corps à corps. Périmètre : nouveau plugin src/combat/, src/core.rs (Health, Damage, CrimeKind), src/player/, src/npc/, src/hud/.
1. Health du joueur et des piétons, barre de vie au HUD.
2. Coups de poing et de pied avec les clips attack-melee-* et attack-kick-* de character.glb.
3. À 0 PV : clip die, bandeau « Hors service », fondu, réapparition à l'hôpital (point de P26), perte d'argent.
4. Frapper quelqu'un est un crime (Assault). Règles de dégâts pures et testées.
Acceptation : je frappe un piéton, il tombe, j'ai une étoile. Je meurs et je réapparais à l'hôpital.
```

### P42 — Armes à feu et visée

```text
Prompt P42 — armes. Périmètre : src/combat/, src/player/ (caméra par-dessus l'épaule), src/interior/ (armurerie), assets/models/weapons/, assets/sounds/, assets/CREDITS.md.
1. Ne télécharge rien. Propose les armes CC0 (Quaternius Ultimate Guns : pistolet, pistolet-mitrailleur, fusil à pompe) et les sons de tir CC0. ARRÊTE-TOI jusqu'à ma confirmation.
2. Clic droit pour viser (caméra épaule), clic gauche pour tirer, clips holding-*-shoot. Tir instantané par SpatialQuery : lis l'API d'avian 0.8.0 avant.
3. Éclair de bouche, impacts, munitions, roue des armes, tir depuis la voiture. Achat à l'armurerie.
Acceptation : je vise et je touche une cible à 20 m. Les munitions s'épuisent. ≥ 45 fps en fusillade.
```

### P43 — IA de combat

```text
Prompt P43 — IA de combat. Périmètre : src/npc/, src/police/, src/combat/, src/vehicle/.
1. Les piétons fuient les coups de feu.
2. À 3 étoiles ou plus, la police descend de voiture et tire (précision et cadence en constantes).
3. Une voiture à 0 PV (P32) explose : dégâts de zone, carcasse.
Acceptation : une fusillade avec la police est tendue mais gagnable. Les explosions blessent ce qui est proche.
```

### P44 — Police 5 étoiles

```text
Prompt P44 — 5 étoiles. Périmètre : src/police/ (dont rules.rs), src/core.rs (WantedLevel), src/hud/, assets/models/.
1. Ne télécharge rien. Propose un hélicoptère CC0 s'il en existe un. Sinon, on le génère (boîtes et rotor). ARRÊTE-TOI jusqu'à ma confirmation.
2. MAX_STARS = 5, règles pures étendues avec leurs tests.
3. Barrages sur le chemin A* à 3 étoiles. Hélicoptère avec projecteur (spot sans ombre) à 4 étoiles. Unités d'élite à 5 étoiles.
4. Zone de recherche tracée sur la minimap.
Acceptation : 5 étoiles sont très dures à semer, mais pas impossibles. ≥ 45 fps à 5 étoiles.
```

## M8 — Braquages et missions

### P45 — Braquage de magasin

```text
Prompt P45 — braquage de magasin. Périmètre : nouveau plugin src/mission/, src/interior/, src/combat/.
1. Viser le caissier : la caisse se remplit sur un chrono. L'alarme part après un délai aléatoire. Les étoiles dépendent du temps passé.
2. Fonctionne dans tous les magasins à intérieur. Règles pures testées (butin, alarme, étoiles).
Acceptation : un braquage dure 20 à 40 s et finit par une fuite.
```

### P46 — Braquage de banque

```text
Prompt P46 — braquage de banque. Périmètre : src/mission/, src/interior/, src/police/.
1. Plusieurs phases : entrée, otages maîtrisés, coffre percé sur un chrono, alarme, fuite à 3 étoiles minimum, gros butin.
2. Un braquage par banque et par jour de jeu. Phases en machine à états pure et testée.
Acceptation : le braquage complet se joue en 3 à 5 min, et l'échec est possible.
```

### P47 — Moteur de missions

```text
Prompt P47 — missions. Périmètre : src/mission/, assets/missions/*.json, src/hud/.
1. Étapes décrites en JSON : aller à, voler tel modèle, livrer, éliminer, semer la police, chrono. Lecteur testé.
2. Un PNJ donneur de mission, des marqueurs sur la minimap, des textes à l'écran.
3. 3 missions jouables, aux noms et personnages inventés.
Acceptation : les 3 missions se finissent. L'échec relance l'étape.
```

### P48 — Missions et mise en scène

```text
Prompt P48 — histoire. Périmètre : src/mission/, assets/missions/, src/player/ (caméra scriptée).
1. 3 missions de plus, qui forment un petit arc narratif à Libourne.
2. Caméra scriptée et sous-titres au début et à la fin des missions.
Acceptation : les 6 missions s'enchaînent et racontent une histoire.
```

### P49 — Activités annexes

```text
Prompt P49 — activités. Périmètre : src/mission/, src/hud/ (téléphone).
1. Courses de rue chronométrées dans la bastide (record sauvegardé), livraisons et taxi.
2. Téléphone simplifié : des contacts qui proposent les missions et les activités.
Acceptation : 3 activités rejouables, chacune payée selon la performance.
```

### P50 — Perf, playtest n°3, v2.0.0

```text
Prompt P50 — livraison 2.0. Périmètre : constantes de réglage, docs/, README.md, tools/package.sh, Cargo.toml (version).
1. Passe de perf sur l'Iris Xe avec trafic, piétons, nuit et pluie. Coupe dans Quality::Low si besoin.
2. Après le playtest n°3 (PLAYTEST.md adapté au monde libre) et R4 : applique les réglages que je valide.
3. Version 2.0.0, README à jour, archive testée dans un dossier vierge. Bilan dans PROGRESS.md par rapport à PLAN2.md.
Acceptation : ≥ 45 fps de moyenne en partie réelle. L'archive se lance sur une machine propre.
```
