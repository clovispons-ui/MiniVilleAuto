//! Voitures civiles du catalogue (P31) créées hors du stationnement : celles du trafic (P34).

use bevy::prelude::*;

use super::car_physics;
pub use super::catalog::Chic;
use super::catalog::{self, SPECS};
use super::paint::Paint;
use crate::core::{MapData, Model, Vehicle, VehicleHealth, VehicleInput, XorShift64};

/// Chic des quartiers : place, mairie, banques et quais (bords de l'eau, hors bords de zone).
pub fn chic(map: &MapData) -> Chic {
    let mut chic = Chic::default();
    chic.points.extend(
        map.landmarks
            .iter()
            .filter(|l| matches!(l.kind.as_str(), "square" | "townhall"))
            .map(|l| l.pos),
    );
    chic.points
        .extend(map.pois.iter().filter(|p| p.kind == "bank").map(|p| p.pos));
    // Les anneaux d'eau sont coupés sur la zone des données : on ignore les arêtes de coupe.
    let (lo, hi) = (map.data_bbox.min, map.data_bbox.max);
    let on_cut = |a: [f32; 2], b: [f32; 2]| {
        (0..2).any(|k| {
            [lo[k], hi[k]]
                .iter()
                .any(|&e| (a[k] - e).abs() < 0.5 && (b[k] - e).abs() < 0.5)
        })
    };
    for area in &map.water {
        let ring = &area.outer;
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            if !on_cut(a, b) {
                chic.edges.push((a, b));
            }
        }
    }
    chic
}

/// Modèle (indice dans `SPECS`) et peinture tirés selon le chic du quartier de `pos`.
pub fn random_car(chic: &Chic, pos: [f32; 2], rng: &mut XorShift64) -> (usize, usize) {
    let spec = catalog::pick_spec(&SPECS, chic.at(pos), rng.next_f32());
    (
        spec,
        catalog::pick_paint(SPECS[spec].brand, rng.next_f32(), rng.next_f32()),
    )
}

/// Crée la voiture `spec` (indice dans `SPECS`) en `pos` (plan `[x, z]`), tournée vers `dir`. Elle a sa physique, sa
/// santé, son comportement et sa scène peinte ; à l'appelant d'ajouter ce qui la rend
/// « trafic », « garée »…
pub fn spawn(
    commands: &mut Commands,
    assets: &AssetServer,
    spec: usize,
    paint: usize,
    pos: Vec2,
    dir: Vec2,
) -> Entity {
    let model = Model { spec, paint };
    let spec = &SPECS[spec];
    let size = spec.model.size();
    let mut car = commands.spawn((
        Name::new(spec.full_name()),
        Vehicle {
            kind: spec.kind,
            value: spec.value,
        },
        spec.handling,
        model,
        VehicleHealth::default(),
        VehicleInput::default(),
        Transform::from_xyz(pos.x, size.y / 2.0, pos.y)
            .looking_to(Vec3::new(dir.x, 0.0, dir.y), Vec3::Y),
        Visibility::default(),
        car_physics(size),
    ));
    car.with_children(|c| {
        let mut scene = c.spawn(spec.model.scene(assets));
        if spec.paintable {
            scene.insert(Paint(paint));
        }
    });
    car.id()
}

/// Demande de repeinture, posée sur une voiture du catalogue (carrosserie, P40) : la scène
/// peinte est remplacée par une neuve à la peinture demandée (indice dans la palette).
#[derive(Component, Debug, Clone, Copy)]
pub struct Repaint(pub usize);

pub(super) fn apply_repaint(
    mut commands: Commands,
    assets: Res<AssetServer>,
    cars: Query<(Entity, &Model, &Repaint, Option<&Children>)>,
    scenes: Query<(), With<super::visual::CarScene>>,
) {
    for (car, model, repaint, children) in &cars {
        let spec = &SPECS[model.spec];
        commands.entity(car).remove::<Repaint>();
        if !spec.paintable {
            continue;
        }
        for scene in children
            .into_iter()
            .flatten()
            .filter(|c| scenes.contains(**c))
        {
            commands.entity(*scene).despawn();
        }
        commands.entity(car).insert(Model {
            spec: model.spec,
            paint: repaint.0,
        });
        commands.entity(car).with_children(|c| {
            c.spawn((spec.model.scene(&assets), Paint(repaint.0)));
        });
    }
}
