//! Le réseau des trottoirs et les murs de la ville : où marcher, par où fuir sans traverser un
//! bâtiment. Partagé par les piétons et les agents à pied. Aucune dépendance à la physique.

use bevy::math::Vec2;
use bevy::prelude::Resource;
use mapgen::rng::XorShift64;

use super::rules::{Crossing, EndIndex, LINK_RADIUS, length, route_onto};
use crate::traffic::rules::{WallGrid, closest, path_clearance};

/// Pas d'échantillonnage (m) d'une ligne droite : plus fin que deux fois `BODY_MARGIN`, donc un
/// mur, même mince, ne peut pas passer entre deux points.
const LINE_STEP: f32 = 0.35;
/// Place (m) qu'il faut autour du corps.
pub const BODY_MARGIN: f32 = 0.28;
/// Un personnage hors du réseau cherche un trottoir jusqu'à cette distance (m).
const JOIN_RADIUS: f32 = 70.0;

/// Un trottoir ou un chemin piéton, et l'écart (m) qu'on peut y prendre de chaque côté.
#[derive(Debug, Clone, PartialEq)]
pub struct Strip {
    pub points: Vec<Vec2>,
    pub room: f32,
}

#[derive(Resource)]
pub struct WalkMap {
    pub segs: Vec<Vec<Vec2>>,
    pub room: Vec<f32>,
    /// Longueurs cumulées (pour tirer un tronçon au prorata de sa longueur).
    cum: Vec<f32>,
    ends: EndIndex,
    walls: WallGrid,
    /// Passages piétons équipés de feux.
    pub signals: Vec<Crossing>,
}

impl WalkMap {
    pub fn new(strips: Vec<Strip>, walls: WallGrid, signals: Vec<Crossing>) -> Self {
        let (segs, room): (Vec<_>, Vec<_>) = strips.into_iter().map(|s| (s.points, s.room)).unzip();
        let mut total = 0.0;
        let cum = segs
            .iter()
            .map(|s: &Vec<Vec2>| {
                total += length(s);
                total
            })
            .collect();
        let ends = EndIndex::new(&segs);
        Self {
            segs,
            room,
            cum,
            ends,
            walls,
            signals,
        }
    }

    /// Tronçon tiré au hasard (`roll` dans [0, 1[) parmi ceux qui passent à moins de `reach` de
    /// `at`, au prorata de leur longueur.
    pub fn pick_near(&self, at: Vec2, reach: f32, roll: f32) -> Option<usize> {
        let near: Vec<(usize, f32)> = (0..self.segs.len())
            .filter(|&i| {
                let mut parts = self.segs[i].windows(2);
                parts.any(|w| closest(w[0], w[1], at).distance(at) < reach)
            })
            .map(|i| (i, self.cum[i] - if i > 0 { self.cum[i - 1] } else { 0.0 }))
            .collect();
        let mut left = roll * near.iter().map(|n| n.1).sum::<f32>();
        near.iter()
            .find(|n| {
                left -= n.1;
                left <= 0.0
            })
            .or(near.last())
            .map(|n| n.0)
    }

    /// Peut-on aller tout droit de `a` à `b` sans frôler un mur ?
    pub fn clear(&self, a: Vec2, b: Vec2) -> bool {
        path_clearance(&self.walls, &[a, b], LINE_STEP, BODY_MARGIN + 0.05) >= BODY_MARGIN
    }

    /// Comme `clear`, mais un corps déjà collé à un mur a le droit de s'en éloigner.
    pub fn clear_step(&self, a: Vec2, b: Vec2) -> bool {
        let max = BODY_MARGIN + 0.05;
        let end = self.walls.clearance(b, max);
        end >= BODY_MARGIN || (end > 0.02 && end >= self.walls.clearance(a, max))
    }

    /// Tronçon suivant pour qui arrive en `pos` au bout de `from` : un voisin qu'on atteint sans
    /// traverser de mur, de préférence pas celui qu'on vient de finir. En fuite (`threat`), celui
    /// qui éloigne le plus du danger. `None` : cul-de-sac, il faut faire demi-tour.
    pub fn next(
        &self,
        pos: Vec2,
        from: Option<usize>,
        threat: Option<Vec2>,
        rng: &mut XorShift64,
    ) -> Option<(usize, Vec<Vec2>)> {
        let mut near = self.ends.near(&self.segs, pos, LINK_RADIUS);
        near.retain(|&(i, start, _)| {
            Some(i) != from && self.end(i, start).is_some_and(|e| self.clear(pos, e))
        });
        let (i, start) = match threat {
            Some(t) => near
                .iter()
                .map(|&(i, start, _)| (i, start, self.lead(i, start).distance(t)))
                .max_by(|a, b| a.2.total_cmp(&b.2))
                .map(|(i, start, _)| (i, start))?,
            None if near.is_empty() => return None,
            None => {
                let (i, start, _) = near[rng.below(near.len())];
                (i, start)
            }
        };
        Some((i, route_onto(pos, &self.segs[i], start)))
    }

    fn end(&self, i: usize, start: bool) -> Option<Vec2> {
        let s = &self.segs[i];
        if start { s.first() } else { s.last() }.copied()
    }

    /// Où mène le tronçon `i` pris par son extrémité `start` : son autre bout.
    fn lead(&self, i: usize, start: bool) -> Vec2 {
        self.end(i, !start).unwrap_or(Vec2::ZERO)
    }

    /// Chemin de `pos` au trottoir le plus proche qu'on peut rejoindre en ligne droite, puis le
    /// long de celui-ci (dans le sens qui éloigne de `threat`).
    pub fn join(&self, pos: Vec2, threat: Vec2) -> Option<(usize, Vec<Vec2>)> {
        let mut found: Vec<(f32, usize, usize, Vec2)> = Vec::new();
        for (i, s) in self.segs.iter().enumerate() {
            let best = s
                .windows(2)
                .enumerate()
                .map(|(k, w)| {
                    let p = closest(w[0], w[1], pos);
                    (p.distance(pos), i, k, p)
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            found.extend(best.filter(|b| b.0 < JOIN_RADIUS));
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (_, i, k, at) = found
            .into_iter()
            .take(12)
            .find(|&(_, _, _, p)| self.clear(pos, p))?;
        let s = &self.segs[i];
        let mut path = vec![pos, at];
        let (first, last) = (s.first()?, s.last()?);
        if last.distance(threat) >= first.distance(threat) {
            path.extend(s[k + 1..].iter().copied());
        } else {
            path.extend(s[..=k].iter().rev().copied());
        }
        Some((i, path))
    }

    /// Longueur (≤ `reach`) qu'on peut parcourir depuis `pos` vers `dir` avant un mur.
    pub fn open_distance(&self, pos: Vec2, dir: Vec2, reach: f32) -> f32 {
        let steps = (reach / LINE_STEP).ceil().max(1.0) as usize;
        let max = BODY_MARGIN + 0.05;
        for k in 1..=steps {
            let d = reach * k as f32 / steps as f32;
            if self.walls.clearance(pos + dir * d, max) < BODY_MARGIN {
                return reach * (k - 1) as f32 / steps as f32;
            }
        }
        reach
    }
}

/// Demi-tour : le chemin déjà parcouru (points avant `idx`), repris à l'envers depuis `pos`.
pub fn turn_back(path: &[Vec2], idx: usize, pos: Vec2) -> Vec<Vec2> {
    let mut back = vec![pos];
    back.extend(path[..idx.min(path.len())].iter().rev().copied());
    back
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    /// Un trottoir droit de (0,0) à (20,0), un second au-delà d'un mur vertical en x = 23, et un
    /// troisième qui part vers le bas.
    fn map() -> WalkMap {
        let strip = |a: Vec2, b: Vec2| Strip {
            points: vec![a, b],
            room: 0.5,
        };
        WalkMap::new(
            vec![
                strip(v(0.0, 0.0), v(20.0, 0.0)),
                strip(v(26.0, 0.0), v(60.0, 0.0)),
                strip(v(20.0, 3.0), v(20.0, 40.0)),
            ],
            WallGrid::new([(v(23.0, -10.0), v(23.0, 10.0))], 20.0),
            Vec::new(),
        )
    }

    #[test]
    fn walls_block_straight_lines_even_between_samples() {
        let m = map();
        assert!(m.clear(v(0.0, 0.0), v(22.0, 0.0)));
        for x in [25.0, 25.13, 25.31] {
            assert!(!m.clear(v(20.0, 0.0), v(x, 0.0)), "mur traversé vers {x}");
        }
        assert!((m.open_distance(v(20.0, 0.0), Vec2::X, 8.0) - 2.5).abs() < 0.5);
        assert_eq!(m.open_distance(v(20.0, 0.0), Vec2::NEG_X, 8.0), 8.0);
    }

    #[test]
    fn next_strip_is_never_behind_a_wall() {
        let m = map();
        let mut rng = XorShift64::new(3);
        for _ in 0..50 {
            let (i, path) = m
                .next(v(20.0, 0.0), Some(0), None, &mut rng)
                .expect("un voisin accessible");
            assert_eq!(i, 2, "le tronçon derrière le mur est exclu");
            assert_eq!(path[1], v(20.0, 3.0));
        }
        // Cul-de-sac : personne n'est inventé, l'appelant fait demi-tour.
        assert_eq!(m.next(v(20.0, 40.0), Some(2), None, &mut rng), None);
        assert_eq!(
            turn_back(&[v(0.0, 0.0), v(5.0, 0.0), v(9.0, 0.0)], 2, v(7.0, 0.0)),
            vec![v(7.0, 0.0), v(5.0, 0.0), v(0.0, 0.0)]
        );
    }

    #[test]
    fn joining_leads_away_from_the_threat() {
        let m = map();
        let (i, path) = m.join(v(10.0, 2.0), v(12.0, 5.0)).expect("trottoir proche");
        assert_eq!(i, 0);
        assert_eq!(path[1], v(10.0, 0.0));
        assert_eq!(path.last(), Some(&v(0.0, 0.0)), "à l'opposé du danger");
    }
}
