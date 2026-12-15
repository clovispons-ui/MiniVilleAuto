//! MiniVilleAuto : point d'entrée du jeu.

mod core;
mod map;
mod vehicle;

use avian3d::prelude::PhysicsPlugins;
use bevy::diagnostic::{FrameTimeDiagnosticsPlugin, LogDiagnosticsPlugin};
use bevy::prelude::*;

fn main() {
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins,
        FrameTimeDiagnosticsPlugin::default(),
        LogDiagnosticsPlugin::default(),
        core::CorePlugin,
        PhysicsPlugins::default(),
        map::MapPlugin,
        vehicle::VehiclePlugin,
    ))
    .add_systems(Startup, spawn_camera);

    // Inspecteur de debug, seulement avec `--features dev`.
    #[cfg(feature = "dev")]
    app.add_plugins((
        bevy_inspector_egui::bevy_egui::EguiPlugin::default(),
        bevy_inspector_egui::quick::WorldInspectorPlugin::default(),
    ));

    app.run();
}

/// Caméra de départ ; `vehicle::follow_camera` la déplace derrière la voiture.
fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Name::new("Camera"),
        Camera3d::default(),
        Transform::from_xyz(-138.0, 90.0, 120.0).looking_at(Vec3::new(-138.0, 0.0, 12.0), Vec3::Y),
    ));
}
