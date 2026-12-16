//! Mesure de performance (`--bench`) : la caméra va à 3 endroits, on relève fps moyen et minimum.
//! Sortie : lignes `BENCH ...` dans le log. Non utilisé en jeu normal.

use bevy::prelude::*;
use bevy::transform::TransformSystems;

use super::fps::FpsWindow;

/// Temps d'attente après l'arrivée à un endroit (s), pour laisser le rendu se stabiliser.
const WARMUP: f32 = 4.0;
/// Temps de mesure à chaque endroit (s).
const MEASURE: f32 = 8.0;

/// Endroits : nom, position de l'œil (1,8 m), point visé (centre de la bastide).
/// Coordonnées en mètres, repère du jeu (voir CLAUDE.md §7).
const SPOTS: [(&str, Vec3, Vec3); 3] = [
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
];

pub struct BenchPlugin;

impl Plugin for BenchPlugin {
    fn build(&self, app: &mut App) {
        // `min_fps` part de l'infini : le `Default` mettrait 0 et fausserait le minimum.
        app.insert_resource(Bench {
            min_fps: f32::INFINITY,
            ..default()
        })
        .add_systems(PostUpdate, run_bench.before(TransformSystems::Propagate))
        // Pas de menu en mesure : on part directement en partie.
        .add_systems(
            OnEnter(crate::core::AppState::MainMenu),
            |mut next: ResMut<NextState<crate::core::AppState>>| {
                next.set(crate::core::AppState::Playing)
            },
        );
    }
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
fn run_bench(
    mut bench: ResMut<Bench>,
    time: Res<Time>,
    mut cameras: Query<&mut Transform, With<Camera3d>>,
    meshes: Query<&ViewVisibility, With<Mesh3d>>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(&(name, eye, target)) = SPOTS.get(bench.spot) else {
        exit.write(AppExit::Success);
        return;
    };
    for mut cam in &mut cameras {
        *cam = Transform::from_translation(eye).looking_at(target, Vec3::Y);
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
    let visible = meshes.iter().filter(|v| v.get()).count();
    info!(
        "BENCH {name} : moyen {avg:.1} fps, min {:.1} fps, meshes visibles {visible}",
        bench.min_fps
    );
    bench.spot += 1;
    bench.t = 0.0;
    bench.frames = 0;
    bench.min_fps = f32::INFINITY;
    bench.window = FpsWindow::default();
}
