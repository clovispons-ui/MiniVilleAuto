//! Missions et braquages (phase 2, P45 à P50). `rules` : règles pures ; `heist` : braquage de
//! magasin (P45) ; `bank` : braquage de banque (P46).

mod activity;
mod bank;
mod haul;
mod heist;
pub mod jobs;
pub mod records;
pub mod rules;
mod runner;
pub mod script;
mod thugs;

pub(crate) use activity::{ActivityRequest, Kind, PhoneInfo, RecordsFile};
pub(crate) use haul::Haul;
pub(crate) use records::Records;
pub(crate) use runner::{Current, Done, MissionCar};
pub(crate) use thugs::spawn_thug;

use bevy::prelude::*;

pub struct MissionPlugin;

impl Plugin for MissionPlugin {
    fn build(&self, app: &mut App) {
        heist::plugin(app);
        bank::plugin(app);
        haul::plugin(app);
        runner::plugin(app);
        activity::plugin(app);
        thugs::plugin(app);
    }
}
