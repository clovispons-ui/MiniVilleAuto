//! Structures du fichier `assets/map/libourne.json`, partagées avec le jeu.
//!
//! Coordonnées en mètres `[x, z]` : X vers l'est, Z vers le sud (voir `projection`).

use serde::{Deserialize, Serialize};

/// Version du format. À incrémenter à chaque changement de structure.
pub const MAP_VERSION: u32 = 1;

/// Contenu complet du fichier de map.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct MapFile {
    pub version: u32,
    /// Origine de la projection `[lon, lat]` en degrés : le point (0, 0) en mètres.
    pub origin: [f64; 2],
    /// Zone jouable, en mètres.
    pub play_bbox: Rect,
    /// Zone des données (zone jouable + marge d'environ 150 m), en mètres.
    pub data_bbox: Rect,
    pub buildings: Vec<Building>,
}

/// Rectangle aligné sur les axes, en mètres.
/// `min` est le coin nord-ouest `[x, z]`, `max` le coin sud-est.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub min: [f32; 2],
    pub max: [f32; 2],
}

impl Rect {
    /// Vrai si le point `[x, z]` est dans le rectangle (bords compris).
    pub fn contains(&self, p: [f32; 2]) -> bool {
        (self.min[0]..=self.max[0]).contains(&p[0]) && (self.min[1]..=self.max[1]).contains(&p[1])
    }
}

/// Un bâtiment : une emprise au sol extrudée.
///
/// Les anneaux sont **ouverts** : le dernier sommet n'est pas une copie du premier.
/// Sens des sommets, vu de dessus : voir `buildings::is_ccw_from_above`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Building {
    /// `cleabs` BD TOPO. Suffixe `#n` pour le n-ième polygone (n ≥ 1) d'un même MultiPolygon.
    pub id: String,
    /// Contour extérieur, sens anti-horaire vu de dessus.
    pub outer: Vec<[f32; 2]>,
    /// Cours intérieures, sens horaire vu de dessus.
    pub holes: Vec<Vec<[f32; 2]>>,
    /// Hauteur sol → gouttière (m).
    pub wall_h: f32,
    /// Hauteur gouttière → sommet du toit (m).
    pub roof_h: f32,
}
