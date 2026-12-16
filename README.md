# MiniVilleAuto

**Libourne, la nuit.** Vole les voitures garées dans les ruelles de la bastide et livre-les au receleur des quais avant la fin du chrono. Chaque vol peut alerter la police : il faut la semer dans les vraies rues de la ville.

Jeu solo en monde ouvert, inspiré des jeux de conduite en ville et simplifié, sur la carte réelle de la bastide de Libourne (Gironde) : bâtiments de la BD TOPO® de l'IGN, rues d'OpenStreetMap. Écrit en Rust avec Bevy. Linux x86_64 uniquement.

![Capture d'écran : la bastide de Libourne la nuit](docs/screenshot.png)

## Le but

- Une session dure **12 minutes**.
- Monte dans une voiture garée (touche **E**). Un vol qui déclenche l'alarme (une fois sur deux) ou vu par la police te vaut une étoile de recherche (3 au plus). Percuter la police en ajoute une.
- La police apparaît et te poursuit. Reste hors de sa vue : les étoiles retombent une à une. Si tu restes presque à l'arrêt près d'une voiture de police (ou à pied, trop près), tu es arrêté.
- Livre la voiture au **garage du receleur, sur les quais** (sa distance s'affiche en haut de l'écran). Chaque livraison rapporte de l'argent. Le receleur refuse la voiture tant que tu es recherché.
- À la fin du chrono : ton score et ton meilleur score. **Entrée** pour rejouer.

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
   tar xzf minivilleauto-1.0.0-linux-x86_64.tar.gz
   cd minivilleauto-1.0.0-linux-x86_64
   ./minivilleauto
   ```

   Ordinateur peu puissant : `./minivilleauto --low` (qualité basse ; réglable aussi dans Options).

## Installation (depuis les sources)

```
sudo apt install build-essential pkg-config clang mold libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev mesa-vulkan-drivers vulkan-tools
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   # Rust 1.97.1 ou plus récent
cargo run -p game --release
```

Pour refaire l'archive : `tools/package.sh` (résultat dans `dist/`).

## Contrôles

| Action | Touche |
|---|---|
| Marcher, conduire | ZQSD (AZERTY) ou WASD (QWERTY), ou les flèches |
| Courir | Maj |
| Monter dans une voiture, en descendre | E |
| Frein à main | Espace |
| Se replacer sur la route si bloqué | R |
| Caméra | souris (clic dans la fenêtre pour capturer le curseur) |
| Pause | Échap |
| Compteur d'images par seconde | F3 |
| Rejouer à la fin du chrono | Entrée |

Dans les menus : flèches ou ZQSD pour choisir, Entrée pour valider, gauche/droite pour régler une option, Échap pour revenir. La souris marche aussi (survol et clic).

## Fichiers écrits sur ta machine

- Options (qualité, volume, sensibilité de la souris) : `~/.local/share/minivilleauto/settings.json`.
- Télémétrie de test : un fichier CSV par session dans `playtests/<date>/`, dans le dossier d'où tu lances le jeu. Aucune donnée personnelle, rien n'est envoyé sur le réseau. Le jeu n'utilise jamais le réseau.

## Licences

- **Code** : licence MIT, voir [LICENSE](LICENSE).
- **Données de la carte** : © les contributeurs OpenStreetMap, sous licence ODbL (https://www.openstreetmap.org/copyright). BD TOPO® de l'IGN (bâtiments, eau), sous Licence Ouverte 2.0. Les fichiers qui en sont tirés (`data/raw/`, `assets/map/`) sont sous ODbL.
- **Modèles 3D et sons** : CC0 (domaine public). La liste complète est dans [assets/CREDITS.md](assets/CREDITS.md).

## Crédits

- Voitures et personnage : Kenney (Car Kit, Blocky Characters), CC0.
- Sons : seth-m, Mxsmanic, erkanozan et squareal sur freesound.org, CC0.
- Carte : contributeurs OpenStreetMap, IGN (BD TOPO®).
- Moteur : Bevy ; physique : avian3d.
- Développement : Clovis Pons, avec Claude Code.

La police du jeu est fictive. Le jeu n'est lié ni à la ville de Libourne ni à sa police municipale.
