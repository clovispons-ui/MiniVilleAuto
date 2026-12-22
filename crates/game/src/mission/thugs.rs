//! Les voyous des missions « éliminer » (P47) : des personnages qui attendent, puis
//! s'approchent du joueur et lui tirent dessus. Le joueur les abat comme les agents de police
//! (ils ont des points de vie) ; l'avancement de la mission les compte (`runner`).

use std::time::Duration;

use avian3d::prelude::*;
use bevy::audio::Volume;
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;

use crate::audio::AudioSettings;
use crate::combat::GunShot;
use crate::combat::guns::{FxAssets, spawn_tracer};
use crate::combat::rules::after_hit;
use crate::core::{AppState, Damage, DrivenBy, GameRng, GameSet, Health, Player, VehicleHealth};
use crate::interior::Inside;
use crate::player::character::{self, CharacterLibrary};
use crate::police::rules::{AIM_DELAY, FIRE_RANGE, OFFICER_DAMAGE, STANDOFF, hit_chance};

const THUG_HP: f32 = 45.0;
const WALK_SPEED: f32 = 3.0;
/// Les voyous restent calmes tant que le joueur est plus loin (m).
const ALERT_DIST: f32 = 38.0;
const FIRE_INTERVAL: f32 = 1.7;
/// Précision calculée comme à 2 étoiles de police.
const ACCURACY_STARS: u8 = 2;
const CORPSE_SECS: f32 = 8.0;
const EYE: f32 = 1.4;
const MUZZLE_FWD: f32 = 0.7;
/// Dans une voiture, le joueur ne prend que cette part des dégâts ; la voiture prend `CAR_DAMAGE`.
const DRIVER_SHARE: f32 = 0.4;
const CAR_DAMAGE: f32 = 4.0;
const MISS_SPREAD: f32 = 1.8;
const SHOT_VOLUME: f32 = 0.6;
const HEAR_DIST: f32 = 90.0;
const HIT_REACTION_SECS: f32 = 0.45;

#[derive(Component)]
pub(super) struct Thug {
    cooldown: f32,
    aim: f32,
    moving: bool,
    hit_timer: f32,
    animation: ThugAnimation,
    /// Temps restant avant de disparaître, une fois à terre.
    down: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ThugAnimation {
    Idle,
    Talking,
    Walk,
    Aim,
    Shoot,
    Hit,
    Death,
}

#[derive(Component)]
struct ThugAnimator {
    owner: Entity,
    current: Option<ThugAnimation>,
}

impl Thug {
    /// Le voyou est hors de combat.
    pub(super) fn is_down(&self) -> bool {
        self.down.is_some()
    }
}

#[derive(Resource)]
pub(crate) struct ThugAssets {
    characters: CharacterLibrary,
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(OnEnter(AppState::Playing), setup)
        .add_systems(
            Update,
            (thug_damage, thug_ai, animate_thugs)
                .chain()
                .in_set(GameSet::Ai)
                .run_if(in_state(AppState::Playing)),
        );
}

fn setup(mut commands: Commands, characters: Res<CharacterLibrary>) {
    commands.insert_resource(ThugAssets {
        characters: characters.clone(),
    });
}

/// Un voyou debout à `pos` (pieds au sol).
pub(crate) fn spawn_thug(commands: &mut Commands, assets: &ThugAssets, pos: Vec3) -> Entity {
    let female = (pos.x.floor() as i32).unsigned_abs().is_multiple_of(2);
    let entity = commands
        .spawn((
            Name::new("Voyou"),
            Thug {
                cooldown: FIRE_INTERVAL,
                aim: 0.0,
                moving: false,
                hit_timer: 0.0,
                animation: ThugAnimation::Talking,
                down: None,
            },
            Health::full(THUG_HP),
            DespawnOnExit(AppState::Playing),
            WorldAssetRoot(character::load_scene(female, &assets.characters)),
            Transform::from_translation(pos),
            Visibility::default(),
        ))
        .id();
    commands.entity(entity).observe(start_thug_animation);
    entity
}

fn start_thug_animation(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    children: Query<&Children>,
    names: Query<&Name>,
    assets: Res<ThugAssets>,
    meshes: Query<&MeshMaterial3d<StandardMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(animator) =
        character::add_animation_targets(ready.entity, &mut commands, &children, &names)
    else {
        error!("Impossible de trouver le squelette Armature d’un voyou");
        return;
    };
    for entity in children.iter_descendants(ready.entity) {
        let Ok(name) = names.get(entity) else {
            continue;
        };
        if !(name.as_str().starts_with("Superhero") || name.as_str().starts_with("SuperHero")) {
            continue;
        }
        let Ok(MeshMaterial3d(original)) = meshes.get(entity) else {
            continue;
        };
        let Some(mut material) = materials.get(original).cloned() else {
            warn!("Matériau d’un voyou absent après le chargement de la scène");
            continue;
        };
        let alpha = material.base_color.alpha();
        material.base_color = Color::srgba(0.48, 0.12, 0.1, alpha);
        commands
            .entity(entity)
            .insert(MeshMaterial3d(materials.add(material)));
    }
    commands.entity(animator).insert((
        AnimationGraphHandle(assets.characters.graph.clone()),
        AnimationTransitions::new(),
        ThugAnimator {
            owner: ready.entity,
            current: None,
        },
    ));
}

/// Un voyou à 0 PV tombe à plat et disparaîtra.
fn thug_damage(mut hits: MessageReader<Damage>, mut thugs: Query<(&mut Thug, &mut Health)>) {
    for hit in hits.read() {
        let Ok((mut thug, mut health)) = thugs.get_mut(hit.target) else {
            continue;
        };
        if thug.down.is_some() {
            continue;
        }
        health.hp = after_hit(health.hp, hit.amount);
        if health.hp <= 0.0 {
            thug.down = Some(CORPSE_SECS);
            thug.moving = false;
            thug.animation = ThugAnimation::Death;
        } else {
            thug.hit_timer = HIT_REACTION_SECS;
            thug.animation = ThugAnimation::Hit;
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn thug_ai(
    mut commands: Commands,
    time: Res<Time>,
    inside: Res<Inside>,
    mut thugs: Query<(Entity, &mut Transform, &mut Thug), (Without<Player>, Without<DrivenBy>)>,
    player: Single<(Entity, &Transform, &LinearVelocity), With<Player>>,
    cars: Query<(&DrivenBy, &Transform, &LinearVelocity), Without<Thug>>,
    mut car_hp: Query<&mut VehicleHealth, With<DrivenBy>>,
    spatial: SpatialQuery,
    mut rng: ResMut<GameRng>,
    fx: Option<Res<FxAssets>>,
    assets: Res<AssetServer>,
    settings: Option<Res<AudioSettings>>,
    mut damage: MessageWriter<Damage>,
    mut shots: MessageWriter<GunShot>,
) {
    let dt = time.delta_secs();
    let in_car = cars.iter().find(|(d, ..)| d.0 == player.0);
    let (target3, velocity) = in_car.map_or((player.1.translation, player.2.0), |(_, t, v)| {
        (t.translation, v.0)
    });
    let target = Vec2::new(target3.x, target3.z);
    let speed = Vec2::new(velocity.x, velocity.z).length();
    let master = settings.map_or(0.8, |s| s.master);
    for (e, mut tf, mut thug) in &mut thugs {
        if let Some(left) = thug.down {
            thug.animation = ThugAnimation::Death;
            thug.down = Some(left - dt);
            if left - dt <= 0.0 {
                commands.entity(e).despawn();
            }
            continue;
        }
        thug.hit_timer = (thug.hit_timer - dt).max(0.0);
        thug.moving = false;
        let pos = Vec2::new(tf.translation.x, tf.translation.z);
        let to = target - pos;
        let dist = to.length();
        if dist > ALERT_DIST || inside.0.is_some() {
            thug.aim = 0.0;
            thug.animation = if thug.hit_timer > 0.0 {
                ThugAnimation::Hit
            } else {
                ThugAnimation::Talking
            };
            continue;
        }
        let dir = to.normalize_or(Vec2::NEG_Y);
        // Le modèle glTF regarde vers +Z : on vise donc avec l'arrière (-Z) opposé à la cible.
        tf.look_to(Vec3::new(-dir.x, 0.0, -dir.y), Vec3::Y);
        let eye = tf.translation + Vec3::Y * EYE;
        let sees = dist <= FIRE_RANGE && crate::police::sees(&spatial, eye, target3);
        if dist > STANDOFF || !sees {
            let step = WALK_SPEED * dt;
            let ahead = Dir3::new(Vec3::new(dir.x, 0.0, dir.y)).ok();
            let blocked = ahead.is_some_and(|d| {
                let filter = SpatialQueryFilter::from_mask(crate::core::GameLayer::Building);
                spatial
                    .cast_ray(tf.translation.with_y(0.9), d, step + 0.6, true, &filter)
                    .is_some()
            });
            if !blocked {
                tf.translation.x += dir.x * step;
                tf.translation.z += dir.y * step;
                thug.moving = true;
            }
        }

        if sees {
            thug.aim += dt;
        } else {
            thug.aim = 0.0;
        }
        thug.cooldown = (thug.cooldown - dt).max(0.0);
        if !sees || thug.aim < AIM_DELAY || thug.cooldown > 0.0 {
            thug.animation = if thug.hit_timer > 0.0 {
                ThugAnimation::Hit
            } else if thug.moving {
                ThugAnimation::Walk
            } else if sees {
                ThugAnimation::Aim
            } else {
                ThugAnimation::Idle
            };
            continue;
        }
        thug.animation = ThugAnimation::Shoot;
        thug.cooldown = FIRE_INTERVAL;
        let hit = rng.chance(hit_chance(dist, speed, ACCURACY_STARS));
        let muzzle = eye + Vec3::new(dir.x, 0.0, dir.y) * MUZZLE_FWD;
        let aimed = target3 + Vec3::Y * 0.9;
        let end = if hit {
            aimed
        } else {
            let side = Vec3::new(-dir.y, 0.0, dir.x);
            aimed + side * (rng.next_f32() * 2.0 - 1.0) * MISS_SPREAD
        };
        if let Some(fx) = &fx {
            spawn_tracer(&mut commands, fx, muzzle, end);
        }
        if hit {
            damage.write(Damage {
                target: player.0,
                amount: OFFICER_DAMAGE * if in_car.is_some() { DRIVER_SHARE } else { 1.0 },
                dir,
            });
            if in_car.is_some() {
                for mut hp in &mut car_hp {
                    hp.hp = (hp.hp - CAR_DAMAGE).max(0.0);
                }
            }
        }
        shots.write(GunShot { pos: muzzle });
        let volume = SHOT_VOLUME * master * (1.0 - dist / HEAR_DIST).clamp(0.0, 1.0);
        commands.spawn((
            AudioPlayer::new(assets.load("sounds/shot_pistol.ogg")),
            PlaybackSettings::DESPAWN
                .with_volume(Volume::Linear(volume))
                .with_speed(0.9 + 0.2 * rng.next_f32()),
        ));
    }
}

fn animate_thugs(
    thugs: Query<&Thug>,
    assets: Option<Res<ThugAssets>>,
    mut animators: Query<(
        &mut AnimationPlayer,
        &mut AnimationTransitions,
        &mut ThugAnimator,
    )>,
) {
    let Some(assets) = assets else { return };
    for (mut player, mut transitions, mut animator) in &mut animators {
        let Ok(thug) = thugs.get(animator.owner) else {
            continue;
        };
        let desired = thug.animation;
        if animator.current == Some(desired) {
            continue;
        }
        let node = match desired {
            ThugAnimation::Idle => assets.characters.idle,
            ThugAnimation::Talking => assets.characters.talking,
            ThugAnimation::Walk => assets.characters.jog,
            ThugAnimation::Aim => assets.characters.pistol_aim,
            ThugAnimation::Shoot => assets.characters.pistol_shoot,
            ThugAnimation::Hit => assets.characters.hit_chest,
            ThugAnimation::Death => assets.characters.death,
        };
        let active = transitions.play(&mut player, node, Duration::from_millis(180));
        if matches!(
            desired,
            ThugAnimation::Idle | ThugAnimation::Talking | ThugAnimation::Walk | ThugAnimation::Aim
        ) {
            active.repeat();
        }
        animator.current = Some(desired);
    }
}
