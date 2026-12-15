//! Contrat partagé entre les plugins (voir `docs/PLAN.md` §6). N'évolue que par ajouts.

use bevy::prelude::*;
use mapgen::types::MapFile;

/// États de l'application. P05 : on charge la map, puis on joue.
#[derive(States, Default, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppState {
    /// Chargement de `libourne.json`.
    #[default]
    Loading,
    /// La map est prête, le jeu tourne.
    Playing,
}

/// Ordre d'exécution des systèmes de jeu dans `Update` : entrées, simulation, IA, interface.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GameSet {
    /// Lecture des entrées du joueur.
    Input,
    /// Déplacements, physique, règles.
    Simulation,
    /// Décisions de l'IA (police).
    Ai,
    /// HUD et menus.
    Ui,
}

/// La map complète, telle que lue dans `assets/map/libourne.json`.
#[derive(Resource, Deref)]
pub struct MapData(pub MapFile);

/// Branche l'état `AppState` et l'ordre des `GameSet`.
pub struct CorePlugin;

impl Plugin for CorePlugin {
    fn build(&self, app: &mut App) {
        app.init_state::<AppState>().configure_sets(
            Update,
            (
                GameSet::Input,
                GameSet::Simulation,
                GameSet::Ai,
                GameSet::Ui,
            )
                .chain(),
        );
    }
}
