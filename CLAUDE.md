# CLAUDE.md — MiniVilleAuto

Jeu solo en monde ouvert, inspiré de GTA et simplifié, sur la carte réelle du centre de Paris (ville par défaut depuis P82). La première ville, la bastide de Libourne (Gironde), reste jouable avec `--city=libourne`.
Rust + Bevy, Linux x86_64 (Vulkan). Le plan de la phase 1 (P01 à P25, livrée en v1.0.0) est dans `docs/PLAN.md`, celui de la phase 2 (P26 à P50, monde libre, livrée en v2.0.0) dans `docs/PLAN2.md`, celui de la phase 3 (P51 à P80 : manette, rendu, voitures et armes générées par le code, ville interchangeable) dans `docs/PLAN3.md`. Le passage à Paris (P81 à P83) et la refonte graphique (P84 à P87) sont dans `docs/PROMPTS.md`. L'état d'avancement est dans `docs/PROGRESS.md`.

Le développeur humain débute en Rust. Il relit et teste tout. Tu écris le code. Explique toujours tes changements simplement, en français.

## 1. Versions figées (vérifiées sur crates.io le 15/12/2026)

| Crate | Version | Rôle |
|---|---|---|
| bevy | 0.20.1 (MSRV Rust 1.97.1) | moteur |
| avian3d | 0.8.0 (dépend de bevy ^0.20) | physique |
| bevy-inspector-egui | 0.38.0 (bevy ^0.20.0) | inspecteur de debug, feature `dev` uniquement |
| bevy_egui | 0.43.2 (bevy ^0.20.0) | tiré par l'inspecteur, ne pas l'ajouter à part |
| petgraph | 0.8.x | graphe routier, A* |
| geo | 0.34.x | géométrie 2D (simplification, aire, union, clipping) |
| earcut ou earcutr | 0.4.x / 0.5.x | triangulation des toits |
| serde, serde_json | 1.x | lecture des données et du fichier de map |

Assets CC0 prévus en phase 2 (téléchargés par l'humain, voir `docs/PLAN2.md`) : textures ambientCG, Kenney City Kit, Nature Kit, Furniture Kit, Fonts, Car Kit complet, Blocky Characters, Quaternius Ultimate Guns.

Ne change jamais la version de Bevy ni celle d'avian3d. N'ajoute aucune dépendance absente de ce tableau sans l'annoncer, la justifier et attendre l'accord de l'humain.

## 2. Règle n°1 : Bevy 0.20 est plus récent que tes connaissances

Bevy 0.20 est sorti le 8 octobre 2026 et avian3d 0.8 ensuite. Tes souvenirs d'API datent de Bevy 0.18 ou 0.19 et seront souvent faux.

- Avant d'utiliser une API Bevy ou avian que tu n'as pas déjà vue dans ce dépôt, lis la source réelle dans `~/.cargo/registry/src/*/bevy_*-0.20.1/` ou `~/.cargo/registry/src/*/avian3d-0.8.0/`.
- Exemples officiels de la version exacte : https://github.com/bevyengine/bevy/tree/v0.20.1/examples (ou un clone local `git clone --depth 1 --branch v0.20.1`).
- Guides de migration : https://bevy.org/learn/migration-guides/ (lire 0.18→0.19 et 0.19→0.20).
- Docs : https://docs.rs/bevy/0.20.1 , https://docs.rs/avian3d/0.8.0 , https://docs.rs/bevy-inspector-egui/0.38.0
- Points connus à vérifier dans la source : les évènements « bufferisés » s'appellent `Message` / `MessageWriter` / `MessageReader` depuis Bevy 0.17 ; les scènes (BSN) et les shaders (WESL) ont changé en 0.20 ; l'API d'animation glTF a changé plusieurs fois.
- Compile (`cargo check`) après chaque petite étape, pas à la fin.
- Si la même erreur de compilation persiste après 3 tentatives, arrête de modifier. Lis la source de l'API concernée, explique le problème à l'humain et propose une piste.

## 3. Dépendances système (Ubuntu/Debian)

Tu ne peux pas utiliser `sudo`. Affiche la commande et demande à l'humain de la lancer :

```
sudo apt install build-essential pkg-config clang mold libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev mesa-vulkan-drivers vulkan-tools
```

Rust via rustup, version stable ≥ 1.97.1. Vérification du GPU : `vulkaninfo --summary` doit lister l'Intel Iris Xe (pilote ANV).

## 4. Temps de compilation

- Linker : `clang` + `mold`, configuré dans `.cargo/config.toml` pour la cible `x86_64-unknown-linux-gnu`.
- Profil dev : `opt-level = 1` pour nos crates, `opt-level = 3` pour toutes les dépendances.
- Feature `dev` du crate `game` = `bevy/dynamic_linking` + inspecteur. À utiliser en local uniquement, jamais en CI ni en release.

## 5. Commandes

| But | Commande |
|---|---|
| Lancer le jeu (dev) | `cargo run -p game --features dev` |
| Lancer le jeu (perf réelle) | `cargo run -p game --release` |
| Régénérer la map | `cargo run -p mapgen --release` (Paris ; `-- --city=<id>` pour une autre ville) |
| Récupérer les données brutes | `tools/fetch_data.sh` (rarement : les données sont commitées) |
| Tests | `cargo test --workspace` |
| Jouer seul une situation (captures dans `target/scenario/`) | `cargo run -p game --features dev -- --scenario=<nom>` (noms dans `docs/PROGRESS.md`) |
| Lint | `cargo clippy --workspace --all-targets -- -D warnings` |
| Format | `cargo fmt --all` |

La CI GitHub Actions (Ubuntu) lance `cargo build`, `clippy` et `test`, sans `dynamic_linking`.

## 6. Structure du dépôt

```
crates/mapgen/   lib + bin, SANS Bevy. Données brutes -> assets/map/<ville>.json. Fonctions pures testées.
crates/game/     binaire Bevy. Un plugin par dossier :
  src/core.rs      contrat partagé : composants, messages, ressources, états, SystemSets
  src/map/         chargement de la map, meshes par chunk, colliders, bords
                   (Cinéma : reflet miroir dans mirror, matières fines dans fine) ;
                   lumière du ciel précalculée (baked, light), pièces de façade modélisées
                   dans Blender et posées en instances (dressing, kit)
  src/vehicle/     voitures (conduite arcade), voitures garées, voitures importées (imported)
  src/player/      joueur à pied, monter/descendre, caméra 3e personne
  src/player/rig/  personnages : squelette, animations calculées, modèles importés (avatar) et,
                   à défaut, corps générés par le code (mesh)
  src/police/      niveau de recherche, voitures, agents à pied (officers), arrestation (custody), tirs (fire)
  src/hud/         HUD, menus, crédits
  src/session/     timer, score, garage de recel, télémétrie
  src/audio/       sons (ajouté en P22)
  src/world/       heure, soleil, ciel, météo (P30)
  src/traffic/     voitures civiles sur le graphe (P34)
  src/npc/         piétons (P35), trajets sur les trottoirs (walk)
  src/combat/      santé, corps à corps, armes (P41 à P43)
  src/interior/    intérieurs, propriétés, magasins (P38 à P40) ; plans et meubles sans Bevy (layout, furniture)
  src/mission/     braquages, missions, activités (P45 à P49)
  src/airfield/    aéroport et base militaire : décor, avions et hélicoptères, soldats, char (hors plan ; plan du terrain dans mapgen/src/airfield.rs)
  src/boat/        bateaux sur la rivière : vedettes et bateaux-mouches pilotables, eau navigable et ponts (hors plan)
  src/input/       table d'actions, manette physique, téléphone (créé en P51)
  src/vehicle/body/  voitures générées par le code (créé en P58)
  src/combat/model/  armes générées par le code (créé en P70)
data/raw/        snapshots bruts (OSM via Overpass, BD TOPO via WFS IGN), commités ; Paris dans data/raw/paris/
assets/          map générée, modèles, sons (licences dans CREDITS.md)
assets/models/people/  personnages Rocketbox convertis (tools/people_mesh.py, people_textures.py)
assets/models/cars/  voitures importées converties (tools/cars_mesh.py, cars_textures.py, cars_cast.json)
assets/models/kit/   pièces de façade modélisées dans Blender (tools/blender_kit.py)
assets/cities/   profils de ville (créé en P55)
assets/vehicles/ fiches de proportions des voitures (créé en P58)
tools/           scripts de récupération des données, relais de la manette (phone_pad.py)
tools/phone/     page web de la manette (créé en P52)
docs/            PLAN.md, PLAN2.md, PLAN3.md, PROMPTS.md, PROGRESS.md
```

Chaque prompt dit quels modules tu peux modifier. Ne touche pas aux autres. Si `core.rs` doit changer, fais le plus petit changement possible et signale-le dans ton résumé.

## 7. Conventions

- Rust edition 2024, `rustfmt`, zéro warning `clippy`.
- Code et identifiants en anglais. Docs, commentaires de doc et messages à l'humain en français.
- Unités : mètres, secondes, radians. Repère : Y vers le haut, X vers l'est, Z vers le sud. Origine au centre de la zone de jeu, lue dans le profil de ville (Paris : lon 2.3258, lat 48.8680).
- Terrain plat : tout ce qui bouge a la translation Y et les rotations X/Z verrouillées. Pas de gravité utile, pas de collider de sol.
- Pas de `unwrap()` dans les systèmes de jeu. `expect("message clair")` autorisé au chargement des données.
- Les constantes de réglage (vitesses, distances, délais) sont regroupées en haut de chaque plugin, ou dans une ressource éditable dans l'inspecteur.
- Toute logique pure (géométrie, règles de recherche, score) va dans des fonctions sans Bevy, avec des tests unitaires.
- Aucune valeur propre à une ville dans le code Rust (règle de la phase 3) : ni coordonnée, ni nom de lieu, ni style local. Elles vont dans le profil de ville `assets/cities/<ville>.json` (P55) ou se déduisent des tags OSM. Vérification à chaque prompt :
  `grep -rniE '"[^"]*(paris|vend[oô]me|tuileries|libourne|abel.surchamp|bastide|dordogne)[^"]*"' crates/game/src crates/mapgen/src`
  Seule la constante `DEFAULT_CITY` doit sortir.

## 8. Budget de performance

Machine cible : Intel Iris Xe (GPU intégré), 1080p, `--release`.
Limites levées par l'humain le 19/12/2026 (phase 3) : on vise la plus belle image possible, même sous 45 fps. Bloom, SSAO et plusieurs lumières à ombres sont permis.
- Le banc `cargo run -p game --release -- --bench --no-vsync` reste lancé à chaque prompt. Il mesure et note les fps et les draw calls, sans seuil bloquant.
- Qualités : Basse et Moyenne (par défaut) aujourd'hui. P56 ajoute Haute et Ultra, et Haute devient la qualité par défaut.
- Solari et le ray tracing restent exclus : l'Iris Xe n'a pas de ray tracing matériel.
- Refonte graphique (P84 à P87), décision de l'humain du 22/12/2026 : viser 45 fps en qualité Haute.
- Les bâtiments restent fusionnés par chunk de 100 m. Brouillard et distance d'affichage d'environ 250 m, portés à environ 600 m en P66.

## 9. Données et licences

- OSM : routes, noms, repères. © contributeurs OpenStreetMap, licence ODbL.
- BD TOPO® (IGN), couches `BDTOPO_V3:batiment` (emprises et hauteurs) et `BDTOPO_V3:surface_hydrographique` (Dordogne, Isle), Licence Ouverte 2.0.
- Requête WFS qui marche (attention, BBOX en lat,lon) :
  `https://data.geopf.fr/wfs/ows?SERVICE=WFS&VERSION=2.0.0&REQUEST=GetFeature&TYPENAMES=BDTOPO_V3:batiment&COUNT=5000&BBOX=44.9100,-0.2500,44.9200,-0.2360,urn:ogc:def:crs:EPSG::4326&OUTPUTFORMAT=application/json`
  Elle renvoie 4 392 MultiPolygon. `hauteur` (sol → gouttière) est présent pour 4 387 d'entre eux, médiane 6,9 m.
  La hauteur totale vaut `altitude_maximale_toit - altitude_minimale_sol` (présente pour 4 128, médiane 8,9 m).
- Les fichiers dérivés (`data/raw/*`, `assets/map/*`) sont sous ODbL. Le code est sous MIT.
- Le jeu affiche l'attribution en permanence (petit texte) et dans l'écran de crédits.
- Assets tiers (modèles, textures, animations, sons) : toutes les licences sont acceptées si le téléchargement est gratuit (décision de l'humain du 26/12/2026, à la place de « CC0 uniquement »). Chaque asset est listé dans `assets/CREDITS.md` avec son auteur, sa source et sa licence.
- Code tiers porté : licence MIT seulement. En phase 3, le code du dépôt `pattssun/GTA-Times-Square` (commit `46247fd`) sert de base pour la manette, les voitures et les armes. Sa notice MIT va dans `assets/CREDITS.md`, et chaque module porté cite son fichier d'origine. Ses assets et ses noms de marques ne sont pas repris.
- La police du jeu est générique (« POLICE », livrée fictive). Pas de logo réel de la ville ni de la police municipale.

## 10. Interdits

- Changer la version de Bevy, d'avian3d ou de l'inspecteur.
- Ajouter une dépendance sans accord.
- Modifier un module hors du périmètre du prompt sans le signaler.
- Accès réseau au runtime du jeu. Seule exception, décidée le 19/12/2026 : la manette. Le jeu n'écoute qu'en UDP sur `127.0.0.1`. Seul le relais `tools/phone_pad.py` est exposé au Wi-Fi local, en HTTPS avec un code d'appairage. Rien ne sort vers Internet.
- `git push --force`, réécrire l'historique de `main`.
- Lancer `sudo`, télécharger des assets sans demander : indique l'URL et laisse l'humain le faire. Exception accordée le 22/12/2026 pour P84 à P87 : textures et modèles CC0 de Poly Haven et ambientCG, listés dans `assets/CREDITS.md`. Exception élargie le 26/12/2026 : modèles gratuits de personnages et de voitures.
- Modifier `data/raw/` à la main.

## 11. Protocole de chaque session (à suivre pour chaque prompt)

1. Lis `docs/PROGRESS.md`, la section utile au prompt de `docs/PLAN.md`, `docs/PLAN2.md` ou `docs/PLAN3.md` selon la phase, et `git log --oneline -15`.
2. Crée la branche `pNN-sujet` depuis `main` (NN = numéro du prompt).
3. Avance par petites étapes et lance `cargo check` après chacune.
4. Ajoute des tests unitaires pour toute logique pure nouvelle.
5. Lance `cargo fmt --all`, puis clippy, puis les tests : tout doit passer.
6. Mets à jour `docs/PROGRESS.md` : ce qui est fait, ce qui reste, les problèmes connus, les valeurs de réglage choisies.
7. Commite sur la branche. Message en français, au format Conventional Commits.
8. Termine par un message en français avec 4 parties :
   - **Ce qui a changé** : les fichiers et leur rôle.
   - **Comment ça marche** : 3 à 6 points pour un débutant Rust. Nomme les concepts Rust et Bevy utilisés.
   - **À tester toi-même** : étapes numérotées, et ce que l'humain doit voir à l'écran.
   - **Limites et risques connus.**
9. Merge la branche sur `main` en fast-forward dès que tout passe (accord permanent de l'humain, 19/12/2026 : plus de « OK merge » à attendre). Pas de `git push` sans demande (décision du 18/12/2026, toujours valable). Annonce le merge dans le message final, puis enchaîne sur le prompt suivant en disant clairement que tu changes de prompt.

**Avancement, toujours affiché.** Chaque message à l'humain (points d'étape comme message final) commence par une ligne :
`Avancement — prompt PNN : X % · projet : Y % (N/87 prompts mergés)`.
- X % : part faite du prompt en cours, estimée sur ses tâches et sur les étapes 1 à 10 ci-dessus.
- Y % : prompts mergés sur `main` divisés par 87 (P01 à P87 de `docs/PROMPTS.md`), compté depuis `docs/PROGRESS.md`.
- Sans prompt en cours, écris `prompt : aucun`.
