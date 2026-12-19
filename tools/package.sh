#!/usr/bin/env bash
# Construit l’archive de livraison : binaire release + assets + README, dans
# dist/minivilleauto-<version>-linux-x86_64.tar.gz. Usage : tools/package.sh
set -euo pipefail

cd "$(dirname "$0")/.."
VERSION=$(cargo pkgid -p game | sed 's/.*[#@]//')
NAME=minivilleauto-$VERSION-linux-x86_64
STAGE=dist/$NAME

cargo build -p game --release

rm -rf "$STAGE"
mkdir -p "$STAGE"
cp target/release/game "$STAGE/minivilleauto"
cp -r assets "$STAGE/assets"
cp LICENSE "$STAGE/LICENSE"
cat > "$STAGE/README.txt" <<'EOF'
MiniVilleAuto - Linux x86_64 (Vulkan)

Libourne en monde libre : explore la bastide à pied ou en voiture, vole des
voitures, entre dans les boutiques, braque, tire, fuis la police (5 étoiles),
fais six missions, des courses de rue, des livraisons et du taxi.
La partie est sauvegardée automatiquement.

Dépendances (Ubuntu 24.04 et plus récent) :
    sudo apt install libasound2t64 libudev1 libwayland-client0 libxkbcommon0 \
        libx11-6 libx11-xcb1 libxcursor1 libxi6 libxkbcommon-x11-0 \
        libvulkan1 mesa-vulkan-drivers
    (Debian 12 / Ubuntu 22.04 : libasound2 au lieu de libasound2t64)

Lancer (depuis ce dossier) :
    ./minivilleauto            ./minivilleauto --low   (qualité basse)

Contrôles :
    Menus : flèches ou ZQSD, Entrée pour valider, Échap pour revenir (souris aussi)
    ZQSD (AZERTY) / WASD (QWERTY) ou flèches : marcher, conduire
    Maj : courir            E : monter / descendre, parler, entrer, acheter
    Espace : frein à main   R : se replacer sur la route si bloqué
    Souris : caméra (clic pour capturer), clic droit viser, clic gauche tirer / frapper
    F : poing   X : coup de pied   1 2 3 / 0 / molette : armes
    H : klaxon (voiture) ou trousse de soins   J : vivre   G : garage
    Q : radio   M : carte   P : téléphone (puis 1 à 5)
    Échap : pause           F3 : compteur de fps

Fichiers : ~/.local/share/minivilleauto/ (options, save.json, records.json).
Télémétrie : un CSV par session dans playtests/<date>/ (dossier de lancement,
heures UTC). Aucune donnée personnelle, rien n'est envoyé sur le réseau.

Code : licence MIT (fichier LICENSE).
Carte : © contributeurs OpenStreetMap (ODbL) ; BD TOPO® IGN (Licence Ouverte 2.0).
Assets : CC0, détail dans assets/CREDITS.md.
EOF

tar -czf "dist/$NAME.tar.gz" -C dist "$NAME"
echo "Archive : dist/$NAME.tar.gz ($(du -h "dist/$NAME.tar.gz" | cut -f1))"
