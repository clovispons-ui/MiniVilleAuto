//! Dôme du ciel (P84) : une grande sphère centrée sur la caméra, dessinée par `sky.wesl`. Dégradé
//! de l'horizon au zénith, disque du soleil et de la lune, nuages qui dérivent, étoiles. Tout suit
//! `sky_at` : l'heure et la pluie. La couleur de l'horizon est celle du brouillard, donc les
//! immeubles lointains se fondent dans le ciel.

use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::pbr::{Material, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

use super::Weather;
use super::sky::sky_for;
use crate::core::TimeOfDay;
use crate::map::{Quality, SUN_GLOW, SUN_GLOW_EXPONENT, cinema_on, hdr_on};

/// Rayon du dôme (m) : derrière tout ce qui se voit de loin (relief, tour, lumières), même depuis le
/// bout opposé de la carte, puisque le dôme suit la caméra et pas le relief. Il dépasse le plan
/// lointain de la caméra, qui ne sert qu'à trier ce qu'on dessine : il ne coupe rien.
const RADIUS: f32 = 12_000.0;
/// Part du ciel couverte de nuages par temps sec, et sous la pluie.
const CLOUDS: (f32, f32) = (0.46, 1.0);
/// Éclat du disque du soleil (assez fort pour le bloom) et de la lune.
const SUN_DISC: f32 = 60.0;
const MOON_DISC: f32 = 1.2;

/// Réglages du ciel : même disposition que `struct Sky` de `sky.wesl`.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
struct SkyParams {
    /// rgb : horizon (linéaire) ; w : pluie (0 à 1).
    horizon: Vec4,
    /// rgb : zénith (linéaire) ; w : nuit (0 à 1).
    zenith: Vec4,
    /// xyz : direction du soleil ou de la lune ; w : part de nuages.
    light_dir: Vec4,
    /// rgb : couleur de la lumière (linéaire) ; w : éclat du disque.
    light: Vec4,
    /// rgb : halo autour du soleil, même calcul que le brouillard de Bevy ; w : exposant.
    glow: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone, Default)]
struct SkyMaterial {
    #[uniform(0)]
    params: SkyParams,
}

impl Material for SkyMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/sky.wesl".into()
    }

    /// Pas dans la pré-passe : la SSAO voit alors le ciel « à l'infini ».
    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

#[derive(Component)]
struct SkyDome;

pub fn plugin(app: &mut App) {
    app.add_plugins(MaterialPlugin::<SkyMaterial>::default())
        .add_systems(Startup, spawn_dome)
        .add_systems(Update, update_dome)
        .add_systems(
            PostUpdate,
            follow_camera
                .after(TransformSystems::Propagate)
                .before(bevy::camera::visibility::VisibilitySystems::CheckVisibility),
        );
}

fn spawn_dome(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<SkyMaterial>>,
) {
    // Échelle négative : la sphère est vue de l'intérieur.
    commands.spawn((
        Name::new("Dôme du ciel"),
        SkyDome,
        Mesh3d(meshes.add(Sphere::new(1.0).mesh().uv(32, 16))),
        MeshMaterial3d(materials.add(SkyMaterial::default())),
        Transform::from_scale(Vec3::splat(-1.0)),
        NoFrustumCulling,
        NotShadowCaster,
    ));
}

fn update_dome(
    tod: Res<TimeOfDay>,
    weather: Res<Weather>,
    quality: Res<Quality>,
    exposure: Query<&bevy::camera::Exposure, crate::core::MainCamera>,
    dome: Single<&MeshMaterial3d<SkyMaterial>, With<SkyDome>>,
    mut materials: ResMut<Assets<SkyMaterial>>,
) {
    let s = sky_for(tod.hours, weather.rain, cinema_on(*quality));
    let linear = |c: [f32; 3]| Color::srgb(c[0], c[1], c[2]).to_linear().to_vec3();
    let light = linear(s.light_color);
    let cover = CLOUDS.0 + (CLOUDS.1 - CLOUDS.0) * weather.rain;
    let disc = SUN_DISC + (MOON_DISC - SUN_DISC) * s.night.powf(0.25);
    let disc = disc * s.disc;
    // Même halo que `DistanceFog` : lumière × exposition × couleur × alpha.
    let glow = if hdr_on(*quality) {
        let g = SUN_GLOW.to_linear();
        let ev = exposure.iter().next().copied().unwrap_or_default();
        light * s.lux * ev.exposure() * g.to_vec3() * g.alpha
    } else {
        Vec3::ZERO
    };
    if let Some(mut m) = materials.get_mut(&dome.0) {
        m.params = SkyParams {
            horizon: linear(s.sky).extend(weather.rain),
            zenith: linear(s.zenith).extend(s.night),
            light_dir: Vec3::from(s.light_dir).extend(cover),
            light: light.extend(disc),
            glow: glow.extend(SUN_GLOW_EXPONENT),
        };
    }
}

/// Garde le dôme centré sur la caméra.
fn follow_camera(
    eye: Single<&GlobalTransform, (crate::core::MainCamera, Without<SkyDome>)>,
    mut dome: Single<(&mut Transform, &mut GlobalTransform), With<SkyDome>>,
) {
    let t = Transform::from_translation(eye.translation()).with_scale(Vec3::splat(-RADIUS));
    *dome.0 = t;
    *dome.1 = GlobalTransform::from(t);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Le relief est centré sur la ville, le dôme sur la caméra : du bout de la carte, la colline
    /// d'en face doit rester devant le ciel.
    #[test]
    fn the_hills_stay_in_front_of_the_sky() {
        let horizon = crate::city::profile().horizon.as_ref().expect("horizon");
        let area = crate::map::test_map().play_extent();
        let far = [area.min, area.max]
            .iter()
            .flat_map(|p| p.iter().map(|c| c.abs()))
            .fold(0.0, f32::max);
        assert!(horizon.distance + far * std::f32::consts::SQRT_2 < RADIUS);
    }
}
