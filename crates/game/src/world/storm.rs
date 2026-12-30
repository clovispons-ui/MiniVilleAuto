//! Orage : pendant les plus fortes pluies, des éclairs, le tonnerre qui arrive après (à la vitesse
//! du son), et des rafales qui couchent la pluie.
//!
//! Les règles (`flash`, `delay`, `gust`) sont pures, testées en bas.

use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::audio::Volume;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::DistanceFog;
use bevy::prelude::*;

use super::{Ambience, Weather};
use crate::core::{AppState, GameRng, XorShift64};

// --- Réglages -------------------------------------------------------------------------------

/// Temps entre deux éclairs (s) et distance où ils tombent (m).
const EVERY: (f32, f32) = (6.0, 19.0);
const DIST: (f32, f32) = (260.0, 2300.0);
/// Part des éclairs qui tombent devant la caméra, et demi-angle (rad) de ce « devant ».
const IN_VIEW: f32 = 0.6;
const VIEW_ANGLE: f32 = 0.6;
/// Vitesse du son (m/s).
const SOUND: f32 = 340.0;
/// Durée d'un éclair (s), ses reprises (début en s, force) et leur extinction (1/s).
const FLASH_SECS: f32 = 0.55;
const PULSES: [(f32, f32); 3] = [(0.0, 1.0), (0.11, 0.55), (0.24, 0.8)];
const FADE: f32 = 16.0;
/// Lumière d'un éclair proche (lux), de jour et de nuit, et part de blanc prise par la brume.
const LUX: (f32, f32) = (22_000.0, 9_000.0);
const HAZE: f32 = 0.55;
/// À cette distance (m) et moins, un éclair éclaire à fond.
const NEAR: f32 = 700.0;
/// Le trait de l'éclair : hauteur (m), distance maximale où on le dessine, largeur (m).
const BOLT_HEIGHT: f32 = 620.0;
const BOLT_REACH: f32 = 1100.0;
const BOLT_WIDTH: f32 = 3.2;
const BOLTS: usize = 4;
/// Volume du tonnerre tout près.
const THUNDER_VOLUME: f32 = 0.95;
/// Vent d'orage (m/s) : force moyenne et rafales.
const WIND: (f32, f32) = (3.5, 4.5);

// --- Règles, sans ECS -----------------------------------------------------------------------

/// Force de l'éclair (0 à 1) `t` secondes après son début : plusieurs décharges qui se suivent.
fn flash(t: f32) -> f32 {
    if !(0.0..FLASH_SECS).contains(&t) {
        return 0.0;
    }
    PULSES
        .iter()
        .filter(|(at, _)| t >= *at)
        .map(|(at, force)| force * (-(t - at) * FADE).exp())
        .fold(0.0, f32::max)
}

/// Ce qu'il en reste à `dist` mètres.
fn reach(dist: f32) -> f32 {
    (NEAR / dist.max(NEAR)).powf(1.2)
}

/// Temps (s) avant d'entendre le tonnerre.
fn delay(dist: f32) -> f32 {
    dist / SOUND
}

/// Vent (m/s, plan XZ) à l'instant `t` : une direction qui tourne lentement, et des rafales.
pub(super) fn gust(t: f32) -> Vec2 {
    let force = WIND.0 + WIND.1 * (0.5 + 0.5 * (t * 0.55).sin() * (t * 0.23 + 1.0).sin());
    Vec2::from_angle(0.6 * (t * 0.05).sin() + 0.4) * force
}

/// Un trait brisé du ciel au sol, avec une branche : des rubans croisés, visibles de partout.
fn bolt_mesh(seed: u64) -> Mesh {
    let mut rng = XorShift64::new(0x5354_4F52 + seed * 7919);
    let mut points: Vec<[f32; 3]> = Vec::new();
    let mut ribbon = |from: Vec3, to: Vec3, w: (f32, f32)| {
        for side in [Vec3::X, Vec3::Z] {
            let quad = [
                from - side * w.0,
                from + side * w.0,
                to + side * w.1,
                to - side * w.1,
            ];
            points.extend([0, 1, 2, 0, 2, 3].map(|i| quad[i].to_array()));
        }
    };
    let mut jag = |spread: f32| {
        let mut draw = || (rng.next_f32() - 0.5) * 2.0 * spread;
        Vec3::new(draw(), 0.0, draw())
    };
    let steps = 14;
    let fork = 4 + seed as usize % 4;
    let mut at = Vec3::Y * BOLT_HEIGHT;
    for i in 0..steps {
        let k = 1.0 - (i + 1) as f32 / steps as f32;
        let next = (at + jag(26.0)).with_y(BOLT_HEIGHT * k);
        let width = |k: f32| BOLT_WIDTH * (0.45 + 0.55 * k);
        ribbon(at, next, (width(k + 1.0 / steps as f32), width(k)));
        if i == fork {
            let mut arm = next;
            let drift = jag(30.0);
            for j in 0..5 {
                let tip = arm + drift + jag(14.0) - Vec3::Y * 34.0;
                let w = |j: usize| BOLT_WIDTH * 0.5 * (1.0 - j as f32 / 5.0);
                ribbon(arm, tip, (w(j), w(j + 1)));
                arm = tip;
            }
        }
        at = next;
    }
    let count = points.len() as u32;
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; points.len()])
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, points)
    .with_inserted_indices(Indices::U32((0..count).collect()))
}

// --- Dans le jeu ----------------------------------------------------------------------------

#[derive(Resource)]
struct Storm {
    /// Temps avant le prochain éclair (s).
    next: f32,
    /// Éclair en cours : son âge (s) et sa force à cette distance.
    strike: Option<(f32, f32)>,
    /// Coups de tonnerre en route : temps restant (s) et volume.
    rumbles: Vec<(f32, f32)>,
    thunder: Handle<AudioSource>,
    bolts: Vec<Handle<Mesh>>,
}

/// La lumière d'un éclair.
#[derive(Component)]
struct Flash;
/// Son trait dans le ciel.
#[derive(Component)]
struct Bolt;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Startup, setup)
        .add_systems(
            Update,
            (brew, light_up.after(super::apply_sky), rumble)
                .chain()
                .run_if(in_state(crate::core::Pause::Running)),
        )
        .add_systems(OnExit(crate::core::Pause::Running), go_dark)
        .add_systems(OnExit(AppState::Playing), calm_down);
}

/// En pause, l'éclair ne reste pas figé : il reprendra où il en était.
fn go_dark(mut parts: Query<&mut Visibility, Or<(With<Flash>, With<Bolt>)>>) {
    for mut part in &mut parts {
        part.set_if_neq(Visibility::Hidden);
    }
}

/// Retour au menu : ni éclair ni tonnerre de la partie d'avant.
fn calm_down(mut storm: ResMut<Storm>) {
    storm.strike = None;
    storm.rumbles.clear();
}

fn setup(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let bolts: Vec<_> = (0..BOLTS as u64)
        .map(|i| meshes.add(bolt_mesh(i)))
        .collect();
    commands.spawn((
        Name::new("Éclair"),
        Flash,
        DirectionalLight {
            color: Color::srgb(0.80, 0.87, 1.0),
            illuminance: 0.0,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::default(),
        Visibility::Hidden,
    ));
    commands.spawn((
        Name::new("Trait de l'éclair"),
        Bolt,
        Mesh3d(bolts[0].clone()),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::LinearRgba(LinearRgba::rgb(5.0, 5.6, 8.0)),
            unlit: true,
            fog_enabled: false,
            double_sided: true,
            cull_mode: None,
            ..default()
        })),
        Transform::default(),
        Visibility::Hidden,
        NotShadowCaster,
    ));
    commands.insert_resource(Storm {
        next: EVERY.0,
        strike: None,
        rumbles: Vec::new(),
        thunder: assets.load("sounds/thunder.ogg"),
        bolts,
    });
}

/// Choisit où et quand tombe le prochain éclair.
#[allow(clippy::type_complexity)] // requêtes filtrées de Bevy
fn brew(
    time: Res<Time>,
    weather: Res<Weather>,
    mut storm: ResMut<Storm>,
    mut rng: ResMut<GameRng>,
    camera: Single<&Transform, (crate::core::MainCamera, Without<Flash>, Without<Bolt>)>,
    mut light: Single<&mut Transform, (With<Flash>, Without<Bolt>)>,
    mut bolt: Single<(&mut Transform, &mut Mesh3d), (With<Bolt>, Without<Flash>)>,
) {
    let dt = time.delta_secs();
    let storm = &mut *storm;
    if let Some((age, _)) = &mut storm.strike {
        *age += dt;
        if *age > FLASH_SECS {
            storm.strike = None;
        }
    }
    if !weather.stormy() {
        return;
    }
    storm.next -= dt;
    if storm.next > 0.0 {
        return;
    }
    let mut roll = |(lo, hi): (f32, f32)| lo + (hi - lo) * rng.0.next_f32();
    storm.next = roll(EVERY);
    let dist = roll(DIST);
    let ahead = camera.forward();
    let front = roll((0.0, 1.0)) < IN_VIEW;
    let angle = f32::atan2(ahead.z, ahead.x)
        + if front {
            roll((-VIEW_ANGLE, VIEW_ANGLE))
        } else {
            roll((0.0, TAU))
        };
    let away = Vec3::new(angle.cos(), 0.0, angle.sin());
    // Le trait est ramené assez près pour être dessiné, à la même taille apparente.
    let shown = dist.min(BOLT_REACH);
    bolt.0.translation = (camera.translation + away * shown).with_y(0.0);
    bolt.0.scale = Vec3::splat(shown / dist);
    let pick = (roll((0.0, 1.0)) * BOLTS as f32) as usize % BOLTS;
    bolt.1.0 = storm.bolts[pick].clone();
    **light = Transform::default().looking_to(-(away + Vec3::Y * 0.9), Vec3::Y);
    storm.strike = Some((0.0, reach(dist)));
    storm
        .rumbles
        .push((delay(dist), THUNDER_VOLUME * reach(dist).sqrt()));
    info!(
        "ORAGE : éclair à {dist:.0} m, tonnerre dans {:.1} s",
        delay(dist)
    );
}

/// L'éclair éclaire la ville et la brume un instant.
fn light_up(
    storm: Res<Storm>,
    ambience: Res<Ambience>,
    inside: Res<crate::interior::Inside>,
    light: Single<(&mut DirectionalLight, &mut Visibility), (With<Flash>, Without<Bolt>)>,
    mut bolt: Single<&mut Visibility, (With<Bolt>, Without<Flash>)>,
    mut fogs: Query<&mut DistanceFog>,
) {
    let (mut light, mut seen) = light.into_inner();
    let outside = inside.0.is_none();
    let force = storm
        .strike
        .filter(|_| outside)
        .map_or(0.0, |(age, far)| flash(age) * far);
    let on = |yes: bool| {
        if yes {
            Visibility::Visible
        } else {
            Visibility::Hidden
        }
    };
    seen.set_if_neq(on(force > 0.0));
    bolt.set_if_neq(on(
        outside && storm.strike.is_some_and(|(age, _)| flash(age) > 0.25)
    ));
    if force <= 0.0 {
        return;
    }
    light.illuminance = force * LUX.0.lerp(LUX.1, ambience.night);
    for mut fog in &mut fogs {
        fog.color = fog.color.mix(&Color::srgb(0.86, 0.90, 1.0), force * HAZE);
    }
}

/// Le tonnerre arrive quand le son a fait le chemin.
fn rumble(
    mut commands: Commands,
    time: Res<Time>,
    mut storm: ResMut<Storm>,
    mut rng: ResMut<GameRng>,
) {
    if storm.rumbles.is_empty() {
        return;
    }
    let dt = time.delta_secs();
    let thunder = storm.thunder.clone();
    storm.rumbles.retain_mut(|(left, volume)| {
        *left -= dt;
        if *left > 0.0 {
            return true;
        }
        commands.spawn((
            AudioPlayer::new(thunder.clone()),
            PlaybackSettings::DESPAWN
                .with_volume(Volume::Linear(*volume))
                // Plus loin, plus sourd et plus lent.
                .with_speed(0.72 + 0.25 * *volume + 0.1 * rng.0.next_f32()),
        ));
        false
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flash_flickers_then_dies() {
        assert_eq!(flash(-0.1), 0.0);
        assert_eq!(flash(0.0), 1.0);
        assert!(flash(0.10) < 0.3 && flash(0.115) > 0.5, "il reprend");
        assert_eq!(flash(FLASH_SECS), 0.0);
        for i in 0..100 {
            assert!((0.0..=1.0).contains(&flash(i as f32 * 0.01)));
        }
    }

    #[test]
    fn thunder_follows_lightning() {
        assert!((delay(1020.0) - 3.0).abs() < 1e-3);
        assert_eq!(reach(300.0), 1.0);
        assert!(reach(2300.0) < 0.3 && reach(2300.0) > 0.1);
    }

    #[test]
    fn the_wind_blows_but_never_like_a_hurricane() {
        for i in 0..2000 {
            let v = gust(i as f32 * 0.5).length();
            assert!((WIND.0 - 0.01..=WIND.0 + WIND.1 + 0.01).contains(&v), "{v}");
        }
    }

    #[test]
    fn a_bolt_goes_from_the_clouds_to_the_ground() {
        for seed in 0..BOLTS as u64 {
            let mesh = bolt_mesh(seed);
            let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!("positions");
            };
            let (lo, hi) = p.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| {
                (lo.min(v[1]), hi.max(v[1]))
            });
            assert!(
                lo.abs() < 1e-3 && (hi - BOLT_HEIGHT).abs() < 1e-3,
                "{lo} {hi}"
            );
            assert!(p.iter().all(|v| v[0].abs() < 400.0 && v[2].abs() < 400.0));
        }
    }
}
