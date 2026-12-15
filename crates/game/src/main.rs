//! MiniVilleAuto : point d'entrée du jeu.

mod core;
mod hud;
mod map;
mod player;
mod police;
mod session;
mod vehicle;

use avian3d::prelude::PhysicsPlugins;
use bevy::diagnostic::{FrameTimeDiagnosticsPlugin, LogDiagnosticsPlugin};
use bevy::prelude::*;
use bevy::window::{PresentMode, WindowPlugin};

/// Options de lancement : `--low` (qualité basse), `--no-vsync` (mesures), `--bench` (3 endroits).
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let present_mode = if has("--no-vsync") {
        PresentMode::AutoNoVsync
    } else {
        PresentMode::AutoVsync
    };

    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                present_mode,
                ..default()
            }),
            ..default()
        }),
        FrameTimeDiagnosticsPlugin::default(),
        LogDiagnosticsPlugin::default(),
        core::CorePlugin,
        PhysicsPlugins::default(),
        map::MapPlugin,
        vehicle::VehiclePlugin,
        player::PlayerPlugin,
        police::PolicePlugin,
        session::SessionPlugin,
        hud::HudPlugin,
    ));
    if has("--low") {
        app.insert_resource(map::Quality::Low);
    }
    if has("--bench") {
        app.add_plugins(hud::BenchPlugin);
    }

    // Inspecteur de debug, seulement avec `--features dev` (F1 le cache ou l'affiche).
    #[cfg(feature = "dev")]
    app.add_plugins((
        bevy_inspector_egui::bevy_egui::EguiPlugin::default(),
        bevy_inspector_egui::quick::WorldInspectorPlugin::new()
            .run_if(|show: Res<hud::ShowInspector>| show.0),
    ));

    app.run();
}
