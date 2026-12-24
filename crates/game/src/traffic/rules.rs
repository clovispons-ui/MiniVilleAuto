//! Règles de conduite des voitures civiles (P34) : fonctions pures, sans ECS. Plan 2D :
//! `Vec2(x, z)`, X à l'est, Z au sud ; la droite d'une direction `d` est `(-d.y, d.x)`.

use bevy::math::Vec2;
use mapgen::types::{RoadEdge, RoadGraph};

use crate::core::SignalPhase;
use crate::police::ai::signed_angle;

/// Décélération confortable (m/s²) : sert à choisir où freiner devant un feu ou une voiture.
pub const COMFORT_DECEL: f32 = 3.5;
/// Distance de sécurité minimale derrière la voiture de devant, à l'arrêt (m), et temps inter-véhicule (s).
pub const MIN_GAP: f32 = 4.0;
/// Les voitures s'arrêtent à cette distance (m) avant le centre du carrefour à feux.
pub const STOP_BEFORE_NODE: f32 = 9.0;
/// Vitesse maximale dans un carrefour sans feux (m/s).
pub const JUNCTION_SPEED: f32 = 6.0;

/// Vitesse de croisière (m/s) selon la classe de route.
pub fn road_speed(class: &str) -> f32 {
    match class {
        "motorway" | "trunk" | "primary" => 14.0,
        "secondary" => 12.0,
        "tertiary" => 10.0,
        "living_street" | "service" => 5.0,
        _ => 8.0,
    }
}

/// Polyligne décalée de `off` mètres vers la droite du sens de marche (négatif : vers la gauche).
/// Aux sommets, le décalage suit la bissectrice (limitée, pour ne pas partir loin dans un angle aigu).
pub fn offset_polyline(points: &[Vec2], off: f32) -> Vec<Vec2> {
    let normal = |a: Vec2, b: Vec2| {
        let d = (b - a).normalize_or(Vec2::NEG_Y);
        Vec2::new(-d.y, d.x)
    };
    let n = points.len();
    (0..n)
        .map(|i| {
            let before = (i > 0).then(|| normal(points[i - 1], points[i]));
            let after = (i + 1 < n).then(|| normal(points[i], points[i + 1]));
            let nrm = match (before, after) {
                (Some(a), Some(b)) => {
                    let m = (a + b).normalize_or(a);
                    // Miter : 1 / cos(demi-angle), limité à 1,6.
                    m / m.dot(a).max(0.62)
                }
                (Some(a), None) | (None, Some(a)) => a,
                (None, None) => Vec2::ZERO,
            };
            points[i] + nrm * off
        })
        .collect()
}

/// Décalage de la voie (m) sur une route de largeur `width` : un peu moins du quart.
pub fn lane_offset(width: f32) -> f32 {
    (width * 0.22).clamp(1.0, 2.2)
}

/// Une façon de quitter un carrefour : l'arête, son sens (`true` : de `a` vers `b`) et la
/// direction de départ.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Arm {
    pub edge: usize,
    pub forward: bool,
    pub dir: Vec2,
}

/// Toutes les sorties permises d'un nœud (sens uniques respectés).
pub fn arms(graph: &RoadGraph, node: u32) -> Vec<Arm> {
    let mut out = Vec::new();
    for (i, e) in graph.edges.iter().enumerate() {
        if e.points.len() < 2 {
            continue;
        }
        if e.a == node {
            out.push(Arm {
                edge: i,
                forward: true,
                dir: dir_between(e.points[0], e.points[1]),
            });
        }
        if e.b == node && !e.oneway {
            let n = e.points.len();
            out.push(Arm {
                edge: i,
                forward: false,
                dir: dir_between(e.points[n - 1], e.points[n - 2]),
            });
        }
    }
    out
}

fn dir_between(a: [f32; 2], b: [f32; 2]) -> Vec2 {
    (Vec2::from(b) - Vec2::from(a)).normalize_or(Vec2::NEG_Y)
}

/// Poids de tirage d'un virage de `angle` rad (positif à droite) : tout droit courant, demi-tour
/// presque jamais (seulement en cul-de-sac).
pub fn turn_weight(angle: f32) -> f32 {
    let a = angle.abs();
    if a < 0.45 {
        3.0
    } else if a < 2.4 {
        if angle > 0.0 { 2.0 } else { 1.4 }
    } else {
        0.02
    }
}

/// Choix de la sortie parmi `outs` (directions de départ) pour une voiture qui arrive avec le
/// cap `incoming`, `roll` ∈ [0, 1). Renvoie l'indice, `None` s'il n'y a aucune sortie.
pub fn choose_turn(incoming: Vec2, outs: &[Vec2], roll: f32) -> Option<usize> {
    let weights: Vec<f32> = outs
        .iter()
        .map(|&d| turn_weight(signed_angle(incoming, d)))
        .collect();
    let total: f32 = weights.iter().sum();
    if outs.is_empty() || total <= 0.0 {
        return None;
    }
    let mut acc = 0.0;
    for (i, w) in weights.iter().enumerate() {
        acc += w / total;
        if roll < acc {
            return Some(i);
        }
    }
    Some(outs.len() - 1)
}

/// Groupe de feux (0 ou 1) d'un bras d'angle `angle` parmi ceux du carrefour (`arms`, angles en
/// radians). Les deux bras les plus opposés donnent l'axe de la rue principale : tout ce qui suit
/// cet axe passe ensemble, tout ce qui le croise attend. La pose des feux (`map/props.rs`) et la
/// circulation lisent la même règle.
pub fn signal_group(arms: &[f32], angle: f32) -> u8 {
    let mut axis = (f32::MAX, angle);
    for (i, &a) in arms.iter().enumerate() {
        for &b in &arms[i + 1..] {
            // `cos` vaut -1 pour deux bras exactement opposés.
            let c = (a - b).cos();
            if c < axis.0 - 1e-4 {
                axis = (c, a);
            }
        }
    }
    u8::from((angle - axis.1).sin().abs() > std::f32::consts::FRAC_1_SQRT_2)
}

/// Groupe de feux (0 ou 1) du bras `edge` au carrefour `node` (voir `signal_group`).
pub fn arm_group(graph: &RoadGraph, node: u32, edge: usize) -> u8 {
    let angle = |e: &RoadEdge| {
        let mut p = e.points.clone();
        if e.b == node {
            p.reverse();
        }
        (p[1][1] - p[0][1]).atan2(p[1][0] - p[0][0])
    };
    let edges: Vec<(usize, f32)> = graph
        .edges
        .iter()
        .enumerate()
        .filter(|(_, e)| (e.a == node || e.b == node) && e.points.len() >= 2)
        .map(|(i, e)| (i, angle(e)))
        .collect();
    let angles: Vec<f32> = edges.iter().map(|e| e.1).collect();
    edges
        .iter()
        .find(|(i, _)| *i == edge)
        .map_or(0, |&(_, a)| signal_group(&angles, a))
}

/// Vitesse (m/s) à ne pas dépasser pour pouvoir s'arrêter en `dist` mètres à `COMFORT_DECEL`.
pub fn stop_speed(dist: f32) -> f32 {
    (2.0 * COMFORT_DECEL * dist.max(0.0)).sqrt()
}

/// Doit-on s'arrêter à la ligne située à `dist` mètres (négatif : déjà franchie) ?
/// Rouge : oui tant que la ligne n'est pas franchie. Orange : oui si on peut encore s'arrêter
/// confortablement. Vert : non.
pub fn must_stop(phase: SignalPhase, dist: f32, speed: f32) -> bool {
    if dist < -0.5 {
        return false;
    }
    match phase {
        SignalPhase::Green => false,
        SignalPhase::Red => true,
        SignalPhase::Orange => dist >= speed * speed / (2.0 * COMFORT_DECEL),
    }
}

/// Vitesse maximale pour garder la distance avec un obstacle à `gap` mètres devant : nulle à
/// `MIN_GAP`, sinon celle qui permet de s'arrêter avant.
pub fn follow_speed(gap: f32) -> f32 {
    stop_speed(gap - MIN_GAP)
}

/// Distance (m) à la personne la plus proche dans le couloir devant une voiture en `pos` qui
/// regarde vers `fwd` (portée `range`, demi-largeur `side`).
pub fn person_ahead(pos: Vec2, fwd: Vec2, people: &[Vec2], range: f32, side: f32) -> Option<f32> {
    people
        .iter()
        .map(|p| *p - pos)
        .filter(|d| d.dot(fwd.perp()).abs() <= side)
        .map(|d| d.dot(fwd))
        .filter(|along| (0.0..=range).contains(along))
        .min_by(f32::total_cmp)
}

/// Longueur (m) de la polyligne `path` restant à parcourir à partir de la projection de `pos`.
pub fn remaining(path: &[Vec2], pos: Vec2) -> f32 {
    let Some((seg, proj)) = path
        .windows(2)
        .enumerate()
        .map(|(i, w)| (i, closest(w[0], w[1], pos)))
        .min_by(|a, b| {
            a.1.distance_squared(pos)
                .total_cmp(&b.1.distance_squared(pos))
        })
    else {
        return 0.0;
    };
    let tail: f32 = path[seg + 1..]
        .windows(2)
        .map(|w| w[0].distance(w[1]))
        .sum();
    proj.distance(path[seg + 1]) + tail
}

/// Rayon de virage selon les vitesses de croisière des deux voies.
pub fn turn_radius(incoming_speed: f32, outgoing_speed: f32) -> f32 {
    if incoming_speed.min(outgoing_speed) >= 12.0 {
        8.5
    } else {
        5.5
    }
}

/// Lisse un carrefour par une courbe de Bézier cubique, en retirant `radius` mètres avant et
/// après le sommet pour conserver le cap des deux voies.
pub fn bezier_turn(incoming: &[Vec2], outgoing: &[Vec2], radius: f32) -> Vec<Vec2> {
    if incoming.len() < 2 {
        return outgoing.to_vec();
    }
    if outgoing.len() < 2 {
        return incoming.to_vec();
    }
    let head = trim_end(incoming, radius.max(0.0));
    let tail = trim_start(outgoing, radius.max(0.0));
    let Some(&p0) = head.last() else {
        return incoming.to_vec();
    };
    let Some(&p3) = tail.first() else {
        return incoming
            .iter()
            .chain(outgoing.iter().skip(1))
            .copied()
            .collect();
    };
    let in_dir = (p0 - head[head.len().saturating_sub(2)]).normalize_or(Vec2::NEG_Y);
    let out_dir = (tail.get(1).copied().unwrap_or(p3) - p3).normalize_or(in_dir);
    let handle = radius.max(0.0) * 0.55;
    let p1 = p0 + in_dir * handle;
    let p2 = p3 - out_dir * handle;
    let mut path = head;
    for step in 1..=8 {
        let t = step as f32 / 8.0;
        let u = 1.0 - t;
        path.push(
            p0 * u.powi(3)
                + p1 * (3.0 * u.powi(2) * t)
                + p2 * (3.0 * u * t.powi(2))
                + p3 * t.powi(3),
        );
    }
    path.extend(tail.into_iter().skip(1));
    path
}

fn trim_start(path: &[Vec2], distance: f32) -> Vec<Vec2> {
    let Some(&first) = path.first() else {
        return Vec::new();
    };
    let mut left = distance;
    for (i, segment) in path.windows(2).enumerate() {
        let len = segment[0].distance(segment[1]);
        if len >= left && len > 1e-6 {
            let start = segment[0].lerp(segment[1], left / len);
            return std::iter::once(start)
                .chain(path[i + 1..].iter().copied())
                .collect();
        }
        left -= len;
    }
    vec![path.last().copied().unwrap_or(first)]
}

fn trim_end(path: &[Vec2], distance: f32) -> Vec<Vec2> {
    let mut reversed: Vec<Vec2> = path.iter().rev().copied().collect();
    reversed = trim_start(&reversed, distance);
    reversed.reverse();
    reversed
}

/// Point du segment `a`-`b` le plus proche de `p`.
pub fn closest(a: Vec2, b: Vec2, p: Vec2) -> Vec2 {
    let ab = b - a;
    let len2 = ab.length_squared();
    if len2 < 1e-6 {
        return a;
    }
    a + ab * ((p - a).dot(ab) / len2).clamp(0.0, 1.0)
}

/// Point à `dist` mètres du début de la polyligne `points` et direction du segment (borné aux extrémités).
pub fn point_along(points: &[Vec2], dist: f32) -> Option<(Vec2, Vec2)> {
    let mut left = dist.max(0.0);
    let mut last = None;
    for w in points.windows(2) {
        let len = w[0].distance(w[1]);
        let dir = (w[1] - w[0]).normalize_or(Vec2::NEG_Y);
        last = Some((w[1], dir));
        if len >= left {
            return Some((w[0] + dir * left, dir));
        }
        left -= len;
    }
    last
}

/// Rangée de murs de bâtiments rangés dans une grille, pour mesurer vite la distance au mur le plus proche.
pub struct WallGrid {
    cell: f32,
    cells: std::collections::HashMap<(i32, i32), Vec<(Vec2, Vec2)>>,
}

impl WallGrid {
    pub fn new(segments: impl IntoIterator<Item = (Vec2, Vec2)>, cell: f32) -> Self {
        let mut cells: std::collections::HashMap<(i32, i32), Vec<(Vec2, Vec2)>> =
            Default::default();
        for (a, b) in segments {
            let (lo, hi) = (a.min(b), a.max(b));
            for x in (lo.x / cell).floor() as i32..=(hi.x / cell).floor() as i32 {
                for z in (lo.y / cell).floor() as i32..=(hi.y / cell).floor() as i32 {
                    cells.entry((x, z)).or_default().push((a, b));
                }
            }
        }
        Self { cell, cells }
    }

    /// Distance de `p` au mur le plus proche, cherchée jusqu'à `max` mètres (`max` si aucun).
    pub fn clearance(&self, p: Vec2, max: f32) -> f32 {
        let cell = |v: f32| (v / self.cell).floor() as i32;
        let mut best = max;
        for x in cell(p.x - max)..=cell(p.x + max) {
            for z in cell(p.y - max)..=cell(p.y + max) {
                for &(a, b) in self.cells.get(&(x, z)).into_iter().flatten() {
                    best = best.min(closest(a, b, p).distance(p));
                }
            }
        }
        best
    }

    /// Un mur coupe-t-il le segment `a`-`b` ? Sert de ligne de vue : les bâtiments, plus hauts
    /// qu'une voiture ou qu'un passant, cachent ce qui est derrière eux.
    pub fn blocked(&self, a: Vec2, b: Vec2) -> bool {
        let len = a.distance(b);
        // Cellules traversées : pas d'un quart de cellule, plus les voisines en diagonale.
        let steps = (len / (self.cell * 0.25)).ceil().max(1.0) as i32;
        let mut seen: Vec<(i32, i32)> = Vec::with_capacity(steps as usize + 1);
        for i in 0..=steps {
            let p = a.lerp(b, i as f32 / steps as f32);
            let key = (
                (p.x / self.cell).floor() as i32,
                (p.y / self.cell).floor() as i32,
            );
            if seen.last() != Some(&key) && !seen.contains(&key) {
                seen.push(key);
            }
        }
        seen.iter().any(|key| {
            self.cells
                .get(key)
                .into_iter()
                .flatten()
                .any(|&(c, d)| segments_cross(a, b, c, d))
        })
    }
}

/// Les segments `a`-`b` et `c`-`d` se coupent-ils (contact aux extrémités compris) ?
pub fn segments_cross(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    let side = |p: Vec2, q: Vec2, r: Vec2| (q - p).perp_dot(r - p);
    let (d1, d2) = (side(c, d, a), side(c, d, b));
    let (d3, d4) = (side(a, b, c), side(a, b, d));
    if ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
    {
        return true;
    }
    let on = |p: Vec2, q: Vec2, r: Vec2, s: f32| {
        s.abs() < 1e-6 && r.cmpge(p.min(q) - 1e-6).all() && r.cmple(p.max(q) + 1e-6).all()
    };
    on(c, d, a, d1) || on(c, d, b, d2) || on(a, b, c, d3) || on(a, b, d, d4)
}

/// Distance minimale aux murs le long d'une polyligne (échantillonnée tous les `step` mètres).
pub fn path_clearance(walls: &WallGrid, points: &[Vec2], step: f32, max: f32) -> f32 {
    let mut best = max;
    for w in points.windows(2) {
        let n = (w[0].distance(w[1]) / step).ceil().max(1.0) as i32;
        for i in 0..=n {
            best = best.min(walls.clearance(w[0].lerp(w[1], i as f32 / n as f32), max));
        }
    }
    best
}

/// Comment une route est empruntée : décalage de la voie, sens imposé sur une route à double
/// sens trop étroite pour croiser (`Some(true)` : de `a` vers `b`), ou interdite.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LaneRule {
    pub offset: f32,
    pub only: Option<bool>,
    pub banned: bool,
}

/// Une voiture fait ~1,8 m de large : il lui faut au moins 1,4 m de marge entre l'axe et les murs
/// pour passer, et 2,9 m pour croiser une autre voiture sur une route à double sens.
pub const MIN_CLEAR: f32 = 1.4;
pub const TWO_WAY_CLEAR: f32 = 2.9;

/// Règle de circulation d'une route de largeur `width`, dont l'axe est à `clear` mètres des murs
/// au plus près. `index` départage le sens d'une route étroite à double sens.
pub fn lane_rule(clear: f32, width: f32, oneway: bool, index: usize) -> LaneRule {
    if clear < MIN_CLEAR {
        return LaneRule {
            offset: 0.0,
            only: None,
            banned: true,
        };
    }
    if !oneway && clear < TWO_WAY_CLEAR {
        return LaneRule {
            offset: 0.0,
            only: Some(index.is_multiple_of(2)),
            banned: false,
        };
    }
    LaneRule {
        offset: lane_offset(width).min(clear - MIN_CLEAR + 0.2).max(0.0),
        only: None,
        banned: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    #[test]
    fn drivers_see_people_in_front_of_them_only() {
        let look = |p: [f32; 2]| person_ahead(Vec2::ZERO, Vec2::X, &[Vec2::from(p)], 14.0, 1.15);
        assert_eq!(look([6.0, 0.8]), Some(6.0));
        assert_eq!(look([6.0, 2.0]), None, "sur le trottoir");
        assert_eq!(look([-3.0, 0.0]), None, "derrière");
        assert_eq!(look([30.0, 0.0]), None, "loin");
        let two = [Vec2::new(9.0, 0.0), Vec2::new(5.0, -0.5)];
        assert_eq!(
            person_ahead(Vec2::ZERO, Vec2::X, &two, 14.0, 1.15),
            Some(5.0)
        );
    }

    /// Deux rues qui se croisent n'ont jamais le vert ensemble, même au carrefour en T.
    #[test]
    fn crossing_streets_never_share_a_green_light() {
        let deg = |a: f32| a.to_radians();
        for arms in [
            vec![0.0, 90.0, 180.0, -90.0],
            vec![-104.0, 74.0, 169.0],
            vec![10.0, -80.0, 185.0],
            vec![0.0, 175.0],
        ] {
            let rad: Vec<f32> = arms.iter().map(|a| deg(*a)).collect();
            for (i, a) in arms.iter().enumerate() {
                for b in &arms[i + 1..] {
                    let gap = deg(a - b).sin().abs();
                    let same = signal_group(&rad, deg(*a)) == signal_group(&rad, deg(*b));
                    assert_eq!(same, gap < 0.7, "bras {a}° et {b}° de {arms:?}");
                }
            }
        }
    }

    #[test]
    fn lane_is_on_the_right_of_travel() {
        // Vers l'est (+X) : la droite est le sud (+Z).
        let east = offset_polyline(&[v(0.0, 0.0), v(10.0, 0.0)], 1.5);
        assert!(
            (east[0] - v(0.0, 1.5)).length() < 1e-4 && (east[1] - v(10.0, 1.5)).length() < 1e-4
        );
        // Dans l'autre sens, l'autre côté : les deux voies ne se superposent pas.
        let west = offset_polyline(&[v(10.0, 0.0), v(0.0, 0.0)], 1.5);
        assert!((west[0] - v(10.0, -1.5)).length() < 1e-4);
        // Un virage à 90° : le sommet reste à 1,5 m des deux segments (et pas moins).
        let l = offset_polyline(&[v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0)], 1.5);
        assert!((l[1] - v(8.5, 1.5)).length() < 1e-3, "{:?}", l[1]);
    }

    #[test]
    fn arms_respect_one_way_streets() {
        let edge = |a, b, oneway| RoadEdge {
            a,
            b,
            points: vec![[0.0, 0.0], [10.0, 0.0]],
            length: 10.0,
            name: None,
            oneway,
            width: 6.0,
            class: "residential".into(),
        };
        let g = RoadGraph {
            nodes: vec![[0.0, 0.0], [10.0, 0.0]],
            edges: vec![edge(0, 1, true), edge(0, 1, false)],
        };
        // Sens unique 0 → 1 : on peut le prendre depuis 0, pas depuis 1.
        assert_eq!(arms(&g, 0).len(), 2);
        let from_end = arms(&g, 1);
        assert_eq!(from_end.len(), 1);
        assert_eq!(from_end[0].edge, 1);
        assert!(!from_end[0].forward);
        assert!((from_end[0].dir - v(-1.0, 0.0)).length() < 1e-5);
    }

    #[test]
    fn turn_choice_prefers_straight_and_rarely_reverses() {
        let incoming = v(1.0, 0.0); // vers l'est
        // Sorties : droit (est), droite (sud), gauche (nord), demi-tour (ouest).
        let outs = [v(1.0, 0.0), v(0.0, 1.0), v(0.0, -1.0), v(-1.0, 0.0)];
        let count = |i: usize| {
            (0..10_000)
                .filter(|r| choose_turn(incoming, &outs, *r as f32 / 10_000.0) == Some(i))
                .count()
        };
        let (straight, right, left, back) = (count(0), count(1), count(2), count(3));
        assert!(straight > right && right > left && left > back);
        assert!(back < 60, "demi-tour : {back}");
        // Cul-de-sac : le demi-tour est la seule sortie.
        assert_eq!(choose_turn(incoming, &[v(-1.0, 0.0)], 0.5), Some(0));
        assert_eq!(choose_turn(incoming, &[], 0.5), None);
    }

    #[test]
    fn opposite_arms_share_a_group_and_crossing_arms_do_not() {
        let edge = |b: u32, p: [f32; 2]| RoadEdge {
            a: 0,
            b,
            points: vec![[0.0, 0.0], p],
            length: 50.0,
            name: None,
            oneway: false,
            width: 6.0,
            class: "residential".into(),
        };
        let g = RoadGraph {
            nodes: vec![
                [0.0, 0.0],
                [50.0, 0.0],
                [0.0, 50.0],
                [-50.0, 0.0],
                [0.0, -50.0],
            ],
            edges: vec![
                edge(1, [50.0, 0.0]),
                edge(2, [0.0, 50.0]),
                edge(3, [-50.0, 0.0]),
                edge(4, [0.0, -50.0]),
            ],
        };
        let group = |e| arm_group(&g, 0, e);
        assert_eq!(group(0), group(2), "est et ouest");
        assert_eq!(group(1), group(3), "sud et nord");
        assert_ne!(group(0), group(1), "est et sud se croisent");
    }

    #[test]
    fn stopping_rules_at_lights() {
        use SignalPhase::*;
        assert!(!must_stop(Green, 5.0, 10.0));
        assert!(must_stop(Red, 30.0, 8.0));
        assert!(must_stop(Red, 0.0, 8.0));
        assert!(
            !must_stop(Red, -3.0, 8.0),
            "ligne franchie : on dégage le carrefour"
        );
        // Orange à 10 m : on s'arrête à 5 m/s (freinage 3,6 m) mais on passe à 12 m/s (20 m).
        assert!(must_stop(Orange, 10.0, 5.0));
        assert!(!must_stop(Orange, 10.0, 12.0));
        // La vitesse permise décroît jusqu'à zéro à la ligne.
        assert_eq!(stop_speed(0.0), 0.0);
        assert!(stop_speed(20.0) > stop_speed(5.0));
        let v = stop_speed(20.0);
        assert!(v * v / (2.0 * COMFORT_DECEL) <= 20.0 + 1e-3);
        assert!(must_stop(Orange, 7.0, 7.0), "seuil exact v²/7");
        assert!(!must_stop(Orange, 6.99, 7.0), "trop près pour s'arrêter");
    }

    #[test]
    fn junction_turn_uses_a_smooth_bezier_between_the_two_road_legs() {
        let incoming = [Vec2::new(-10.0, 0.0), Vec2::ZERO];
        let outgoing = [Vec2::ZERO, Vec2::new(0.0, 10.0)];
        let path = bezier_turn(&incoming, &outgoing, 5.5);
        assert_eq!(path.first(), incoming.first());
        assert_eq!(path.last(), outgoing.last());
        assert!(path.len() >= 10);
        assert!(
            path[4].distance(Vec2::ZERO) > 1.0,
            "la trajectoire arrondit le coin"
        );
        assert_eq!(turn_radius(14.0, 12.0), 8.5);
        assert_eq!(turn_radius(12.0, 10.0), 5.5);
    }

    #[test]
    fn following_keeps_a_gap() {
        assert_eq!(follow_speed(MIN_GAP), 0.0);
        assert_eq!(follow_speed(1.0), 0.0, "trop près : arrêt");
        assert!(follow_speed(20.0) > follow_speed(8.0));
    }

    /// Lot 2 : un immeuble cache ce qui est derrière lui, pas ce qui est à côté.
    #[test]
    fn walls_block_the_line_of_sight() {
        // Un immeuble carré de 20 m, entre x = 40 et x = 60.
        let ring = [v(40.0, -10.0), v(60.0, -10.0), v(60.0, 10.0), v(40.0, 10.0)];
        let walls = WallGrid::new((0..4).map(|i| (ring[i], ring[(i + 1) % 4])), 20.0);
        assert!(
            walls.blocked(v(0.0, 0.0), v(100.0, 0.0)),
            "derrière l'immeuble"
        );
        assert!(
            walls.blocked(v(100.0, 3.0), v(-5.0, -4.0)),
            "dans l'autre sens"
        );
        assert!(!walls.blocked(v(0.0, 0.0), v(100.0, 30.0)), "à côté");
        assert!(!walls.blocked(v(0.0, 0.0), v(30.0, 0.0)), "devant");
        assert!(!walls.blocked(v(0.0, 25.0), v(500.0, 25.0)), "rue dégagée");
        // Ligne qui frôle un coin : il compte comme mur.
        assert!(segments_cross(
            v(0.0, 0.0),
            v(2.0, 2.0),
            v(1.0, 1.0),
            v(3.0, 0.0)
        ));
        assert!(!segments_cross(
            v(0.0, 0.0),
            v(1.0, 0.0),
            v(0.0, 1.0),
            v(1.0, 1.0)
        ));
    }

    #[test]
    fn wall_clearance_and_lane_rules() {
        // Un mur droit à 3 m au sud de l'axe z = 0.
        let walls = WallGrid::new([(v(-50.0, 3.0), v(50.0, 3.0))], 20.0);
        assert!((walls.clearance(v(0.0, 0.0), 30.0) - 3.0).abs() < 1e-4);
        assert_eq!(walls.clearance(v(0.0, -100.0), 30.0), 30.0, "rien à portée");
        let line = [v(-30.0, 0.0), v(30.0, 0.0)];
        assert!((path_clearance(&walls, &line, 4.0, 30.0) - 3.0).abs() < 1e-4);
        // Large dégagement : voie normale. Étroit : sens imposé, centré. Trop étroit : interdit.
        let wide = lane_rule(6.0, 6.0, false, 0);
        assert!(wide.only.is_none() && !wide.banned && wide.offset > 1.0);
        let narrow = lane_rule(2.2, 6.0, false, 3);
        assert_eq!(
            (narrow.offset, narrow.only, narrow.banned),
            (0.0, Some(false), false)
        );
        assert_eq!(lane_rule(2.2, 6.0, false, 4).only, Some(true));
        assert!(lane_rule(1.0, 6.0, false, 0).banned);
        // Sens unique étroit : on le prend, centré.
        let one = lane_rule(2.2, 6.0, true, 0);
        assert!(one.only.is_none() && !one.banned && one.offset <= 1.01);
    }

    #[test]
    fn point_along_walks_the_polyline() {
        let path = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0)];
        let (p, d) = point_along(&path, 4.0).unwrap();
        assert!((p - v(4.0, 0.0)).length() < 1e-5 && (d - v(1.0, 0.0)).length() < 1e-5);
        let (p, d) = point_along(&path, 15.0).unwrap();
        assert!((p - v(10.0, 5.0)).length() < 1e-5 && (d - v(0.0, 1.0)).length() < 1e-5);
        let (p, _) = point_along(&path, 99.0).unwrap();
        assert_eq!(p, v(10.0, 10.0));
        assert!(point_along(&[v(1.0, 1.0)], 3.0).is_none());
    }

    #[test]
    fn remaining_counts_from_the_projection() {
        let path = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0)];
        assert!((remaining(&path, v(0.0, 0.0)) - 20.0).abs() < 1e-4);
        assert!((remaining(&path, v(4.0, 3.0)) - 16.0).abs() < 1e-4);
        assert!((remaining(&path, v(10.0, 10.0))).abs() < 1e-4);
        assert_eq!(remaining(&[], v(0.0, 0.0)), 0.0);
    }
}
