//! Mesure de performance (`--bench`) : la caméra va à 5 endroits, on relève fps moyen et minimum.
//! Sortie : lignes `BENCH ...` dans le log, et une capture d'écran par endroit dans
//! `target/bench/`. Non utilisé en jeu normal.
//!
//! Draw calls : Bevy 0.20.1 n'a pas de compteur, sauf ses traces `detailed_trace` (feature
//! qui recompile tout Bevy). Le `RenderDiagnosticsPlugin` ne mesure que des temps et des
//! statistiques de shaders. On compte donc, dans le monde de rendu, les commandes de dessin
//! préparées dans les phases 3D (opaque, alpha mask, transparent, ombres) : un appel par lot
//! multidraw, par bin regroupable et par entité non regroupable, comme `BinnedRenderPhase::render`.
//!
//! `--bench-detail` ajoute les triangles visibles par famille d'objets (nom sans numéro) : ce que
//! le processeur graphique reçoit après le tri par le champ de vision, avant l'occlusion.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use bevy::core_pipeline::core_3d::{AlphaMask3d, Opaque3d, Transparent3d};
use bevy::light::NotShadowCaster;
use bevy::pbr::Shadow;
use bevy::prelude::*;

use crate::input::Action;
use bevy::render::render_phase::{BinnedPhaseItem, ViewBinnedRenderPhases, ViewSortedRenderPhases};
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::transform::TransformSystems;

use super::fps::FpsWindow;

/// Temps d'attente après l'arrivée à un endroit (s), pour laisser le rendu se stabiliser.
const WARMUP: f32 = 4.0;
/// Temps de mesure à chaque endroit (s).
const MEASURE: f32 = 8.0;
/// Attente et mesure avec `--bench-fast` (s) : un tour de captures en une minute environ.
const FAST: (f32, f32) = (1.5, 2.0);
/// Attente avant de quitter, le temps d'écrire la dernière capture (s).
const EXIT_DELAY: f32 = 4.0;
/// Images lentes ignorées pendant l'attente, au plus : en rendu logiciel, elles le sont toutes.
const MAX_SKIPPED: u32 = 6;
/// Dossier des captures d'écran du banc.
const SHOTS_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/bench");

/// Place maximale du suivi « déjà fait » par endroit (le profil en donne 15 à 32).
const MAX_SPOTS: usize = mapgen::city::MAX_BENCH_SPOTS;

/// Endroit `i` du banc : nom, position de l'œil (1,8 m) et point visé, en mètres (repère du jeu,
/// voir CLAUDE.md §7). Les endroits viennent du profil de ville ; les rôles ci-dessous sont liés
/// aux indices (le profil doit garder cet ordre : voir `docs/CHANGER_DE_VILLE.md`).
fn spot(i: usize) -> Option<(&'static str, Vec3, Vec3)> {
    let s = crate::city::profile().bench_spots.get(i)?;
    Some((&s.name, Vec3::from(s.eye), Vec3::from(s.target)))
}

const SPOT_MAP: usize = 12;
const SPOT_SCENE: usize = 13;
const SPOT_ACTIVITY: usize = 14;
const SPOT_SHOOTOUT: usize = 11;
const SPOT_INTERIOR: usize = 10;

/// Indices des endroits où `demo_cars` met en scène la voiture garée la plus proche de la cible :
/// 5 = dérapage au frein à main (traces, fumée des pneus), 7 = voiture presque détruite.
const SPOT_DRIFT: usize = 5;
const SPOT_WRECK: usize = 7;

pub struct BenchPlugin;

impl Plugin for BenchPlugin {
    fn build(&self, app: &mut App) {
        // Compteur partagé entre le monde de rendu (écrit) et le monde principal (lu).
        let draws = DrawCalls::default();
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render
                .insert_resource(draws.clone())
                .add_systems(Render, count_draws.in_set(RenderSystems::Prepare));
        }
        app.insert_resource(draws);
        // `min_fps` part de l'infini : le `Default` mettrait 0 et fausserait le minimum.
        // `--bench-from=N` : démarre à l'endroit N (0 = le premier), pour rejouer un seul endroit.
        let from = std::env::args()
            .find_map(|a| a.strip_prefix("--bench-from=").and_then(|v| v.parse().ok()))
            .unwrap_or(0);
        // `--bench-only=1,3,9` : seulement ces endroits (0 = le premier).
        let only: Vec<usize> = std::env::args()
            .find_map(|a| {
                let list = a.strip_prefix("--bench-only=")?;
                Some(list.split(',').filter_map(|v| v.parse().ok()).collect())
            })
            .unwrap_or_default();
        let (warmup, measure) = if std::env::args().any(|a| a == "--bench-fast") {
            FAST
        } else {
            (WARMUP, MEASURE)
        };
        app.insert_resource(Bench {
            spot: only.first().copied().unwrap_or(from),
            only,
            warmup,
            measure,
            min_fps: f32::INFINITY,
            ..default()
        })
        .add_systems(
            PostUpdate,
            run_bench
                .before(crate::map::update_lod_cells)
                .in_set(crate::map::CameraPlaced)
                .before(TransformSystems::Propagate),
        )
        .add_systems(Update, demo_cars)
        // Pas de menu en mesure : on part directement en partie.
        .add_systems(
            OnEnter(crate::core::AppState::MainMenu),
            |mut next: ResMut<NextState<crate::core::AppState>>| {
                next.set(crate::core::AppState::Playing)
            },
        );
    }
}

/// Commandes de dessin de la dernière frame préparée (toutes vues : caméra et ombres).
#[derive(Resource, Clone, Default)]
struct DrawCalls(Arc<AtomicUsize>);

/// Commandes de dessin d'une phase « binned », toutes vues confondues.
fn binned<B: BinnedPhaseItem>(phases: &ViewBinnedRenderPhases<B>) -> usize {
    phases
        .values()
        .map(|p| {
            p.multidrawable_meshes.len()
                + p.batchable_meshes.len()
                + p.unbatchable_meshes
                    .values()
                    .map(|u| u.entities.len())
                    .sum::<usize>()
                + p.non_mesh_items
                    .values()
                    .map(|n| n.entities.len())
                    .sum::<usize>()
        })
        .sum()
}

/// Monde de rendu, après le tri des phases : compte les commandes de dessin de la frame.
fn count_draws(
    draws: Res<DrawCalls>,
    opaque: Option<Res<ViewBinnedRenderPhases<Opaque3d>>>,
    mask: Option<Res<ViewBinnedRenderPhases<AlphaMask3d>>>,
    shadow: Option<Res<ViewBinnedRenderPhases<Shadow>>>,
    transparent: Option<Res<ViewSortedRenderPhases<Transparent3d>>>,
) {
    let n = opaque.map_or(0, |p| binned(&p))
        + mask.map_or(0, |p| binned(&p))
        + shadow.map_or(0, |p| binned(&p))
        + transparent.map_or(0, |p| p.values().map(|v| v.items.len()).sum());
    draws.0.store(n, Ordering::Relaxed);
}

#[derive(Resource, Default)]
struct Bench {
    spot: usize,
    /// Endroits demandés par `--bench-only` (vide : tous).
    only: Vec<usize>,
    warmup: f32,
    measure: f32,
    /// Temps écoulé à l'endroit courant (warm-up inclus).
    t: f32,
    frames: u32,
    /// Images de plus de 0,5 s ignorées pendant l'attente.
    skipped: u32,
    /// Durée de chaque image mesurée (ms).
    times: Vec<f32>,
    min_fps: f32,
    window: FpsWindow,
    /// Faux tant que l'écran de chargement est affiché : le chrono n'a pas commencé.
    started: bool,
}

/// Endroit suivant : le prochain de la liste `only`, ou `spot + 1` si elle est vide. Après le
/// dernier, un indice hors du profil, qui arrête le banc.
fn next_spot(spot: usize, only: &[usize]) -> usize {
    if only.is_empty() {
        return spot + 1;
    }
    let after = only.iter().position(|&s| s == spot).map_or(0, |i| i + 1);
    only.get(after).copied().unwrap_or(usize::MAX)
}

/// Triangles d'un maillage.
fn triangles(m: &Mesh) -> usize {
    m.indices().map_or_else(|| m.count_vertices(), |i| i.len()) / 3
}

/// Famille d'un objet : son nom sans numéro ni coordonnées (« Walls 3,-2 » donne « Walls »).
fn family(name: &str) -> String {
    name.split_whitespace()
        .take_while(|w| !w.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '#'))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Valeur sous laquelle se trouve la part `p` d'une liste triée (0 si elle est vide).
fn percentile(sorted: &[f32], p: f32) -> f32 {
    let last = sorted.len().saturating_sub(1);
    sorted
        .get((last as f32 * p).round() as usize)
        .copied()
        .unwrap_or(0.0)
}

/// Déplace la caméra (après la logique de la caméra en `Update`) et relève les fps.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn run_bench(
    mut bench: ResMut<Bench>,
    state: Res<State<crate::core::AppState>>,
    // Temps réel : le temps du jeu est plafonné à 250 ms par image, ce qui donnait « 4 fps »
    // partout en rendu logiciel, quel que soit le réglage.
    time: Res<Time<Real>>,
    mut cameras: Query<&mut Transform, crate::core::MainCamera>,
    scene: Res<crate::player::Cutscene>,
    meshes: Query<(
        &ViewVisibility,
        Has<NotShadowCaster>,
        &Mesh3d,
        Option<&Name>,
    )>,
    assets: Res<Assets<Mesh>>,
    draws: Res<DrawCalls>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let Some((name, eye, target)) = spot(bench.spot) else {
        bench.t += time.delta_secs();
        if bench.t > EXIT_DELAY {
            exit.write(AppExit::Success);
        }
        return;
    };
    if !scene.freezes() {
        for mut cam in &mut cameras {
            *cam = Transform::from_translation(eye).looking_at(target, Vec3::Y);
        }
    }
    if !bench.started {
        bench.started = *state.get() == crate::core::AppState::Playing;
        return;
    }
    let dt = time.delta_secs();
    // Une image de plus de 0,5 s pendant l'attente = compilation de shaders : elle ne compte pas.
    // Pendant la mesure, elle compte : c'est une vraie saccade (ou un rendu logiciel).
    if dt > 0.5 && bench.t < bench.warmup && bench.skipped < MAX_SKIPPED {
        bench.skipped += 1;
        return;
    }
    bench.t += dt;
    if bench.t < bench.warmup {
        return;
    }
    bench.frames += 1;
    bench.times.push(dt * 1000.0);
    if let Some((_, min)) = bench.window.push(dt) {
        bench.min_fps = bench.min_fps.min(min);
    }
    let measured = bench.t - bench.warmup;
    if measured < bench.measure {
        return;
    }
    let avg = bench.frames as f32 / measured;
    let (mut visible, mut casters) = (0, 0);
    let (mut tris, mut shadow_tris) = (0, 0);
    let mut families: HashMap<String, (usize, usize)> = HashMap::new();
    for (v, no_shadow, mesh, label) in &meshes {
        if v.get() {
            let n = assets.get(&mesh.0).map_or(0, triangles);
            visible += 1;
            tris += n;
            if !no_shadow {
                casters += 1;
                shadow_tris += n;
            }
            let f = families
                .entry(family(label.map_or("?", |l| l.as_str())))
                .or_default();
            f.0 += 1;
            f.1 += n;
        }
    }
    bench.times.sort_by(f32::total_cmp);
    let (p50, p99) = (
        percentile(&bench.times, 0.5),
        percentile(&bench.times, 0.99),
    );
    info!(
        "BENCH {name} : moyen {avg:.1} fps, min {:.1} fps, meshes visibles {visible}, \
         draw calls {} (borne haute {} = {visible} + {casters} ombres)",
        bench.min_fps,
        draws.0.load(Ordering::Relaxed),
        visible + casters
    );
    info!(
        "BENCH {name} : image médiane {p50:.1} ms, 99 % sous {p99:.1} ms, triangles {} k dont {} k \
         qui portent une ombre",
        tris / 1000,
        shadow_tris / 1000
    );
    if std::env::args().any(|a| a == "--bench-detail") {
        let mut list: Vec<_> = families.into_iter().collect();
        list.sort_by_key(|(_, (_, t))| std::cmp::Reverse(*t));
        for (label, (n, t)) in list.into_iter().take(16) {
            info!(
                "BENCH   {label:<24} {n:>5} meshes {:>6} k triangles",
                t / 1000
            );
        }
    }
    let file = format!("{SHOTS_DIR}/{}.png", bench.spot + 1);
    if let Err(e) = std::fs::create_dir_all(SHOTS_DIR) {
        warn!("capture du banc impossible ({SHOTS_DIR}) : {e}");
    } else {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(file));
    }
    bench.spot = next_spot(bench.spot, &bench.only);
    bench.t = 0.0;
    bench.frames = 0;
    bench.skipped = 0;
    bench.times.clear();
    bench.min_fps = f32::INFINITY;
    bench.window = FpsWindow::default();
}

/// Pendant le banc, « vole » la voiture garée la plus proche de la cible pour montrer les effets
/// de conduite de P32 (le banc ne conduit pas). Une seule fois par endroit.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy : requêtes filtrées
fn demo_cars(
    mut commands: Commands,
    mut keys: ResMut<ButtonInput<Action>>,
    mut waypoint: ResMut<super::minimap::Waypoint>,
    bench: Res<Bench>,
    parked: Query<(Entity, &Transform), (With<crate::core::Parked>, Without<crate::core::Player>)>,
    mut people: crate::player::rig::RigFactory,
    mut decor: crate::interior::Decorator,
    mut wanted: ResMut<crate::core::WantedLevel>,
    mut player: Query<(&mut Transform, &mut avian3d::prelude::Position), With<crate::core::Player>>,
    mut scene: ResMut<crate::player::Cutscene>,
    mut jobs: MessageWriter<crate::mission::ActivityRequest>,
    mut done: Local<[bool; MAX_SPOTS]>,
) {
    if bench.spot == SPOT_INTERIOR && !done[SPOT_INTERIOR] {
        done[SPOT_INTERIOR] = true;
        crate::interior::bench_room(&mut commands, &mut people, &mut decor);
    }
    if bench.spot == SPOT_ACTIVITY && !done[SPOT_ACTIVITY] {
        done[SPOT_ACTIVITY] = true;
        scene.play(&[], None); // coupe la scène du spot précédent
        jobs.write(crate::mission::ActivityRequest::Start(
            crate::mission::Kind::Race,
        ));
    }
    if bench.spot == SPOT_SCENE && !done[SPOT_SCENE] {
        done[SPOT_SCENE] = true;
        keys.press(Action::Map); // referme la carte du spot précédent
        let missions = crate::mission::script::load_all();
        // Deux introductions bout à bout : la scène dure plus longtemps que la mesure.
        let mut lines = crate::mission::script::lines(&missions[1].intro);
        lines.extend(crate::mission::script::lines(&missions[5].intro));
        let giver = spot(SPOT_SCENE).map_or(Vec3::ZERO, |s| s.2.with_y(0.0));
        scene.play(&lines, Some(crate::player::Shot::around(giver, 0.5)));
    }
    if bench.spot == SPOT_SHOOTOUT
        && !done[SPOT_SHOOTOUT]
        && let Ok((mut tf, mut pos)) = player.single_mut()
    {
        done[SPOT_SHOOTOUT] = true;
        let target = spot(SPOT_SHOOTOUT).map_or(Vec3::ZERO, |s| s.2);
        let at = Vec3::new(target.x, tf.translation.y, target.z);
        tf.translation = at;
        pos.0 = at;
        // Niveau maximal : élite, barrages et hélicoptère (P44).
        wanted.stars = crate::police::rules::MAX_STARS;
        wanted.seen_timer = 0.0;
        // Trois voyous de mission, de l'autre côté (P47).
        for k in 0..3 {
            crate::mission::spawn_thug(
                &mut commands,
                &mut people,
                at + Vec3::new(16.0, -0.9, -4.0 + 3.0 * k as f32),
            );
        }
        crate::police::bench_squad(
            &mut commands,
            &mut people,
            (at + Vec3::new(-14.0, 0.0, 3.0)).with_y(0.0),
            wanted.stars,
        );
    }
    // Une destination dès le départ ; la carte entière s'ouvre au dernier endroit.
    waypoint
        .0
        .get_or_insert(crate::city::profile().bench_waypoint);
    if bench.spot == SPOT_MAP && !done[SPOT_MAP] {
        done[SPOT_MAP] = true;
        keys.press(Action::Map);
    } else if keys.pressed(Action::Map) {
        keys.release(Action::Map);
    }
    let Some((_, _, target)) = spot(bench.spot) else {
        return;
    };
    if !matches!(bench.spot, SPOT_DRIFT | SPOT_WRECK) || done[bench.spot] {
        return;
    }
    let Some((car, _)) = parked.iter().min_by(|a, b| {
        let d = |t: &Transform| t.translation.distance_squared(target);
        d(a.1).total_cmp(&d(b.1))
    }) else {
        return;
    };
    done[bench.spot] = true;
    let mut car = commands.entity(car);
    car.remove::<(
        crate::core::Parked,
        avian3d::prelude::LinearDamping,
        avian3d::prelude::AngularDamping,
    )>();
    if bench.spot == SPOT_DRIFT {
        car.insert(crate::core::VehicleInput {
            throttle: 1.0,
            steer: 0.7,
            handbrake: true,
        });
    } else {
        car.insert((
            crate::core::VehicleInput::default(),
            crate::core::VehicleHealth { hp: 12.0 },
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::{family, next_spot, percentile};

    #[test]
    fn bench_visits_every_spot_or_only_the_listed_ones() {
        assert_eq!(next_spot(3, &[]), 4);
        assert_eq!(next_spot(1, &[1, 9, 4]), 9);
        assert_eq!(next_spot(4, &[1, 9, 4]), usize::MAX);
    }

    #[test]
    fn names_group_by_family() {
        assert_eq!(family("Walls 3,-2"), "Walls");
        assert_eq!(family("Lamp heads -1,4"), "Lamp heads");
        assert_eq!(family("Neon 0,1 #2"), "Neon");
        assert_eq!(family("Chair"), "Chair");
    }

    #[test]
    fn percentile_reads_a_sorted_list() {
        let v = [1.0, 2.0, 3.0, 4.0, 50.0];
        assert_eq!(percentile(&v, 0.5), 3.0);
        assert_eq!(percentile(&v, 0.99), 50.0);
        assert_eq!(percentile(&[], 0.5), 0.0);
    }
}
