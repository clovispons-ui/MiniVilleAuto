//! Logique pure de l'IA police (sans ECS) : point de visée sur un chemin, volant et accélérateur,
//! choix du lieu d'apparition, faute lors d'un choc. Plan 2D : `Vec2(x, z)`.

use bevy::math::Vec2;
use mapgen::types::RoadGraph;

/// Angle (rad) vers la cible à partir duquel on braque à fond.
const FULL_STEER_ANGLE: f32 = 0.42;
/// Vitesse visée (m/s) dans un virage à 90° ou plus.
const CORNER_SPEED: f32 = 5.5;
/// Accélérateur minimal en virage : à l'arrêt, une voiture ne tourne pas (`yaw_rate`).
const MIN_THROTTLE: f32 = 0.3;
/// Déblocage : sous `STUCK_SPEED` (m/s) en accélérant pendant `STUCK_SECS` (s), marche arrière
/// volant inversé pendant `REVERSE_SECS` (s). Le compteur « bloquée » (téléportation) ne repart
/// de zéro qu'après `FREE_SECS` (s) de conduite normale, sinon l'aller-retour contre un mur
/// le remettrait sans cesse à zéro.
const STUCK_SPEED: f32 = 1.0;
const STUCK_SECS: f32 = 2.5;
pub const REVERSE_SECS: f32 = 1.2;
const FREE_SECS: f32 = 3.0;

/// État du déblocage d'une police (temps en s).
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Stuck {
    /// Temps passé lente en accélérant.
    slow: f32,
    /// Marche arrière restante (> 0 : on recule).
    pub reverse: f32,
    /// Temps depuis le dernier vrai départ : au-delà de 10 s, téléportation.
    pub blocked: f32,
    /// Temps de conduite normale d'affilée.
    free: f32,
}

/// Avance le déblocage de `dt`. `speed` : vitesse vers l'avant (m/s) ; `throttle` : ordre voulu
/// par la poursuite.
pub fn unstick(s: Stuck, dt: f32, speed: f32, throttle: f32) -> Stuck {
    let mut s = Stuck {
        blocked: s.blocked + dt,
        ..s
    };
    if s.reverse > 0.0 {
        s.reverse = (s.reverse - dt).max(0.0);
        s.free = 0.0;
    } else if speed.abs() < STUCK_SPEED && throttle > 0.0 {
        s.slow += dt;
        s.free = 0.0;
        if s.slow >= STUCK_SECS {
            s.slow = 0.0;
            s.reverse = REVERSE_SECS;
        }
    } else {
        s.slow = 0.0;
        s.free += dt;
        if s.free >= FREE_SECS {
            s.blocked = 0.0;
        }
    }
    s
}

/// Points du chemin où téléporter une police bloquée, dans l'ordre : les sommets après le
/// segment le plus proche de `pos` et à plus de `min_dist` (le chemin contient aussi les points
/// des courbes, parfois à 1 m de l'obstacle), sans le dernier (c'est le joueur lui-même).
pub fn teleport_points(path: &[Vec2], pos: Vec2, min_dist: f32) -> &[Vec2] {
    if path.len() < 3 {
        return &[];
    }
    let seg = path
        .windows(2)
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            let d = |w: &[Vec2]| closest_on_segment(w[0], w[1], pos).distance_squared(pos);
            d(a).total_cmp(&d(b))
        })
        .map_or(0, |(i, _)| i);
    let ahead = &path[(seg + 1).min(path.len() - 1)..path.len() - 1];
    let far = ahead
        .iter()
        .position(|q| q.distance(pos) >= min_dist)
        .unwrap_or(ahead.len());
    &ahead[far..]
}

/// Point situé `ahead` mètres plus loin que la projection de `pos` sur la polyligne `path`
/// (borné à son dernier point). `None` si le chemin est vide.
pub fn aim_point(path: &[Vec2], pos: Vec2, ahead: f32) -> Option<Vec2> {
    let (&first, rest) = path.split_first()?;
    if rest.is_empty() {
        return Some(first);
    }
    // Segment le plus proche de `pos`, et la position projetée dessus.
    let (mut seg, mut start) = (0, first);
    let mut best = f32::INFINITY;
    for (i, w) in path.windows(2).enumerate() {
        let q = closest_on_segment(w[0], w[1], pos);
        let d = q.distance_squared(pos);
        if d < best {
            (best, seg, start) = (d, i, q);
        }
    }
    // On avance de `ahead` le long du chemin à partir de là.
    let mut left = ahead;
    let mut from = start;
    for &to in &path[seg + 1..] {
        let len = from.distance(to);
        if len >= left {
            // `len` nul (points doublons du chemin) : 0/0 donnerait NaN et empoisonnerait la voiture.
            let t = if len > 0.0 { left / len } else { 1.0 };
            return Some(from + (to - from) * t);
        }
        left -= len;
        from = to;
    }
    path.last().copied()
}

fn closest_on_segment(a: Vec2, b: Vec2, p: Vec2) -> Vec2 {
    let ab = b - a;
    let len2 = ab.length_squared();
    if len2 < 1e-6 {
        return a;
    }
    a + ab * ((p - a).dot(ab) / len2).clamp(0.0, 1.0)
}

/// Angle signé (rad) de `fwd` vers `dir`, positif quand `dir` est à droite.
/// Repère : X à l'est, Z au sud, vu de dessus ; la droite de `fwd` est `(-fwd.z, fwd.x)`.
pub fn signed_angle(fwd: Vec2, dir: Vec2) -> f32 {
    let right = Vec2::new(-fwd.y, fwd.x);
    dir.dot(right).atan2(dir.dot(fwd))
}

/// Ordres `(steer, throttle)` pour une voiture en `pos`, orientée `fwd`, roulant à `speed` (m/s)
/// avec `max_speed` en ligne droite. Le volant vise `steer_target`. La vitesse est réduite
/// selon l'angle vers `speed_target`, un point plus lointain, pour freiner avant le virage.
pub fn steer_throttle(
    fwd: Vec2,
    pos: Vec2,
    speed: f32,
    max_speed: f32,
    steer_target: Vec2,
    speed_target: Vec2,
) -> (f32, f32) {
    let angle = signed_angle(fwd, steer_target - pos);
    let steer = (angle / FULL_STEER_ANGLE).clamp(-1.0, 1.0);
    let turn = angle.abs().max(signed_angle(fwd, speed_target - pos).abs());
    let sharpness = (turn / std::f32::consts::FRAC_PI_2).min(1.0);
    let wanted = max_speed + (CORNER_SPEED - max_speed) * sharpness;
    let throttle = if speed > wanted + 1.0 {
        -1.0 // freine avant le virage
    } else {
        (1.0 - sharpness).max(MIN_THROTTLE)
    };
    (steer, throttle)
}

/// Indices des nœuds où une police peut apparaître : entre `min_d` et `max_d` de `target`, et
/// dont la direction depuis `target` fait plus de `min_angle` (rad) avec `view` (vue horizontale
/// de la caméra) : derrière le joueur. `min_angle = 0` accepte toutes les directions.
pub fn spawn_candidates(
    nodes: &[Vec2],
    target: Vec2,
    view: Vec2,
    (min_d, max_d): (f32, f32),
    min_angle: f32,
) -> Vec<usize> {
    nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| {
            let to = **n - target;
            (min_d..=max_d).contains(&to.length()) && view.angle_to(to).abs() >= min_angle
        })
        .map(|(i, _)| i)
        .collect()
}

/// Nœuds où envoyer une police fouiller quand le joueur est caché : dans la zone de recherche
/// (`center`, `radius`), à plus de `min_d` du joueur et hors de sa vue, c'est-à-dire derrière la
/// caméra (plus de `min_angle` rad avec `view`) ou au-delà de `unseen_d`.
pub fn search_spawn_candidates(
    nodes: &[Vec2],
    player: Vec2,
    view: Vec2,
    (center, radius): (Vec2, f32),
    min_d: f32,
    min_angle: f32,
    unseen_d: f32,
) -> Vec<usize> {
    nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| {
            let to = **n - player;
            n.distance(center) <= radius
                && to.length() >= min_d
                && (to.length() >= unseen_d || view.angle_to(to).abs() >= min_angle)
        })
        .map(|(i, _)| i)
        .collect()
}

/// Un carrefour à fouiller : un nœud de la zone (`center`, `radius`) à plus de `min_d` de la
/// voiture en `from`, choisi par `pick` (de 0 à 1, tiré au hasard). `None` si la zone est vide.
pub fn search_point(
    nodes: &[[f32; 2]],
    center: Vec2,
    radius: f32,
    from: Vec2,
    min_d: f32,
    pick: f32,
) -> Option<Vec2> {
    let inside: Vec<Vec2> = nodes
        .iter()
        .map(|&p| Vec2::from(p))
        .filter(|p| p.distance(center) <= radius && p.distance(from) > min_d)
        .collect();
    let k =
        ((pick.clamp(0.0, 1.0) * inside.len() as f32) as usize).min(inside.len().checked_sub(1)?);
    Some(inside[k])
}

/// Vrai si le joueur a provoqué le choc : il fonce vers la police (plus de `min_speed` m/s)
/// plus vite qu'elle ne fonce vers lui. Une police qui percute le joueur n'est pas un crime.
pub fn player_at_fault(
    player: Vec2,
    player_vel: Vec2,
    cop: Vec2,
    cop_vel: Vec2,
    min_speed: f32,
) -> bool {
    let d = (cop - player).normalize_or_zero();
    let player_closing = player_vel.dot(d);
    let cop_closing = -cop_vel.dot(d);
    player_closing > min_speed && player_closing > cop_closing
}

/// Direction de départ d'une police posée sur le nœud `node` : la première portion de l'arête
/// voisine qui pointe le plus vers `toward`. `None` si le nœud n'a pas d'arête.
pub fn spawn_heading(graph: &RoadGraph, node: u32, toward: Vec2) -> Option<Vec2> {
    let v = |p: [f32; 2]| Vec2::from(p);
    let here = v(*graph.nodes.get(node as usize)?);
    let goal = (toward - here).normalize_or_zero();
    graph
        .edges
        .iter()
        .filter_map(|e| match e.points.as_slice() {
            [first, second, ..] if e.a == node => Some(v(*second) - v(*first)),
            [.., before, last] if e.b == node => Some(v(*before) - v(*last)),
            _ => None,
        })
        .filter_map(|d| d.try_normalize())
        .max_by(|a, b| a.dot(goal).total_cmp(&b.dot(goal)))
}

#[cfg(test)]
mod tests {
    use mapgen::types::RoadEdge;

    use super::*;

    const EPS: f32 = 1e-4;

    fn close(a: Vec2, b: Vec2) -> bool {
        a.distance(b) < EPS
    }

    /// Avance `unstick` par pas de 0,1 s pendant `secs`.
    fn run_stuck(mut s: Stuck, secs: f32, speed: f32, throttle: f32) -> Stuck {
        for _ in 0..(secs * 10.0).round() as u32 {
            s = unstick(s, 0.1, speed, throttle);
        }
        s
    }

    #[test]
    fn blocked_car_reverses_after_2_5_s_for_1_2_s() {
        let s = run_stuck(Stuck::default(), 2.4, 0.0, 1.0);
        assert_eq!(s.reverse, 0.0);
        let s = run_stuck(s, 0.2, 0.0, 1.0); // 2,6 s (les pas de 0,1 s en f32 font 2,4999 à 2,5)
        assert!(s.reverse > 1.0, "marche arrière lancée");
        let s = run_stuck(s, 1.3, -2.0, 1.0);
        assert_eq!(s.reverse, 0.0, "1,2 s puis on repart");
    }

    #[test]
    fn braking_or_driving_is_not_stuck() {
        assert_eq!(run_stuck(Stuck::default(), 5.0, 0.0, -1.0).reverse, 0.0);
        assert_eq!(run_stuck(Stuck::default(), 5.0, 8.0, 1.0).reverse, 0.0);
    }

    #[test]
    fn back_and_forth_against_a_wall_counts_as_blocked() {
        let mut s = Stuck::default();
        // Bute 2,5 s, recule 1,2 s, roule 1 s puis bute de nouveau : jamais 3 s de route libre.
        for _ in 0..3 {
            s = run_stuck(s, 2.5, 0.0, 1.0);
            s = run_stuck(s, 1.2, -2.0, 1.0);
            s = run_stuck(s, 1.0, 3.0, 1.0);
        }
        assert!(s.blocked > 10.0);
        // 3 s de vraie route : plus bloquée.
        assert_eq!(run_stuck(s, 3.0, 10.0, 1.0).blocked, 0.0);
    }

    #[test]
    fn teleport_points_skip_behind_and_player() {
        let p = |x: f32| Vec2::new(x, 0.0);
        let path = [p(0.0), p(10.0), p(20.0), p(30.0), p(31.0)];
        let tp = |path, pos| teleport_points(path, pos, 0.0);
        assert_eq!(tp(&path, Vec2::new(12.0, 2.0)), &[p(20.0), p(30.0)]);
        assert_eq!(tp(&path, p(30.5)), &[] as &[Vec2]);
        assert_eq!(tp(&path[..2], p(0.0)), &[] as &[Vec2]);
        // Courbe dense : les sommets à moins de 12 m sont sautés.
        let dense = [p(0.0), p(1.0), p(2.0), p(5.0), p(13.0), p(20.0), p(25.0)];
        assert_eq!(teleport_points(&dense, p(0.5), 12.0), &[p(13.0), p(20.0)]);
    }

    #[test]
    fn aim_point_on_paths() {
        assert_eq!(aim_point(&[], Vec2::ZERO, 8.0), None);
        let one = [Vec2::new(3.0, 4.0)];
        assert_eq!(aim_point(&one, Vec2::ZERO, 8.0), Some(one[0]));

        // Chemin en L : 10 m vers l'est puis 10 m vers le sud.
        let l = [Vec2::ZERO, Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0)];
        // Projection au milieu du premier segment (x = 4), puis 8 m : 6 m d'est + 2 m de sud.
        let p = aim_point(&l, Vec2::new(4.0, -3.0), 8.0).expect("chemin non vide");
        assert!(close(p, Vec2::new(10.0, 2.0)), "{p}");
        // Trop près de la fin : borné au dernier point.
        let p = aim_point(&l, Vec2::new(10.0, 7.0), 8.0).expect("chemin non vide");
        assert!(close(p, l[2]), "{p}");
        // Avant le début du chemin : on part du premier point.
        let p = aim_point(&l, Vec2::new(-5.0, 0.0), 3.0).expect("chemin non vide");
        assert!(close(p, Vec2::new(3.0, 0.0)), "{p}");
    }

    #[test]
    fn aim_point_survives_duplicate_points() {
        let path = [
            Vec2::ZERO,
            Vec2::new(10.0, 0.0),
            Vec2::new(10.0, 0.0),
            Vec2::new(20.0, 0.0),
        ];
        for ahead in [0.0, 10.0, 15.0, 99.0] {
            for at in [5.0, 10.0] {
                let p = aim_point(&path, Vec2::new(at, 0.0), ahead).expect("chemin non vide");
                assert!(p.is_finite(), "ahead={ahead}, pos={at} -> {p}");
            }
        }
        let still = [Vec2::ONE, Vec2::ONE];
        assert!(aim_point(&still, Vec2::ONE, 0.0).is_some_and(|p| p.is_finite()));
    }

    #[test]
    fn steering_signs() {
        let fwd = Vec2::new(0.0, -1.0); // vers le nord (-Z)
        let east = Vec2::new(10.0, 0.0);
        let ahead = Vec2::new(0.0, -10.0);
        assert!(signed_angle(fwd, east) > 0.0, "l'est est à droite");
        let (steer, _) = steer_throttle(fwd, Vec2::ZERO, 10.0, 22.0, east, east);
        assert!((steer - 1.0).abs() < EPS, "{steer}");
        let (steer, _) = steer_throttle(fwd, Vec2::ZERO, 10.0, 22.0, -east, -east);
        assert!((steer + 1.0).abs() < EPS, "{steer}");
        let (steer, throttle) = steer_throttle(fwd, Vec2::ZERO, 10.0, 22.0, ahead, ahead);
        assert!(steer.abs() < EPS && (throttle - 1.0).abs() < EPS);
    }

    #[test]
    fn slows_down_for_sharp_turns() {
        let fwd = Vec2::new(0.0, -1.0);
        let ahead = Vec2::new(0.0, -8.0);
        let corner = Vec2::new(20.0, -8.0); // virage à droite plus loin
        // Rapide, virage serré plus loin : frein, même si le volant vise tout droit.
        let (_, throttle) = steer_throttle(fwd, Vec2::ZERO, 20.0, 22.0, ahead, corner);
        assert_eq!(throttle, -1.0);
        // Lent dans le même virage : on ne s'arrête jamais (sinon plus de rotation).
        let east = Vec2::new(10.0, 0.0);
        let (_, throttle) = steer_throttle(fwd, Vec2::ZERO, 3.0, 22.0, east, east);
        assert!((throttle - MIN_THROTTLE).abs() < EPS, "{throttle}");
    }

    #[test]
    fn pursuit_brakes_before_a_tight_turn_at_the_new_grip_limit() {
        let fwd = Vec2::new(0.0, -1.0);
        let corner = Vec2::new(10.0, 0.0);
        let (_, throttle) = steer_throttle(fwd, Vec2::ZERO, 7.0, 22.0, corner, corner);
        assert_eq!(throttle, -1.0);
        let (_, throttle) = steer_throttle(fwd, Vec2::ZERO, 5.5, 22.0, corner, corner);
        assert!((throttle - MIN_THROTTLE).abs() < EPS);
    }

    #[test]
    fn spawn_behind_and_in_range() {
        let nodes = [
            Vec2::new(0.0, 150.0),  // derrière (vue vers -Z), à 150 m : oui
            Vec2::new(0.0, -150.0), // devant : non
            Vec2::new(0.0, 50.0),   // derrière mais trop près : non
            Vec2::new(0.0, 300.0),  // derrière mais trop loin : non
            Vec2::new(150.0, 0.0),  // sur le côté (90°) : non
        ];
        let view = Vec2::new(0.0, -1.0);
        let min_angle = 100f32.to_radians();
        let range = (120.0, 220.0);
        assert_eq!(
            spawn_candidates(&nodes, Vec2::ZERO, view, range, min_angle),
            [0]
        );
        assert_eq!(
            spawn_candidates(&nodes, Vec2::ZERO, view, range, 0.0),
            [0, 1, 4]
        );
    }

    #[test]
    fn reinforcements_go_to_the_search_zone_out_of_sight() {
        let nodes = [
            Vec2::new(0.0, 150.0),  // dans la zone, derrière le joueur : oui
            Vec2::new(0.0, -150.0), // dans la zone, devant lui, à 150 m : non (il la verrait)
            Vec2::new(0.0, 40.0),   // dans la zone mais trop près : non
            Vec2::new(600.0, 0.0),  // hors de la zone : non
            Vec2::new(0.0, -300.0), // dans la zone, devant mais très loin : oui
        ];
        let view = Vec2::new(0.0, -1.0);
        let area = (Vec2::new(0.0, 0.0), 320.0);
        let got = search_spawn_candidates(&nodes, Vec2::ZERO, view, area, 95.0, 1.5, 250.0);
        assert_eq!(got, [0, 4]);
    }

    #[test]
    fn search_points_stay_in_the_zone_and_move_on() {
        let nodes = [[0.0, 0.0], [50.0, 0.0], [90.0, 0.0], [500.0, 0.0]];
        let center = Vec2::ZERO;
        for k in 0..10 {
            let p = search_point(&nodes, center, 100.0, Vec2::ZERO, 10.0, k as f32 / 9.0)
                .expect("zone non vide");
            assert!(p.length() <= 100.0 && p.length() > 10.0, "{p}");
        }
        assert_eq!(
            search_point(&nodes, center, 5.0, Vec2::ZERO, 10.0, 0.5),
            None
        );
        assert_eq!(
            search_point(&[], center, 100.0, Vec2::ZERO, 10.0, 0.5),
            None
        );
    }

    #[test]
    fn fault_goes_to_who_drives_into_whom() {
        let (me, cop) = (Vec2::ZERO, Vec2::new(0.0, -5.0));
        let north = Vec2::new(0.0, -15.0);
        assert!(player_at_fault(me, north, cop, Vec2::ZERO, 2.0), "je fonce");
        assert!(
            !player_at_fault(me, Vec2::ZERO, cop, -north, 2.0),
            "elle fonce"
        );
        assert!(
            !player_at_fault(me, Vec2::ZERO, cop, Vec2::ZERO, 2.0),
            "arrêt"
        );
        assert!(
            !player_at_fault(me, north * 0.2, cop, -north, 2.0),
            "elle plus vite"
        );
    }

    #[test]
    fn heading_follows_the_edge_toward_the_player() {
        let edge = |a, b, points: &[[f32; 2]]| RoadEdge {
            a,
            b,
            points: points.to_vec(),
            length: 0.0,
            name: None,
            oneway: false,
            width: 6.0,
            class: "residential".into(),
        };
        // Nœud 0 au centre ; arête vers l'est (0 → 1) et arête du nord qui arrive (2 → 0).
        let g = RoadGraph {
            nodes: vec![[0.0, 0.0], [20.0, 0.0], [0.0, -20.0]],
            edges: vec![
                edge(0, 1, &[[0.0, 0.0], [10.0, 0.0], [20.0, 0.0]]),
                edge(2, 0, &[[0.0, -20.0], [0.0, -10.0], [0.0, 0.0]]),
            ],
        };
        let h = |toward| spawn_heading(&g, 0, toward).expect("arête");
        assert!(close(h(Vec2::new(50.0, 5.0)), Vec2::X));
        assert!(close(h(Vec2::new(-5.0, -50.0)), Vec2::NEG_Y));
        assert_eq!(spawn_heading(&g, 7, Vec2::ZERO), None);
    }
}
