//! Hélicoptère de la police (P44). À 4 étoiles ou plus, il arrive de loin, tourne autour du
//! joueur à `ALTITUDE` m, l'éclaire d'un projecteur (spot sans ombre) et, à 5
//! étoiles, un tireur ouvre le feu depuis la cabine. Il voit le joueur à
//! travers les bâtiments tant qu'il est à moins de `SIGHT` m : on ne le sème qu'en entrant dans un
//! intérieur ou en le distançant. Perdu de vue, il tourne au-dessus de la dernière position
//! connue, sur une orbite plus large. Il est fait de boîtes (pas de modèle) ; le rotor tourne.

use bevy::prelude::*;

use super::custody::Custody;
use super::fire::{Gunfire, Shot};
use super::rules::response;
use super::{DrivenCar, SearchZone, Situation, target_state, xz};
use crate::core::{AppState, DrivenBy, GameRng, GameSet, Player, WantedLevel};
use avian3d::prelude::{LinearVelocity, SpatialQuery};

/// Altitude de vol (m), vitesse (m/s), rayon et vitesse angulaire (rad/s) de l'orbite.
const ALTITUDE: f32 = 26.0;
const SPEED: f32 = 26.0;
const ORBIT_RADIUS: f32 = 30.0;
/// Orbite de recherche (m), quand plus personne ne voit le joueur.
const SEARCH_ORBIT: f32 = 55.0;
const ORBIT_RATE: f32 = 0.3;
/// Il arrive de cette distance (m) ; il voit le joueur à moins de `SIGHT` m (plan horizontal).
const ARRIVAL_DIST: f32 = 240.0;
pub(super) const SIGHT: f32 = 75.0;
/// Tireur embarqué : portée (m), délai entre deux balles (s), chance de toucher un joueur
/// immobile et dégâts.
const SNIPER_RANGE: f32 = 45.0;
const SNIPER_EVERY: f32 = 2.4;
const SNIPER_CHANCE: f32 = 0.45;
const SNIPER_DAMAGE: f32 = 12.0;
/// Vitesse de rotation du rotor (rad/s).
const ROTOR_RATE: f32 = 30.0;
/// Le projecteur : puissance (lumens), portée (m) et demi-angle du cône (rad).
const LIGHT_POWER: f32 = 6_000_000.0;
const LIGHT_RANGE: f32 = 70.0;
const LIGHT_ANGLE: f32 = 0.2;

#[derive(Component)]
pub(super) struct Helicopter {
    /// Angle (rad) du point de l'orbite visé.
    angle: f32,
}

#[derive(Component)]
struct Rotor;

#[derive(Component)]
struct Searchlight;

#[derive(Resource)]
struct HeliAssets {
    cube: Handle<Mesh>,
    body: Handle<StandardMaterial>,
    glass: Handle<StandardMaterial>,
    blade: Handle<StandardMaterial>,
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(OnEnter(AppState::Playing), setup)
        .add_systems(
            Update,
            (fly, snipe, spin_rotors)
                .chain()
                .in_set(GameSet::Ai)
                .run_if(in_state(AppState::Playing)),
        );
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut mat = |c: Color| {
        materials.add(StandardMaterial {
            base_color: c,
            perceptual_roughness: 0.6,
            ..default()
        })
    };
    commands.insert_resource(HeliAssets {
        cube: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        body: mat(Color::srgb(0.08, 0.1, 0.22)),
        glass: mat(Color::srgb(0.35, 0.5, 0.65)),
        blade: mat(Color::srgb(0.05, 0.05, 0.06)),
    });
}

/// Un hélicoptère à `pos`, nez vers `-Z` : cabine, vitre, poutre de queue, rotor et projecteur.
fn spawn_heli(commands: &mut Commands, a: &HeliAssets, pos: Vec3, angle: f32) {
    let part = |mat: &Handle<StandardMaterial>, c: Vec3, size: Vec3| {
        (
            Mesh3d(a.cube.clone()),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation(c).with_scale(size),
        )
    };
    commands.spawn((
        Name::new("Hélicoptère de police"),
        Helicopter { angle },
        DespawnOnExit(AppState::Playing),
        Transform::from_translation(pos),
        Visibility::default(),
        children![
            part(&a.body, Vec3::ZERO, Vec3::new(2.2, 2.0, 4.6)),
            part(
                &a.glass,
                Vec3::new(0.0, 0.25, -2.0),
                Vec3::new(1.9, 1.2, 1.2)
            ),
            part(&a.body, Vec3::new(0.0, 0.3, 4.2), Vec3::new(0.5, 0.6, 4.4)),
            part(&a.body, Vec3::new(0.0, 0.9, 6.2), Vec3::new(0.1, 1.4, 0.8)),
            // Mât et rotor principal (deux pales en croix, qui tournent ensemble).
            part(
                &a.body,
                Vec3::new(0.0, 1.2, 0.0),
                Vec3::new(0.25, 0.5, 0.25)
            ),
            (
                Rotor,
                Transform::from_xyz(0.0, 1.5, 0.0),
                Visibility::default(),
                children![
                    part(&a.blade, Vec3::ZERO, Vec3::new(9.0, 0.05, 0.35)),
                    part(&a.blade, Vec3::ZERO, Vec3::new(0.35, 0.05, 9.0)),
                ],
            ),
            (
                Searchlight,
                Transform::from_xyz(0.0, -1.1, -1.0),
                SpotLight {
                    color: Color::srgb(1.0, 0.97, 0.88),
                    intensity: LIGHT_POWER,
                    range: LIGHT_RANGE,
                    radius: 0.2,
                    shadow_maps_enabled: false,
                    inner_angle: LIGHT_ANGLE * 0.4,
                    outer_angle: LIGHT_ANGLE,
                    ..default()
                },
            ),
        ],
    ));
}

/// Position visée sur l'orbite de rayon `radius` autour de `center` pour l'angle `angle`.
fn orbit_point(center: Vec2, angle: f32, radius: f32) -> Vec2 {
    center + Vec2::from_angle(angle) * radius
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn fly(
    mut commands: Commands,
    time: Res<Time>,
    wanted: Res<WantedLevel>,
    assets: Option<Res<HeliAssets>>,
    mut rng: ResMut<GameRng>,
    player: Single<(Entity, &Transform, &LinearVelocity), With<Player>>,
    driven: Query<DrivenCar>,
    inside: Res<crate::interior::Inside>,
    zone: Res<SearchZone>,
    mut helis: Query<
        (Entity, &mut Transform, &mut Helicopter),
        (Without<Player>, Without<DrivenBy>),
    >,
    mut lights: Query<
        &mut Transform,
        (
            With<Searchlight>,
            Without<Helicopter>,
            Without<Player>,
            Without<DrivenBy>,
        ),
    >,
) {
    let Some(assets) = assets else { return };
    let want = response(wanted.stars).helicopter;
    let (actual, _) = target_state(*player, &driven, &inside);
    let target = zone.believed(xz(actual));
    let target3 = Vec3::new(target.x, actual.y, target.y);
    let orbit = if zone.known {
        ORBIT_RADIUS
    } else {
        SEARCH_ORBIT
    };
    if helis.is_empty() {
        if want {
            let angle = rng.next_f32() * std::f32::consts::TAU;
            let start = target + Vec2::from_angle(angle) * ARRIVAL_DIST;
            spawn_heli(
                &mut commands,
                &assets,
                Vec3::new(start.x, ALTITUDE, start.y),
                angle,
            );
        }
        return;
    }
    let dt = time.delta_secs();
    for (e, mut tf, mut heli) in &mut helis {
        if !want {
            // Recherche finie : il s'éloigne tout droit et disparaît au loin.
            let pos = xz(tf.translation);
            let away = (pos - target).normalize_or(Vec2::X);
            if pos.distance(target) > ARRIVAL_DIST {
                commands.entity(e).despawn();
                continue;
            }
            tf.translation += Vec3::new(away.x, 0.0, away.y) * SPEED * dt;
            tf.look_to(Vec3::new(away.x, 0.0, away.y), Vec3::Y);
            continue;
        }
        heli.angle = (heli.angle + ORBIT_RATE * dt) % std::f32::consts::TAU;
        let goal = orbit_point(target, heli.angle, orbit);
        let pos = xz(tf.translation);
        let step = (goal - pos).clamp_length_max(SPEED * dt);
        tf.translation.x += step.x;
        tf.translation.z += step.y;
        tf.translation.y = ALTITUDE;
        // Le nez regarde le joueur ; le projecteur le suit.
        let to = target - xz(tf.translation);
        if to.length() > 1.0 {
            tf.look_to(Vec3::new(to.x, 0.0, to.y), Vec3::Y);
        }
        for mut light in &mut lights {
            let local =
                tf.rotation.inverse() * (target3 - tf.translation - Vec3::new(0.0, -1.1, -1.0));
            if let Ok(dir) = Dir3::new(local) {
                light.look_to(dir, Vec3::Y);
            }
        }
    }
}

/// À 5 étoiles, le tireur embarqué vise le joueur dès que l'hélicoptère est sur zone et qu'il
/// sait où il est.
fn snipe(
    time: Res<Time>,
    here: Situation,
    custody: Res<Custody>,
    helis: Query<&Transform, With<Helicopter>>,
    spatial: SpatialQuery,
    mut wait: Local<f32>,
    mut gun: Gunfire,
) {
    *wait = (*wait - time.delta_secs()).max(0.0);
    let plan = response(here.wanted.stars);
    if !plan.elite
        || !here.zone.known
        || here.over()
        || here.inside.0.is_some()
        || custody.helpless()
        || *wait > 0.0
    {
        return;
    }
    let target = here.target();
    for tf in &helis {
        if xz(tf.translation).distance(xz(target.pos)) > SNIPER_RANGE {
            continue;
        }
        // Voir à travers les toits (caméra thermique), oui ; tirer à travers, non.
        let muzzle = tf.translation + *tf.forward() * 1.5 - Vec3::Y * 0.8;
        if !super::line_open(&spatial, muzzle, target.pos) {
            continue;
        }
        *wait = SNIPER_EVERY * (0.8 + 0.4 * gun.rng.next_f32());
        let moving = xz(target.velocity).length() > 3.0;
        gun.shoot(
            Shot {
                muzzle,
                chance: SNIPER_CHANCE * if moving { 0.5 } else { 1.0 },
                damage: SNIPER_DAMAGE,
                pitch: 0.6,
            },
            &target,
        );
    }
}

fn spin_rotors(time: Res<Time>, mut rotors: Query<&mut Transform, With<Rotor>>) {
    for mut tf in &mut rotors {
        tf.rotate_y(ROTOR_RATE * time.delta_secs());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orbit_point_stays_on_the_circle() {
        let c = Vec2::new(10.0, -5.0);
        for k in 0..8 {
            let p = orbit_point(c, k as f32 * 0.8, ORBIT_RADIUS);
            assert!((p.distance(c) - ORBIT_RADIUS).abs() < 1e-3);
        }
    }
}
