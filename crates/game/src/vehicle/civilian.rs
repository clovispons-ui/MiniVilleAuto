//! Voitures civiles du catalogue (P31) créées hors du stationnement : celles du trafic (P34).

use bevy::mesh::MeshTag;
use bevy::prelude::*;

use super::car_physics;
pub use super::catalog::Chic;
use super::catalog::{self, SPECS};
use super::fleet::{Fleet, PaintPart, SceneInfo};
use super::skin::CarSkin;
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
    fleet: &Fleet,
    spec: usize,
    paint: usize,
    pos: Vec2,
    dir: Vec2,
) -> Entity {
    let model = Model { spec, paint };
    let spec = &SPECS[spec];
    let size = fleet.size(spec.body());
    let car = commands
        .spawn((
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
        ))
        .id();
    fleet.attach(commands, car, spec.body(), paint);
    car
}

/// Demande de repeinture, posée sur une voiture du catalogue (carrosserie, P40) : les pièces
/// peintes reçoivent le matériau de la peinture demandée (indice dans la palette), la tôle est
/// redressée et le moteur réparé.
#[derive(Component, Debug, Clone, Copy)]
pub struct Repaint(pub usize);

pub(super) fn apply_repaint(
    mut commands: Commands,
    fleet: Res<Fleet>,
    cars: Query<(Entity, &Model, &Repaint)>,
    children: Query<&Children>,
    mut parts: Query<(&mut MeshMaterial3d<CarSkin>, Option<&mut MeshTag>), With<PaintPart>>,
    mut scenes: Query<&mut SceneInfo>,
    mut health: Query<&mut VehicleHealth>,
    mut crumpled: Query<(&mut Mesh3d, &super::dents::Crumpled)>,
) {
    for (car, model, repaint) in &cars {
        // Une épave remise à neuf pourra de nouveau exploser.
        commands
            .entity(car)
            .remove::<(Repaint, super::explosion::Exploded)>();
        super::dents::straighten(&mut commands, car, &children, &mut crumpled);
        if let Ok(mut health) = health.get_mut(car) {
            *health = VehicleHealth::default();
        }
        if !SPECS[model.spec].paintable {
            continue;
        }
        let Some(metallic) = children
            .iter_descendants(car)
            .find_map(|e| scenes.get(e).ok().map(|s| s.metallic))
        else {
            continue;
        };
        // La repeinture laisse la carrosserie propre (les vitres gardent leur voile).
        let paint = fleet.repaint_material(repaint.0, metallic, 0);
        // Voiture importée : la teinte est dans l'étiquette, le matériau ne change pas.
        let tag = fleet.tag(SPECS[model.spec].body(), repaint.0, 0);
        for e in children.iter_descendants(car) {
            if let Ok(mut scene) = scenes.get_mut(e) {
                if tag == 0 {
                    scene.paint = paint.clone();
                }
                scene.tag = tag;
            }
            match parts.get_mut(e) {
                Ok((_, Some(mut t))) => *t = MeshTag::new(tag),
                Ok((mut mat, None)) => mat.0 = paint.clone(),
                Err(_) => {}
            }
        }
        commands.entity(car).insert(Model {
            spec: model.spec,
            paint: repaint.0,
        });
    }
}
