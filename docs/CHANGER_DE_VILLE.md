# Changer de ville

Depuis P55, tout ce qui est propre à une ville est dans un **profil** : `assets/cities/<id>.json`. Le code Rust ne nomme aucune ville, sauf la constante `DEFAULT_CITY` (`crates/mapgen/src/city.rs`), qui dit quelle ville charger quand on ne précise rien.

## Choisir la ville

- Le jeu : `cargo run -p game --release -- --city=<id>` (ou `--city <id>`).
- Le générateur de carte : `cargo run -p mapgen --release -- --city=<id>`.
- Sans option, c'est `DEFAULT_CITY`.

## Ajouter une ville, pas à pas

1. **Copier le profil** : `cp assets/cities/libourne.json assets/cities/<id>.json`. L'`id` : minuscules, chiffres et `_` seulement ; c'est aussi le nom de la carte (`assets/map/<id>.json`).
2. **Remplir la zone** : `play_bbox` (zone jouable) et `data_bbox` (zone jouable + environ 150 m de marge), en degrés `west/south/east/north` (WGS84). `origin`, `garage` et `hôpital` doivent tomber dans `play_bbox`. Une zone invalide est refusée avec un message clair, par le jeu comme par `mapgen`.
3. **Récupérer les données** : `tools/fetch_data.sh <id>` lit la zone dans le profil (`cargo run -p mapgen -- --city <id> --print-bbox` affiche `ouest sud est nord`) puis écrit `data/raw/`. Si `horizon_bbox` est rempli, `tools/fetch_data.sh --horizon <id>` récupère l'anneau extérieur dans `data/raw/horizon_*.json` sans toucher aux fichiers de jeu. Les snapshots de plusieurs villes ne cohabitent pas encore dans `data/raw/` : commite ceux de la ville en cours (voir `raw_dir` dans le profil).
4. **Générer la carte** : `cargo run -p mapgen --release -- --city=<id>` écrit `assets/map/<id>.json`.
5. **Adapter les tables du profil** (les coordonnées sont en mètres, repère du jeu : X est, Z sud, origine = `origin`) :
   - `spawn_square` : nom (sans casse, tiret = espace) de la place d'apparition. Repli : la mairie.
   - `bench_spots` : de 15 à 32 endroits du banc. **Les rôles sont liés aux indices** : 5 dérapage, 7 épave, 10 intérieur de banque, 11 fusillade, 12 carte entière, 13 scène de mission, 14 course. Garde cet ordre.
   - `bench_waypoint` : destination posée par le banc.
   - `race_circuit` : 3 points au moins, départ et arrivée en premier ; ils sont calés sur la route la plus proche.
   - `estates` : les planques (`kind` : `home` ou `garage`). Les `id` sont écrits dans les sauvegardes : ne les change pas dans une ville déjà jouée.
   - `venues` : concession (`dealer`), carrosserie (`paint`), armurerie (`arms`) avec leur point `target` et leur couleur `accent`.
   - `signs.banks` : trois noms de banque inventés, distincts, en majuscules sans accent.
   - `facade_style` : style des façades (`interior_windows`, parts de volets/balcons/vitrines en retrait/pièces allumées/télés/rideaux, couleurs de volets et de pièces). Facultatif (valeurs neutres par défaut).
   - `horizon_bbox` et `horizon` : zone élargie (≈ +1 km autour de `data_bbox`) pour les bâtiments lointains et relief en silhouette (`distance`, `base_height`, `color`, `ridges` avec azimut, largeur et hauteur). Facultatifs.
   - `attribution` : texte affiché en permanence en jeu (ASCII).
6. **Réécrire les missions** : les missions (`assets/missions/*.json`, champ `missions_dir`) parlent de lieux et de personnages de la ville. Elles sont aujourd'hui compilées dans le jeu : une autre ville a besoin de nouveaux fichiers et d'une liste adaptée dans `crates/game/src/mission/script.rs`.
7. **Choisir la source des hauteurs** : `buildings_source` ne connaît que `bdtopo` (France). Hors de France, il faudra coder un autre lecteur (OSM `height` et `building:levels`, ou un jeu de données ouvert du pays) dans `crates/mapgen/src/buildings.rs`, puis l'ajouter à la liste de `validate()`.
8. **Mettre à jour les licences** : `attribution`, `assets/CREDITS.md`, `data/raw/SOURCES.md` (écrit par le script) et l'écran de crédits.

## Champs réservés

`title_shots` (P77) existe dans le profil mais est vide : le prompt correspondant le remplira.

## Vérifier

- `cargo run -p mapgen --release -- --city=<id>` puis `cargo run -p game --release -- --city=<id> --bench --no-vsync`.
- `grep -rniE '"[^"]*(libourne|abel.surchamp|bastide|dordogne)[^"]*"' crates/game/src crates/mapgen/src` ne doit trouver que `DEFAULT_CITY` (adapte les noms à chercher à ta ville).
- Pour Libourne, `git diff --exit-code assets/map` doit rester vide après `mapgen` : la carte est identique octet pour octet.
