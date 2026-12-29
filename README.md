# MiniVilleAuto

**Paris, en monde libre.** Une ville entière à explorer à pied ou en voiture : vole des véhicules, entre dans les boutiques, braque, tire, fuis la police, fais des missions, des courses et des livraisons. Du lever au coucher du soleil, par tous les temps.

Jeu solo en monde ouvert, inspiré des jeux de conduite en ville et simplifié, sur la carte réelle du centre de Paris (Concorde, Madeleine, Opéra, place Vendôme, Tuileries) : bâtiments de la BD TOPO® de l'IGN, rues d'OpenStreetMap. Écrit en Rust avec Bevy. Linux x86_64 uniquement.

![Capture d'écran : la rue Saint-Honoré, à Paris](docs/screenshot.png)

## Ce qu'on y fait

- **Se promener** : une ville vivante (trafic, piétons, feux, jour et nuit, pluie), des boutiques, une banque, des maisons à acheter, un garage pour ranger ses voitures.
- **Voler des voitures** (touche **E**) et en conduire une dizaine de modèles. Les revendre au receleur de la rue Duphot (cylindre vert sur la minimap).
- **Se battre** : poings et pied, puis pistolet, pistolet-mitrailleur et fusil à pompe achetés à l'armurerie. Les piétons fuient, les voitures abîmées prennent feu puis explosent.
- **Braquer** une boutique ou la banque, arme en main : plus on reste, plus le butin grossit… et plus la police s'énerve.
- **Échapper à la police**, de 1 à 5 étoiles : voitures, agents à pied, barrages, hélicoptère, unités d'élite. Elle perd ta trace si tu restes caché assez longtemps.
- **Faire six missions** qui racontent une histoire à Paris (donneurs repérés par un « ! » jaune et un point jaune sur la minimap).
- **Aéroport et base militaire** au bout des Champs-Élysées : avions et hélicoptères à piloter, soldats qui tirent à vue, char à voler. L'aérogare se visite à pied, de l'entrée aux portes d'embarquement.
- **Activités à l'infini** : course de rue chronométrée (médailles et record), livraisons, taxi. Tout se lance depuis le **téléphone** (touche **P**).
- L'argent et la partie sont sauvegardés automatiquement.

## Installation (archive)

Il faut un GPU compatible Vulkan (Intel, AMD ou NVIDIA avec son pilote).

1. Installe les bibliothèques (Ubuntu 24.04 et plus récent) :

   ```
   sudo apt install libasound2t64 libudev1 libwayland-client0 libxkbcommon0 \
       libx11-6 libx11-xcb1 libxcursor1 libxi6 libxkbcommon-x11-0 \
       libvulkan1 mesa-vulkan-drivers
   ```

   Sur Debian 12 ou Ubuntu 22.04, remplace `libasound2t64` par `libasound2`.

2. Vérifie que Vulkan voit ta carte graphique : `vulkaninfo --summary` (paquet `vulkan-tools`).
3. Décompresse l'archive et lance le jeu depuis son dossier :

   ```
   tar xzf minivilleauto-3.0.0-linux-x86_64.tar.gz
   cd minivilleauto-3.0.0-linux-x86_64
   ./minivilleauto
   ```

   Ordinateur peu puissant : `./minivilleauto --low` (qualité basse ; réglable aussi dans Options : Basse, Moyenne, Haute par défaut, Ultra). Au lancement : `--quality=low|medium|high|ultra`. Ultra ajoute le brouillard volumétrique (rayons de soleil). En Haute et Ultra, la **résolution dynamique** baisse la définition à 0,75 sous 36 images par seconde, à 0,5 sous 28,5, et la remonte au-dessus de 50 (`--no-dynres` la coupe ; la pause affiche la moyenne et le 1 % bas). `--env` active la carte d'environnement (reflets du ciel) : instable sur l'Iris Xe en Haute et Ultra, voir `docs/PROGRESS.md` (P57).

## Installation (depuis les sources)

```
sudo apt install build-essential pkg-config clang mold libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev mesa-vulkan-drivers vulkan-tools
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   # Rust 1.97.1 ou plus récent
cargo run -p game --release
```

Pour refaire l'archive : `tools/package.sh` (résultat dans `dist/`). Le texte `README.txt` de l'archive (nom de la ville, attribution) est lu dans le profil de la ville par défaut.

## Changer de ville

Tout ce qui est propre à une ville est dans un profil `assets/cities/<id>.json`. Le jeu et le générateur de carte prennent `--city=<id>` :

```
cp assets/cities/paris.json assets/cities/ma_ville.json   # puis retirer ce qui décrit Paris et remplir la zone, les lieux, l'attribution
tools/fetch_data.sh ma_ville
cargo run -p mapgen --release -- --city=ma_ville
cargo run -p game --release -- --city=ma_ville
```

Deux villes sont livrées : `paris` (par défaut) et `libourne` (`--city=libourne`), la première ville du jeu. Chaque ville a sa propre sauvegarde.

Les étapes complètes (zone, banc de mesure, planques, missions à réécrire) sont dans [docs/CHANGER_DE_VILLE.md](docs/CHANGER_DE_VILLE.md).

## Contrôles

| Action | Touche |
|---|---|
| Marcher, conduire | ZQSD (AZERTY) ou WASD (QWERTY), ou les flèches |
| Trotter / courir | Maj : appui bref / maintenue |
| Sauter (à pied) | Espace |
| S'accroupir (à pied) | C |
| Changer de vue | V |
| Monter dans une voiture, en descendre ; parler, entrer, acheter | E |
| Frein à main | Espace |
| Se débattre quand la police te tient | Espace, plusieurs fois |
| Quitter une boutique ou une banque par derrière | E devant la sortie de service |
| Klaxon (en voiture) | H |
| Se replacer sur la route si bloqué | U (R est réservée au rechargement, P71) |
| Caméra | souris (clic dans la fenêtre pour capturer le curseur) |
| Frapper (poing) / coup de pied | F ou clic gauche / X |
| Choisir une arme | 1 à 8 (0 : mains nues), molette, ou roue ralentie : A en AZERTY, Q en QWERTY (touche tenue) |
| Viser / tirer | clic droit (tenu) : l'œil dans l'optique de l'arme ; clic gauche : tirer, en visant (précis) ou au jugé (moins précis). Au volant aussi, par la vitre |
| Recharger | R |
| Trousse de soins / vivre (à pied) | H / J |
| Ranger ou sortir une voiture (garage d'une planque) | G |
| Radio (en voiture) | A en AZERTY, Q en QWERTY |
| Téléphone : mission, course, livraison, taxi | P puis 1 à 5 |
| Carte entière | M |
| Pause | Échap |
| Panneau d'appairage de la manette téléphone | K |
| Compteur d'images par seconde | F3 |
| Piloter : accélérer, freiner, tourner | comme en voiture |
| Piloter : monter, descendre | Espace, Maj (décollage : prends de la vitesse, puis Espace) |
| Tirer (char, avion de chasse, hélicoptère d'attaque) | clic gauche |
| Passer une scène de mission | E ou Espace |

Une nouvelle partie commence avec un pistolet chargé (touche 1) et un couteau (touche 4). Les autres armes et les munitions s'achètent à l'armurerie ; une arme pas encore achetée affiche « à acheter à l'armurerie ».

Dans les menus : flèches ou ZQSD pour choisir, Entrée pour valider, gauche/droite pour régler une option, Échap pour revenir. La souris marche aussi (survol et clic).

### Manette physique (Xbox, PlayStation…)

Branche-la, elle marche tout de suite. Les liaisons sont dans `crates/game/src/input/actions.rs`.

| Action | Bouton |
|---|---|
| Marcher / braquer | stick gauche (analogique) |
| Caméra | stick droit |
| Accélérer / freiner, marche arrière | gâchette droite / gauche (en voiture) |
| Tirer / viser | gâchette droite / gauche (à pied) |
| Frein à main | A (croix bas) |
| Monter, descendre, agir | Y (triangle) |
| Frapper / coup de pied | X / B |
| Courir (à pied) / klaxon (en voiture) | clic du stick gauche |
| Se replacer sur la route | clic du stick droit |
| Trousse de soins / vivre | L1 / R1 |
| Pause / carte | Start / Select |
| Menus | stick gauche ou croix pour choisir, A pour valider, B pour revenir |

Pas encore sur la manette physique : téléphone (touche P), choix des armes, recharger, s'accroupir, changer de vue, radio, garage (clavier seulement). La manette sur téléphone les a tous (voir plus bas) ; il ne lui manque que le regard, la visée et le tir au volant d'une voiture.

## Manette sur téléphone

Rien à installer sur le téléphone : son navigateur (Chrome ou Safari) suffit, sur le même Wi-Fi que le PC. Linux, Python 3 et `openssl` sont nécessaires sur le PC. Pour afficher le QR code dans le terminal, installe `qrencode` (facultatif) : `sudo apt install qrencode`. Sans lui, tape l'adresse affichée dans le navigateur du téléphone. L'archive contient `tools/phone_pad.py` et `tools/phone/`. Le protocole de test sur Android et iPhone est dans [docs/PLAYTEST.md](docs/PLAYTEST.md) (§6).

Une seule fois, ouvre le port du pare-feu :

```
sudo ufw allow from 192.168.1.0/24 to any port 8765 proto tcp
```

Ensuite, à chaque partie :

1. Lance `python3 tools/phone_pad.py`. Il affiche un **code d'appairage** de 8 caractères (gardé d'un lancement à l'autre) et une adresse `https://192.168.1.82:8765/?c=CODE`, avec un QR code si `qrencode` est installé.
2. Ouvre cette adresse sur le téléphone. Le navigateur dit que le certificat n'est pas reconnu : c'est normal (il est auto-signé, créé par `openssl` et refait si l'adresse IP du PC change). Accepte, puis tourne le téléphone en paysage.
3. Touche « Commencer » : ce geste autorise l'inclinaison (iPhone), le plein écran, l'écran allumé et la vibration. Lance le jeu.
4. La barre du haut montre le ping, le mode, la vie, les étoiles, les km/h, la **Carte**, **⋯** (autres actions) et la pause. **Le téléphone suit le jeu** : il passe seul en mode volant quand tu montes dans une voiture, en vol dans un avion, en menu quand tu mets en pause, etc. Si besoin, toucher le mode le change à la main (jusqu'au prochain changement du jeu).
5. **Boutons du moment** : quand une action est possible, un gros bouton ambre apparaît en bas au centre, avec ce qu'il fait (« Entrer · PHARMACIE », « Acheter », « Dormir jusqu'à 8 h », « Parler à … », « Monter · Hélicoptère », « Monter · Vedette », « Ranger · … » au garage, « Repeindre la voiture », « Passer » une scène). Le téléphone vibre brièvement quand il apparaît. Tout se fait ainsi sans toucher le clavier.

| Mode | Ce qu'on a sous les doigts |
|---|---|
| À pied | joystick flottant à gauche (très loin de l'anneau : courir), glisser à droite pour regarder, Tir (glisser dessus vise aussi), Viser, Sauter, Agir, Frapper, Recharger, Soins ; pastille d'arme : un appui passe à la suivante, un appui long ouvre la roue des armes |
| Voiture | incliner le téléphone comme un volant (zone morte 2,5°, braquage complet à 34, 25 ou 17° selon Calme, Normal, Vif), ou glisser sur le volant dessiné ; Gaz à droite ; Frein (puis marche arrière) et Frein à main à gauche ; Sortir ; Klaxon ; Recentrer ; Tir au volant du char |
| Bateau | volant, Gaz, Arrière, Sortir (à quai, à l'arrêt) |
| Vol | volant (virer), Sortir ; avion : Gaz, Frein, ▲ Monter (tirer sur le manche, aussi pour décoller), ▼ Piquer ; hélicoptère : Monter, Descendre, ▲ Avancer, ▼ Reculer ; Tir sur les appareils militaires |
| Carte | un cadre aux proportions de la carte : glisse le doigt, une croix jaune le suit sur la carte du PC ; lève-le pour poser la destination. Effacer la destination, Fermer la carte |
| Comptoir (boutique, armurerie, carrosserie) | croix pour choisir, Acheter, Fermer |
| Menu, Titre | croix, Valider, Retour |
| Mort, arrestation | rien à faire : tu réapparais tout seul |

**⋯** ouvre les autres actions : Téléphone du jeu, Changer de vue, S'accroupir, Coup de pied, Manger, Radio (en voiture), Garage, Se replacer sur la route. Quand le téléphone du jeu est ouvert, ses choix (mission, course, livraison, taxi, annuler) s'affichent en boutons sur le téléphone.

La roue dentée ouvre les réglages, gardés dans le téléphone : vitesse du regard, braquage, inclinaison ou glissé, braquage inversé, vibration, page à l'envers. Si le téléphone est verrouillé en portrait, la page se tourne toute seule d'un quart de tour (case « Page à l'envers » si c'est le mauvais sens).

Le téléphone vibre (Android seulement, Safari ne sait pas) à un choc de voiture (20 ms + 1 ms par km/h, au plus 140 ms, au-dessus de 8 km/h), à un tir (12 ms), à plus de 3 PV perdus (35 ms) et à la mort. Une manette physique vibre pareil.

Dans le jeu, **K** ouvre un panneau avec l'adresse et le code d'appairage (le relais doit tourner), et le HUD affiche « Téléphone connecté » et « Téléphone déconnecté ».

Un seul téléphone à la fois : le plus récent prend la main, l'ancien affiche « Remplacé ». Si le téléphone se tait plus de 0,45 s (Wi-Fi coupé), tout est relâché.

Sécurité : le relais est le seul programme exposé au Wi-Fi, en HTTPS et derrière le code. Il parle au jeu en UDP sur `127.0.0.1` seulement : le jeu écoute sur le port 47821, le relais sur le port 47822 (`ss -ulpn` le montre). Rien ne sort vers Internet. 

## Conseils pour commencer

1. Marche jusqu'à un « ! » jaune pour lancer la première mission (le téléphone, touche **P** puis 1, pose la destination sur la carte).
2. Une arme se trouve à l'armurerie ; une arrestation te coûte 20 % de ton argent.
3. Une voiture volée alerte parfois la police : sème-la avant de la livrer au receleur.

## Fichiers écrits sur ta machine

- Options (qualité, volume, sensibilité de la souris) : `~/.local/share/minivilleauto/settings.json`.
- Partie (argent, position, heure, propriétés, garage, équipement) : `~/.local/share/minivilleauto/save_<ville>.json`. Records des activités : `records_<ville>.json` au même endroit. Pour Libourne, la première ville : `save.json` et `records.json`.
- Télémétrie de test : un fichier CSV par session dans `playtests/<date>/`, dans le dossier d'où tu lances le jeu. Aucune donnée personnelle, rien n'est envoyé sur le réseau. Le jeu n'utilise jamais le réseau.

## Licences

- **Code** : licence MIT, voir [LICENSE](LICENSE).
- **Données de la carte** : © les contributeurs OpenStreetMap, sous licence ODbL (https://www.openstreetmap.org/copyright). BD TOPO® de l'IGN (bâtiments, eau), sous Licence Ouverte 2.0. Les fichiers qui en sont tirés (`data/raw/`, `assets/map/`) sont sous ODbL.
- **Sons, musiques et textures** : CC0 (domaine public). **Personnages** : Microsoft Rocketbox, licence MIT. **Voitures** : Comrade1280, CC BY 4.0, modifiées. La liste complète, avec les auteurs, est dans [assets/CREDITS.md](assets/CREDITS.md).

## Crédits

- Personnages : Microsoft Rocketbox, MIT. Voitures : « Generic passenger car pack » de Comrade1280, CC BY 4.0, modifiées ; les autres véhicules sont générés par le code.
- Musique de la radio et de la poursuite, sons : seth-m, Mxsmanic, erkanozan et squareal sur freesound.org, CC0.
- Carte : contributeurs OpenStreetMap, IGN (BD TOPO®).
- Moteur : Bevy ; physique : avian3d.
- Développement : Clovis Pons, avec Claude Code.

La police du jeu est fictive. Le jeu n'est lié ni à la Ville de Paris, ni à celle de Libourne, ni à leurs polices.
