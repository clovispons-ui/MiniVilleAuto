//! Bords de la zone jouable (logique pure, sans Bevy) : anneaux des murs invisibles,
//! barrières aux routes coupées, test « ce point est-il jouable ? ».
//!
//! Points 2D `[x, z]`. Anneaux ouverts ; « droite » d'une arête = extérieur d'un anneau
//! anti-horaire vu de dessus (convention de `mapgen`), donc la terre ferme pour l'eau.

use mapgen::airfield::segment_distance;
use mapgen::types::{Area, Road};

/// Normale unitaire à droite de l'arête `a → b` (zéro si l'arête est nulle).
fn right_normal(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let len = dx.hypot(dz);
    if len < 1e-6 {
        return [0.0, 0.0];
    }
    [-dz / len, dx / len]
}

/// Décale chaque sommet de `d` vers la droite des arêtes (sommets en onglet).
/// L'onglet est borné à 4 × `d` pour les angles très aigus.
pub fn offset_ring(ring: &[[f32; 2]], d: f32) -> Vec<[f32; 2]> {
    let n = ring.len();
    (0..n)
        .map(|i| {
            let p = ring[i];
            let n0 = right_normal(ring[(i + n - 1) % n], p);
            let n1 = right_normal(p, ring[(i + 1) % n]);
            let m = [n0[0] + n1[0], n0[1] + n1[1]];
            let len = m[0].hypot(m[1]);
            if len < 1e-3 {
                return [p[0] + n1[0] * d, p[1] + n1[1] * d];
            }
            let b = [m[0] / len, m[1] / len];
            let k = d / (b[0] * n1[0] + b[1] * n1[1]).max(0.25);
            [p[0] + b[0] * k, p[1] + b[1] * k]
        })
        .collect()
}

/// Anneaux des murs invisibles : le bord de `play`, puis chaque bord d'eau décalé de
/// `setback` vers la terre (les îles sont des trous : elles rétrécissent).
pub fn boundary_rings(play: &[[f32; 2]], water: &[Area], setback: f32) -> Vec<Vec<[f32; 2]>> {
    let mut rings = vec![play.to_vec()];
    rings.extend(water_rings(water, setback));
    rings
}

/// Les bords d'eau seuls, décalés de même.
pub fn water_rings(water: &[Area], setback: f32) -> Vec<Vec<[f32; 2]>> {
    water
        .iter()
        .flat_map(|a| std::iter::once(&a.outer).chain(&a.holes))
        .map(|ring| offset_ring(ring, setback))
        .collect()
}

/// Point d'intersection des segments `[a, b]` et `[c, d]`, s'il existe.
pub fn segment_crossing(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> Option<[f32; 2]> {
    let cross = |u: [f32; 2], v: [f32; 2]| u[0] * v[1] - u[1] * v[0];
    let r = [b[0] - a[0], b[1] - a[1]];
    let s = [d[0] - c[0], d[1] - c[1]];
    let den = cross(r, s);
    if den.abs() < 1e-9 {
        return None; // parallèles
    }
    let ca = [c[0] - a[0], c[1] - a[1]];
    let (t, u) = (cross(ca, s) / den, cross(ca, r) / den);
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u))
        .then(|| [a[0] + t * r[0], a[1] + t * r[1]])
}

/// Une barrière : centre, direction unitaire du bord qu'elle suit, longueur (= largeur de route).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Barrier {
    pub pos: [f32; 2],
    pub dir: [f32; 2],
    pub len: f32,
}

/// Une barrière à chaque endroit où une route coupe un anneau de bord.
pub fn barriers(roads: &[Road], rings: &[Vec<[f32; 2]>]) -> Vec<Barrier> {
    let mut out = Vec::new();
    for ring in rings {
        for i in 0..ring.len() {
            let (c, d) = (ring[i], ring[(i + 1) % ring.len()]);
            let n = right_normal(c, d);
            for r in roads {
                for w in r.points.windows(2) {
                    if let Some(pos) = segment_crossing(w[0], w[1], c, d) {
                        out.push(Barrier {
                            pos,
                            dir: [n[1], -n[0]],
                            len: r.width,
                        });
                    }
                }
            }
        }
    }
    out
}

/// Rayures d'une barrière : rectangles de `stripe` m le long du bord, épais de `thick` m,
/// anneaux anti-horaires vus de dessus (prêts pour `MeshData::add_walls`).
pub fn barrier_stripes(b: &Barrier, stripe: f32, thick: f32) -> Vec<Vec<[f32; 2]>> {
    let n = (b.len / stripe).ceil().max(1.0) as usize;
    let step = b.len / n as f32;
    let (u, v) = (b.dir, [-b.dir[1], b.dir[0]]);
    let at = |s: f32, t: f32| {
        [
            b.pos[0] + u[0] * s + v[0] * t,
            b.pos[1] + u[1] * s + v[1] * t,
        ]
    };
    (0..n)
        .map(|i| {
            let (s0, s1) = (
                -b.len / 2.0 + step * i as f32,
                -b.len / 2.0 + step * (i + 1) as f32,
            );
            let h = thick / 2.0;
            vec![at(s0, h), at(s1, h), at(s1, -h), at(s0, -h)]
        })
        .collect()
}

/// Vrai si `p` est à l'intérieur de l'anneau (lancer de rayon).
pub(super) fn in_ring(ring: &[[f32; 2]], p: [f32; 2]) -> bool {
    let mut inside = false;
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1])
        {
            inside = !inside;
        }
    }
    inside
}

/// Vrai si `p` est jouable : dans l'anneau `play` à plus de `margin` du bord, et à plus de
/// `margin` du mur d'eau (lui-même à `setback` du quai).
pub fn is_playable(
    play: &[[f32; 2]],
    water: &[Area],
    setback: f32,
    margin: f32,
    p: [f32; 2],
) -> bool {
    let near_edge = || {
        (0..play.len()).any(|i| {
            let (a, b) = (play[i], play[(i + 1) % play.len()]);
            segment_distance(p, a, b) < margin
        })
    };
    let in_play = in_ring(play, p) && !near_edge();
    let wet = |a: &Area| {
        in_ring(&offset_ring(&a.outer, setback + margin), p)
            && !a
                .holes
                .iter()
                .any(|h| in_ring(&offset_ring(h, setback + margin), p))
    };
    in_play && !water.iter().any(wet)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mapgen::types::Rect;

    /// Anneau d'un rectangle, anti-horaire vu de dessus (« droite » = extérieur).
    fn rect_ring(r: &Rect) -> Vec<[f32; 2]> {
        vec![
            [r.min[0], r.max[1]],
            [r.max[0], r.max[1]],
            [r.max[0], r.min[1]],
            [r.min[0], r.min[1]],
        ]
    }

    /// Carré anti-horaire vu de dessus (même exemple que `mapgen`), x 0..10, z -10..0.
    fn square() -> Vec<[f32; 2]> {
        vec![[0.0, 0.0], [10.0, 0.0], [10.0, -10.0], [0.0, -10.0]]
    }

    fn rect(min: [f32; 2], max: [f32; 2]) -> Rect {
        Rect { min, max }
    }

    #[test]
    fn offset_grows_ccw_square_with_miter_corners() {
        let o = offset_ring(&square(), 1.0);
        let expected = [[-1.0, 1.0], [11.0, 1.0], [11.0, -11.0], [-1.0, -11.0]];
        for (p, e) in o.iter().zip(expected) {
            assert!(
                (p[0] - e[0]).abs() < 1e-5 && (p[1] - e[1]).abs() < 1e-5,
                "{p:?}"
            );
        }
    }

    #[test]
    fn rect_ring_is_ccw_like_mapgen() {
        let r = rect_ring(&rect([0.0, -10.0], [10.0, 0.0]));
        assert!(mapgen::buildings::is_ccw_from_above(&r));
    }

    #[test]
    fn crossing_found_only_inside_both_segments() {
        let p = segment_crossing([0.0, 0.0], [10.0, 0.0], [5.0, -5.0], [5.0, 5.0]);
        assert_eq!(p, Some([5.0, 0.0]));
        assert_eq!(
            segment_crossing([0.0, 0.0], [4.0, 0.0], [5.0, -5.0], [5.0, 5.0]),
            None
        );
        assert_eq!(
            segment_crossing([0.0, 0.0], [10.0, 0.0], [0.0, 1.0], [10.0, 1.0]),
            None
        );
    }

    /// Une route traverse un lac carré : une barrière à chaque rive, aucune ailleurs.
    #[test]
    fn barrier_on_each_bank_of_a_crossed_lake() {
        let lake = Area {
            outer: square(),
            holes: vec![],
        };
        let road = Road {
            id: 1,
            nodes: vec![],
            points: vec![[-20.0, -5.0], [30.0, -5.0]],
            class: String::new(),
            name: None,
            oneway: false,
            width: 6.0,
        };
        let play = rect_ring(&rect([-100.0, -100.0], [100.0, 100.0]));
        let rings = boundary_rings(&play, &[lake], 0.5);
        let b = barriers(&[road], &rings);
        assert_eq!(b.len(), 2);
        assert!(b.iter().any(|b| (b.pos[0] + 0.5).abs() < 1e-4));
        assert!(b.iter().any(|b| (b.pos[0] - 10.5).abs() < 1e-4));
        // Le bord coupé est vertical (axe Z) : la barrière le suit, en travers de la route.
        assert!(b.iter().all(|b| b.dir[0].abs() < 1e-5 && b.len == 6.0));
    }

    #[test]
    fn stripes_cover_barrier_and_are_ccw() {
        let b = Barrier {
            pos: [0.0, 0.0],
            dir: [0.0, 1.0],
            len: 6.0,
        };
        let s = barrier_stripes(&b, 1.0, 0.3);
        assert_eq!(s.len(), 6);
        assert!(s.iter().all(|r| mapgen::buildings::is_ccw_from_above(r)));
        // Premier et dernier coins aux deux bouts de la barrière (axe Z).
        assert!((s[0][0][1] + 3.0).abs() < 1e-5 && (s[5][1][1] - 3.0).abs() < 1e-5);
    }

    #[test]
    fn playable_excludes_water_quay_margin_and_outside() {
        let lake = Area {
            outer: square(),
            holes: vec![vec![[2.0, -2.0], [2.0, -8.0], [8.0, -8.0], [8.0, -2.0]]], // île horaire
        };
        let water = [lake];
        let play = rect_ring(&rect([-50.0, -50.0], [50.0, 50.0]));
        let ok = |p| is_playable(&play, &water, 0.5, 2.0, p);
        assert!(ok([20.0, 20.0]));
        assert!(!ok([5.0, -1.0])); // dans l'eau
        assert!(!ok([-2.0, -5.0])); // à 2 m du quai : trop près du mur
        assert!(ok([-3.0, -5.0]));
        assert!(!ok([49.0, 0.0])); // trop près du bord de la zone
        assert!(!ok([60.0, 0.0])); // hors zone
        assert!(ok([5.0, -5.0])); // milieu de l'île
        assert!(!ok([2.5, -5.0])); // île, mais trop près de sa rive
    }
}
