//! MiniVilleAuto : point d'entrée du jeu.
#![allow(clippy::too_many_arguments, clippy::type_complexity)] // usuel avec Bevy : les systèmes ont beaucoup de paramètres.

mod airfield;
mod audio;
mod boat;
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
use bevy::ecs::error::{BevyError, ErrorContext, match_severity, warn};
use bevy::ecs::world::error::EntityMutableFetchError;
use bevy::prelude::*;
use bevy::window::{PresentMode, WindowPlugin, WindowResolution};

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

/// Taille de la fenêtre en pixels : `--size=1920x1080`, sinon 1280 × 720. L'échelle de l'écran est
/// forcée à 1 avec l'option, pour que les mesures portent sur les pixels demandés.
fn window_size(args: &[String]) -> WindowResolution {
    args.iter()
        .find_map(|a| a.strip_prefix("--size=")?.split_once('x'))
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .map_or_else(WindowResolution::default, |(w, h)| {
            WindowResolution::new(w, h).with_scale_factor_override(1.0)
        })
}

/// Deux systèmes de la même image peuvent viser la même entité : l'un la détruit, l'autre lui ajoute
/// un composant. Bevy arrête alors tout le jeu ; ici, l'ordre perdu est noté dans le journal et la
/// partie continue. Toute autre erreur garde la règle de Bevy.
fn forgive_the_gone(error: BevyError, context: ErrorContext) {
    let command = matches!(context, ErrorContext::Command { .. });
    if command && error.is::<EntityMutableFetchError>() {
        warn(error, context);
    } else {
        match_severity(error, context);
    }
}

/// Options de lancement : `--low` (qualité basse), `--no-vsync` (mesures), `--bench` (5 endroits),
/// `--hour=22` (fige l'heure), `--rain` (pluie forte), `--storm` (orage), `--dry` (temps sec),
/// `--size=1920x1080` (fenêtre), `--city=<id>` (profil de ville),
/// `--quality=low|medium|high|ultra|cinema` (qualité graphique), `--blur=<px>` (flou de l'écran,
/// essais), `--aces` (tonemapping ACES au lieu d'AgX), `--no-mirror` (sans reflet miroir),
/// `--env` / `--no-env` (force ou coupe la carte du ciel),
/// `--occlusion` (saute les objets cachés par les immeubles, essai),
/// `--scenario=<nom>:<nombre>` (situations de mise au point, voir `hud::scenario`),
/// `--showroom` (les voitures générées côte à côte, voir `vehicle::body::showroom`),
/// `--characters` (les personnages générés, voir `player::rig::showroom`).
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
    if has("--characters") {
        player::rig::showroom::run(&args, asset_root());
        return;
    }
    let present_mode = if has("--no-vsync") {
        PresentMode::AutoNoVsync
    } else {
        PresentMode::AutoVsync
    };

    let mut app = App::new();
    app.set_error_handler(forgive_the_gone);
    app.add_plugins((
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    present_mode,
                    resolution: window_size(&args),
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
            airfield::AirfieldPlugin,
            boat::BoatPlugin,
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
    if let Some((name, stars)) = hud::requested(&args) {
        app.add_plugins(hud::ScenarioPlugin(name, stars));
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

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::schedule::Schedules;

    /// Un ordre donné à une entité détruite entre-temps ne doit pas arrêter le jeu.
    #[test]
    fn a_command_on_a_gone_entity_does_not_stop_the_game() {
        let mut app = App::new();
        app.set_error_handler(forgive_the_gone);
        let gone = app.world_mut().spawn_empty().id();
        app.add_systems(
            Update,
            move |mut commands: Commands, mut done: Local<bool>| {
                if !*done {
                    *done = true;
                    commands.queue(move |world: &mut World| {
                        world.despawn(gone);
                    });
                    commands.entity(gone).insert(Name::new("trop tard"));
                }
            },
        );
        app.update();
        assert!(app.world().get_entity(gone).is_err());
    }

    /// Deux paramètres d'un système qui se marchent dessus (`error[B0001]`) ne se voient ni à la
    /// compilation ni dans les tests de chaque règle : le jeu plante au lancement. Ici, tous les
    /// systèmes sont préparés comme au lancement, sans fenêtre ni carte graphique.
    #[test]
    fn no_system_conflicts_with_itself() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::asset::AssetPlugin::default(),
            bevy::state::app::StatesPlugin,
            bevy::image::ImagePlugin::default(),
            bevy::mesh::MeshPlugin,
            core::CorePlugin,
            input::InputPlugin,
            vehicle::VehiclePlugin,
            player::PlayerPlugin,
            police::PolicePlugin,
            session::SessionPlugin,
            hud::HudPlugin,
        ));
        app.add_plugins((
            traffic::TrafficPlugin,
            npc::NpcPlugin,
            interior::InteriorPlugin,
            combat::CombatPlugin,
            mission::MissionPlugin,
            airfield::AirfieldPlugin,
            boat::BoatPlugin,
            hud::ScenarioPlugin("bike".into(), 0),
        ));
        let labels: Vec<_> = app
            .world()
            .resource::<Schedules>()
            .iter()
            .map(|(_, schedule)| schedule.label())
            .collect();
        assert!(labels.len() > 10, "{} calendriers", labels.len());
        for label in labels {
            app.world_mut().schedule_scope(label, |world, schedule| {
                if let Err(e) = schedule.initialize(world) {
                    panic!("{label:?} : {e:?}");
                }
            });
        }
    }
}
