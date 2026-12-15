# Avancement — MiniVilleAuto

Dernière mise à jour : 15/12/2026 (P03).

## Prompts

| Prompt | Sujet | Statut |
|---|---|---|
| P01 | Toolchain, workspace, CI | mergé (15/12/2026) |
| P02 | Récupération des données brutes | mergé (15/12/2026) |
| P03 | mapgen : bâtiments | fait (branche `p03-mapgen-batiments`), en attente du « OK merge » |
| P04 | mapgen : routes, eau, sol, points de jeu, aperçu SVG | à faire |
| P05 | Contrat partagé et rendu de la map | à faire |
| P06 | Colliders et voiture arcade | à faire |
| P07 | Joueur à pied, monter/descendre, caméra 3e personne | à faire |
| P08 | Performance, éclairage, qualité | à faire |
| P09 | Caméra anti-murs, bords de la map, déblocage | à faire |
| P10 | Graphe routier | à faire |
| P11 | Voitures garées et vol | à faire |
| P12 | Niveau de recherche et HUD | à faire |
| P13 | Apparition et poursuite | à faire |
| P14 | Arrestation, évasion, déblocage de l'IA | à faire |
| P15 | Session, garage de recel, score | à faire |
| P16 | Télémétrie, build de playtest, protocole | à faire |
| P17 | Façades | à faire |
| P18 | Toits | à faire |
| P19 | Voitures CC0 | à faire |
| P20 | Personnage animé CC0 | à faire |
| P21 | Repères et noms de rues | à faire |
| P22 | Audio | à faire |
| P23 | Menus, pause, crédits, options | à faire |
| P24 | Réglages après playtest | à faire |
| P25 | Livraison | à faire |

Prompts mergés sur `main` : 2/25.

## P03 — mapgen : bâtiments

### Fait

- `crates/mapgen/src/projection.rs` : projection équirectangulaire locale, origine lon -0.2430, lat 44.9150, R = 6 371 000 m, `cos(lat0)` fixe. X vers l'est, Z vers le sud.
- `crates/mapgen/src/types.rs` : `MapFile` (version 1, `origin` = `[lon, lat]`, `play_bbox`, `data_bbox`, `buildings`), `Rect` (`min` = coin nord-ouest, `max` = coin sud-est, en mètres), `Building`. Aucun type `geo` : le jeu pourra dépendre de ce module en P05.
- `crates/mapgen/src/buildings.rs` : lecture de `bdtopo_batiment_000.json`, `_001`… puis, pour chaque polygone : projection, sommets dupliqués consécutifs, simplification RDP (`geo::Simplify`), anneaux de moins de 3 sommets supprimés, emprise ou cour de moins de 4 m² supprimée, orientation.
- `crates/mapgen/src/main.rs` : écrit `assets/map/libourne.json` (JSON compact, commité) et affiche les stats.
- Dépendance ajoutée : `geo 0.34.0` (fonctions par défaut). Le bloc `[lints.cargo] unused_dependencies = "allow"` de mapgen est retiré.
- 8 tests unitaires : projection (origine, nord, est), sens des sommets, extérieur/cour, doublons et quasi-alignés, filtre d'aire, règles de hauteur.

### Format de `libourne.json` (version 1)

- Sommets `[x, z]` en mètres (f32). Anneaux **ouverts** : le dernier sommet n'est pas une copie du premier.
- Extérieur anti-horaire vu de dessus, cours horaires. En (x, z), anti-horaire vu de dessus = aire signée (formule du lacet) **négative**, car Z pointe vers le sud. Dans Bevy, un triangle anti-horaire vu de dessus a sa normale vers +Y : utile pour les toits en P05.
- `id` = `cleabs` BD TOPO, suffixe `#n` pour le n-ième polygone d'un MultiPolygon (aucun cas dans les données actuelles).

### Résultat de `cargo run -p mapgen --release` (8,6 s)

| Mesure | Valeur |
|---|---|
| Zone jouable (m) | x ±551,2, z ±556,0 |
| Zone des données (m) | x ±708,7, z ±700,5 |
| Bâtiments écrits | 5 646, dont 4 054 centrés dans la zone jouable |
| Polygones supprimés (< 4 m²) | 465 (dont 159 « construction légère ») |
| `hauteur` absente | 9 (→ 7 m) |
| Valeur du toit absente | 380 (→ 2 m) |
| Médiane `wall_h` / `roof_h` | 6,40 m / 1,80 m (toute la zone) ; 7,10 m / 1,90 m (zone jouable) |
| Sommets | 32 995 (11 cours intérieures), contre 56 172 points bruts |
| Taille du fichier | 1,19 Mo |

Recoupé en Python sur les données brutes : 465 emprises < 4 m², médiane de `hauteur` 6,9 m dans la zone jouable et 6,1 m sur toute la zone. La marge (périphérie, hangars) tire la médiane globale vers le bas. Deux lancements donnent un fichier identique (même SHA-1).

### Réglages choisis

- Zone jouable : lon -0.2500 à -0.2360, lat 44.9100 à 44.9200 (la BBOX WFS de `CLAUDE.md`, centrée sur l'origine). Constantes `PLAY_BBOX` et `DATA_BBOX` en haut de `main.rs`.
- `SIMPLIFY_EPS` = 0,2 m, `MIN_AREA` = 4 m² (aussi pour les cours), `DEFAULT_WALL_H` = 7 m, `DEFAULT_ROOF_H` = 2 m, `MAX_ROOF_H` = 6 m.

### À savoir pour P04 et P05

- Les 4 392 bâtiments de la requête WFS d'origine comptent tout objet qui **touche** la zone, petits compris. Ici, 4 054 ont leur centre dans la zone après le filtre des 4 m².
- `Rect::contains` existe déjà pour tester un point.
- `geo` attend `(x, y)` : on y met `(x, z)`. Ses notions de « sens horaire » sont donc inversées par rapport à « vu de dessus ». Utiliser `buildings::is_ccw_from_above`.

### Problèmes connus

- Diff de 476 lignes hors données générées (code ~310, tests ~90, commentaires ~80), au-dessus de la limite de 400.
- La simplification RDP ne garantit pas un polygone valide (pas d'auto-intersection). Non vérifié sur les données : la triangulation des toits (P05) peut révéler des cas.
- Les bâtiments ne sont pas découpés sur `data_bbox` : ceux qui touchent le bord dépassent un peu.

## P02 — Récupération des données brutes

### Fait

- `tools/fetch_data.sh` (bash + curl, `set -euo pipefail`). Zone de données : lon -0.2520 à -0.2340, lat 44.9087 à 44.9213.
  - BD TOPO (WFS IGN), lancé en premier : `batiment` et `surface_hydrographique`, paginés par 5000 (`SORTBY=cleabs`, `STARTINDEX`). Le script vérifie que le total reçu égale `numberMatched`.
  - OSM : Overpass (overpass-api.de puis overpass.kumi.systems), sinon l'API principale `map.json`. Si l'API répond 400, la zone est coupée en deux à lon -0.2430 (`osm_000`, `osm_001`).
  - Chaque réponse doit commencer par `{` (rejette les pages HTML et les erreurs XML). Overpass est aussi rejeté si sa réponse contient `"remark"` (résultat partiel).
  - Téléchargement dans un dossier temporaire : `data/raw/` n'est remplacé que si tout a réussi. Les anciens `osm_*.json` et `bdtopo_*.json` sont supprimés avant, pour qu'aucune vieille page ne reste.
  - Le script écrit `data/raw/SOURCES.md` : date, URLs, licences, nombre d'objets par fichier (compté avec grep).
- Données du 15/12/2026, commitées (18 Mo) :

| Fichier | Contenu | Taille |
|---|---|---|
| `osm_000.json` | 36 947 nœuds, 7 494 ways (dont 795 highway), 175 relations : 44 616 éléments | 9,8 Mo |
| `bdtopo_batiment_000.json` | 5 000 bâtiments | 6,3 Mo |
| `bdtopo_batiment_001.json` | 1 111 bâtiments | 1,4 Mo |
| `bdtopo_eau_000.json` | 4 surfaces d'eau | 0,6 Mo |

- Source OSM utilisée : l'API principale (secours). Overpass était encore en panne : overpass-api.de refuse la connexion, overpass.kumi.systems renvoie une page HTML avec le code 200.
- Durée d'un lancement complet : 10 s.

### Réglages choisis

- curl : `--connect-timeout 20 --max-time 300 --retry 4 --retry-delay 30`. User-Agent générique `fetch_data.sh (curl)`.
- Requête Overpass : `[timeout:180]`, `out body; >; out skel qt;`.

### À savoir pour P03 et P04

- Le GeoJSON de l'IGN donne les coordonnées en **lon,lat** (plus une altitude), alors que la BBOX de la requête est en lat,lon.
- Les 4 surfaces d'eau débordent largement de la zone (jusqu'à lat 45,04) : à découper en P04.
- L'API OSM renvoie tout (bâtiments OSM, arrêts de bus…), pas seulement les highways : mapgen doit filtrer par tags.
- Si l'OSM est un jour coupé en deux fichiers, un way qui traverse la coupure est dans les deux : dédoublonner par id.

### Problèmes connus

- Branche Overpass du script non testée en vrai : les deux miroirs étaient en panne.
- Branche « HTTP 400, coupe en deux » non testée : l'API a accepté la zone entière (44 616 éléments, limite 50 000 nœuds).
- Les JSON tiennent sur une seule ligne : un `git diff` après une nouvelle récupération sera illisible.
- shellcheck n'est pas installé : seul `bash -n` a vérifié la syntaxe.

## P01 — Toolchain, workspace, CI

### Fait

- Toolchain vérifiée : rustc 1.100.1, clang 21.1.8, mold 2.40.4, vulkaninfo liste l'Intel Iris Xe (RPL-U), pilote Mesa (ANV).
- Workspace Cargo (resolver 3, edition 2024) : `crates/mapgen` (lib + bin, serde/serde_json) et `crates/game` (bevy 0.20.1, avian3d 0.8.0, inspecteur 0.38.0 derrière la feature `dev`).
- `crates/game` : une fenêtre avec un cube éclairé (lumière ponctuelle, sans ombres) et une caméra. L'inspecteur du monde s'affiche avec `--features dev`.
- Profils dev : opt-level 1 pour nos crates, 3 pour les dépendances. `.cargo/config.toml` : clang + mold.
- CI GitHub Actions (ubuntu-24.04) : build, clippy `-D warnings`, tests, sans la feature `dev`.
- `.gitignore`, `LICENSE` (MIT), `assets/CREDITS.md`.

### Mesures de compilation (`cargo build -p game --features dev`)

Dépendances déjà téléchargées (`cargo fetch`) : les temps ci-dessous sont des temps de compilation seuls. Machine : 12 cœurs, 15 Go de RAM.

| Mesure | Durée |
|---|---|
| Première compilation complète | 709 s (11 min 49 s) |
| Recompilation après une modif triviale de `main.rs` | 1,2 s (commentaire) ; 1,5 s (couleur du cube changée) |

Adaptateur vu au lancement : `AdapterInfo { name: "Intel(R) Iris(R) Xe Graphics (RPL-U)", device_type: IntegratedGpu, driver: "Intel open-source Mesa driver", backend: Vulkan, … }`

### Réglages choisis

- `[profile.dev.package."*"] debug = false` : pas d'infos de debug pour les dépendances. Raison : il ne restait que 7,8 Go libres sur le disque. Effet : `target/` plus petit et édition de liens plus rapide. Les backtraces de notre code gardent les numéros de ligne.
- CI : `CARGO_INCREMENTAL=0` et `CARGO_PROFILE_DEV_DEBUG=0`, pour un cache plus léger.
- Lumière de la scène de test : `PointLight::default()`, sans ombres (budget : une seule lumière avec ombres, ajoutée en P08).

### Reste

- Vérifier que la première exécution de la CI est verte (critère d'acceptation de P01).

### Problèmes connus

- Disque presque plein : 2,5 Go libres après P01 (98 % utilisé). `target/` fait 4,3 Go : un arbre Bevy avec `dynamic_linking` (feature `dev`) plus un arbre sans (clippy et tests, comme en CI). Une build `--release` (P05) ajoutera plusieurs Go : libérer de la place avant, ou lancer `cargo clean`.
- Cargo 1.100 signale les dépendances inutilisées (`cargo::unused_dependencies`). Le lint est coupé dans `crates/*/Cargo.toml` tant que serde et avian3d ne servent pas (P03 et P06).
- Aucun test unitaire pour l'instant : P01 n'ajoute aucune logique pure.
- Bevy 0.20 utilise les scènes BSN (`bsn_list!`) dans ses exemples officiels. Le code du jeu utilise l'API classique `commands.spawn`, qui marche toujours (même choix que les exemples de l'inspecteur 0.38).
