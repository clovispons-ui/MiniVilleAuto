//! Cagoule (GTA VI) : une touche la met ou la retire, à pied comme au volant. Masqué, le joueur ne
//! laisse pas son visage dans le signalement de la police (`police::report`). Elle s'achète avec
//! les vêtements.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::PlayerModel;
use super::rig::Humanoid;
use crate::core::{AppState, GameSet};
use crate::input::Action;
use crate::input::feedback::Notice;
use crate::session::estate::Gear;

// --- Réglages -------------------------------------------------------------------------------

/// Demi-largeur, demi-hauteur et demi-profondeur du bonnet, en parts de la taille du joueur.
const HALF: Vec3 = Vec3::new(0.052, 0.076, 0.064);
/// Milieu de la tête par rapport à son articulation, en parts de la taille.
const CENTER: Vec3 = Vec3::new(0.0, 0.056, 0.009);
/// Fente des yeux, sur la sphère unité : bas, haut, et demi-largeur.
const SLOT: (f32, f32) = (0.02, 0.27);
const SLOT_HALF_WIDTH: f32 = 0.74;
/// Finesse du maillage : tranches autour, anneaux de haut en bas.
const SLICES: usize = 40;
const RINGS: usize = 28;
const COLOR: Color = Color::srgb(0.035, 0.035, 0.042);

/// La cagoule portée par le personnage du joueur.
#[derive(Component)]
struct Hood;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (
            toggle_hood.in_set(GameSet::Input),
            wear_hood.in_set(GameSet::Simulation),
        )
            .run_if(in_state(AppState::Playing)),
    );
}

/// Met ou retire la cagoule. Sans cagoule, dit où en trouver une.
fn toggle_hood(
    keys: Res<ButtonInput<Action>>,
    gear: Option<ResMut<Gear>>,
    mut notices: MessageWriter<Notice>,
) {
    let Some(mut gear) = gear.filter(|_| keys.just_pressed(Action::Mask)) else {
        return;
    };
    if !gear.mask {
        notices.write(Notice(
            "Pas de cagoule : achète-la dans un magasin de vêtements".into(),
        ));
        return;
    }
    gear.masked = !gear.masked;
    let state = if gear.masked { "MISE" } else { "RETIRÉE" };
    notices.write(Notice(format!("CAGOULE {state}")));
}

/// Pose la cagoule sur la tête du joueur, ou l'enlève.
fn wear_hood(
    mut commands: Commands,
    gear: Option<Res<Gear>>,
    person: Option<Single<&Humanoid, With<PlayerModel>>>,
    worn: Query<Entity, With<Hood>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let (Some(gear), Some(person)) = (gear, person) else {
        return;
    };
    match (gear.masked, worn.iter().next()) {
        (true, None) => {
            commands.spawn((
                Name::new("Cagoule"),
                Hood,
                Mesh3d(meshes.add(hood_mesh())),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: COLOR,
                    perceptual_roughness: 0.95,
                    reflectance: 0.2,
                    double_sided: true,
                    cull_mode: None,
                    ..default()
                })),
                Transform::from_translation(CENTER * person.look().build.stature)
                    .with_scale(Vec3::splat(person.look().build.stature)),
                Visibility::Inherited,
                ChildOf(person.head()),
            ));
        }
        (false, Some(hood)) => commands.entity(hood).despawn(),
        _ => {}
    }
}

/// Un point de la cagoule dans la direction `d` (unitaire). Sous le menton, elle se resserre sur le
/// cou au lieu de se refermer.
fn hood_point(d: Vec3) -> Vec3 {
    let p = d * HALF;
    if d.y >= 0.0 {
        return p;
    }
    // Du milieu du visage au bas : la largeur ne descend jamais sous celle du cou.
    let ring = Vec2::new(d.x, d.z);
    let around = ring.normalize_or(Vec2::Y);
    let width = ring.length().max(0.80 + 0.20 * (1.0 + d.y));
    Vec3::new(around.x * HALF.x * width, p.y, around.y * HALF.z * width)
}

/// Cette direction est-elle dans la fente des yeux ?
fn in_slot(d: Vec3) -> bool {
    d.z > 0.0 && d.y > SLOT.0 && d.y < SLOT.1 && d.x.abs() < SLOT_HALF_WIDTH
}

/// Bonnet en maille, ouvert en bas et devant les yeux, pour un personnage de 1 m (à l'échelle).
fn hood_mesh() -> Mesh {
    let at = |r: usize, s: usize| {
        // Du sommet jusqu'au bas du cou, sans refermer le dessous.
        let down = r as f32 / RINGS as f32 * std::f32::consts::PI * 0.86;
        let turn = s as f32 / SLICES as f32 * std::f32::consts::TAU;
        Vec3::new(down.sin() * turn.sin(), down.cos(), down.sin() * turn.cos())
    };
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    for r in 0..=RINGS {
        for s in 0..=SLICES {
            let d = at(r, s);
            positions.push(hood_point(d).into());
            normals.push((d / HALF).normalize().into());
        }
    }
    let mut indices: Vec<u32> = Vec::new();
    for r in 0..RINGS {
        for s in 0..SLICES {
            let middle = (at(r, s) + at(r + 1, s + 1)) / 2.0;
            if in_slot(middle) {
                continue;
            }
            let i = (r * (SLICES + 1) + s) as u32;
            let below = i + SLICES as u32 + 1;
            indices.extend([i, below, i + 1, i + 1, below, below + 1]);
        }
    }
    let uvs: Vec<[f32; 2]> = positions.iter().map(|p| [p[0], p[1]]).collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hood_leaves_only_the_eyes_uncovered() {
        assert!(in_slot(Vec3::new(0.2, 0.15, 0.96).normalize()), "les yeux");
        assert!(
            !in_slot(Vec3::new(0.0, -0.3, 0.95).normalize()),
            "la bouche"
        );
        assert!(!in_slot(Vec3::new(0.0, 0.6, 0.8).normalize()), "le front");
        assert!(!in_slot(Vec3::new(0.0, 0.15, -1.0).normalize()), "la nuque");
    }

    #[test]
    fn the_hood_stays_open_around_the_neck() {
        let low = hood_point(Vec3::new(0.05, -0.99, 0.05).normalize());
        assert!(low.xz().length() > 0.75 * HALF.x, "{low}");
        assert!(low.y < -0.9 * HALF.y);
    }

    fn pressed(mask: bool) -> (bool, String) {
        let mut app = App::new();
        app.init_resource::<ButtonInput<Action>>()
            .insert_resource(Gear {
                mask,
                ..Gear::default()
            })
            .add_message::<Notice>()
            .add_systems(Update, toggle_hood);
        app.world_mut()
            .resource_mut::<ButtonInput<Action>>()
            .press(Action::Mask);
        app.update();
        let said = app
            .world_mut()
            .resource_mut::<Messages<Notice>>()
            .drain()
            .next()
            .expect("un message");
        (app.world().resource::<Gear>().masked, said.0)
    }

    #[test]
    fn the_key_only_works_with_a_hood_in_the_pocket() {
        assert_eq!(pressed(true), (true, "CAGOULE MISE".to_owned()));
        assert!(!pressed(false).0);
    }
}
