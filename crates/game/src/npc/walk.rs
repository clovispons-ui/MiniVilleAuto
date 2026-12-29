//! Le réseau des trottoirs et les murs de la ville : où marcher, par où fuir sans traverser un
//! bâtiment. Partagé par les piétons et les agents à pied. Aucune dépendance à la physique.

use bevy::math::Vec2;
use bevy::prelude::Resource;
use mapgen::rng::XorShift64;

use super::alert::Danger;
use super::rules::{Crossing, EndIndex, LINK_RADIUS, route_onto};
use crate::traffic::rules::{WallGrid, closest, path_clearance, point_along};

/// Pas d'échantillonnage (m) d'une ligne droite : plus fin que deux fois `BODY_MARGIN`, donc un
/// mur, même mince, ne peut pas passer entre deux points.
const LINE_STEP: f32 = 0.35;
/// Place (m) qu'il faut autour du corps.
pub const BODY_MARGIN: f32 = 0.28;
/// Un personnage hors du réseau cherche un trottoir jusqu'à cette distance (m).
const JOIN_RADIUS: f32 = 70.0;
/// En fuite, on juge le sens d'un trottoir à l'endroit où il mène dans `ESCAPE_LOOK` m. Un chemin
/// de fuite met à l'abri d'au moins `ESCAPE_GAIN` m ; on le cherche sur `ESCAPE_REACH` m et
/// `ESCAPE_DEPTH` rues, sans se rapprocher du danger de plus de `ESCAPE_DETOUR` m, ni jamais à
/// moins de `ESCAPE_NEAREST` m.
const ESCAPE_LOOK: f32 = 16.0;
const ESCAPE_GAIN: f32 = 1.5;
const ESCAPE_REACH: f32 = 90.0;
const ESCAPE_DEPTH: usize = 4;
const ESCAPE_DETOUR: f32 = 7.0;
const ESCAPE_NEAREST: f32 = 6.0;
/// En marchant, on évite le trottoir où il y a déjà `BUSY_COUNT` personnes à moins de
/// `BUSY_RADIUS` m de l'endroit où l'on sera dans `BUSY_LOOK` m.
const BUSY_LOOK: f32 = 9.0;
const BUSY_RADIUS: f32 = 7.0;
const BUSY_COUNT: usize = 3;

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
    ends: EndIndex,
    walls: WallGrid,
    /// Passages piétons équipés de feux.
    pub signals: Vec<Crossing>,
    /// Chaussées : axe et demi-largeur (m).
    roads: Vec<(Vec<Vec2>, f32)>,
}

impl WalkMap {
    pub fn new(strips: Vec<Strip>, walls: WallGrid, signals: Vec<Crossing>) -> Self {
        let (segs, room): (Vec<_>, Vec<_>) = strips.into_iter().map(|s| (s.points, s.room)).unzip();
        let ends = EndIndex::new(&segs);
        Self {
            segs,
            room,
            ends,
            walls,
            signals,
            roads: Vec::new(),
        }
    }

    pub fn with_roads(mut self, roads: Vec<(Vec<Vec2>, f32)>) -> Self {
        self.roads = roads;
        self
    }

    /// Sur la chaussée ? On y passe, on ne s'y arrête pas pour téléphoner ou discuter. Parcourt
    /// toutes les rues : à n'appeler qu'une fois le tirage au sort gagné.
    pub fn on_road(&self, p: Vec2) -> bool {
        self.roads.iter().any(|(line, half)| {
            line.windows(2)
                .any(|w| closest(w[0], w[1], p).distance(p) < *half)
        })
    }

    /// Les tronçons, numérotés, pour un tirage au mètre (`density::Pieces`).
    pub fn lines(&self) -> impl Iterator<Item = (usize, &[Vec2])> {
        self.segs.iter().map(Vec::as_slice).enumerate()
    }

    /// Point de passage à pied le plus proche de `p`, à moins de `reach` mètres et accepté par
    /// `keep` (un passage piéton n'est pas un endroit où attendre).
    pub fn nearest(&self, p: Vec2, reach: f32, keep: impl Fn(Vec2) -> bool) -> Option<Vec2> {
        self.segs
            .iter()
            .flat_map(|line| line.windows(2))
            .flat_map(|w| {
                // Le point le plus proche, et d'autres le long du tronçon s'il est refusé.
                let near = closest(w[0], w[1], p);
                [near, w[0], w[0].lerp(w[1], 0.5), w[1]]
            })
            .filter(|at| keep(*at))
            .min_by(|a, b| a.distance_squared(p).total_cmp(&b.distance_squared(p)))
            .filter(|at| at.distance(p) < reach)
    }

    /// Les murs de la ville : ce qui cache un passant à la caméra.
    pub fn walls(&self) -> &WallGrid {
        &self.walls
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
    /// qui éloigne le plus du danger. Sinon au hasard, en évitant les coins déjà pleins (`people` :
    /// tous les passants). `None` : cul-de-sac, ou rien qui éloigne du danger.
    pub fn next(
        &self,
        pos: Vec2,
        from: Option<usize>,
        threat: Option<Danger>,
        people: &[Vec2],
        rng: &mut XorShift64,
    ) -> Option<(usize, Vec<Vec2>)> {
        if let Some(danger) = threat {
            let (i, start) = self.escape(pos, danger)?;
            return Some((i, route_onto(pos, &self.segs[i], start)));
        }
        let mut near = self.links(pos);
        near.retain(|&(i, _)| Some(i) != from);
        if near.is_empty() {
            return None;
        }
        let calm: Vec<(usize, bool)> = near
            .iter()
            .copied()
            .filter(|&(i, start)| {
                let route = route_onto(pos, &self.segs[i], start);
                let there = point_along(&route, BUSY_LOOK).map_or(pos, |(p, _)| p);
                let there = people.iter().filter(|p| p.distance(there) < BUSY_RADIUS);
                there.count() < BUSY_COUNT
            })
            .collect();
        let choice = if calm.is_empty() { &near } else { &calm };
        let (i, start) = choice[rng.below(choice.len())];
        Some((i, route_onto(pos, &self.segs[i], start)))
    }

    /// Les trottoirs qu'on peut prendre depuis `pos` sans traverser de mur, chacun avec
    /// l'extrémité par où on le prend.
    fn links(&self, pos: Vec2) -> Vec<(usize, bool)> {
        self.ends
            .near(&self.segs, pos, LINK_RADIUS)
            .into_iter()
            .filter(|&(i, start, _)| self.end(i, start).is_some_and(|e| self.clear(pos, e)))
            .map(|(i, start, _)| (i, start))
            .collect()
    }

    /// Le premier trottoir du meilleur chemin de fuite : on regarde quelques rues plus loin, car
    /// il faut parfois longer un peu le danger pour atteindre le coin qui en éloigne. `None` :
    /// tous les chemins y ramènent.
    fn escape(&self, pos: Vec2, danger: Danger) -> Option<(usize, bool)> {
        let here = danger.safety(pos);
        // Jamais plus près que ça du danger en chemin.
        let floor = (here - ESCAPE_DETOUR).max(ESCAPE_NEAREST.min(here - 1.0));
        let mut seen: Vec<usize> = Vec::new();
        let mut best: Option<(f32, (usize, bool))> = None;
        // (où l'on est, premier trottoir pris, mètres parcourus, rues déjà prises)
        let mut front = vec![(pos, None, 0.0_f32, 0_usize)];
        while let Some((at, first, len, depth)) = front.pop() {
            for (i, start) in self.links(at) {
                if seen.contains(&i) {
                    continue;
                }
                seen.push(i);
                let route = route_onto(at, &self.segs[i], start);
                let first = first.unwrap_or((i, start));
                let mut walked = len;
                let mut safe = true;
                for w in route.windows(2) {
                    let step = w[0].distance(w[1]);
                    let samples = (step / 4.0).ceil().max(1.0) as usize;
                    for k in 1..=samples {
                        let t = k as f32 / samples as f32;
                        let there = danger.safety(w[0].lerp(w[1], t));
                        if there < floor {
                            safe = false;
                            break;
                        }
                        // Le gain, moins le chemin à faire pour l'obtenir.
                        let gain = there - here - 0.35 * (walked + step * t);
                        if there > here + ESCAPE_GAIN && best.is_none_or(|b| gain > b.0) {
                            best = Some((gain, first));
                        }
                    }
                    walked += step;
                    if !safe || walked > ESCAPE_REACH {
                        safe = false;
                        break;
                    }
                }
                if safe && depth + 1 < ESCAPE_DEPTH {
                    let end = route.last().copied().unwrap_or(at);
                    front.insert(0, (end, Some(first), walked, depth + 1));
                }
            }
        }
        best.map(|(_, first)| first)
    }

    fn end(&self, i: usize, start: bool) -> Option<Vec2> {
        let s = &self.segs[i];
        if start { s.first() } else { s.last() }.copied()
    }

    /// Chemin de `pos` au trottoir le plus proche qu'on peut rejoindre en ligne droite, puis le
    /// long de celui-ci (dans le sens qui éloigne de `threat`).
    pub fn join(&self, pos: Vec2, threat: Danger) -> Option<(usize, Vec<Vec2>)> {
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
        let route = |rest: Vec<Vec2>| {
            let mut path = vec![pos, at];
            path.extend(rest);
            path
        };
        let onward = route(s[k + 1..].to_vec());
        let back = route(s[..=k].iter().rev().copied().collect());
        let score = |path: &[Vec2]| threat.safety(look_ahead(path, 0, pos));
        Some((
            i,
            if score(&onward) >= score(&back) {
                onward
            } else {
                back
            },
        ))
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

/// Où sera, `ESCAPE_LOOK` mètres plus loin, qui est en `pos` et suit `path` à partir de `idx`.
pub fn look_ahead(path: &[Vec2], idx: usize, pos: Vec2) -> Vec2 {
    let mut rest = vec![pos];
    rest.extend(path.iter().skip(idx));
    point_along(&rest, ESCAPE_LOOK).map_or(pos, |(p, _)| p)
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
                .next(v(20.0, 0.0), Some(0), None, &[], &mut rng)
                .expect("un voisin accessible");
            assert_eq!(i, 2, "le tronçon derrière le mur est exclu");
            assert_eq!(path[1], v(20.0, 3.0));
        }
        // Cul-de-sac : personne n'est inventé, l'appelant fait demi-tour.
        assert_eq!(m.next(v(20.0, 40.0), Some(2), None, &[], &mut rng), None);
        assert_eq!(
            turn_back(&[v(0.0, 0.0), v(5.0, 0.0), v(9.0, 0.0)], 2, v(7.0, 0.0)),
            vec![v(7.0, 0.0), v(5.0, 0.0), v(0.0, 0.0)]
        );
    }

    /// En fuite, on ne prend jamais un trottoir qui ramène vers le danger.
    #[test]
    fn nobody_flees_towards_the_danger() {
        let m = map();
        let mut rng = XorShift64::new(3);
        let from = |x: f32, y: f32| Some(Danger::at(v(x, y)));
        // Au bout du premier trottoir, danger derrière soi : on part vers le bas.
        let onward = m.next(v(20.0, 0.0), Some(0), from(5.0, 0.0), &[], &mut rng);
        assert_eq!(onward.map(|n| n.0), Some(2));
        // Danger en bas : on revient sur ses pas plutôt que de passer devant.
        let back = m.next(v(20.0, 0.0), Some(0), from(20.0, 25.0), &[], &mut rng);
        assert_eq!(back.map(|n| n.0), Some(0));
        // Au fond du cul-de-sac, danger à son entrée : on reste où l'on est.
        let stuck = m.next(v(20.0, 40.0), Some(2), from(20.0, 25.0), &[], &mut rng);
        assert_eq!(stuck, None);
    }

    #[test]
    fn joining_leads_away_from_the_threat() {
        let m = map();
        let (i, path) = m
            .join(v(10.0, 2.0), Danger::at(v(12.0, 5.0)))
            .expect("trottoir proche");
        assert_eq!(i, 0);
        assert_eq!(path[1], v(10.0, 0.0));
        assert_eq!(path.last(), Some(&v(0.0, 0.0)), "à l'opposé du danger");
    }
}
