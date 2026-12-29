//! Bâtiments BD TOPO : GeoJSON (lon, lat) → `Building` en mètres, nettoyés.
//!
//! Étapes pour chaque polygone : projection, suppression des sommets dupliqués consécutifs,
//! simplification (Ramer-Douglas-Peucker), suppression des anneaux dégénérés et des petites
//! emprises, puis orientation des anneaux.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use geo::{Coord, LineString, Polygon, Simplify};
use serde::Deserialize;

use crate::projection::project;
use crate::types::{Building, HorizonBox, Rect};
use crate::{read_optional_pages, read_pages};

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

/// GeoJSON du WFS de l'IGN (aussi lu par `water`).
#[derive(Deserialize)]
pub(crate) struct FeatureCollection {
    pub features: Vec<Feature>,
}

#[derive(Deserialize)]
pub(crate) struct Feature {
    pub geometry: MultiPolygon,
    properties: Props,
}

/// Seul le type `MultiPolygon` est attendu : un autre type fait échouer la lecture.
#[derive(Deserialize)]
pub(crate) struct MultiPolygon {
    /// Polygones → anneaux → points `[lon, lat, altitude]`.
    pub coordinates: Vec<Vec<Vec<Vec<f64>>>>,
}

#[derive(Deserialize)]
pub(crate) struct Props {
    cleabs: String,
    #[serde(default)]
    nature: String,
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
    let mut buildings = Vec::new();
    let mut stats = Stats::default();
    for collection in read_pages::<FeatureCollection>(dir, "bdtopo_batiment") {
        for feature in collection.features {
            let p = feature.properties;
            stats.features += 1;
            // Statue, bassin ou fontaine : la hauteur par défaut en ferait une maison.
            if p.nature == "Monument" && p.hauteur.is_none() || flat(p.hauteur) {
                stats.dropped += 1;
                continue;
            }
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

/// Boîte orientée d'aire minimale d'un anneau `[x, z]` : renvoie `(centre, [largeur, longueur], yaw)`.
/// `yaw` tourne l'axe local +X sur le premier axe de la boîte (`cos(yaw), -sin(yaw)`).
pub fn oriented_box(ring: &[[f32; 2]]) -> Option<([f32; 2], [f32; 2], f32)> {
    let n = ring.len();
    if n < 3 {
        return None;
    }
    let mut best: Option<(f32, [f32; 2], [f32; 2], f32)> = None;
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        if len < 1e-4 {
            continue;
        }
        let u = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
        let v = [-u[1], u[0]];
        let (mut u0, mut u1, mut v0, mut v1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for p in ring {
            let tu = p[0] * u[0] + p[1] * u[1];
            let tv = p[0] * v[0] + p[1] * v[1];
            u0 = u0.min(tu);
            u1 = u1.max(tu);
            v0 = v0.min(tv);
            v1 = v1.max(tv);
        }
        let (su, sv) = ((u1 - u0).max(0.5), (v1 - v0).max(0.5));
        let area = su * sv;
        if best.is_none_or(|(ba, ..)| area < ba) {
            let (cu, cv) = (0.5 * (u0 + u1), 0.5 * (v0 + v1));
            let center = [cu * u[0] + cv * v[0], cu * u[1] + cv * v[1]];
            let yaw = (-u[1]).atan2(u[0]);
            best = Some((area, center, [su, sv], yaw));
        }
    }
    best.map(|(_, c, s, y)| (c, s, y))
}

/// Points de l'emprise d'une boîte d'horizon, coins compris, à 10 m au plus l'un de l'autre.
pub fn footprint_points(b: &HorizonBox) -> impl Iterator<Item = [f32; 2]> {
    let (sin, cos) = b.yaw.sin_cos();
    let [w, l] = b.size;
    let [nx, nz] = b.size.map(|s| (s / 10.0).ceil().max(1.0) as usize);
    let c = b.center;
    (0..=nx).flat_map(move |i| {
        (0..=nz).map(move |j| {
            let x = (i as f32 / nx as f32 - 0.5) * w;
            let z = (j as f32 / nz as f32 - 0.5) * l;
            [c[0] + x * cos + z * sin, c[1] - x * sin + z * cos]
        })
    })
}

/// Lit `horizon_batiment_000.json`, `_001`… et renvoie les bâtiments de l'anneau extérieur
/// (`horizon_bbox` hors `data_bbox` et hors `known_ids`) en boîtes orientées simplifiées.
pub fn load_horizon_dir(
    dir: &Path,
    data_bbox: &Rect,
    horizon_bbox: &Rect,
    known_ids: &HashSet<String>,
) -> Vec<HorizonBox> {
    let mut out = BTreeMap::new();
    let round1 = |x: f32| (x * 10.0).round() / 10.0;
    let round3 = |x: f32| (x * 1000.0).round() / 1000.0;
    for collection in read_optional_pages::<FeatureCollection>(dir, "horizon_batiment") {
        for feature in collection.features {
            let p = feature.properties;
            // Mêmes objets écartés que dans `load_dir`.
            if p.nature == "Monument" && p.hauteur.is_none() || flat(p.hauteur) {
                continue;
            }
            let (wall_h, roof_h) =
                heights(p.hauteur, p.altitude_minimale_sol, p.altitude_maximale_toit);
            let h = round1((wall_h + roof_h * 0.5).max(3.0));
            for (i, rings) in feature.geometry.coordinates.iter().enumerate() {
                let id = match i {
                    0 => p.cleabs.clone(),
                    _ => format!("{}#{i}", p.cleabs),
                };
                if known_ids.contains(&id) || out.contains_key(&id) {
                    continue;
                }
                let Some((outer, _)) = clean_polygon(rings) else {
                    continue;
                };
                let Some((center, size, yaw)) = oriented_box(&outer) else {
                    continue;
                };
                if data_bbox.contains(center) || !horizon_bbox.contains(center) {
                    continue;
                }
                out.insert(
                    id,
                    HorizonBox {
                        center: [round1(center[0]), round1(center[1])],
                        size: [round1(size[0]), round1(size[1])],
                        yaw: round3(yaw),
                        height: h,
                    },
                );
            }
        }
    }
    out.into_values().collect()
}

/// Hauteur renseignée mais nulle : une dalle ou un ouvrage enterré. En jeu, ce serait un toit posé
/// sur le trottoir.
fn flat(hauteur: Option<f64>) -> bool {
    hauteur.is_some_and(|h| h <= 0.0)
}

/// Renvoie `(wall_h, roof_h)` en mètres.
///
/// - `wall_h` = `hauteur`, ou `DEFAULT_WALL_H` si absente.
/// - `roof_h` = toit max − sol min − `hauteur`, borné à [0, `MAX_ROOF_H`],
///   ou `DEFAULT_ROOF_H` (au plus `wall_h`) si une des trois valeurs manque.
pub fn heights(hauteur: Option<f64>, sol_min: Option<f64>, toit_max: Option<f64>) -> (f32, f32) {
    let wall_h = hauteur.unwrap_or(DEFAULT_WALL_H);
    let roof_h = match (hauteur, sol_min, toit_max) {
        (Some(h), Some(sol), Some(toit)) => (toit - sol - h).clamp(0.0, MAX_ROOF_H),
        // Un muret d'un mètre ne porte pas un toit de deux.
        _ => DEFAULT_ROOF_H.min(wall_h),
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
pub(crate) fn project_ring(ring: &[Vec<f64>]) -> LineString {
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
pub(crate) fn open_ring(ring: &LineString) -> Option<Vec<[f32; 2]>> {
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
pub(crate) fn orient(mut ring: Vec<[f32; 2]>, ccw: bool) -> Vec<[f32; 2]> {
    if is_ccw_from_above(&ring) != ccw {
        ring.reverse();
    }
    ring
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projection::origin;

    /// Carré `[lon, lat]` de côté `side_m` (m), décalé de `offset_m` vers le nord-est depuis
    /// l'origine, parcouru dans le sens horaire vu de dessus (NO → NE → SE → SO), fermé.
    fn square_cw(offset_m: f64, side_m: f64) -> Vec<Vec<f64>> {
        let m_to_lat = 1.0 / 111_195.0;
        let (origin_lon, origin_lat) = origin();
        let m_to_lon = m_to_lat / origin_lat.to_radians().cos();
        let (dlon, dlat) = (side_m * m_to_lon, side_m * m_to_lat);
        let (lon0, lat0) = (
            origin_lon + offset_m * m_to_lon,
            origin_lat + offset_m * m_to_lat,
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
        assert!(flat(Some(0.0)) && !flat(Some(2.5)) && !flat(None));
        assert_eq!(heights(Some(6.0), Some(10.0), Some(19.0)), (6.0, 3.0));
        assert_eq!(heights(None, Some(10.0), Some(19.0)), (7.0, 2.0));
        assert_eq!(heights(Some(6.0), None, Some(19.0)), (6.0, 2.0));
        assert_eq!(heights(Some(6.0), Some(10.0), None), (6.0, 2.0));
        assert_eq!(heights(Some(6.0), Some(10.0), Some(15.0)), (6.0, 0.0)); // négatif → 0
        assert_eq!(heights(Some(6.0), Some(10.0), Some(30.0)), (6.0, 6.0)); // 14 → 6
    }

    #[test]
    fn oriented_box_recovers_rotated_rectangle() {
        let angle = 0.6_f32;
        let (c, s) = (angle.cos(), angle.sin());
        let (cx, cz, hw, hd) = (12.0_f32, -8.0_f32, 6.0_f32, 2.5_f32);
        let rect: Vec<[f32; 2]> = [[-hw, -hd], [hw, -hd], [hw, hd], [-hw, hd]]
            .into_iter()
            .map(|[lx, lz]| [cx + lx * c - lz * s, cz + lx * s + lz * c])
            .collect();
        let (got_c, got_s, yaw) = oriented_box(&rect).expect("boîte");
        assert!((got_c[0] - cx).abs() < 1e-4 && (got_c[1] - cz).abs() < 1e-4);
        assert!((got_s[0] * got_s[1] - 4.0 * hw * hd).abs() < 1e-3);
        // L'axe X local tourné de yaw (-sin pour Z) doit retrouver une des deux arêtes.
        let ax = [yaw.cos(), -yaw.sin()];
        let edge_u = [c, s];
        let edge_v = [-s, c];
        let aligned = (ax[0] * edge_u[0] + ax[1] * edge_u[1]).abs() > 0.999
            || (ax[0] * edge_v[0] + ax[1] * edge_v[1]).abs() > 0.999;
        assert!(aligned, "yaw={yaw} ax={ax:?}");
    }
}
