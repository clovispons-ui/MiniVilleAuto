#!/usr/bin/env bash
# Télécharge les snapshots bruts de la carte dans data/raw/ :
#   - OSM (routes et repères) : Overpass, ou l'API principale d'OSM en secours ;
#   - BD TOPO® de l'IGN (bâtiments et surfaces d'eau) via le WFS de la Géoplateforme.
# Écrit aussi data/raw/SOURCES.md (date, URLs, licences, nombre d'objets).
# À lancer rarement : les données sont commitées. Usage : tools/fetch_data.sh [ville]
# La zone vient du profil assets/cities/<ville>.json (ville par défaut : celle de mapgen).
set -euo pipefail

cd "$(dirname "$0")/.."
OUT=data/raw

# Zone de données (zone jouable + marge, degrés WGS84), lue dans le profil de la ville.
CITY_ARGS=()
[ $# -ge 1 ] && CITY_ARGS=(--city "$1")
read -r W S E N < <(cargo run -q -p mapgen --release -- "${CITY_ARGS[@]}" --print-bbox) ||
  { echo "ERREUR : profil de ville illisible" >&2; exit 1; }
MID=$(awk -v w="$W" -v e="$E" 'BEGIN { printf "%.4f", (w + e) / 2 }') # longitude du centre, pour couper la zone en deux si besoin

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

# On télécharge dans un dossier temporaire : data/raw/ ne change que si tout a réussi.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# --- BD TOPO (IGN) : WFS paginé. Attention, la BBOX est en lat,lon. ---
WFS="https://data.geopf.fr/wfs/ows?SERVICE=WFS&VERSION=2.0.0&REQUEST=GetFeature&COUNT=5000&SORTBY=cleabs&BBOX=$S,$W,$N,$E,urn:ogc:def:crs:EPSG::4326&OUTPUTFORMAT=application/json"

# fetch_wfs <couche> <préfixe> : pages <préfixe>_000.json, _001.json… jusqu'à une page de moins de 5000 objets.
fetch_wfs() {
  local start=0 page=0 total=0 matched="" n f
  while :; do
    f=$(printf '%s/%s_%03d.json' "$tmp" "$2" "$page")
    echo "WFS $1 : STARTINDEX=$start"
    "${CURL[@]}" -f -o "$f" "$WFS&TYPENAMES=BDTOPO_V3:$1&STARTINDEX=$start"
    is_json "$f" || die "$1 : la réponse n'est pas du JSON ($(head -c 200 "$f"))"
    n=$(grep -oE '"numberReturned":[0-9]+' "$f" | cut -d: -f2) || die "$1 : numberReturned absent"
    [ -n "$matched" ] || matched=$(grep -oE '"numberMatched":[0-9]+' "$f" | cut -d: -f2) || die "$1 : numberMatched absent"
    total=$((total + n))
    if [ "$n" -eq 0 ] && [ "$page" -gt 0 ]; then
      rm "$f" # page vide : le total était un multiple de 5000
      break
    fi
    [ "$n" -lt 5000 ] && break
    start=$((start + 5000))
    page=$((page + 1))
  done
  # Protège contre une limite serveur plus petite que COUNT, qui tronquerait sans le dire.
  [ "$total" -eq "$matched" ] || die "$1 : $total objets reçus sur $matched annoncés"
}

fetch_wfs batiment bdtopo_batiment
fetch_wfs surface_hydrographique bdtopo_eau

# --- OSM ---
OVERPASS_QUERY="[out:json][timeout:180][bbox:$S,$W,$N,$E];
(
  way[\"highway\"];
  nwr[\"amenity\"~\"^(police|townhall|place_of_worship)\$\"];
  nwr[\"railway\"=\"station\"];
  nwr[\"place\"=\"square\"];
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
