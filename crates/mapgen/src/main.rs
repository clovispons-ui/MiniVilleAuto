//! `cargo run -p mapgen --release` : lit `data/raw/`, écrit `assets/map/libourne.json`
//! et affiche des statistiques.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;

use mapgen::projection::{ORIGIN_LAT, ORIGIN_LON, project};
use mapgen::types::{Landmark, MAP_VERSION, MapFile, Rect};
use mapgen::{buildings, graph, osm, svg, water};

/// Zone jouable `[ouest, sud, est, nord]` en degrés (lon, lat), centrée sur l'origine.
const PLAY_BBOX: [f64; 4] = [-0.2500, 44.9100, -0.2360, 44.9200];
/// Zone des données : zone jouable + marge d'environ 150 m (identique à `tools/fetch_data.sh`).
const DATA_BBOX: [f64; 4] = [-0.2520, 44.9087, -0.2340, 44.9213];
/// Garage de recel `[lat, lon]` (attention : latitude d'abord). Nœud OSM 2504109387 du quai
/// du Général d'Amade, au bord de la Dordogne, à environ 300 m à l'ouest du point d'apparition.
const GARAGE_LATLON: [f64; 2] = [44.913_644_7, -0.248_234_2];

fn rect([west, south, east, north]: [f64; 4]) -> Rect {
    let [x0, z0] = project(west, north);
    let [x1, z1] = project(east, south);
    Rect {
        min: [x0 as f32, z0 as f32],
        max: [x1 as f32, z1 as f32],
    }
}

fn median(mut values: Vec<f32>) -> f32 {
    values.sort_by(f32::total_cmp);
    values[values.len() / 2]
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let raw = root.join("data/raw");
    let (play_bbox, data_bbox) = (rect(PLAY_BBOX), rect(DATA_BBOX));
    let (buildings, stats) = buildings::load_dir(&raw);
    let elements = osm::load_dir(&raw);
    let roads = osm::roads(&elements, &data_bbox);
    let landmarks = osm::landmarks(&elements, &data_bbox);
    let (water, ground) = water::load_dir(&raw, &data_bbox);
    let graph = graph::build(&roads, graph::playable_segment(play_bbox, &water));

    let spawn = osm::find_spawn(&landmarks).expect("ni place Abel-Surchamp ni hôtel de ville");
    let police = osm::nearest(&landmarks, "police", spawn.pos).expect("aucun amenity=police");
    let [lat, lon] = GARAGE_LATLON;
    let garage = project(lon, lat).map(|v| v as f32);
    assert!(
        play_bbox.contains(garage),
        "GARAGE_LATLON hors zone jouable"
    );
    let label = |l: &Landmark| format!("{:?} {:?}", l.name.as_deref().unwrap_or("?"), l.pos);
    let (spawn_label, police_label) = (label(spawn), label(police));
    let (spawn, police_station) = (spawn.pos, police.pos);

    let map = MapFile {
        version: MAP_VERSION,
        origin: [ORIGIN_LON, ORIGIN_LAT],
        play_bbox,
        data_bbox,
        buildings,
        roads,
        water,
        ground,
        graph,
        landmarks,
        spawn,
        police_station,
        garage,
    };

    let json = serde_json::to_vec(&map).expect("sérialisation de la map");
    let out = root.join("assets/map/libourne.json");
    fs::create_dir_all(root.join("assets/map")).expect("création de assets/map");
    fs::write(&out, &json).expect("écriture de assets/map/libourne.json");

    let b = &map.buildings;
    let in_play: Vec<_> = b
        .iter()
        .filter(|b| {
            let n = b.outer.len() as f32;
            let sum = b
                .outer
                .iter()
                .fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
            map.play_bbox.contains([sum[0] / n, sum[1] / n])
        })
        .collect();
    let holes: usize = b.iter().map(|b| b.holes.len()).sum();
    let vertices: usize = b
        .iter()
        .map(|b| b.outer.len() + b.holes.iter().map(Vec::len).sum::<usize>())
        .sum();

    println!("Zone jouable (m) : {:?}", map.play_bbox);
    println!("Zone des données (m) : {:?}", map.data_bbox);
    println!(
        "Bâtiments : {} (dont {} centrés dans la zone jouable), sur {} objets BD TOPO",
        b.len(),
        in_play.len(),
        stats.features
    );
    println!(
        "Polygones supprimés (< 4 m² ou dégénérés) : {}",
        stats.dropped
    );
    println!(
        "Hauteurs absentes : hauteur {} (→ 7 m), valeurs du toit {} (→ 2 m)",
        stats.missing_wall_h, stats.missing_roof_h
    );
    println!(
        "Médianes : wall_h {:.2} m, roof_h {:.2} m",
        median(b.iter().map(|b| b.wall_h).collect()),
        median(b.iter().map(|b| b.roof_h).collect())
    );
    println!(
        "Médianes dans la zone jouable : wall_h {:.2} m, roof_h {:.2} m",
        median(in_play.iter().map(|b| b.wall_h).collect()),
        median(in_play.iter().map(|b| b.roof_h).collect())
    );
    println!("Sommets : {vertices} ({holes} cours intérieures)");
    println!(
        "Fichier : assets/map/libourne.json, {:.2} Mo",
        json.len() as f64 / 1e6
    );

    let r = &map.roads;
    let in_play: HashSet<u64> = r
        .iter()
        .filter(|r| r.points.iter().any(|p| map.play_bbox.contains(*p)))
        .map(|r| r.id)
        .collect();
    let ways: HashSet<u64> = r.iter().map(|r| r.id).collect();
    println!(
        "Routes : {} morceaux ({} ways), dont {} ways dans la zone jouable (attendu ≈ 387)",
        r.len(),
        ways.len(),
        in_play.len()
    );
    println!(
        "Routes à sens unique : {}",
        r.iter().filter(|r| r.oneway).count()
    );
    let total = |v: &[mapgen::types::Area]| v.iter().map(water::area).sum::<f64>();
    let bbox_area = f64::from(map.data_bbox.max[0] - map.data_bbox.min[0])
        * f64::from(map.data_bbox.max[1] - map.data_bbox.min[1]);
    println!(
        "Eau : {} polygones, {:.0} m² ; sol : {} polygones, {:.0} m² ; somme / zone = {:.5}",
        map.water.len(),
        total(&map.water),
        map.ground.len(),
        total(&map.ground),
        (total(&map.water) + total(&map.ground)) / bbox_area
    );
    let g = &map.graph;
    println!(
        "Graphe : {} nœuds, {} arêtes ({} à sens unique), {:.1} km ; plus grande composante : {:.1} % des nœuds",
        g.nodes.len(),
        g.edges.len(),
        g.edges.iter().filter(|e| e.oneway).count(),
        g.edges.iter().map(|e| e.length).sum::<f32>() / 1000.0,
        100.0 * g.largest_component() as f32 / g.nodes.len() as f32
    );
    let mut kinds = BTreeMap::new();
    for l in &map.landmarks {
        *kinds.entry(l.kind.as_str()).or_insert(0) += 1;
    }
    println!("Repères : {kinds:?}");
    println!("Spawn : {spawn_label}");
    println!("Police : {police_label}");
    println!("Garage : {:?}", map.garage);

    let svg = svg::render(&map);
    fs::write(root.join("target/map_debug.svg"), &svg).expect("écriture de target/map_debug.svg");
    println!(
        "Aperçu : target/map_debug.svg, {:.2} Mo",
        svg.len() as f64 / 1e6
    );
}
