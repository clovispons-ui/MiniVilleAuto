//! Un coup de feu dans une pièce. Les armes servent aussi dans les commerces et les banques :
//!
//! - les clients lèvent les mains quand on les met en joue ; au premier tir, ceux qui ont la voie
//!   libre courent vers la porte, les autres se couchent au sol, les mains sur la tête ;
//! - la personne de l'armurerie et le vigile de la banque sont armés, d'autres commerçants
//!   parfois : ils dégainent dès que ça tire, et se couvrent derrière leur comptoir ;
//! - l'alarme part, la police est prévenue, et personne ne vend plus rien.
//!
//! Les crimes commis ici sont signalés devant la porte (`Inside::street`) : la pièce est bâtie
//! loin de la carte, la police chercherait sinon au milieu de nulle part.

use avian3d::prelude::{LinearVelocity, SpatialQuery, SpatialQueryFilter};
use bevy::audio::Volume;
use bevy::prelude::*;

use super::layout::Kind;
use super::{Calm, Cashier, Inside, InteriorPart, ORIGIN, RISE_SPEED, ROOM_REACH, world_of};
use crate::combat::GunShot;
use crate::combat::model::WeaponKind;
use crate::combat::rules::{PED_HP, after_hit};
use crate::core::{
    AppState, CrimeCommitted, CrimeKind, Damage, GameLayer, GameSet, Health, Player, PlayerAction,
    WantedLevel,
};
use crate::player::rig::{Humanoid, pose::Act};
use crate::police::Dispatch;
use crate::police::fire::{Gunfire, Shot, Target};
use crate::police::officers::{NeedsWeapon, facing, yaw_to};

/// Les personnes gardent les mains en l'air ce temps (s) après la menace.
const SCARED_SECS: f32 = 6.0;
/// Temps (s) avant l'arrivée des premières voitures : l'alarme est reliée au commissariat.
const ALARM_DELAY: f32 = 14.0;
const ALARM_VOLUME: f32 = 0.6;
const RUN_SPEED: f32 = 4.4;
/// Largeur libre (m) qu'il faut de chaque côté pour courir vers la porte.
const RUN_SIDE: f32 = 0.35;
/// À cette distance (m) de la porte, la personne est sortie.
const OUT_REACH: f32 = 0.6;
/// On ne court pas au ras du tireur (m).
const PLAYER_BERTH: f32 = 1.8;
/// Une personne armée dégaine en ce temps (s), puis tire à cet intervalle.
const DRAW_SECS: f32 = 0.9;
const FIRE_INTERVAL: f32 = 1.5;
const KEEPER_DAMAGE: f32 = 8.0;
/// Dans une petite pièce presque toutes les balles toucheraient : on reste sous ce plafond.
const HIT_CHANCE: (f32, f32) = (0.62, 0.30);
const HIT_FAR: f32 = 12.0;
const KEEPER_HP: f32 = 60.0;
const GUARD_HP: f32 = 80.0;
const MUZZLE_UP: f32 = 1.42;
const MUZZLE_FWD: f32 = 0.6;
/// Une boutique ordinaire sur quatre a une arme sous le comptoir.
const ARMED_SHOP: u64 = 4;

/// L'ambiance de la pièce où est le joueur. Remise à zéro quand il en sort.
#[derive(Resource, Default)]
pub(super) struct Unrest {
    /// Temps (s) avant que les mains redescendent.
    threat: f32,
    /// On a tiré ou frappé ici.
    violence: bool,
    /// Personne ne tient plus la caisse.
    unmanned: bool,
}

impl Unrest {
    /// Plus personne ne sert.
    pub fn closed(&self) -> bool {
        self.violence || self.unmanned
    }

    /// Le comptoir a mieux à faire que vendre : fermé, ou les mains en l'air.
    pub fn at_gunpoint(&self) -> bool {
        self.closed() || self.threat > 0.0
    }
}

/// Une personne d'un intérieur, et ce qu'elle fait quand ça tourne mal.
#[derive(Component, Debug, Clone, Copy, Default)]
pub(super) struct Temper {
    armed: Option<WeaponKind>,
    /// Temps (s) depuis qu'elle a dégainé.
    drawn: Option<f32>,
    cooldown: f32,
    /// Elle court vers la porte (`None` : pas encore décidé).
    runs: Option<bool>,
}

impl Temper {
    /// Un client, ou une personne au guichet : jamais armé.
    pub fn bystander() -> (Self, Health) {
        (Self::default(), Health::full(PED_HP))
    }

    /// La personne à la caisse. `armoury` : elle vend des armes, elle en a une.
    pub fn keeper(armoury: bool, seed: u64) -> (Self, Health) {
        let armed = keeper_weapon(armoury, seed);
        let hp = if armed.is_some() { KEEPER_HP } else { PED_HP };
        (
            Self {
                armed,
                ..Self::default()
            },
            Health::full(hp),
        )
    }

    /// Le vigile de la banque.
    pub fn guard() -> (Self, Health) {
        (
            Self {
                armed: Some(WeaponKind::Pistol),
                ..Self::default()
            },
            Health::full(GUARD_HP),
        )
    }
}

/// L'arme sous le comptoir : toujours un fusil à l'armurerie, parfois un pistolet ailleurs.
fn keeper_weapon(armoury: bool, seed: u64) -> Option<WeaponKind> {
    if armoury {
        Some(WeaponKind::Shotgun)
    } else {
        seed.is_multiple_of(ARMED_SHOP)
            .then_some(WeaponKind::Pistol)
    }
}

/// Ce que fait une personne debout et vivante.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mood {
    AtEase,
    HandsUp,
    Cower,
    Run,
    Fight,
}

fn mood(violence: bool, threat: bool, armed: bool, runs: bool) -> Mood {
    match (violence, armed, runs) {
        (true, true, _) => Mood::Fight,
        (true, false, true) => Mood::Run,
        (true, false, false) => Mood::Cower,
        (false, ..) if threat => Mood::HandsUp,
        _ => Mood::AtEase,
    }
}

/// Chance de toucher le joueur à `dist` mètres : moins de loin, et moins s'il court.
fn keeper_chance(dist: f32, speed: f32) -> f32 {
    let far = (dist / HIT_FAR).clamp(0.0, 1.0);
    let still = HIT_CHANCE.0 + (HIT_CHANCE.1 - HIT_CHANCE.0) * far;
    still / (1.0 + 0.12 * speed)
}

/// Le chemin de `from` à `door` passe-t-il au large de `danger` ? (plan XZ)
fn clear_of(from: Vec2, door: Vec2, danger: Vec2) -> bool {
    let way = door - from;
    let t = ((danger - from).dot(way) / way.length_squared().max(1e-4)).clamp(0.0, 1.0);
    (from + way * t).distance(danger) > PLAYER_BERTH
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Unrest>().add_systems(
        Update,
        (feel, act)
            .chain()
            .after(crate::combat::guns::ShootingSet)
            .in_set(GameSet::Simulation)
            .run_if(in_state(AppState::Playing)),
    );
}

/// Tirs entendus et coups reçus dans la pièce : l'ambiance change, l'alarme part.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn feel(
    mut commands: Commands,
    time: Res<Time>,
    inside: Res<Inside>,
    action: Res<PlayerAction>,
    wanted: Res<WantedLevel>,
    assets: Res<AssetServer>,
    mut dispatch: ResMut<Dispatch>,
    mut unrest: ResMut<Unrest>,
    mut shots: MessageReader<GunShot>,
    mut hits: MessageReader<Damage>,
    mut crimes: MessageWriter<CrimeCommitted>,
    mut people: Query<
        (&mut Health, &mut Humanoid, &Transform, Has<Cashier>),
        (With<InteriorPart>, With<Temper>),
    >,
) {
    let Some(room) = inside.0 else {
        shots.clear();
        *unrest = Unrest::default();
        return;
    };
    let before = unrest.violence;
    for shot in shots.read() {
        // Au stand de tir, un coup de feu n'inquiète personne ; un blessé, si.
        unrest.violence |= shot.pos.distance(ORIGIN) < ROOM_REACH && !inside.range();
    }
    for hit in hits.read() {
        let Ok((mut health, mut person, tf, cashier)) = people.get_mut(hit.target) else {
            continue;
        };
        if health.hp <= 0.0 {
            continue;
        }
        unrest.violence = true;
        let push = hit.dir.normalize_or(Vec2::NEG_Y);
        person.hit(push);
        health.hp = after_hit(health.hp, hit.amount);
        if health.hp > 0.0 {
            continue;
        }
        let ahead = (tf.rotation * Vec3::Z).xz();
        person.act = Act::Down {
            face_down: ahead.dot(push) > 0.0,
        };
        unrest.unmanned |= cashier;
        crimes.write(CrimeCommitted {
            kind: CrimeKind::Murder,
            pos: inside.street(tf.translation),
            alarm: false,
        });
    }
    unrest.threat = if (action.aiming && !inside.range()) || unrest.violence {
        SCARED_SECS
    } else {
        (unrest.threat - time.delta_secs()).max(0.0)
    };
    if unrest.violence && !before && matches!(room.kind, Kind::Shop | Kind::Bank | Kind::Range) {
        commands.spawn((
            AudioPlayer::new(assets.load("sounds/car_alarm.ogg")),
            PlaybackSettings::DESPAWN.with_volume(Volume::Linear(ALARM_VOLUME)),
        ));
        dispatch.call(wanted.stars, ALARM_DELAY);
    }
}

/// Gestes, fuite et riposte. Les clients assis se lèvent d'abord, d'un pas de côté, et se
/// rassoient une fois le danger passé.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn act(
    mut commands: Commands,
    time: Res<Time>,
    inside: Res<Inside>,
    unrest: Res<Unrest>,
    mut wanted: ResMut<WantedLevel>,
    player: Single<(Entity, &Transform, &LinearVelocity, &Health), With<Player>>,
    mut people: Query<
        (
            Entity,
            &mut Humanoid,
            &mut Transform,
            &mut Temper,
            Has<Cashier>,
            Option<&Calm>,
        ),
        (With<InteriorPart>, Without<Player>),
    >,
    spatial: SpatialQuery,
    action: Res<PlayerAction>,
    mut gun: Gunfire,
) {
    let Some(room) = inside.0 else { return };
    let dt = time.delta_secs();
    if unrest.violence && wanted.stars > 0 {
        wanted.seen_timer = 0.0; // la police sait qu'il est dedans : rien ne s'efface
    }
    let (me, body, velocity, health) = *player;
    let at = body.translation.xz();
    let door = world_of(room.size().door()).xz();
    let walls = SpatialQueryFilter::from_mask([GameLayer::Building]);
    let open = |from: Vec3, to: Vec3| {
        let way = to - from;
        Dir3::new(way).is_ok_and(|d| {
            spatial
                .cast_ray(from, d, way.length(), true, &walls)
                .is_none()
        })
    };
    for (entity, mut person, mut place, mut temper, cashier, calm) in &mut people {
        if matches!(person.act, Act::Down { .. }) {
            continue; // à terre : abattu, ou otage couché
        }
        temper.cooldown = (temper.cooldown - dt).max(0.0);
        let here = place.translation;
        if unrest.violence && temper.runs.is_none() {
            // Deux rayons à hauteur de genou, de part et d'autre : pas de meuble sur le chemin.
            let to = Vec3::new(door.x, here.y, door.y);
            let side = (to - here).cross(Vec3::Y).normalize_or(Vec3::X) * RUN_SIDE;
            let knee = Vec3::Y * 0.5;
            let free = [side, -side]
                .into_iter()
                .all(|s| open(here + s + knee, to + s + knee));
            temper.runs = Some(free && !cashier && clear_of(here.xz(), door, at));
        }
        let mood = mood(
            unrest.violence,
            unrest.threat > 0.0,
            temper.armed.is_some(),
            temper.runs == Some(true),
        );
        if mood != Mood::Run
            && let Some([sit, stand]) = calm.and_then(|c| c.seat)
        {
            let goal = if mood == Mood::AtEase { sit } else { stand };
            place.translation += (goal - here).clamp_length_max(RISE_SPEED * dt);
            if place.translation.distance(sit) <= super::STAND_ASIDE / 2.0 {
                person.act = Act::Sit;
                continue;
            }
        }
        person.act = match mood {
            Mood::AtEase if cashier => Act::Talk,
            Mood::AtEase => {
                calm.map_or(
                    Act::Free,
                    |c| {
                        if c.act == Act::Sit { Act::Free } else { c.act }
                    },
                )
            }
            Mood::HandsUp => Act::HandsUp,
            Mood::Cower => Act::Cower,
            Mood::Run => {
                let way = door - here.xz();
                if way.length() < OUT_REACH {
                    commands.entity(entity).despawn();
                    continue;
                }
                let step = way.normalize_or_zero() * RUN_SPEED * dt;
                place.translation += Vec3::new(step.x, 0.0, step.y);
                place.rotation = facing(yaw_to(way));
                Act::Free
            }
            Mood::Fight => {
                let weapon = temper.armed.unwrap_or(WeaponKind::Pistol);
                if temper.drawn.is_none() {
                    commands.entity(entity).insert(NeedsWeapon(weapon));
                }
                let drawn = temper.drawn.unwrap_or(0.0) + dt;
                temper.drawn = Some(drawn);
                let to = at - here.xz();
                place.rotation = facing(yaw_to(to));
                let dir = to.normalize_or(Vec2::NEG_Y);
                let muzzle = here + Vec3::Y * MUZZLE_UP + Vec3::new(dir.x, 0.0, dir.y) * MUZZLE_FWD;
                let ready = drawn >= DRAW_SECS && temper.cooldown <= 0.0 && health.hp > 0.0;
                let chest = if action.crouched { -0.25 } else { 0.4 };
                if ready && open(muzzle, body.translation + Vec3::Y * chest) {
                    temper.cooldown = FIRE_INTERVAL * (0.8 + 0.5 * gun.rng.next_f32());
                    person.kick(0.8);
                    gun.shoot(
                        Shot {
                            muzzle,
                            chance: keeper_chance(to.length(), velocity.xz().length()),
                            damage: KEEPER_DAMAGE,
                            pitch: 0.9,
                        },
                        &Target {
                            entity: me,
                            pos: body.translation,
                            velocity: velocity.0,
                            in_car: false,
                            low: action.crouched,
                        },
                    );
                }
                Act::Aim {
                    long: weapon != WeaponKind::Pistol,
                }
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_runs_or_draws_before_the_first_shot() {
        for armed in [false, true] {
            assert_eq!(mood(false, false, armed, true), Mood::AtEase);
            assert_eq!(mood(false, true, armed, true), Mood::HandsUp);
        }
        assert_eq!(mood(true, true, false, true), Mood::Run);
        assert_eq!(mood(true, true, false, false), Mood::Cower);
        assert_eq!(mood(true, true, true, true), Mood::Fight, "armé : il reste");
    }

    #[test]
    fn the_gun_shop_always_shoots_back_and_few_others_do() {
        assert!((0..50).all(|s| keeper_weapon(true, s).is_some()));
        let armed = (0..400).filter(|s| keeper_weapon(false, *s).is_some());
        assert_eq!(armed.count(), 100);
    }

    #[test]
    fn the_keeper_misses_more_from_afar_and_on_a_running_target() {
        assert!(keeper_chance(2.0, 0.0) > keeper_chance(10.0, 0.0));
        assert!(keeper_chance(4.0, 0.0) > keeper_chance(4.0, 5.0));
        assert!(keeper_chance(0.0, 0.0) < 0.7);
    }

    #[test]
    fn a_client_does_not_run_past_the_shooter() {
        let (from, door) = (Vec2::ZERO, Vec2::new(0.0, 8.0));
        assert!(!clear_of(from, door, Vec2::new(0.5, 4.0)));
        assert!(clear_of(from, door, Vec2::new(4.0, 4.0)));
        assert!(clear_of(from, door, Vec2::new(0.0, -5.0)), "derrière lui");
    }
}
