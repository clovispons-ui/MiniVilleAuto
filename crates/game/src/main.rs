//! MiniVilleAuto : point d'entrée du jeu.

mod core;
mod map;
mod player;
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
        player::PlayerPlugin,
    ));

    // Inspecteur de debug, seulement avec `--features dev`.
    #[cfg(feature = "dev")]
    app.add_plugins((
        bevy_inspector_egui::bevy_egui::EguiPlugin::default(),
        bevy_inspector_egui::quick::WorldInspectorPlugin::default(),
    ));

    app.run();
}
