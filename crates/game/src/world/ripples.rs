//! Ronds de pluie au sol (P63) : de petits anneaux qui s'élargissent et s'effacent autour de la
//! caméra quand il pleut sur un sol mouillé. Une réserve fixe de quads, recyclés au hasard.

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::Weather;
use crate::core::{MapData, XorShift64};

/// Nombre d'anneaux, rayon de la zone autour de la caméra (m), hauteur au-dessus de la chaussée (m).
const RIPPLES: usize = 48;
const RADIUS: f32 = 14.0;
const HEIGHT: f32 = 0.045;
/// Durée de vie d'un anneau (s) : de `LIFE.0` à `LIFE.0 + LIFE.1`.
const LIFE: (f32, f32) = (0.5, 0.5);
/// Rayon final d'un anneau (m).
const MAX_SIZE: f32 = 0.5;
/// Pluie et humidité minimales pour qu'il y en ait.
const MIN_RAIN: f32 = 0.15;
const MIN_WET: f32 = 0.2;
/// Éclat d'un anneau (blanc bleuté, assez fort pour qu'on le voie sur l'asphalte sombre).
const GAIN: f32 = 0.9;
/// Nombre d'éclats différents. Les anneaux se partagent ces matériaux et en changent au fil de leur
/// vie : modifier un matériau par anneau à chaque image coûtait plusieurs millisecondes sous la pluie.
const SHADES: usize = 10;

#[derive(Component)]
struct Ripple {
    age: f32,
    life: f32,
}

/// Les matériaux partagés, du plus pâle au plus vif.
#[derive(Resource)]
struct RippleShades([Handle<StandardMaterial>; SHADES]);

#[derive(Resource)]
struct RippleRng(XorShift64);

/// Taille d'un anneau (diamètre en m) à la part `t` (0 à 1) de sa vie.
pub fn ripple_size(t: f32) -> f32 {
    0.06 + (MAX_SIZE * 2.0 - 0.06) * t.clamp(0.0, 1.0).sqrt()
}

/// Opacité d'un anneau à la part `t` de sa vie : naît vite, s'efface en douceur.
pub fn ripple_alpha(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    (t * 8.0).min(1.0) * (1.0 - t) * (1.0 - t)
}

/// Matériau d'un anneau d'éclat `alpha` (0 à 1), ou rien s'il ne se voit plus.
pub fn ripple_shade(alpha: f32) -> Option<usize> {
    ((alpha.clamp(0.0, 1.0) * SHADES as f32).round() as usize).checked_sub(1)
}

/// Texture : un anneau flou (alpha) sur fond blanc.
fn ring_image() -> Image {
    const N: usize = 64;
    let mut data = Vec::with_capacity(N * N * 4);
    for y in 0..N {
        for x in 0..N {
            let (dx, dy) = (
                (x as f32 + 0.5) / N as f32 * 2.0 - 1.0,
                (y as f32 + 0.5) / N as f32 * 2.0 - 1.0,
            );
            let r = dx.hypot(dy);
            let a = (1.0 - ((r - 0.8) / 0.16).abs()).clamp(0.0, 1.0);
            data.extend_from_slice(&[255, 255, 255, (a * a * 255.0) as u8]);
        }
    }
    Image::new(
        Extent3d {
            width: N as u32,
            height: N as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

fn spawn_ripples(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let quad = meshes.add(Rectangle::new(1.0, 1.0));
    let tex = images.add(ring_image());
    let mut rng = XorShift64::new(0x5249_5050);
    let shades: [Handle<StandardMaterial>; SHADES] = std::array::from_fn(|i| {
        let a = (i + 1) as f32 / SHADES as f32 * GAIN;
        materials.add(StandardMaterial {
            base_color: Color::LinearRgba(LinearRgba::new(0.7 * a, 0.8 * a, a, 1.0)),
            base_color_texture: Some(tex.clone()),
            unlit: true,
            alpha_mode: AlphaMode::Add,
            ..default()
        })
    });
    for i in 0..RIPPLES {
        commands.spawn((
            Name::new(format!("Rond de pluie {i}")),
            Ripple {
                // Dates de naissance étalées : les anneaux ne battent pas tous en même temps.
                age: rng.next_f32() * LIFE.0,
                life: LIFE.0,
            },
            Mesh3d(quad.clone()),
            MeshMaterial3d(shades[0].clone()),
            // À plat : le quad regarde vers le haut.
            Transform::from_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
            Visibility::Hidden,
            NotShadowCaster,
        ));
    }
    commands.insert_resource(RippleRng(rng));
    commands.insert_resource(RippleShades(shades));
}

/// Hauteur du sol, ou de l'eau (la rivière coule plus bas que les quais).
fn water_level(map: Option<&MapData>, x: f32, z: f32) -> f32 {
    if map.is_some_and(|m| crate::map::over_water(m, [x, z])) {
        crate::map::water_y()
    } else {
        0.0
    }
}

fn update_ripples(
    time: Res<Time>,
    map: Option<Res<MapData>>,
    weather: Res<Weather>,
    inside: Option<Res<crate::interior::Inside>>,
    cam: Single<&GlobalTransform, crate::core::MainCamera>,
    (rng, shades): (Option<ResMut<RippleRng>>, Option<Res<RippleShades>>),
    mut ripples: Query<(
        &mut Ripple,
        &mut Transform,
        &mut Visibility,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let (Some(mut rng), Some(shades)) = (rng, shades) else {
        return;
    };
    let sheltered =
        inside.is_some_and(|i| i.0.is_some()) || crate::airfield::sheltered(cam.translation());
    let active = !sheltered && weather.rain > MIN_RAIN && weather.wet > MIN_WET;
    let eye = cam.translation();
    let dt = time.delta_secs();
    let k = weather.rain.min(1.0) * weather.wet.min(1.0);
    for (mut r, mut tf, mut vis, mut paint) in &mut ripples {
        r.age += dt;
        if r.age >= r.life {
            r.age = 0.0;
            r.life = LIFE.0 + LIFE.1 * rng.0.next_f32();
            let (a, d) = (
                std::f32::consts::TAU * rng.0.next_f32(),
                RADIUS * rng.0.next_f32().sqrt(),
            );
            let (x, z) = (eye.x + a.cos() * d, eye.z + a.sin() * d);
            tf.translation = Vec3::new(x, water_level(map.as_deref(), x, z) + HEIGHT, z);
        }
        if !active {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        let t = r.age / r.life;
        tf.scale = Vec3::splat(ripple_size(t));
        let Some(shade) = ripple_shade(ripple_alpha(t) * k) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        if paint.0 != shades.0[shade] {
            paint.0 = shades.0[shade].clone();
        }
        vis.set_if_neq(Visibility::Inherited);
    }
}

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, spawn_ripples)
        .add_systems(Update, update_ripples);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ripple_grows_then_fades() {
        assert!(ripple_size(0.0) < ripple_size(0.5) && ripple_size(0.5) < ripple_size(1.0));
        assert!((ripple_size(1.0) - MAX_SIZE * 2.0).abs() < 1e-5);
        assert_eq!(ripple_alpha(0.0), 0.0);
        assert!(ripple_alpha(0.15) > ripple_alpha(0.7));
        assert!(ripple_alpha(1.0).abs() < 1e-6);
        assert!((0.0..=1.0).contains(&ripple_alpha(0.3)));
    }

    #[test]
    fn a_faint_ripple_is_hidden_and_a_bright_one_takes_the_last_shade() {
        assert_eq!(ripple_shade(0.0), None);
        assert_eq!(ripple_shade(0.02), None);
        assert_eq!(ripple_shade(1.0), Some(SHADES - 1));
        assert!(ripple_shade(0.3) < ripple_shade(0.7));
    }
}
