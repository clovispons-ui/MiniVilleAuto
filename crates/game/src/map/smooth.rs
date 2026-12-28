//! Ce qui évite les saccades quand on roule vite ou qu'on survole la ville : encombrement des
//! maillages calculé une seule fois, physique qui ne court pas après son retard.

use std::time::Duration;

use bevy::prelude::*;

/// Temps de jeu rattrapé au maximum en une image. Bevy accepte 250 ms par défaut : après un à-coup,
/// l'image suivante calcule 16 pas de physique, ce qui en fait un deuxième.
const CATCH_UP: Duration = Duration::from_millis(100);

/// Range dans chaque maillage son encombrement (`final_aabb`). Sans lui, Bevy relit tous les
/// sommets dès qu'un objet apparaît ou change de maillage : un chunk de décor en a des dizaines de
/// milliers, et une voiture rapide en croise plusieurs par seconde.
///
/// `get_mut_untracked` : la donnée dessinée n'a pas changé, il ne faut pas la renvoyer.
fn store_bounds(mut events: MessageReader<AssetEvent<Mesh>>, mut meshes: ResMut<Assets<Mesh>>) {
    for event in events.read() {
        let (AssetEvent::Added { id } | AssetEvent::Modified { id }) = event else {
            continue;
        };
        if let Some(mesh) = meshes.bypass_change_detection().get_mut_untracked(*id) {
            measure(mesh);
        }
    }
}

/// Calcule l'encombrement d'un maillage d'après ses positions.
fn measure(mesh: &mut Mesh) {
    use bevy::mesh::VertexAttributeValues::Float32x3;
    let Ok(Float32x3(points)) = mesh.try_attribute(Mesh::ATTRIBUTE_POSITION) else {
        return; // déjà parti vers la carte graphique, ou compressé : Bevy l'a mesuré
    };
    let Some(first) = points.first().map(|p| Vec3::from(*p)) else {
        return;
    };
    let (lo, hi) = points.iter().fold((first, first), |(lo, hi), p| {
        let p = Vec3::from(*p);
        (lo.min(p), hi.max(p))
    });
    mesh.final_aabb = Some(bevy::shape::Aabb3d::from_min_max(lo, hi));
}

/// En jeu normal seulement : un scénario ou un banc tourne à quelques images par seconde en rendu
/// logiciel, il doit garder son horloge.
fn cap_catch_up(mut time: ResMut<Time<Virtual>>) {
    if !crate::hud::staged() {
        time.set_max_delta(CATCH_UP);
    }
}

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, cap_catch_up)
        .add_systems(PreUpdate, store_bounds);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::camera::primitives::MeshAabb;

    #[test]
    fn the_stored_bounds_are_the_real_ones() {
        let mut mesh = Mesh::from(Cuboid::new(2.0, 4.0, 6.0));
        let real = mesh.get_aabb().expect("un cube a un encombrement");
        assert!(mesh.final_aabb.is_none(), "Bevy ne le range pas tout seul");
        measure(&mut mesh);
        assert!(mesh.final_aabb.is_some());
        let stored = mesh.get_aabb().expect("toujours là");
        assert!(stored.center.abs_diff_eq(real.center, 1e-5));
        assert!(stored.half_extents.abs_diff_eq(real.half_extents, 1e-5));
    }

    #[test]
    fn a_new_mesh_is_measured_without_being_marked_as_modified() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .add_systems(PreUpdate, store_bounds);
        let id = app
            .world_mut()
            .resource_mut::<Assets<Mesh>>()
            .add(Cuboid::new(1.0, 1.0, 1.0));
        app.update();
        app.update();
        let meshes = app.world().resource::<Assets<Mesh>>();
        assert!(meshes.get(&id).is_some_and(|m| m.final_aabb.is_some()));
        app.update();
        let events = app.world().resource::<Messages<AssetEvent<Mesh>>>();
        let modified = events
            .iter_current_update_messages()
            .any(|e| matches!(e, AssetEvent::Modified { .. }));
        assert!(!modified, "sinon il serait renvoyé à la carte graphique");
    }
}
