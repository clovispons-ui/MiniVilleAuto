//! Bassins de jardin et de place : de l'eau au ras du sol, entourée d'une margelle en pierre.
//!
//! La carte range dans la même couche la rivière, en contrebas des quais, et ces petits plans
//! d'eau. Sans ce tri, les bassins étaient creusés à la hauteur de la rivière, cachés sous la
//! pelouse, et l'on se cognait à un mur invisible autour. Sans Bevy.

use mapgen::types::Area;

use super::bounds::offset_ring;
use super::geometry::MeshData;

/// Un plan d'eau plus petit (m²) est un bassin, pas une rivière.
const POND_MAX: f32 = 5000.0;
/// Hauteur de l'eau d'un bassin (m) : juste au-dessus de la pelouse.
pub const POND_Y: f32 = 0.20;
/// Margelle : hauteur au-dessus du sol et largeur (m).
const RIM_HEIGHT: f32 = 0.42;
const RIM_WIDTH: f32 = 0.45;
/// Teintes de la pierre (sur le blanc du matériau) : dessus, côté du jardin, côté mouillé.
const TOP: [f32; 4] = [0.60, 0.57, 0.50, 1.0];
const SIDE: [f32; 4] = [0.50, 0.47, 0.41, 1.0];
const WET: [f32; 4] = [0.30, 0.31, 0.27, 1.0];

/// Aire signée d'un anneau (m²).
fn signed_area(ring: &[[f32; 2]]) -> f32 {
    let n = ring.len();
    (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f32>()
        / 2.0
}

pub fn is_pond(a: &Area) -> bool {
    signed_area(&a.outer).abs() < POND_MAX
}

/// La rivière et ses bras, sans les bassins.
pub fn rivers(water: &[Area]) -> impl Iterator<Item = &Area> {
    water.iter().filter(|a| !is_pond(a))
}

pub fn ponds(water: &[Area]) -> impl Iterator<Item = &Area> {
    water.iter().filter(|a| is_pond(a))
}

/// La margelle d'un bassin, îlots compris (couleurs de sommet).
pub fn rim(d: &mut MeshData, pond: &Area) {
    let paint = |d: &mut MeshData, color| d.colors.resize(d.positions.len(), color);
    for (ring, island) in
        std::iter::once((&pond.outer, false)).chain(pond.holes.iter().map(|h| (h, true)))
    {
        let dry = offset_ring(ring, RIM_WIDTH);
        // Vers l'eau, puis vers le jardin.
        let facing_water: Vec<_> = ring.iter().rev().copied().collect();
        d.add_walls_between(&facing_water, 0.0, RIM_HEIGHT);
        paint(d, WET);
        let kept = signed_area(&dry) / signed_area(ring);
        if island && kept < 0.25 {
            // Trop petit pour un anneau : un socle plein.
            d.add_flat_polygon(ring, &[], RIM_HEIGHT);
            paint(d, TOP);
            continue;
        }
        if island {
            d.add_flat_polygon(ring, std::slice::from_ref(&dry), RIM_HEIGHT);
        } else {
            d.add_flat_polygon(&dry, std::slice::from_ref(ring), RIM_HEIGHT);
        }
        paint(d, TOP);
        d.add_walls_between(&dry, 0.0, RIM_HEIGHT);
        paint(d, SIDE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un carré de `s` m de côté, anti-horaire vu de dessus (Z vers le sud).
    fn square(s: f32) -> Vec<[f32; 2]> {
        vec![[0.0, s], [s, s], [s, 0.0], [0.0, 0.0]]
    }

    fn area(s: f32, holes: Vec<Vec<[f32; 2]>>) -> Area {
        Area {
            outer: square(s),
            holes,
        }
    }

    #[test]
    fn small_water_is_a_pond_and_large_water_a_river() {
        let water = [area(20.0, vec![]), area(300.0, vec![])];
        assert_eq!(ponds(&water).count(), 1);
        assert_eq!(rivers(&water).count(), 1);
        assert!(is_pond(&water[0]));
    }

    #[test]
    fn the_rim_surrounds_the_water_without_covering_it() {
        let mut d = MeshData::default();
        rim(&mut d, &area(20.0, vec![]));
        let (lo, hi) = d
            .positions
            .iter()
            .fold((f32::MAX, f32::MIN), |(lo, hi), p| {
                (lo.min(p[0]), hi.max(p[0]))
            });
        assert_eq!(d.colors.len(), d.positions.len());
        assert!((lo + RIM_WIDTH).abs() < 1e-3 && (hi - 20.0 - RIM_WIDTH).abs() < 1e-3);
        assert!(
            d.positions
                .iter()
                .all(|p| (0.0..=RIM_HEIGHT).contains(&p[1]))
        );
        // Aucun sommet au-dessus de l'eau.
        let over = |v: f32| v > 0.01 && v < 19.99;
        assert!(!d.positions.iter().any(|p| over(p[0]) && over(p[2])));
        const { assert!(POND_Y < RIM_HEIGHT) };
    }

    #[test]
    fn a_tiny_island_becomes_a_plinth() {
        let hole: Vec<_> = square(1.0)
            .iter()
            .rev()
            .map(|p| [p[0] + 9.0, p[1] + 9.0])
            .collect();
        let mut d = MeshData::default();
        rim(&mut d, &area(20.0, vec![hole]));
        let top = d.positions.iter().filter(|p| {
            (9.0..=10.0).contains(&p[0]) && (9.0..=10.0).contains(&p[2]) && p[1] == RIM_HEIGHT
        });
        assert!(top.count() >= 4, "le dessus du socle");
    }
}
