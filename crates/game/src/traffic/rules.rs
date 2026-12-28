//! Règles de conduite des voitures civiles (P34) : fonctions pures, sans ECS. Plan 2D :
//! `Vec2(x, z)`, X à l'est, Z au sud ; la droite d'une direction `d` est `(-d.y, d.x)`.

use bevy::math::Vec2;
use mapgen::lanes::lanes;
use mapgen::types::{RoadEdge, RoadGraph};

use crate::core::SignalPhase;
use crate::police::ai::signed_angle;

/// Décélération confortable (m/s²) : sert à choisir où freiner devant un feu ou une voiture.
pub const COMFORT_DECEL: f32 = 3.5;
/// Distance de sécurité minimale derrière la voiture de devant, à l'arrêt (m), et temps inter-véhicule (s).
pub const MIN_GAP: f32 = 4.0;
/// Écart (m) entre le centre d'une voiture arrêtée au feu et le milieu de la ligne d'arrêt.
pub const STOP_GAP: f32 = 2.8;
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

/// Un virage sous cet angle (rad) compte comme « tout droit » ; au-delà de `U_TURN`, c'est un
/// demi-tour.
const STRAIGHT: f32 = 0.45;
const U_TURN: f32 = 2.6;

/// Par où sort-on du carrefour ?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    Left,
    Straight,
    Right,
    Back,
}

/// Le virage pour passer du cap `incoming` au cap `outgoing`.
pub fn turn_of(incoming: Vec2, outgoing: Vec2) -> Turn {
    let angle = signed_angle(incoming, outgoing);
    if angle.abs() < STRAIGHT {
        Turn::Straight
    } else if angle.abs() > U_TURN {
        Turn::Back
    } else if angle > 0.0 {
        Turn::Right
    } else {
        Turn::Left
    }
}

impl Turn {
    /// La voie à prendre avant ce virage, parmi `lanes` (0 : la plus à gauche) : à droite pour
    /// tourner à droite, à gauche pour tourner à gauche. `None` : n'importe laquelle.
    pub fn lane(self, lanes: usize) -> Option<usize> {
        match self {
            Turn::Right => Some(lanes.saturating_sub(1)),
            Turn::Left | Turn::Back => Some(0),
            Turn::Straight => None,
        }
    }

    /// Peut-on faire ce virage depuis la voie `lane` sans couper la route à la voisine ?
    pub fn allowed_from(self, lane: usize, lanes: usize) -> bool {
        self.lane(lanes).is_none_or(|l| l == lane)
    }
}

/// Voie d'arrivée dans une rue dont l'axe commence en `start` avec le cap `dir` : la voie de
/// droite après un virage à droite, de gauche après un virage à gauche ; tout droit, celle qui
/// prolonge le mieux la position `from`.
pub fn entry_lane(turn: Turn, from: Vec2, start: Vec2, dir: Vec2, offsets: &[f32]) -> usize {
    if let Some(lane) = turn.lane(offsets.len()) {
        return lane;
    }
    let right = Vec2::new(-dir.y, dir.x);
    let side = (from - start).dot(right);
    offsets
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 - side).abs().total_cmp(&(b.1 - side).abs()))
        .map_or(0, |(i, _)| i)
}

/// Une trajectoire à travers un carrefour, et ce qu'il en reste (m) au début du virage et une fois
/// dans la rue suivante.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Route {
    pub path: Vec<Vec2>,
    pub curve: f32,
    pub after: f32,
}

/// La trajectoire à travers un carrefour, d'une voie à l'autre. Les deux voies sont décalées de l'axe : la courbe se cale là où leurs lignes
/// se croisent, plus tôt pour un virage à droite que pour un virage à gauche.
pub fn junction_path(incoming: &[Vec2], outgoing: &[Vec2], radius: f32) -> Route {
    let length = |p: &[Vec2]| p.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>();
    let (Some((&end, &start)), true) = (
        incoming.last().zip(outgoing.first()),
        incoming.len() >= 2 && outgoing.len() >= 2,
    ) else {
        let after = length(outgoing);
        return Route {
            path: incoming.iter().chain(outgoing).copied().collect(),
            curve: after,
            after,
        };
    };
    let in_dir = last_heading(incoming);
    let out_dir = first_heading(outgoing);
    let angle = signed_angle(in_dir, out_dir).abs();
    // Reculs (m) le long des deux voies : positifs, on coupe le bout ; négatifs, on prolonge.
    let (cut_in, cut_out) = if (STRAIGHT..U_TURN).contains(&angle) {
        // `end + in_dir * s` = `start - out_dir * u` : le croisement des deux lignes.
        let cross = in_dir.perp_dot(out_dir);
        let gap = start - end;
        let s = gap.perp_dot(out_dir) / cross;
        let u = -(gap.perp_dot(in_dir) / cross);
        // Un angle fermé se prend plus serré, un angle ouvert plus large.
        let back = radius * (angle / 2.0).tan().clamp(0.45, 1.3);
        (back - s, back - u)
    } else {
        // Tout droit : on rejoint l'autre voie en biais, d'autant plus long que l'écart est grand.
        let side = (start - end).dot(in_dir.perp()).abs();
        let back = radius.max(side * 1.8);
        (back, back)
    };
    // Chaque virage prend au plus la moitié d'un tronçon : l'autre moitié est au virage suivant.
    let head = cut_end(incoming, in_dir, cut_in.min(length(incoming) * 0.5));
    let mut flipped: Vec<Vec2> = outgoing.to_vec();
    flipped.reverse();
    let mut tail = cut_end(&flipped, -out_dir, cut_out.min(length(outgoing) * 0.5));
    tail.reverse();
    let (Some(&p0), Some(&p3)) = (head.last(), tail.first()) else {
        let after = length(outgoing);
        return Route {
            path: outgoing.to_vec(),
            curve: after,
            after,
        };
    };
    // Les caps là où la courbe quitte la première voie et rejoint la seconde.
    let handle = p0.distance(p3) * 0.39;
    let t0 = head
        .iter()
        .rev()
        .nth(1)
        .map_or(in_dir, |a| (p0 - *a).normalize_or(in_dir));
    let t3 = tail
        .get(1)
        .map_or(out_dir, |b| (*b - p3).normalize_or(out_dir));
    let (p1, p2) = (p0 + t0 * handle, p3 - t3 * handle);
    let before = head.len() - 1;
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
    // Une voie prolongée vers le carrefour ne compte pas : on n'est dans la rue qu'à son début.
    let after = length(&tail).min(length(outgoing));
    path.extend(tail.into_iter().skip(1));
    Route {
        curve: length(&path[before..]),
        path,
        after,
    }
}

/// Longueur (m) sur laquelle on lit le cap d'une rue à un carrefour : les derniers mètres d'un tracé
/// OSM partent souvent de travers.
const HEADING_SPAN: f32 = 9.0;

/// Le cap d'une rue à son départ, et à son arrivée.
pub fn first_heading(path: &[Vec2]) -> Vec2 {
    let Some(&start) = path.first() else {
        return Vec2::NEG_Y;
    };
    point_along(path, HEADING_SPAN).map_or(Vec2::NEG_Y, |(p, d)| (p - start).normalize_or(d))
}

pub fn last_heading(path: &[Vec2]) -> Vec2 {
    let mut left = HEADING_SPAN;
    let Some(&end) = path.last() else {
        return Vec2::NEG_Y;
    };
    let mut from = end;
    for w in path.windows(2).rev() {
        let len = w[0].distance(w[1]);
        if len >= left {
            from = w[1].lerp(w[0], left / len);
            break;
        }
        left -= len;
        from = w[0];
    }
    (end - from).normalize_or(Vec2::NEG_Y)
}

/// Raccourcit la fin de `path` de `cut` mètres, ou la prolonge vers `dir` si `cut` est négatif.
fn cut_end(path: &[Vec2], dir: Vec2, cut: f32) -> Vec<Vec2> {
    if cut >= 0.0 {
        return trim_end(path, cut);
    }
    let mut out = path.to_vec();
    if let Some(&end) = path.last() {
        out.push(end - dir * cut);
    }
    out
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

/// Comment une route est empruntée : milieu de ses voies (de gauche à droite), sens imposé sur une
/// route à double sens trop étroite pour croiser (`Some(true)` : de `a` vers `b`), ou interdite.
#[derive(Debug, Clone, PartialEq)]
pub struct LaneRule {
    pub offsets: Vec<f32>,
    pub only: Option<bool>,
    pub banned: bool,
}

/// Une voiture fait ~1,8 m de large : il lui faut au moins 1,4 m de marge entre l'axe et les murs
/// pour passer, et 2,9 m pour croiser une autre voiture sur une route à double sens.
pub const MIN_CLEAR: f32 = 1.4;
pub const TWO_WAY_CLEAR: f32 = 2.9;

/// Règle de circulation d'une route de largeur `width`, dont l'axe est à `clear` mètres des murs
/// au plus près. `parked` : des voitures y sont garées. `index` départage le sens d'une route
/// étroite à double sens.
pub fn lane_rule(clear: f32, width: f32, oneway: bool, parked: bool, index: usize) -> LaneRule {
    let single = |only, banned| LaneRule {
        offsets: vec![0.0],
        only,
        banned,
    };
    if clear < MIN_CLEAR {
        return single(None, true);
    }
    if !oneway && clear < TWO_WAY_CLEAR {
        return single(Some(index.is_multiple_of(2)), false);
    }
    // Les voies trop près d'un mur sont condamnées.
    let reach = clear - MIN_CLEAR + 0.2;
    let mut offsets = lanes(width, oneway, parked).offsets;
    let first = offsets[0];
    offsets.retain(|o| o.abs() <= reach);
    if offsets.is_empty() {
        offsets.push(first.clamp(-reach, reach));
    }
    LaneRule {
        offsets,
        only: None,
        banned: false,
    }
}

// --- Les autres véhicules ------------------------------------------------------------------

/// Pas (m) des points relevés le long d'une trajectoire, et leur nombre : ~28 m devant soi.
pub const TRACK_STEP: f32 = 2.0;
pub const TRACK_POINTS: usize = 14;
/// Deux voitures se gênent si leurs axes passent à moins de cette distance (m).
const TRACK_SIDE: f32 = 2.05;
/// Demi-longueur d'une voiture (m), et de la ligne qui la représente au milieu de sa caisse.
const HALF_LEN: f32 = 2.4;
const SPINE: f32 = 1.5;
/// Trajectoires qui se rejoignent : cosinus de l'angle au-dessus duquel on se suit.
const SAME_WAY: f32 = 0.6;

/// Les points par où une voiture va passer, un tous les `TRACK_STEP` m à partir de `pos`, avec
/// leur cap. Vide si la trajectoire l'est.
pub fn track(path: &[Vec2], pos: Vec2) -> Vec<(Vec2, Vec2)> {
    let total: f32 = path.windows(2).map(|w| w[0].distance(w[1])).sum();
    let start = total - remaining(path, pos);
    let mut out = Vec::with_capacity(TRACK_POINTS);
    // Un seul parcours de la polyligne : les abscisses demandées sont croissantes.
    let (mut seg, mut before) = (0, 0.0);
    for k in 0..TRACK_POINTS {
        let s = start + k as f32 * TRACK_STEP;
        while seg + 2 < path.len() && before + path[seg].distance(path[seg + 1]) < s {
            before += path[seg].distance(path[seg + 1]);
            seg += 1;
        }
        let Some((a, b)) = path.get(seg).zip(path.get(seg + 1)) else {
            break;
        };
        let len = a.distance(*b);
        if s > before + len + 0.01 && k > 0 {
            break;
        }
        let dir = (*b - *a).normalize_or(Vec2::NEG_Y);
        out.push((*a + dir * (s - before).clamp(0.0, len), dir));
    }
    out
}

/// Accélération de côté qu'un conducteur ordinaire accepte (m/s²), et freinage avant un virage.
const SIDE_ACCEL: f32 = 4.0;
const CURVE_DECEL: f32 = 3.0;

/// Vitesse permise par les courbes de la trajectoire : on ralentit avant le virage, pas dedans.
pub fn curve_speed(track: &[(Vec2, Vec2)]) -> f32 {
    track
        .windows(3)
        .enumerate()
        .map(|(k, w)| {
            let bend = signed_angle(w[0].1, w[2].1).abs() / (2.0 * TRACK_STEP);
            let v2 = SIDE_ACCEL / bend.max(1e-3);
            (v2 + 2.0 * CURVE_DECEL * k as f32 * TRACK_STEP).sqrt()
        })
        .fold(f32::MAX, f32::min)
}

/// Distance libre (m) entre notre pare-chocs et un véhicule en `pos` (cap `fwd`) posé sur notre
/// trajectoire. `None` s'il n'y est pas.
pub fn gap_on_track(track: &[(Vec2, Vec2)], pos: Vec2, fwd: Vec2) -> Option<f32> {
    let (tail, nose) = (pos - fwd * SPINE, pos + fwd * SPINE);
    track
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, (p, _))| closest(tail, nose, *p).distance(*p) < TRACK_SIDE)
        .map(|(k, (p, d))| {
            // Son point le plus proche de nous, mesuré le long de la trajectoire.
            let back = [tail, nose]
                .iter()
                .map(|q| (*q - *p).dot(*d))
                .fold(f32::MAX, f32::min);
            (k as f32 * TRACK_STEP + back - (HALF_LEN - SPINE) - HALF_LEN).max(0.0)
        })
}

/// Où deux trajectoires se rencontrent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Meeting {
    /// Distance (m) à parcourir jusque-là, pour nous et pour l'autre.
    pub mine: f32,
    pub theirs: f32,
    /// Ensuite, on roule dans la même direction (deux files qui n'en font plus qu'une).
    pub merging: bool,
}

/// Première rencontre de deux trajectoires, `None` si elles ne se gênent pas. Deux voitures déjà
/// l'une derrière l'autre n'ont pas de rencontre : c'est `gap_on_track` qui s'en charge.
pub fn meeting(mine: &[(Vec2, Vec2)], theirs: &[(Vec2, Vec2)]) -> Option<Meeting> {
    let (first, _) = mine.first()?;
    // Trop loin pour se rencontrer : on évite la double boucle.
    let reach = TRACK_STEP * TRACK_POINTS as f32 * 2.0 + TRACK_SIDE;
    if theirs.first()?.0.distance_squared(*first) > reach * reach {
        return None;
    }
    // Le premier point de chaque trajectoire que l'autre approche : les deux conducteurs font le
    // même calcul et tombent donc d'accord.
    let hits = |a: &[(Vec2, Vec2)], b: &[(Vec2, Vec2)]| {
        a.iter().position(|(p, _)| {
            b.iter()
                .any(|(q, _)| p.distance_squared(*q) < TRACK_SIDE * TRACK_SIDE)
        })
    };
    let (i, j) = (hits(mine, theirs)?, hits(theirs, mine)?);
    Some(Meeting {
        mine: i as f32 * TRACK_STEP,
        theirs: j as f32 * TRACK_STEP,
        merging: mine[i].1.dot(theirs[j].1) > SAME_WAY,
    })
}

/// Place (m) à laisser avant le point de rencontre : la demi-longueur et une marge.
const YIELD_GAP: f32 = 5.5;
/// Au-delà de cette avance (s), l'autre sera déjà passé.
const CLEARED: f32 = 5.0;

/// Vitesse permise par une rencontre à venir (`None` : on a la priorité). `mine` et `theirs` :
/// vitesse (m/s) et retard de priorité (s) de chacun ; à égalité, `first` départage. Celui qui
/// arrive le premier passe ; l'autre s'arrête avant, ou se cale derrière si les files se
/// rejoignent.
pub fn yield_speed(m: &Meeting, mine: (f32, f32), theirs: (f32, f32), first: bool) -> Option<f32> {
    // À l'arrêt, on compte comme si on repartait doucement.
    let eta = |dist: f32, (speed, late): (f32, f32)| dist / speed.max(2.0) + late;
    let (me, other) = (eta(m.mine, mine), eta(m.theirs, theirs));
    let engaged = m.theirs < HALF_LEN && m.mine > HALF_LEN;
    let wins = if (me - other).abs() < 0.15 {
        first
    } else {
        me < other
    };
    if (wins && !engaged) || (me - other > CLEARED && !engaged) {
        return None;
    }
    Some(if m.merging {
        follow_speed((m.mine - m.theirs - 2.0 * HALF_LEN + 1.0).max(0.0))
    } else {
        stop_speed(m.mine - YIELD_GAP)
    })
}

// --- Changer de voie ------------------------------------------------------------------------

/// Une autre voiture, vue par un conducteur.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Neighbour {
    pub pos: Vec2,
    pub vel: Vec2,
}

/// Écart latéral (m) sous lequel une voiture occupe la voie, et longueur d'une voiture (m).
const SAME_LANE: f32 = 1.5;
const CAR_LEN: f32 = 4.8;
/// Une voie est « meilleure » si elle offre au moins autant de mètres de plus.
pub const LANE_GAIN: f32 = 9.0;

/// Place libre (m) devant une voiture en `pos` (cap `fwd`) dans la voie décalée de `side` mètres
/// vers la droite, cherchée jusqu'à `range`.
pub fn room_ahead(pos: Vec2, fwd: Vec2, side: f32, others: &[Neighbour], range: f32) -> f32 {
    let right = Vec2::new(-fwd.y, fwd.x);
    others
        .iter()
        .map(|o| o.pos - pos)
        .filter(|d| (d.dot(right) - side).abs() < SAME_LANE)
        .map(|d| d.dot(fwd))
        .filter(|along| *along > 0.5)
        .map(|along| (along - CAR_LEN).max(0.0))
        .fold(range, f32::min)
}

/// Peut-on se rabattre de `side` mètres vers la droite sans gêner personne ? Il faut la place de
/// la voiture, et que celle qui arrive derrière dans cette voie ait le temps de freiner.
pub fn lane_free(pos: Vec2, vel: Vec2, fwd: Vec2, side: f32, others: &[Neighbour]) -> bool {
    let right = Vec2::new(-fwd.y, fwd.x);
    let mine = vel.dot(fwd);
    others.iter().all(|o| {
        let d = o.pos - pos;
        let (along, across) = (d.dot(fwd), d.dot(right));
        // Entre les deux voies aussi : on balaie cet espace en se déplaçant.
        let (lo, hi) = (side.min(0.0) - SAME_LANE, side.max(0.0) + SAME_LANE);
        let beside = along.abs() < CAR_LEN + 0.6 && across > lo && across < hi;
        let there = (across - side).abs() < SAME_LANE;
        let theirs = o.vel.dot(fwd);
        let behind =
            there && along <= 0.0 && -along < CAR_LEN + 2.0 + (theirs - mine).max(0.0) * 2.0;
        let ahead = there && along > 0.0 && along < CAR_LEN + 1.5 + (mine - theirs).max(0.0) * 1.5;
        !(beside && across.abs() > SAME_LANE * 0.6) && !behind && !ahead
    })
}

/// La voie à viser depuis la voie `lane` d'une rue dont les voies sont en `offsets`. `needed` :
/// voie imposée par le prochain virage ; `rooms` : place libre devant, voie par voie. On ne
/// change que d'une voie à la fois, et seulement si ça vaut le coup.
pub fn better_lane(lane: usize, needed: Option<usize>, rooms: &[f32]) -> Option<usize> {
    if let Some(want) = needed {
        return match want.cmp(&lane) {
            std::cmp::Ordering::Less => Some(lane - 1),
            std::cmp::Ordering::Greater => Some(lane + 1),
            std::cmp::Ordering::Equal => None,
        };
    }
    let here = *rooms.get(lane)?;
    let left = lane.checked_sub(1);
    let right = (lane + 1 < rooms.len()).then_some(lane + 1);
    [right, left]
        .into_iter()
        .flatten()
        .filter(|&l| rooms[l] > here + LANE_GAIN)
        .max_by(|a, b| rooms[*a].total_cmp(&rooms[*b]))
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

    /// Cap le plus brusque entre deux segments d'une trajectoire (rad).
    fn sharpest(path: &[Vec2]) -> f32 {
        path.windows(3)
            .filter(|w| w[0].distance(w[1]) > 1e-3 && w[1].distance(w[2]) > 1e-3)
            .map(|w| signed_angle(w[1] - w[0], w[2] - w[1]).abs())
            .fold(0.0, f32::max)
    }

    /// Virages à droite, à gauche et tout droit, d'une voie à l'autre de grandes avenues : la
    /// trajectoire arrondit le coin, sans crochet, et finit dans la voie visée.
    #[test]
    fn junction_paths_join_offset_lanes_without_a_kink() {
        let west = [v(-60.0, 0.0), v(0.0, 0.0)];
        for (out, turn) in [
            ([v(0.0, 0.0), v(0.0, 60.0)], Turn::Right),
            ([v(0.0, 0.0), v(0.0, -60.0)], Turn::Left),
            ([v(0.0, 0.0), v(60.0, 4.0)], Turn::Straight),
        ] {
            assert_eq!(turn_of(Vec2::X, out[1] - out[0]), turn);
            for from in [1.5, 5.2, 12.0] {
                for to in [1.5, 5.2, 12.0] {
                    let incoming = offset_polyline(&west, from);
                    let outgoing = offset_polyline(&out, to);
                    let Route { path, curve, after } = junction_path(&incoming, &outgoing, 5.5);
                    let ctx = format!("{turn:?} de {from} vers {to} : {path:?}");
                    assert_eq!(path.first(), incoming.first(), "{ctx}");
                    assert_eq!(path.last(), outgoing.last(), "{ctx}");
                    assert!(sharpest(&path) < 0.5, "{ctx}");
                    assert!(after > 15.0 && after < 80.0, "{after} : {ctx}");
                    assert!(
                        curve > after + 2.0 && curve < length(&path),
                        "{curve} : {ctx}"
                    );
                    let (p, _) = point_along(&path, length(&path) - after).unwrap();
                    let (a, b) = (outgoing[0], outgoing[1]);
                    let far = a - (b - a);
                    assert!(closest(far, b, p).distance(p) < 0.01, "{ctx}");
                }
            }
        }
        assert_eq!(turn_radius(14.0, 12.0), 8.5);
        assert_eq!(turn_radius(12.0, 10.0), 5.5);
    }

    fn length(p: &[Vec2]) -> f32 {
        p.windows(2).map(|w| w[0].distance(w[1])).sum()
    }

    #[test]
    fn a_track_samples_the_road_ahead() {
        let path = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 100.0)];
        let t = track(&path, v(4.0, 0.5));
        assert_eq!(t.len(), TRACK_POINTS);
        assert!(t[0].0.distance(v(4.0, 0.0)) < 1e-3);
        assert!(t[3].0.distance(v(10.0, 0.0)) < 1e-3);
        assert!(t[5].0.distance(v(10.0, 4.0)) < 1e-3 && t[5].1.distance(Vec2::Y) < 1e-3);
        // Au bout de la route, on s'arrête de compter.
        assert!(track(&path, v(10.0, 95.0)).len() <= 4);
        assert!(track(&[], v(0.0, 0.0)).is_empty());
    }

    #[test]
    fn drivers_brake_before_a_bend() {
        let ahead = |bend_at: f32| {
            let mut path = vec![v(0.0, 0.0), v(bend_at, 0.0)];
            for i in 1..=8 {
                let a = i as f32 / 8.0 * std::f32::consts::FRAC_PI_2;
                path.push(v(bend_at + 6.0 * a.sin(), 6.0 - 6.0 * a.cos()));
            }
            path.push(v(bend_at + 6.0, 80.0));
            curve_speed(&track(&path, v(0.0, 0.0)))
        };
        let (here, soon) = (ahead(1.0), ahead(20.0));
        assert!((4.0..6.0).contains(&here), "{here}");
        assert!(soon > here + 3.0, "{soon}");
        let straight = track(&[v(0.0, 0.0), v(90.0, 0.0)], v(0.0, 0.0));
        assert!(curve_speed(&straight) > 30.0);
    }

    #[test]
    fn only_a_car_on_our_way_is_in_the_way() {
        // On tourne à droite (sud) au bout de 10 m.
        let path = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 100.0)];
        let t = track(&path, v(0.0, 0.0));
        let gap = |x: f32, z: f32, fwd: Vec2| gap_on_track(&t, v(x, z), fwd);
        // Devant, 8 m plus loin : 8 - 4,8 m de tôle.
        let g = gap(8.0, 0.0, Vec2::X).expect("devant");
        assert!((g - 3.2).abs() < 0.6, "{g}");
        // Tout droit après le virage : pas sur notre chemin, contrairement à celle qui a tourné.
        assert_eq!(gap(18.0, 0.0, Vec2::X), None);
        let g = gap(10.0, 10.0, Vec2::Y).expect("après le virage");
        assert!((g - 15.2).abs() < 1.5, "{g}");
        // La voie d'à côté et celle d'en face ne gênent pas.
        assert_eq!(gap(6.0, -3.0, Vec2::NEG_X), None);
    }

    #[test]
    fn one_of_two_cars_always_gives_way() {
        let east = [v(-20.0, 0.0), v(60.0, 0.0)];
        let south = [v(0.0, -20.0), v(0.0, 60.0)];
        let (a, b) = (track(&east, v(-14.0, 0.0)), track(&south, v(0.0, -10.0)));
        let (ab, ba) = (meeting(&a, &b).unwrap(), meeting(&b, &a).unwrap());
        assert!(!ab.merging && ab.mine > ab.theirs);
        let car = (8.0, 0.0);
        assert!(
            yield_speed(&ab, car, car, true).is_some(),
            "la plus loin cède"
        );
        assert_eq!(yield_speed(&ba, car, car, false), None);
        // À égalité, un seul des deux passe.
        let (a, b) = (track(&east, v(-10.0, 0.0)), track(&south, v(0.0, -10.0)));
        let (ab, ba) = (meeting(&a, &b).unwrap(), meeting(&b, &a).unwrap());
        let stops = [
            yield_speed(&ab, car, car, true),
            yield_speed(&ba, car, car, false),
        ];
        assert_eq!(stops.iter().flatten().count(), 1, "{stops:?}");
        // Deux files parallèles ne se gênent pas ; deux files qui se rejoignent, si.
        let lane = |z: f32| track(&[v(0.0, z), v(80.0, z)], v(0.0, z));
        assert_eq!(meeting(&lane(0.0), &lane(3.0)), None);
        let joins = track(
            &[v(0.0, 3.0), v(10.0, 3.0), v(20.0, 0.0), v(80.0, 0.0)],
            v(0.0, 3.0),
        );
        assert!(meeting(&lane(0.0), &joins).unwrap().merging);
    }

    #[test]
    fn turns_are_made_from_the_outer_lanes() {
        assert_eq!(Turn::Right.lane(3), Some(2));
        assert_eq!(Turn::Left.lane(3), Some(0));
        assert_eq!(Turn::Straight.lane(3), None);
        assert!(Turn::Straight.allowed_from(1, 3));
        assert!(!Turn::Right.allowed_from(1, 3) && Turn::Right.allowed_from(0, 1));
        // Tout droit : on garde sa voie, même si la rue suivante en a plus ou moins.
        let at = |z: f32, offs: &[f32]| {
            entry_lane(Turn::Straight, v(-1.0, z), v(0.0, 0.0), Vec2::X, offs)
        };
        assert_eq!(at(1.5, &[1.5, 4.5]), 0);
        assert_eq!(at(4.5, &[1.5, 4.5]), 1);
        assert_eq!(at(8.0, &[1.5, 4.5]), 1);
        assert_eq!(
            entry_lane(Turn::Right, v(0.0, 0.0), v(0.0, 0.0), Vec2::Y, &[1.5, 4.5]),
            1
        );
    }

    #[test]
    fn a_driver_changes_lane_when_it_helps_and_when_it_is_safe() {
        // Cap à l'est : la voie de droite est à +3 m en z.
        let car = |x: f32, z: f32, speed: f32| Neighbour {
            pos: v(x, z),
            vel: v(speed, 0.0),
        };
        let me = (Vec2::ZERO, v(10.0, 0.0), Vec2::X);
        let free = |others: &[Neighbour]| lane_free(me.0, me.1, me.2, 3.0, others);
        assert!(free(&[]));
        assert!(free(&[car(12.0, 0.0, 2.0)]), "bloquée devant, pas à côté");
        assert!(!free(&[car(1.0, 3.0, 10.0)]), "à côté");
        assert!(!free(&[car(-9.0, 3.0, 14.0)]), "arrive vite derrière");
        assert!(free(&[car(-9.0, 3.0, 8.0)]), "derrière, plus lente");
        assert!(free(&[car(1.0, -3.0, 10.0)]), "de l'autre côté");
        let room = |side, others: &[Neighbour]| room_ahead(me.0, me.2, side, others, 50.0);
        assert_eq!(room(3.0, &[car(20.0, 3.0, 0.0)]), 20.0 - CAR_LEN);
        assert_eq!(room(0.0, &[car(20.0, 3.0, 0.0)]), 50.0);
        // Au feu : la file vide attire, l'autre non.
        assert_eq!(better_lane(0, None, &[4.0, 50.0]), Some(1));
        assert_eq!(better_lane(0, None, &[4.0, 8.0]), None);
        assert_eq!(
            better_lane(0, Some(2), &[50.0; 3]),
            Some(1),
            "vers sa sortie"
        );
        assert_eq!(better_lane(2, Some(2), &[1.0, 50.0, 1.0]), None);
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
        let wide = lane_rule(6.0, 6.0, false, false, 0);
        assert!(wide.only.is_none() && !wide.banned && wide.offsets[0] > 1.0);
        let narrow = lane_rule(2.2, 6.0, false, false, 3);
        assert_eq!(
            (&narrow.offsets[..], narrow.only, narrow.banned),
            (&[0.0][..], Some(false), false)
        );
        assert_eq!(lane_rule(2.2, 6.0, false, false, 4).only, Some(true));
        assert!(lane_rule(1.0, 6.0, false, false, 0).banned);
        // Sens unique étroit entre deux murs : une seule voie, presque centrée.
        let one = lane_rule(2.2, 6.0, true, false, 0);
        assert!(one.only.is_none() && !one.banned && one.offsets.len() == 1);
        assert!(one.offsets[0].abs() <= 1.01);
        // La place pour deux voies : on les ouvre, sauf si des voitures sont garées à droite.
        assert_eq!(lane_rule(8.0, 6.0, true, false, 0).offsets.len(), 2);
        let parked = lane_rule(8.0, 6.0, true, true, 0);
        assert!(parked.offsets.len() == 1 && parked.offsets[0] < -0.5);
        assert_eq!(lane_rule(20.0, 16.0, false, false, 0).offsets.len(), 2);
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
