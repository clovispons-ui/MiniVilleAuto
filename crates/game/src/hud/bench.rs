//! Mesure de performance (`--bench`) : la caméra va à 5 endroits, on relève fps moyen et minimum.
//! Sortie : lignes `BENCH ...` dans le log, et une capture d'écran par endroit dans
//! `target/bench/`. Non utilisé en jeu normal.
//!
//! Draw calls : Bevy 0.20.1 n'a pas de compteur, sauf ses traces `detailed_trace` (feature
//! qui recompile tout Bevy). Le `RenderDiagnosticsPlugin` ne mesure que des temps et des
//! statistiques de shaders. On compte donc, dans le monde de rendu, les commandes de dessin
//! préparées dans les phases 3D (opaque, alpha mask, transparent, ombres) : un appel par lot
//! multidraw, par bin regroupable et par entité non regroupable, comme `BinnedRenderPhase::render`.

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
/// Attente avant de quitter, le temps d'écrire la dernière capture (s).
const EXIT_DELAY: f32 = 1.0;
/// Dossier des captures d'écran du banc.
const SHOTS_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/bench");

/// Endroits : nom, position de l'œil (1,8 m), point visé (centre de la bastide).
/// Coordonnées en mètres, repère du jeu (voir CLAUDE.md §7).
/// Le 4e endroit (P27) regarde d'en haut le carrefour à feux du cours Tourny : marquages,
/// zébras, lignes d'arrêt et trottoirs y sont visibles sur la capture.
const SPOTS: [(&str, Vec3, Vec3); 15] = [
    (
        "Place Abel-Surchamp",
        Vec3::new(-138.1, 1.8, 12.5),
        Vec3::new(0.0, 1.0, 0.0),
    ),
    (
        "Quais",
        Vec3::new(-412.2, 1.8, 150.7),
        Vec3::new(0.0, 1.0, 0.0),
    ),
    (
        "Bord est",
        Vec3::new(540.0, 1.8, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
    ),
    (
        "Cours Tourny (vue haute)",
        Vec3::new(235.0, 28.0, -15.0),
        Vec3::new(272.0, 0.0, -62.0),
    ),
    // Le 5e endroit (P29) regarde depuis la place une rangée de commerces : vitrines et enseignes.
    (
        "Vitrines (place Abel-Surchamp)",
        Vec3::new(-138.1, 1.8, 12.5),
        Vec3::new(-118.4, 2.3, -9.1),
    ),
    // Les 6e et 7e (P31) regardent des voitures garées : voiture de course et sportive côte à côte,
    // puis camionnette. Les positions viennent du tirage à graine fixe du stationnement.
    (
        "Voitures de luxe",
        Vec3::new(-463.0, 1.6, -253.0),
        Vec3::new(-472.0, 0.7, -263.5),
    ),
    (
        "Camionnette",
        Vec3::new(292.0, 1.6, 76.0),
        Vec3::new(286.4, 0.9, 70.0),
    ),
    // Le 8e (P32) montre une voiture très abîmée : fumée et flammes (voir `demo_cars`).
    (
        "Voiture en feu",
        Vec3::new(-440.0, 1.8, -232.0),
        Vec3::new(-447.4, 1.0, -241.3),
    ),
    // Le 9e (P35) regarde une rue du centre : piétons sur les trottoirs.
    (
        "Piétons centre",
        Vec3::new(-112.4, 2.6, 19.7),
        Vec3::new(-87.7, 1.0, 48.5),
    ),
    // Le 10e (P38) regarde la porte d'une boutique, le 11e l'intérieur d'une banque (la pièce
    // est bâtie par `demo_cars`, comme si on y était entré).
    (
        "Porte de commerce",
        Vec3::new(-120.2, 2.0, 7.0),
        Vec3::new(-114.5, 1.1, 3.0),
    ),
    (
        "Intérieur banque",
        Vec3::new(5994.5, 2.9, 6003.6),
        Vec3::new(6001.0, 0.6, 5997.5),
    ),
    // Le 12e (P43) met en scène une fusillade : trois agents de police à pied tirent sur le
    // joueur, posé au point visé (voir `demo_cars`).
    (
        "Fusillade",
        Vec3::new(-138.1, 1.8, 12.5),
        Vec3::new(-114.0, 1.0, 12.0),
    ),
    // Le 13e (P33) ouvre la carte entière (touche M simulée) avec une destination posée.
    (
        "Carte entière",
        Vec3::new(-138.1, 1.8, 12.5),
        Vec3::new(0.0, 1.0, 0.0),
    ),
    // Le 14e (P48) joue la scène d'introduction d'une mission : plan de caméra scripté, bandes
    // noires et sous-titres (la caméra du banc se tait pendant la scène).
    (
        "Scène de mission",
        Vec3::new(-138.1, 1.8, 12.5),
        Vec3::new(-120.0, 1.0, 5.0),
    ),
    // Le 15e (P49) lance une course de rue : la colonne lumineuse marque la ligne de départ.
    (
        "Activité (course)",
        Vec3::new(-158.0, 2.2, 30.0),
        Vec3::new(-138.0, 6.0, 12.0),
    ),
];

/// Destination posée par le banc dès le début (elle apparaît sur la minimap de toutes les captures).
const BENCH_WAYPOINT: [f32; 2] = [60.0, 150.0];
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
        app.insert_resource(Bench {
            min_fps: f32::INFINITY,
            ..default()
        })
        .add_systems(PostUpdate, run_bench.before(TransformSystems::Propagate))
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
    /// Temps écoulé à l'endroit courant (warm-up inclus).
    t: f32,
    frames: u32,
    min_fps: f32,
    window: FpsWindow,
    /// Faux au premier passage : le `delta` de la première frame inclut le démarrage.
    started: bool,
}

/// Déplace la caméra (après la logique de la caméra en `Update`) et relève les fps.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn run_bench(
    mut bench: ResMut<Bench>,
    time: Res<Time>,
    mut cameras: Query<&mut Transform, With<Camera3d>>,
    scene: Res<crate::player::Cutscene>,
    meshes: Query<(&ViewVisibility, Has<NotShadowCaster>), With<Mesh3d>>,
    draws: Res<DrawCalls>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(&(name, eye, target)) = SPOTS.get(bench.spot) else {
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
        bench.started = true;
        return;
    }
    let dt = time.delta_secs();
    // Une frame de plus de 0,5 s = compilation de shaders au premier passage : ignorée.
    if dt > 0.5 {
        return;
    }
    bench.t += dt;
    if bench.t < WARMUP {
        return;
    }
    bench.frames += 1;
    if let Some((_, min)) = bench.window.push(dt) {
        bench.min_fps = bench.min_fps.min(min);
    }
    let measured = bench.t - WARMUP;
    if measured < MEASURE {
        return;
    }
    let avg = bench.frames as f32 / measured;
    let (mut visible, mut casters) = (0, 0);
    for (v, no_shadow) in &meshes {
        if v.get() {
            visible += 1;
            casters += usize::from(!no_shadow);
        }
    }
    info!(
        "BENCH {name} : moyen {avg:.1} fps, min {:.1} fps, meshes visibles {visible}, \
         draw calls {} (borne haute {} = {visible} + {casters} ombres)",
        bench.min_fps,
        draws.0.load(Ordering::Relaxed),
        visible + casters
    );
    let file = format!("{SHOTS_DIR}/{}.png", bench.spot + 1);
    if let Err(e) = std::fs::create_dir_all(SHOTS_DIR) {
        warn!("capture du banc impossible ({SHOTS_DIR}) : {e}");
    } else {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(file));
    }
    bench.spot += 1;
    bench.t = 0.0;
    bench.frames = 0;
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
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut wanted: ResMut<crate::core::WantedLevel>,
    mut player: Query<(&mut Transform, &mut avian3d::prelude::Position), With<crate::core::Player>>,
    officers: Option<Res<crate::police::OfficerAssets>>,
    thugs: Option<Res<crate::mission::ThugAssets>>,
    mut scene: ResMut<crate::player::Cutscene>,
    mut jobs: MessageWriter<crate::mission::ActivityRequest>,
    mut done: Local<[bool; SPOTS.len()]>,
) {
    if bench.spot == SPOT_INTERIOR && !done[SPOT_INTERIOR] {
        done[SPOT_INTERIOR] = true;
        crate::interior::bench_room(&mut commands, &mut meshes, &mut materials);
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
        let giver = Vec3::new(-120.0, 0.0, 5.0);
        scene.play(&lines, Some(crate::player::Shot::around(giver, 0.5)));
    }
    if bench.spot == SPOT_SHOOTOUT
        && !done[SPOT_SHOOTOUT]
        && let (Some(assets), Ok((mut tf, mut pos))) = (officers, player.single_mut())
    {
        done[SPOT_SHOOTOUT] = true;
        let target = SPOTS[SPOT_SHOOTOUT].2;
        let at = Vec3::new(target.x, tf.translation.y, target.z);
        tf.translation = at;
        pos.0 = at;
        // Niveau maximal : élite, barrages et hélicoptère (P44).
        wanted.stars = crate::police::rules::MAX_STARS;
        wanted.seen_timer = 0.0;
        // Trois voyous de mission, de l'autre côté (P47).
        if let Some(t) = &thugs {
            for k in 0..3 {
                crate::mission::spawn_thug(
                    &mut commands,
                    t,
                    at + Vec3::new(16.0, -0.9, -4.0 + 3.0 * k as f32),
                );
            }
        }
        crate::police::bench_squad(
            &mut commands,
            &assets,
            (at + Vec3::new(-14.0, 0.0, 3.0)).with_y(0.0),
            wanted.stars,
        );
    }
    // Une destination dès le départ ; la carte entière s'ouvre au dernier endroit.
    waypoint.0.get_or_insert(BENCH_WAYPOINT);
    if bench.spot == SPOT_MAP && !done[SPOT_MAP] {
        done[SPOT_MAP] = true;
        keys.press(Action::Map);
    } else if keys.pressed(Action::Map) {
        keys.release(Action::Map);
    }
    let Some(&(_, _, target)) = SPOTS.get(bench.spot) else {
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
