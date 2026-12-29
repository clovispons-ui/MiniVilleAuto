//! Hauteur du toit dessiné en un point, sans Bevy : ce sur quoi on marche et on se pose. Les mêmes
//! règles que le maillage (`mansard::add_mansard`, sinon `roof::add_roof`), sans ses triangles.

use mapgen::types::{Building, MapFile};

use super::bounds::in_ring;
use super::mansard::{self, Tiers};
use super::roof::{OrientedRect, gable_rect, ridge_height};

type P2 = [f32; 2];

pub enum Rooftop {
    Flat(f32),
    /// Deux pans : le rectangle, dont le grand axe porte le faîtage, sa hauteur et celle du toit.
    Gable(OrientedRect, f32, f32),
    Mansard(Tiers),
}

impl Rooftop {
    /// Toit du bâtiment `b` ; `party` : ses murs mitoyens ; `mansard` : hauteur des combles dans
    /// cette ville (0 : pas de combles).
    pub fn of(b: &Building, party: &[Vec<Option<usize>>], mansard: f32) -> Self {
        let combles = (mansard > 0.0 && b.wall_h >= mansard::MIN_WALL_H)
            .then(|| mansard::tiers(b, party, mansard))
            .flatten();
        if let Some(tiers) = combles {
            Self::Mansard(tiers)
        } else if let Some(rect) = gable_rect(b) {
            Self::Gable(rect, ridge_height(b.wall_h, b.roof_h), b.roof_h)
        } else {
            Self::Flat(b.wall_h)
        }
    }

    /// Les toits de toute la ville, dans l'ordre de ses bâtiments.
    pub fn all(map: &MapFile, mansard: f32) -> Vec<Self> {
        let party = mansard::party_walls(&map.buildings);
        map.buildings
            .iter()
            .zip(&party)
            .map(|(b, party)| Self::of(b, party, mansard))
            .collect()
    }

    /// Point le plus haut (m).
    pub fn top(&self) -> f32 {
        match self {
            Self::Flat(y) | Self::Gable(_, y, _) => *y,
            Self::Mansard(t) => t.levels.last().map_or(0.0, |l| l.1),
        }
    }

    /// Hauteur (m) sous le point `p`, supposé au-dessus du bâtiment.
    pub fn height(&self, p: P2) -> f32 {
        match self {
            Self::Flat(y) => *y,
            Self::Gable(r, top, rise) => {
                let d = (p[1] - r.center[1]) * r.axis[0] - (p[0] - r.center[0]) * r.axis[1];
                top - rise * (d.abs() / r.half_wid).min(1.0)
            }
            Self::Mansard(t) => t
                .levels
                .windows(2)
                .find_map(|w| slope_height(&w[0], &w[1], p))
                .unwrap_or_else(|| self.top()),
        }
    }
}

/// Hauteur sur les pans qui montent d'un étage de combles au suivant, si `p` est sur l'un d'eux.
fn slope_height(low: &(Vec<Vec<P2>>, f32), high: &(Vec<Vec<P2>>, f32), p: P2) -> Option<f32> {
    let ((low, y0), (high, y1)) = (low, high);
    low.iter().zip(high).find_map(|(ring, up)| {
        (0..ring.len()).find_map(|i| {
            let j = (i + 1) % ring.len();
            // Le pan, en deux triangles ; la part de chaque sommet donne la hauteur.
            let (a, b, c, d) = (ring[i], ring[j], up[j], up[i]);
            let on = |t: [(P2, f32); 3]| {
                let [k0, k1, k2] = shares([t[0].0, t[1].0, t[2].0], p)?;
                Some(k0 * t[0].1 + k1 * t[1].1 + k2 * t[2].1)
            };
            on([(a, *y0), (b, *y0), (c, *y1)]).or_else(|| on([(a, *y0), (c, *y1), (d, *y1)]))
        })
    })
}

/// Coordonnées barycentriques de `p` dans un triangle, `None` s'il est dehors ou si le triangle est
/// plat.
fn shares([a, b, c]: [P2; 3], p: P2) -> Option<[f32; 3]> {
    let cross = |u: P2, v: P2, w: P2| (v[0] - u[0]) * (w[1] - u[1]) - (v[1] - u[1]) * (w[0] - u[0]);
    let area = cross(a, b, c);
    if area.abs() < 1e-5 {
        return None;
    }
    let k = [
        cross(b, c, p) / area,
        cross(c, a, p) / area,
        cross(a, b, p) / area,
    ];
    k.iter().all(|&x| x >= -1e-4).then_some(k)
}

/// Le point est-il au-dessus du bâtiment, et pas d'une de ses cours ?
pub fn covers(outer: &[P2], holes: &[Vec<P2>], p: P2) -> bool {
    in_ring(outer, p) && !holes.iter().any(|h| in_ring(h, p))
}

#[cfg(test)]
mod tests {
    use super::super::geometry::MeshData;
    use super::super::roof::{RoofColors, add_roof};
    use super::*;

    /// Hauteur du triangle le plus haut du maillage au-dessus de `p`.
    fn drawn(mesh: &MeshData, p: P2) -> Option<f32> {
        mesh.indices
            .chunks(3)
            .filter_map(|t| {
                let v = [0, 1, 2].map(|k| mesh.positions[t[k] as usize]);
                let k = shares(v.map(|q| [q[0], q[2]]), p)?;
                Some((0..3).map(|i| k[i] * v[i][1]).sum())
            })
            .reduce(f32::max)
    }

    /// Partout en ville, on marche sur le toit dessiné : ni enfoncé, ni au-dessus.
    #[test]
    fn he_stands_on_the_drawn_roof() {
        let text = std::fs::read_to_string(crate::city::map_file()).expect("map générée");
        let map: MapFile = serde_json::from_str(&text).expect("map lisible");
        let height = crate::city::profile().facade_style.mansard_height;
        let party = mansard::party_walls(&map.buildings);
        let (mut tried, mut off) = (0, 0);
        for (i, b) in map.buildings.iter().enumerate().step_by(3) {
            let (mut walls, mut roofs) = (MeshData::default(), MeshData::default());
            let mut details = MeshData::default();
            let c = [1.0; 4];
            let colors = mansard::Colors {
                stone: c,
                window: c,
                zinc: c,
            };
            let combles = height > 0.0
                && b.wall_h >= mansard::MIN_WALL_H
                && mansard::add_mansard(
                    &mut walls,
                    &mut roofs,
                    &mut details,
                    b,
                    i,
                    &party[i],
                    height,
                    1,
                    colors,
                );
            if !combles {
                let flat = RoofColors {
                    tint: c,
                    cornice: c,
                    tile: c,
                    flat: c,
                };
                add_roof(&mut walls, &mut roofs, b, flat);
            }
            let roof = Rooftop::of(b, &party[i], height);
            let n = b.outer.len();
            for k in 0..n {
                // Des points entre chaque sommet et un autre, loin en face.
                let (p, q) = (b.outer[k], b.outer[(k + n / 2) % n]);
                for t in [0.1, 0.35, 0.5] {
                    let at = [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t];
                    if !covers(&b.outer, &b.holes, at) {
                        continue;
                    }
                    let Some(seen) = drawn(&roofs, at) else {
                        continue;
                    };
                    tried += 1;
                    off += usize::from((roof.height(at) - seen).abs() > 0.15);
                }
            }
        }
        assert!(tried > 5000, "{tried} points");
        assert!(off * 100 < tried, "{off} points faux sur {tried}");
    }

    #[test]
    fn a_courtyard_is_not_a_roof() {
        let square = |r: f32| vec![[-r, r], [r, r], [r, -r], [-r, -r]];
        let (outer, yard) = (square(10.0), vec![square(3.0)]);
        assert!(covers(&outer, &yard, [6.0, 0.0]));
        assert!(!covers(&outer, &yard, [0.0, 0.0]));
        assert!(!covers(&outer, &yard, [12.0, 0.0]));
    }
}
