use bevy::prelude::*;

use super::{
    PartNode, Surface, WeaponKind, WeaponModel, WeaponPart, WeaponPoints, build_arms, build_weapon,
};
use crate::map::to_mesh;

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WeaponPartNode(pub(crate) PartNode);

#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub(crate) struct WeaponAnchors(pub(crate) WeaponPoints);

pub(crate) fn spawn_weapon_model(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    kind: WeaponKind,
    transform: Transform,
    visibility: Visibility,
) -> Entity {
    let model = build_weapon(kind);
    spawn_model(commands, meshes, materials, model, transform, visibility)
}

fn spawn_model(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    model: WeaponModel,
    transform: Transform,
    visibility: Visibility,
) -> Entity {
    let points = model.points;
    let root = commands
        .spawn((
            Name::new(model.kind.display_name()),
            WeaponAnchors(points),
            transform,
            visibility,
        ))
        .id();
    spawn_parts(commands, meshes, materials, root, model.parts);
    root
}

/// Ajoute les gants et les manches à une arme vue en première personne.
pub(crate) fn add_arms(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    kind: WeaponKind,
    root: Entity,
) {
    spawn_parts(commands, meshes, materials, root, build_arms(kind));
}

fn spawn_parts(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    root: Entity,
    parts: Vec<WeaponPart>,
) {
    for part in parts {
        let label = format!("{:?}", part.node);
        let child = commands
            .spawn((
                Name::new(label),
                WeaponPartNode(part.node),
                Mesh3d(meshes.add(to_mesh(part.mesh))),
                MeshMaterial3d(materials.add(surface_material(part.surface))),
                Transform::default(),
            ))
            .id();
        commands.entity(root).add_children(&[child]);
    }
}

fn surface_material(surface: Surface) -> StandardMaterial {
    let (color, metallic, roughness) = match surface {
        Surface::Polymer => (Color::srgb(0.10, 0.105, 0.11), 0.08, 0.56),
        Surface::DarkSteel => (Color::srgb(0.055, 0.06, 0.07), 0.74, 0.44),
        Surface::Steel => (Color::srgb(0.19, 0.20, 0.22), 0.82, 0.3),
        Surface::Aluminum => (Color::srgb(0.32, 0.34, 0.37), 0.86, 0.28),
        Surface::Wood => (Color::srgb(0.34, 0.20, 0.105), 0.04, 0.62),
        Surface::Rubber => (Color::srgb(0.055, 0.052, 0.05), 0.0, 0.82),
        Surface::Brass => (Color::srgb(0.55, 0.35, 0.08), 0.82, 0.3),
        Surface::Blade => (Color::srgb(0.58, 0.60, 0.63), 0.88, 0.24),
        Surface::OlivePolymer => (Color::srgb(0.17, 0.19, 0.12), 0.05, 0.64),
        Surface::Sand => (Color::srgb(0.36, 0.28, 0.185), 0.12, 0.58),
        Surface::Glove => (Color::srgb(0.045, 0.045, 0.05), 0.0, 0.7),
        Surface::Sleeve => (Color::srgb(0.085, 0.09, 0.105), 0.0, 0.93),
    };
    StandardMaterial {
        base_color: color,
        metallic,
        perceptual_roughness: roughness,
        ..default()
    }
}
