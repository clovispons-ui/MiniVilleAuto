#!/usr/bin/env bash
# Lance le jeu et le relais de la manette téléphone. Usage : ./start.sh [--release] [--realiste]
#   (sans option)  : mode dev, compilation rapide + inspecteur
#   --release      : mode perf réelle, sans inspecteur
#   --realiste     : rendu réaliste (qualité Cinéma) : façades en relief, rue dense, textures
#                    scannées 2K, enseignes fines, ombres et effets lourds. Pour une vraie carte
#                    graphique ; seulement dans les villes qui l'ont (Paris). À combiner de
#                    préférence avec --release.
# Les deux options se donnent dans n'importe quel ordre.
# Le relais s'arrête avec le jeu. S'il échoue, le jeu se lance quand même.
set -euo pipefail
cd "$(dirname "$0")"

opts=(--features dev)
game=()
for arg in "$@"; do
    case "$arg" in
        --release) opts=(--release) ;;
        --realiste) game+=(--quality=cinema) ;;
        *)
            echo "Option inconnue : $arg (options : --release, --realiste)" >&2
            exit 1
            ;;
    esac
done
if [ ${#game[@]} -gt 0 ] && [ "${opts[0]}" != "--release" ]; then
    echo "Conseil : ./start.sh --release --realiste donne la vraie vitesse du rendu réaliste." >&2
fi

# Compiler d'abord : sinon les messages de cargo feraient défiler le QR code.
cargo build -p game "${opts[@]}"

python3 tools/phone_pad.py &
relay=$!
trap 'kill "$relay" 2>/dev/null || true' EXIT

# Pas de `exec` : le script doit survivre au jeu pour arrêter le relais.
cargo run -p game "${opts[@]}" -- "${game[@]}"
