//! Génération de la map d'une ville : données brutes (OSM, BD TOPO) → `assets/map/<ville>.json`.
//!
//! Ce crate n'utilise pas Bevy : ses fonctions sont pures et testées.

use std::fs;
use std::path::Path;

use serde::de::DeserializeOwned;

pub mod airfield;
pub mod buildings;
pub mod city;
pub mod district;
pub mod graph;
pub mod lanes;
pub mod osm;
pub mod parking;
pub mod projection;
pub mod rng;
pub mod svg;
pub mod types;
pub mod water;

/// Lit `{prefix}_000.json`, `{prefix}_001.json`… de `dir`, dans l'ordre (renvoie vide si absent).
pub(crate) fn read_optional_pages<T: DeserializeOwned>(dir: &Path, prefix: &str) -> Vec<T> {
    (0..)
        .map(|i| dir.join(format!("{prefix}_{i:03}.json")))
        .take_while(|p| p.exists())
        .map(|path| {
            let text = fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("lecture de {} impossible : {e}", path.display()));
            serde_json::from_str(&text)
                .unwrap_or_else(|e| panic!("JSON invalide dans {} : {e}", path.display()))
        })
        .collect()
}

/// Lit `{prefix}_000.json`, `{prefix}_001.json`… de `dir`, dans l'ordre.
///
/// `tools/fetch_data.sh` numérote les pages sans trou : on s'arrête au premier absent.
/// Panique si aucune page n'existe ou si un fichier est illisible.
pub(crate) fn read_pages<T: DeserializeOwned>(dir: &Path, prefix: &str) -> Vec<T> {
    let pages = read_optional_pages(dir, prefix);
    assert!(
        !pages.is_empty(),
        "aucun {prefix}_*.json dans {}",
        dir.display()
    );
    pages
}
