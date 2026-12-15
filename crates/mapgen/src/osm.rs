//! OSM (JSON de l'API, `data/raw/osm_*.json`) : routes carrossables et repères.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde::Deserialize;

use crate::projection::project;
use crate::read_pages;
use crate::types::{Landmark, Rect, Road};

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
/// Place d'apparition, cherchée dans les noms sans casse et avec tiret = espace.
pub const SPAWN_SQUARE: &str = "Abel-Surchamp";

/// Tag OSM `(clé, valeur)` → type de repère.
const LANDMARK_TAGS: [(&str, &str, &str); 5] = [
    ("amenity", "police", "police"),
    ("amenity", "townhall", "townhall"),
    ("amenity", "place_of_worship", "place_of_worship"),
    ("railway", "station", "station"),
    ("place", "square", "square"),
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
            let p = match e.kind.as_str() {
                "node" => pos.get(&e.id).copied(),
                "way" => centroid(&e.nodes, &pos),
                _ => None,
            }?;
            bbox.contains(p).then(|| Landmark {
                kind: kind.to_string(),
                name: e.tag("name").map(str::to_string),
                pos: p,
            })
        })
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

/// Point d'apparition : la place dont le nom contient `SPAWN_SQUARE`, sinon l'hôtel de ville.
pub fn find_spawn(landmarks: &[Landmark]) -> Option<&Landmark> {
    let norm = |s: &str| s.to_lowercase().replace('-', " ");
    let needle = norm(SPAWN_SQUARE);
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
    use crate::projection::{ORIGIN_LAT, ORIGIN_LON};

    fn landmark(kind: &str, name: &str, x: f32) -> Landmark {
        let name = Some(name.to_string());
        let (kind, pos) = (kind.to_string(), [x, 0.0]);
        Landmark { kind, name, pos }
    }

    /// Trois nœuds à l'origine, 0,001° à l'est et 0,001° au nord-est, plus `ways`.
    fn elements(ways: &str) -> Vec<Element> {
        let (lon, lat) = (ORIGIN_LON, ORIGIN_LAT);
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
        assert!((l.pos[0] - 2.0 * 78.7 / 3.0).abs() < 0.5, "{:?}", l.pos);
    }

    #[test]
    fn spawn_detection() {
        let townhall = landmark("townhall", "Hôtel de Ville", 1.0);
        let other = landmark("square", "Place Guadet", 2.0);
        let hyphen = landmark("square", "Place Abel-Surchamp", 3.0);
        let space = landmark("square", "PLACE ABEL SURCHAMP", 4.0);
        let pick = |ls: &[Landmark]| find_spawn(ls).map(|l| l.pos[0]);
        assert_eq!(pick(&[townhall.clone(), other.clone(), hyphen]), Some(3.0));
        assert_eq!(pick(&[townhall.clone(), space]), Some(4.0));
        assert_eq!(pick(&[other.clone(), townhall]), Some(1.0)); // repli
        assert_eq!(pick(&[other]), None);
    }

    #[test]
    fn pedestrian_area_is_square() {
        let way = r#"{"type":"way","id":30,"nodes":[1,2,3,1],"tags":
            {"highway":"pedestrian","area":"yes","name":"Place Abel Surchamp"}}"#;
        let ls = landmarks(&elements(way), &BIG);
        assert_eq!(find_spawn(&ls).map(|l| l.kind.as_str()), Some("square"));
    }
}
