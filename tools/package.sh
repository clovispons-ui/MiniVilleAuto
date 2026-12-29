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
# Relais de la manette téléphone (Python 3 + openssl, facultatif).
mkdir -p "$STAGE/tools"
cp -r tools/phone_pad.py tools/phone "$STAGE/tools/"
# Ville et attribution : lues dans le profil de ville (assets/cities/<ville>.json).
CITY_ID=$(python3 -c "import re,sys;print(re.search(r'DEFAULT_CITY: &str = \"([a-z0-9_]+)\"', open('crates/mapgen/src/city.rs').read()).group(1))")
read -r CITY ATTRIBUTION < <(python3 -c "import json,sys;d=json.load(open(sys.argv[1]));print(d['name'], d['attribution'])" "assets/cities/$CITY_ID.json")
cat > "$STAGE/README.txt" <<'EOF'
MiniVilleAuto @VERSION@ - Linux x86_64 (Vulkan)

@CITY@ en monde libre : explore la ville à pied ou en voiture, vole des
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
    Qualités : --quality=low|medium|high|ultra|cinema (Haute par défaut). En Haute et
    Ultra, la résolution baisse toute seule sous 28,5 fps (--no-dynres l'éteint).
    Autre ville : --city=<id> (profil dans assets/cities/).

Contrôles :
    Menus : flèches ou ZQSD, Entrée pour valider, Échap pour revenir (souris aussi)
    ZQSD (AZERTY) / WASD (QWERTY) ou flèches : marcher, conduire
    Maj : courir            E : monter / descendre, parler, entrer, acheter
    C : s'accroupir         V : changer de vue
    Espace : sauter, frein à main (en voiture)   U : se replacer sur la route si bloqué
    Souris : caméra (clic pour capturer), clic droit viser, clic gauche tirer / frapper
    F : poing   X : coup de pied   1 à 8 / 0 / molette : armes
    H : klaxon (voiture) ou trousse de soins   J : vivre   G : garage
    A (AZERTY) ou Q (QWERTY) : radio en voiture, roue des armes à pied
    M : carte   P : téléphone (puis 1 à 5)   R : recharger
    Échap : pause           F3 : compteur de fps
    Manette physique : branche-la, elle marche tout de suite.
    Manette sur téléphone : python3 tools/phone_pad.py (voir README du dépôt).

Fichiers : ~/.local/share/minivilleauto/ (settings.json, save_<ville>.json,
records_<ville>.json ; save.json et records.json pour Libourne).
Télémétrie : un CSV par session dans playtests/<date>/ (dossier de lancement,
heures UTC). Aucune donnée personnelle, rien n'est envoyé sur le réseau.

Code : licence MIT (fichier LICENSE).
Carte : @ATTRIBUTION@
Assets : auteurs et licences dans assets/CREDITS.md.
EOF
sed -i "s|@VERSION@|$VERSION|; s|@CITY@|$CITY|; s|@ATTRIBUTION@|$ATTRIBUTION|" "$STAGE/README.txt"

tar -czf "dist/$NAME.tar.gz" -C dist "$NAME"
echo "Archive : dist/$NAME.tar.gz ($(du -h "dist/$NAME.tar.gz" | cut -f1))"
