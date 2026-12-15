#!/usr/bin/env bash
# Lance le jeu. Usage : ./start.sh [--release]
#   (sans option)  : mode dev, compilation rapide + inspecteur
#   --release      : mode perf réelle, sans inspecteur
set -euo pipefail
cd "$(dirname "$0")"

if [ "${1:-}" = "--release" ]; then
    exec cargo run -p game --release
else
    exec cargo run -p game --features dev
fi
