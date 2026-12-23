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

---

# Phase 3 — mieux que GTA-Times-Square (P51 à P80)

Plan détaillé : `docs/PLAN3.md`. Chaque bloc ci-dessous résume le prompt ; les valeurs de réglage et les pièges vérifiés dans la source sont dans PLAN3.md, à la section du même numéro. Mêmes règles que les phases 1 et 2 : une session par prompt, R1 à R5 réutilisables.
- **Banc** : chaque prompt lance `cargo run -p game --release -- --bench --no-vsync` et **note** les fps et les draw calls, en Moyenne et (à partir de P56) en Haute. Depuis le 19/12/2026, aucun seuil n'est bloquant (CLAUDE.md §8).
- **Règle « ville »** (CLAUDE.md §7) : aucune coordonnée ni aucun nom de lieu en dur dans le code. Le grep de vérification donne au plus 57 lignes jusqu'à P54, puis `DEFAULT_CITY` seul à partir de P55.
- **Code du dépôt GTA-Times-Square** (MIT, commit `46247fd`) : les prompts qui s'en servent le clonent en lecture seule, hors du projet :
  `[ -d /tmp/gta-ts ] || git clone https://github.com/pattssun/GTA-Times-Square /tmp/gta-ts; git -C /tmp/gta-ts checkout 46247fd`
  Notice MIT dans `assets/CREDITS.md`, fichier d'origine cité dans la doc du module porté. Jamais leurs assets, ni leurs noms de marques, ni « WASTED » ou « BUSTED ».
- Marques, enseignes et noms : toujours inventés par nous.

**Étape 0 (humain, avant P51).** Donne « OK merge » pour la branche `outil-manette-telephone`, puis pour `phase3-plan`, dans cet ordre.

## M9 — Manette de nouvelle génération

### P51 — Entrées unifiées

```text
Prompt P51 — entrées unifiées. Périmètre : nouveau plugin src/input/, src/core.rs (si besoin, signalé), tous les modules qui lisent KeyCode ou MouseButton en direct (signalé), src/session/telemetry.rs, README.md (contrôles).
1. Une table d'actions unique (id, touches, boutons souris, boutons manette, libellé) et une ressource d'état avec des axes analogiques : déplacement, regard, braquage, accélérateur, frein.
2. Remplace toutes les lectures directes de KeyCode et MouseButton des modules par la table. Au clavier, le jeu ne doit pas changer.
3. Manette physique : gilrs est déjà compilé par Bevy, lis bevy_gilrs-0.20.1 et bevy_input avant. Zone morte radiale 0,16 avec remise à l'échelle ; gâchettes : zone morte 0,06, appui à 0,3 ; stick droit vers le regard à 1000 px/s, Y ×0,68, courbe 1,8. VehicleInput reçoit les vrais axes (le contrat ne change pas). Le dernier appareil utilisé choisit les icônes d'aide.
4. Conflit sur R : R recharge à pied avec une arme (P71). Le déblocage (rescue dans vehicle/mod.rs, unstuck_R dans la télémétrie) passe sur une autre touche, notée dans la table et dans le README.
5. Tests : zone morte, courbe, table sans doublon de touche dans un même contexte.
Acceptation : tout se joue au clavier comme avant. Une manette Xbox ou PlayStation conduit en analogique et fait marcher le joueur. Détails : PLAN3.md § P51.
```

### P52 — Relais téléphone v2

```text
Prompt P52 — relais téléphone. Périmètre : tools/phone_pad.py, tools/test_phone_pad.py, nouveau tools/phone/, src/input/ (réception UDP), README.md (section manette).
1. Sors la page PAGE de phone_pad.py vers tools/phone/ (index.html, phone.js), adaptée au nouveau protocole. P53 refait son design.
2. HTTPS : certificat auto-signé créé par openssl (sous-processus), avec les IP du réseau local, refait quand l'IP change. Code d'appairage de 8 caractères, gardé entre deux lancements.
3. Un seul téléphone à la fois : le plus récent gagne, l'ancien reçoit « remplacé ». Seuls les fichiers statiques de tools/phone/ sont servis. Valeurs bornées, noms d'actions en liste blanche.
4. Relais vers le jeu en UDP sur 127.0.0.1 uniquement, paquets JSON numérotés. Côté jeu : std::net::UdpSocket non bloquant et serde_json, aucun crate. Un paquet plus vieux que le dernier reçu est ignoré ; tout est relâché après 450 ms sans paquet.
5. Supprime la voie uinput et la règle udev. QR dans le terminal avec qrencode s'il est installé (donne-moi la commande apt), sinon l'URL.
6. Tests Python mis à jour ; tests Rust du décodage et de l'ordre des paquets.
Acceptation : le téléphone se connecte en HTTPS avec le code, le joystick déplace le joueur en analogique, couper le Wi-Fi du téléphone relâche tout en moins de 0,5 s. `ss -ulpn` montre que le jeu n'écoute que sur 127.0.0.1. Détails : PLAN3.md § P52.
```

### P53 — Page téléphone v2, le design

```text
Prompt P53 — page téléphone. Périmètre : tools/phone/ (index.html, phone.css, phone.js, tilt.js), tools/phone_pad.py (liste blanche), assets/CREDITS.md.
0. Clone le dépôt de référence (commande en tête de la phase 3) et lis phone/phone.js, phone/tilt.js et phone/index.html. Tu peux porter leur logique : notice MIT dans assets/CREDITS.md, fichier d'origine cité en tête de nos fichiers. Le design est le nôtre : icônes, couleurs, textes en français.
1. Surface toujours en paysage, qui tourne seule si le téléphone est verrouillé en portrait. Barre du haut : réglages, ping, vie, étoiles, km/h, pause. Vie, étoiles et km/h restent vides jusqu'à P54.
2. À pied : stick flottant analogique (sprint au-delà de 1,5 fois l'anneau), zone de regard dont le gain suit la vitesse du glissé, boutons Tir, Viser, Monter, Frapper, Soins, pastille d'arme. Seulement les actions qui existent : Sauter vient en P68, Recharger et la roue en P71.
3. En voiture : inclinaison (zone morte 2,5°, braquage complet à 34, 25 ou 17° selon Calme, Normal ou Vif, sans boussole, angle de repos réappris doucement), dessin du volant avec horizon, glissé en secours. Gaz à droite ; Frein puis marche arrière, et frein à main, à gauche ; Sortir ; Klaxon.
4. Menu, titre et mort : croix, onglets, Valider, Retour. Jusqu'à P54, le mode se choisit à la main dans la barre du haut.
5. Réglages en localStorage : vitesse du regard, braquage, inclinaison ou glissé, inversion, vibration. Wake lock, plein écran, garde contre le geste « retour » de Safari, aides de la première minute. Palette sombre, accent ambre.
Acceptation : sur Android et sur iPhone, la voiture se conduit à l'inclinaison après autorisation, chaque mode montre ses boutons, les réglages survivent au rechargement de la page. Détails : PLAN3.md § P53.
```

### P54 — Retour du jeu vers le téléphone, appairage en jeu

```text
Prompt P54 — retour du jeu. Périmètre : src/input/, src/hud/ (panneau d'appairage, messages), tools/phone_pad.py, tools/phone/.
1. Le jeu envoie son état en UDP au relais à chaque changement, au plus toutes les 60 ms et au moins une fois par seconde : mode (titre, menu, pied, voiture, mort), vie, étoiles ; km/h et « peut sortir » en voiture ; arme, munitions et « peut monter » à pied ; mot affiché à la mort. Le relais le renvoie dans la réponse au POST.
2. Vibrations : choc 20 + km/h ms (au plus 140, au-dessus de 8 km/h), mort [180, 70, 180], tir 12 ms, plus de 3 dégâts 35 ms. Les mêmes partent vers la manette physique (GamepadRumbleRequest : lis bevy_gilrs-0.20.1 avant).
3. Le téléphone change de disposition selon le mode reçu ; le choix à la main de P53 reste en secours. Ping mesuré toutes les 2 s.
4. Messages « Téléphone connecté » et « Téléphone déconnecté ». Touche K : panneau avec l'URL et le code. Un QR en jeu demande le crate qrcode : demande-moi l'accord, sinon texte seul.
5. Tests : encodage de l'état, limiteur de débit, règles de vibration.
Acceptation : en montant en voiture, le téléphone passe seul en mode volant ; un choc fait vibrer un Android ; la vie et les étoiles du téléphone suivent le HUD. Détails : PLAN3.md § P54.
```

## M10 — Ville interchangeable et rendu « carte postale »

### P55 — Profil de ville

```text
Prompt P55 — profil de ville. Périmètre : nouveau assets/cities/libourne.json, crates/mapgen/ (main.rs, projection.rs, osm.rs et tests), tools/fetch_data.sh, src/core.rs (ressource City, signalée), les 21 fichiers listés dans PLAN3.md « Préparer le changement de ville », nouveau docs/CHANGER_DE_VILLE.md.
C'est un refactor : le jeu ne doit pas changer.
1. Profil lu par serde : id, nom affiché, pays, play_bbox, data_bbox, origine, place d'apparition, garage et hôpital (lat/lon), buildings_source ("bdtopo"), raw_dir, missions_dir, attribution, endroits du banc, circuit de course, planques, enseignes inventées à saveur locale (BANQUE BASTIDE, CAISSE DORDOGNE, ARMURERIE DE LA BASTIDE). Champs réservés, vides : facade_style (P65), horizon et horizon_bbox (P66), title_shots (P77). Une zone invalide est refusée avec un message clair.
2. --city=<id> pour le jeu et pour mapgen, sinon DEFAULT_CITY = "libourne", seul endroit du code qui nomme la ville. mapgen --city libourne --print-bbox donne la zone à tools/fetch_data.sh <ville>.
3. Une seule fonction donne le chemin de la carte : elle remplace les libourne.json en dur du code et des tests. Banc, circuit de course, planques et enseignes lisent le profil ; les tests prennent des noms neutres.
4. docs/CHANGER_DE_VILLE.md : copier le profil, récupérer les données, lancer mapgen, réécrire missions et planques, choisir la source des hauteurs hors de France, mettre à jour l'attribution.
Acceptation : cargo run -p mapgen --release puis git diff --exit-code assets/map (carte identique octet pour octet). Le jeu et le banc sont inchangés. Le grep « ville » ne trouve que DEFAULT_CITY. Détails : PLAN3.md § P55.
```

### P56 — Chaîne HDR et étalonnage

```text
Prompt P56 — HDR et étalonnage. Périmètre : src/map/quality.rs, src/world/, src/player/ (caméra), src/hud/ (options), nouveau assets/shaders/.
1. Lis dans la source 0.20.1 : Hdr (bevy_camera), Tonemapping::AgX (vérifie que la feature tonemapping_luts est active), Bloom, ContrastAdaptiveSharpening, Vignette, ColorGrading. Caméra HDR, tonemapping AgX.
2. ColorGrading selon l'heure, trois points clés interpolés par une fonction pure testée : nuit (exposition 1,06, saturation 1,16, contraste 1,10, bloom 0,32), coucher (1,13 ; 1,12 ; 1,10 ; 0,28), jour (1,30 ; 1,10 ; 1,10 ; 0,15).
3. Une seule passe plein écran à nous, en WESL (lis l'exemple post_processing de la v0.20.1) : ombres teintées bleu et hautes lumières chaudes (ColorGradingSection n'a pas de teinte), grain (Bevy n'en a pas), flou activable pour la pause de P77. Elle lit main_pass_viewport, pour la résolution dynamique de P80.
4. Qualités Haute et Ultra ajoutées, Haute par défaut. Basse et Moyenne gardent leur rendu actuel.
Acceptation : captures avant et après aux endroits du banc, à midi, au coucher, la nuit et sous la pluie (--hour=, --rain). Les phares et les enseignes « bavent » au bloom. Détails : PLAN3.md § P56.
```

### P57 — Lumière et ombres

```text
Prompt P57 — lumière et ombres. Périmètre : src/map/quality.rs, src/world/, src/player/ (caméra), assets/ (HDRI si choisi), assets/CREDITS.md.
1. Ombres en 3 ou 4 cascades jusqu'à environ 230 m, carte de 4096 en Ultra.
2. SSAO en Haute et Ultra : elle exige DepthPrepass et NormalPrepass, et Bevy l'ignore si le MSAA est actif (vérifié dans la source 0.20.1). Passe à Msaa::Off avec TAA ou SMAA. Vérifie que le TAA ne laisse pas de traînées sur nos matériaux maison.
3. Carte d'environnement, à choisir avec moi au début : soit Atmosphere et AtmosphereEnvironmentMapLight (ce ciel remplace celui de P30, sky_at, qui pilote nuit, pluie et brouillard), soit un HDRI Poly Haven CC0 et GeneratedEnvironmentMapLight (garde notre ciel ; ARRÊTE-TOI, je le télécharge).
4. DistanceFog plus chaud vers le soleil (directional_light_color). En Ultra : VolumetricFog et rayons de soleil au coucher.
Acceptation : coins de rue et dessous des voitures assombris, ombres jusqu'au bout de la rue, reflets du ciel sur les vitres. Captures et fps notés. Détails : PLAN3.md § P57.
```

## M11 — Voitures générées par le code

Port en Rust du générateur du dépôt (`src/vehicles/body.js`, `details.js`, `specs.js`, `supercar_v2.js`, `index.js`). Fonctions pures sans Bevy dans `src/vehicle/body/`, qui sortent des `MeshData` (`map/geometry.rs`). Fiches de proportions en JSON dans `assets/vehicles/`, modifiables sans recompiler.

### P58 — Carrosserie

```text
Prompt P58 — carrosserie générée. Périmètre : nouveau src/vehicle/body/, nouveau assets/vehicles/*.json, src/main.rs et src/hud/ (mode --showroom), assets/CREDITS.md.
0. Clone le dépôt de référence (commande en tête de la phase 3) et lis src/vehicles/body.js (buildBody, creaseNormals), specs.js et supercar_v2.js. La notice MIT est dans assets/CREDITS.md depuis P53 (ajoute-la si elle manque) ; cite le fichier d'origine dans la doc du module.
1. Fiche de proportions (environ 35 nombres) en JSON pour nos 10 types : citadine, berline, berline sportive, SUV, SUV de luxe, course, taxi, police, camionnette, camion. Validée au chargement : une valeur hors limites est refusée avec un message clair. Leurs fiches servent de départ ; camionnette, camion et SUV de luxe sont à créer. Jamais leurs noms de marques.
2. Fonctions pures vers MeshData : courbes de profil, demi-coupe d'environ 25 points, stations aux endroits critiques puis tous les 8,5, 20 ou 55 cm (3 niveaux de détail), passages de roue découpés par un cercle, reflet de l'autre moitié, quads classés peinture, vitre, garniture ou feux, arêtes vives au-delà d'environ 25°.
3. Camionnette : toit long et haut. Camion : cabine sur la même surface, plus une caisse en boîte.
4. cargo run -p game --features dev -- --showroom : les 10 types côte à côte, sur un plateau qui tourne.
5. Tests : symétrie, dimensions de la fiche tenues à 1 cm près, roue dans son passage avec du jeu, aucun triangle dégénéré, nombre de triangles borné par niveau.
Acceptation : au showroom, de jour, chaque type se reconnaît à sa silhouette et a l'air d'une vraie voiture (jugé par moi). En jeu, les Kenney sont encore là. Détails : PLAN3.md § P58.
```

### P59 — Détails, habitacle, portes et roues

```text
Prompt P59 — détails des voitures. Périmètre : src/vehicle/body/, assets/vehicles/, mode --showroom.
0. Relis src/vehicles/details.js (buildCar, buildWheel) dans le clone du dépôt de référence. La notice MIT est en place depuis P53 ; cite le fichier d'origine.
1. Roues : pneu avec flanc, jante à 5, 6 ou 10 branches, disque et étrier, rayon tiré de la fiche. Pièces à part, prêtes pour les entités Wheel de vehicle/visual.rs.
2. Feux posés sur la surface : phares, feux arrière, stop, recul, clignotants, chacun avec son emplacement de matériau pour P61. Calandre, plaques au format inventé, échappements, poignées, rétroviseurs, essuie-glaces, lignes de portes au niveau détaillé.
3. Habitacle : tableau de bord, volant, sièges. Portes avant découpées au montant central, en pièces à part avec leur charnière (pour P74).
4. Police : rampe de gyrophares et livrée générique « POLICE » (CLAUDE.md §9). Taxi : enseigne de toit.
5. Tests : 4 roues, 2 portes et tous les emplacements de feux pour chaque type ; charnière sur le bord avant de la porte.
Acceptation : au showroom, une touche ouvre les portes sur leur charnière, on voit le volant par la vitre, police et taxi se reconnaissent. Détails : PLAN3.md § P59.
```

### P60 — Matériaux, niveaux de détail, remplacement des Kenney

```text
Prompt P60 — voitures générées en jeu. Périmètre : src/vehicle/ (model.rs, catalog.rs, paint.rs, visual.rs, parked.rs, body/), src/traffic/, src/police/, src/interior/ (concession, garage), src/mission/, assets/models/cars/ (supprimé), assets/CREDITS.md.
1. Matériaux : peinture vernie (clearcoat et clearcoat_perceptual_roughness de StandardMaterial 0.20), métallisée ou non selon la fiche ; vitre teintée, chrome, caoutchouc, plastique ; feux émissifs éteints par défaut. repaint (paint.rs) adapté aux nouvelles pièces, palette limitée.
2. Niveaux de détail avec VisibilityRange (bevy_camera 0.20.1) : détaillé à moins de 20 m, moyen à moins de 66 m, simple au-delà. Maillages générés une fois par type et par niveau au chargement, puis partagés.
3. CarModel (chemin glTF, boîte, échelle) est remplacé par les dimensions de la fiche. Colliders mesurés sur la fiche. Les entités Wheel sont créées par nous, plus par les nœuds glTF wheel-*.
4. Supprime assets/models/cars/ et sa ligne dans CREDITS.md. Toutes les voitures du jeu (garées, trafic, police, missions, concession, garage) passent par le générateur.
Acceptation : en jeu, les roues tournent et braquent, les couleurs varient, aucun Kenney n'est visible. Banc avec le trafic plein noté avant et après, triangles visibles notés. Détails : PLAN3.md § P60.
```

## M12 — La nuit, la ville et ses détails

### P61 — La nuit en vraie lumière

```text
Prompt P61 — lumières de nuit. Périmètre : src/world/, src/map/props.rs (lampadaires), src/vehicle/ (feux), src/police/ (gyrophares), src/traffic/.
1. Réserve de 24 lumières ponctuelles et 32 spots, réattribués à chaque image aux sources les plus proches, avec un fondu : aucune n'apparaît d'un coup. Choix des sources en fonction pure testée.
2. Lampadaires au sodium (0xffb469). Halos en quads instanciés : cœur, halo, voile qui grandit dans le brouillard.
3. Sur toutes les voitures, par les emplacements de feux de P59 : phares, stop au freinage, recul, warnings, clignotants du trafic.
4. Gyrophares qui éclairent la route et les façades en couleur. Faisceaux visibles sous la pluie.
Acceptation : de nuit (--hour=22), flaques de lumière orange sous les lampadaires, feux stop au freinage, gyrophares qui colorent les façades. fps notés. Détails : PLAN3.md § P61.
```

### P62 — Enseignes, néons et écrans

```text
Prompt P62 — néons et écrans. Périmètre : src/map/shops.rs, src/map/facade.rs, src/map/props.rs, assets/cities/libourne.json (lecture du pays).
1. Émissifs plus forts que le blanc, pour que le bloom de P56 les prenne.
2. Néons choisis par tag OSM et par le pays du profil : croix de pharmacie verte animée en FR, néons de bars, marquise de cinéma.
3. Panneaux d'affichage et abribus : pubs inventées, rastérisées sur CPU comme facade_atlas(), qui tournent toutes les 4 à 9 s par décalage d'UV, sans redessin.
4. Lumière colorée sur la chaussée et taches de lumière des vitrines sur le trottoir.
Acceptation : de nuit, la croix de pharmacie s'anime, les pubs changent, le trottoir prend la couleur des vitrines. Toutes les marques sont inventées. Détails : PLAN3.md § P62.
```

### P63 — Route mouillée et pluie v2

```text
Prompt P63 — pluie v2. Périmètre : src/map/roads.rs (matériau de route), src/world/ (météo), src/vehicle/ (gerbes, peinture mouillée, adhérence), assets/shaders/.
1. Flaques : masque de bruit dans un ExtendedMaterial pour la route (lis bevy_pbr 0.20.1), avec la même fonction côté CPU pour savoir si une roue est dans une flaque.
2. Reflets : traînées verticales étirées sous chaque source de lumière. En Ultra, SSR seulement si le rendu différé marche : la source 0.20.1 impose #[require(DepthPrepass, DeferredPrepass)], et le matériau de route doit passer en différé. Sinon, les traînées seules.
3. Peinture mouillée : vernis plus brillant, saleté qui ressort. Ronds de pluie au sol, gerbes derrière les voitures au-dessus de 40 km/h.
4. La pluie arrive en 6 s, le sol mouille en 25 s et sèche en 60 s (fonction pure testée). Adhérence ×0,85 sur sol mouillé.
Acceptation : la nuit sous la pluie (--hour=22 --rain), les lumières se reflètent en traînées sur la route et la voiture glisse un peu plus. Détails : PLAN3.md § P63.
```

### P64 — Détails de rue

```text
Prompt P64 — détails de rue. Périmètre : src/map/ (roads.rs, props.rs, nouveau decals.rs), crates/mapgen/ (si un tag manque), assets/textures/, assets/models/props/, assets/CREDITS.md.
1. Ne télécharge rien. Propose les textures ambientCG CC0 (fissures, rustines, taches d'huile, plaques d'égout, grilles) et, si besoin, des tables et chaises CC0 (Kenney Furniture Kit), et où les mettre. ARRÊTE-TOI jusqu'à ma confirmation.
2. Décalques : lis ForwardDecal et ClusteredDecal dans la source 0.20.1, choisis, puis pose-les le long des routes avec une graine déterministe.
3. Marquages usés dans le shader de route. Sacs-poubelles et affiches.
4. Terrasses (tables, chaises, parasols) devant les cafés et restaurants OSM.
Acceptation : la chaussée n'est plus uniforme, les terrasses sont devant les bons commerces. fps notés. Détails : PLAN3.md § P64.
```

### P65 — Façades v3

```text
Prompt P65 — façades v3. Périmètre : src/map/facade.rs, src/map/ (matériau de façade), assets/shaders/, assets/cities/libourne.json (facade_style).
1. Fenêtres à pièce en profondeur (« interior mapping ») dans un ExtendedMaterial : plafonnier, rideaux, télé qui clignote la nuit. Pièces générées, rien à télécharger.
2. Volets, balcons en fer forgé, vitrines en creux : options du champ facade_style du profil, réglées pour Libourne.
3. Choix des options par bâtiment avec une graine, en fonction pure testée.
Acceptation : en marchant, les fenêtres ont de la profondeur ; de nuit, quelques télés clignotent. Changer facade_style change le style sans toucher au code. Détails : PLAN3.md § P65.
```

### P66 — Horizon et lointain

```text
Prompt P66 — horizon. Périmètre : crates/mapgen/, tools/fetch_data.sh, data/raw/horizon_*.json (écrits par le script), assets/cities/libourne.json (horizon, horizon_bbox), assets/map/, src/map/, src/map/quality.rs.
1. horizon_bbox dans le profil, environ 1 km plus large que data_bbox. tools/fetch_data.sh --horizon ne récupère que l'anneau extérieur, dans des fichiers à part. Les fichiers bruts de la zone de jeu ne changent pas : tout récupérer de nouveau ferait bouger magasins, routes et missions.
2. mapgen écrit les bâtiments lointains en boîtes simplifiées, dans un bloc à part de la carte. Le reste de la carte reste identique : vérifie-le par un diff.
3. Le jeu les dessine en instances. Relief en silhouette, décrit par le champ horizon du profil (Libourne : les coteaux à l'est). La nuit, un nuage de points pour les lumières lointaines.
4. Cellules LOD avec 24 m d'hystérésis. Brouillard repoussé à environ 600 m.
Acceptation : depuis les quais, on voit une ville au loin et plus un vide ; de nuit, des lumières lointaines. fps notés. Détails : PLAN3.md § P66.
```

## M13 — Personnages, armes et sensations

### P67 — Personnages réalistes CC0

```text
Prompt P67 — personnages. Périmètre : src/player/, src/npc/, src/police/ (modèles), src/combat/ (clips), src/mission/ (scènes), src/core.rs (Pose, si besoin, signalé), assets/models/characters/, assets/CREDITS.md.
1. Ne télécharge rien. Propose des personnages et une bibliothèque d'animations CC0 (par exemple Quaternius Universal Animation Library). Je vérifie la licence sur la page et je télécharge. ARRÊTE-TOI jusqu'à ma confirmation.
2. Avant de remplacer quoi que ce soit : table de correspondance entre chaque Pose de core.rs, chaque clip Kenney utilisé (joueur, combat P41 à P43, police, voyous, piétons, scènes des missions) et un clip du nouveau pack. Montre-la-moi.
3. Héros et plus de 10 variantes de piétons, échelle aléatoire (hauteur ×0,965 à 1,035, largeur ×0,95 à 1,05). Lis l'API d'animation glTF de Bevy 0.20.1 avant.
4. Coût selon la distance : modèle animé jusqu'à 46 m, puis foule instanciée ; animation mise à jour toutes les 1, 2 ou 3 images ; ombre de contact au-delà de 22 m.
Acceptation : plus aucun personnage « blocky ». Marcher, frapper, tirer, mourir, conduire et les scènes ont tous leur animation. fps notés avec la foule. Détails : PLAN3.md § P67.
```

### P68 — Animation procédurale

```text
Prompt P68 — animation procédurale. Périmètre : src/player/, src/npc/, src/input/ (action Sauter), tools/phone/ (bouton Sauter).
1. Marche 1,5, trot 3,4 et sprint 6,4 m/s, mélangés selon la vitesse. Appui bref sur Shift : bascule le trot ; Shift maintenu : sprint.
2. IK à deux os écrite par nous (bevy_animation 0.20.1 n'en a pas) : pieds posés au sol, pied replacé au-delà de 8,5 cm ou 0,5 rad.
3. Inclinaison dans les virages (±0,26), buste qui suit la visée, recul, sursaut et chute selon la direction du coup.
4. Saut visuel (gravité 24, bond de 0,5 m) : la physique reste plate. Une ligne dans la table de P51 et un bouton Sauter sur le téléphone.
5. Tests : solveur IK, règle du pas.
Acceptation : les pieds ne glissent plus, le personnage se penche dans les virages, le saut marche au clavier, à la manette et au téléphone. Détails : PLAN3.md § P68.
```

### P69 — Caméra et visée v2

```text
Prompt P69 — caméra v2. Périmètre : src/player/ (caméra, feel.rs), src/input/ (action Vue).
1. Ressorts critiquement amortis (fonction pure testée) à la place des lissages actuels. Reprends fov_for_speed et shake_offset (player/feel.rs).
2. En voiture : FOV de 57° plus jusqu'à 7° en courbe en S, recul de 0,3 m à l'accélération, rapprochement de 0,5 m au freinage, recentrage après 1 s sans souris, vue arrière.
3. À pied : épaule à 4,0 m et 0,55 m, FOV 58° ; en visée 2,3 m et 0,9 m, FOV 46°. Contournement des murs (±0,8 rad).
4. Première personne sur V : à pied, et en voiture depuis le siège conducteur (habitacle de P59).
Acceptation : la caméra ne saute plus ; la vue intérieure montre le volant et le tableau de bord. La lunette et la visée aux organes de visée viennent en P71. Détails : PLAN3.md § P69.
```

### P70 — Armes générées par le code

```text
Prompt P70 — armes générées. Périmètre : nouveau src/combat/model/, src/combat/ (remplacement des cuboïdes de P42), mode --showroom, assets/CREDITS.md.
0. Clone le dépôt de référence (commande en tête de la phase 3) et lis src/characters/guns.js. La notice MIT est dans assets/CREDITS.md depuis P53 (ajoute-la si elle manque) ; cite le fichier d'origine dans la doc du module.
1. Formes de base en fonctions pures vers MeshData : profil extrudé avec chanfrein exact, section extrudée le long du canon, tubes, pièces tournées, rail à crans, bague striée.
2. Repère commun : canon vers l'avant, poignée et détente au même point pour toutes les armes. Points nommés : prise de la main droite, garde-main (main gauche, IK de P68), bouche du canon, œil.
3. Pièces séparées : corps, glissière ou culasse, chargeur, organes de visée. Usure : arêtes chanfreinées éclaircies en couleur de sommet. Matériaux : polymère, acier bruni, alu, bois.
4. 8 modèles génériques sans marque : couteau, pistolet, pistolet-mitrailleur, fusil à pompe, fusil d'assaut, fusil de précision à lunette, lance-roquettes et sa roquette, grenade. Les trois armes de P42 prennent leur nouveau modèle en jeu.
5. Tests : poignée au même point, bouche devant, pièces présentes pour chaque arme à feu, nombre de triangles borné, aucun triangle dégénéré.
Acceptation : au --showroom, un râtelier montre les 8 armes. En jeu, pistolet, pistolet-mitrailleur et fusil à pompe ont leur nouveau modèle en main. Détails : PLAN3.md § P70.
```

### P71 — Arsenal v2

```text
Prompt P71 — arsenal v2. Périmètre : src/combat/ (rules.rs, WEAPONS), src/player/ (visée, lunette), src/input/ (Recharger, roue), tools/phone/ (Recharger, appui long), src/interior/ (armurerie), src/session/ (sauvegarde), src/hud/.
1. 8 armes : poings, couteau, pistolet, pistolet-mitrailleur, fusil à pompe, fusil d'assaut, fusil de précision, lance-roquettes (39 m/s, rayon 8 m), grenades (15 m/s, mèche de 2,6 s, rebonds). Règles pures testées.
2. Recul (montée permanente plus à-coup qui retombe), rechargement sur R (table de P51), tir à la tête au-dessus de 1,5 m. Marqueur d'impact 0,15 s, recul de la cible. Les explosions poussent les voitures et secouent l'écran jusqu'à 45 m.
3. Roue des armes sur Q à pied, avec ralenti ×0,2 (Q reste la radio en voiture). Téléphone : bouton Recharger, appui long sur la pastille d'arme pour la roue.
4. Modèles de P70 animés : la glissière recule au tir, le chargeur sort au rechargement, la main gauche tient le garde-main. Lunette du fusil de précision : FOV 11°, sensibilité ×0,2. En première personne, la visée suit les organes de visée.
5. Armurerie et sauvegarde étendues aux nouvelles armes.
Acceptation : chaque arme a son recul et son rechargement ; la roue ralentit le temps ; une roquette pousse une voiture et la fait exploser. Détails : PLAN3.md § P71.
```

### P72 — Particules v2

```text
Prompt P72 — particules v2. Périmètre : src/combat/ (tirs, impacts, nouveau module de particules), src/vehicle/explosion.rs, src/vehicle/visual.rs.
1. Une réserve de particules instanciées : même maillage et même matériau, donc regroupées par Bevy. Étends l'approche de vehicle/visual.rs et explosion.rs. Un crate de particules : seulement avec mon accord.
2. Impacts selon la surface : métal (étincelles), verre (éclats et décalque de fissure), béton, asphalte.
3. Éclair de bouche en étoile, avec traînée, lueur et lumière de 70 ms. Traceurs à 300 m/s depuis la bouche du canon (P70).
4. Explosion complète : lumière, boule de feu, étincelles, gravats, poussière, fumée, brûlure au sol pendant 90 s. Fumée derrière les roquettes, traits de vitesse.
Acceptation : une fusillade et une explosion ont l'air réelles. Draw calls notés en pleine fusillade. Détails : PLAN3.md § P72.
```

### P73 — Conduite v3

```text
Prompt P73 — conduite v3. Périmètre : src/vehicle/ (physique, Handling), src/police/ai.rs, src/traffic/, src/audio/ (moteur), src/input/.
1. Modèle « bicyclette » : force de pneu peak·sin(1,4·atan(14α)) et transfert de charge. Les rotations X et Z restent verrouillées (CLAUDE.md §7).
2. Braquage limité selon la vitesse : verrou complet en 0,17 s au pas, en 0,75 s à 150 km/h. Contrôle de traction, aide au lacet au-delà de 5°, frein à main qui laisse 0,4 d'adhérence à l'arrière. Stick en |x|^1,5 ; l'inclinaison du téléphone arrive analogique. L'adhérence ×0,85 sur sol mouillé (P63) est gardée.
3. Son de moteur : 5 rapports virtuels, coupure de 85 ms au passage, seulement pour les 6 voitures les plus proches.
4. Police et trafic conduisent avec le même modèle (VehicleInput). Règle de nouveau police/ai.rs et traffic/, avec un test de poursuite au banc.
5. Tests : fonctions pures de pneu et de braquage.
Acceptation : la voiture dérape de façon contrôlable, la police tient toujours une poursuite, et je note la conduite au moins 4/5. Détails : PLAN3.md § P73.
```

### P74 — Monter en voiture, mis en scène

```text
Prompt P74 — entrée en voiture. Périmètre : src/player/ (monter, descendre), src/vehicle/ (portes), src/npc/ (conducteur éjecté), src/traffic/, src/police/rules.rs.
1. Marcher jusqu'à la porte, l'ouvrir, s'asseoir, la fermer : 2,6 à 2,9 s. Un nouvel appui raccourcit. Machine à états pure et testée.
2. La porte tourne sur sa charnière de P59, à la montée comme à la descente.
3. Car-jacking : le conducteur est éjecté et fuit. On réutilise CrimeKind::CarJack (au moins 1 étoile, police/rules.rs).
Acceptation : je vole une voiture du trafic, le conducteur sort et s'enfuit, la porte se ferme derrière moi ; un double appui reste rapide. Détails : PLAN3.md § P74.
```

## M14 — Interface et mise en scène

### P75 — HUD v2

```text
Prompt P75 — HUD v2. Périmètre : src/hud/ (dont minimap/), src/input/ (icônes selon l'appareil), crates/mapgen/ (export des quartiers OSM s'il manque).
1. Tailles en unités d'écran (vh) : lis bevy_ui 0.20.1 avant.
2. Minimap rectangulaire en bas à gauche, qui tourne avec le joueur, barre de vie dessous. Arme et munitions en haut à droite. Étoiles blanches qui clignotent en gris quand on n'est pas vu.
3. Rue et quartier en bas à droite, 5 s à chaque changement, avec notre propre typographie. Le quartier vient d'OSM (place=neighbourhood ou quarter), sinon du profil.
4. Messages de 1,6 s ; sous-titres de 1,2 s plus 0,34 s par mot, entre 2,2 et 8 s (fonction pure testée). Vignette de dégâts. Icônes d'aide selon le dernier appareil utilisé.
Acceptation : le HUD reste lisible en 1080p comme en 4K ; la rue s'affiche quand on change de rue. Détails : PLAN3.md § P75.
```

### P76 — Mort et arrestation mises en scène

```text
Prompt P76 — mort et arrestation. Périmètre : src/combat/ (mort), src/police/ (arrestation), src/hud/, src/audio/, src/map/quality.rs (ColorGrading), src/input/ (état envoyé au téléphone).
1. Ralenti à 0,6 puis 0,2, son baissé de 85 %.
2. Désaturation par la saturation globale de ColorGrading, sans passe en plus.
3. Bandeau puis mot : « HORS SERVICE » à la mort, « ARRÊTÉ » à l'arrestation. Durées 2, 2, 6 et 2,5 s. Jamais « WASTED » ni « BUSTED ».
4. Réapparition à l'hôpital (existant), ou au commissariat après une arrestation. Séquence en machine à états pure et testée. Le téléphone affiche le même mot (P54).
Acceptation : mourir et être arrêté sont mis en scène et finissent au bon endroit. Détails : PLAN3.md § P76.
```

### P77 — Titre, pause et chargement

```text
Prompt P77 — titre, pause, chargement. Périmètre : src/hud/ (menus), src/player/ (caméra du titre), src/map/ (chargement), src/vehicle/body/ (génération au chargement), assets/cities/libourne.json (title_shots).
1. Titre : travellings lents de 10 à 11 s, plans lus dans title_shots du profil. Notre propre logo et « Présenté par ». Rien de l'art du titre du dépôt.
2. Pause sur le jeu flouté (flou de la passe de P56) et assombri, avec les onglets Carte, Réglages et Commandes (générés depuis la table de P51). Fps moyen et 1 % bas.
3. Chargement avec une barre et l'étape en cours. Shaders compilés et voitures générées pendant le chargement, pour éviter les à-coups en jeu.
Acceptation : le titre tourne seul en boucle ; la pause montre les vraies commandes de l'appareil utilisé ; plus d'à-coup au premier phare allumé. Détails : PLAN3.md § P77.
```

## M15 — Ville plus vivante

### P78 — Trafic, piétons et police v2

```text
Prompt P78 — ville vivante v2. Périmètre : src/traffic/, src/npc/, src/police/ (dont rules.rs).
1. Trafic : il se range pour les sirènes à moins de 55 m, apparaît et disparaît hors de vue, passe en warnings quand il est heurté, tourne en Bézier (5,5 et 8,5 m) et s'arrête au feu orange si la distance dépasse v²/7.
2. Piétons : groupes de 2 à 4, attente au feu piéton, parapluies générés sous la pluie, fuite de 10 à 16 s avec au plus 6 cris.
3. Police : elle file à 2 étoiles et moins, percute à 3 et plus, tire en anticipant. Les étoiles décroissent après 9 s, puis toutes les 6 s, quand on n'est pas vu. Compare d'abord avec police/rules.rs et garde ce qui marche le mieux.
4. Règles pures testées : arrêt à l'orange, décroissance des étoiles.
Acceptation : une sirène fait se ranger le trafic ; sous la pluie, des parapluies ; semer la police reste possible. Détails : PLAN3.md § P78.
```

### P79 — Audio v2

```text
Prompt P79 — audio v2. Périmètre : src/audio/, assets/sounds/, assets/CREDITS.md.
1. Ne télécharge rien. Propose des pistes de musique de poursuite CC0, en couches par niveau d'étoiles, et où les mettre. ARRÊTE-TOI jusqu'à ma confirmation.
2. Lis bevy_audio 0.20.1 : s'il n'a pas d'effets, la réverbération de rue et les échos des tirs sont des copies retardées (83 à 470 ms selon la distance aux façades) et atténuées.
3. Musique de poursuite en couches selon les étoiles. Ambiance qui dérive, klaxons toutes les 14 à 38 s, radio de police près des voitures arrêtées. Sirènes avec effet Doppler entre 0,88 et 1,12.
4. Limite de 28 voix, les plus lointaines coupées d'abord (fonction pure testée).
Acceptation : un tir résonne dans une rue étroite ; la musique monte avec les étoiles. Détails : PLAN3.md § P79.
```

## M16 — Livraison

### P80 — Perf, résolution dynamique, playtest n°4, v3.0.0

```text
Prompt P80 — livraison 3.0. Périmètre : src/map/quality.rs, src/hud/bench.rs, constantes de réglage, docs/, README.md, tools/package.sh, Cargo.toml (version).
1. Résolution dynamique avec MainPassResolutionOverride (0.20.1) : il se pose dans le monde de rendu, ne touche pas le post-traitement, et nos shaders lisent main_pass_viewport. Si ça ne marche pas : rendu vers une texture puis agrandissement. Baisse de 0,25 sous 28,5 fps, remonte au-dessus de 45.
2. Banc à toutes les qualités, résultats dans PROGRESS.md.
3. README : manette (QR, commande apt de qrencode à lancer par moi), changer de ville. Texte de l'archive tiré du profil.
4. Protocole du playtest n°4, avec le téléphone, sur Android et iPhone. Après le playtest et R4 : applique les réglages que je valide.
5. Version 3.0.0, archive testée dans un dossier vierge, bilan dans PROGRESS.md par rapport à PLAN3.md.
Acceptation : en qualité Haute, la résolution dynamique garde au moins 30 fps ; l'archive se lance sur une machine propre. Détails : PLAN3.md § P80.
```

---

# Paris (P81 à P83)

Demande de l'humain du 22/12/2026 : la carte passe à Paris, sans question. Zone choisie : Concorde, Madeleine, Opéra, place Vendôme, Tuileries, avec la Seine comme bord sud.

## M17 — Paris

### P81 — Données et carte de Paris

```text
Prompt P81 — données de Paris. Périmètre : tools/fetch_data.sh, crates/mapgen/, assets/cities/paris.json, data/raw/paris/, assets/map/paris.json.
1. fetch_data.sh écrit dans le raw_dir du profil : les données de Libourne restent en place. La requête Overpass demande tout ce que lit osm.rs (commerces, arbres, bancs, feux, espaces verts).
2. mapgen ignore ce qui est sous la rue (tunnels, parkings, couloirs de métro) et les passages sous immeuble.
Acceptation : mapgen --city=paris réussit ; le graphe routier est relié à plus de 95 %.
```

### P82 — Paris devient la ville par défaut

```text
Prompt P82 — Paris jouable. Périmètre : assets/cities/, assets/missions/paris/, src/mission/script.rs, src/session/save.rs, src/city.rs, mapgen/src/city.rs.
1. Profil complet : planques, commerces, circuit, banc, travellings du titre, enseignes inventées.
2. Six missions réécrites pour Paris, lues au lancement depuis missions_dir.
3. Une sauvegarde et des records par ville ; la partie de Libourne n'est jamais touchée.
Acceptation : tous les tests passent sur la carte de Paris ; --city=libourne marche toujours.
```

### P83 — Paris reconnaissable

```text
Prompt P83 — l'allure de Paris. Périmètre : src/map/, assets/cities/, docs/.
1. Toits en zinc et ardoise, balcons, volets clairs, relief de l'horizon (Montmartre).
2. Monuments décrits dans le profil : obélisque, colonne Vendôme, tour Eiffel au loin.
3. Banc complet, captures relues, documentation à jour.
Acceptation : on reconnaît Paris sur les captures ; mesures notées dans PROGRESS.md.
```

---

# Refonte graphique (P84 à P87)

Demande de l'humain du 22/12/2026 : revoir tout le graphisme pour le plus grand réalisme possible. Décisions : textures et modèles CC0 de Poly Haven et ambientCG autorisés, 45 fps visés en qualité Haute, un lot testé et mergé avant le suivant.

## M18 — Réalisme

### P84 — Lumière, sols et façades

```text
Prompt P84. Périmètre : src/world/, src/map/, assets/shaders/, assets/textures/, mapgen/src/city.rs, assets/cities/, src/hud/bench.rs.
1. Ciel dessiné (soleil, nuages, étoiles), couleurs et exposition revues.
2. Sols avec relief, rugosité, taches et reflets du ciel.
3. Façades haussmanniennes : pierre, moulures, garde-corps, corniches, combles à la Mansart, lucarnes, cheminées.
Acceptation : jour, nuit et pluie relus sur captures ; Libourne garde son style ; pas de perte de fps.
```

### P85 — Arbres et mobilier urbain

```text
Prompt P85. Arbres à vrai feuillage, bancs, lampadaires, feux, potelets, kiosques et terrasses. Colonne Vendôme et monuments détaillés, police des enseignes.
Acceptation : captures relues de près et de loin ; mesures notées.
```

### P86 — Voitures

Déjà fait hors plan le 23/12/2026 : formes, phares, calandres, jantes, habitacle. Restent peinture, salissures et reflets.

```text
Prompt P86. Peinture, vitres, phares, jantes, habitacle, salissures et reflets.
Acceptation : captures relues de jour, de nuit et sous la pluie ; mesures notées.
```

### P87 — Personnages

Déjà fait hors plan le 23/12/2026 : tous les personnages sont générés par le code. Restent les captures à relire et les mesures.

```text
Prompt P87. Joueur et piétons habillés et variés ; plus aucun personnage en cubes dans les missions et les magasins.
Acceptation : captures relues ; mesures notées.
```
