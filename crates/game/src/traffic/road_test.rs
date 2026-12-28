//! Essai sur route : la vraie conduite (`drive_traffic`) et la vraie physique, sans image, sur la
//! vraie carte. On regarde ce que l'œil verrait : les voitures tiennent leur voie, se servent de
//! toutes les files, ne s'accrochent pas et ne restent pas bloquées.

use std::collections::HashMap;

use super::*;
use crate::vehicle::{car_physics, headless_app};
use mapgen::rng::XorShift64;

const CAR_SIZE: Vec3 = Vec3::new(1.85, 1.45, 4.6);
/// Voitures, durée de l'essai (s) et rayon de la zone où elles partent (m).
const CARS: usize = 34;
const SECS: usize = 70;
const AREA: f32 = 230.0;

/// Ce qu'on a vu pendant l'essai.
#[derive(Default, Debug)]
struct Seen {
    /// Chocs entre deux voitures.
    crashes: usize,
    /// Écart moyen et plus grand écart à la trajectoire (m).
    drift: (f32, f32),
    /// Plus long arrêt sans repartir (s), et voitures arrêtées plus de 25 s à la fin.
    longest: f32,
    stuck: usize,
    /// Relevés par numéro de file, dans les rues à plusieurs voies.
    lanes: HashMap<usize, usize>,
    /// Changements de voie et contournements.
    changes: usize,
    detours: usize,
    speed: f32,
}

#[derive(Resource, Default)]
struct Hits(usize);

fn count_hits(mut hits: MessageReader<CollisionStart>, mut total: ResMut<Hits>) {
    total.0 += hits.read().count();
}

/// Une partie sans image, avec la conduite du trafic sur la carte de la ville.
fn road_app(seed: u64) -> (App, Graph, Net) {
    let text = std::fs::read_to_string(crate::city::map_file()).expect("map générée");
    let map: MapFile = serde_json::from_str(&text).expect("map lisible");
    let graph = map.graph.clone();
    let net = Net::new(&graph, &MapData(map));
    let mut app = headless_app();
    app.add_message::<Honk>()
        .init_resource::<TrafficLights>()
        .init_resource::<WantedLevel>()
        .init_resource::<Hits>()
        .insert_resource(GameRng(XorShift64::new(seed ^ 0x51)))
        .add_systems(
            Update,
            (
                |time: Res<Time>, mut l: ResMut<TrafficLights>| l.time += time.delta_secs(),
                drive_traffic,
                count_hits,
            ),
        );
    (app, graph, net)
}

/// La carrosserie d'une voiture en `pos`, tournée vers `dir`.
fn body(pos: Vec2, dir: Vec2) -> impl Bundle {
    (
        Vehicle {
            kind: crate::core::VehicleKind::City,
            value: 0,
        },
        VehicleInput::default(),
        Transform::from_xyz(pos.x, CAR_SIZE.y / 2.0, pos.y)
            .looking_to(Vec3::new(dir.x, 0.0, dir.y), Vec3::Y),
        car_physics(CAR_SIZE),
        CollisionEventsEnabled,
    )
}

/// Lâche `CARS` voitures autour de `center` et les regarde rouler.
fn try_road(center: Vec2, seed: u64) -> Seen {
    let mut rng = XorShift64::new(seed);
    let (mut app, graph, net) = road_app(seed);
    let lines: Vec<(usize, Vec<Vec2>)> = net
        .spawnable
        .iter()
        .map(|&i| (i, graph.edges[i].points.iter().map(|p| to_v2(*p)).collect()))
        .collect();
    let pieces = Pieces::in_ring(
        lines.iter().map(|(i, p)| (*i, p.as_slice())),
        center,
        0.0,
        AREA,
    );
    let mut taken: Vec<Vec2> = Vec::new();
    let mut cars = Vec::new();
    while taken.len() < CARS {
        let (edge, along) = pieces.pick(rng.next_f32()).expect("des rues");
        let forward = net.lanes[edge]
            .only
            .unwrap_or(graph.edges[edge].oneway || rng.chance(0.5));
        let lane = rng.below(net.lanes[edge].offsets.len());
        let first = leg(&graph, &net.lanes, edge, forward, lane);
        let Some((pos, dir)) = point_along(&first.path, along) else {
            continue;
        };
        if taken.iter().any(|t| t.distance(pos) < 9.0) {
            continue;
        }
        taken.push(pos);
        let next = pick_next(&graph, &net, &first, rng.next_f32(), false);
        cars.push(
            app.world_mut()
                .spawn((body(pos, dir), Traffic, TrafficAi::new(first, next)))
                .id(),
        );
    }
    app.insert_resource(RoadGraph(graph)).insert_resource(net);
    app.finish();
    app.cleanup();

    let mut seen = Seen::default();
    let mut last: HashMap<Entity, (usize, Vec<Vec2>, bool)> = HashMap::new();
    let mut n = 0;
    for step in 0..SECS * 64 {
        app.update();
        if step % 8 != 0 {
            continue;
        }
        for &car in &cars {
            let e = app.world().entity(car);
            let (Some(ai), Some(tf), Some(v)) = (
                e.get::<TrafficAi>(),
                e.get::<Transform>(),
                e.get::<LinearVelocity>(),
            ) else {
                continue;
            };
            let pos = tf.translation.xz();
            let off = ai
                .route
                .path
                .windows(2)
                .map(|w| rules::closest(w[0], w[1], pos).distance(pos))
                .fold(f32::MAX, f32::min);
            n += 1;
            seen.drift.0 += off;
            seen.drift.1 = seen.drift.1.max(off);
            seen.speed += v.length();
            // Un feu rouge ou une file au feu ne comptent pas comme un blocage.
            if ai.why != "feu" {
                seen.longest = seen.longest.max(ai.stopped);
            }
            if ai.cur.offsets.len() > 1 {
                *seen.lanes.entry(ai.cur.lane).or_default() += 1;
            }
            let now = (ai.cur.lane, ai.cur.axis.clone(), ai.detour.is_some());
            if let Some(old) = last.insert(car, now.clone()) {
                seen.changes += usize::from(old.1 == now.1 && old.0 != now.0);
                seen.detours += usize::from(!old.2 && now.2);
            }
        }
    }
    seen.drift.0 /= n as f32;
    seen.speed /= n as f32;
    seen.crashes = app.world().resource::<Hits>().0;
    seen.stuck = cars
        .iter()
        .filter(|c| {
            app.world()
                .entity(**c)
                .get::<TrafficAi>()
                .is_some_and(|ai| ai.stopped > 25.0 && ai.why != "feu")
        })
        .count();
    seen
}

/// Ce qu'on attend d'une circulation normale.
fn check(name: &str, s: &Seen) {
    println!("{name} : {s:?}");
    assert!(s.crashes <= 2, "{name} : {} chocs", s.crashes);
    assert!(s.drift.0 < 0.35, "{name} : {:.2} m d'écart", s.drift.0);
    assert_eq!(s.stuck, 0, "{name} : voitures bloquées");
    assert!(s.speed > 4.5, "{name} : {:.1} m/s", s.speed);
    // Toutes les files servent : aucune n'est vide, aucune ne prend presque tout.
    let seen: usize = s.lanes.values().sum();
    let share =
        |lane: usize| s.lanes.get(&lane).copied().unwrap_or(0) as f32 / seen.max(1) as f32 * 100.0;
    assert!(share(0) > 10.0 && share(1) > 10.0, "{name} : file vide");
    for lane in 0..4 {
        assert!(share(lane) < 65.0, "{name} : file {lane}, {}", share(lane));
    }
    assert!(s.changes > 5, "{name} : {} changements de voie", s.changes);
}

#[test]
fn a_busy_district_keeps_flowing() {
    let start = {
        let text = std::fs::read_to_string(crate::city::map_file()).expect("map générée");
        let map: MapFile = serde_json::from_str(&text).expect("map lisible");
        Vec2::from(map.spawn)
    };
    check("quartier de départ", &try_road(start, 7));
}

/// L'avenue la plus large, et l'autre bout de la carte.
#[test]
fn big_avenues_use_every_lane() {
    let (_, graph, net) = road_app(1);
    let widest = net
        .spawnable
        .iter()
        .max_by(|a, b| {
            let room = |i: usize| net.lanes[i].offsets.len() as f32 * graph.edges[i].length;
            room(**a).total_cmp(&room(**b))
        })
        .expect("une avenue");
    let middle = &graph.edges[*widest].points;
    check(
        "avenue",
        &try_road(Vec2::from(middle[middle.len() / 2]), 21),
    );
}

/// Une voiture en panne dans une rue à une seule file par sens : on la contourne.
#[test]
fn drivers_go_around_a_broken_down_car() {
    let (mut app, graph, net) = road_app(3);
    let street = net
        .spawnable
        .iter()
        .copied()
        .find(|&i| {
            let e = &graph.edges[i];
            !e.oneway
                && net.lanes[i].only.is_none()
                && net.lanes[i].offsets.len() == 1
                && e.length > 95.0
        })
        .expect("une rue à double sens");
    let first = leg(&graph, &net.lanes, street, true, 0);
    let (me, dir) = point_along(&first.path, 8.0).expect("départ");
    let (wreck, along) = point_along(&first.path, 45.0).expect("obstacle");
    let next = pick_next(&graph, &net, &first, 0.5, false);
    let car = app
        .world_mut()
        .spawn((body(me, dir), Traffic, TrafficAi::new(first, next)))
        .id();
    app.world_mut().spawn(body(wreck, along));
    app.insert_resource(RoadGraph(graph)).insert_resource(net);
    app.finish();
    app.cleanup();
    let mut passed = f32::INFINITY;
    for step in 0..30 * 64 {
        app.update();
        let at = app.world().get::<Transform>(car).expect("voiture");
        if passed.is_infinite() && (at.translation.xz() - wreck).dot(along) > 8.0 {
            passed = step as f32 / 64.0;
        }
    }
    assert!(passed < 25.0, "jamais passée");
    assert_eq!(app.world().resource::<Hits>().0, 0, "sans la toucher");
}
