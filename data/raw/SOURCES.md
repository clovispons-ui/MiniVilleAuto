# Sources des données brutes

Fichier écrit par `tools/fetch_data.sh` le 15/12/2026. Ne pas modifier à la main : relancer le script.

Zone de données (zone jouable + marge) : lon -0.2520 à -0.2340, lat 44.9087 à 44.9213.

## OpenStreetMap

- Licence : ODbL 1.0, © contributeurs OpenStreetMap (https://www.openstreetmap.org/copyright).
- Source utilisée : API OSM, GET https://api.openstreetmap.org/api/0.6/map.json?bbox=-0.2520,44.9087,-0.2340,44.9213
- Format de l'API OSM : une liste `elements` de nœuds (lat, lon) et de ways (ids de nœuds + tags).
- Si la zone est coupée en deux fichiers, les ways qui traversent la coupure sont dans les deux : mapgen dédoublonne par id.

Requête Overpass (source 1) :

```
[out:json][timeout:180][bbox:44.9087,-0.2520,44.9213,-0.2340];
(
  way["highway"];
  nwr["amenity"~"^(police|townhall|place_of_worship)$"];
  nwr["railway"="station"];
  nwr["place"="square"];
);
out body; >; out skel qt;
```

| Fichier | Nœuds | Ways | dont ways highway | Relations |
|---|---|---|---|---|
| osm_000.json | 36947 | 7494 | 795 | 175 |

## BD TOPO® (IGN)

- Licence : Licence Ouverte 2.0 (Etalab), © IGN.
- Couches : `BDTOPO_V3:batiment` et `BDTOPO_V3:surface_hydrographique`.
- URL (avec `TYPENAMES=BDTOPO_V3:<couche>` et `STARTINDEX=0`, 5000, 10000…) : https://data.geopf.fr/wfs/ows?SERVICE=WFS&VERSION=2.0.0&REQUEST=GetFeature&COUNT=5000&SORTBY=cleabs&BBOX=44.9087,-0.2520,44.9213,-0.2340,urn:ogc:def:crs:EPSG::4326&OUTPUTFORMAT=application/json
- La BBOX de la requête est en lat,lon, mais les coordonnées renvoyées (GeoJSON) sont en lon,lat.
- Les surfaces d'eau débordent de la zone : mapgen les découpera (P04).

| Fichier | Objets |
|---|---|
| bdtopo_batiment_000.json | 5000 |
| bdtopo_batiment_001.json | 1111 |
| bdtopo_eau_000.json | 4 |

Total des bâtiments : 6111.
