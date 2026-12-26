//! Ronds de pluie au sol (P63) : de petits anneaux qui s'élargissent et s'effacent autour de la
//! caméra quand il pleut sur un sol mouillé. Une réserve fixe de quads, recyclés au hasard.

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::Weather;
use crate::core::XorShift64;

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

#[derive(Component)]
struct Ripple {
    age: f32,
    life: f32,
    material: Handle<StandardMaterial>,
}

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
    for i in 0..RIPPLES {
        let material = materials.add(StandardMaterial {
            base_color: Color::LinearRgba(LinearRgba::new(0.7, 0.8, 1.0, 0.0)),
            base_color_texture: Some(tex.clone()),
            unlit: true,
            alpha_mode: AlphaMode::Add,
            ..default()
        });
        commands.spawn((
            Name::new(format!("Rond de pluie {i}")),
            Ripple {
                // Dates de naissance étalées : les anneaux ne battent pas tous en même temps.
                age: rng.next_f32() * LIFE.0,
                life: LIFE.0,
                material: material.clone(),
            },
            Mesh3d(quad.clone()),
            MeshMaterial3d(material),
            // À plat : le quad regarde vers le haut.
            Transform::from_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
            Visibility::Hidden,
            NotShadowCaster,
        ));
    }
    commands.insert_resource(RippleRng(rng));
}

fn update_ripples(
    time: Res<Time>,
    weather: Res<Weather>,
    inside: Option<Res<crate::interior::Inside>>,
    cam: Single<&GlobalTransform, crate::core::MainCamera>,
    rng: Option<ResMut<RippleRng>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut ripples: Query<(&mut Ripple, &mut Transform, &mut Visibility)>,
) {
    let Some(mut rng) = rng else { return };
    let sheltered = inside.is_some_and(|i| i.0.is_some())
        || crate::airfield::under_roof(cam.translation().xz());
    let active = !sheltered && weather.rain > MIN_RAIN && weather.wet > MIN_WET;
    let eye = cam.translation();
    let dt = time.delta_secs();
    let k = weather.rain.min(1.0) * weather.wet.min(1.0);
    for (mut r, mut tf, mut vis) in &mut ripples {
        r.age += dt;
        if r.age >= r.life {
            r.age = 0.0;
            r.life = LIFE.0 + LIFE.1 * rng.0.next_f32();
            let (a, d) = (
                std::f32::consts::TAU * rng.0.next_f32(),
                RADIUS * rng.0.next_f32().sqrt(),
            );
            tf.translation = Vec3::new(eye.x + a.cos() * d, HEIGHT, eye.z + a.sin() * d);
        }
        if !active {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        let t = r.age / r.life;
        tf.scale = Vec3::splat(ripple_size(t));
        if let Some(mut m) = materials.get_mut(&r.material) {
            let a = ripple_alpha(t) * k * GAIN;
            m.base_color = Color::LinearRgba(LinearRgba::new(0.7 * a, 0.8 * a, 1.0 * a, 1.0));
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
}
