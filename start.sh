#!/usr/bin/env bash
# Lance le jeu et le relais de la manette téléphone. Usage : ./start.sh [--release]
#   (sans option)  : mode dev, compilation rapide + inspecteur
#   --release      : mode perf réelle, sans inspecteur
# Le relais s'arrête avec le jeu. S'il échoue, le jeu se lance quand même.
set -euo pipefail
cd "$(dirname "$0")"

if [ "${1:-}" = "--release" ]; then
    opts=(--release)
else
    opts=(--features dev)
fi

# Compiler d'abord : sinon les messages de cargo feraient défiler le QR code.
cargo build -p game "${opts[@]}"

python3 tools/phone_pad.py &
relay=$!
trap 'kill "$relay" 2>/dev/null || true' EXIT

# Pas de `exec` : le script doit survivre au jeu pour arrêter le relais.
cargo run -p game "${opts[@]}"
