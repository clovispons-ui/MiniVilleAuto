//! `cargo run -p mapgen --release [-- --city=<id>]` : lit le profil `assets/cities/<id>.json` et
//! `data/raw/`, écrit `assets/map/<id>.json` et affiche des statistiques.
//! `--print-bbox`, `--print-horizon-bbox` et `--print-raw-dir` servent à `tools/fetch_data.sh`.

use std::collections::{BTreeMap, HashSet};
use std::fs;

use mapgen::city::{self, DEFAULT_CITY};
use mapgen::projection::{project, set_origin};
use mapgen::types::{Landmark, MAP_VERSION, MapFile, Rect};
use mapgen::{airfield, buildings, district, graph, osm, svg, water};

/// Distance maximale (m) entre un passage piéton ou un feu et son nœud du graphe.
const ATTACH_MAX: f32 = 40.0;
/// Un bâtiment centré à moins de cette distance (m) d'un monument du profil est son socle.
const MONUMENT_BASE: f32 = 6.0;
/// Les bâtiments lointains restent à cette distance (m) du terrain d'aviation.
const HORIZON_CLEARANCE: f32 = 45.0;

fn rect([west, south, east, north]: [f64; 4]) -> Rect {
    let [x0, z0] = project(west, north);
    let [x1, z1] = project(east, south);
    Rect {
        min: [x0 as f32, z0 as f32],
        max: [x1 as f32, z1 as f32],
    }
}

fn centroid(ring: &[[f32; 2]]) -> [f32; 2] {
    let n = ring.len().max(1) as f32;
    let s = ring
        .iter()
        .fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
    [s[0] / n, s[1] / n]
}

fn median(mut values: Vec<f32>) -> f32 {
    values.sort_by(f32::total_cmp);
    values[values.len() / 2]
}

/// Identifiant de la ville : `--city=<id>` ou `--city <id>`, sinon `DEFAULT_CITY`.
fn city_arg(args: &[String]) -> String {
    for (i, a) in args.iter().enumerate() {
        if let Some(id) = a.strip_prefix("--city=") {
            return id.to_string();
        }
        if a == "--city" {
            return args.get(i + 1).cloned().unwrap_or_default();
        }
    }
    DEFAULT_CITY.to_string()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let profile = city::load_from_repo(&city_arg(&args)).unwrap_or_else(|e| {
        eprintln!("ERREUR : {e}");
        std::process::exit(1);
    });
    if args.iter().any(|a| a == "--print-bbox") {
        println!("{}", profile.print_bbox());
        return;
    }
    if args.iter().any(|a| a == "--print-raw-dir") {
        println!("{}", profile.raw_dir);
        return;
    }
    if args.iter().any(|a| a == "--print-horizon-bbox") {
        let Some(b) = profile.print_horizon_bbox() else {
            eprintln!("ERREUR : horizon_bbox absent du profil {}", profile.id);
            std::process::exit(1);
        };
        println!("{b}");
        return;
    }
    set_origin(profile.origin.lon, profile.origin.lat);
    let root = city::repo_root();
    let raw = root.join(&profile.raw_dir);
    let (play_bbox, data_bbox) = (
        rect(profile.play_bbox.array()),
        rect(profile.data_bbox.array()),
    );
    let (mut buildings, stats) = buildings::load_dir(&raw);
    // Le socle d'un monument du profil est aussi un « bâtiment » BD TOPO, sans intérêt ici.
    buildings.retain(|b| {
        let c = b
            .outer
            .iter()
            .fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
        let n = b.outer.len() as f32;
        let gap = |f: [f32; 2]| (c[0] / n - f[0]).hypot(c[1] / n - f[1]);
        !profile
            .monuments
            .iter()
            .any(|m| m.feet().any(|f| gap(f) < MONUMENT_BASE))
    });
    let elements = osm::load_dir(&raw);
    let mut roads = osm::roads(&elements, &data_bbox);
    let landmarks = osm::landmarks(&elements, &data_bbox);
    let fail = |e: String| -> ! {
        eprintln!("ERREUR : {e}");
        std::process::exit(1);
    };
    // Quartiers hors données (avenues, places, ponts) : ils prolongent les rues de la ville.
    let horizon_rect = profile.horizon_bbox.map(|hb| rect(hb.array()));
    let mut district = profile
        .districts
        .as_ref()
        .map_or_else(Default::default, |d| {
            district::build(d, &roads, horizon_rect.as_ref()).unwrap_or_else(|e| fail(e))
        });
    // Les données ont déjà leurs bâtiments : on n'en invente pas dans leur zone.
    district
        .buildings
        .retain(|b| !data_bbox.contains(centroid(&b.outer)));
    roads.extend(district.roads.iter().cloned());
    // L'eau des données brutes déborde de leur zone : on la garde sous les quartiers.
    let (water, ground, world, river) =
        water::load_dir_with(&raw, &data_bbox, &district.footprint, &district.decks);
    let wet = |p: [f32; 2]| water.iter().any(|a| district::inside(&a.outer, p));
    district
        .buildings
        .retain(|b| !b.outer.iter().any(|p| wet(*p)));
    district.trees.retain(|t| !wet(*t));
    district.horizon.retain(|b| !wet(b.center));
    // Terrain d'aviation : ses routes prolongent celles de la ville, la zone jouable s'agrandit.
    let outline = match &profile.airfield {
        Some(a) => {
            let extra = a.roads(&roads).unwrap_or_else(|e| fail(e));
            let outline = a
                .outline(&play_bbox, &roads, &district.shapes)
                .unwrap_or_else(|e| fail(e));
            roads.extend(extra);
            outline
        }
        None if !district.shapes.is_empty() => airfield::merge_outline(
            &play_bbox,
            district.shapes.iter().map(|r| airfield::ring_polygon(r)),
        )
        .unwrap_or_else(|e| fail(format!("districts : {e}"))),
        None => Vec::new(),
    };
    let dry = graph::dry_segment(&water);
    let mut graph = if outline.is_empty() {
        graph::build(&roads, graph::playable_segment(play_bbox, &water))
    } else {
        let inside = airfield::inside_outline(&outline);
        graph::build(&roads, |a, b| inside(a, b) && dry(a, b))
    };
    let isolated = graph.keep_largest_component();

    let spawn = osm::find_spawn(&landmarks, &profile.spawn_square)
        .expect("ni la place d'apparition du profil ni l'hôtel de ville");
    let police = osm::nearest(&landmarks, "police", spawn.pos).expect("aucun amenity=police");
    let garage = project(profile.garage.lon, profile.garage.lat).map(|v| v as f32);
    assert!(
        play_bbox.contains(garage),
        "garage du profil hors zone jouable"
    );
    let hospital_osm = project(profile.hospital.lon, profile.hospital.lat).map(|v| v as f32);
    let hospital_node = graph
        .nearest_node(hospital_osm)
        .expect("graphe routier vide");
    let hospital = graph.nodes[hospital_node as usize];
    assert!(
        play_bbox.contains(hospital_osm),
        "hôpital du profil hors zone jouable"
    );
    let crossing_pts = osm::tagged_nodes(&elements, &data_bbox, "highway", "crossing");
    let signal_pts = osm::tagged_nodes(&elements, &data_bbox, "highway", "traffic_signals");
    let crossings = graph.attach(&crossing_pts, ATTACH_MAX);
    let traffic_signals = graph.attach(&signal_pts, ATTACH_MAX);
    let label = |l: &Landmark| format!("{:?} {:?}", l.name.as_deref().unwrap_or("?"), l.pos);
    let (spawn_label, police_label) = (label(spawn), label(police));
    let spawn = profile
        .spawn
        .map_or(spawn.pos, |p| project(p.lon, p.lat).map(|v| v as f32));
    let police_station = police.pos;

    let known_ids: HashSet<String> = buildings.iter().map(|b| b.id.clone()).collect();
    let mut horizon_buildings = profile
        .horizon_bbox
        .map(|hb| buildings::load_horizon_dir(&raw, &data_bbox, &rect(hb.array()), &known_ids))
        .unwrap_or_default();
    // Les avenues ajoutées remplacent les boîtes lointaines qui étaient sur leur tracé.
    // Une grande boîte dont un coin déborde compte aussi : le joueur la traverserait.
    horizon_buildings.retain(|b| !buildings::footprint_points(b).any(|p| district.covers(p)));
    horizon_buildings.extend(district.horizon.iter().copied());
    if let Some(a) = &profile.airfield {
        horizon_buildings.retain(|b| !a.covers(b.center, HORIZON_CLEARANCE));
    }
    // Les passerelles des bateaux à quai : dans l'eau, il n'y a pas de sol sous les passants.
    let mut footways = osm::lines(&elements, &data_bbox, osm::is_footway);
    footways.retain(|f| !f.iter().all(|p| wet(*p)));
    let mut trees = osm::tagged_nodes(&elements, &data_bbox, "natural", "tree");
    trees.extend(district.trees.iter().copied());
    // Rien ne pousse sous un monument (piles de la tour, arc, bassins, colonnes).
    trees.retain(|t| {
        !profile.monuments.iter().any(|m| {
            let r = m.clear_radius();
            m.feet().any(|f| (t[0] - f[0]).hypot(t[1] - f[1]) < r)
        })
    });
    let mut green = osm::green_areas(&elements, &data_bbox);
    green.extend(district.green.iter().cloned());
    let mut neighborhoods = osm::neighborhoods(&elements, &data_bbox);
    neighborhoods.extend(district.neighborhoods.iter().cloned());
    buildings.extend(district.buildings.iter().cloned());

    let map = MapFile {
        version: MAP_VERSION,
        origin: [profile.origin.lon, profile.origin.lat],
        play_bbox,
        // Zone où l'eau et le sol sont découpés : celle des données, agrandie aux quartiers.
        data_bbox: world,
        buildings,
        roads,
        water,
        ground,
        graph,
        landmarks,
        spawn,
        police_station,
        garage,
        hospital,
        pois: osm::pois(&elements, &data_bbox),
        trees,
        tree_rows: osm::lines(&elements, &data_bbox, |e| e.has("natural", "tree_row")),
        benches: osm::tagged_nodes(&elements, &data_bbox, "amenity", "bench"),
        bus_stops: osm::tagged_nodes(&elements, &data_bbox, "highway", "bus_stop"),
        crossings,
        traffic_signals,
        footways,
        green,
        horizon_buildings,
        neighborhoods,
        outline,
        plazas: district.plazas.clone(),
        river,
    };

    let json = serde_json::to_vec(&map).expect("sérialisation de la map");
    let out = root.join(profile.map_path());
    fs::create_dir_all(root.join("assets/map")).expect("création de assets/map");
    fs::write(&out, &json).unwrap_or_else(|e| panic!("écriture de {} : {e}", out.display()));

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
        "Polygones supprimés (< 4 m², dégénérés, monuments sans hauteur) : {}",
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
        "Bâtiments lointains (horizon) : {}",
        map.horizon_buildings.len()
    );
    println!(
        "Fichier : {}, {:.2} Mo",
        profile.map_path(),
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
        "Routes : {} morceaux ({} ways), dont {} ways dans la zone jouable",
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
        "Graphe : {} nœuds, {} arêtes ({} à sens unique), {:.1} km ; {isolated} nœuds isolés retirés",
        g.nodes.len(),
        g.edges.len(),
        g.edges.iter().filter(|e| e.oneway).count(),
        g.edges.iter().map(|e| e.length).sum::<f32>() / 1000.0
    );
    let mut kinds = BTreeMap::new();
    for l in &map.landmarks {
        *kinds.entry(l.kind.as_str()).or_insert(0) += 1;
    }
    println!("Repères : {kinds:?}");
    println!("Spawn : {spawn_label}");
    println!("Police : {police_label}");
    println!("Garage : {:?}", map.garage);
    println!(
        "Hôpital : {:?} (nœud OSM à {:.1} m)",
        map.hospital,
        (map.hospital[0] - hospital_osm[0]).hypot(map.hospital[1] - hospital_osm[1])
    );
    let mut pois = BTreeMap::new();
    for p in &map.pois {
        *pois.entry(p.kind.as_str()).or_insert(0) += 1;
    }
    println!("Points d'intérêt : {pois:?}");
    println!(
        "Arbres : {} isolés, {} alignements ; bancs : {} ; arrêts de bus : {}",
        map.trees.len(),
        map.tree_rows.len(),
        map.benches.len(),
        map.bus_stops.len()
    );
    println!(
        "Passages piétons : {} rattachés sur {} ; feux : {} rattachés sur {} (≤ {ATTACH_MAX} m)",
        map.crossings.len(),
        crossing_pts.len(),
        map.traffic_signals.len(),
        signal_pts.len()
    );
    println!(
        "Chemins piétons : {} polylignes, {:.1} km ; espaces verts : {}",
        map.footways.len(),
        map.footways
            .iter()
            .flat_map(|l| l.windows(2))
            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
            .sum::<f32>()
            / 1000.0,
        map.green.len()
    );

    let svg = svg::render(&map);
    fs::create_dir_all(root.join("target")).expect("dossier target/");
    fs::write(root.join("target/map_debug.svg"), &svg).expect("écriture de target/map_debug.svg");
    println!(
        "Aperçu : target/map_debug.svg, {:.2} Mo",
        svg.len() as f64 / 1e6
    );
}
