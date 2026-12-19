//! Missions et braquages (phase 2, P45 à P50). `rules` : règles pures ; `heist` : braquage de
//! magasin (P45) ; `bank` : braquage de banque (P46).

mod bank;
mod heist;
pub mod rules;
mod runner;
pub mod script;
mod thugs;

pub(crate) use thugs::{ThugAssets, spawn_thug};

use bevy::prelude::*;

pub struct MissionPlugin;

impl Plugin for MissionPlugin {
    fn build(&self, app: &mut App) {
        heist::plugin(app);
        bank::plugin(app);
        runner::plugin(app);
        thugs::plugin(app);
    }
}
