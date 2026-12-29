# Changer de ville

Depuis P55, tout ce qui est propre à une ville est dans un **profil** : `assets/cities/<id>.json`. Le code Rust ne nomme aucune ville, sauf la constante `DEFAULT_CITY` (`crates/mapgen/src/city.rs`), qui dit quelle ville charger quand on ne précise rien.

## Choisir la ville

- Le jeu : `cargo run -p game --release -- --city=<id>` (ou `--city <id>`).
- Le générateur de carte : `cargo run -p mapgen --release -- --city=<id>`.
- Sans option, c'est `DEFAULT_CITY`.

## Ajouter une ville, pas à pas

1. **Copier le profil** : `cp assets/cities/paris.json assets/cities/<id>.json`. L'`id` : minuscules, chiffres et `_` seulement ; c'est aussi le nom de la carte (`assets/map/<id>.json`). Supprime tout de suite les champs qui ne décrivent que Paris : `districts`, `boats`, `boat_route`, `monuments`, `airfield`, `title_shots`, `spawn` et `church_spire`. Ils sont facultatifs ; laissés là, la nouvelle ville recevrait les Champs-Élysées, les ponts et l'aéroport de Paris. Adapte aussi `horizon` (relief au loin), `street_paint` (couleur du mobilier) et `cinema` (matières de la qualité Cinéma).
2. **Remplir la zone** : `play_bbox` (zone jouable) et `data_bbox` (zone jouable + environ 150 m de marge), en degrés `west/south/east/north` (WGS84). `origin`, `garage` et `hospital` doivent tomber dans `play_bbox`. Une zone invalide est refusée avec un message clair, par le jeu comme par `mapgen`.
3. **Récupérer les données** : `tools/fetch_data.sh <id>` lit la zone dans le profil (`cargo run -p mapgen -- --city <id> --print-bbox` affiche `ouest sud est nord`) puis écrit dans le `raw_dir` du profil : donne à chaque ville son dossier (`data/raw/<id>`). Si `horizon_bbox` est rempli, `tools/fetch_data.sh --horizon <id>` récupère l'anneau extérieur (`horizon_*.json`, même dossier) sans toucher aux fichiers de jeu. La zone doit contenir un commissariat OSM (`amenity=police`), sinon `mapgen` s'arrête.
4. **Générer la carte** : `cargo run -p mapgen --release -- --city=<id>` écrit `assets/map/<id>.json`.
5. **Adapter les tables du profil** (les coordonnées sont en mètres, repère du jeu : X est, Z sud, origine = `origin`) :
   - `spawn_square` : nom (sans casse, tiret = espace) de la place d'apparition. Repli : la mairie.
   - `spawn` (facultatif) : point d'apparition exact, si le centre de la place est occupé par une statue ou une colonne.
   - `church_spire` (facultatif) : nom OSM de l'église qui reçoit une flèche.
   - `monuments` (facultatif) : obélisque, colonne, tour… Chaque morceau est une liste de sections `[dx, y, dz, demi-côté]` du bas vers le haut. Un monument hors de la zone sert de silhouette au loin.
   - `legacy_save` : réservé à la première ville du jeu, qui garde `save.json`. Les autres ont `save_<id>.json` et `records_<id>.json`.
   - `bench_spots` : de 15 à 32 endroits du banc. **Les rôles sont liés aux indices** : 5 dérapage, 7 épave, 10 intérieur de banque, 11 fusillade, 12 carte entière, 13 scène de mission, 14 course. Garde cet ordre.
   - `bench_waypoint` : destination posée par le banc.
   - `race_circuit` : 3 points au moins, départ et arrivée en premier ; ils sont calés sur la route la plus proche.
   - `estates` : les planques (`kind` : `home` ou `garage`). Les `id` sont écrits dans les sauvegardes : ne les change pas dans une ville déjà jouée.
   - `venues` : concession (`dealer`), carrosserie (`paint`), armurerie (`arms`) avec leur point `target` et leur couleur `accent`.
   - `signs.banks` : trois noms de banque inventés, distincts, en majuscules sans accent.
   - `facade_style` : style des façades (`interior_windows`, parts de volets/balcons/vitrines en retrait/pièces allumées/télés/rideaux, couleurs de volets et de pièces, `roof_colors` : couleurs des toits, tuiles si vide, `wall_colors` : couleurs des murs, `haussmann` : façades haussmanniennes, `mansard_height` : hauteur des combles à la Mansart en mètres, de 0 à 6). Facultatif (valeurs neutres par défaut).
   - `horizon_bbox` et `horizon` : zone élargie (≈ +1 km autour de `data_bbox`) pour les bâtiments lointains et relief en silhouette (`distance`, `base_height`, `color`, `ridges` avec azimut, largeur et hauteur). Facultatifs.
   - `airfield` : aéroport et base militaire inventés, hors de la zone OSM. `min` et `max` donnent le rectangle (au moins 1 400 × 950 m), `link` les points de l'avenue qui part d'une route de la ville et arrive au bord est du terrain, `names` les noms du terminal, de la base, de l'avenue et des compagnies, et `names.flights` (facultatif) les destinations affichées dans l'aérogare, en majuscules sans accent. Facultatif : sans lui, ni avion ni soldat. Relancer `mapgen` après un changement.
   - `attribution` : texte affiché en permanence en jeu (ASCII).
6. **Réécrire les missions** : les missions (`assets/missions/*.json`, champ `missions_dir`) parlent de lieux et de personnages de la ville. Donne à la ville son dossier (`assets/missions/<id>`) : le jeu lit tous ses `*.json` au lancement, dans l'ordre des noms. Un test vérifie que chaque ville en a six.
7. **Choisir la source des hauteurs** : `buildings_source` ne connaît que `bdtopo` (France). Hors de France, il faudra coder un autre lecteur (OSM `height` et `building:levels`, ou un jeu de données ouvert du pays) dans `crates/mapgen/src/buildings.rs`, puis l'ajouter à la liste de `validate()`.
8. **Mettre à jour les licences** : `attribution`, `assets/CREDITS.md`, `data/raw/SOURCES.md` (écrit par le script) et l'écran de crédits.

## Vérifier

- `cargo run -p mapgen --release -- --city=<id>` puis `cargo run -p game --release -- --city=<id> --bench --no-vsync`.
- `grep -rniE '"[^"]*(paris|vend[oô]me|tuileries|libourne|abel.surchamp|bastide|dordogne)[^"]*"' crates/game/src crates/mapgen/src` ne doit trouver que `DEFAULT_CITY` (adapte les noms à chercher à ta ville).
- Relancer `mapgen` deux fois donne le même fichier, octet pour octet.
