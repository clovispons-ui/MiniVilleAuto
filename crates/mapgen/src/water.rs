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
    let (water, ground, _, _) = water_and_ground_with(polygons, bbox, &[], &[]);
    (water, ground)
}

/// Comme `load_dir`, avec des terres hors de la zone des données (quartiers ajoutés) et des
/// ponts. Renvoie aussi la zone où l'eau a été découpée et l'eau navigable (voir
/// `water_and_ground_with`).
pub fn load_dir_with(
    dir: &Path,
    bbox: &Rect,
    land: &[Vec<[f32; 2]>],
    bridges: &[Vec<[f32; 2]>],
) -> Waters {
    let polygons = read_pages::<FeatureCollection>(dir, "bdtopo_eau")
        .into_iter()
        .flat_map(|page| page.features)
        .flat_map(|f| f.geometry.coordinates)
        .filter_map(|rings| {
            let mut rings = rings.iter().map(|r| project_ring(r));
            Some(Polygon::new(rings.next()?, rings.collect()))
        });
    water_and_ground_with(polygons, bbox, land, bridges)
}

/// Portée (m) de l'eau dessinée autour des terres ajoutées : au-delà de la distance d'affichage,
/// pour qu'une rivière ne s'arrête pas net dans le champ de vision.
const WATER_REACH: f32 = 700.0;

/// Eau, sol, zone de découpe et eau navigable : (`water`, `ground`, `world`, `river`).
pub type Waters = (Vec<Area>, Vec<Area>, Rect, Vec<Area>);

/// Eau découpée sur `bbox` agrandie aux terres `land` (et à `WATER_REACH` autour), moins les
/// tabliers des ponts `bridges` ; sol = (`bbox` ∪ `land`) moins l'eau. Renvoie aussi la zone de
/// découpe de l'eau et, s'il y a des ponts, l'eau avant leur découpe : la rivière où passent les
/// bateaux, sous les tabliers (vide sans pont). Sans terres ni ponts, c'est le découpage de
/// `water_and_ground`.
pub fn water_and_ground_with(
    polygons: impl IntoIterator<Item = Polygon>,
    bbox: &Rect,
    land: &[Vec<[f32; 2]>],
    bridges: &[Vec<[f32; 2]>],
) -> Waters {
    let mut world = *bbox;
    for p in land.iter().flatten() {
        world.min = [
            world.min[0].min(p[0] - WATER_REACH),
            world.min[1].min(p[1] - WATER_REACH),
        ];
        world.max = [
            world.max[0].max(p[0] + WATER_REACH),
            world.max[1].max(p[1] + WATER_REACH),
        ];
    }
    let rect_of = |r: &Rect| {
        let [x0, z0] = r.min.map(f64::from);
        let [x1, z1] = r.max.map(f64::from);
        geo::Rect::new(coord! { x: x0, y: z0 }, coord! { x: x1, y: z1 }).to_polygon()
    };
    let ring = |r: &[[f32; 2]]| {
        let pts: Vec<_> = r
            .iter()
            .map(|p| coord! { x: f64::from(p[0]), y: f64::from(p[1]) })
            .collect();
        Polygon::new(geo::LineString::from(pts), vec![])
    };
    let rect = rect_of(&world);
    // Union une à une : deux surfaces qui se chevauchent ne s'annulent pas (règle pair-impair).
    let water = polygons
        .into_iter()
        .fold(MultiPolygon::new(vec![]), |w, p| {
            w.union(&p.intersection(&rect))
        });
    let river = if bridges.is_empty() {
        vec![]
    } else {
        to_areas(&water)
    };
    let water = bridges.iter().fold(water, |w, b| w.difference(&ring(b)));
    let ground = land
        .iter()
        .fold(MultiPolygon::new(vec![rect_of(bbox)]), |g, l| {
            g.union(&ring(l))
        })
        .difference(&water);
    (to_areas(&water), to_areas(&ground), world, river)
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

    #[test]
    fn land_outside_the_data_keeps_its_river_and_bridges_cut_it() {
        let bbox = Rect {
            min: [0.0, 0.0],
            max: [100.0, 100.0],
        };
        // Rivière nord-sud à l'ouest des données, sous une avenue qui la traverse sur un pont.
        let river = Polygon::new(
            LineString::from(vec![
                (-400.0, -2000.0),
                (-300.0, -2000.0),
                (-300.0, 2000.0),
                (-400.0, 2000.0),
            ]),
            vec![],
        );
        let land = vec![vec![
            [-600.0, 40.0],
            [0.0, 40.0],
            [0.0, 60.0],
            [-600.0, 60.0],
        ]];
        let deck = vec![vec![
            [-420.0, 40.0],
            [-280.0, 40.0],
            [-280.0, 60.0],
            [-420.0, 60.0],
        ]];
        let (water, ground, world, navigable) =
            water_and_ground_with([river.clone()], &bbox, &land, &deck);
        assert!(world.min[0] <= -600.0 - WATER_REACH + 0.1);
        let total = |v: &[Area]| v.iter().map(area).sum::<f64>();
        // L'eau est gardée sur toute la portée (± 700 m autour des terres), moins le tablier.
        let span = f64::from(world.max[1] - world.min[1]);
        assert!(
            (total(&water) - (100.0 * span - 100.0 * 20.0)).abs() < 1.0,
            "{}",
            total(&water)
        );
        assert_eq!(water.len(), 2, "le pont coupe la rivière en deux");
        // Les bateaux, eux, passent sous le tablier : la rivière reste d'un seul tenant.
        assert_eq!(navigable.len(), 1);
        assert!((total(&navigable) - 100.0 * span).abs() < 1.0);
        // Sol : les données, l'avenue, y compris sur le pont.
        assert!(
            (total(&ground) - (100.0 * 100.0 + 600.0 * 20.0)).abs() < 1.0,
            "{}",
            total(&ground)
        );
        // Sans terres ni ponts : la découpe habituelle.
        let (w0, g0, r0, n0) = water_and_ground_with([river], &bbox, &[], &[]);
        assert!(w0.is_empty() && g0.len() == 1 && r0 == bbox && n0.is_empty());
    }
}
