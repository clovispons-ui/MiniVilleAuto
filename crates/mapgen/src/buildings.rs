//! Bâtiments BD TOPO : GeoJSON (lon, lat) → `Building` en mètres, nettoyés.
//!
//! Étapes pour chaque polygone : projection, suppression des sommets dupliqués consécutifs,
//! simplification (Ramer-Douglas-Peucker), suppression des anneaux dégénérés et des petites
//! emprises, puis orientation des anneaux.

use std::fs;
use std::path::{Path, PathBuf};

use geo::{Coord, LineString, Polygon, Simplify};
use serde::Deserialize;

use crate::projection::project;
use crate::types::Building;

/// Anneau ouvert de sommets `[x, z]` en mètres.
pub type Ring = Vec<[f32; 2]>;

/// Hauteur des murs quand `hauteur` manque (m).
pub const DEFAULT_WALL_H: f64 = 7.0;
/// Hauteur du toit quand une des trois valeurs manque (m).
pub const DEFAULT_ROOF_H: f64 = 2.0;
/// Hauteur de toit maximale (m).
pub const MAX_ROOF_H: f64 = 6.0;
/// Tolérance de simplification (m).
pub const SIMPLIFY_EPS: f64 = 0.2;
/// Aire minimale d'une emprise ou d'une cour intérieure (m²).
pub const MIN_AREA: f64 = 4.0;

#[derive(Deserialize)]
struct FeatureCollection {
    features: Vec<Feature>,
}

#[derive(Deserialize)]
struct Feature {
    geometry: MultiPolygon,
    properties: Props,
}

/// Seul le type `MultiPolygon` est attendu : un autre type fait échouer la lecture.
#[derive(Deserialize)]
struct MultiPolygon {
    /// Polygones → anneaux → points `[lon, lat, altitude]`.
    coordinates: Vec<Vec<Vec<Vec<f64>>>>,
}

#[derive(Deserialize)]
struct Props {
    cleabs: String,
    hauteur: Option<f64>,
    altitude_minimale_sol: Option<f64>,
    altitude_maximale_toit: Option<f64>,
}

/// Compteurs affichés par `main`.
#[derive(Default, Debug)]
pub struct Stats {
    /// Objets BD TOPO lus.
    pub features: usize,
    /// Polygones supprimés (moins de `MIN_AREA` ou dégénérés).
    pub dropped: usize,
    /// Objets sans `hauteur`.
    pub missing_wall_h: usize,
    /// Objets où une des valeurs du toit manque.
    pub missing_roof_h: usize,
}

/// Lit `bdtopo_batiment_000.json`, `_001`… de `dir`, dans l'ordre.
pub fn load_dir(dir: &Path) -> (Vec<Building>, Stats) {
    // `tools/fetch_data.sh` numérote les pages sans trou : on s'arrête au premier absent.
    let files: Vec<PathBuf> = (0..)
        .map(|i| dir.join(format!("bdtopo_batiment_{i:03}.json")))
        .take_while(|p| p.exists())
        .collect();
    assert!(
        !files.is_empty(),
        "aucun bdtopo_batiment_*.json dans {}",
        dir.display()
    );

    let mut buildings = Vec::new();
    let mut stats = Stats::default();
    for path in &files {
        let text = fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("lecture de {} impossible : {e}", path.display()));
        let collection: FeatureCollection = serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("JSON invalide dans {} : {e}", path.display()));
        for feature in collection.features {
            let p = feature.properties;
            stats.features += 1;
            stats.missing_wall_h += usize::from(p.hauteur.is_none());
            stats.missing_roof_h += usize::from(
                [p.hauteur, p.altitude_minimale_sol, p.altitude_maximale_toit].contains(&None),
            );
            let (wall_h, roof_h) =
                heights(p.hauteur, p.altitude_minimale_sol, p.altitude_maximale_toit);
            for (i, rings) in feature.geometry.coordinates.iter().enumerate() {
                let Some((outer, holes)) = clean_polygon(rings) else {
                    stats.dropped += 1;
                    continue;
                };
                let id = match i {
                    0 => p.cleabs.clone(),
                    _ => format!("{}#{i}", p.cleabs),
                };
                buildings.push(Building {
                    id,
                    outer,
                    holes,
                    wall_h,
                    roof_h,
                });
            }
        }
    }
    (buildings, stats)
}

/// Renvoie `(wall_h, roof_h)` en mètres.
///
/// - `wall_h` = `hauteur`, ou `DEFAULT_WALL_H` si absente.
/// - `roof_h` = toit max − sol min − `hauteur`, borné à [0, `MAX_ROOF_H`],
///   ou `DEFAULT_ROOF_H` si une des trois valeurs manque.
pub fn heights(hauteur: Option<f64>, sol_min: Option<f64>, toit_max: Option<f64>) -> (f32, f32) {
    let wall_h = hauteur.unwrap_or(DEFAULT_WALL_H);
    let roof_h = match (hauteur, sol_min, toit_max) {
        (Some(h), Some(sol), Some(toit)) => (toit - sol - h).clamp(0.0, MAX_ROOF_H),
        _ => DEFAULT_ROOF_H,
    };
    (wall_h as f32, roof_h as f32)
}

/// Nettoie un polygone GeoJSON (anneaux de points `[lon, lat, …]`, le premier est l'extérieur).
///
/// Renvoie `(extérieur, cours)` en mètres, orientés et ouverts,
/// ou `None` si le polygone est dégénéré ou fait moins de `MIN_AREA`.
pub fn clean_polygon(rings: &[Vec<Vec<f64>>]) -> Option<(Ring, Vec<Ring>)> {
    let mut rings = rings.iter().map(|r| project_ring(r));
    let polygon = Polygon::new(rings.next()?, rings.collect()).simplify(SIMPLIFY_EPS);
    let outer = open_ring(polygon.exterior())?;
    let holes: Vec<_> = polygon
        .interiors()
        .iter()
        .filter_map(open_ring)
        .filter(|h| signed_area_xz(h).abs() >= MIN_AREA)
        .collect();
    let holes_area: f64 = holes.iter().map(|h| signed_area_xz(h).abs()).sum();
    if signed_area_xz(&outer).abs() - holes_area < MIN_AREA {
        return None;
    }
    let holes = holes.into_iter().map(|h| orient(h, false)).collect();
    Some((orient(outer, true), holes))
}

/// Projette un anneau et supprime les sommets dupliqués consécutifs.
fn project_ring(ring: &[Vec<f64>]) -> LineString {
    let mut coords: Vec<Coord> = ring
        .iter()
        .map(|p| {
            let [x, z] = project(p[0], p[1]);
            // geo appelle `y` la 2e coordonnée : ici, c'est Z (vers le sud).
            Coord { x, y: z }
        })
        .collect();
    coords.dedup();
    LineString::new(coords)
}

/// Convertit en `f32`, retire le sommet de fermeture. `None` s'il reste moins de 3 sommets.
fn open_ring(ring: &LineString) -> Option<Vec<[f32; 2]>> {
    let mut pts: Vec<[f32; 2]> = ring.coords().map(|c| [c.x as f32, c.y as f32]).collect();
    pts.dedup();
    if pts.len() > 1 && pts.first() == pts.last() {
        pts.pop();
    }
    (pts.len() >= 3).then_some(pts)
}

/// Aire signée d'un anneau ouvert (formule du lacet), calculée dans le repère (x, z).
///
/// Convention : X vers l'est, Z vers le sud, vu de dessus (depuis +Y). Ce repère est le
/// miroir du repère mathématique habituel (x, y vers le nord). Une aire **négative** veut
/// donc dire **anti-horaire vu de dessus**. Exemple : (0,0) → (10,0) → (10,−10) → (0,−10)
/// va vers l'est puis vers le nord : anti-horaire, aire −100.
pub fn signed_area_xz(ring: &[[f32; 2]]) -> f64 {
    let n = ring.len();
    let twice: f64 = (0..n)
        .map(|i| {
            let [x0, z0] = ring[i].map(f64::from);
            let [x1, z1] = ring[(i + 1) % n].map(f64::from);
            x0 * z1 - x1 * z0
        })
        .sum();
    twice / 2.0
}

/// Vrai si l'anneau tourne dans le sens anti-horaire vu de dessus.
///
/// Dans Bevy (repère main droite, Y vers le haut), un triangle anti-horaire vu de dessus a sa
/// normale vers +Y : c'est la face visible d'un toit.
pub fn is_ccw_from_above(ring: &[[f32; 2]]) -> bool {
    signed_area_xz(ring) < 0.0
}

/// Retourne l'anneau si besoin, pour qu'il soit anti-horaire vu de dessus (`ccw`) ou horaire.
fn orient(mut ring: Vec<[f32; 2]>, ccw: bool) -> Vec<[f32; 2]> {
    if is_ccw_from_above(&ring) != ccw {
        ring.reverse();
    }
    ring
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projection::{ORIGIN_LAT, ORIGIN_LON};

    /// Carré `[lon, lat]` de côté `side_m` (m), décalé de `offset_m` vers le nord-est depuis
    /// l'origine, parcouru dans le sens horaire vu de dessus (NO → NE → SE → SO), fermé.
    fn square_cw(offset_m: f64, side_m: f64) -> Vec<Vec<f64>> {
        let m_to_lat = 1.0 / 111_195.0;
        let m_to_lon = m_to_lat / ORIGIN_LAT.to_radians().cos();
        let (dlon, dlat) = (side_m * m_to_lon, side_m * m_to_lat);
        let (lon0, lat0) = (
            ORIGIN_LON + offset_m * m_to_lon,
            ORIGIN_LAT + offset_m * m_to_lat,
        );
        let (w, e, s, n) = (lon0, lon0 + dlon, lat0, lat0 + dlat);
        vec![vec![w, n], vec![e, n], vec![e, s], vec![w, s], vec![w, n]]
    }

    #[test]
    fn winding_convention() {
        let ccw = [[0.0, 0.0], [10.0, 0.0], [10.0, -10.0], [0.0, -10.0]];
        assert_eq!(signed_area_xz(&ccw), -100.0);
        assert!(is_ccw_from_above(&ccw));
    }

    #[test]
    fn outer_ccw_and_hole_cw() {
        let outer = square_cw(0.0, 30.0);
        let mut hole = square_cw(10.0, 10.0);
        hole.reverse(); // trou donné anti-horaire : doit ressortir horaire
        let (outer, holes) = clean_polygon(&[outer, hole]).expect("polygone valide");
        assert!(is_ccw_from_above(&outer));
        assert_eq!(outer.len(), 4, "anneau ouvert");
        assert_eq!(holes.len(), 1);
        assert!(!is_ccw_from_above(&holes[0]));
    }

    #[test]
    fn duplicates_and_near_collinear_removed() {
        let mut ring = square_cw(0.0, 20.0);
        ring.insert(1, ring[0].clone()); // sommet dupliqué
        // Sommet au milieu du bord nord, décalé de 0,1 m vers le nord : sous la tolérance.
        let mid = vec![
            (ring[0][0] + ring[2][0]) / 2.0,
            ring[0][1] + 0.1 / 111_195.0,
        ];
        ring.insert(2, mid);
        let (outer, _) = clean_polygon(&[ring]).expect("polygone valide");
        assert_eq!(outer.len(), 4);
    }

    #[test]
    fn area_filter() {
        assert!(clean_polygon(&[square_cw(0.0, 1.9)]).is_none()); // 3,6 m²
        assert!(clean_polygon(&[square_cw(0.0, 2.1)]).is_some()); // 4,4 m²
    }

    #[test]
    fn heights_rules() {
        assert_eq!(heights(Some(6.0), Some(10.0), Some(19.0)), (6.0, 3.0));
        assert_eq!(heights(None, Some(10.0), Some(19.0)), (7.0, 2.0));
        assert_eq!(heights(Some(6.0), None, Some(19.0)), (6.0, 2.0));
        assert_eq!(heights(Some(6.0), Some(10.0), None), (6.0, 2.0));
        assert_eq!(heights(Some(6.0), Some(10.0), Some(15.0)), (6.0, 0.0)); // négatif → 0
        assert_eq!(heights(Some(6.0), Some(10.0), Some(30.0)), (6.0, 6.0)); // 14 → 6
    }
}
