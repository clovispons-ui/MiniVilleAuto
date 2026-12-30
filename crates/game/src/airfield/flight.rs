//! Règles de vol, sans Bevy : un modèle d'arcade pour les avions et les hélicoptères, et la carte
//! des obstacles (bâtiments, hangars, tours) qu'ils ne doivent pas toucher. Testé.
//!
//! Le pilotage est assisté, pour se jouer au clavier : lâcher les commandes remet l'appareil à
//! plat, et un avion garde sa vitesse tant qu'on ne freine pas.

use bevy::math::{EulerRot, Quat, Vec2, Vec3};
use mapgen::types::MapFile;

use super::site::Solid;
use crate::map::rooftop::{Rooftop, covers};

const GRAVITY: f32 = 9.8;
/// Plafond (m) : la montée s'éteint doucement avant.
pub const CEILING: f32 = 450.0;
/// Au-delà de cette distance (m) hors de la carte, le pilote automatique fait demi-tour.
pub const AIRSPACE_MARGIN: f32 = 650.0;
/// Atterrissage raté : vitesse de chute (m/s), inclinaison et piqué (rad) à ne pas dépasser.
const MAX_SINK: f32 = 8.0;
const MAX_BANK: f32 = 0.65;
const MAX_DIVE: f32 = 0.32;
/// Un hélicoptère se pose sans casser : la descente ralentit près du sol.
const FLARE_HEIGHT: f32 = 8.0;
const FLARE_SINK: f32 = 2.2;
/// On peut se poser sur un toit : marge (m) entre le toit et les patins.
const ROOF_STEP: f32 = 1.2;
/// Un pignon ou des combles arrêtent quelqu'un à cette distance (m), au moins.
const WALL_REACH: f32 = 0.35;

/// Performances d'un appareil (m, s, rad).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Perf {
    pub hovers: bool,
    pub max_speed: f32,
    /// Vitesse de décollage et de décrochage (avion).
    pub stall: f32,
    pub accel: f32,
    pub brake: f32,
    /// Cabré et inclinaison les plus forts.
    pub max_pitch: f32,
    pub max_roll: f32,
    /// Vivacité des commandes (1/s) et virage (rad/s, à pleine inclinaison).
    pub agility: f32,
    pub turn: f32,
    /// Montée verticale (hélicoptère, m/s).
    pub lift: f32,
}

/// Ce que demande le pilote, chaque axe de -1 à 1.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Stick {
    pub throttle: f32,
    /// Positif à droite.
    pub turn: f32,
    /// Positif pour monter.
    pub climb: f32,
}

/// État de vol. `yaw` : 0 regarde vers -Z, positif vers la gauche (comme un `Transform`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Flight {
    pub yaw: f32,
    pub pitch: f32,
    /// Positif : incliné à droite.
    pub roll: f32,
    pub speed: f32,
    /// Vitesse verticale (m/s).
    pub sink: f32,
    /// Régime du moteur ou du rotor, de 0 à 1.
    pub spool: f32,
    pub airborne: bool,
}

/// Ce qui arrive en touchant le sol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Contact {
    None,
    Landed,
    Crashed,
}

fn ease(from: f32, to: f32, rate: f32, dt: f32) -> f32 {
    from + (to - from) * (1.0 - (-rate * dt).exp())
}

fn approach(from: f32, to: f32, step: f32) -> f32 {
    from + (to - from).clamp(-step, step)
}

impl Flight {
    pub fn rotation(&self) -> Quat {
        Quat::from_euler(EulerRot::YXZ, self.yaw, self.pitch, -self.roll)
    }

    /// Avance d'un pas et rend la vitesse (m/s). `altitude` : hauteur des roues au-dessus de ce
    /// qui se trouve dessous (sol ou toit) ; `height` : au-dessus du sol. `piloted` : quelqu'un
    /// est aux commandes.
    pub fn step(
        &mut self,
        perf: &Perf,
        stick: Stick,
        (altitude, height): (f32, f32),
        piloted: bool,
        dt: f32,
    ) -> Vec3 {
        self.spool = approach(self.spool, f32::from(u8::from(piloted)), dt / 1.8);
        if perf.hovers {
            self.hover(perf, stick, (altitude, height), dt)
        } else {
            self.fly(perf, stick, height, dt)
        }
    }

    fn fly(&mut self, p: &Perf, s: Stick, height: f32, dt: f32) -> Vec3 {
        let thrust = s.throttle.max(0.0) * p.accel * self.spool;
        let braking = (-s.throttle).max(0.0) * p.brake;
        if !self.airborne {
            // Au sol : on roule, on freine, on recule doucement.
            if braking > 0.0 && self.speed <= 0.5 {
                self.speed = approach(self.speed, -3.0, 2.0 * dt);
            } else {
                let drag = 0.6 + self.speed.abs() * 0.02;
                self.speed = approach(self.speed, 0.0, (drag + braking * 1.6) * dt);
                self.speed += thrust * dt;
            }
            self.speed = self.speed.min(p.max_speed);
            let grip = (self.speed / 6.0).clamp(-1.0, 1.0) / (1.0 + self.speed.abs() / 25.0);
            self.yaw -= s.turn * grip * 0.9 * dt;
            self.roll = ease(self.roll, 0.0, 6.0, dt);
            let nose = if self.speed > p.stall {
                s.climb.max(0.0) * 0.2
            } else {
                0.0
            };
            self.pitch = ease(self.pitch, nose, 4.0, dt);
            self.sink = 0.0;
            if self.speed > p.stall * 1.05 && s.climb > 0.1 {
                self.airborne = true;
                self.sink = 1.5;
            }
        } else {
            // La vitesse change la portance : sous le décrochage, l'avion s'enfonce, nez bas.
            let lift = (self.speed / p.stall).powi(2).min(1.0);
            let ceiling = ((CEILING - height) / 60.0).clamp(-0.3, 1.0);
            let want = if s.climb > 0.0 {
                s.climb * ceiling.max(-0.1)
            } else {
                s.climb
            };
            let level = if height > CEILING { -0.1 } else { 0.0 };
            let target = want * p.max_pitch * lift - (1.0 - lift) * 0.45 + level;
            self.pitch = ease(self.pitch, target, p.agility, dt);
            self.roll = ease(self.roll, s.turn * p.max_roll, p.agility, dt);
            self.yaw -= self.roll / p.max_roll * p.turn * dt;
            let air_brake = braking * 0.8;
            self.speed += (thrust - air_brake - GRAVITY * 0.35 * self.pitch.sin()) * dt;
            self.speed = self.speed.clamp(p.stall * 0.45, p.max_speed * 1.1);
            if self.speed > p.max_speed {
                self.speed = approach(self.speed, p.max_speed, 8.0 * dt);
            }
            self.sink = ease(self.sink, -(1.0 - lift) * 14.0, 2.0, dt);
        }
        let pitch = if self.airborne { self.pitch } else { 0.0 };
        let forward = Quat::from_euler(EulerRot::YXZ, self.yaw, pitch, 0.0) * Vec3::NEG_Z;
        forward * self.speed + Vec3::Y * self.sink
    }

    fn hover(&mut self, p: &Perf, s: Stick, (altitude, height): (f32, f32), dt: f32) -> Vec3 {
        let ready = self.spool > 0.85;
        if !self.airborne {
            self.speed = approach(self.speed, 0.0, 8.0 * dt);
            self.pitch = ease(self.pitch, 0.0, 6.0, dt);
            self.roll = ease(self.roll, 0.0, 6.0, dt);
            self.sink = 0.0;
            if ready && s.climb > 0.1 {
                self.airborne = true;
                self.sink = 0.6;
            }
        } else if self.spool < 0.4 {
            // Plus personne aux commandes : il tombe.
            self.sink -= GRAVITY * dt;
        } else {
            let want = if s.throttle < 0.0 {
                s.throttle * 0.3
            } else {
                s.throttle
            };
            let rate = if s.throttle == 0.0 {
                p.accel * 0.6
            } else {
                p.accel
            };
            self.speed = approach(self.speed, want * p.max_speed, rate * dt);
            let lean = (self.speed / p.max_speed) * 0.5 + (want - self.speed / p.max_speed) * 0.35;
            self.pitch = ease(self.pitch, -lean * p.max_pitch, p.agility, dt);
            let bank = s.turn * p.max_roll * (0.25 + 0.75 * (self.speed / p.max_speed).abs());
            self.roll = ease(self.roll, bank, p.agility, dt);
            self.yaw -= s.turn * p.turn * dt;
            let room = ((CEILING - height) / 40.0).clamp(-0.5, 1.0);
            let mut climb = s.climb * p.lift;
            if climb > 0.0 || room < 0.0 {
                climb = climb.max(0.0) * room.max(0.0) + room.min(0.0) * p.lift;
            }
            if altitude < FLARE_HEIGHT {
                climb = climb.max(-FLARE_SINK - altitude.max(0.0) * 0.6);
            }
            self.sink = ease(self.sink, climb, 3.0, dt);
        }
        let forward = Quat::from_rotation_y(self.yaw) * Vec3::NEG_Z;
        forward * self.speed + Vec3::Y * self.sink
    }

    /// Contact avec ce qu'il y a dessous. `fall` : vitesse verticale au moment du contact.
    pub fn touch(&mut self, perf: &Perf, altitude: f32, fall: f32) -> Contact {
        if altitude > 0.02 {
            if !self.airborne && altitude > 0.3 {
                self.airborne = true; // le bord d'un toit : plus rien dessous
            }
            return Contact::None;
        }
        if !self.airborne || fall > 0.0 {
            return Contact::None;
        }
        let rough = -fall > MAX_SINK
            || self.roll.abs() > MAX_BANK
            || (!perf.hovers && self.pitch < -MAX_DIVE);
        self.airborne = false;
        self.sink = 0.0;
        if rough {
            Contact::Crashed
        } else {
            Contact::Landed
        }
    }
}

/// Pilote automatique du bord de carte : le virage qui ramène vers `home` (`[x, z]`), ou `None`
/// tant que l'appareil est dans l'espace aérien.
pub fn turn_back(pos: Vec2, yaw: f32, home: Vec2, half: Vec2) -> Option<f32> {
    let off = (pos - home).abs() - half - Vec2::splat(AIRSPACE_MARGIN);
    if off.max_element() <= 0.0 {
        return None;
    }
    let forward = Vec2::new(-yaw.sin(), -yaw.cos());
    let want = (home - pos).normalize_or(forward);
    let side = forward.perp_dot(want);
    if forward.dot(want) < -0.2 {
        return Some(if side >= 0.0 { 1.0 } else { -1.0 });
    }
    Some((side * 2.5).clamp(-1.0, 1.0))
}

const CELL: f32 = 60.0;

/// Tout ce qui dépasse du sol, rangé par case de 60 m.
#[derive(Default)]
pub struct Obstacles {
    items: Vec<Obstacle>,
    cells: std::collections::HashMap<(i32, i32), Vec<u32>>,
}

struct Obstacle {
    min: Vec2,
    max: Vec2,
    /// Contour exact ; vide : le rectangle.
    ring: Vec<[f32; 2]>,
    /// Cours : de l'air jusqu'au sol.
    holes: Vec<Vec<[f32; 2]>>,
    y0: f32,
    y1: f32,
    /// Forme du toit d'un immeuble de la ville ; sinon, plat à `y1`.
    roof: Option<Rooftop>,
}

impl Obstacle {
    /// Hauteur (m) de son toit sous le point `p`.
    fn height(&self, p: Vec3) -> f32 {
        self.roof.as_ref().map_or(self.y1, |r| r.height([p.x, p.z]))
    }

    fn covers(&self, p: Vec2) -> bool {
        p.cmpge(self.min).all()
            && p.cmple(self.max).all()
            && (self.ring.is_empty() || covers(&self.ring, &self.holes, [p.x, p.y]))
    }
}

impl Obstacles {
    pub fn new(map: &MapFile, solids: &[Solid]) -> Self {
        let mut all = Self::default();
        let mansard = crate::city::profile().facade_style.mansard_height;
        for (b, roof) in map.buildings.iter().zip(Rooftop::all(map, mansard)) {
            all.push(b.outer.clone(), 0.0, roof.top());
            if let Some(o) = all.items.last_mut() {
                (o.holes, o.roof) = (b.holes.clone(), Some(roof));
            }
        }
        for b in &map.horizon_buildings {
            let (s, c) = b.yaw.sin_cos();
            let [hx, hz] = [b.size[0] / 2.0, b.size[1] / 2.0];
            let ring = [[-hx, hz], [hx, hz], [hx, -hz], [-hx, -hz]]
                .map(|[x, z]| [b.center[0] + x * c + z * s, b.center[1] - x * s + z * c]);
            all.push(ring.to_vec(), 0.0, b.height);
        }
        for s in solids {
            all.add(Obstacle {
                holes: vec![],
                roof: None,
                min: Vec2::new(s.min.x, s.min.z),
                max: Vec2::new(s.max.x, s.max.z),
                ring: vec![],
                y0: s.min.y,
                y1: s.max.y,
            });
        }
        all
    }

    fn push(&mut self, ring: Vec<[f32; 2]>, y0: f32, y1: f32) {
        let (min, max) = ring.iter().fold(
            (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
            |(lo, hi), &p| (lo.min(p.into()), hi.max(p.into())),
        );
        self.add(Obstacle {
            min,
            max,
            ring,
            holes: vec![],
            roof: None,
            y0,
            y1,
        });
    }

    fn add(&mut self, o: Obstacle) {
        let id = self.items.len() as u32;
        let cell = |v: f32| (v / CELL).floor() as i32;
        for x in cell(o.min.x)..=cell(o.max.x) {
            for z in cell(o.min.y)..=cell(o.max.y) {
                self.cells.entry((x, z)).or_default().push(id);
            }
        }
        self.items.push(o);
    }

    fn at(&self, p: Vec2) -> impl Iterator<Item = &Obstacle> {
        let key = ((p.x / CELL).floor() as i32, (p.y / CELL).floor() as i32);
        self.cells
            .get(&key)
            .into_iter()
            .flatten()
            .map(|&i| &self.items[i as usize])
            .filter(move |o| o.covers(p))
    }

    /// Hauteur de ce qui se trouve sous le point : un toit s'il est au-dessus, sinon le sol.
    pub fn floor(&self, p: Vec3) -> f32 {
        self.at(Vec2::new(p.x, p.z))
            .map(|o| o.height(p))
            .filter(|top| p.y >= top - ROOF_STEP)
            .fold(0.0, f32::max)
    }

    /// En marchant ou en volant `way` (m/s) depuis `p`, entre-t-il dans quelque chose de solide ?
    pub fn wall(&self, p: Vec3, way: Vec2, dt: f32) -> bool {
        let reach = (way.length() * dt * 1.5).max(WALL_REACH);
        let to = way.normalize_or_zero() * reach;
        self.inside(p + Vec3::new(to.x, 0.0, to.y))
    }

    /// Le point est-il dans quelque chose de solide ?
    pub fn inside(&self, p: Vec3) -> bool {
        self.at(Vec2::new(p.x, p.z))
            .any(|o| p.y > o.y0 && p.y < o.height(p) - ROOF_STEP)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLANE: Perf = Perf {
        hovers: false,
        max_speed: 60.0,
        stall: 24.0,
        accel: 6.0,
        brake: 6.0,
        max_pitch: 0.45,
        max_roll: 0.9,
        agility: 2.5,
        turn: 0.6,
        lift: 0.0,
    };
    const HELI: Perf = Perf {
        hovers: true,
        max_speed: 50.0,
        lift: 9.0,
        turn: 1.2,
        ..PLANE
    };
    const DT: f32 = 1.0 / 60.0;

    /// Fait voler `secs` secondes au-dessus d'un sol plat ; rend l'état, la position, le contact.
    fn fly(
        f: &mut Flight,
        perf: &Perf,
        pos: &mut Vec3,
        stick: impl Fn(&Flight, Vec3) -> Stick,
        secs: f32,
    ) -> Contact {
        let mut last = Contact::None;
        for _ in 0..(secs / DT) as usize {
            let s = stick(f, *pos);
            let v = f.step(perf, s, (pos.y, pos.y), true, DT);
            *pos += v * DT;
            let hit = f.touch(perf, pos.y, v.y);
            pos.y = pos.y.max(0.0);
            if hit != Contact::None {
                last = hit;
            }
        }
        last
    }

    fn stick(throttle: f32, turn: f32, climb: f32) -> impl Fn(&Flight, Vec3) -> Stick {
        move |_, _| Stick {
            throttle,
            turn,
            climb,
        }
    }

    #[test]
    fn a_plane_needs_speed_to_leave_the_ground() {
        let (mut f, mut pos) = (Flight::default(), Vec3::ZERO);
        fly(&mut f, &PLANE, &mut pos, stick(1.0, 0.0, 1.0), 3.0);
        assert!(!f.airborne, "trop lent : {:.1} m/s", f.speed);
        fly(&mut f, &PLANE, &mut pos, stick(1.0, 0.0, 1.0), 12.0);
        assert!(f.airborne && pos.y > 30.0, "{pos}");
        assert!(-pos.z < 1000.0, "décolle dans la longueur de la piste");
    }

    #[test]
    fn a_plane_flies_level_hands_off_and_banks_to_turn() {
        let mut f = Flight {
            speed: 45.0,
            spool: 1.0,
            airborne: true,
            ..Flight::default()
        };
        let mut pos = Vec3::Y * 100.0;
        fly(&mut f, &PLANE, &mut pos, stick(0.0, 0.0, 0.0), 10.0);
        assert!((pos.y - 100.0).abs() < 2.0 && f.speed > 44.0);
        fly(&mut f, &PLANE, &mut pos, stick(0.0, 1.0, 0.0), 2.0);
        assert!(f.roll > 0.5 && f.yaw < -0.6, "à droite, le cap diminue");
        fly(&mut f, &PLANE, &mut pos, stick(1.0, 0.0, 1.0), 60.0);
        assert!(pos.y < CEILING + 25.0, "plafond : {:.0} m", pos.y);
    }

    #[test]
    fn a_gentle_landing_holds_and_a_dive_crashes() {
        let start = Flight {
            speed: 32.0,
            spool: 1.0,
            airborne: true,
            ..Flight::default()
        };
        let (mut f, mut pos) = (start, Vec3::Y * 40.0);
        let gentle = |_: &Flight, p: Vec3| Stick {
            throttle: 0.0,
            turn: 0.0,
            climb: if p.y > 6.0 { -0.35 } else { -0.12 },
        };
        assert_eq!(fly(&mut f, &PLANE, &mut pos, gentle, 25.0), Contact::Landed);
        fly(&mut f, &PLANE, &mut pos, stick(-1.0, 0.0, 0.0), 6.0);
        assert!(f.speed < 1.0, "freine : {}", f.speed);
        let (mut f, mut pos) = (start, Vec3::Y * 60.0);
        let dive = fly(&mut f, &PLANE, &mut pos, stick(1.0, 0.0, -1.0), 10.0);
        assert_eq!(dive, Contact::Crashed);
    }

    #[test]
    fn a_helicopter_lifts_hovers_and_lands_softly() {
        let (mut f, mut pos) = (Flight::default(), Vec3::ZERO);
        fly(&mut f, &HELI, &mut pos, stick(0.0, 0.0, 1.0), 1.0);
        assert!(!f.airborne, "le rotor se lance d'abord");
        fly(&mut f, &HELI, &mut pos, stick(0.0, 0.0, 1.0), 6.0);
        assert!(pos.y > 20.0);
        fly(&mut f, &HELI, &mut pos, stick(0.0, 0.0, 0.0), 3.0);
        let y = pos.y;
        fly(&mut f, &HELI, &mut pos, stick(0.0, 0.0, 0.0), 5.0);
        assert!(
            (pos.y - y).abs() < 0.2 && f.speed.abs() < 0.1,
            "stationnaire"
        );
        let down = fly(&mut f, &HELI, &mut pos, stick(0.0, 0.0, -1.0), 30.0);
        assert_eq!(down, Contact::Landed);
        assert!(!f.airborne && pos.y < 0.1);
    }

    #[test]
    fn the_autopilot_only_wakes_up_far_from_the_map_and_turns_home() {
        let half = Vec2::splat(500.0);
        assert_eq!(
            turn_back(Vec2::new(900.0, 0.0), 0.0, Vec2::ZERO, half),
            None
        );
        // Loin à l'est, cap au nord : la ville est à gauche.
        let t = turn_back(Vec2::new(1300.0, 0.0), 0.0, Vec2::ZERO, half);
        assert!(t.is_some_and(|t| t < 0.0), "{t:?}");
        // Cap à l'ouest (droit sur la ville) : presque rien à corriger.
        let t = turn_back(
            Vec2::new(1300.0, 0.0),
            std::f32::consts::FRAC_PI_2,
            Vec2::ZERO,
            half,
        );
        assert!(t.is_some_and(|t| t.abs() < 0.1), "{t:?}");
    }

    #[test]
    fn walls_stop_and_roofs_carry() {
        let mut o = Obstacles::default();
        o.push(
            vec![[0.0, 10.0], [10.0, 10.0], [10.0, 0.0], [0.0, 0.0]],
            0.0,
            20.0,
        );
        // Un toit de hangar : vide dessous.
        o.push(
            vec![[50.0, 10.0], [70.0, 10.0], [70.0, 0.0], [50.0, 0.0]],
            10.0,
            13.0,
        );
        assert!(o.inside(Vec3::new(5.0, 8.0, 5.0)));
        assert!(!o.inside(Vec3::new(5.0, 25.0, 5.0)) && !o.inside(Vec3::new(15.0, 8.0, 5.0)));
        assert_eq!(o.floor(Vec3::new(5.0, 21.0, 5.0)), 20.0);
        assert_eq!(o.floor(Vec3::new(5.0, 8.0, 5.0)), 0.0);
        assert!(!o.inside(Vec3::new(60.0, 2.0, 5.0)) && o.inside(Vec3::new(60.0, 11.0, 5.0)));
    }

    /// Deux immeubles mitoyens de hauteurs différentes : du plus bas, on ne passe ni dans l'autre
    /// ni au travers ; du plus haut, on descend.
    #[test]
    fn a_higher_neighbour_stops_someone_on_a_roof() {
        let block = |x: f32| vec![[x, 10.0], [x + 10.0, 10.0], [x + 10.0, 0.0], [x, 0.0]];
        let mut o = Obstacles::default();
        o.push(block(0.0), 0.0, 15.0);
        o.push(block(10.0), 0.0, 17.5);
        let (low, high) = (Vec3::new(9.8, 15.1, 5.0), Vec3::new(10.2, 17.6, 5.0));
        let dt = 1.0 / 64.0;
        assert!(o.wall(low, Vec2::new(5.0, 0.0), dt), "vers le plus haut");
        assert!(!o.wall(low, Vec2::new(-5.0, 0.0), dt), "il s'en éloigne");
        assert!(!o.wall(low, Vec2::new(0.0, 5.0), dt), "il le longe");
        assert!(!o.wall(high, Vec2::new(-5.0, 0.0), dt), "vers le plus bas");
        // Lancé à 60 m/s, il ne saute pas par-dessus la portée.
        assert!(o.wall(low - Vec3::X, Vec2::new(60.0, 0.0), dt));
    }
}
