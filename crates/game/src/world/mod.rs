//! Monde (P30) : heure de la journée, soleil et lune, ciel, nuit (fenêtres, enseignes et
//! lampadaires qui s'allument, phares), pluie aléatoire (traits autour de la caméra, sol mouillé).
//!
//! Le soleil reste la seule lumière à ombre ; la nuit il joue le rôle de la lune.
//! Lancement : `--hour=22` fige l'heure, `--rain` force une pluie forte (mesures et captures).

mod env;
mod look;
mod sky;
mod weather;

use bevy::light::NotShadowCaster;
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;

use crate::core::{DrivenBy, Pause, Player, TimeOfDay};
use crate::map::{NightLit, Quality, Sun, fog_end, hdr_on};
pub use look::{LookSettings, vignette};
pub use weather::Weather;

/// Traits de pluie en Medium (la moitié en Low), rayon et hauteur du volume autour de la caméra (m).
const RAIN_DROPS: usize = 500;
const RAIN_RADIUS: f32 = 18.0;
const RAIN_HEIGHT: f32 = 20.0;
const RAIN_SPEED: (f32, f32) = (11.0, 15.0);
/// Humidité maximale du sol : assombrissement de la couleur et rugosité mouillée.
const WET_DARKEN: f32 = 0.4;
const DRY_ROUGHNESS: f32 = 0.95;
const WET_ROUGHNESS: f32 = 0.3;
/// Les lumières s'allument quand la nuit dépasse `LIGHTS_ON_FROM` et sont pleines à `+ LIGHTS_RAMP`.
const LIGHTS_ON_FROM: f32 = 0.3;
const LIGHTS_RAMP: f32 = 0.5;
/// Phares : activés à partir de ce niveau de nuit.
const HEADLIGHTS_FROM: f32 = 0.25;
const HEADLIGHT_INTENSITY: f32 = 800_000.0;
const HEADLIGHT_RANGE: f32 = 45.0;
/// Position des phares dans le repère de la voiture (avant = -Z) : écart latéral, hauteur, avance (m).
const HEADLIGHT_POS: (f32, f32, f32) = (0.7, 0.75, 1.8);

pub struct WorldPlugin;

/// Niveau de nuit actuel (0 jour, 1 nuit profonde), calculé par `apply_sky`.
#[derive(Resource, Default)]
struct Ambience {
    night: f32,
}

#[derive(Component)]
struct Headlight(f32);

#[derive(Component)]
struct RainDrop {
    offset: Vec3,
    speed: f32,
}

#[derive(Resource)]
struct RainMaterial(Handle<StandardMaterial>);

impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        let args: Vec<String> = std::env::args().collect();
        if let Some(h) = args.iter().find_map(|a| a.strip_prefix("--hour=")) {
            match h.parse::<f32>() {
                Ok(hours) => {
                    app.insert_resource(TimeOfDay {
                        hours: hours.rem_euclid(24.0),
                        speed: 0.0,
                    });
                }
                Err(_) => warn!("--hour=H : heure illisible « {h} »"),
            }
        }
        let weather = if args.iter().any(|a| a == "--rain") {
            // Pluie forte et stable : la période ne se termine jamais.
            Weather {
                rain: 1.0,
                target: 1.0,
                timer: f32::MAX,
            }
        } else {
            Weather::default()
        };
        look::plugin(app);
        env::plugin(app);
        app.insert_resource(weather)
            .register_type::<Weather>()
            .init_resource::<Ambience>()
            .add_systems(Startup, (spawn_rain, spawn_headlights))
            .add_systems(
                Update,
                (advance_time, advance_weather).run_if(in_state(Pause::Running)),
            )
            .add_systems(
                Update,
                (
                    apply_sky,
                    (apply_night, apply_wet, update_headlights, update_rain),
                )
                    .chain(),
            );
    }
}

fn advance_time(time: Res<Time>, mut tod: ResMut<TimeOfDay>) {
    tod.advance(time.delta_secs());
}

fn advance_weather(
    time: Res<Time>,
    mut weather: ResMut<Weather>,
    mut rng: ResMut<crate::core::GameRng>,
) {
    let (r1, r2) = (rng.next_f32(), rng.next_f32());
    weather::step(&mut weather, time.delta_secs(), r1, r2);
}

/// Soleil (ou lune), lumière ambiante, couleur du ciel et brouillard selon l'heure et la pluie.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource
fn apply_sky(
    tod: Res<TimeOfDay>,
    weather: Res<Weather>,
    quality: Res<Quality>,
    mut ambience: ResMut<Ambience>,
    sun: Single<(&mut Transform, &mut DirectionalLight), With<Sun>>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut clear: ResMut<ClearColor>,
    mut fogs: Query<&mut DistanceFog>,
) {
    let s = sky::sky_at(tod.hours, weather.rain);
    let (mut tf, mut light) = sun.into_inner();
    tf.look_to(-Vec3::from(s.light_dir), Vec3::Y);
    let rgb = |c: [f32; 3]| Color::srgb(c[0], c[1], c[2]);
    light.color = rgb(s.light_color);
    light.illuminance = s.lux;
    ambient.color = rgb(s.ambient_color);
    ambient.brightness = s.ambient
        * if hdr_on(*quality) && env::enabled() {
            env::AMBIENT_SCALE
        } else {
            1.0
        };
    clear.0 = rgb(s.sky);
    let end = fog_end(*quality) * s.fog_scale;
    for mut fog in &mut fogs {
        fog.color = rgb(s.sky);
        fog.falloff = FogFalloff::Linear {
            start: end * 0.5,
            end,
        };
    }
    ambience.night = s.night;
}

/// Fenêtres, enseignes et têtes de lampadaires : émissifs la nuit.
fn apply_night(
    ambience: Res<Ambience>,
    lit: Option<Res<NightLit>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut last: Local<f32>,
) {
    let Some(lit) = lit else { return };
    if (ambience.night - *last).abs() < 0.004 {
        return;
    }
    *last = ambience.night;
    let on = ((ambience.night - LIGHTS_ON_FROM) / LIGHTS_RAMP).clamp(0.0, 1.0);
    for (handle, color) in [
        (&lit.walls, LinearRgba::gray(1.1 * on)),
        (&lit.shops, LinearRgba::gray(1.2 * on)),
        (&lit.lamps, LinearRgba::rgb(8.0, 6.0, 3.0) * on),
    ] {
        if let Some(mut m) = materials.get_mut(handle) {
            m.emissive = color;
        }
    }
}

/// Sol mouillé : couleur plus sombre et rugosité plus basse selon l'intensité de la pluie.
fn apply_wet(
    weather: Res<Weather>,
    lit: Option<Res<NightLit>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut last: Local<f32>,
) {
    let Some(lit) = lit else { return };
    if (weather.rain - *last).abs() < 0.01 {
        return;
    }
    *last = weather.rain;
    let k = 1.0 - WET_DARKEN * weather.rain;
    for (handle, dry) in &lit.wet {
        if let Some(mut m) = materials.get_mut(handle) {
            let c = dry.to_srgba();
            m.base_color = Color::srgb(c.red * k, c.green * k, c.blue * k);
            m.perceptual_roughness = DRY_ROUGHNESS + (WET_ROUGHNESS - DRY_ROUGHNESS) * weather.rain;
        }
    }
}

fn spawn_headlights(mut commands: Commands) {
    for side in [-1.0, 1.0] {
        commands.spawn((
            Name::new("Headlight"),
            Headlight(side),
            SpotLight {
                intensity: HEADLIGHT_INTENSITY,
                range: HEADLIGHT_RANGE,
                color: Color::srgb(1.0, 0.95, 0.82),
                outer_angle: 0.6,
                inner_angle: 0.25,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::default(),
            Visibility::Hidden,
        ));
    }
}

/// Deux spots sans ombre devant la voiture que conduit le joueur, allumés la nuit.
fn update_headlights(
    ambience: Res<Ambience>,
    player: Single<Entity, With<Player>>,
    cars: Query<(&DrivenBy, &Transform), Without<Headlight>>,
    mut lights: Query<(&Headlight, &mut Transform, &mut Visibility)>,
) {
    let car = cars.iter().find(|(d, _)| d.0 == *player).map(|(_, t)| t);
    let on = car.is_some() && ambience.night > HEADLIGHTS_FROM;
    for (side, mut tf, mut vis) in &mut lights {
        let want = if on {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        if *vis != want {
            *vis = want;
        }
        if let (true, Some(car)) = (on, car) {
            let (x, y, z) = HEADLIGHT_POS;
            tf.translation = car.translation + car.rotation * Vec3::new(side.0 * x, y, -z);
            // Légèrement vers le bas : le faisceau éclaire la route, pas le ciel.
            tf.rotation = car.rotation * Quat::from_rotation_x(-0.08);
        }
    }
}

fn spawn_rain(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mesh = meshes.add(Cuboid::new(0.012, 0.6, 0.012));
    let material = materials.add(StandardMaterial {
        base_color: Color::srgba(0.75, 0.85, 1.0, 0.3),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    commands.insert_resource(RainMaterial(material.clone()));
    let mut rng = crate::core::XorShift64::new(0x5241_494E);
    for i in 0..RAIN_DROPS {
        let (r, a) = (
            RAIN_RADIUS * rng.next_f32().sqrt(),
            std::f32::consts::TAU * rng.next_f32(),
        );
        let offset = Vec3::new(
            r * a.cos(),
            (rng.next_f32() - 0.5) * RAIN_HEIGHT,
            r * a.sin(),
        );
        commands.spawn((
            Name::new(format!("Rain {i}")),
            RainDrop {
                offset,
                speed: RAIN_SPEED.0 + (RAIN_SPEED.1 - RAIN_SPEED.0) * rng.next_f32(),
            },
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::default(),
            Visibility::Hidden,
            NotShadowCaster,
        ));
    }
}

/// Fait tomber les traits autour de la caméra ; leur nombre suit l'intensité de la pluie.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource
fn update_rain(
    time: Res<Time>,
    weather: Res<Weather>,
    quality: Res<Quality>,
    ambience: Res<Ambience>,
    rain_material: Option<Res<RainMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    inside: Res<crate::interior::Inside>,
    camera: Single<&Transform, (With<Camera3d>, Without<RainDrop>)>,
    mut drops: Query<(&mut RainDrop, &mut Transform, &mut Visibility)>,
    mut last_night: Local<f32>,
) {
    let max = if *quality == Quality::Low {
        RAIN_DROPS / 2
    } else {
        RAIN_DROPS
    };
    // Pas de pluie sous un plafond.
    let active = if inside.0.is_some() {
        0
    } else {
        (weather.rain * max as f32) as usize
    };
    let dt = time.delta_secs();
    for (i, (mut drop, mut tf, mut vis)) in drops.iter_mut().enumerate() {
        let want = if i < active {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        if *vis != want {
            *vis = want;
        }
        if i >= active {
            continue;
        }
        drop.offset.y -= drop.speed * dt;
        if drop.offset.y < -RAIN_HEIGHT / 2.0 {
            drop.offset.y += RAIN_HEIGHT;
        }
        tf.translation = camera.translation + drop.offset;
    }
    // Les traits ne brillent pas la nuit : leur opacité baisse avec la nuit.
    if let Some(m) = rain_material
        && active > 0
        && (ambience.night - *last_night).abs() > 0.01
    {
        *last_night = ambience.night;
        if let Some(mut mat) = materials.get_mut(&m.0) {
            mat.base_color = Color::srgba(0.75, 0.85, 1.0, 0.3 - 0.2 * ambience.night);
        }
    }
}
