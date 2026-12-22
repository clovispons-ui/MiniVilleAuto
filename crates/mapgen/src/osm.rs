//! OSM (JSON de l'API, `data/raw/osm_*.json`) : routes carrossables, repères et données
//! urbaines (magasins, arbres, mobilier, passages piétons, feux, chemins, espaces verts).

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde::Deserialize;

use crate::buildings::{is_ccw_from_above, orient};
use crate::projection::project;
use crate::read_pages;
use crate::types::{Area, Landmark, Neighborhood, Poi, Rect, Road};

/// Valeurs de `highway` gardées (les chemins, trottoirs, pistes cyclables et escaliers non).
pub const DRIVABLE: [&str; 12] = [
    "trunk",
    "primary",
    "secondary",
    "tertiary",
    "trunk_link",
    "primary_link",
    "secondary_link",
    "tertiary_link",
    "unclassified",
    "residential",
    "living_street",
    "service",
];
/// Largeur d'une voie, si le tag `lanes` est présent (m).
pub const LANE_WIDTH: f32 = 3.0;
/// Largeur sans `lanes` : trunk, primary, secondary, tertiary et leurs `_link` (m).
pub const MAIN_WIDTH: f32 = 8.0;
/// Largeur sans `lanes` : residential, unclassified (m).
pub const RESIDENTIAL_WIDTH: f32 = 6.0;
/// Largeur sans `lanes` : service, living_street (m).
pub const MINOR_WIDTH: f32 = 4.0;

/// Tag OSM `(clé, valeur)` → type de repère.
const LANDMARK_TAGS: [(&str, &str, &str); 5] = [
    ("amenity", "police", "police"),
    ("amenity", "townhall", "townhall"),
    ("amenity", "place_of_worship", "place_of_worship"),
    ("railway", "station", "station"),
    ("place", "square", "square"),
];

/// Points d'intérêt : tag OSM `(clé, valeur)` → type. `*` accepte toute valeur.
/// Les pharmacies sont `amenity=pharmacy` dans OSM, mais ce sont des magasins pour le jeu.
const POI_TAGS: [(&str, &str, &str); 9] = [
    ("shop", "*", "shop"),
    ("amenity", "pharmacy", "shop"),
    ("amenity", "bank", "bank"),
    ("amenity", "atm", "atm"),
    ("amenity", "restaurant", "food"),
    ("amenity", "cafe", "food"),
    ("amenity", "fast_food", "food"),
    ("amenity", "bar", "bar"),
    ("amenity", "pub", "bar"),
];

/// Espaces verts : tag OSM `(clé, valeur)`.
const GREEN_TAGS: [(&str, &str); 8] = [
    ("landuse", "grass"),
    ("landuse", "village_green"),
    ("landuse", "meadow"),
    ("landuse", "recreation_ground"),
    ("landuse", "forest"),
    ("leisure", "park"),
    ("leisure", "garden"),
    ("leisure", "playground"),
];

#[derive(Deserialize)]
struct OsmFile {
    elements: Vec<Element>,
}

/// Un élément OSM : nœud, way ou relation (les relations ne servent pas).
#[derive(Deserialize, Debug)]
pub struct Element {
    #[serde(rename = "type")]
    pub kind: String,
    pub id: u64,
    pub lon: Option<f64>,
    pub lat: Option<f64>,
    #[serde(default)]
    pub nodes: Vec<u64>,
    #[serde(default)]
    pub tags: HashMap<String, String>,
}

impl Element {
    fn tag(&self, key: &str) -> Option<&str> {
        self.tags.get(key).map(String::as_str)
    }

    /// Vrai si l'élément porte le tag `key=value`.
    pub fn has(&self, key: &str, value: &str) -> bool {
        self.tag(key) == Some(value)
    }

    /// Premier étage d'un tag numérique (`level=0;1` → 0). `None` si absent ou illisible.
    fn number(&self, key: &str) -> Option<f32> {
        self.tag(key)?.split(';').next()?.trim().parse().ok()
    }

    /// Vrai si l'élément est sous la rue : tunnel routier, parking souterrain, couloir de métro.
    /// Un simple `layer=-1` (rue qui passe sous un pont) reste à l'air libre.
    fn is_underground(&self) -> bool {
        self.has("location", "underground")
            || self.number("level").is_some_and(|l| l < 0.0)
            || (self.has("tunnel", "yes") && self.number("layer").is_none_or(|l| l < 0.0))
    }

    /// Vrai si une voie passe dans un bâtiment : le jeu extrude les bâtiments sans porche.
    fn is_inside_building(&self) -> bool {
        self.has("tunnel", "building_passage")
            || self.has("covered", "building_passage")
            || self.has("indoor", "yes")
    }
}

/// Lit `osm_000.json`, `osm_001.json`… de `dir`, fusionnés et dédoublonnés par (type, id).
/// Ordre stable (trié par type puis id) : deux lancements donnent le même fichier.
pub fn load_dir(dir: &Path) -> Vec<Element> {
    let mut all = BTreeMap::new();
    for page in read_pages::<OsmFile>(dir, "osm") {
        for e in page.elements {
            all.entry((e.kind.clone(), e.id)).or_insert(e);
        }
    }
    all.into_values().collect()
}

/// Positions projetées `[x, z]` des nœuds, par id.
fn node_positions(elements: &[Element]) -> HashMap<u64, [f32; 2]> {
    elements
        .iter()
        .filter(|e| e.kind == "node")
        .filter_map(|e| Some((e.id, project(e.lon?, e.lat?).map(|v| v as f32))))
        .collect()
}

/// Routes carrossables. Chaque way est coupé sur `bbox` : un morceau par suite d'au moins
/// deux nœuds consécutifs dans la zone.
pub fn roads(elements: &[Element], bbox: &Rect) -> Vec<Road> {
    let pos = node_positions(elements);
    let mut roads = Vec::new();
    for way in elements.iter().filter(|e| e.kind == "way") {
        let Some(class) = way.tag("highway").filter(|c| DRIVABLE.contains(c)) else {
            continue;
        };
        if way.tag("area") == Some("yes") {
            continue; // contour d'une surface (parking…), pas une voie
        }
        if way.is_underground() || way.is_inside_building() {
            continue; // invisible depuis la rue, ou bouché par un mur
        }
        let (oneway, reverse) = oneway(way.tag("oneway"), way.tag("junction"));
        let pts: Vec<(u64, [f32; 2])> = way
            .nodes
            .iter()
            .map(|id| match pos.get(id) {
                Some(p) => (*id, *p),
                None => panic!("nœud {id} du way {} absent des données OSM", way.id),
            })
            .collect();
        for run in pts.split(|(_, p)| !bbox.contains(*p)) {
            if run.len() < 2 {
                continue;
            }
            let (mut nodes, mut points): (Vec<_>, Vec<_>) = run.iter().copied().unzip();
            if reverse {
                nodes.reverse();
                points.reverse();
            }
            roads.push(Road {
                id: way.id,
                nodes,
                points,
                class: class.to_string(),
                name: way.tag("name").map(str::to_string),
                oneway,
                width: road_width(class, way.tag("lanes")),
            });
        }
    }
    roads
}

/// `(sens unique, à retourner)` d'après les tags `oneway` et `junction`.
/// Comme dans OSM, un rond-point sans `oneway` est à sens unique.
fn oneway(oneway: Option<&str>, junction: Option<&str>) -> (bool, bool) {
    match oneway {
        Some("yes" | "true" | "1") => (true, false),
        Some("-1" | "reverse") => (true, true),
        Some(_) => (false, false),
        None => (matches!(junction, Some("roundabout" | "circular")), false),
    }
}

/// Largeur de chaussée (m) : `lanes` × `LANE_WIDTH` si `lanes` est un entier, sinon selon la classe.
pub fn road_width(class: &str, lanes: Option<&str>) -> f32 {
    if let Some(n) = lanes.and_then(|l| l.parse::<u8>().ok()).filter(|&n| n > 0) {
        return f32::from(n) * LANE_WIDTH;
    }
    match class.trim_end_matches("_link") {
        "trunk" | "primary" | "secondary" | "tertiary" => MAIN_WIDTH,
        "residential" | "unclassified" => RESIDENTIAL_WIDTH,
        _ => MINOR_WIDTH,
    }
}

/// Repères situés dans `bbox`. Une zone piétonne nommée (`highway=pedestrian` + `area=yes`)
/// compte comme une place : OSM trace ainsi la place Abel-Surchamp.
pub fn landmarks(elements: &[Element], bbox: &Rect) -> Vec<Landmark> {
    let pos = node_positions(elements);
    elements
        .iter()
        .filter_map(|e| {
            let tagged = LANDMARK_TAGS
                .iter()
                .find(|(k, v, _)| e.tag(k) == Some(*v))
                .map(|t| t.2);
            let pedestrian_square = e.tag("highway") == Some("pedestrian")
                && e.tag("area") == Some("yes")
                && e.tags.contains_key("name");
            let kind = tagged.or(pedestrian_square.then_some("square"))?;
            let p = element_pos(e, &pos)?;
            bbox.contains(p).then(|| Landmark {
                kind: kind.to_string(),
                name: e.tag("name").map(str::to_string),
                pos: p,
            })
        })
        .collect()
}

/// Quartiers nommés d'OSM dans la zone de données.
pub fn neighborhoods(elements: &[Element], bbox: &Rect) -> Vec<Neighborhood> {
    let pos = node_positions(elements);
    elements
        .iter()
        .filter_map(|e| {
            if !matches!(e.tag("place"), Some("neighbourhood" | "quarter")) {
                return None;
            }
            let name = e.tag("name")?.to_string();
            let at = element_pos(e, &pos)?;
            if !bbox.contains(at) {
                return None;
            }
            let boundary =
                if e.kind == "way" && e.nodes.len() >= 4 && e.nodes.first() == e.nodes.last() {
                    e.nodes
                        .iter()
                        .map(|id| pos.get(id).copied())
                        .collect::<Option<Vec<_>>>()
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
            Some(Neighborhood {
                name,
                pos: at,
                boundary,
            })
        })
        .collect()
}

/// Position d'un élément : le nœud, ou le centroïde d'un way (`None` pour une relation).
fn element_pos(e: &Element, pos: &HashMap<u64, [f32; 2]>) -> Option<[f32; 2]> {
    match e.kind.as_str() {
        "node" => pos.get(&e.id).copied(),
        "way" => centroid(&e.nodes, pos),
        _ => None,
    }
}

/// Magasins, banques, distributeurs, restaurants et bars situés dans `bbox` (nœuds ou ways).
/// Seule la catégorie est gardée, jamais le nom : les enseignes du jeu sont génériques.
pub fn pois(elements: &[Element], bbox: &Rect) -> Vec<Poi> {
    let pos = node_positions(elements);
    elements
        .iter()
        .filter_map(|e| {
            let (key, kind, category) = POI_TAGS.iter().find_map(|(k, v, kind)| {
                let value = e.tag(k)?;
                (*v == "*" || value == *v).then_some((*k, *kind, value))
            })?;
            // Un `shop=no` ou `shop=vacant` n'est pas un magasin ouvert (`shop=yes` l'est, de
            // type inconnu : il garde la catégorie `yes`, enseigne générique).
            if key == "shop" && matches!(category, "no" | "vacant") {
                return None;
            }
            // Le jeu n'a que des rez-de-chaussée : ni galerie souterraine, ni étage.
            if e.is_underground() || e.number("level").is_some_and(|l| l >= 1.0) {
                return None;
            }
            let p = element_pos(e, &pos)?;
            bbox.contains(p).then(|| Poi {
                kind: kind.to_string(),
                category: category.to_string(),
                pos: p,
            })
        })
        .collect()
}

/// Nœuds portant le tag `key=value`, situés dans `bbox`.
pub fn tagged_nodes(elements: &[Element], bbox: &Rect, key: &str, value: &str) -> Vec<[f32; 2]> {
    let pos = node_positions(elements);
    elements
        .iter()
        .filter(|e| e.kind == "node" && e.has(key, value))
        .filter_map(|e| pos.get(&e.id).copied())
        .filter(|p| bbox.contains(*p))
        .collect()
}

/// Ways ouverts choisis par `keep`, en polylignes coupées sur `bbox` (comme `roads`).
/// Un nœud absent des données compte comme hors zone.
pub fn lines(
    elements: &[Element],
    bbox: &Rect,
    keep: impl Fn(&Element) -> bool,
) -> Vec<Vec<[f32; 2]>> {
    let pos = node_positions(elements);
    let mut out = Vec::new();
    for way in elements.iter().filter(|e| e.kind == "way" && keep(e)) {
        let pts: Vec<Option<[f32; 2]>> = way.nodes.iter().map(|id| pos.get(id).copied()).collect();
        for run in pts.split(|p| p.is_none_or(|p| !bbox.contains(p))) {
            if run.len() >= 2 {
                out.push(run.iter().flatten().copied().collect());
            }
        }
    }
    out
}

/// Vrai pour un chemin piéton linéaire : `footway` ou `pedestrian`, sauf les surfaces
/// (`area=yes`, déjà comptées comme places), les couloirs souterrains et les passages couverts.
pub fn is_footway(e: &Element) -> bool {
    matches!(e.tag("highway"), Some("footway" | "pedestrian"))
        && !e.has("area", "yes")
        && !e.is_underground()
        && !e.is_inside_building()
}

/// Espaces verts : ways fermés tagués comme dans `GREEN_TAGS`, de centroïde dans `bbox`.
/// Pas de découpe : un parc qui déborde reste entier. Anneau ouvert, sens anti-horaire vu
/// de dessus. Les relations (multipolygones) sont ignorées.
pub fn green_areas(elements: &[Element], bbox: &Rect) -> Vec<Area> {
    let pos = node_positions(elements);
    elements
        .iter()
        .filter(|e| e.kind == "way" && GREEN_TAGS.iter().any(|(k, v)| e.has(k, v)))
        .filter(|e| e.nodes.len() >= 4 && e.nodes.first() == e.nodes.last())
        .filter_map(|e| {
            let ring: Vec<[f32; 2]> = e.nodes[1..]
                .iter()
                .map(|id| pos.get(id).copied())
                .collect::<Option<_>>()?;
            bbox.contains(centroid(&e.nodes, &pos)?).then(|| Area {
                outer: orient(ring, true),
                holes: vec![],
            })
        })
        .filter(|a| is_ccw_from_above(&a.outer)) // anneau d'aire nulle : pas de sens, rejeté
        .collect()
}

/// Centroïde des nœuds d'un way. Le nœud de fermeture d'un way fermé n'est compté qu'une fois.
fn centroid(ids: &[u64], pos: &HashMap<u64, [f32; 2]>) -> Option<[f32; 2]> {
    let ids = match ids {
        [first, .., last] if first == last => &ids[1..],
        _ => ids,
    };
    let pts: Vec<_> = ids.iter().map(|id| pos.get(id)).collect::<Option<_>>()?;
    let n = pts.len() as f32;
    let sum = pts
        .iter()
        .fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
    (n > 0.0).then(|| [sum[0] / n, sum[1] / n])
}

/// Point d'apparition : la place dont le nom contient `square` (sans casse, tiret = espace ; nom
/// donné par le profil de ville), sinon l'hôtel de ville.
pub fn find_spawn<'a>(landmarks: &'a [Landmark], square: &str) -> Option<&'a Landmark> {
    let norm = |s: &str| s.to_lowercase().replace('-', " ");
    let needle = norm(square);
    landmarks
        .iter()
        .find(|l| {
            l.kind == "square" && l.name.as_deref().is_some_and(|n| norm(n).contains(&needle))
        })
        .or_else(|| landmarks.iter().find(|l| l.kind == "townhall"))
}

/// Le repère de type `kind` le plus proche de `from`.
pub fn nearest<'a>(landmarks: &'a [Landmark], kind: &str, from: [f32; 2]) -> Option<&'a Landmark> {
    let dist2 = |p: [f32; 2]| (p[0] - from[0]).powi(2) + (p[1] - from[1]).powi(2);
    landmarks
        .iter()
        .filter(|l| l.kind == kind)
        .min_by(|a, b| dist2(a.pos).total_cmp(&dist2(b.pos)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projection::origin;

    /// Nom de place neutre pour les tests de `find_spawn`.
    const SQUARE: &str = "Place Test";

    fn landmark(kind: &str, name: &str, x: f32) -> Landmark {
        let name = Some(name.to_string());
        let (kind, pos) = (kind.to_string(), [x, 0.0]);
        Landmark { kind, name, pos }
    }

    /// Trois nœuds à l'origine, 0,001° à l'est et 0,001° au nord-est, plus `ways`.
    fn elements(ways: &str) -> Vec<Element> {
        let (lon, lat) = origin();
        let json = format!(
            r#"{{"elements": [
                {{"type": "node", "id": 1, "lon": {lon}, "lat": {lat}}},
                {{"type": "node", "id": 2, "lon": {}, "lat": {lat}}},
                {{"type": "node", "id": 3, "lon": {}, "lat": {}}},
                {ways}
            ]}}"#,
            lon + 0.001,
            lon + 0.001,
            lat + 0.001
        );
        serde_json::from_str::<OsmFile>(&json)
            .expect("JSON de test")
            .elements
    }

    #[test]
    fn underground_and_covered_ways_are_dropped_but_not_underpasses() {
        let way = |id: u32, tags: &str| {
            format!(
                r#"{{"type":"way","id":{id},"nodes":[1,2],"tags":{{"highway":"primary"{tags}}}}}"#
            )
        };
        let all = elements(
            &[
                way(10, ""),
                way(11, r#","layer":"-1""#),
                way(12, r#","tunnel":"yes","layer":"-1""#),
                way(13, r#","tunnel":"building_passage""#),
                way(14, r#","level":"-2""#),
            ]
            .join(","),
        );
        let ids: Vec<u64> = roads(&all, &BIG).iter().map(|r| r.id).collect();
        assert_eq!(ids, [10, 11]);

        let shops = elements(
            r#"{"type":"way","id":20,"nodes":[1,2],"tags":{"shop":"books","level":"0;1"}},
               {"type":"way","id":21,"nodes":[1,2],"tags":{"shop":"books","level":"-1"}},
               {"type":"way","id":22,"nodes":[1,2],"tags":{"shop":"books","level":"2"}}"#,
        );
        assert_eq!(pois(&shops, &BIG).len(), 1);
    }

    #[test]
    fn exports_named_neighborhoods_and_closed_boundaries() {
        let all = elements(
            r#"{"type":"way","id":9,"nodes":[1,2,3,1],"tags":{"place":"quarter","name":"Centre"}}"#,
        );
        let exported = neighborhoods(&all, &BIG);
        assert_eq!(exported.len(), 1);
        assert_eq!(exported[0].name, "Centre");
        assert_eq!(exported[0].boundary.len(), 4);
    }

    const BIG: Rect = Rect {
        min: [-1000.0, -1000.0],
        max: [1000.0, 1000.0],
    };

    #[test]
    fn class_filter() {
        let classes =
            "primary residential service primary_link footway path steps cycleway pedestrian";
        let ways: Vec<String> = classes
            .split(' ')
            .enumerate()
            .map(|(i, c)| {
                format!(r#"{{"type":"way","id":{i},"nodes":[1,2],"tags":{{"highway":"{c}"}}}}"#)
            })
            .collect();
        let kept: Vec<_> = roads(&elements(&ways.join(",")), &BIG)
            .into_iter()
            .map(|r| r.class)
            .collect();
        assert_eq!(kept, ["primary", "residential", "service", "primary_link"]);
    }

    #[test]
    fn widths() {
        assert_eq!(road_width("primary", None), 8.0);
        assert_eq!(road_width("tertiary_link", None), 8.0);
        assert_eq!(road_width("residential", None), 6.0);
        assert_eq!(road_width("unclassified", None), 6.0);
        assert_eq!(road_width("service", None), 4.0);
        assert_eq!(road_width("living_street", None), 4.0);
        assert_eq!(road_width("residential", Some("2")), 2.0 * 3.0);
        assert_eq!(road_width("primary", Some("1")), 3.0);
        assert_eq!(road_width("primary", Some("2;3")), 8.0); // illisible → classe
    }

    #[test]
    fn oneway_reverse_roundabout_and_clip() {
        let ways = r#"
            {"type":"way","id":10,"nodes":[1,2,3],"tags":{"highway":"primary","oneway":"-1"}},
            {"type":"way","id":11,"nodes":[1,2],"tags":{"highway":"primary","junction":"roundabout"}},
            {"type":"way","id":12,"nodes":[1,2],"tags":{"highway":"primary","oneway":"no"}}"#;
        let r = roads(&elements(ways), &BIG);
        assert_eq!((r[0].nodes.clone(), r[0].oneway), (vec![3, 2, 1], true));
        assert!(r[1].oneway && !r[2].oneway);
        // Zone qui exclut le nœud 3 (au nord, z ≈ -111 m) : le way 10 perd son dernier nœud.
        let south = Rect {
            min: [-1000.0, -50.0],
            max: [1000.0, 50.0],
        };
        assert_eq!(roads(&elements(ways), &south)[0].nodes, [2, 1]);
    }

    #[test]
    fn closed_way_centroid() {
        let way = r#"{"type":"way","id":20,"nodes":[1,2,3,1],"tags":{"amenity":"police"}}"#;
        let l = &landmarks(&elements(way), &BIG)[0];
        assert_eq!(l.kind, "police");
        // Moyenne des 3 nœuds distincts : le nœud 1 n'est pas compté deux fois.
        let step = 111.2 * origin().1.to_radians().cos() as f32; // 0,001° de longitude (m)
        assert!((l.pos[0] - 2.0 * step / 3.0).abs() < 0.5, "{:?}", l.pos);
    }

    #[test]
    fn spawn_detection() {
        let townhall = landmark("townhall", "Hôtel de Ville", 1.0);
        let other = landmark("square", "Place Guadet", 2.0);
        let hyphen = landmark("square", "Place Test", 3.0);
        let space = landmark("square", "PLACE  TEST".replace("  ", " ").as_str(), 4.0);
        let pick = |ls: &[Landmark]| find_spawn(ls, SQUARE).map(|l| l.pos[0]);
        assert_eq!(pick(&[townhall.clone(), other.clone(), hyphen]), Some(3.0));
        assert_eq!(pick(&[townhall.clone(), space]), Some(4.0));
        assert_eq!(pick(&[other.clone(), townhall]), Some(1.0)); // repli
        assert_eq!(pick(&[other]), None);
    }

    #[test]
    fn pedestrian_area_is_square() {
        let way = r#"{"type":"way","id":30,"nodes":[1,2,3,1],"tags":
            {"highway":"pedestrian","area":"yes","name":"Place Test"}}"#;
        let ls = landmarks(&elements(way), &BIG);
        assert_eq!(
            find_spawn(&ls, SQUARE).map(|l| l.kind.as_str()),
            Some("square")
        );
    }

    /// Trois nœuds de base (voir `elements`) plus `extra` nœuds tagués à l'origine.
    fn tagged(extra: &[&str]) -> Vec<Element> {
        let (lon, lat) = origin();
        let nodes: Vec<String> = extra
            .iter()
            .enumerate()
            .map(|(i, tags)| {
                format!(
                    r#"{{"type":"node","id":{},"lon":{lon},"lat":{lat},"tags":{{{tags}}}}}"#,
                    100 + i
                )
            })
            .collect();
        elements(&nodes.join(","))
    }

    #[test]
    fn poi_filter_keeps_category_not_name() {
        let ps = pois(
            &tagged(&[
                r#""shop":"bakery","name":"Boulangerie Réelle""#,
                r#""amenity":"pharmacy","name":"Pharmacie Réelle""#,
                r#""amenity":"bank""#,
                r#""amenity":"atm""#,
                r#""amenity":"cafe""#,
                r#""amenity":"pub""#,
                r#""shop":"vacant""#,
                r#""shop":"yes""#,
                r#""amenity":"bench""#,
            ]),
            &BIG,
        );
        let got: Vec<_> = ps
            .iter()
            .map(|p| (p.kind.as_str(), p.category.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("shop", "bakery"),
                ("shop", "pharmacy"),
                ("bank", "bank"),
                ("atm", "atm"),
                ("food", "cafe"),
                ("bar", "pub"),
                ("shop", "yes"),
            ]
        );
    }

    #[test]
    fn poi_way_uses_centroid() {
        let way = r#"{"type":"way","id":40,"nodes":[1,2,3,1],"tags":{"shop":"clothes"}}"#;
        let p = &pois(&elements(way), &BIG)[0];
        assert_eq!(p.category, "clothes");
        assert!(p.pos[0] > 1.0, "{:?}", p.pos);
    }

    #[test]
    fn tagged_nodes_filter_and_bbox() {
        let els = tagged(&[
            r#""natural":"tree""#,
            r#""natural":"tree_row""#,
            r#""amenity":"bench""#,
        ]);
        assert_eq!(tagged_nodes(&els, &BIG, "natural", "tree"), [[0.0, 0.0]]);
        assert_eq!(tagged_nodes(&els, &BIG, "amenity", "bench").len(), 1);
        let far = Rect {
            min: [500.0, 500.0],
            max: [600.0, 600.0],
        };
        assert!(tagged_nodes(&els, &far, "natural", "tree").is_empty());
    }

    #[test]
    fn footway_lines_and_clip() {
        let ways = r#"
            {"type":"way","id":50,"nodes":[1,2,3],"tags":{"highway":"footway"}},
            {"type":"way","id":51,"nodes":[1,2],"tags":{"highway":"pedestrian"}},
            {"type":"way","id":52,"nodes":[1,2,3,1],"tags":{"highway":"pedestrian","area":"yes"}},
            {"type":"way","id":53,"nodes":[1,2],"tags":{"highway":"residential"}},
            {"type":"way","id":54,"nodes":[1,2,99],"tags":{"highway":"footway"}}"#;
        let ls = lines(&elements(ways), &BIG, is_footway);
        // 50 entier, 51, et 54 sans son nœud absent (99) ; ni la surface 52 ni la route 53.
        assert_eq!(ls.iter().map(Vec::len).collect::<Vec<_>>(), [3, 2, 2]);
        let south = Rect {
            min: [-1000.0, -50.0],
            max: [1000.0, 50.0],
        };
        assert_eq!(lines(&elements(ways), &south, is_footway)[0].len(), 2);
    }

    #[test]
    fn green_areas_closed_and_ccw() {
        let ways = r#"
            {"type":"way","id":60,"nodes":[1,2,3,1],"tags":{"leisure":"park"}},
            {"type":"way","id":61,"nodes":[1,3,2,1],"tags":{"landuse":"grass"}},
            {"type":"way","id":62,"nodes":[1,2,3],"tags":{"landuse":"grass"}},
            {"type":"way","id":63,"nodes":[1,2,3,1],"tags":{"landuse":"retail"}}"#;
        let g = green_areas(&elements(ways), &BIG);
        // 60 et 61 (sens opposés, remis dans le même sens) ; 62 n'est pas fermé, 63 pas vert.
        assert_eq!(g.len(), 2);
        assert!(
            g.iter()
                .all(|a| a.outer.len() == 3 && is_ccw_from_above(&a.outer))
        );
    }
}
