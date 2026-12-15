//! MiniVilleAuto : point d'entrée du jeu.

mod core;
mod map;

use bevy::diagnostic::{FrameTimeDiagnosticsPlugin, LogDiagnosticsPlugin};
use bevy::prelude::*;

fn main() {
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins,
        FrameTimeDiagnosticsPlugin::default(),
        LogDiagnosticsPlugin::default(),
        core::CorePlugin,
        map::MapPlugin,
    ))
    .add_systems(Startup, spawn_camera);

    // Inspecteur de debug et caméra libre, seulement avec `--features dev`.
    #[cfg(feature = "dev")]
    app.add_plugins((
        bevy_inspector_egui::bevy_egui::EguiPlugin::default(),
        bevy_inspector_egui::quick::WorldInspectorPlugin::default(),
        bevy::camera_controller::free_camera::FreeCameraPlugin,
    ));

    app.run();
}

/// Caméra au-dessus de la place. En `dev` : caméra libre (WASD + clic droit, Shift = vite, QE = haut/bas).
fn spawn_camera(mut commands: Commands) {
    let camera = commands
        .spawn((
            Name::new("Camera"),
            Camera3d::default(),
            Transform::from_xyz(-138.0, 90.0, 120.0)
                .looking_at(Vec3::new(-138.0, 0.0, 12.0), Vec3::Y),
        ))
        .id();

    #[cfg(feature = "dev")]
    commands
        .entity(camera)
        .insert(bevy::camera_controller::free_camera::FreeCamera {
            walk_speed: 40.0,
            run_speed: 160.0,
            ..default()
        });
    #[cfg(not(feature = "dev"))]
    let _ = camera;
}
