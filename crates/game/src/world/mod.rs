//! Monde (P30) : heure de la journée, soleil et lune, ciel, nuit (fenêtres, enseignes et
//! lampadaires qui s'allument), lumières de la nuit (`lights`), pluie aléatoire (traits autour de la caméra, sol mouillé).
//!
//! Le soleil reste la seule lumière à ombre ; la nuit il joue le rôle de la lune.
//! Lancement : `--hour=22` fige l'heure, `--rain` force une pluie forte, `--storm` un orage, `--dry` un temps sec
//! (mesures et captures).

mod dome;
pub(crate) mod env;
mod lights;
pub use lights::lights_on;
mod look;
mod ripples;
mod sky;
mod storm;
mod weather;

use bevy::light::NotShadowCaster;
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;

use crate::core::{Pause, TimeOfDay};
use crate::map::light::LitMaterial;
use crate::map::{
    DistantLights, FacadeMaterial, HorizonVisuals, NightLit, Quality, Sun, ViewReach, cinema_on,
    fog_start,
};
pub use look::{LookSettings, ScreenBlur, tonemapper, vignette};
pub use sky::{Sky, golden_hour, sky_for};
pub use weather::{Weather, grip_factor};

/// Traits de pluie en Medium (la moitié en Low), rayon et hauteur du volume autour de la caméra (m).
const RAIN_DROPS: usize = 500;
const RAIN_RADIUS: f32 = 18.0;
const RAIN_HEIGHT: f32 = 20.0;
const RAIN_SPEED: (f32, f32) = (11.0, 15.0);
/// Les lumières s'allument quand la nuit dépasse `LIGHTS_ON_FROM` et sont pleines à `+ LIGHTS_RAMP`.
const LIGHTS_ON_FROM: f32 = 0.3;
const LIGHTS_RAMP: f32 = 0.5;

pub struct WorldPlugin;

/// Niveau de nuit actuel (0 jour, 1 nuit profonde), calculé par `apply_sky`.
#[derive(Resource, Default)]
pub(crate) struct Ambience {
    pub night: f32,
}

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
        let storm = args.iter().any(|a| a == "--storm");
        let weather = if storm || args.iter().any(|a| a == "--rain") {
            // Pluie forte (ou orage) et stable : la période ne se termine jamais.
            Weather {
                rain: 1.0,
                target: 1.0,
                timer: f32::MAX,
                wet: 1.0,
                storm,
            }
        } else if args.iter().any(|a| a == "--dry") {
            // Temps sec et stable (mesures et captures comparables).
            Weather {
                timer: f32::MAX,
                ..Weather::default()
            }
        } else {
            Weather::default()
        };
        look::plugin(app);
        lights::plugin(app);
        ripples::plugin(app);
        env::plugin(app);
        dome::plugin(app);
        storm::plugin(app);
        app.insert_resource(weather)
            .register_type::<Weather>()
            .init_resource::<Ambience>()
            .add_systems(Startup, spawn_rain)
            .add_systems(
                Update,
                (advance_time, advance_weather).run_if(in_state(Pause::Running)),
            )
            .add_systems(
                Update,
                (
                    apply_sky,
                    (apply_night, show_distant_lights, apply_wet, update_rain),
                )
                    .chain(),
            );
    }
}

/// Vent (m/s, plan XZ) : il ne souffle vraiment que pendant l'orage.
pub(crate) fn wind(weather: &Weather, time: &Time) -> Vec2 {
    if weather.stormy() {
        storm::gust(time.elapsed_secs())
    } else {
        Vec2::ZERO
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
    (quality, reach, env_gate): (Res<Quality>, Res<ViewReach>, Res<env::EnvGate>),
    mut ambience: ResMut<Ambience>,
    sun: Single<(&mut Transform, &mut DirectionalLight), With<Sun>>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut clear: ResMut<ClearColor>,
    mut fogs: Query<&mut DistanceFog>,
    horizon: Option<Res<HorizonVisuals>>,
    mut materials: ResMut<Assets<LitMaterial>>,
) {
    let s = sky_for(tod.hours, weather.rain, cinema_on(*quality));
    let (mut tf, mut light) = sun.into_inner();
    tf.look_to(-Vec3::from(s.light_dir), Vec3::Y);
    let rgb = |c: [f32; 3]| Color::srgb(c[0], c[1], c[2]);
    light.color = rgb(s.light_color);
    light.illuminance = s.lux;
    ambient.color = rgb(s.ambient_color);
    ambient.brightness = s.ambient
        * if env_gate.on(*quality) {
            env::AMBIENT_SCALE
        } else {
            1.0
        };
    clear.0 = rgb(s.sky);
    let end = reach.0 * s.fog_scale;
    for mut fog in &mut fogs {
        fog.color = rgb(s.sky);
        fog.falloff = FogFalloff::Linear {
            start: end * fog_start(*quality),
            end,
        };
    }
    // Relief en silhouette : teinte du profil fondue dans la brume du ciel (80 % ciel, 20 % relief).
    if let Some((handle, base)) = horizon.as_ref().and_then(|h| h.relief.as_ref()) {
        let day = 1.0 - s.night * 0.85;
        // Par pas d'un trois-centième : toucher un matériau fait revérifier toute la ville au
        // moteur, et le ciel, lui, change un peu à chaque image.
        let mix_c =
            [0, 1, 2].map(|i| ((s.sky[i] * 0.78 + base[i] * day * 0.22) * 300.0).round() / 300.0);
        let color = rgb(mix_c);
        if materials
            .get(handle)
            .is_some_and(|m| m.base.base_color != color)
            && let Some(mut m) = materials.get_mut(handle)
        {
            m.base.base_color = color;
        }
    }
    ambience.night = s.night;
}

/// Fenêtres, enseignes et têtes de lampadaires : émissifs la nuit.
fn apply_night(
    ambience: Res<Ambience>,
    lit: Option<Res<NightLit>>,
    horizon: Option<Res<HorizonVisuals>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut walls: ResMut<Assets<FacadeMaterial>>,
    mut last: Local<f32>,
) {
    let Some(lit) = lit else { return };
    if (ambience.night - *last).abs() < 0.004 {
        return;
    }
    *last = ambience.night;
    let on = ((ambience.night - LIGHTS_ON_FROM) / LIGHTS_RAMP).clamp(0.0, 1.0);
    // Murs : le shader des façades éclaire les pièces ; l'atlas émissif ne sert que sans lui.
    if let Some(mut m) = walls.get_mut(&lit.walls) {
        m.extension.set_light(on, 1.0 - ambience.night);
        if m.base.emissive_texture.is_some() {
            m.base.emissive = LinearRgba::gray(1.6 * on);
        }
    }
    for (handle, color) in [
        (&lit.shops, LinearRgba::gray(3.0 * on)),
        (&lit.lamps, LinearRgba::rgb(8.0, 3.7, 1.1) * on),
    ] {
        if let Some(mut m) = materials.get_mut(handle) {
            m.emissive = color;
        }
    }
    // Nuage de lumières lointaines : masqué de jour, allumé la nuit avec les lampadaires.
    if let Some(handle) = horizon.as_ref().and_then(|h| h.lights.as_ref())
        && let Some(mut m) = materials.get_mut(handle)
    {
        m.base_color = Color::LinearRgba(LinearRgba::gray(4.0 * on));
    }
}

/// Nuage de lumières lointaines : la nuit seulement, et avec la chaîne HDR (sinon ces points sans
/// brouillard percent la brume). Séparé d'`apply_night`, qui ne voit pas un changement de qualité.
fn show_distant_lights(
    ambience: Res<Ambience>,
    quality: Res<Quality>,
    mut lights: Query<&mut Visibility, With<DistantLights>>,
) {
    let on = (ambience.night - LIGHTS_ON_FROM) / LIGHTS_RAMP > 0.02;
    for mut v in &mut lights {
        v.set_if_neq(if on && crate::map::hdr_on(*quality) {
            Visibility::Visible
        } else {
            Visibility::Hidden
        });
    }
}

/// Sol mouillé (`Weather::wet`, en retard sur la pluie : 25 s pour mouiller, 60 s pour sécher) et
/// ciel reflété par les sols et les vitres. Le shader des sols fait le reste (`road.wesl`). Rien n'est
/// envoyé tant que le changement ne se voit pas.
fn apply_wet(
    (tod, weather, quality): (Res<TimeOfDay>, Res<Weather>, Res<Quality>),
    lit: Option<Res<NightLit>>,
    mut grounds: ResMut<Assets<crate::map::RoadMaterial>>,
    mut walls: ResMut<Assets<FacadeMaterial>>,
    mut last: Local<Option<[Vec4; 3]>>,
) {
    let Some(lit) = lit else { return };
    let s = sky_for(tod.hours, weather.rain, cinema_on(*quality));
    let linear = |c: [f32; 3]| Color::srgb(c[0], c[1], c[2]).to_linear().to_vec3();
    let (low, high) = (linear(s.sky), linear(s.zenith));
    let sun = Vec3::from(s.light_dir);
    let now = [sun.extend(weather.wet), low.extend(0.0), high.extend(0.0)];
    if last.is_some_and(|l| (0..3).all(|i| (l[i] - now[i]).abs().max_element() < 0.005)) {
        return;
    }
    *last = Some(now);
    for handle in &lit.grounds {
        if let Some(mut m) = grounds.get_mut(handle) {
            let p = &mut m.extension.params;
            p.wet.x = weather.wet;
            p.sky_low = low.extend(p.sky_low.w);
            // `w` appartient au miroir (`map/mirror.rs`).
            p.sky_high = high.extend(p.sky_high.w);
        }
    }
    if let Some(mut m) = walls.get_mut(&lit.walls) {
        let p = &mut m.extension.params;
        // `sun.w` appartient au kit de façade (`map/kit.rs`).
        (p.sun, p.sky_low, p.sky_high) = (sun.extend(p.sun.w), now[1], now[2]);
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
    camera: Single<&Transform, (crate::core::MainCamera, Without<RainDrop>)>,
    mut drops: Query<(&mut RainDrop, &mut Transform, &mut Visibility)>,
    mut last_night: Local<f32>,
) {
    let max = if *quality == Quality::Low {
        RAIN_DROPS / 2
    } else {
        RAIN_DROPS
    };
    // Pas de pluie sous un plafond.
    let roofed = crate::airfield::sheltered(camera.translation);
    let active = if inside.0.is_some() || roofed {
        0
    } else {
        (weather.rain * max as f32) as usize
    };
    let dt = time.delta_secs();
    // L'orage souffle : les traits se couchent et passent de travers.
    let wind = wind(&weather, &time);
    let fall = (RAIN_SPEED.0 + RAIN_SPEED.1) / 2.0;
    let lean = Quat::from_rotation_arc(Vec3::Y, Vec3::new(-wind.x, fall, -wind.y).normalize());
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
        let flat = drop.offset.xz() + wind * dt;
        // Sorti du volume : il rentre par l'autre bord.
        let flat = if flat.length() > RAIN_RADIUS {
            -flat * 0.98
        } else {
            flat
        };
        (drop.offset.x, drop.offset.z) = (flat.x, flat.y);
        tf.rotation = lean;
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
