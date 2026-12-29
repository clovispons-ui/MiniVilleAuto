//! Les voyous des missions « éliminer » (P47) : des personnages qui discutent, puis s'approchent
//! du joueur et lui tirent dessus. Le joueur les abat comme les agents de police (ils ont des
//! points de vie) ; l'avancement de la mission les compte (`runner`).

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::airfield::OUT_OF_REACH;
use crate::combat::LifeCinematic;
use crate::combat::model::WeaponKind;
use crate::combat::rules::after_hit;
use crate::core::{AppState, Damage, DrivenBy, GameSet, Health, Player, PlayerAction};
use crate::interior::Inside;
use crate::npc::rules::{impact_damage, struck};
use crate::npc::walk::WalkMap;
use crate::player::logic::ease_angle;
use crate::player::rig::{Humanoid, RigFactory, look::Look, pose::Act};
use crate::police::fire::{Gunfire, Shot, Target};
use crate::police::officers::{NeedsWeapon, facing, steer, yaw_to};
use crate::police::rules::{AIM_DELAY, FIRE_RANGE, STANDOFF, hit_chance};

const THUG_HP: f32 = 45.0;
const RUN_SPEED: f32 = 4.2;
const STRAFE_SPEED: f32 = 0.9;
/// Les voyous restent calmes tant que le joueur est plus loin (m).
const ALERT_DIST: f32 = 38.0;
const FIRE_INTERVAL: f32 = 1.7;
const DAMAGE: f32 = 7.0;
/// Précision, par rapport à un agent moyen.
const ACCURACY: f32 = 0.9;
/// Un voyou à terre disparaît au bout de ce temps (s), loin du joueur (m).
const CORPSE_SECS: f32 = 20.0;
const CORPSE_DIST: f32 = 30.0;
const MUZZLE_UP: f32 = 1.42;
const MUZZLE_FWD: f32 = 0.65;
const STAGGER_SECS: f32 = 0.6;
const TURN_RATE: f32 = 9.0;

#[derive(Component)]
pub(super) struct Thug {
    cooldown: f32,
    aim: f32,
    stagger: f32,
    yaw: f32,
    /// Côté vers lequel il tourne autour du joueur (−1 ou 1).
    side: f32,
    face_down: bool,
    /// Temps écoulé depuis sa chute.
    down: Option<f32>,
}

impl Thug {
    /// Le voyou est hors de combat.
    pub(super) fn is_down(&self) -> bool {
        self.down.is_some()
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (thug_damage, thug_ai, crate::map::feet_on_kerb::<Thug>)
            .chain()
            .in_set(GameSet::Ai)
            .run_if(in_state(AppState::Playing)),
    );
}

/// Un voyou debout à `pos` (pieds au sol).
pub(crate) fn spawn_thug(commands: &mut Commands, people: &mut RigFactory, pos: Vec3) -> Entity {
    // Une graine tirée du lieu : la même mission montre les mêmes têtes.
    let seed = u64::from((pos.x * 13.0 + pos.z * 7.0).to_bits());
    let roll = (seed % 1000) as f32 / 1000.0;
    let yaw = roll * std::f32::consts::TAU;
    let entity = people.spawn(
        commands,
        Look::thug(seed % 8),
        roll,
        Transform::from_translation(pos.with_y(0.0)).with_rotation(facing(yaw)),
    );
    commands.entity(entity).insert((
        Name::new("Voyou"),
        Thug {
            cooldown: 0.5 + roll,
            aim: 0.0,
            stagger: 0.0,
            yaw,
            side: if seed.is_multiple_of(2) { 1.0 } else { -1.0 },
            face_down: false,
            down: None,
        },
        NeedsWeapon(WeaponKind::Pistol),
        Health::full(THUG_HP),
        DespawnOnExit(AppState::Playing),
    ));
    entity
}

/// Coups, balles et voiture du joueur : à 0 PV, un voyou tombe.
fn thug_damage(
    mut hits: MessageReader<Damage>,
    mut thugs: Query<(Entity, &Transform, &mut Thug, &mut Health, &mut Humanoid)>,
    cars: Query<(&Transform, &LinearVelocity), (With<DrivenBy>, Without<Thug>)>,
) {
    let mut blows: Vec<(Entity, f32, Vec2)> = hits
        .read()
        .filter(|h| thugs.contains(h.target))
        .map(|h| (h.target, h.amount, h.dir.normalize_or(Vec2::Y)))
        .collect();
    for (car, vel) in &cars {
        let v = vel.0.xz();
        if v.length() < 3.0 || car.translation.y > OUT_OF_REACH {
            continue;
        }
        let fwd = car.forward().xz().normalize_or(Vec2::X);
        for (e, tf, thug, ..) in &thugs {
            if !thug.is_down()
                && struck(
                    car.translation.xz(),
                    fwd,
                    2.3,
                    0.95,
                    tf.translation.xz(),
                    0.3,
                )
            {
                blows.push((
                    e,
                    impact_damage(v.length()).max(THUG_HP * 0.5),
                    v.normalize(),
                ));
            }
        }
    }
    for (e, amount, push) in blows {
        let Ok((_, _, mut thug, mut health, mut person)) = thugs.get_mut(e) else {
            continue;
        };
        if thug.is_down() {
            continue;
        }
        health.hp = after_hit(health.hp, amount);
        person.hit(push);
        thug.stagger = STAGGER_SECS;
        if health.hp <= 0.0 {
            thug.down = Some(0.0);
            let front = Vec2::new(-thug.yaw.sin(), -thug.yaw.cos());
            thug.face_down = front.dot(push) > 0.0;
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn thug_ai(
    mut commands: Commands,
    time: Res<Time>,
    inside: Res<Inside>,
    walks: Option<Res<WalkMap>>,
    mut thugs: Query<
        (Entity, &mut Transform, &mut Thug, &mut Humanoid),
        (Without<Player>, Without<DrivenBy>),
    >,
    player: Single<(Entity, &Transform, &LinearVelocity, Option<&Health>), With<Player>>,
    (action, cinematic): (Res<PlayerAction>, Res<LifeCinematic>),
    cars: Query<(&DrivenBy, &Transform, &LinearVelocity), Without<Thug>>,
    spatial: SpatialQuery,
    mut gun: Gunfire,
) {
    let dt = time.delta_secs();
    let car = cars.iter().find(|(d, ..)| d.0 == player.0);
    let (pos, velocity) = car.map_or((player.1.translation, player.2.0), |(_, t, v)| {
        (t.translation, v.0)
    });
    let target = Target {
        entity: player.0,
        pos,
        velocity,
        in_car: car.is_some(),
        low: action.crouched && car.is_none(),
    };
    let at = target.pos.xz();
    let speed = velocity.xz().length();
    // À terre ou déjà menotté : l'affaire est réglée, on ne tire plus.
    let beaten = player.3.is_some_and(|h| h.hp <= 0.0) || cinematic.0.outcome().is_some();
    for (e, mut tf, mut thug, mut person) in &mut thugs {
        let here = tf.translation.xz();
        let dist = here.distance(at);
        if let Some(t) = thug.down {
            thug.down = Some(t + dt);
            person.act = Act::Down {
                face_down: thug.face_down,
            };
            if t > CORPSE_SECS && dist > CORPSE_DIST {
                commands.entity(e).despawn();
            }
            continue;
        }
        thug.stagger = (thug.stagger - dt).max(0.0);
        thug.cooldown = (thug.cooldown - dt).max(0.0);
        if dist > ALERT_DIST || inside.0.is_some() || beaten {
            thug.aim = 0.0;
            person.act = Act::Talk;
            continue;
        }
        let to = (at - here).normalize_or(Vec2::NEG_Y);
        let chest = tf.translation + Vec3::Y;
        let sees = dist <= FIRE_RANGE && crate::police::sees(&spatial, chest, target.pos);
        let closing = dist > STANDOFF + 2.0 || !sees;
        let (wish, pace) = if thug.stagger > 0.0 {
            (Vec2::ZERO, 0.0)
        } else if closing {
            (to, RUN_SPEED)
        } else {
            (to.perp() * thug.side, STRAFE_SPEED)
        };
        let mut face = to;
        if pace > 0.0 {
            match steer(walks.as_deref(), &spatial, here, wish, pace * dt, thug.side) {
                Some((next, d)) => {
                    tf.translation.x = next.x;
                    tf.translation.z = next.y;
                    if closing {
                        face = d;
                    }
                }
                None => thug.side = -thug.side,
            }
        }
        thug.yaw = ease_angle(thug.yaw, yaw_to(face), TURN_RATE, dt);
        tf.rotation = facing(thug.yaw);
        let ready = sees && !closing;
        thug.aim = if ready { thug.aim + dt } else { 0.0 };
        person.act = if ready {
            Act::Aim { long: false }
        } else {
            Act::Free
        };
        if thug.aim < AIM_DELAY || thug.cooldown > 0.0 || thug.stagger > 0.0 {
            continue;
        }
        thug.cooldown = FIRE_INTERVAL * (0.8 + 0.4 * gun.rng.next_f32());
        person.kick(0.8);
        gun.shoot(
            Shot {
                muzzle: tf.translation
                    + Vec3::Y * MUZZLE_UP
                    + Vec3::new(to.x, 0.0, to.y) * MUZZLE_FWD,
                chance: hit_chance(dist, speed, ACCURACY),
                damage: DAMAGE,
                pitch: 1.05,
            },
            &target,
        );
    }
}
