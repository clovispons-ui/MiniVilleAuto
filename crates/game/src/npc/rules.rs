//! Règles pures des piétons (P35) : trottoirs, enchaînement des tronçons, fuite et impact.
//! Aucune dépendance à Bevy ni à la physique : tout est testé ci-dessous.

use std::collections::HashMap;

use bevy::math::Vec2;

use crate::core::SignalPhase;

/// Largeur de la bande entre le bord de chaussée et le piéton (m).
pub const SIDEWALK_GAP: f32 = 1.1;
/// Marge minimale entre un piéton et un mur (m) : en dessous, le trottoir n'existe pas.
pub const WALL_MARGIN: f32 = 0.45;
/// Portée de recherche d'un tronçon qui prolonge celui qui finit (m).
pub const LINK_RADIUS: f32 = 9.0;
/// Taille d'une case de l'index des extrémités (m).
const CELL: f32 = 10.0;
pub const FLEE_DURATION_MIN: f32 = 4.0;
pub const FLEE_DURATION_MAX: f32 = 9.0;
/// Un piéton s'écarte d'un véhicule qui passera à moins de `DANGER_GAP` m de lui (centre de la
/// voiture) dans les `DANGER_SECS` prochaines secondes. Un trottoir est plus loin que cela des
/// voies : la circulation normale ne fait donc peur à personne.
pub const DANGER_SECS: f32 = 1.3;
pub const DANGER_GAP: f32 = 1.55;

/// Durée de fuite d'un piéton, selon un tirage `roll` entre 0 et 1.
pub fn flee_duration(roll: f32) -> f32 {
    FLEE_DURATION_MIN + (FLEE_DURATION_MAX - FLEE_DURATION_MIN) * roll.clamp(0.0, 1.0)
}

/// Un passage piéton à feux : point sur l'axe de la rue, direction et demi-largeur de cette rue,
/// nœud du graphe et groupe de feux des voitures qui arrivent dessus.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crossing {
    pub at: Vec2,
    pub dir: Vec2,
    pub half: f32,
    pub node: u32,
    pub group: u8,
}

/// Portée d'un passage le long de la rue, et place où l'on attend sur le trottoir (m).
const CROSSING_ALONG: f32 = 4.5;
const CROSSING_KERB: f32 = 2.5;

/// Un piéton en `pos` est-il au bord du passage `c`, sur le point de s'engager vers `target` ?
/// Faux dès qu'il a posé le pied sur la chaussée : on ne s'arrête jamais au milieu.
pub fn about_to_cross(c: &Crossing, pos: Vec2, target: Vec2) -> bool {
    let (p, t) = (pos - c.at, target - c.at);
    let (from, to) = (p.dot(c.dir.perp()), t.dot(c.dir.perp()));
    p.dot(c.dir).abs() <= CROSSING_ALONG
        && (c.half - 0.3..=c.half + CROSSING_KERB).contains(&from.abs())
        && (from * to <= 0.0 || to.abs() < c.half - 0.6)
}

/// On traverse quand les voitures ont le rouge, et l'auront encore dans `CROSSING_SECS`.
pub fn must_wait(now: SignalPhase, later: SignalPhase) -> bool {
    now != SignalPhase::Red || later != SignalPhase::Red
}

/// Temps gardé pour finir de traverser (s).
pub const CROSSING_SECS: f32 = 8.0;

/// Décalage du trottoir par rapport à l'axe d'une route de largeur `width`.
pub fn sidewalk_offset(width: f32) -> f32 {
    width / 2.0 + SIDEWALK_GAP
}

/// Les routes où l'on ne marche pas.
pub fn walkable_class(class: &str) -> bool {
    !matches!(class, "motorway" | "motorway_link" | "trunk" | "trunk_link")
}

/// Longueur d'une polyligne (m).
#[cfg(test)]
pub fn length(path: &[Vec2]) -> f32 {
    path.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// Point à `dist` mètres du début de `seg` et chemin à suivre à partir de là, vers la fin
/// (`forward`) ou vers le début. Vide si `seg` n'a pas deux points.
pub fn path_from(seg: &[Vec2], dist: f32, forward: bool) -> Vec<Vec2> {
    let mut acc = 0.0;
    for (i, w) in seg.windows(2).enumerate() {
        let len = w[0].distance(w[1]);
        if acc + len >= dist || i + 2 == seg.len() {
            let t = if len > 1e-6 {
                ((dist - acc) / len).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let pos = w[0].lerp(w[1], t);
            let mut path = vec![pos];
            if forward {
                path.extend(seg[i + 1..].iter().copied());
            } else {
                path.extend(seg[..=i].iter().rev().copied());
            }
            return path;
        }
        acc += len;
    }
    Vec::new()
}

/// Index des extrémités des tronçons : trouve ceux qui commencent ou finissent près d'un point.
/// `(indice du tronçon, true si l'extrémité est le début)`.
#[derive(Default)]
pub struct EndIndex {
    cells: HashMap<(i32, i32), Vec<(usize, bool)>>,
}

fn cell_of(p: Vec2) -> (i32, i32) {
    ((p.x / CELL).floor() as i32, (p.y / CELL).floor() as i32)
}

impl EndIndex {
    pub fn new(segs: &[Vec<Vec2>]) -> Self {
        let mut cells: HashMap<(i32, i32), Vec<(usize, bool)>> = HashMap::new();
        for (i, s) in segs.iter().enumerate() {
            if let (Some(&a), Some(&b)) = (s.first(), s.last()) {
                cells.entry(cell_of(a)).or_default().push((i, true));
                cells.entry(cell_of(b)).or_default().push((i, false));
            }
        }
        Self { cells }
    }

    /// Extrémités à moins de `radius` de `p`, avec leur distance.
    pub fn near(&self, segs: &[Vec<Vec2>], p: Vec2, radius: f32) -> Vec<(usize, bool, f32)> {
        let (cx, cz) = cell_of(p);
        let r = (radius / CELL).ceil() as i32;
        let mut out = Vec::new();
        for x in cx - r..=cx + r {
            for z in cz - r..=cz + r {
                for &(i, start) in self.cells.get(&(x, z)).into_iter().flatten() {
                    let end = if start {
                        segs[i].first()
                    } else {
                        segs[i].last()
                    };
                    if let Some(&e) = end {
                        let d = e.distance(p);
                        if d <= radius {
                            out.push((i, start, d));
                        }
                    }
                }
            }
        }
        out
    }
}

/// Chemin à suivre depuis `from` pour prendre le tronçon `seg` par son extrémité `start`.
pub fn route_onto(from: Vec2, seg: &[Vec2], start: bool) -> Vec<Vec2> {
    let mut path = vec![from];
    if start {
        path.extend(seg.iter().copied());
    } else {
        path.extend(seg.iter().rev().copied());
    }
    path
}

/// Le véhicule en `car`, lancé à `vel` (m/s), va-t-il passer sur le piéton en `ped` ?
/// On calcule le moment où il sera au plus près et la distance à cet instant.
pub fn in_danger(car: Vec2, vel: Vec2, ped: Vec2, min_speed: f32) -> bool {
    let speed = vel.length();
    if speed < min_speed {
        return false;
    }
    let to = ped - car;
    let when = to.dot(vel) / (speed * speed);
    if !(0.0..=DANGER_SECS).contains(&when) {
        return false;
    }
    (to - vel * when).length() < DANGER_GAP
}

/// Direction de fuite : sur le côté de la trajectoire où se trouve le piéton, perpendiculaire à elle.
pub fn flee_dir(car: Vec2, vel: Vec2, ped: Vec2) -> Vec2 {
    let fwd = vel.normalize_or(Vec2::X);
    let side = Vec2::new(-fwd.y, fwd.x);
    let lateral = (ped - car).dot(side);
    // Pile dans l'axe : on choisit un côté fixe plutôt que de rester sur la trajectoire.
    side * if lateral < 0.0 { -1.0 } else { 1.0 }
}

/// Le tireur en `from` qui vise vers `aim` (unitaire) menace-t-il `ped` ?
pub fn aimed_at(from: Vec2, aim: Vec2, ped: Vec2, range: f32, half_angle: f32) -> bool {
    let to = ped - from;
    let d = to.length();
    d > 0.1 && d <= range && (to / d).dot(aim) >= half_angle.cos()
}

/// Sous l'averse, celui qui n'a pas de parapluie presse le pas, puis trottine.
pub fn rain_pace(rain: f32, umbrella: bool) -> f32 {
    if umbrella {
        1.0
    } else {
        1.0 + 0.75 * ((rain - 0.3) / 0.7).clamp(0.0, 1.0)
    }
}

/// Ce qu'un passant a sur lui (€), pour un tirage `u` dans [0, 1[ : souvent peu, parfois beaucoup.
pub fn pocket_money(u: f32) -> u32 {
    (12.0 + 60.0 * u + 170.0 * u.powi(6)) as u32
}

/// Dégâts (PV) d'un piéton heurté à `speed` m/s : 30 PV se perdent vers 6 m/s (22 km/h).
pub fn impact_damage(speed: f32) -> f32 {
    ((speed - 2.0) * 7.5).max(0.0)
}

/// Écart de côté voulu pour éviter `other` quand on avance vers `dir` : 0 si personne ne gêne,
/// sinon le côté opposé à la personne (−1 ou 1 dans le repère de `dir` tourné d'un quart).
pub fn sidestep(pos: Vec2, dir: Vec2, other: Vec2) -> f32 {
    let d = other - pos;
    let ahead = d.dot(dir);
    let lateral = d.dot(dir.perp());
    if !(0.05..1.7).contains(&ahead) || lateral.abs() > 0.6 {
        return 0.0;
    }
    if lateral > 0.0 { -1.0 } else { 1.0 }
}

/// Demi-largeur d'un passant qui frôle un obstacle du décor (m).
pub const BODY_CLEAR: f32 = 0.35;
/// On commence à s'écarter d'un obstacle quand il est à moins de cette distance devant (m).
pub const DODGE_AHEAD: f32 = 1.8;

/// Écart voulu (m, > 0 vers la droite de la ligne de marche) pour passer à côté d'un obstacle
/// fixe de rayon `r` dont le centre est à `lateral` m de la ligne, quand on marche à `side` m de
/// la ligne et qu'on ne peut pas s'en écarter de plus de `room` m. `None` : il ne gêne pas.
/// Le côté le plus proche qui tient dans le trottoir ; si aucun ne tient, celui qui déborde le
/// moins (on frôle l'obstacle au bord du trottoir).
pub fn pass_beside(side: f32, lateral: f32, r: f32, room: f32) -> Option<f32> {
    let clear = r + BODY_CLEAR;
    if (side - lateral).abs() >= clear {
        return None;
    }
    let (left, right) = (lateral - clear, lateral + clear);
    let fits = |x: f32| x.abs() <= room;
    Some(match (fits(left), fits(right)) {
        (true, true) => {
            if (left - side).abs() <= (right - side).abs() {
                left
            } else {
                right
            }
        }
        (true, false) => left,
        (false, true) => right,
        (false, false) => {
            if left.abs() - room <= right.abs() - room {
                -room
            } else {
                room
            }
        }
    })
}

/// La voiture (rectangle de demi-longueur `half_len`, demi-largeur `half_wid` autour de `car`,
/// avant dans la direction `fwd`) touche-t-elle le piéton (rayon `radius`) ?
pub fn struck(car: Vec2, fwd: Vec2, half_len: f32, half_wid: f32, ped: Vec2, radius: f32) -> bool {
    let d = ped - car;
    let along = d.dot(fwd);
    let lateral = d.dot(Vec2::new(-fwd.y, fwd.x));
    along.abs() <= half_len + radius && lateral.abs() <= half_wid + radius
}

/// Vitesse (m/s, plan XZ) donnée à un piéton renversé : dans le sens de la voiture, un peu amortie.
pub fn launch_velocity(car_vel: Vec2) -> Vec2 {
    car_vel * 0.7
}

/// Hauteur du piéton projeté `t` secondes après l'impact (parabole, 0 au sol).
pub fn launch_height(t: f32, up_speed: f32, gravity: f32) -> f32 {
    (up_speed * t - 0.5 * gravity * t * t).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    #[test]
    fn pockets_are_never_empty_and_seldom_full() {
        assert_eq!(pocket_money(0.0), 12);
        assert!(pocket_money(0.5) < 50);
        assert!((200..250).contains(&pocket_money(0.999)));
    }

    #[test]
    fn only_people_in_the_line_of_fire_feel_threatened() {
        let aim = v(1.0, 0.0);
        assert!(aimed_at(v(0.0, 0.0), aim, v(8.0, 0.5), 14.0, 0.2));
        assert!(
            !aimed_at(v(0.0, 0.0), aim, v(8.0, 6.0), 14.0, 0.2),
            "à côté"
        );
        assert!(!aimed_at(v(0.0, 0.0), aim, v(30.0, 0.0), 14.0, 0.2), "loin");
        assert!(
            !aimed_at(v(0.0, 0.0), aim, v(-8.0, 0.0), 14.0, 0.2),
            "derrière"
        );
    }

    #[test]
    fn slow_bumps_do_not_kill() {
        assert_eq!(impact_damage(1.5), 0.0);
        assert!(impact_damage(4.0) < 30.0);
        assert!(impact_damage(7.0) > 30.0);
    }

    #[test]
    fn sidestep_goes_opposite_to_the_other_person() {
        let (pos, dir) = (v(0.0, 0.0), v(1.0, 0.0));
        assert_eq!(sidestep(pos, dir, v(1.0, 0.2)), -1.0);
        assert_eq!(sidestep(pos, dir, v(1.0, -0.2)), 1.0);
        assert_eq!(sidestep(pos, dir, v(-1.0, 0.0)), 0.0, "derrière");
        assert_eq!(sidestep(pos, dir, v(1.0, 1.5)), 0.0, "à côté");
    }

    #[test]
    fn pedestrians_wait_on_the_kerb_never_on_the_road() {
        let c = Crossing {
            at: v(100.0, 0.0),
            dir: v(1.0, 0.0),
            half: 4.0,
            node: 0,
            group: 0,
        };
        let far_side = v(100.0, -5.0);
        assert!(about_to_cross(&c, v(100.0, 4.8), far_side));
        assert!(about_to_cross(&c, v(101.0, 4.8), v(100.0, 0.0)), "îlot");
        for y in [3.0, 0.5, -2.0, -4.8] {
            assert!(!about_to_cross(&c, v(100.0, y), far_side), "engagé à {y}");
        }
        assert!(
            !about_to_cross(&c, v(97.0, 4.8), v(130.0, 4.8)),
            "il longe la rue"
        );
        assert!(!about_to_cross(&c, v(80.0, 4.8), v(80.0, -4.8)), "ailleurs");
        assert!(must_wait(SignalPhase::Green, SignalPhase::Red));
        assert!(must_wait(SignalPhase::Red, SignalPhase::Green), "trop tard");
        assert!(!must_wait(SignalPhase::Red, SignalPhase::Red));
    }

    #[test]
    fn panic_lasts_a_few_seconds() {
        assert_eq!(flee_duration(0.0), FLEE_DURATION_MIN);
        assert_eq!(flee_duration(1.0), FLEE_DURATION_MAX);
        assert_eq!(flee_duration(2.0), FLEE_DURATION_MAX);
    }

    #[test]
    fn index_finds_ends_within_radius_only() {
        let segs = vec![
            vec![v(0.0, 0.0), v(50.0, 0.0)],
            vec![v(52.0, 3.0), v(100.0, 3.0)],
            vec![v(500.0, 500.0), v(520.0, 500.0)],
        ];
        let idx = EndIndex::new(&segs);
        let mut near = idx.near(&segs, v(50.0, 0.0), LINK_RADIUS);
        near.sort_by(|a, b| a.2.total_cmp(&b.2));
        assert_eq!((near[0].0, near[0].1), (0, false), "sa propre fin d'abord");
        assert_eq!(
            (near[1].0, near[1].1),
            (1, true),
            "puis le début du suivant"
        );
        assert_eq!(near.len(), 2, "le lointain est ignoré");
    }

    #[test]
    fn route_onto_starts_at_the_pedestrian_and_respects_the_end() {
        let seg = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0)];
        let fwd = route_onto(v(-1.0, 0.0), &seg, true);
        assert_eq!(fwd.first(), Some(&v(-1.0, 0.0)));
        assert_eq!(fwd.last(), Some(&v(10.0, 10.0)));
        let back = route_onto(v(11.0, 11.0), &seg, false);
        assert_eq!(back[1], v(10.0, 10.0));
        assert_eq!(back.last(), Some(&v(0.0, 0.0)));
        assert!((length(&seg) - 20.0).abs() < 1e-5);
    }

    #[test]
    fn path_from_splits_the_segment_at_the_given_distance() {
        let seg = [v(0.0, 0.0), v(10.0, 0.0), v(10.0, 10.0)];
        let f = path_from(&seg, 15.0, true);
        assert_eq!(f, vec![v(10.0, 5.0), v(10.0, 10.0)]);
        let b = path_from(&seg, 15.0, false);
        assert_eq!(b, vec![v(10.0, 5.0), v(10.0, 0.0), v(0.0, 0.0)]);
        assert!(path_from(&seg[..1], 1.0, true).is_empty());
        // Au-delà de la fin : borné au dernier point.
        assert_eq!(path_from(&seg, 99.0, true)[0], v(10.0, 10.0));
    }

    /// La circulation normale ne fait fuir personne : seul compte un véhicule qui va toucher.
    #[test]
    fn traffic_on_its_lane_scares_nobody_on_the_sidewalk() {
        let car = v(0.0, 0.0);
        // Rue étroite (4 m) : voie au centre, trottoir à `sidewalk_offset`.
        let side = sidewalk_offset(4.0);
        for x in [-5.0, 0.0, 3.0, 8.0, 15.0, 30.0] {
            assert!(!in_danger(car, v(13.0, 0.0), v(x, side), 4.0), "x = {x}");
        }
        // Sur la trajectoire : danger ; trop lent, déjà passé ou encore loin : non.
        assert!(in_danger(car, v(12.0, 0.0), v(10.0, 0.8), 4.0));
        assert!(!in_danger(car, v(3.0, 0.0), v(3.0, 0.0), 4.0));
        assert!(!in_danger(car, v(12.0, 0.0), v(-4.0, 0.0), 4.0));
        assert!(!in_danger(car, v(12.0, 0.0), v(40.0, 0.0), 4.0));
        // La voiture monte sur le trottoir en biais : danger.
        assert!(in_danger(car, v(10.0, 4.0), v(8.0, side), 4.0));
    }

    #[test]
    fn flee_goes_sideways_on_the_pedestrians_side() {
        let car = v(0.0, 0.0);
        let vel = v(10.0, 0.0);
        let left = flee_dir(car, vel, v(8.0, -2.0));
        let right = flee_dir(car, vel, v(8.0, 2.0));
        assert!(left.y < -0.9 && left.x.abs() < 1e-4);
        assert!(right.y > 0.9);
        assert!(
            flee_dir(car, vel, v(8.0, 0.0)).length() > 0.99,
            "jamais nul"
        );
    }

    #[test]
    fn struck_uses_the_car_rectangle() {
        let car = v(10.0, 10.0);
        let fwd = v(1.0, 0.0);
        assert!(struck(car, fwd, 2.2, 0.9, v(12.0, 10.5), 0.3));
        assert!(!struck(car, fwd, 2.2, 0.9, v(12.0, 12.0), 0.3), "à côté");
        assert!(
            !struck(car, fwd, 2.2, 0.9, v(14.0, 10.0), 0.3),
            "devant, trop loin"
        );
    }

    #[test]
    fn launch_arc_rises_then_lands() {
        assert_eq!(launch_height(0.0, 4.0, 12.0), 0.0);
        assert!(launch_height(0.3, 4.0, 12.0) > 0.5);
        assert_eq!(launch_height(1.0, 4.0, 12.0), 0.0, "retombé après 2·4/12 s");
        let l = launch_velocity(v(10.0, 0.0));
        assert!((l.x - 7.0).abs() < 1e-5);
    }

    #[test]
    fn walkers_step_around_poles_and_trunks() {
        // Lampadaire (0,08 m) pile sur la ligne : on passe du côté le plus proche.
        let w = pass_beside(0.1, 0.0, 0.08, 0.9).expect("le poteau gêne");
        assert!((w - 0.43).abs() < 1e-5, "{w}");
        assert!(pass_beside(-0.1, 0.0, 0.08, 0.9).expect("gêne") < 0.0);
        // Déjà assez loin : rien à faire.
        assert_eq!(pass_beside(0.5, 0.0, 0.08, 0.9), None);
        // Tronc collé au bord droit du trottoir : on passe à gauche.
        let w = pass_beside(0.3, 0.6, 0.24, 0.9).expect("le tronc gêne");
        assert!(w < 0.6 - 0.24 - BODY_CLEAR + 1e-5, "{w}");
        // Colonne trop large pour le trottoir : on la frôle au bord le moins mauvais.
        let w = pass_beside(0.0, 0.2, 0.66, 0.6).expect("la colonne gêne");
        assert_eq!(w, -0.6);
    }

    #[test]
    fn sidewalks_skip_motorways() {
        assert!(walkable_class("residential") && walkable_class("service"));
        assert!(!walkable_class("motorway"));
        assert!((sidewalk_offset(6.0) - 4.1).abs() < 1e-5);
    }

    #[test]
    fn rain_makes_people_hurry_unless_they_are_covered() {
        assert_eq!(rain_pace(0.0, false), 1.0);
        assert_eq!(rain_pace(1.0, true), 1.0);
        assert_eq!(rain_pace(1.0, false), 1.75);
        assert!(rain_pace(0.6, false) > 1.0 && rain_pace(0.6, false) < 1.75);
    }
}
