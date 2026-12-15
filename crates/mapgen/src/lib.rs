//! Génération de la map de Libourne : données brutes (OSM, BD TOPO) → `assets/map/libourne.json`.
//!
//! Ce crate n'utilise pas Bevy : ses fonctions sont pures et testées.

pub mod buildings;
pub mod projection;
pub mod types;
