//! `cargo run -p mapgen --release` : lit `data/raw/`, écrit `assets/map/libourne.json`
//! et affiche des statistiques.

use std::fs;
use std::path::Path;

use mapgen::buildings;
use mapgen::projection::{ORIGIN_LAT, ORIGIN_LON, project};
use mapgen::types::{MAP_VERSION, MapFile, Rect};

/// Zone jouable `[ouest, sud, est, nord]` en degrés (lon, lat), centrée sur l'origine.
const PLAY_BBOX: [f64; 4] = [-0.2500, 44.9100, -0.2360, 44.9200];
/// Zone des données : zone jouable + marge d'environ 150 m (identique à `tools/fetch_data.sh`).
const DATA_BBOX: [f64; 4] = [-0.2520, 44.9087, -0.2340, 44.9213];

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
    let (buildings, stats) = buildings::load_dir(&root.join("data/raw"));
    let map = MapFile {
        version: MAP_VERSION,
        origin: [ORIGIN_LON, ORIGIN_LAT],
        play_bbox: rect(PLAY_BBOX),
        data_bbox: rect(DATA_BBOX),
        buildings,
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
}
