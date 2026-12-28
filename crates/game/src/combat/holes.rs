//! Impacts de balles : un petit trou reste sur les murs, le sol et les meubles, dans la rue comme
//! dans une boutique. Une réserve fixe de quads tourne en rond : le plus vieux trou est repris par
//! le nouveau, donc rien ne s'accumule.

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::core::{AppState, GameSet};
use crate::interior::Inside;

/// Trous gardés à l'écran.
const POOL: usize = 72;
/// Côté du quad (m) : le trou n'en occupe que le centre, le reste est l'éclat autour.
const SIZE: f32 = 0.13;
/// Décollé de la surface (m) pour ne pas scintiller avec elle.
const LIFT: f32 = 0.006;
const TEXTURE: usize = 64;

/// Une balle a touché une surface solide en `pos`.
#[derive(Message, Debug, Clone, Copy)]
pub(super) struct BulletHole {
    pub pos: Vec3,
    pub normal: Vec3,
}

/// Place d'un trou dans la réserve.
#[derive(Component)]
struct Slot(usize);

#[derive(Resource, Default)]
struct Next(usize);

pub(super) fn plugin(app: &mut App) {
    app.add_message::<BulletHole>()
        .init_resource::<Next>()
        .add_systems(OnEnter(AppState::Playing), setup)
        .add_systems(
            Update,
            place
                .in_set(GameSet::Ui)
                .run_if(in_state(AppState::Playing)),
        );
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let side = TEXTURE as u32;
    let image = images.add(Image::new(
        Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        texture(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    ));
    let material = materials.add(StandardMaterial {
        base_color_texture: Some(image),
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 1.0,
        reflectance: 0.1,
        depth_bias: 40.0,
        ..default()
    });
    // Un `Rectangle` regarde vers +Z ; `looking_to` tourne -Z vers sa cible.
    let mesh = meshes.add(Rectangle::new(SIZE, SIZE));
    for i in 0..POOL {
        commands.spawn((
            Name::new("Impact de balle"),
            Slot(i),
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::default(),
            Visibility::Hidden,
            NotShadowCaster,
            DespawnOnExit(AppState::Playing),
        ));
    }
}

/// Pose les nouveaux trous. En changeant de pièce ils disparaissent : la suivante est bâtie au
/// même endroit.
fn place(
    mut holes: MessageReader<BulletHole>,
    inside: Res<Inside>,
    mut was_inside: Local<bool>,
    mut next: ResMut<Next>,
    mut slots: Query<(&Slot, &mut Transform, &mut Visibility)>,
) {
    let indoors = inside.0.is_some();
    if indoors != *was_inside {
        *was_inside = indoors;
        for (_, _, mut seen) in &mut slots {
            seen.set_if_neq(Visibility::Hidden);
        }
    }
    let fresh: Vec<(usize, Transform)> = holes
        .read()
        .map(|hole| {
            let slot = next.0;
            next.0 = (next.0 + 1) % POOL;
            (slot, lay(hole, slot))
        })
        .collect();
    if fresh.is_empty() {
        return;
    }
    for (slot, mut tf, mut seen) in &mut slots {
        if let Some((_, pose)) = fresh.iter().rev().find(|(i, _)| *i == slot.0) {
            *tf = *pose;
            seen.set_if_neq(Visibility::Inherited);
        }
    }
}

/// Le quad à plat sur la surface, tourné et dimensionné un peu différemment d'un trou à l'autre.
fn lay(hole: &BulletHole, slot: usize) -> Transform {
    let normal = hole.normal.normalize_or(Vec3::Y);
    let up = if normal.y.abs() > 0.9 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let k = slot as f32;
    let mut tf = Transform::from_translation(hole.pos + normal * LIFT).looking_to(-normal, up);
    tf.rotate_local_z(k * 2.4);
    tf.with_scale(Vec3::splat(0.8 + 0.4 * (k * 0.618).fract()))
}

/// Trou noir au centre, bord écaillé clair autour, puis poussière qui s'efface.
fn texture() -> Vec<u8> {
    let half = TEXTURE as f32 / 2.0;
    let mut data = Vec::with_capacity(TEXTURE * TEXTURE * 4);
    for y in 0..TEXTURE {
        for x in 0..TEXTURE {
            let (dx, dy) = ((x as f32 + 0.5) / half - 1.0, (y as f32 + 0.5) / half - 1.0);
            let r = dx.hypot(dy);
            let a = dy.atan2(dx);
            // Bord irrégulier : quelques lobes de périodes premières entre elles.
            let chip = 1.0 + 0.16 * (a * 5.0).sin() + 0.11 * (a * 8.0 + 1.3).sin();
            let r = r / chip;
            let (grey, alpha) = if r < 0.17 {
                (10.0, 1.0)
            } else if r < 0.42 {
                let t = (r - 0.17) / 0.25;
                (70.0 + 95.0 * t, 0.95 - 0.25 * t)
            } else {
                (60.0, (0.35 * (1.0 - (r - 0.42) / 0.4)).max(0.0))
            };
            let grey = grey as u8;
            data.extend([grey, grey, grey, (alpha * 255.0) as u8]);
        }
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hole_lies_flat_and_just_off_its_wall() {
        for normal in [Vec3::X, Vec3::NEG_Z, Vec3::Y, Vec3::new(0.6, 0.0, 0.8)] {
            let hole = BulletHole {
                pos: Vec3::new(3.0, 1.5, -2.0),
                normal,
            };
            for slot in 0..POOL {
                let tf = lay(&hole, slot);
                assert!((tf.rotation * Vec3::Z).dot(normal) > 0.999, "face visible");
                assert!((tf.translation - hole.pos).dot(normal) > 0.0);
            }
        }
    }

    #[test]
    fn the_hole_is_dark_inside_and_clear_at_the_edge() {
        let data = texture();
        let at = |x: usize, y: usize| &data[(y * TEXTURE + x) * 4..][..4];
        assert!(at(32, 32)[0] < 20 && at(32, 32)[3] == 255);
        for corner in [(0, 0), (63, 0), (0, 63), (63, 63)] {
            assert_eq!(at(corner.0, corner.1)[3], 0);
        }
    }
}
