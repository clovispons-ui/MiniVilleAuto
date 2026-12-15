//! Eau (BD TOPO `surface_hydrographique`) découpée sur la zone des données, et sol = zone − eau.

use std::path::Path;

use geo::{BooleanOps, MultiPolygon, Polygon, coord};

use crate::buildings::{FeatureCollection, open_ring, orient, project_ring};
use crate::read_pages;
use crate::types::{Area, Rect};

/// Lit `bdtopo_eau_000.json`, `_001`… de `dir` et renvoie `(eau, sol)`, découpés sur `bbox`.
pub fn load_dir(dir: &Path, bbox: &Rect) -> (Vec<Area>, Vec<Area>) {
    let polygons = read_pages::<FeatureCollection>(dir, "bdtopo_eau")
        .into_iter()
        .flat_map(|page| page.features)
        .flat_map(|f| f.geometry.coordinates)
        .filter_map(|rings| {
            let mut rings = rings.iter().map(|r| project_ring(r));
            Some(Polygon::new(rings.next()?, rings.collect()))
        });
    water_and_ground(polygons, bbox)
}

/// Découpe l'eau sur `bbox` et calcule le sol (`bbox` moins l'eau), en mètres.
pub fn water_and_ground(
    polygons: impl IntoIterator<Item = Polygon>,
    bbox: &Rect,
) -> (Vec<Area>, Vec<Area>) {
    let [x0, z0] = bbox.min.map(f64::from);
    let [x1, z1] = bbox.max.map(f64::from);
    let rect = geo::Rect::new(coord! { x: x0, y: z0 }, coord! { x: x1, y: z1 }).to_polygon();
    // Union une à une : deux surfaces qui se chevauchent ne s'annulent pas (règle pair-impair).
    let water = polygons
        .into_iter()
        .fold(MultiPolygon::new(vec![]), |w, p| {
            w.union(&p.intersection(&rect))
        });
    let ground = rect.difference(&water);
    (to_areas(&water), to_areas(&ground))
}

/// Remet les anneaux au format du fichier : ouverts, extérieur anti-horaire, trous horaires.
fn to_areas(polygons: &MultiPolygon) -> Vec<Area> {
    polygons
        .iter()
        .filter_map(|p| {
            let outer = orient(open_ring(p.exterior())?, true);
            let holes = p.interiors().iter().filter_map(open_ring);
            let holes = holes.map(|h| orient(h, false)).collect();
            Some(Area { outer, holes })
        })
        .collect()
}

/// Aire d'une `Area` (m²) : extérieur moins trous.
pub fn area(a: &Area) -> f64 {
    let ring = |r: &[[f32; 2]]| crate::buildings::signed_area_xz(r).abs();
    ring(&a.outer) - a.holes.iter().map(|h| ring(h)).sum::<f64>()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buildings::is_ccw_from_above;
    use geo::LineString;

    fn square(x0: f64, z0: f64, side: f64) -> Polygon {
        let (x1, z1) = (x0 + side, z0 + side);
        let ring = vec![(x0, z0), (x1, z0), (x1, z1), (x0, z1)];
        Polygon::new(LineString::from(ring), vec![])
    }

    #[test]
    fn clip_overlap_and_hole() {
        let bbox = Rect {
            min: [0.0, 0.0],
            max: [100.0, 100.0],
        };
        // Rivière qui dépasse à l'ouest, un bassin qui la chevauche, un étang isolé.
        let river = square(-50.0, 0.0, 100.0); // garde 50 × 100
        let basin = square(40.0, 0.0, 20.0); // ajoute 10 × 20
        let pond = square(70.0, 70.0, 10.0);
        let (water, ground) = water_and_ground([river, basin, pond], &bbox);
        let total = |v: &[Area]| v.iter().map(area).sum::<f64>();
        assert!((total(&water) - 5300.0).abs() < 1e-3, "{}", total(&water));
        assert!((total(&ground) - 4700.0).abs() < 1e-3, "{}", total(&ground));
        // L'étang est un trou du sol, rangé dans le sens horaire.
        let holes: Vec<_> = ground.iter().flat_map(|a| &a.holes).collect();
        assert_eq!(holes.len(), 1);
        assert!(!is_ccw_from_above(holes[0]));
        assert!(water.iter().all(|a| is_ccw_from_above(&a.outer)));
    }
}
