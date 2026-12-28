//! L'avion de ligne qui anime l'aéroport : il atterrit, roule jusqu'à la porte libre, attend,
//! recule, retourne en bout de piste et redécolle. Un seul parcours, calculé une fois ; sa place à
//! l'instant `t` est une fonction pure.

use avian3d::prelude::*;
use bevy::prelude::*;
use mapgen::airfield as plan;

use super::{Paints, profile};
use super::{hull, models};
use crate::core::{AppState, Damage, DrivenBy, GameLayer, GameSet, Player, VehicleHealth};
use crate::map::to_mesh;
use crate::vehicle::body::mesh::append;

/// Hauteur de l'approche (m) : une pente un peu raide, pour rester au-dessus des arbres.
const APPROACH_H: f32 = 190.0;
/// Attente à la porte, puis temps loin de l'aéroport entre deux passages (s).
const GATE_SECS: f32 = 35.0;
const AWAY_SECS: f32 = 25.0;
/// Sous cette vitesse (m/s), il ne blesse personne.
const DEADLY_SPEED: f32 = 4.0;

/// Une étape : aller tout droit jusqu'à `to` (plan : `u`, hauteur, `v`) en y arrivant à `speed`.
struct Leg {
    from: Vec3,
    to: Vec3,
    start: f32,
    time: f32,
    speeds: (f32, f32),
    /// Repoussé en marche arrière : l'avion regarde à l'opposé de son mouvement.
    back: bool,
}

/// Le parcours complet, en mètres du plan.
pub(super) struct Circuit {
    legs: Vec<Leg>,
    pub period: f32,
}

/// Où est l'avion : position dans le plan, cap, cabré, vitesse.
#[derive(Debug, Clone, Copy)]
pub(super) struct Fix {
    pub pos: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub speed: f32,
}

/// Le parcours en cours de tracé : où et à quelle vitesse on en est.
struct Route {
    legs: Vec<Leg>,
    clock: f32,
    at: Vec3,
    speed: f32,
}

impl Route {
    fn leg(&mut self, to: Vec3, end: f32, back: bool) {
        let time = 2.0 * self.at.distance(to) / (self.speed + end).max(0.1);
        self.legs.push(Leg {
            from: self.at,
            to,
            start: self.clock,
            time,
            speeds: (self.speed, end),
            back,
        });
        self.clock += time;
        (self.at, self.speed) = (to, end);
    }

    /// Rouler ou voler tout droit jusqu'à `to` (`u`, hauteur, `v`), en y arrivant à `end` m/s.
    fn go(&mut self, to: [f32; 3], end: f32) {
        self.leg(to.into(), end, false);
    }

    /// La même chose en marche arrière.
    fn back(&mut self, to: [f32; 3], end: f32) {
        self.leg(to.into(), end, true);
    }
}

impl Circuit {
    pub fn new() -> Self {
        let runway = (plan::RUNWAY[1] + plan::RUNWAY[3]) / 2.0;
        let taxi = (plan::TAXIWAY[1] + plan::TAXIWAY[3]) / 2.0;
        let mid = |i: usize| (plan::CONNECTORS[i][0] + plan::CONNECTORS[i][2]) / 2.0;
        let gate = plan::GATES[2];
        let stop = plan::GATE_NOSE_V - 18.4;
        let mut c = Route {
            legs: Vec::new(),
            clock: 0.0,
            at: Vec3::new(-2400.0, APPROACH_H, runway),
            speed: 85.0,
        };
        // Finale, arrondi, freinage, sortie de piste par la quatrième bretelle.
        c.go([150.0, 9.0, runway], 70.0);
        c.go([330.0, 0.0, runway], 64.0);
        c.go([mid(3) - 14.0, 0.0, runway], 9.0);
        c.go([mid(3), 0.0, runway + 14.0], 7.0);
        c.go([mid(3), 0.0, taxi - 14.0], 7.0);
        c.go([mid(3) - 14.0, 0.0, taxi], 7.0);
        c.go([gate + 18.0, 0.0, taxi], 6.0);
        c.go([gate, 0.0, taxi + 18.0], 5.0);
        c.go([gate, 0.0, stop - 14.0], 5.0);
        c.go([gate, 0.0, stop], 0.1);
        c.clock += GATE_SECS;
        // Repoussage, puis roulage vers le début de la piste et décollage.
        c.back([gate, 0.0, stop - 12.0], 4.0);
        c.back([gate, 0.0, taxi + 18.0], 4.0);
        c.back([gate + 18.0, 0.0, taxi], 2.5);
        c.back([gate + 28.0, 0.0, taxi], 0.1);
        c.go([gate - 30.0, 0.0, taxi], 14.0);
        c.go([mid(0) + 70.0, 0.0, taxi], 14.0);
        c.go([mid(0) + 14.0, 0.0, taxi], 6.0);
        c.go([mid(0), 0.0, taxi - 14.0], 6.0);
        c.go([mid(0), 0.0, runway + 14.0], 6.0);
        c.go([mid(0) + 14.0, 0.0, runway], 6.0);
        c.go([980.0, 0.0, runway], 78.0);
        c.go([1300.0, 24.0, runway], 86.0);
        c.go([4600.0, 420.0, runway], 110.0);
        Self {
            legs: c.legs,
            period: c.clock + AWAY_SECS,
        }
    }

    /// Place à l'instant `t` ; `None` quand l'avion est parti au loin.
    pub fn at(&self, t: f32) -> Option<Fix> {
        let t = t.rem_euclid(self.period);
        let i = self.legs.iter().rposition(|l| t >= l.start)?;
        let leg = &self.legs[i];
        let into = t - leg.start;
        if i + 1 == self.legs.len() && into > leg.time {
            return None;
        }
        let into = into.min(leg.time);
        let (v0, v1) = leg.speeds;
        let accel = (v1 - v0) / leg.time;
        let length = leg.from.distance(leg.to).max(1e-3);
        let run = (v0 * into + 0.5 * accel * into * into) / length;
        let pos = leg.from.lerp(leg.to, run.clamp(0.0, 1.0));
        // Cap lissé : on vise un peu plus loin, et on garde un peu du virage d'avant.
        let dir = |l: &Leg| {
            let d = (l.to - l.from).normalize_or(Vec3::X);
            if l.back { -d } else { d }
        };
        let mut d = dir(leg);
        let blend = 7.0_f32.min(length * 0.5);
        let (done, left) = (run * length, length - run * length);
        if done < blend && i > 0 && leg.start <= self.end_of(i - 1) + 0.01 {
            let k = 0.5 + 0.5 * done / blend;
            d = dir(&self.legs[i - 1]).lerp(d, k);
        } else if left < blend
            && let Some(next) = self.legs.get(i + 1)
            && next.start <= leg.start + leg.time + 0.01
        {
            let k = 0.5 + 0.5 * left / blend;
            d = dir(next).lerp(d, k);
        }
        let d = d.normalize_or(Vec3::X);
        // En finale, le nez reste un peu levé malgré la descente.
        let flare = if pos.y > 0.0 { 0.09 } else { 0.0 };
        Some(Fix {
            pos,
            yaw: (-d.x).atan2(-d.z),
            pitch: d.y.asin() + flare,
            speed: v0 + accel * into,
        })
    }

    fn end_of(&self, i: usize) -> f32 {
        self.legs[i].start + self.legs[i].time
    }
}

#[derive(Component)]
struct Liner;

#[derive(Resource)]
struct Schedule {
    circuit: Circuit,
    t: f32,
}

pub(super) fn plugin(app: &mut App) {
    app.insert_resource(Schedule {
        circuit: Circuit::new(),
        t: 0.0,
    })
    .add_systems(OnEnter(AppState::Playing), spawn_liner)
    .add_systems(FixedUpdate, fly_liner.run_if(in_state(AppState::Playing)))
    .add_systems(
        Update,
        run_over
            .in_set(GameSet::Simulation)
            .run_if(in_state(AppState::Playing)),
    );
}

fn spawn_liner(
    mut commands: Commands,
    paints: Option<Res<Paints>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut schedule: ResMut<Schedule>,
) {
    let (Some(paints), Some(p)) = (paints, profile()) else {
        return;
    };
    // Une partie commence avion en finale.
    schedule.t = 12.0;
    let tail = p.names.airlines[2 % p.names.airlines.len()].1;
    // Porte fermée : on ne monte pas dans celui-ci.
    let mut body = models::airliner(tail).body;
    append(&mut body, &hull::hatch(), Mat4::IDENTITY, None);
    commands.spawn((
        Name::new("Avion de ligne"),
        Liner,
        DespawnOnExit(AppState::Playing),
        RigidBody::Kinematic,
        Collider::compound(vec![
            (
                Vec3::Y * 3.6,
                Quat::IDENTITY,
                Collider::cuboid(3.8, 5.2, 36.0),
            ),
            (
                Vec3::new(0.0, 2.4, 1.0),
                Quat::IDENTITY,
                Collider::cuboid(14.0, 2.6, 8.0),
            ),
        ]),
        CollisionLayers::new(
            GameLayer::Vehicle,
            [GameLayer::Vehicle, GameLayer::Player, GameLayer::Police],
        ),
        TransformInterpolation,
        Transform::from_xyz(0.0, -500.0, 0.0),
        Mesh3d(meshes.add(to_mesh(body))),
        MeshMaterial3d(paints.glossy.clone()),
    ));
}

fn fly_liner(
    time: Res<Time>,
    mut schedule: ResMut<Schedule>,
    mut liner: Query<(&mut Position, &mut Rotation, &mut Visibility), With<Liner>>,
) {
    let Some(p) = profile() else { return };
    schedule.t += time.delta_secs();
    let fix = schedule.circuit.at(schedule.t);
    for (mut pos, mut rot, mut vis) in &mut liner {
        let Some(fix) = fix else {
            vis.set_if_neq(Visibility::Hidden);
            pos.0.y = -500.0;
            continue;
        };
        vis.set_if_neq(Visibility::Inherited);
        let [x, z] = p.at([fix.pos.x, fix.pos.z]);
        pos.0 = Vec3::new(x, fix.pos.y, z);
        rot.0 = Quat::from_euler(EulerRot::YXZ, fix.yaw, fix.pitch, 0.0);
    }
}

/// Sur la piste, l'avion ne freine pas : il fauche le joueur et détruit ce qu'il conduit.
fn run_over(
    schedule: Res<Schedule>,
    liner: Query<&Transform, With<Liner>>,
    player: Single<(Entity, &Transform), (With<Player>, Without<Liner>)>,
    mut cars: Query<(&Transform, &mut VehicleHealth, &DrivenBy), (Without<Liner>, Without<Player>)>,
    mut damage: MessageWriter<Damage>,
) {
    let Some(fix) = schedule.circuit.at(schedule.t) else {
        return;
    };
    if fix.speed < DEADLY_SPEED {
        return;
    }
    let car = cars.iter_mut().find(|(_, _, d)| d.0 == player.0);
    let at = car
        .as_ref()
        .map_or(player.1.translation, |(tf, ..)| tf.translation);
    for tf in &liner {
        let local = tf.rotation.inverse() * (at - tf.translation);
        let body = local.x.abs() < 3.0 && local.z.abs() < 19.5;
        let engines = (local.x.abs() - 5.6).abs() < 1.6 && (-5.5..1.0).contains(&local.z);
        if !(body || engines) || !(-1.0..6.5).contains(&local.y) {
            continue;
        }
        let forward = tf.forward().xz().normalize_or(Vec2::X);
        damage.write(Damage {
            target: player.0,
            amount: fix.speed * 6.0,
            dir: forward,
        });
        if let Some((_, mut hp, _)) = car {
            hp.hp = 0.0;
        }
        return;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    #[test]
    fn the_liner_moves_without_jumps_and_stays_on_the_pavement() {
        let c = Circuit::new();
        assert!((200.0..500.0).contains(&c.period), "{}", c.period);
        let dt = 0.05;
        let mut last = c.at(0.0).expect("en vol");
        let mut parked = 0.0;
        for i in 1..(c.period / dt) as usize {
            let Some(f) = c.at(i as f32 * dt) else {
                assert!(last.pos.y > 300.0, "ne disparaît qu'au loin");
                break;
            };
            let moved = f.pos.distance(last.pos);
            assert!(moved <= 115.0 * dt, "saut de {moved} m à {}", i as f32 * dt);
            let turn = (f.yaw - last.yaw + PI).rem_euclid(2.0 * PI) - PI;
            assert!(turn.abs() < 0.12, "cap : {turn} rad en {}", f.pos);
            if f.pos.y == 0.0 {
                let (u, v) = (f.pos.x, f.pos.z);
                let on = |b: plan::Block| u > b[0] && u < b[2] && v > b[1] && v < b[3];
                let paved = on(plan::RUNWAY)
                    || on(plan::TAXIWAY)
                    || on(plan::APRON)
                    || plan::CONNECTORS.into_iter().any(on);
                assert!(paved, "roule dans l'herbe en ({u:.0}, {v:.0})");
            }
            if moved < 1e-4 {
                parked += dt;
            }
            last = f;
        }
        assert!(parked > GATE_SECS - 2.0, "embarquement : {parked} s");
    }
}
