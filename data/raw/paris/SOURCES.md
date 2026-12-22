# Sources des données brutes

Fichier écrit par `tools/fetch_data.sh` le 22/12/2026. Ne pas modifier à la main : relancer le script.

Zone de données (zone jouable + marge) : lon 2.3155 à 2.336, lat 48.8611 à 48.8749.

## OpenStreetMap

- Licence : ODbL 1.0, © contributeurs OpenStreetMap (https://www.openstreetmap.org/copyright).
- Source utilisée : Overpass, POST sur https://overpass-api.de/api/interpreter avec la requête ci-dessous.
- Format de l'API OSM : une liste `elements` de nœuds (lat, lon) et de ways (ids de nœuds + tags).
- Si la zone est coupée en deux fichiers, les ways qui traversent la coupure sont dans les deux : mapgen dédoublonne par id.

Requête Overpass (source 1) :

```
[out:json][timeout:180][bbox:48.8611,2.3155,48.8749,2.336];
(
  way["highway"];
  node["highway"~"^(crossing|traffic_signals|bus_stop)$"];
  nwr["amenity"~"^(police|townhall|place_of_worship|pharmacy|bank|atm|restaurant|cafe|fast_food|bar|pub|bench)$"];
  nwr["shop"];
  nwr["railway"="station"];
  nwr["place"~"^(square|quarter|neighbourhood)$"];
  nwr["natural"~"^(tree|tree_row)$"];
  way["landuse"~"^(grass|village_green|meadow|recreation_ground|forest)$"];
  way["leisure"~"^(park|garden|playground)$"];
);
out body; >; out skel qt;
```

| Fichier | Nœuds | Ways | dont ways highway | Relations |
|---|---|---|---|---|
| osm_000.json | 23648 | 4373 | 3911 | 9 |

## BD TOPO® (IGN)

- Licence : Licence Ouverte 2.0 (Etalab), © IGN.
- Couches : `BDTOPO_V3:batiment` et `BDTOPO_V3:surface_hydrographique`.
- URL (avec `TYPENAMES=BDTOPO_V3:<couche>` et `STARTINDEX=0`, 5000, 10000…) : https://data.geopf.fr/wfs/ows?SERVICE=WFS&VERSION=2.0.0&REQUEST=GetFeature&COUNT=5000&SORTBY=cleabs&BBOX=48.8611,2.3155,48.8749,2.336,urn:ogc:def:crs:EPSG::4326&OUTPUTFORMAT=application/json
- La BBOX de la requête est en lat,lon, mais les coordonnées renvoyées (GeoJSON) sont en lon,lat.
- Les surfaces d'eau débordent de la zone : mapgen les découpera (P04).

| Fichier | Objets |
|---|---|
| bdtopo_batiment_000.json | 2575 |
| bdtopo_eau_000.json | 14 |

Total des bâtiments : 2575.
