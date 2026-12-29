//! La base militaire : une zone interdite gardée par des soldats. Le joueur a quelques secondes
//! pour faire demi-tour ; ensuite l'alerte monte à 4 étoiles, la garnison ouvre le feu et des
//! renforts sortent des casernes. Dans les dépôts de munitions, des caisses d'armes.

use avian3d::prelude::*;
use bevy::prelude::*;
use mapgen::airfield as plan;

use super::Aircraft;
use super::profile;
use crate::combat::model::WeaponKind;
use crate::combat::rules::{WEAPONS, after_hit};
use crate::core::{AppState, Damage, DrivenBy, GameSet, Health, Player, PlayerBusted, WantedLevel};
use crate::input::feedback::Notice;
use crate::interior::Inside;
use crate::npc::rules::{impact_damage, struck};
use crate::player::logic::ease_angle;
use crate::player::rig::{
    Humanoid, RigFactory,
    look::{Headwear, Look, Role},
    pose::Act,
};
use crate::police::fire::{Gunfire, Shot, Target};
use crate::police::officers::{NeedsWeapon, facing, steer, yaw_to};
use crate::police::rules::hit_chance;
use crate::session::estate::Gear;

/// Délai (s) pour faire demi-tour, et étoiles de l'alerte.
const WARNING_SECS: f32 = 6.0;
const ALERT_STARS: u8 = 4;
/// Au-dessus de cette hauteur (m), on survole la base sans y être.
const AIRSPACE_TOP: f32 = 70.0;
/// L'alerte retombe après ce temps (s) hors de la base.
const CALM_SECS: f32 = 25.0;
/// Les soldats existent quand le joueur est à moins de cette distance (m) de la base.
const WAKE_DIST: f32 = 260.0;
const SLEEP_DIST: f32 = 360.0;

const SOLDIER_HP: f32 = 60.0;
const RUN_SPEED: f32 = 4.8;
const WALK_SPEED: f32 = 1.4;
const STRAFE_SPEED: f32 = 1.0;
/// Fusil d'assaut : portée (m), distance de combat, rafale de 3 balles toutes les `BURST_EVERY` s.
const RANGE: f32 = 55.0;
const STANDOFF: f32 = 16.0;
const BURST: u8 = 3;
const SHOT_GAP: f32 = 0.11;
const BURST_EVERY: f32 = 1.9;
const SHOT_DAMAGE: f32 = 6.0;
const ACCURACY: f32 = 0.75;
/// Contre un véhicule au sol, puis contre ce qui vole : leurs balles portent moins.
const FLYER_ACCURACY: f32 = 0.45;
const AIM_DELAY: f32 = 0.6;
/// Effectif maximal en même temps, et délai entre deux renforts (s).
const MAX_ALIVE: usize = 16;
const REINFORCE_EVERY: f32 = 5.0;
const CORPSE_SECS: f32 = 25.0;
const STAGGER_SECS: f32 = 0.5;
const TURN_RATE: f32 = 9.0;
/// Une caisse se regarnit après ce temps (s).
const CRATE_SECS: f32 = 480.0;
const CRATE_REACH: f32 = 1.7;

/// Postes de garde : `(u, v, hauteur, u2, v2)`. Deux points identiques : il monte la garde ;
/// sinon il fait la ronde entre les deux.
const POSTS: [(f32, f32, f32, f32, f32); 14] = [
    (543.0, 690.5, 0.0, 543.0, 690.5),
    (543.0, 713.5, 0.0, 552.0, 713.5),
    (470.0, 690.0, 0.0, 340.0, 690.0),
    (60.0, 710.0, 0.0, 280.0, 710.0),
    (70.0, 429.0, 0.0, 280.0, 429.0),
    (330.0, 429.0, 0.0, 510.0, 429.0),
    (205.0, 246.0, 0.0, 300.0, 246.0),
    (350.0, 750.0, 0.0, 450.0, 750.0),
    (80.0, 734.0, 0.0, 165.0, 734.0),
    (174.0, 540.0, 0.0, 174.0, 480.0),
    (32.0, 590.0, 8.0, 32.0, 590.0),
    (548.0, 676.0, 8.0, 548.0, 676.0),
    (548.0, 400.0, 8.0, 548.0, 400.0),
    (300.0, 918.0, 8.0, 300.0, 918.0),
];

/// D'où sortent les renforts : devant les casernes.
const MUSTER: [[f32; 2]; 4] = [
    [366.0, 486.0],
    [466.0, 534.0],
    [366.0, 582.0],
    [466.0, 630.0],
];

#[derive(Component)]
struct Soldier {
    /// Ronde : les deux bouts, et lequel il rejoint.
    beat: [Vec2; 2],
    leg: usize,
    yaw: f32,
    aim: f32,
    cooldown: f32,
    left_in_burst: u8,
    stagger: f32,
    side: f32,
    face_down: bool,
    down: Option<f32>,
    /// En haut d'un mirador : il tire, il ne descend pas.
    perched: bool,
}

/// État de la base.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq)]
pub(super) struct Alert {
    /// Temps passé dans la zone sans autorisation.
    trespass: f32,
    /// Temps passé dehors depuis l'alerte.
    calm: f32,
    pub hostile: bool,
    reinforce: f32,
    /// La garnison est en place.
    manned: bool,
}

/// Ce que l'alerte annonce au joueur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    Warn,
    Attack,
    StandDown,
}

impl Alert {
    /// Avance de `dt`. `inside` : le joueur est dans la zone ; `hurt` : il a blessé un soldat.
    fn step(&mut self, dt: f32, inside: bool, hurt: bool) -> Option<Call> {
        if self.hostile {
            self.calm = if inside || hurt { 0.0 } else { self.calm + dt };
            if self.calm > CALM_SECS {
                self.hostile = false;
                self.trespass = 0.0;
                return Some(Call::StandDown);
            }
            return None;
        }
        if hurt {
            self.hostile = true;
            self.calm = 0.0;
            return Some(Call::Attack);
        }
        if !inside {
            self.trespass = (self.trespass - dt).max(0.0);
            return None;
        }
        let first = self.trespass == 0.0;
        self.trespass += dt;
        if self.trespass >= WARNING_SECS {
            self.hostile = true;
            self.calm = 0.0;
            return Some(Call::Attack);
        }
        first.then_some(Call::Warn)
    }
}

/// Caisse d'armes d'un dépôt : ce qu'elle donne, et le temps avant qu'elle se regarnisse.
#[derive(Component)]
struct Crate {
    weapon: usize,
    ammo: u32,
    empty: f32,
}

/// Fusil d'assaut, lance-roquettes, grenades (indices de `WEAPONS`), munitions.
const CRATES: [(usize, u32); 3] = [(4, 90), (6, 4), (7, 6)];

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Alert>()
        .add_systems(OnEnter(AppState::Playing), (reset, place_crates))
        .add_systems(
            Update,
            (watch_zone, garrison, soldier_damage, soldier_ai)
                .chain()
                .in_set(GameSet::Ai)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            open_crates
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        );
}

fn reset(mut alert: ResMut<Alert>) {
    *alert = Alert::default();
}

/// Où est vraiment le joueur : dans ce qu'il conduit, sinon à pied.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Intruder<'w, 's> {
    player: Single<
        'w,
        's,
        (
            Entity,
            &'static Transform,
            &'static LinearVelocity,
            Option<&'static Health>,
        ),
        (With<Player>, Without<Soldier>),
    >,
    driven: Query<
        'w,
        's,
        (
            &'static DrivenBy,
            &'static Transform,
            &'static LinearVelocity,
            Has<Aircraft>,
        ),
        (Without<Player>, Without<Soldier>),
    >,
    inside: Option<Res<'w, Inside>>,
}

impl Intruder<'_, '_> {
    fn target(&self) -> Target {
        let me = self.player.0;
        let car = self.driven.iter().find(|(d, ..)| d.0 == me);
        let (pos, velocity) = car.map_or((self.player.1.translation, self.player.2.0), |c| {
            (c.1.translation, c.2.0)
        });
        Target {
            entity: me,
            pos,
            velocity,
            in_car: car.is_some(),
            low: false,
        }
    }

    fn alive(&self) -> bool {
        self.player.3.is_none_or(|h| h.hp > 0.0)
    }

    fn indoors(&self) -> bool {
        self.inside.as_ref().is_some_and(|i| i.0.is_some())
    }
}

fn watch_zone(
    time: Res<Time>,
    who: Intruder,
    mut alert: ResMut<Alert>,
    mut wanted: ResMut<WantedLevel>,
    mut hits: MessageReader<Damage>,
    mut busted: MessageReader<PlayerBusted>,
    soldiers: Query<(), With<Soldier>>,
    mut notices: MessageWriter<Notice>,
) {
    let Some(p) = profile() else { return };
    let hurt = hits.read().any(|h| soldiers.contains(h.target));
    if busted.read().count() > 0 || !who.alive() {
        alert.hostile = false;
        alert.trespass = 0.0;
        return;
    }
    let pos = who.target().pos;
    let inside = !who.indoors() && pos.y < AIRSPACE_TOP && p.in_base([pos.x, pos.z]);
    let call = alert.step(time.delta_secs(), inside, hurt);
    // Tant qu'il est dans la base en alerte, les étoiles ne redescendent pas.
    if alert.hostile && inside && wanted.stars < ALERT_STARS {
        *wanted = WantedLevel {
            stars: ALERT_STARS,
            ..default()
        };
    }
    let text = match call {
        Some(Call::Warn) => "ZONE MILITAIRE : DEMI-TOUR !",
        Some(Call::Attack) => "INTRUSION : TIR À VUE",
        Some(Call::StandDown) => "LA BASE LÈVE L'ALERTE",
        None => return,
    };
    info!("base militaire : {text}");
    notices.write(Notice(text.into()));
}

fn enlist(commands: &mut Commands, people: &mut RigFactory, beat: [Vec2; 2], y: f32, seed: u64) {
    let green = [0.30, 0.33, 0.19];
    let look = Look {
        role: Role::Soldier,
        top_color: green,
        accent: [0.42, 0.42, 0.26],
        bottom_color: [0.25, 0.28, 0.17],
        headwear: Headwear::Helmet([0.24, 0.27, 0.15]),
        vest: Some([0.36, 0.34, 0.22]),
        ..Look::officer(true, seed)
    };
    let roll = (seed % 97) as f32 / 97.0;
    let yaw = yaw_to((beat[1] - beat[0]).normalize_or(Vec2::X));
    let e = people.spawn(
        commands,
        look,
        roll,
        Transform::from_xyz(beat[0].x, y, beat[0].y).with_rotation(facing(yaw)),
    );
    commands.entity(e).insert((
        Name::new("Soldat"),
        Soldier {
            beat,
            leg: 1,
            yaw,
            aim: 0.0,
            cooldown: roll,
            left_in_burst: BURST,
            stagger: 0.0,
            side: if seed.is_multiple_of(2) { 1.0 } else { -1.0 },
            face_down: false,
            down: None,
            perched: y > 1.0,
        },
        NeedsWeapon(WeaponKind::AssaultRifle),
        Health::full(SOLDIER_HP),
        DespawnOnExit(AppState::Playing),
    ));
}

/// La garnison prend ses postes quand le joueur approche, et se retire quand il est loin. En
/// alerte, des renforts sortent des casernes.
fn garrison(
    mut commands: Commands,
    time: Res<Time>,
    who: Intruder,
    mut alert: ResMut<Alert>,
    mut people: RigFactory,
    soldiers: Query<(Entity, &Soldier)>,
) {
    let Some(p) = profile() else { return };
    let base = p.rect(plan::BASE);
    let pos = who.target().pos.xz();
    let gap = (pos - pos.clamp(base.min.into(), base.max.into())).length();
    if gap > SLEEP_DIST && alert.manned {
        alert.manned = false;
        for (e, _) in &soldiers {
            commands.entity(e).despawn();
        }
        return;
    }
    if gap > WAKE_DIST {
        return;
    }
    if !alert.manned {
        alert.manned = true;
        for (i, &(u, v, y, u2, v2)) in POSTS.iter().enumerate() {
            let beat = [p.at([u, v]).into(), p.at([u2, v2]).into()];
            enlist(&mut commands, &mut people, beat, y, 1000 + i as u64);
        }
        return;
    }
    if !alert.hostile {
        return;
    }
    alert.reinforce -= time.delta_secs();
    let alive = soldiers.iter().filter(|(_, s)| s.down.is_none()).count();
    if alert.reinforce > 0.0 || alive >= MAX_ALIVE {
        return;
    }
    alert.reinforce = REINFORCE_EVERY;
    let n = soldiers.iter().count();
    // Pas de renfort qui apparaît sous les yeux du joueur : la première caserne assez loin.
    let doors = (0..MUSTER.len()).map(|k| Vec2::from(p.at(MUSTER[(n + k) % MUSTER.len()])));
    if let Some(from) = doors.into_iter().find(|d| d.distance(pos) > 28.0) {
        enlist(
            &mut commands,
            &mut people,
            [from, from + Vec2::X],
            0.0,
            2000 + n as u64,
        );
    }
}

/// Coups, balles et voitures : à 0 PV, un soldat tombe.
fn soldier_damage(
    mut hits: MessageReader<Damage>,
    mut alert: ResMut<Alert>,
    mut soldiers: Query<(Entity, &Transform, &mut Soldier, &mut Health, &mut Humanoid)>,
    cars: Query<
        (&Transform, &LinearVelocity),
        (With<DrivenBy>, Without<Soldier>, Without<Aircraft>),
    >,
) {
    let mut blows: Vec<(Entity, f32, Vec2)> = hits
        .read()
        .filter(|h| soldiers.contains(h.target))
        .map(|h| (h.target, h.amount, h.dir.normalize_or(Vec2::Y)))
        .collect();
    for (car, vel) in &cars {
        let v = vel.0.xz();
        if v.length() < 3.0 {
            continue;
        }
        let fwd = car.forward().xz().normalize_or(Vec2::X);
        for (e, tf, s, ..) in &soldiers {
            let here = tf.translation.xz();
            if s.down.is_none()
                && !s.perched
                && struck(car.translation.xz(), fwd, 2.4, 1.0, here, 0.3)
            {
                let force = impact_damage(v.length()).max(SOLDIER_HP * 0.5);
                blows.push((e, force, v.normalize()));
                alert.trespass = WARNING_SECS; // renverser un garde est une attaque
            }
        }
    }
    for (e, amount, push) in blows {
        let Ok((_, _, mut s, mut health, mut person)) = soldiers.get_mut(e) else {
            continue;
        };
        if s.down.is_some() {
            continue;
        }
        health.hp = after_hit(health.hp, amount);
        person.hit(push);
        s.stagger = STAGGER_SECS;
        if health.hp <= 0.0 {
            s.down = Some(0.0);
            let front = Vec2::new(-s.yaw.sin(), -s.yaw.cos());
            s.face_down = front.dot(push) > 0.0;
        }
    }
}

fn soldier_ai(
    mut commands: Commands,
    time: Res<Time>,
    who: Intruder,
    alert: Res<Alert>,
    mut soldiers: Query<(Entity, &mut Transform, &mut Soldier, &mut Humanoid), Without<Player>>,
    spatial: SpatialQuery,
    mut gun: Gunfire,
) {
    let dt = time.delta_secs();
    let target = who.target();
    let at = target.pos.xz();
    let speed = target.velocity.length();
    let flying = target.pos.y > super::aircraft::OUT_OF_REACH;
    let engage = alert.hostile && who.alive() && !who.indoors();
    for (e, mut tf, mut s, mut person) in &mut soldiers {
        let here = tf.translation.xz();
        let gap = here.distance(at);
        let dist = tf.translation.distance(target.pos);
        if let Some(t) = s.down {
            s.down = Some(t + dt);
            person.act = Act::Down {
                face_down: s.face_down,
            };
            if t > CORPSE_SECS && gap > 30.0 {
                commands.entity(e).despawn();
            }
            continue;
        }
        s.stagger = (s.stagger - dt).max(0.0);
        s.cooldown = (s.cooldown - dt).max(0.0);
        if !engage {
            // Ronde tranquille.
            s.aim = 0.0;
            let goal = s.beat[s.leg % 2];
            let to = goal - here;
            if s.perched || s.beat[0].distance(s.beat[1]) < 2.0 && to.length() < 1.0 {
                person.act = Act::Aim { long: true };
                person.aim_pitch = -0.5;
                continue;
            }
            person.act = Act::Free;
            if to.length() < 1.0 {
                s.leg += 1;
                continue;
            }
            let dir = to.normalize_or(Vec2::X);
            match steer(None, &spatial, here, dir, WALK_SPEED * dt, s.side) {
                Some((next, d)) => {
                    tf.translation.x = next.x;
                    tf.translation.z = next.y;
                    s.yaw = ease_angle(s.yaw, yaw_to(d), TURN_RATE, dt);
                    tf.rotation = facing(s.yaw);
                }
                None => s.leg += 1,
            }
            continue;
        }
        let to = (at - here).normalize_or(Vec2::NEG_Y);
        let eye = tf.translation + Vec3::Y * 1.5;
        let sees = dist <= RANGE && clear_shot(&spatial, eye, target.pos + Vec3::Y * 0.3);
        let closing = !s.perched && (gap > STANDOFF + 12.0 || !sees);
        let (wish, pace) = if s.perched || s.stagger > 0.0 {
            (Vec2::ZERO, 0.0)
        } else if closing && gap > 4.0 {
            (to, RUN_SPEED)
        } else {
            (to.perp() * s.side, STRAFE_SPEED)
        };
        let mut face = to;
        if pace > 0.0 {
            match steer(None, &spatial, here, wish, pace * dt, s.side) {
                Some((next, d)) => {
                    tf.translation.x = next.x;
                    tf.translation.z = next.y;
                    if closing {
                        face = d;
                    }
                }
                None => s.side = -s.side,
            }
        }
        s.yaw = ease_angle(s.yaw, yaw_to(face), TURN_RATE, dt);
        tf.rotation = facing(s.yaw);
        let ready = sees && !closing;
        s.aim = if ready { s.aim + dt } else { 0.0 };
        if !ready {
            person.act = Act::Free;
            continue;
        }
        person.act = Act::Aim { long: true };
        person.aim_pitch = ((target.pos.y - tf.translation.y - 1.2) / gap.max(1.0))
            .atan()
            .clamp(-0.8, 0.9);
        if s.aim < AIM_DELAY || s.cooldown > 0.0 || s.stagger > 0.0 {
            continue;
        }
        s.left_in_burst = s.left_in_burst.saturating_sub(1);
        s.cooldown = if s.left_in_burst == 0 {
            s.left_in_burst = BURST;
            BURST_EVERY * (0.8 + 0.4 * gun.rng.next_f32())
        } else {
            SHOT_GAP
        };
        person.kick(0.5);
        let accuracy = if flying { FLYER_ACCURACY } else { ACCURACY };
        gun.shoot(
            Shot {
                muzzle: tf.translation + Vec3::Y * 1.42 + Vec3::new(to.x, 0.0, to.y) * 0.7,
                chance: hit_chance(dist, speed, accuracy),
                damage: SHOT_DAMAGE,
                pitch: 0.85,
            },
            &target,
        );
    }
}

/// Aucun mur entre l'œil et la cible, à leurs vraies hauteurs (miradors, appareils en vol).
fn clear_shot(spatial: &SpatialQuery, from: Vec3, to: Vec3) -> bool {
    let Ok(dir) = Dir3::new(to - from) else {
        return true;
    };
    let filter = SpatialQueryFilter::from_mask(crate::core::GameLayer::Building);
    // Départ un peu devant : la plate-forme d'un mirador cacherait à son garde ce qui est en bas.
    let skip = if from.y > 4.0 { 4.0 } else { 0.3 };
    let len = (from.distance(to) - skip).max(0.0);
    spatial
        .cast_ray(from + *dir * skip, dir, len, true, &filter)
        .is_none()
}

fn place_crates(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(p) = profile() else { return };
    let mesh = meshes.add(Cuboid::new(1.1, 0.55, 0.6));
    let paint = materials.add(StandardMaterial {
        base_color: Color::srgb(0.32, 0.36, 0.18),
        emissive: LinearRgba::rgb(0.05, 0.16, 0.03),
        perceptual_roughness: 0.7,
        ..default()
    });
    for (b, (weapon, ammo)) in plan::BUNKERS.into_iter().zip(CRATES) {
        let [x, z] = p.at([b[2] - 5.0, (b[1] + b[3]) / 2.0]);
        commands.spawn((
            Name::new("Caisse d'armes"),
            Crate {
                weapon,
                ammo,
                empty: 0.0,
            },
            Mesh3d(mesh.clone()),
            MeshMaterial3d(paint.clone()),
            Transform::from_xyz(x, 0.28, z).with_rotation(Quat::from_rotation_y(0.4)),
            DespawnOnExit(AppState::Playing),
        ));
    }
}

/// Marcher sur une caisse donne l'arme et ses munitions.
fn open_crates(
    time: Res<Time>,
    player: Single<&Transform, (With<Player>, Without<Crate>)>,
    driven: Query<(), With<DrivenBy>>,
    mut gear: ResMut<Gear>,
    mut crates: Query<(&Transform, &mut Crate, &mut Visibility)>,
    mut notices: MessageWriter<Notice>,
) {
    let me = player.translation.xz();
    for (tf, mut c, mut vis) in &mut crates {
        if c.empty > 0.0 {
            c.empty -= time.delta_secs();
            if c.empty <= 0.0 {
                vis.set_if_neq(Visibility::Inherited);
            }
            continue;
        }
        if !driven.is_empty() || tf.translation.xz().distance(me) > CRATE_REACH {
            continue;
        }
        c.empty = CRATE_SECS;
        vis.set_if_neq(Visibility::Hidden);
        let i = c.weapon;
        if !gear.owns_weapon(i) {
            gear.loaded[i] = WEAPONS[i].magazine_size; // une arme neuve est chargée
        }
        gear.arms |= 1 << i;
        gear.ammo[i] += c.ammo;
        *gear = gear.sanitized();
        notices.write(Notice(
            format!("{} +{}", WEAPONS[i].name, c.ammo).to_uppercase(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_warning_comes_before_the_alert_and_leaving_calms_everything() {
        let mut a = Alert::default();
        assert_eq!(a.step(0.1, true, false), Some(Call::Warn));
        assert_eq!(a.step(3.0, true, false), None);
        assert!(!a.hostile, "encore le temps de partir");
        assert_eq!(a.step(3.5, true, false), Some(Call::Attack));
        assert_eq!(a.step(CALM_SECS - 1.0, false, false), None);
        assert!(a.hostile, "recherché un moment après sa sortie");
        assert_eq!(a.step(2.0, false, false), Some(Call::StandDown));
        assert!(!a.hostile);
    }

    #[test]
    fn a_quick_u_turn_or_a_shot_at_a_guard_are_judged_differently() {
        let mut a = Alert::default();
        a.step(2.0, true, false);
        a.step(5.0, false, false);
        assert_eq!(a, Alert::default(), "demi-tour : oublié");
        assert_eq!(
            a.step(0.1, false, true),
            Some(Call::Attack),
            "tir sur un garde"
        );
    }

    /// Postes et rondes : dans la base, hors des murs.
    /// Les agents, qui marchent sans physique, butent sur le terminal et passent par le portail.
    #[test]
    fn walkers_know_the_walls_of_the_airfield() {
        let Some(p) = profile() else { return };
        let walls = crate::traffic::rules::WallGrid::new(super::super::walls(), 20.0);
        let clear = |uv: [f32; 2]| walls.clearance(p.at(uv).into(), 3.0);
        let t = plan::TERMINAL;
        assert!(clear([t[0], (t[1] + t[3]) / 2.0]) < 0.6, "mur du terminal");
        assert!(clear([plan::BASE[2], plan::GATE_V]) > 2.0, "portail ouvert");
    }

    #[test]
    fn guards_stand_and_walk_on_free_ground() {
        let p = super::super::site::test_profile();
        let site = super::super::site::build(&p);
        let blocked = |q: [f32; 2]| {
            site.solids.iter().any(|b| {
                b.min.y < 1.5
                    && q[0] > b.min.x - 0.3
                    && q[0] < b.max.x + 0.3
                    && q[1] > b.min.z - 0.3
                    && q[1] < b.max.z + 0.3
            })
        };
        for &(u, v, y, u2, v2) in &POSTS {
            for t in [0.0, 0.5, 1.0] {
                let q = p.at([u + (u2 - u) * t, v + (v2 - v) * t]);
                assert!(p.in_base(q));
                assert!(
                    y > 1.0 || !blocked(q),
                    "poste dans un mur : ({u}, {v}) à {t}"
                );
            }
        }
        for m in MUSTER {
            assert!(!blocked(p.at(m)), "renforts dans un mur : {m:?}");
        }
        for b in plan::BUNKERS {
            assert!(
                !blocked(p.at([b[2] - 5.0, (b[1] + b[3]) / 2.0])),
                "caisse dans un mur"
            );
        }
    }
}
