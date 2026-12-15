//! Qualité graphique : ombres, brouillard, plan lointain et ambiance de nuit tombante.

use bevy::light::CascadeShadowConfigBuilder;
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;

/// Couleur du ciel et du brouillard (nuit tombante, bleu-gris).
pub const FOG_COLOR: Color = Color::srgb(0.16, 0.18, 0.27);
/// Lumière chaude de fin de journée.
const SUN_COLOR: Color = Color::srgb(1.0, 0.78, 0.52);
/// Ambiante bleutée.
const AMBIENT_COLOR: Color = Color::srgb(0.55, 0.65, 0.95);
/// Distance d'ombre (une seule cascade) en Medium.
const SHADOW_DISTANCE: f32 = 80.0;
/// Marge entre la fin du brouillard et le plan lointain de la caméra.
const FAR_MARGIN: f32 = 10.0;

/// Niveau de qualité, éditable dans l'inspecteur (`--low` au lancement pour Low).
#[derive(Resource, Reflect, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[reflect(Resource)]
pub enum Quality {
    Low,
    #[default]
    Medium,
}

/// Distance (m) à laquelle le brouillard atteint sa densité maximale.
pub fn fog_end(q: Quality) -> f32 {
    match q {
        Quality::Low => 150.0,
        Quality::Medium => 220.0,
    }
}

/// Seul le Medium projette des ombres.
pub fn shadows_on(q: Quality) -> bool {
    q == Quality::Medium
}

/// Plan lointain : juste après le brouillard, pour ne pas dessiner ce qu'on ne voit plus.
pub fn far_plane(q: Quality) -> f32 {
    fog_end(q) + FAR_MARGIN
}

/// Marqueur du soleil (lumière directionnelle).
#[derive(Component)]
pub struct Sun;

/// Lumière du soleil, ambiante et couleur du ciel (une fois au démarrage).
pub fn spawn_lights(mut commands: Commands) {
    commands.insert_resource(GlobalAmbientLight {
        color: AMBIENT_COLOR,
        brightness: 250.0,
        ..default()
    });
    commands.insert_resource(ClearColor(FOG_COLOR));
    commands.spawn((
        Name::new("Sun"),
        Sun,
        DirectionalLight {
            color: SUN_COLOR,
            illuminance: 7_000.0,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(-1.0, 2.0, 1.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

/// Applique la qualité au soleil et aux caméras, quand elle change ou qu'une caméra apparaît.
pub fn apply_quality(
    mut commands: Commands,
    quality: Res<Quality>,
    new_cameras: Query<(), Added<Camera3d>>,
    mut cameras: Query<(Entity, &mut Projection), With<Camera3d>>,
    mut suns: Query<(Entity, &mut DirectionalLight), With<Sun>>,
) {
    if !quality.is_changed() && new_cameras.is_empty() {
        return;
    }
    let q = *quality;
    for (sun, mut light) in &mut suns {
        light.shadow_maps_enabled = shadows_on(q);
        commands.entity(sun).insert(
            CascadeShadowConfigBuilder {
                num_cascades: 1,
                maximum_distance: SHADOW_DISTANCE,
                ..default()
            }
            .build(),
        );
    }
    for (camera, mut projection) in &mut cameras {
        if let Projection::Perspective(p) = projection.as_mut() {
            p.far = far_plane(q);
        }
        commands.entity(camera).insert(DistanceFog {
            color: FOG_COLOR,
            falloff: FogFalloff::Linear {
                start: fog_end(q) * 0.5,
                end: fog_end(q),
            },
            ..default()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_fog_is_closer_and_has_no_shadows() {
        assert_eq!(fog_end(Quality::Low), 150.0);
        assert_eq!(fog_end(Quality::Medium), 220.0);
        assert!(!shadows_on(Quality::Low));
        assert!(shadows_on(Quality::Medium));
    }

    #[test]
    fn far_plane_is_just_past_fog() {
        for q in [Quality::Low, Quality::Medium] {
            assert!(far_plane(q) > fog_end(q));
            assert!(far_plane(q) < fog_end(q) * 1.2);
        }
    }
}
