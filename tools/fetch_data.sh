#!/usr/bin/env bash
# Télécharge les snapshots bruts de la carte dans le dossier `raw_dir` du profil de ville :
#   - OSM (routes et repères) : Overpass, ou l'API principale d'OSM en secours ;
#   - BD TOPO® de l'IGN (bâtiments et surfaces d'eau) via le WFS de la Géoplateforme.
# Écrit aussi SOURCES.md dans ce dossier (date, URLs, licences, nombre d'objets).
# À lancer rarement : les données sont commitées. Usage : tools/fetch_data.sh [--horizon] [ville]
# Sans --horizon : zone de données ; avec --horizon : anneau extérieur (`horizon_*.json`) seulement,
# sans toucher aux fichiers de la zone de jeu.
set -euo pipefail

cd "$(dirname "$0")/.."

HORIZON=0
CITY_ARGS=()
for arg in "$@"; do
  if [ "$arg" = "--horizon" ]; then
    HORIZON=1
  else
    CITY_ARGS=(--city "$arg")
  fi
done

# Dossier des données brutes de la ville : chaque ville a le sien.
OUT=$(cargo run -q -p mapgen --release -- "${CITY_ARGS[@]}" --print-raw-dir) || {
  echo "ERREUR : profil de ville illisible" >&2
  exit 1
}

CURL=(curl -sS --connect-timeout 20 --max-time 300 --retry 4 --retry-delay 30 -A 'fetch_data.sh (curl)')

die() {
  echo "ERREUR : $*" >&2
  exit 1
}

# Vrai si le fichier commence par '{' (rejette une page HTML ou un rapport d'erreur XML).
is_json() { [ "$(head -c1 "$1")" = "{" ]; }

# Compte les occurrences d'un motif. Le fichier est mis sur une ligne sans espaces
# pour traiter de la même façon le JSON compact (API OSM, IGN) et indenté (Overpass).
count() { tr -d ' \n' <"$1" | { grep -oE "$2" || true; } | wc -l; }

# On télécharge dans un dossier temporaire : $OUT ne change que si tout a réussi.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# fetch_wfs_bbox <couche> <préfixe> <W> <S> <E> <N> <page_départ> : renvoie le prochain numéro de page.
fetch_wfs_bbox() {
  local layer="$1" prefix="$2" w="$3" s="$4" e="$5" n_lat="$6" page="$7"
  local wfs="https://data.geopf.fr/wfs/ows?SERVICE=WFS&VERSION=2.0.0&REQUEST=GetFeature&COUNT=5000&SORTBY=cleabs&BBOX=$s,$w,$n_lat,$e,urn:ogc:def:crs:EPSG::4326&OUTPUTFORMAT=application/json"
  local start=0 total=0 matched="" n f
  while :; do
    f=$(printf '%s/%s_%03d.json' "$tmp" "$prefix" "$page")
    echo "WFS $layer ($w,$s,$e,$n_lat) : STARTINDEX=$start" >&2
    "${CURL[@]}" -f -o "$f" "$wfs&TYPENAMES=BDTOPO_V3:$layer&STARTINDEX=$start"
    is_json "$f" || die "$layer : la réponse n'est pas du JSON ($(head -c 200 "$f"))"
    n=$(grep -oE '"numberReturned":[0-9]+' "$f" | cut -d: -f2) || die "$layer : numberReturned absent"
    [ -n "$matched" ] || matched=$(grep -oE '"numberMatched":[0-9]+' "$f" | cut -d: -f2) || die "$layer : numberMatched absent"
    total=$((total + n))
    if [ "$n" -eq 0 ] && [ "$page" -gt 0 ]; then
      rm "$f"
      break
    fi
    page=$((page + 1))
    [ "$n" -lt 5000 ] && break
    start=$((start + 5000))
  done
  [ "$total" -eq "$matched" ] || die "$layer : $total objets reçus sur $matched annoncés"
  echo "$page"
}

if [ "$HORIZON" -eq 1 ]; then
  read -r HW HS HE HN DW DS DE DN < <(cargo run -q -p mapgen --release -- "${CITY_ARGS[@]}" --print-horizon-bbox) ||
    die "horizon_bbox absente ou profil de ville illisible"
  p=0
  p=$(fetch_wfs_bbox batiment horizon_batiment "$HW" "$HS" "$DW" "$HN" "$p")
  p=$(fetch_wfs_bbox batiment horizon_batiment "$DE" "$HS" "$HE" "$HN" "$p")
  p=$(fetch_wfs_bbox batiment horizon_batiment "$DW" "$HS" "$DE" "$DS" "$p")
  p=$(fetch_wfs_bbox batiment horizon_batiment "$DW" "$DN" "$DE" "$HN" "$p")
  mkdir -p "$OUT"
  rm -f "$OUT"/horizon_*.json
  mv "$tmp"/horizon_*.json "$OUT"/
  echo "OK : $p fichiers horizon écrits dans $OUT/ (fichiers de jeu inchangés)"
  exit 0
fi

# Zone de données (zone jouable + marge, degrés WGS84), lue dans le profil de la ville.
read -r W S E N < <(cargo run -q -p mapgen --release -- "${CITY_ARGS[@]}" --print-bbox) ||
  die "profil de ville illisible"
MID=$(awk -v w="$W" -v e="$E" 'BEGIN { printf "%.4f", (w + e) / 2 }') # longitude du centre, pour couper la zone en deux si besoin

# --- BD TOPO (IGN) : WFS paginé. Attention, la BBOX est en lat,lon. ---
WFS="https://data.geopf.fr/wfs/ows?SERVICE=WFS&VERSION=2.0.0&REQUEST=GetFeature&COUNT=5000&SORTBY=cleabs&BBOX=$S,$W,$N,$E,urn:ogc:def:crs:EPSG::4326&OUTPUTFORMAT=application/json"

# fetch_wfs <couche> <préfixe> : pages <préfixe>_000.json, _001.json… jusqu'à une page de moins de 5000 objets.
fetch_wfs() {
  fetch_wfs_bbox "$1" "$2" "$W" "$S" "$E" "$N" 0 >/dev/null
}

# En parallèle du téléchargement OSM ; les codes de retour sont lus après lui.
fetch_wfs batiment bdtopo_batiment &
bat_pid=$!
fetch_wfs surface_hydrographique bdtopo_eau &
eau_pid=$!

# --- OSM ---
OVERPASS_QUERY="[out:json][timeout:180][bbox:$S,$W,$N,$E];
(
  way[\"highway\"];
  node[\"highway\"~\"^(crossing|traffic_signals|bus_stop)\$\"];
  nwr[\"amenity\"~\"^(police|townhall|place_of_worship|pharmacy|bank|atm|restaurant|cafe|fast_food|bar|pub|bench)\$\"];
  nwr[\"shop\"];
  nwr[\"railway\"=\"station\"];
  nwr[\"place\"~\"^(square|quarter|neighbourhood)\$\"];
  nwr[\"natural\"~\"^(tree|tree_row)\$\"];
  way[\"landuse\"~\"^(grass|village_green|meadow|recreation_ground|forest)\$\"];
  way[\"leisure\"~\"^(park|garden|playground)\$\"];
);
out body; >; out skel qt;"

osm_src=""
for url in https://overpass-api.de/api/interpreter https://overpass.kumi.systems/api/interpreter; do
  echo "OSM : essai d'Overpass $url"
  # Un "remark" signale une erreur d'exécution d'Overpass (résultat partiel).
  if "${CURL[@]}" -f -o "$tmp/osm_000.json" --data-urlencode "data=$OVERPASS_QUERY" "$url" &&
    is_json "$tmp/osm_000.json" && ! grep -q '"remark"' "$tmp/osm_000.json"; then
    osm_src="Overpass, POST sur $url avec la requête ci-dessous."
    break
  fi
  echo "  échec"
  rm -f "$tmp/osm_000.json"
done

if [ -z "$osm_src" ]; then
  # Secours : API principale d'OSM, bbox dans l'ordre ouest,sud,est,nord. Usage ponctuel uniquement.
  API=https://api.openstreetmap.org/api/0.6/map.json
  osm_api() { "${CURL[@]}" -o "$tmp/$1" -w '%{http_code}' "$API?bbox=$2"; }
  echo "OSM : secours via $API"
  code=$(osm_api osm_000.json "$W,$S,$E,$N")
  osm_src="API OSM, GET $API?bbox=$W,$S,$E,$N"
  if [ "$code" = 400 ]; then
    # 400 = plus de 50 000 nœuds : on coupe la zone en deux (ouest, est).
    echo "  HTTP 400 : zone coupée en deux à la longitude $MID"
    code=$(osm_api osm_000.json "$W,$S,$MID,$N")
    [ "$code" = 200 ] || die "API OSM (moitié ouest) : HTTP $code"
    code=$(osm_api osm_001.json "$MID,$S,$E,$N")
    osm_src="API OSM, GET $API?bbox=$W,$S,$MID,$N (osm_000) et $API?bbox=$MID,$S,$E,$N (osm_001)"
  fi
  [ "$code" = 200 ] || die "API OSM : HTTP $code"
fi

wait "$bat_pid" || die "téléchargement des bâtiments"
wait "$eau_pid" || die "téléchargement de l'eau"

for f in "$tmp"/osm_*.json; do
  is_json "$f" || die "$(basename "$f") n'est pas du JSON"
done

# --- Tout a réussi : on remplace les anciens fichiers (évite qu'une vieille page reste). ---
mkdir -p "$OUT"
rm -f "$OUT"/osm_*.json "$OUT"/bdtopo_*.json
mv "$tmp"/*.json "$OUT"/

# --- SOURCES.md ---
{
  echo "# Sources des données brutes"
  echo
  echo "Fichier écrit par \`tools/fetch_data.sh\` le $(date +%d/%m/%Y). Ne pas modifier à la main : relancer le script."
  echo
  echo "Zone de données (zone jouable + marge) : lon $W à $E, lat $S à $N."
  echo
  echo "## OpenStreetMap"
  echo
  echo "- Licence : ODbL 1.0, © contributeurs OpenStreetMap (https://www.openstreetmap.org/copyright)."
  echo "- Source utilisée : $osm_src"
  echo "- Format de l'API OSM : une liste \`elements\` de nœuds (lat, lon) et de ways (ids de nœuds + tags)."
  echo "- Si la zone est coupée en deux fichiers, les ways qui traversent la coupure sont dans les deux : mapgen dédoublonne par id."
  echo
  echo "Requête Overpass (source 1) :"
  echo
  echo '```'
  echo "$OVERPASS_QUERY"
  echo '```'
  echo
  echo "| Fichier | Nœuds | Ways | dont ways highway | Relations |"
  echo "|---|---|---|---|---|"
  for f in "$OUT"/osm_*.json; do
    echo "| $(basename "$f") | $(count "$f" '"type":"node","id":') | $(count "$f" '"type":"way","id":') | $(count "$f" '"type":"way","id":[^}]*"highway":') | $(count "$f" '"type":"relation","id":') |"
  done
  echo
  echo "## BD TOPO® (IGN)"
  echo
  echo "- Licence : Licence Ouverte 2.0 (Etalab), © IGN."
  echo "- Couches : \`BDTOPO_V3:batiment\` et \`BDTOPO_V3:surface_hydrographique\`."
  echo "- URL (avec \`TYPENAMES=BDTOPO_V3:<couche>\` et \`STARTINDEX=0\`, 5000, 10000…) : $WFS"
  echo "- La BBOX de la requête est en lat,lon, mais les coordonnées renvoyées (GeoJSON) sont en lon,lat."
  echo "- Les surfaces d'eau débordent de la zone : mapgen les découpera (P04)."
  echo
  echo "| Fichier | Objets |"
  echo "|---|---|"
  bat=0
  for f in "$OUT"/bdtopo_*.json; do
    n=$(count "$f" '"type":"Feature"')
    case $(basename "$f") in bdtopo_batiment_*) bat=$((bat + n)) ;; esac
    echo "| $(basename "$f") | $n |"
  done
  echo
  echo "Total des bâtiments : $bat."
} >"$OUT"/SOURCES.md

echo "OK : fichiers écrits dans $OUT/"
cat "$OUT"/SOURCES.md
