//! Règles des bateaux, sans Bevy : la coque de chaque modèle, sa marche sur l'eau (erre,
//! gouvernail, dérive) et l'eau où il peut aller (rivière, quais, piles et voûtes des ponts).
//!
//! Repère du bateau : nez vers −Z, cap `yaw` autour de Y (0 = vers −Z, positif = vers la gauche
//! vu de dessus). Barre positive = virage à droite, comme le volant d'une voiture.

use bevy::math::{Vec2, Vec3};
use mapgen::city::BoatKind;
use mapgen::district::inside;
use mapgen::types::Area;

use crate::map::BridgePlan;

/// Marge entre la coque et le quai (m) : on accoste sans entrer dans le mur.
const QUAY_MARGIN: f32 = 0.3;
/// Garde au-dessus de la coque sous une voûte (m).
const HEADROOM: f32 = 0.2;
/// Erre perdue sans moteur, même à l'arrêt (m/s²) : le bateau finit par s'arrêter.
const COAST: f32 = 0.15;
/// Rebond contre un quai : part de la vitesse renvoyée.
const BOUNCE: f32 = 0.25;
/// Le long d'un quai, la coque tourne pour s'aligner sur le mur (rad/s par radian d'écart).
const ALIGN: f32 = 1.5;
/// Sous cette vitesse d'impact (m/s), un choc n'abîme rien.
pub const IMPACT_SAFE: f32 = 4.0;

/// Ce qui distingue deux modèles : taille, moteur, gouvernail, place du pilote, caméra.
#[derive(Debug, Clone, Copy)]
pub struct Hull {
    /// Demi-largeur et demi-longueur (m).
    pub half: Vec2,
    /// Hauteur au-dessus de l'eau (m) : il faut ce tirant d'air sous un pont.
    pub air_draft: f32,
    pub max_speed: f32,
    pub reverse: f32,
    /// Accélération, freinage (m/s²) et frottement de l'eau (part de la vitesse par seconde).
    pub accel: f32,
    pub brake: f32,
    pub drag: f32,
    /// Lacet maximal (rad/s), part qui reste à l'arrêt (propulseur d'étrave), vitesse de réponse.
    pub turn: f32,
    pub turn_low: f32,
    pub helm: f32,
    /// Dérive en virage et amortissement de la dérive (1/s).
    pub slide: f32,
    pub grip: f32,
    /// Assiette : nez levé à pleine vitesse (rad), gîte en virage, houle (m).
    pub planing: f32,
    pub bank: f32,
    pub bob: f32,
    /// Hanche du pilote et hauteur du toit au-dessus de lui, toutes deux dans le repère du bateau
    /// (ligne de flottaison à y = 0) : le pilote est réduit s'il n'y tient pas.
    pub seat: Vec3,
    pub roof: f32,
    /// Caméra : hauteur visée au-dessus de l'eau et distance (m).
    pub camera: (f32, f32),
    pub hp: f32,
}

/// La coque d'un modèle.
pub fn hull(kind: BoatKind) -> Hull {
    match kind {
        BoatKind::Speedboat => Hull {
            half: Vec2::new(1.15, 3.8),
            air_draft: 2.0,
            max_speed: 17.0,
            reverse: 4.0,
            accel: 4.5,
            brake: 6.0,
            drag: 0.3,
            turn: 1.1,
            turn_low: 0.25,
            helm: 4.0,
            slide: 0.22,
            grip: 1.6,
            planing: 0.07,
            bank: 0.012,
            bob: 0.06,
            seat: Vec3::new(0.42, 1.18, 0.42),
            // Hauteur absolue (repère du bateau) : à l'air libre, rien ne gêne la tête.
            roof: 2.4,
            camera: (1.8, 9.5),
            hp: 100.0,
        },
        BoatKind::RiverCruiser => Hull {
            half: Vec2::new(3.5, 18.0),
            air_draft: 3.4,
            max_speed: 6.5,
            reverse: 2.0,
            accel: 0.7,
            brake: 1.0,
            drag: 0.1,
            turn: 0.22,
            turn_low: 0.35,
            helm: 1.2,
            slide: 0.12,
            grip: 0.9,
            planing: 0.0,
            bank: -0.004,
            bob: 0.03,
            seat: Vec3::new(0.0, 1.65, -14.2),
            roof: 2.9,
            camera: (4.5, 32.0),
            hp: 300.0,
        },
    }
}

/// Ordres du pilote, de −1 à 1.
#[derive(Debug, Clone, Copy, Default)]
pub struct Helm {
    pub throttle: f32,
    pub steer: f32,
}

/// Marche du bateau : vitesse dans l'axe, dérive sur le côté, cap et vitesse de lacet.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Motion {
    pub speed: f32,
    /// Vitesse latérale (m/s), positive vers tribord (la droite du pilote).
    pub drift: f32,
    pub yaw: f32,
    pub yaw_rate: f32,
}

impl Motion {
    pub fn forward(&self) -> Vec2 {
        Vec2::new(-self.yaw.sin(), -self.yaw.cos())
    }

    pub fn right(&self) -> Vec2 {
        Vec2::new(self.yaw.cos(), -self.yaw.sin())
    }

    /// Vitesse dans le monde, `[x, z]`.
    pub fn velocity(&self) -> Vec2 {
        self.forward() * self.speed + self.right() * self.drift
    }

    /// Un pas de `dt` secondes : moteur, gouvernail, dérive.
    pub fn step(&mut self, h: &Hull, helm: Helm, dt: f32) {
        let throttle = helm.throttle.clamp(-1.0, 1.0);
        let target = if throttle >= 0.0 {
            throttle * h.max_speed
        } else {
            throttle * h.reverse
        };
        let rate = if throttle.abs() < 0.05 {
            h.drag * self.speed.abs() + COAST
        } else if self.speed * target < 0.0 || target.abs() < self.speed.abs() {
            h.brake
        } else {
            h.accel
        };
        self.speed += (target - self.speed).clamp(-rate * dt, rate * dt);
        // Le gouvernail mord avec de l'erre ; en marche arrière, il tourne à l'envers.
        let way = (self.speed.abs() / (0.3 * h.max_speed)).min(1.0);
        let authority = h.turn_low + (1.0 - h.turn_low) * way;
        let dir = if self.speed < -0.2 { -1.0 } else { 1.0 };
        let want = -helm.steer.clamp(-1.0, 1.0) * h.turn * authority * dir;
        self.yaw_rate += (want - self.yaw_rate) * (1.0 - (-h.helm * dt).exp());
        self.yaw = wrap(self.yaw + self.yaw_rate * dt);
        // En virage, la coque glisse vers l'extérieur ; l'eau freine cette glissade.
        let slide = self.speed * self.yaw_rate * h.slide;
        self.drift += (slide - self.drift) * (1.0 - (-h.grip * dt).exp());
    }
}

/// Angle ramené dans ]−π, π].
fn wrap(a: f32) -> f32 {
    let t = std::f32::consts::TAU;
    let a = a.rem_euclid(t);
    if a > std::f32::consts::PI { a - t } else { a }
}

/// Assiette visible (le corps reste à plat) : (tangage nez en l'air, gîte, pilonnement).
pub fn attitude(h: &Hull, m: &Motion, time: f32, phase: f32) -> (f32, f32, f32) {
    let share = (m.speed / h.max_speed).clamp(0.0, 1.0);
    let pitch = h.planing * share * (2.0 - share) + 0.012 * (time * 0.9 + phase).sin();
    let roll = (h.bank * m.yaw_rate * m.speed).clamp(-0.2, 0.2) + 0.01 * (time * 1.1 + phase).sin();
    let heave = h.bob * (time * 1.3 + phase).sin();
    (pitch, roll, heave)
}

/// Pas entre deux points testés le long de la coque (m) : plus fin que la plus mince pile.
const SAMPLE: f32 = 2.5;

/// Points du pourtour de la coque, de l'étrave (pointue) au tableau arrière, élargis de
/// `margin`. Le premier point est l'étrave.
pub fn outline(h: &Hull, pos: Vec2, yaw: f32, margin: f32) -> Vec<Vec2> {
    let m = Motion {
        yaw,
        ..Motion::default()
    };
    let (f, r) = (m.forward(), m.right());
    let (w, l) = (h.half.x + margin, h.half.y + margin);
    let n = ((2.0 * l / SAMPLE).ceil() as usize).max(2);
    let mut pts = vec![pos + f * l];
    for k in 1..=n {
        let t = k as f32 / n as f32;
        let z = l - 2.0 * l * t;
        let half = w * (t / 0.3).min(1.0).powf(0.4);
        pts.push(pos + f * z + r * half);
        pts.push(pos + f * z - r * half);
    }
    pts
}

/// Points de l'axe de la coque : une pile plus étroite que le bateau passerait entre ses bords.
fn spine(h: &Hull, pos: Vec2, yaw: f32) -> impl Iterator<Item = Vec2> {
    let f = Motion {
        yaw,
        ..Motion::default()
    }
    .forward();
    let l = h.half.y;
    let n = ((2.0 * l / SAMPLE).ceil() as usize).max(1);
    (0..=n).map(move |k| pos + f * (l - 2.0 * l * k as f32 / n as f32))
}

/// L'eau navigable : la rivière (non découpée par les tabliers) et les ponts qui l'enjambent.
pub struct Waterway {
    areas: Vec<(Vec2, Vec2, Area)>,
    bridges: Vec<(Vec2, Vec2, BridgePlan)>,
    water_y: f32,
}

impl Waterway {
    pub fn new(river: &[Area], bridges: Vec<BridgePlan>, water_y: f32) -> Self {
        let bounds = |pts: &[[f32; 2]]| {
            pts.iter().fold(
                (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
                |(lo, hi), p| (lo.min(Vec2::from(*p)), hi.max(Vec2::from(*p))),
            )
        };
        let areas = river
            .iter()
            .map(|a| {
                let (lo, hi) = bounds(&a.outer);
                (lo, hi, a.clone())
            })
            .collect();
        let bridges = bridges
            .into_iter()
            .map(|b| {
                let (lo, hi) = b.extent();
                (lo, hi, b)
            })
            .collect();
        Self {
            areas,
            bridges,
            water_y,
        }
    }

    pub fn water_y(&self) -> f32 {
        self.water_y
    }

    /// `p` est sur l'eau.
    pub fn wet(&self, p: Vec2) -> bool {
        let q: [f32; 2] = p.into();
        self.areas.iter().any(|(lo, hi, a)| {
            p.cmpge(*lo).all()
                && p.cmple(*hi).all()
                && inside(&a.outer, q)
                && !a.holes.iter().any(|h| inside(h, q))
        })
    }

    /// Hauteur libre (au-dessus de l'eau) en `p` sous un pont, s'il y en a un.
    pub fn headroom(&self, p: Vec2) -> Option<f32> {
        self.bridges
            .iter()
            .filter(|(lo, hi, _)| p.cmpge(*lo).all() && p.cmple(*hi).all())
            .filter_map(|(_, _, b)| b.underside(p))
            .map(|y| y - self.water_y)
            .reduce(f32::min)
    }

    /// La coque tient ici : tout son pourtour est sur l'eau, loin des quais, sans toucher une
    /// pile ni le dessous d'une voûte.
    pub fn fits(&self, h: &Hull, pos: Vec2, yaw: f32) -> bool {
        let need = h.air_draft + HEADROOM;
        let rim = outline(h, pos, yaw, QUAY_MARGIN);
        let clear = |p: &Vec2| self.headroom(*p).is_none_or(|room| room > need);
        rim.iter().all(|p| self.wet(*p) && clear(p)) && spine(h, pos, yaw).all(|p| clear(&p))
    }
}

/// Résultat d'un pas sur l'eau.
#[derive(Debug, Clone, Copy)]
pub struct Step {
    pub pos: Vec2,
    pub motion: Motion,
    /// Vitesse perdue contre un obstacle (m/s), 0 sans choc.
    pub impact: f32,
}

/// Un autre bateau, que l'on ne traverse pas : place, cap, demi-largeur et demi-longueur.
#[derive(Debug, Clone, Copy)]
pub struct Berth {
    pub pos: Vec2,
    pub yaw: f32,
    pub half: Vec2,
}

impl Berth {
    fn axes(&self) -> [Vec2; 2] {
        let (s, c) = self.yaw.sin_cos();
        [Vec2::new(c, -s), Vec2::new(s, c)]
    }

    /// Les deux rectangles se recouvrent (axes séparateurs).
    fn touches(&self, other: &Berth) -> bool {
        let gap = other.pos - self.pos;
        let reach = |b: &Berth, axis: Vec2| {
            let [x, z] = b.axes();
            b.half.x * x.dot(axis).abs() + b.half.y * z.dot(axis).abs()
        };
        gap.length() < self.half.length() + other.half.length()
            && self
                .axes()
                .into_iter()
                .chain(other.axes())
                .all(|axis| gap.dot(axis).abs() < reach(self, axis) + reach(other, axis))
    }
}

/// Angles (degrés) essayés pour longer un mur : le bateau garde la part de sa vitesse qui va dans
/// ce sens. Au-delà du dernier, il est de face : il s'arrête.
const SLIDES: [f32; 7] = [2.0, 5.0, 10.0, 20.0, 35.0, 50.0, 65.0];
/// Longueur (m) sur laquelle la voie doit être libre, le long du mur.
const PROBE: f32 = 0.3;

/// Entre `ok` (qui passe) et `no` (qui ne passe pas), la valeur la plus proche de `no` qui passe.
fn last_passing(mut ok: f32, mut no: f32, passes: impl Fn(f32) -> bool) -> f32 {
    for _ in 0..6 {
        let mid = (ok + no) / 2.0;
        if passes(mid) {
            ok = mid;
        } else {
            no = mid;
        }
    }
    ok
}

/// Avance d'un pas en restant sur l'eau : contre un quai ou un autre bateau (`others`), il glisse
/// le long s'il le peut, sinon il s'arrête avec un petit rebond. Hors de l'eau (mal posé), il peut
/// en sortir.
pub fn advance(
    w: &Waterway,
    others: &[Berth],
    h: &Hull,
    pos: Vec2,
    m: Motion,
    helm: Helm,
    dt: f32,
) -> Step {
    let fits = |pos: Vec2, yaw: f32| {
        let me = Berth {
            pos,
            yaw,
            half: h.half,
        };
        w.fits(h, pos, yaw) && !others.iter().any(|o| o.touches(&me))
    };
    let mut next = m;
    next.step(h, helm, dt);
    let v = next.velocity();
    let target = pos + v * dt;
    if fits(target, next.yaw) || !fits(pos, m.yaw) {
        return Step {
            pos: target,
            motion: next,
            impact: 0.0,
        };
    }
    // Avec ce cap : jusqu'au contact, puis le long de l'obstacle. Rend la vitesse gardée et la place.
    let reach = |yaw: f32| {
        if fits(target, yaw) {
            return Some((v, target, yaw));
        }
        if !fits(pos, yaw) {
            return None;
        }
        let near = last_passing(0.0, 1.0, |t| fits(pos + v * dt * t, yaw));
        let touch = pos + v * dt * near;
        let turned = |a: f32| Vec2::from_angle(a).rotate(v) * a.cos();
        let passes = |a: f32| fits(touch + turned(a).normalize_or_zero() * PROBE, yaw);
        let mut blocked = 0.0;
        for a in SLIDES.map(f32::to_radians) {
            if let Some(side) = [1.0, -1.0].into_iter().find(|side| passes(side * a)) {
                // Au plus près du mur, sinon l'étrave s'en écarterait à chaque contact.
                let slid = turned(side * last_passing(a, blocked, |a| passes(side * a)));
                let to = touch + slid * dt * (1.0 - near);
                return Some((slid, if fits(to, yaw) { to } else { touch }, yaw));
            }
            blocked = a;
        }
        None
    };
    // C'est peut-être le coup de barre seul qui coince : avec l'ancien cap, il passe.
    let found = reach(next.yaw).or_else(|| reach(m.yaw)).or_else(|| {
        (next.yaw != m.yaw && fits(pos, next.yaw)).then_some((Vec2::ZERO, pos, next.yaw))
    });
    if let Some((moved, to, yaw)) = found {
        let mut slid = next;
        slid.yaw = yaw;
        slid.speed = moved.dot(slid.forward());
        slid.drift = moved.dot(slid.right());
        slid.yaw_rate = 0.0;
        // Il racle le mur : l'étrave pivote pour suivre le quai, et il repart le long.
        if moved.length() > 0.2 {
            let along = if slid.speed >= 0.0 { moved } else { -moved };
            let want = (-along.x).atan2(-along.y);
            slid.yaw_rate = (wrap(want - yaw) * ALIGN).clamp(-h.turn, h.turn);
        }
        return Step {
            pos: to,
            motion: slid,
            impact: (v - moved).length(),
        };
    }
    let mut stuck = m;
    stuck.speed = -m.speed * BOUNCE;
    stuck.drift = 0.0;
    stuck.yaw_rate = 0.0;
    Step {
        pos,
        motion: stuck,
        impact: v.length(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mapgen::district::Bridge;

    /// Un canal droit de 60 m de large le long de X, de x = −500 à 500.
    fn canal() -> Vec<Area> {
        vec![Area {
            outer: vec![
                [-500.0, -30.0],
                [500.0, -30.0],
                [500.0, 30.0],
                [-500.0, 30.0],
            ],
            holes: vec![],
        }]
    }

    fn run(
        w: &Waterway,
        h: &Hull,
        mut pos: Vec2,
        mut m: Motion,
        helm: Helm,
        secs: f32,
    ) -> (Vec2, Motion, f32) {
        let dt = 1.0 / 60.0;
        let mut worst = 0.0f32;
        for _ in 0..(secs / dt) as usize {
            let s = advance(w, &[], h, pos, m, helm, dt);
            (pos, m) = (s.pos, s.motion);
            worst = worst.max(s.impact);
        }
        (pos, m, worst)
    }

    #[test]
    fn full_throttle_reaches_top_speed_and_coasting_stops() {
        for kind in [BoatKind::Speedboat, BoatKind::RiverCruiser] {
            let h = hull(kind);
            let mut m = Motion::default();
            for _ in 0..(60 * 40) {
                m.step(
                    &h,
                    Helm {
                        throttle: 1.0,
                        steer: 0.0,
                    },
                    1.0 / 60.0,
                );
            }
            assert!((m.speed - h.max_speed).abs() < 0.05, "{kind:?} {}", m.speed);
            for _ in 0..(60 * 120) {
                m.step(&h, Helm::default(), 1.0 / 60.0);
            }
            assert!(m.speed.abs() < 0.05, "{kind:?} {}", m.speed);
        }
    }

    #[test]
    fn steering_right_turns_right_and_reverse_backs_up() {
        let h = hull(BoatKind::Speedboat);
        let mut m = Motion {
            speed: 10.0,
            ..Motion::default()
        };
        for _ in 0..60 {
            m.step(
                &h,
                Helm {
                    throttle: 1.0,
                    steer: 1.0,
                },
                1.0 / 60.0,
            );
        }
        // Nez vers −Z au départ : à droite, c'est vers +X (cap qui diminue).
        assert!(m.yaw < -0.3 && m.forward().x > 0.2, "{m:?}");
        // La coque glisse vers l'extérieur du virage (bâbord).
        assert!(m.drift < 0.0);
        let mut back = Motion::default();
        for _ in 0..(60 * 5) {
            back.step(
                &h,
                Helm {
                    throttle: -1.0,
                    steer: 0.0,
                },
                1.0 / 60.0,
            );
        }
        assert!(back.speed < -3.0 && back.velocity().y > 3.0, "{back:?}");
    }

    /// Un bateau-mouche à quai, une vedette amarrée 33 m devant lui : le premier amarrage de la
    /// carte. Rend sa place après `orders` (gaz, barre, secondes).
    fn behind_a_moored_boat(orders: &[(f32, f32, f32)]) -> (Vec2, Motion) {
        let w = Waterway::new(&canal(), vec![], -6.0);
        let h = hull(BoatKind::RiverCruiser);
        // Cap vers +X, quai à droite (+Z).
        let yaw = -std::f32::consts::FRAC_PI_2;
        let moored = Berth {
            pos: Vec2::new(55.0, 28.0),
            yaw,
            half: hull(BoatKind::Speedboat).half,
        };
        let mut pos = Vec2::new(0.0, 26.0);
        let mut m = Motion {
            yaw,
            ..Motion::default()
        };
        let dt = 1.0 / 60.0;
        for &(throttle, steer, secs) in orders {
            for _ in 0..(secs / dt) as usize {
                let s = advance(&w, &[moored], &h, pos, m, Helm { throttle, steer }, dt);
                (pos, m) = (s.pos, s.motion);
            }
        }
        (pos, m)
    }

    #[test]
    fn a_boat_stuck_behind_a_moored_one_gets_away() {
        // En s'écartant du quai dès le départ, il ne touche rien.
        let (pos, _) = behind_a_moored_boat(&[(1.0, -1.0, 20.0)]);
        assert!(pos.y < 10.0, "{pos}");
        // Barre vers le quai : il finit l'étrave dans la vedette.
        let ram = (1.0, 1.0, 25.0);
        let (pos, m) = behind_a_moored_boat(&[ram]);
        assert!(pos.x < 34.0 && m.speed.abs() < 0.5, "{pos} {m:?}");
        // Un coup de marche arrière, barre au large : il passe à côté.
        let (pos, m) = behind_a_moored_boat(&[ram, (-1.0, 0.0, 12.0), (1.0, -1.0, 20.0)]);
        assert!(pos.y < 10.0 && m.speed > 5.0, "{pos} {m:?}");
    }

    #[test]
    fn the_quay_stops_the_boat_and_it_slides_along() {
        let w = Waterway::new(&canal(), vec![], -6.0);
        let h = hull(BoatKind::Speedboat);
        // Droit sur le quai sud (+Z) : il s'arrête avant le mur, sans le traverser.
        let toward = Motion {
            yaw: std::f32::consts::PI,
            ..Motion::default()
        };
        let (pos, m, impact) = run(
            &w,
            &h,
            Vec2::ZERO,
            toward,
            Helm {
                throttle: 1.0,
                steer: 0.0,
            },
            8.0,
        );
        assert!(pos.y < 30.0 - h.half.y && pos.y > 20.0, "{pos}");
        assert!(
            impact > IMPACT_SAFE && m.speed.abs() < 3.0,
            "{impact} {m:?}"
        );
        // En biais : il glisse le long du quai au lieu de rester collé.
        let slanted = Motion {
            yaw: -2.6,
            ..Motion::default()
        };
        let (pos, ..) = run(
            &w,
            &h,
            Vec2::ZERO,
            slanted,
            Helm {
                throttle: 1.0,
                steer: 0.0,
            },
            10.0,
        );
        assert!(pos.x > 40.0 && pos.y < 30.0, "{pos}");
    }

    /// Un quai de travers (la Seine n'est pas alignée sur les axes) : il glisse aussi le long.
    #[test]
    fn it_slides_along_a_slanted_quay_too() {
        let turn = Vec2::from_angle(0.6);
        let river = canal()
            .into_iter()
            .map(|mut a| {
                for p in &mut a.outer {
                    *p = turn.rotate(Vec2::from(*p)).into();
                }
                a
            })
            .collect::<Vec<_>>();
        let w = Waterway::new(&river, vec![], -6.0);
        let h = hull(BoatKind::Speedboat);
        // Vers l'aval et vers le quai, à 30° de lui.
        let toward = turn.rotate(Vec2::from_angle(0.52));
        let m = Motion {
            yaw: (-toward.x).atan2(-toward.y),
            ..Motion::default()
        };
        let gas = Helm {
            throttle: 1.0,
            steer: 0.0,
        };
        let (pos, m, _) = run(&w, &h, Vec2::ZERO, m, gas, 12.0);
        let local = Vec2::from_angle(-0.6).rotate(pos);
        assert!(local.x > 90.0 && local.y.abs() < 30.0, "{local} {m:?}");
        assert!(m.speed > 10.0, "il a repris de l'erre : {m:?}");
    }

    #[test]
    fn a_boat_does_not_go_through_another_one() {
        let w = Waterway::new(&canal(), vec![], -6.0);
        let h = hull(BoatKind::Speedboat);
        let moored = Berth {
            pos: Vec2::new(0.0, -20.0),
            yaw: std::f32::consts::FRAC_PI_2,
            half: hull(BoatKind::RiverCruiser).half,
        };
        let gas = Helm {
            throttle: 1.0,
            steer: 0.0,
        };
        let (mut pos, mut m) = (Vec2::new(0.0, 20.0), Motion::default());
        for _ in 0..360 {
            let s = advance(&w, &[moored], &h, pos, m, gas, 1.0 / 60.0);
            (pos, m) = (s.pos, s.motion);
        }
        // Le flanc du grand bateau est à z = −16,5, l'étrave de la vedette 3,8 m devant son milieu.
        assert!(pos.y > -16.5 + 3.7, "{pos}");
        // Déjà l'un dans l'autre (mal posés) : il peut en sortir.
        let s = advance(&w, &[moored], &h, moored.pos, m, gas, 0.1);
        assert!(s.impact == 0.0);
    }

    #[test]
    fn a_low_boat_passes_under_the_arch_a_tall_one_only_at_the_crown() {
        // Rivière de 90 m (z de −45 à 45) ; pont de 3 arches de 30 m, piles à z = ±15.
        let river = vec![Area {
            outer: vec![
                [-500.0, -45.0],
                [500.0, -45.0],
                [500.0, 45.0],
                [-500.0, 45.0],
            ],
            holes: vec![],
        }];
        let b = Bridge {
            name: "Pont".into(),
            from: [0.0, -57.0],
            to: [0.0, 57.0],
            width: 20.0,
            arches: 3,
        };
        let plan = BridgePlan::new(&b, -6.0, &river);
        let w = Waterway::new(&river, vec![plan], -6.0);
        let low = hull(BoatKind::Speedboat);
        let tall = hull(BoatKind::RiverCruiser);
        let yaw = std::f32::consts::FRAC_PI_2; // nez vers −X
        // Sous la clé de l'arche du milieu : les deux passent.
        assert!(w.fits(&low, Vec2::new(0.0, 0.0), yaw));
        assert!(w.fits(&tall, Vec2::new(0.0, 0.0), yaw));
        // Vers la pile : la vedette passe encore, le grand bateau touche la voûte.
        assert!(w.fits(&low, Vec2::new(0.0, 6.0), yaw));
        assert!(!w.fits(&tall, Vec2::new(0.0, 6.0), yaw));
        // Sur une pile : personne.
        assert!(!w.fits(&low, Vec2::new(0.0, 15.0), yaw));
        // De bout en bout sous l'arche centrale, plein gaz.
        let start = Motion {
            yaw,
            ..Motion::default()
        };
        let (pos, _, impact) = run(
            &w,
            &low,
            Vec2::new(60.0, 0.0),
            start,
            Helm {
                throttle: 1.0,
                steer: 0.0,
            },
            8.0,
        );
        assert!(pos.x < -40.0 && impact < 0.01, "{pos} {impact}");
    }

    #[test]
    fn the_hull_outline_points_ahead_and_attitude_lifts_the_bow() {
        let h = hull(BoatKind::Speedboat);
        let pts = outline(&h, Vec2::new(10.0, 0.0), 0.0, 0.0);
        assert!(
            (pts[0] - Vec2::new(10.0, -3.8)).length() < 1e-4,
            "étrave vers −Z"
        );
        assert!(
            pts.iter()
                .all(|p| (p.x - 10.0).abs() <= 1.16 && p.y.abs() <= 3.81)
        );
        // Assez de points pour ne pas enjamber une pile de 4,8 m.
        assert!(pts.windows(3).all(|w| w[0].distance(w[2]) < 3.0));
        let fast = Motion {
            speed: h.max_speed,
            ..Motion::default()
        };
        let (pitch, roll, heave) = attitude(&h, &fast, 0.0, 0.0);
        assert!(pitch > 0.05 && roll.abs() < 0.02 && heave.abs() < 0.01);
    }
}
