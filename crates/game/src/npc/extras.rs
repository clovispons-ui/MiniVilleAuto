//! Figurants des lieux à étage (hors plan) : aérogare, cabine d'un avion de ligne.
//!
//! Les passants (`Ped`) marchent sur un plan 2D, au sol. Ceux-ci ont une vraie hauteur : ils
//! tiennent un poste ou font les cent pas sur un trajet donné, et réagissent comme les autres —
//! mains en l'air devant une arme, fuite ou bras sur la tête au premier tir. Les agents de sûreté
//! armés ripostent.
//!
//! Un lieu est une `Stage` : la liste des rôles. Seuls ceux qui sont près du joueur existent.

use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::prelude::*;

use super::alert::Alerts;
use super::rules::aimed_at;
use crate::airfield::TerminalLevels;
use crate::combat::GunShot;
use crate::combat::model::WeaponKind;
use crate::combat::rules::{PED_HP, after_hit};
use crate::core::{
    AppState, CrimeCommitted, CrimeKind, Damage, DrivenBy, GameLayer, GameRng, GameSet, Health,
    Player, PlayerAction, PlayerMode,
};
use crate::player::OrbitCamera;
use crate::player::logic::ease_angle;
use crate::player::rig::{Humanoid, RigFactory, look::Look, pose::Act};
use crate::police::fire::{Gunfire, Shot, Target};
use crate::police::officers::{NeedsWeapon, facing, yaw_to};
use crate::traffic::rules::closest;

/// Un rôle est joué à moins de cette distance (m) du joueur, et s'arrête un peu plus loin.
const SHOW: f32 = 62.0;
const HIDE: f32 = 78.0;
/// Créations par image : l'arrivée dans l'aérogare ne fait pas d'à-coup.
const PER_FRAME: usize = 2;
/// Une place vidée par un drame ne se regarnit que quand le joueur est à cette distance (m).
const RECAST: f32 = 120.0;

const WALK_SPEED: f32 = 1.25;
const RUN_SPEED: f32 = 4.4;
const TURN_RATE: f32 = 8.0;
/// Pause à chaque bout du trajet (s).
const PAUSE: (f32, f32) = (2.0, 9.0);
/// Un tir s'entend jusqu'ici (m) ; la peur dure ce temps (s).
const HEARING: f32 = 45.0;
const FEAR_SECS: f32 = 16.0;
/// Un tir à moins de cette distance (m) : on se couche au lieu de courir.
const TOO_CLOSE: f32 = 5.0;
/// Mise en joue : portée (m), demi-angle (rad), et temps (s) les mains en l'air.
const GUN_RANGE: f32 = 13.0;
const GUN_ANGLE: f32 = 0.16;
const SURRENDER_SECS: f32 = 2.5;
/// Longueur (m) du rayon qui cherche une voie libre, et sa hauteur au-dessus des pieds.
const PROBE: f32 = 1.3;
const KNEE: f32 = 0.55;

const GUARD_HP: f32 = 100.0;
const GUARD_RANGE: f32 = 38.0;
const GUARD_STANDOFF: f32 = 9.0;
const GUARD_DRAW: f32 = 0.9;
const GUARD_EVERY: f32 = 1.1;
const GUARD_DAMAGE: f32 = 9.0;
const GUARD_SPEED: f32 = 3.6;
/// Colère (s) d'un agent après la dernière provocation.
const GUARD_ANGER: f32 = 25.0;

/// Ce que quelqu'un vient faire ici.
#[derive(Debug, Clone)]
pub(crate) struct Role {
    /// Ses pieds (monde).
    pub at: Vec3,
    /// Où il regarde.
    pub face: Vec2,
    pub act: Act,
    pub look: Look,
    /// Il fait l'aller-retour jusqu'ici, sans quitter son étage.
    pub walk_to: Option<Vec3>,
    pub armed: Option<WeaponKind>,
    /// Pas la place de courir (cabine d'avion).
    pub cramped: bool,
}

impl Role {
    /// Quelqu'un à sa place, sans arme.
    pub fn new(at: Vec3, face: Vec2, act: Act, look: Look) -> Self {
        Self {
            at,
            face,
            act,
            look,
            walk_to: None,
            armed: None,
            cramped: false,
        }
    }
}

/// À plus de ça (m) de l'aller-retour qu'il fait, un figurant l'a quitté.
const ASTRAY: f32 = 0.5;

/// Un lieu et ses rôles.
#[derive(Component)]
pub(crate) struct Stage {
    roles: Vec<Role>,
    /// Qui tient le rôle ; `Gone` : tué ou enfui.
    cast: Vec<Slot>,
    /// Temps (s) pendant lequel les agents armés en veulent au joueur.
    pub anger: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Slot {
    Free,
    Played(Entity),
    Gone,
}

impl Stage {
    pub fn new(roles: Vec<Role>) -> Self {
        Self {
            cast: vec![Slot::Free; roles.len()],
            roles,
            anger: 0.0,
        }
    }

    /// Les agents armés ouvrent le feu à vue.
    pub fn provoke(&mut self) {
        self.anger = GUARD_ANGER;
    }

    /// Ceux qui jouent en ce moment.
    pub fn players(&self) -> impl Iterator<Item = Entity> {
        self.cast.iter().filter_map(|s| match s {
            Slot::Played(e) => Some(*e),
            _ => None,
        })
    }
}

/// Un figurant présent.
#[derive(Component)]
pub(crate) struct Extra {
    stage: Entity,
    index: usize,
    yaw: f32,
    /// Côté essayé d'abord pour contourner un obstacle.
    side: f32,
    /// Peur restante (s), et de quoi.
    fear: f32,
    danger: Vec2,
    /// Il s'accroupit au lieu de courir.
    freezes: bool,
    surrender: f32,
    /// Vers `walk_to` (vrai) ou vers son poste ; pause restante (s).
    outward: bool,
    pause: f32,
    drawn: Option<f32>,
    cooldown: f32,
    down: bool,
}

/// Nouvelle partie : les figurants sont partis avec la précédente, leurs rôles sont libres.
fn recast(mut stages: Query<&mut Stage>) {
    for mut stage in &mut stages {
        stage.cast.fill(Slot::Free);
        stage.anger = 0.0;
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(OnEnter(AppState::Playing), recast);
    app.add_systems(
        Update,
        (cast_roles, get_hurt, get_scared, play)
            .chain()
            .in_set(GameSet::Simulation)
            .after(crate::combat::guns::ShootingSet)
            .run_if(in_state(AppState::Playing)),
    );
}

/// Ce que fait un figurant debout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mood {
    Routine,
    HandsUp,
    Cower,
    Run,
    Fight,
}

fn mood(armed: bool, angry: bool, fear: bool, freezes: bool, surrender: bool) -> Mood {
    match (armed, angry) {
        (true, true) => Mood::Fight,
        _ if armed => Mood::Routine,
        _ if fear && freezes => Mood::Cower,
        _ if fear => Mood::Run,
        _ if surrender => Mood::HandsUp,
        _ => Mood::Routine,
    }
}

/// Fait entrer en scène ceux qui sont près du joueur, et sortir ceux qui en sont loin.
fn cast_roles(
    mut commands: Commands,
    mut stages: Query<(Entity, &mut Stage)>,
    player: Single<(Entity, &Transform), With<Player>>,
    rides: Query<(&DrivenBy, &Transform), Without<Player>>,
    extras: Query<&Extra>,
    mut people: RigFactory,
    mut rng: ResMut<GameRng>,
) {
    // Au volant, son corps reste là où il est monté : ce qui compte est ce qu'il conduit.
    let me = rides
        .iter()
        .find(|(d, _)| d.0 == player.0)
        .map_or(player.1, |(_, t)| t)
        .translation;
    let mut left = PER_FRAME;
    for (id, mut stage) in &mut stages {
        let stage = &mut *stage;
        for (i, (role, slot)) in stage.roles.iter().zip(&mut stage.cast).enumerate() {
            let gap = role.at.distance(me);
            match *slot {
                Slot::Gone if gap > RECAST => *slot = Slot::Free,
                Slot::Played(e) if gap > HIDE => {
                    let hurt = extras.get(e).is_ok_and(|x| x.down);
                    commands.entity(e).despawn();
                    *slot = if hurt { Slot::Gone } else { Slot::Free };
                }
                Slot::Free if gap < SHOW && left > 0 => {
                    left -= 1;
                    *slot = Slot::Played(enter(&mut commands, &mut people, id, i, role, &mut rng));
                }
                _ => {}
            }
        }
    }
}

fn enter(
    commands: &mut Commands,
    people: &mut RigFactory,
    stage: Entity,
    index: usize,
    role: &Role,
    rng: &mut GameRng,
) -> Entity {
    let yaw = yaw_to(role.face);
    let e = people.spawn(
        commands,
        role.look,
        (index as f32 * 0.618).fract(),
        Transform::from_translation(role.at).with_rotation(facing(yaw)),
    );
    let hp = if role.armed.is_some() {
        GUARD_HP
    } else {
        PED_HP
    };
    commands.entity(e).insert((
        Name::new("Figurant"),
        Extra {
            stage,
            index,
            yaw,
            side: if rng.0.chance(0.5) { 1.0 } else { -1.0 },
            fear: 0.0,
            danger: Vec2::ZERO,
            freezes: role.cramped,
            surrender: 0.0,
            outward: true,
            pause: rng.0.next_f32() * PAUSE.1,
            drawn: None,
            cooldown: 0.0,
            down: false,
        },
        Health::full(hp),
        DespawnOnExit(AppState::Playing),
    ));
    if let Some(weapon) = role.armed {
        commands.entity(e).insert(NeedsWeapon(weapon));
    }
    e
}

/// Coups reçus : peur, colère des agents, mort.
fn get_hurt(
    mut hits: MessageReader<Damage>,
    mut stages: Query<&mut Stage>,
    mut extras: Query<(&mut Extra, &mut Health, &mut Humanoid, &Transform)>,
    mut crimes: MessageWriter<CrimeCommitted>,
) {
    for hit in hits.read() {
        let Ok((mut extra, mut health, mut person, tf)) = extras.get_mut(hit.target) else {
            continue;
        };
        if extra.down {
            continue;
        }
        let push = hit.dir.normalize_or(Vec2::NEG_Y);
        person.hit(push);
        health.hp = after_hit(health.hp, hit.amount);
        extra.fear = FEAR_SECS;
        extra.danger = tf.translation.xz() - push * 2.0;
        let armed = if let Ok(mut stage) = stages.get_mut(extra.stage) {
            stage.provoke();
            stage.roles[extra.index].armed.is_some()
        } else {
            false
        };
        if health.hp > 0.0 {
            continue;
        }
        extra.down = true;
        let ahead = Vec2::new(-extra.yaw.sin(), -extra.yaw.cos());
        person.act = Act::Down {
            face_down: ahead.dot(push) > 0.0,
        };
        crimes.write(CrimeCommitted {
            kind: if armed {
                CrimeKind::OfficerDown
            } else {
                CrimeKind::Murder
            },
            pos: tf.translation,
            alarm: false,
        });
    }
}

/// Coups de feu entendus et armes pointées.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn get_scared(
    mut shots: MessageReader<GunShot>,
    alerts: Res<Alerts>,
    action: Res<PlayerAction>,
    mode: Res<State<PlayerMode>>,
    cam: Res<OrbitCamera>,
    player: Single<&Transform, With<Player>>,
    mut stages: Query<&mut Stage>,
    mut extras: Query<(&mut Extra, &Transform)>,
    mut rng: ResMut<GameRng>,
) {
    let me = player.translation;
    let mut scare = |extra: &mut Extra, at: Vec3, from: Vec2, cramped: bool| {
        if extra.fear <= 0.0 {
            let near = at.xz().distance(from) < TOO_CLOSE;
            extra.freezes = cramped || rng.0.chance(if near { 0.8 } else { 0.25 });
        }
        extra.fear = FEAR_SECS;
        extra.danger = from;
    };
    let shots: Vec<Vec3> = shots.read().map(|s| s.pos).collect();
    let aiming = action.aiming && *mode.get() == PlayerMode::OnFoot;
    let aim = Vec2::new(-cam.yaw.sin(), -cam.yaw.cos());
    for (mut extra, tf) in &mut extras {
        let extra = &mut *extra;
        let at = tf.translation;
        let Ok(mut stage) = stages.get_mut(extra.stage) else {
            continue;
        };
        let cramped = stage.roles[extra.index].cramped;
        if let Some(shot) = shots.iter().find(|s| s.distance(at) < HEARING) {
            scare(extra, at, shot.xz(), cramped);
            // Le joueur tire dans un lieu gardé : les agents l'ont vu.
            if shot.distance(me) < 2.5 {
                stage.provoke();
            }
        } else if let Some(alert) = alerts.around(at.xz(), 0.0)
            && extra.fear <= 0.0
        {
            scare(extra, at, alert.danger.at, cramped);
        }
        let level = (at.y - (me.y - crate::player::HEIGHT / 2.0)).abs() < 1.2;
        if aiming && level && aimed_at(me.xz(), aim, at.xz(), GUN_RANGE, GUN_ANGLE) {
            extra.surrender = SURRENDER_SECS;
            extra.danger = me.xz();
        }
    }
}

/// Gestes, pas, fuite, riposte.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn play(
    time: Res<Time>,
    mut stages: Query<(Entity, &mut Stage)>,
    player: Single<(Entity, &Transform, &Health), With<Player>>,
    mut extras: Query<(&mut Extra, &mut Transform, &mut Humanoid), Without<Player>>,
    levels: Option<Res<TerminalLevels>>,
    spatial: SpatialQuery,
    (action, mode): (Res<PlayerAction>, Res<State<PlayerMode>>),
    velocity: Query<&avian3d::prelude::LinearVelocity, With<Player>>,
    mut gun: Gunfire,
) {
    let dt = time.delta_secs();
    let (me, body, health) = *player;
    let speed = velocity.single().map_or(Vec3::ZERO, |v| v.0);
    for (_, mut stage) in &mut stages {
        if stage.anger > 0.0 {
            stage.anger = (stage.anger - dt).max(0.0);
        }
    }
    let walls = SpatialQueryFilter::from_mask([GameLayer::Building]);
    for (mut extra, mut tf, mut person) in &mut extras {
        let extra = &mut *extra;
        if extra.down {
            continue;
        }
        let Ok((_, stage)) = stages.get(extra.stage) else {
            continue;
        };
        let role = &stage.roles[extra.index];
        for t in [&mut extra.fear, &mut extra.surrender, &mut extra.cooldown] {
            *t = (*t - dt).max(0.0);
        }
        let here = tf.translation;
        let to_me = body.translation - Vec3::Y * (crate::player::HEIGHT / 2.0) - here;
        // Parti en voiture ou en avion, il n'est plus là où il est monté.
        let near =
            *mode.get() == PlayerMode::OnFoot && to_me.length() < GUARD_RANGE && health.hp > 0.0;
        let mood = mood(
            role.armed.is_some(),
            stage.anger > 0.0 && near,
            extra.fear > 0.0,
            extra.freezes,
            extra.surrender > 0.0,
        );
        // Voie libre à hauteur de genou, dans une direction ou de part et d'autre.
        let open = |dir: Vec2| {
            let from = here + Vec3::Y * KNEE;
            [0.0_f32, 40.0, -40.0, 80.0, -80.0, 120.0, -120.0]
                .into_iter()
                .map(|deg| Vec2::from_angle(deg.to_radians() * extra.side).rotate(dir))
                .find(|d| {
                    Dir3::new(Vec3::new(d.x, 0.0, d.y))
                        .is_ok_and(|r| spatial.cast_ray(from, r, PROBE, true, &walls).is_none())
                })
        };
        let mut step = Vec2::ZERO;
        let mut look = role.face;
        person.act = match mood {
            Mood::Routine => {
                if let Some(end) = role.walk_to {
                    let goal = if extra.outward { end } else { role.at };
                    let way = (goal - here).xz();
                    if way.length() < 0.25 {
                        tf.translation.y = goal.y; // il a pu fuir à un autre étage
                        extra.pause -= dt;
                        if extra.pause <= 0.0 {
                            extra.outward = !extra.outward;
                            extra.pause = PAUSE.0 + (PAUSE.1 - PAUSE.0) * gun.rng.next_f32();
                        }
                        role.act
                    } else {
                        // Loin de sa ronde (il a eu peur), il contourne les murs pour y revenir.
                        let beat = closest(role.at.xz(), end.xz(), here.xz());
                        let mut dir = way.normalize();
                        if beat.distance(here.xz()) > ASTRAY {
                            dir = open(dir).unwrap_or(dir);
                        }
                        step = dir * WALK_SPEED.min(way.length() / dt.max(1e-3));
                        look = dir;
                        if role.armed.is_some() {
                            Act::Carry
                        } else {
                            Act::Free
                        }
                    }
                } else {
                    // Revenu de sa frayeur : il reprend sa place.
                    let back = (role.at - here).xz();
                    if back.length() > 0.3
                        && let Some(d) = open(back.normalize())
                    {
                        step = d * WALK_SPEED;
                        look = d;
                        Act::Free
                    } else {
                        role.act
                    }
                }
            }
            Mood::HandsUp => {
                look = extra.danger - here.xz();
                Act::HandsUp
            }
            Mood::Cower => Act::Cower,
            Mood::Run => {
                let away = (here.xz() - extra.danger).normalize_or(role.face);
                if here.xz().distance(extra.danger) > HEARING {
                    Act::Cower
                } else if let Some(d) = open(away) {
                    step = d * RUN_SPEED;
                    look = d;
                    Act::Free
                } else {
                    extra.side = -extra.side;
                    extra.freezes = true;
                    Act::Cower
                }
            }
            Mood::Fight => {
                let weapon = role.armed.unwrap_or(WeaponKind::Pistol);
                let drawn = extra.drawn.unwrap_or(0.0) + dt;
                extra.drawn = Some(drawn);
                let flat = to_me.xz();
                look = flat;
                let dir = flat.normalize_or(Vec2::NEG_Y);
                let muzzle = here + Vec3::new(dir.x * 0.6, 1.42, dir.y * 0.6);
                let chest = body.translation + Vec3::Y * if action.crouched { -0.25 } else { 0.4 };
                let sees = Dir3::new(chest - muzzle).is_ok_and(|r| {
                    let far = muzzle.distance(chest);
                    spatial.cast_ray(muzzle, r, far, true, &walls).is_none()
                });
                if (!sees || flat.length() > GUARD_STANDOFF)
                    && !role.cramped
                    && let Some(d) = open(dir)
                {
                    step = d * GUARD_SPEED;
                }
                if sees && drawn >= GUARD_DRAW && extra.cooldown <= 0.0 {
                    extra.cooldown = GUARD_EVERY * (0.8 + 0.5 * gun.rng.next_f32());
                    person.kick(0.8);
                    gun.shoot(
                        Shot {
                            muzzle,
                            chance: guard_chance(to_me.length(), speed.xz().length()),
                            damage: GUARD_DAMAGE,
                            pitch: 1.0,
                        },
                        &Target {
                            entity: me,
                            pos: body.translation,
                            velocity: speed,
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
        if mood != Mood::Fight {
            extra.drawn = None;
        }
        tf.translation.x += step.x * dt;
        tf.translation.z += step.y * dt;
        if step != Vec2::ZERO && !role.cramped {
            // Escaliers et planchers : le même étage que celui qu'il avait, à la marche près.
            let floor = levels
                .as_ref()
                .and_then(|l| l.floor(here.y, tf.translation.xz()));
            tf.translation.y = floor.unwrap_or(role.at.y);
        }
        if look != Vec2::ZERO {
            extra.yaw = ease_angle(extra.yaw, yaw_to(look), TURN_RATE, dt);
            tf.rotation = facing(extra.yaw);
        }
    }
}

/// Chance de toucher le joueur à `dist` mètres, à `speed` m/s.
fn guard_chance(dist: f32, speed: f32) -> f32 {
    let far = (dist / GUARD_RANGE).clamp(0.0, 1.0);
    (0.6 - 0.45 * far) / (1.0 + 0.10 * speed)
}

/// Un lieu disparaît : tous ses figurants aussi.
pub(crate) fn close_stage(commands: &mut Commands, id: Entity, stage: &Stage) {
    for e in stage.players() {
        commands.entity(e).try_despawn();
    }
    commands.entity(id).despawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn travellers_give_up_or_flee_and_guards_shoot_back() {
        let calm = mood(false, true, false, false, false);
        assert_eq!(calm, Mood::Routine, "la colère ne concerne que les agents");
        assert_eq!(mood(false, false, false, false, true), Mood::HandsUp);
        assert_eq!(mood(false, false, true, false, true), Mood::Run);
        assert_eq!(mood(false, false, true, true, true), Mood::Cower);
        assert_eq!(mood(true, true, true, true, true), Mood::Fight);
        assert_eq!(mood(true, false, true, true, true), Mood::Routine);
    }

    #[test]
    fn a_guard_misses_more_from_afar_and_on_the_run() {
        assert!(guard_chance(3.0, 0.0) > guard_chance(20.0, 0.0));
        assert!(guard_chance(8.0, 0.0) > guard_chance(8.0, 6.0));
        assert!((0.05..0.65).contains(&guard_chance(GUARD_RANGE, 6.4)));
    }
}
