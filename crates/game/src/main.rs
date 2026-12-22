//! MiniVilleAuto : point d'entrée du jeu.
#![allow(clippy::too_many_arguments, clippy::type_complexity)] // usuel avec Bevy : les systèmes ont beaucoup de paramètres.

mod audio;
mod city;
mod combat;
mod core;
mod hud;
mod input;
mod interior;
mod map;
mod mission;
mod npc;
mod player;
mod police;
mod session;
mod traffic;
mod vehicle;
mod world;

use avian3d::prelude::PhysicsPlugins;
use bevy::diagnostic::{FrameTimeDiagnosticsPlugin, LogDiagnosticsPlugin};
use bevy::prelude::*;
use bevy::window::{PresentMode, WindowPlugin};

/// Dossier `assets/` : à côté du binaire (archive de playtest), sinon celui du dépôt (`cargo run`,
/// où Bevy chercherait par défaut dans `crates/game/assets`).
fn asset_root() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("assets")))
        .filter(|p| p.join("models").is_dir())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets").into())
}

/// Options de lancement : `--low` (qualité basse), `--no-vsync` (mesures), `--bench` (5 endroits),
/// `--hour=22` (fige l'heure), `--rain` (pluie forte), `--city=<id>` (profil de ville),
/// `--quality=low|medium|high|ultra` (qualité graphique), `--blur=<px>` (flou de l'écran, essais),
/// `--showroom` (les voitures générées côte à côte, voir `vehicle::body::showroom`).
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    if let Some(id) = city::id_from_args(&args) {
        city::choose(&id);
    }
    if has("--showroom") {
        vehicle::body::showroom::run(&args, asset_root());
        return;
    }
    let present_mode = if has("--no-vsync") {
        PresentMode::AutoNoVsync
    } else {
        PresentMode::AutoVsync
    };

    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    present_mode,
                    ..default()
                }),
                ..default()
            })
            .set(AssetPlugin {
                file_path: asset_root(),
                ..default()
            }),
        FrameTimeDiagnosticsPlugin::default(),
        LogDiagnosticsPlugin::default(),
        core::CorePlugin,
        input::InputPlugin,
        PhysicsPlugins::default(),
        map::MapPlugin,
        vehicle::VehiclePlugin,
        player::PlayerPlugin,
        police::PolicePlugin,
        session::SessionPlugin,
        hud::HudPlugin,
        audio::SoundPlugin,
        world::WorldPlugin,
        (
            traffic::TrafficPlugin,
            npc::NpcPlugin,
            interior::InteriorPlugin,
            combat::CombatPlugin,
            mission::MissionPlugin,
        ),
    ));
    if has("--low") {
        app.insert_resource(map::Quality::Low);
    }
    if let Some(q) = args
        .iter()
        .find_map(|a| a.strip_prefix("--quality="))
        .and_then(map::Quality::from_name)
    {
        app.insert_resource(q);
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
