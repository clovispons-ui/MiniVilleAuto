//! Reflet miroir de l'eau plate (qualité Cinéma) : une seconde caméra, symétrique de celle du
//! joueur par rapport au plan de l'eau, dessine la ville à l'envers dans une image. Le shader de
//! l'eau (`water.wesl`) et celui des sols (`road.wesl`, flaques) la lisent ensuite.
//!
//! Une seule caméra miroir, donc un seul plan à la fois : la rivière quand elle est proche, sinon
//! la chaussée quand il pleut. Loin de l'eau et par temps sec, elle est éteinte et ne coûte rien.
//! Base : exemple `mirror` de Bevy 0.20.1 (MIT / Apache-2.0).

use bevy::camera::{CameraUpdateSystems, Hdr, RenderTarget};
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::view::{DebandDither, Msaa, Tonemapping};
use bevy::window::PrimaryWindow;

use super::fine::WaterMaterial;
use super::props::point_in_ring;
use super::puddles::RoadMaterial;
use super::quality::{Quality, cinema_on};
use super::{NightLit, water_y};
use crate::core::{MainCamera, MapData, MirrorCamera};
use crate::interior::Inside;
use crate::world::Weather;

/// Côté de l'image du reflet, en part de la fenêtre : les vagues la déforment, la pleine taille ne
/// se verrait pas.
const MIRROR_SCALE: f32 = 0.6;
/// La rivière se reflète si on en est à moins de `RIVER_NEAR` m, plus `RIVER_PER_METRE` par mètre
/// de hauteur (en avion, on la voit de loin).
const RIVER_NEAR: f32 = 70.0;
const RIVER_PER_METRE: f32 = 8.0;
/// Humidité du sol à partir de laquelle la chaussée devient un miroir, et hauteur maximale de la
/// caméra : d'en haut, les flaques ne se voient plus.
const STREET_WET: f32 = 0.25;
const STREET_MAX_EYE: f32 = 25.0;
/// La coupe passe juste au-dessus du plan : l'eau elle-même ne se dessine pas dans son reflet.
const CLIP_LIFT: f32 = 0.03;

/// Ce que reflète la caméra miroir en ce moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reflecting {
    #[default]
    Nothing,
    River,
    Street,
}

impl Reflecting {
    /// Hauteur du plan du miroir.
    fn plane(self) -> f32 {
        match self {
            Reflecting::River => water_y(),
            _ => 0.0,
        }
    }
}

/// Choisit le miroir. `eye` : hauteur de la caméra au-dessus du sol ; `river` : distance à la
/// rivière (m, 0 au-dessus d'elle) ; `wet` : humidité du sol.
pub fn choose(cinema: bool, eye: f32, river: f32, wet: f32) -> Reflecting {
    if !cinema {
        Reflecting::Nothing
    } else if river < RIVER_NEAR + RIVER_PER_METRE * eye.max(0.0) {
        Reflecting::River
    } else if wet > STREET_WET && eye > 0.0 && eye < STREET_MAX_EYE {
        Reflecting::Street
    } else {
        Reflecting::Nothing
    }
}

/// Distance de `p` à l'anneau `ring` (0 dedans).
fn ring_distance(p: [f32; 2], ring: &[[f32; 2]]) -> f32 {
    if point_in_ring(p, ring) {
        return 0.0;
    }
    let p = Vec2::from(p);
    (0..ring.len())
        .map(|i| {
            let (a, b) = (Vec2::from(ring[i]), Vec2::from(ring[(i + 1) % ring.len()]));
            let ab = b - a;
            let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
            p.distance(a + ab * t)
        })
        .fold(f32::INFINITY, f32::min)
}

/// Caméra symétrique de `eye` par rapport au plan horizontal de hauteur `y`. La symétrie se fait
/// sur la matrice : elle retourne l'image, ce qu'une rotation seule ne sait pas faire.
pub fn mirrored(eye: &Transform, y: f32) -> Transform {
    let flip = Mat4::from_translation(Vec3::Y * 2.0 * y) * Mat4::from_scale(Vec3::new(1., -1., 1.));
    Transform::from_matrix(flip * eye.to_matrix())
}

/// Plan de coupe `(normale, distance)` dans le repère de la caméra `cam` : on garde ce qui est
/// au-dessus de `y`. Sans lui, ce qui est sous l'eau masquerait le reflet.
pub fn clip_plane(cam: &Transform, y: f32) -> Vec4 {
    let m = Mat3::from_mat4(cam.to_matrix());
    (m.transpose() * Vec3::Y).extend(cam.translation.y - y)
}

/// État du miroir : l'image du reflet et ce qu'elle montre.
#[derive(Resource, Default)]
pub struct Mirror {
    image: Option<Handle<Image>>,
    showing: Reflecting,
    /// `--no-mirror` : reflet calculé seulement (essais, machine trop lente).
    off: bool,
}

pub fn plugin(app: &mut App) {
    app.insert_resource(Mirror {
        off: std::env::args().any(|a| a == "--no-mirror"),
        ..default()
    })
    .add_systems(
        PostUpdate,
        (aim_mirror, share_mirror)
            .chain()
            .after(super::CameraPlaced)
            .before(CameraUpdateSystems)
            .before(TransformSystems::Propagate),
    );
}

/// Pose la caméra miroir sous le plan choisi, avec une image à la taille de la fenêtre.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn aim_mirror(
    mut commands: Commands,
    mut mirror: ResMut<Mirror>,
    mut images: ResMut<Assets<Image>>,
    (quality, weather): (Res<Quality>, Res<Weather>),
    map: Option<Res<MapData>>,
    inside: Option<Res<Inside>>,
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    main: Option<Single<(&Transform, &Projection), MainCamera>>,
    mut camera: Query<
        (Entity, &mut Camera, &mut Transform, &mut Projection),
        (With<MirrorCamera>, Without<super::Sun>),
    >,
) {
    let (Some(main), Some(window), Some(map)) = (main, window, map) else {
        return;
    };
    let (eye, projection) = main.into_inner();
    let Projection::Perspective(lens) = projection else {
        return;
    };
    let at = [eye.translation.x, eye.translation.z];
    let on = cinema_on(*quality) && !mirror.off && inside.is_none_or(|i| i.0.is_none());
    let river = if on {
        super::pond::rivers(map.navigable())
            .map(|a| ring_distance(at, &a.outer))
            .fold(f32::INFINITY, f32::min)
    } else {
        f32::INFINITY
    };
    let mut showing = choose(on, eye.translation.y, river, weather.wet);
    let y = showing.plane();
    // Sous le plan (caméra au ras de l'eau) : pas de reflet possible.
    if eye.translation.y - y < CLIP_LIFT * 2.0 {
        showing = Reflecting::Nothing;
    }
    if mirror.showing != showing {
        mirror.showing = showing;
    }
    let shown = showing != Reflecting::Nothing;
    if !shown {
        for (_, mut camera, ..) in &mut camera {
            if camera.is_active {
                camera.is_active = false;
            }
        }
        return;
    }

    let size = (window.physical_size().as_vec2() * MIRROR_SCALE)
        .as_uvec2()
        .max(UVec2::splat(16));
    let current = mirror
        .image
        .clone()
        .filter(|h| images.get(h).is_some_and(|i| i.size() == size));
    let fresh = current.is_none();
    let image = current.unwrap_or_else(|| {
        // Flottants : le reflet garde les vraies intensités (néons, soleil), comme la vue du joueur.
        let image = images.add(Image::new_target_texture(
            size.x,
            size.y,
            TextureFormat::Rgba16Float,
            None,
        ));
        mirror.image = Some(image.clone());
        image
    });

    let pose = mirrored(eye, y);
    let lens = Projection::Perspective(PerspectiveProjection {
        near_clip_plane: clip_plane(&pose, y + CLIP_LIFT),
        ..lens.clone()
    });
    match camera.single_mut() {
        Ok((entity, mut camera, mut transform, mut projection)) => {
            camera.is_active = true;
            *transform = pose;
            *projection = lens;
            if fresh {
                commands
                    .entity(entity)
                    .insert(RenderTarget::Image(image.into()));
            }
        }
        Err(_) => {
            commands.spawn((
                Name::new("Caméra miroir"),
                MirrorCamera,
                Camera3d::default(),
                Camera {
                    // Avant la caméra du joueur, qui lit l'image. La symétrie retourne les
                    // triangles : on inverse aussi les faces cachées.
                    order: -1,
                    invert_culling: true,
                    ..default()
                },
                RenderTarget::Image(image.into()),
                Hdr,
                // Pas de tonemapping ici : il se fait une seule fois, sur l'image finale.
                Tonemapping::None,
                DebandDither::Disabled,
                Msaa::Off,
                // `world::apply_sky` règle ce brouillard comme celui de la caméra du joueur.
                DistanceFog {
                    falloff: FogFalloff::Linear {
                        start: 200.0,
                        end: 900.0,
                    },
                    ..default()
                },
                pose,
                lens,
            ));
        }
    }
}

/// Donne l'image aux matériaux qui la lisent, et leur dit si elle les concerne.
fn share_mirror(
    mirror: Res<Mirror>,
    lit: Option<Res<NightLit>>,
    mut waters: ResMut<Assets<WaterMaterial>>,
    mut grounds: ResMut<Assets<RoadMaterial>>,
    mut last: Local<Option<(Option<Handle<Image>>, Reflecting, usize)>>,
) {
    let Some(lit) = lit else { return };
    let now = (mirror.image.clone(), mirror.showing, waters.len());
    if last.as_ref() == Some(&now) {
        return;
    }
    let flag = |r| if mirror.showing == r { 1.0 } else { 0.0 };
    for (_, m) in waters.iter_mut() {
        let river = m.extension.params.bottom.w == 0.0;
        m.extension.mirror = mirror.image.clone();
        m.extension.params.sky_low.w = if river { flag(Reflecting::River) } else { 0.0 };
    }
    for handle in &lit.grounds {
        if let Some(mut m) = grounds.get_mut(handle) {
            m.extension.mirror = mirror.image.clone();
            m.extension.params.sky_high.w = flag(Reflecting::Street);
        }
    }
    *last = Some(now);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_river_wins_then_the_wet_street() {
        assert_eq!(choose(false, 2.0, 0.0, 1.0), Reflecting::Nothing);
        assert_eq!(choose(true, 2.0, 0.0, 1.0), Reflecting::River);
        assert_eq!(choose(true, 2.0, 300.0, 1.0), Reflecting::Street);
        assert_eq!(choose(true, 2.0, 300.0, 0.0), Reflecting::Nothing);
        // En hauteur, la rivière se voit de plus loin et les flaques plus du tout.
        assert_eq!(choose(true, 60.0, 300.0, 1.0), Reflecting::River);
        assert_eq!(choose(true, 60.0, 5000.0, 1.0), Reflecting::Nothing);
        // Au ras de l'eau, sous les quais : toujours la rivière.
        assert_eq!(choose(true, -4.0, 0.0, 0.0), Reflecting::River);
    }

    #[test]
    fn distance_to_the_river() {
        let ring = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        assert_eq!(ring_distance([5.0, 5.0], &ring), 0.0);
        assert!((ring_distance([15.0, 5.0], &ring) - 5.0).abs() < 1e-4);
        assert!((ring_distance([13.0, 14.0], &ring) - 5.0).abs() < 1e-4);
    }

    #[test]
    fn the_mirror_camera_sees_the_reflected_point_at_the_same_place() {
        let y = -6.0;
        let eye =
            Transform::from_xyz(3.0, 1.5, 8.0).looking_at(Vec3::new(-4.0, -2.0, -20.0), Vec3::Y);
        let cam = mirrored(&eye, y);
        assert!((cam.translation.y - (2.0 * y - 1.5)).abs() < 1e-4);
        // Un point et son symétrique : même place dans les deux vues.
        let p = Vec3::new(-6.0, 4.0, -30.0);
        let image = Vec3::new(p.x, 2.0 * y - p.y, p.z);
        let a = eye.to_matrix().inverse().transform_point3(image);
        let b = cam.to_matrix().inverse().transform_point3(p);
        assert!(a.distance(b) < 1e-2, "{a:?} contre {b:?}");
    }

    #[test]
    fn the_clip_plane_keeps_what_is_above_the_water() {
        let y = -6.0;
        let eye =
            Transform::from_xyz(3.0, 1.5, 8.0).looking_at(Vec3::new(-4.0, -2.0, -20.0), Vec3::Y);
        let cam = mirrored(&eye, y);
        let c = clip_plane(&cam, y);
        let side = |p: Vec3| {
            let v = cam.to_matrix().inverse().transform_point3(p);
            c.truncate().dot(v) + c.w
        };
        assert!((side(Vec3::new(0.0, y + 2.0, -10.0)) - 2.0).abs() < 1e-2);
        assert!((side(Vec3::new(9.0, y - 3.0, 4.0)) + 3.0).abs() < 1e-2);
    }
}
