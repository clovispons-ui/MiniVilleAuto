//! Agents à pied (P43). À 3 étoiles ou plus, une voiture de police qui arrive près du joueur
//! dépose deux agents. Ils s'approchent jusqu'à `STANDOFF` mètres, visent puis tirent (précision,
//! cadence et dégâts dans `rules`). On peut les abattre (ils ont des points de vie et le joueur
//! les touche comme un piéton) ; ils disparaissent quand la recherche s'arrête, quand ils sont
//! trop loin ou quand ils n'ont plus de ligne de vue depuis longtemps.
//!
use std::time::Duration;

use avian3d::prelude::*;
use bevy::audio::Volume;
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;

use super::rules::{
    AIM_DELAY, FIRE_RANGE, OFFICER_DAMAGE, OFFICERS_PER_CAR, STANDOFF, elite, fire_interval,
    hit_chance, officer_hp, should_dismount,
};
use super::{DrivenCar, PoliceAi, line_clear, target_state, xz};
use crate::audio::AudioSettings;
use crate::combat::GunShot;
use crate::combat::guns::{FxAssets, spawn_tracer};
use crate::combat::rules::after_hit;
use crate::core::{
    AppState, Damage, DrivenBy, GameLayer, GameRng, GameSet, Health, Player, VehicleHealth,
    WantedLevel,
};
use crate::interior::Inside;
use crate::player::character::{self, CharacterLibrary};

/// Vitesse de marche (m/s) d'un agent qui s'approche.
const WALK_SPEED: f32 = 3.4;
/// Sans ligne de vue pendant ce temps (s) ou au-delà de cette distance (m), l'agent disparaît.
const LOST_SECS: f32 = 15.0;
const DESPAWN_DIST: f32 = 170.0;
/// Un agent à terre disparaît au bout de ce temps (s).
const CORPSE_SECS: f32 = 8.0;
/// Hauteurs (m) de l'œil et de l'arme d'un agent.
const EYE: f32 = 1.4;
const MUZZLE_FWD: f32 = 0.7;
/// Une balle qui touche une voiture conduite : le joueur protégé par la carrosserie ne prend que
/// cette part des dégâts, la voiture prend `CAR_DAMAGE` points.
const DRIVER_SHARE: f32 = 0.4;
const CAR_DAMAGE: f32 = 4.0;
/// Dispersion (m) d'une balle qui rate, autour de la cible.
const MISS_SPREAD: f32 = 1.8;
/// Anticipation (s) du déplacement du joueur pour le tir des agents.
const SHOT_LEAD_SECS: f32 = 0.35;
const SHOT_VOLUME: f32 = 0.6;
const HEAR_DIST: f32 = 90.0;
const HIT_REACTION_SECS: f32 = 0.45;
#[derive(Component)]
pub(super) struct Officer {
    cooldown: f32,
    aim: f32,
    lost: f32,
    elite: bool,
    /// Temps restant avant de disparaître, une fois à terre.
    down: Option<f32>,
    moving: bool,
    hit_timer: f32,
    animation: OfficerAnimation,
}

#[derive(Component)]
struct OfficerAnimator {
    owner: Entity,
    current: Option<OfficerAnimation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OfficerAnimation {
    Idle,
    Walk,
    Aim,
    Shoot,
    Hit,
    Death,
}

/// Posé sur une voiture de police qui a déjà déposé ses agents.
#[derive(Component)]
pub(super) struct Unloaded;

#[derive(Resource, Default)]
pub(crate) struct OfficerAssets {
    characters: CharacterLibrary,
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(OnEnter(AppState::Playing), setup)
        .add_systems(
            Update,
            (dismount, officer_damage, officer_ai, animate_officers)
                .chain()
                .in_set(GameSet::Ai)
                .run_if(in_state(AppState::Playing)),
        );
}

fn setup(mut commands: Commands, characters: Res<CharacterLibrary>) {
    commands.insert_resource(OfficerAssets {
        characters: characters.clone(),
    });
}

/// Un agent à `pos` (pieds au sol), tourné vers `-Z`.
pub(super) fn spawn_officer(commands: &mut Commands, assets: &OfficerAssets, pos: Vec3, stars: u8) {
    let entity = commands
        .spawn((
            Name::new("Agent de police"),
            Officer {
                cooldown: fire_interval(stars),
                aim: 0.0,
                lost: 0.0,
                elite: elite(stars),
                down: None,
                moving: false,
                hit_timer: 0.0,
                animation: OfficerAnimation::Idle,
            },
            Health::full(officer_hp(stars)),
            DespawnOnExit(AppState::Playing),
            WorldAssetRoot(assets.characters.male.clone()),
            Transform::from_translation(pos),
            Visibility::default(),
        ))
        .id();
    commands.entity(entity).observe(start_officer_animation);
}

/// Trois agents côte à côte à `at` (mise en scène du banc de mesure).
pub(crate) fn bench_squad(commands: &mut Commands, assets: &OfficerAssets, at: Vec3, stars: u8) {
    for k in 0..3 {
        spawn_officer(
            commands,
            assets,
            at + Vec3::new(k as f32 * 2.0, 0.0, -(k as f32)),
            stars,
        );
    }
}

fn start_officer_animation(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    children: Query<&Children>,
    names: Query<&Name>,
    officers: Query<&Officer>,
    assets: Res<OfficerAssets>,
    meshes: Query<&MeshMaterial3d<StandardMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(animator) =
        character::add_animation_targets(ready.entity, &mut commands, &children, &names)
    else {
        error!("Impossible de trouver le squelette Armature d’un agent");
        return;
    };
    let tint = if officers
        .get(ready.entity)
        .is_ok_and(|officer| officer.elite)
    {
        [0.07, 0.075, 0.09]
    } else {
        [0.12, 0.18, 0.34]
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
            warn!("Matériau d’agent absent après le chargement de la scène");
            continue;
        };
        let alpha = material.base_color.alpha();
        material.base_color = Color::srgba(tint[0], tint[1], tint[2], alpha);
        commands
            .entity(entity)
            .insert(MeshMaterial3d(materials.add(material)));
    }
    commands.entity(animator).insert((
        AnimationGraphHandle(assets.characters.graph.clone()),
        AnimationTransitions::new(),
        OfficerAnimator {
            owner: ready.entity,
            current: None,
        },
    ));
}

/// Une voiture de police qui arrive près du joueur à 3 étoiles ou plus dépose ses agents.
#[allow(clippy::type_complexity)] // requête filtrée de Bevy
fn dismount(
    mut commands: Commands,
    wanted: Res<WantedLevel>,
    assets: Option<Res<OfficerAssets>>,
    player: Single<(Entity, &Transform, &LinearVelocity), With<Player>>,
    driven: Query<DrivenCar>,
    cars: Query<(Entity, &Transform, &VehicleHealth), (With<PoliceAi>, Without<Unloaded>)>,
    officers: Query<(), With<Officer>>,
) {
    let Some(assets) = assets else { return };
    if wanted.stars == 0 {
        return;
    }
    let target = xz(target_state(*player, &driven).0);
    let mut count = officers.iter().count();
    for (car, tf, hp) in &cars {
        let dist = xz(tf.translation).distance(target);
        if hp.hp <= 0.0 || !should_dismount(wanted.stars, dist, count) {
            continue;
        }
        commands.entity(car).insert(Unloaded);
        let right = tf.right().with_y(0.0).normalize_or(Vec3::X);
        for k in 0..OFFICERS_PER_CAR {
            let side = if k % 2 == 0 { 1.0 } else { -1.0 };
            let at = (tf.translation + right * side * 1.8).with_y(0.0);
            spawn_officer(&mut commands, &assets, at, wanted.stars);
            count += 1;
        }
    }
}

/// Coups reçus : un agent à 0 PV tombe et disparaîtra.
fn officer_damage(
    mut hits: MessageReader<Damage>,
    mut officers: Query<(&mut Officer, &mut Health)>,
) {
    for hit in hits.read() {
        let Ok((mut officer, mut health)) = officers.get_mut(hit.target) else {
            continue;
        };
        if officer.down.is_some() {
            continue;
        }
        health.hp = after_hit(health.hp, hit.amount);
        if health.hp <= 0.0 {
            officer.down = Some(CORPSE_SECS);
            officer.moving = false;
            officer.animation = OfficerAnimation::Death;
        } else {
            officer.hit_timer = HIT_REACTION_SECS;
            officer.animation = OfficerAnimation::Hit;
        }
    }
}

/// Pas vers `dir` (plan XZ, unitaire) : essaie le cap, puis des écarts de plus en plus grands si
/// un mur gêne. `None` : bloqué de tous côtés.
fn free_heading(spatial: &SpatialQuery, from: Vec3, dir: Vec2, reach: f32) -> Option<Vec2> {
    let filter = SpatialQueryFilter::from_mask(GameLayer::Building);
    [0.0_f32, 50.0, -50.0, 90.0, -90.0]
        .into_iter()
        .find_map(|deg| {
            let d = Vec2::from_angle(deg.to_radians()).rotate(dir);
            let ray = Dir3::new(Vec3::new(d.x, 0.0, d.y)).ok()?;
            spatial
                .cast_ray(from.with_y(0.9), ray, reach, true, &filter)
                .is_none()
                .then_some(d)
        })
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn officer_ai(
    mut commands: Commands,
    time: Res<Time>,
    wanted: Res<WantedLevel>,
    inside: Res<Inside>,
    mut officers: Query<
        (Entity, &mut Transform, &mut Officer),
        (Without<Player>, Without<DrivenBy>),
    >,
    player: Single<(Entity, &Transform, &LinearVelocity), With<Player>>,
    driven: Query<DrivenCar>,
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
    let (target3, velocity) = target_state(*player, &driven);
    let target = xz(target3);
    let speed = xz(velocity).length();
    let in_car = driven.iter().any(|(d, ..)| d.0 == player.0);
    let master = settings.map_or(0.8, |s| s.master);
    for (e, mut tf, mut officer) in &mut officers {
        if wanted.stars == 0 {
            commands.entity(e).despawn();
            continue;
        }
        if let Some(left) = officer.down {
            officer.animation = OfficerAnimation::Death;
            officer.down = Some(left - dt);
            if left - dt <= 0.0 {
                commands.entity(e).despawn();
            }
            continue;
        }
        officer.hit_timer = (officer.hit_timer - dt).max(0.0);
        let pos = xz(tf.translation);
        let to = target - pos;
        let dist = to.length();
        let dir = to.normalize_or(Vec2::NEG_Y);
        // Le modèle glTF regarde vers +Z : on vise donc avec l'arrière (-Z) opposé à la cible.
        tf.look_to(Vec3::new(-dir.x, 0.0, -dir.y), Vec3::Y);
        let eye = tf.translation + Vec3::Y * EYE;
        let sees = inside.0.is_none() && dist <= FIRE_RANGE && line_clear(&spatial, eye, target3);

        officer.moving = false;
        if dist > STANDOFF || !sees {
            let step = WALK_SPEED * dt;
            if let Some(d) = free_heading(&spatial, tf.translation, dir, step + 0.6) {
                tf.translation.x += d.x * step;
                tf.translation.z += d.y * step;
                officer.moving = true;
            }
        }
        if sees {
            officer.aim += dt;
            officer.lost = 0.0;
        } else {
            officer.aim = 0.0;
            officer.lost += dt;
        }
        officer.cooldown = (officer.cooldown - dt).max(0.0);
        if officer.lost > LOST_SECS || dist > DESPAWN_DIST {
            commands.entity(e).despawn();
            continue;
        }
        if !sees || officer.aim < AIM_DELAY || officer.cooldown > 0.0 {
            officer.animation = if officer.hit_timer > 0.0 {
                OfficerAnimation::Hit
            } else if officer.moving {
                OfficerAnimation::Walk
            } else if sees {
                OfficerAnimation::Aim
            } else {
                OfficerAnimation::Idle
            };
            continue;
        }
        officer.animation = OfficerAnimation::Shoot;
        officer.cooldown = fire_interval(wanted.stars);
        let hit = rng.chance(hit_chance(dist, speed, wanted.stars));
        let target_xz = xz(target3);
        let velocity_xz = xz(velocity);
        let lead = super::rules::lead_target(
            [target_xz.x, target_xz.y],
            [velocity_xz.x, velocity_xz.y],
            SHOT_LEAD_SECS,
        );
        let aimed = Vec3::new(lead[0], target3.y, lead[1]) + Vec3::Y * 0.9;
        let shot_dir = (aimed - eye).normalize_or_zero();
        let muzzle = eye + shot_dir * MUZZLE_FWD;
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
                amount: OFFICER_DAMAGE * if in_car { DRIVER_SHARE } else { 1.0 },
                dir,
            });
            if in_car {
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

/// Choisit le clip adapté à l'état de l'agent.
fn animate_officers(
    officers: Query<&Officer>,
    assets: Option<Res<OfficerAssets>>,
    mut animators: Query<(
        &mut AnimationPlayer,
        &mut AnimationTransitions,
        &mut OfficerAnimator,
    )>,
) {
    let Some(assets) = assets else { return };
    for (mut player, mut transitions, mut animator) in &mut animators {
        let Ok(officer) = officers.get(animator.owner) else {
            continue;
        };
        let desired = officer.animation;
        if animator.current == Some(desired) {
            continue;
        }
        let node = match desired {
            OfficerAnimation::Idle => assets.characters.idle,
            OfficerAnimation::Walk => assets.characters.jog,
            OfficerAnimation::Aim => assets.characters.pistol_aim,
            OfficerAnimation::Shoot => assets.characters.pistol_shoot,
            OfficerAnimation::Hit => assets.characters.hit_head,
            OfficerAnimation::Death => assets.characters.death,
        };
        let active = transitions.play(&mut player, node, Duration::from_millis(180));
        if matches!(
            desired,
            OfficerAnimation::Idle | OfficerAnimation::Walk | OfficerAnimation::Aim
        ) {
            active.repeat();
        }
        animator.current = Some(desired);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dismounted_car_drops_the_expected_officers_once() {
        let mut app = App::new();
        app.insert_resource(WantedLevel {
            stars: 3,
            ..default()
        });
        app.insert_resource(OfficerAssets::default());
        app.world_mut().spawn((
            Player,
            Transform::from_xyz(0.0, 0.9, 0.0),
            LinearVelocity::default(),
        ));
        app.world_mut().spawn((
            PoliceAi::default(),
            VehicleHealth::default(),
            Transform::from_xyz(20.0, 0.5, 0.0),
        ));
        app.add_systems(Update, dismount);
        app.update();
        app.update();
        let count = app
            .world_mut()
            .query::<&Officer>()
            .iter(app.world())
            .count();
        assert_eq!(count, OFFICERS_PER_CAR, "deux agents, une seule fois");
    }
}
