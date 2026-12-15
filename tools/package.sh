#!/usr/bin/env bash
# Construit la build de playtest : binaire release + assets + README, dans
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
cat > "$STAGE/README.txt" <<'EOF'
MiniVilleAuto - build de playtest (Linux x86_64, Vulkan)

Lancer (depuis ce dossier, pour que les CSV y soient écrits) :
    ./minivilleauto

Contrôles :
    ZQSD (AZERTY) / WASD (QWERTY) ou flèches : marcher, conduire
    Maj : courir            E : monter / descendre d'une voiture
    Espace : frein à main   R : se replacer sur la route si bloqué
    Souris : caméra (clic pour capturer, Échap pour libérer)
    F3 : compteur de fps    Entrée : rejouer à la fin du chrono

Télémétrie : un CSV par session dans playtests/<date>/ (dossier de lancement,
heures UTC). Aucune donnée personnelle, rien n'est envoyé sur le réseau.

Carte : © contributeurs OpenStreetMap (ODbL) ; BD TOPO® IGN (Licence Ouverte 2.0).
Détails des assets : assets/CREDITS.md.
EOF

tar -czf "dist/$NAME.tar.gz" -C dist "$NAME"
echo "Archive : dist/$NAME.tar.gz ($(du -h "dist/$NAME.tar.gz" | cut -f1))"
