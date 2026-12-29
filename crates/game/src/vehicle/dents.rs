//! Tôle froissée : un choc enfonce la carrosserie là où il a eu lieu, comme dans GTA.
//!
//! Toutes les voitures d'un modèle partagent les mêmes maillages. La première bosse donne donc à
//! la voiture touchée sa propre copie, dont on déplace les sommets proches du contact. Les bosses
//! sont gardées sur la voiture (`Dents`) dans le repère de sa fiche : quand le niveau détaillé
//! disparaît puis revient, elles y sont remises. Le niveau simple, vu de loin, reste intact.

use std::collections::HashMap;

use avian3d::prelude::Collisions;
use bevy::mesh::{VertexAttributeValues, octahedral_decode_signed, octahedral_encode_signed};
use bevy::prelude::*;

use super::explosion::Exploded;
use super::visual::Rig;

/// Choc (m/s) à partir duquel la tôle se marque, enfoncement par m/s et enfoncement maximal
/// cumulé à un même endroit (m).
pub(super) const MIN_DV: f32 = 3.5;
const DEPTH_PER_MS: f32 = 0.028;
const MAX_DEPTH: f32 = 0.42;
/// Étendue d'une bosse (m) : vers l'intérieur de la voiture, en largeur (au moins, au plus) et en
/// hauteur.
const REACH_IN: f32 = 1.0;
const REACH_SIDE: (f32, f32) = (0.55, 1.25);
const REACH_UP: f32 = 0.95;
/// Froissement : part de l'enfoncement qui varie d'un pli à l'autre, hauteur des plis du capot
/// (part de l'enfoncement), et plis par mètre en largeur, en hauteur et vers l'intérieur (rad/m).
const CRUMPLE: f32 = 0.4;
const BUCKLE: f32 = 0.35;
const FOLDS: Vec3 = Vec3::new(9.0, 11.0, 14.0);
/// Une voiture ne compte qu'un choc par intervalle (s), et garde au plus ce nombre de bosses.
const COOLDOWN: f32 = 0.2;
const MAX_DENTS: usize = 14;

/// Un choc sur la voiture `car`, au point `at` ; `push` : vitesse qu'il lui a donnée (monde, m/s).
/// `width` : largeur du contact (m).
#[derive(Message, Debug, Clone, Copy)]
pub(super) struct Impact {
    pub(super) car: Entity,
    pub(super) at: Vec3,
    pub(super) push: Vec3,
    pub(super) width: f32,
}

/// Une bosse, dans le repère de la fiche (avant +Z, sol à Y = 0).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Dent {
    at: Vec3,
    /// Sens de l'enfoncement (unitaire).
    push: Vec3,
    depth: f32,
    side: f32,
}

/// Bosses d'une voiture, dans l'ordre où elles sont arrivées.
#[derive(Component, Default, Debug)]
pub(super) struct Dents {
    list: Vec<Dent>,
    last: f32,
}

/// Pièce de carrosserie qui se froisse (niveaux moyen et détaillé, portes).
#[derive(Component)]
pub(super) struct Crushable;

/// Pièce froissée : son maillage d'origine, et le nombre de bosses déjà appliquées.
#[derive(Component)]
pub(super) struct Crumpled {
    clean: Handle<Mesh>,
    done: usize,
}

impl Dent {
    /// Axes de la bosse : vers l'intérieur, en largeur, en hauteur.
    fn axes(&self) -> (Vec3, Vec3, Vec3) {
        let up = if self.push.y.abs() > 0.7 {
            Vec3::Z
        } else {
            Vec3::Y
        };
        let side = self.push.cross(up).normalize_or(Vec3::X);
        (self.push, side, side.cross(self.push))
    }

    /// Part de l'enfoncement en `p` : 1 au point de contact, 0 au bord de la bosse.
    fn weight(&self, p: Vec3) -> f32 {
        let (inward, side, up) = self.axes();
        let q = p - self.at;
        let (along, side, rise) = (
            q.dot(inward) / REACH_IN,
            q.dot(side) / self.side,
            q.dot(up) / REACH_UP,
        );
        (1.0 - along * along - side * side - rise * rise)
            .max(0.0)
            .powi(2)
    }

    /// Déplacement de la tôle en `p` : enfoncée vers l'intérieur, plus ou moins d'un pli à
    /// l'autre, et ondulée de bas en haut (le capot se plie).
    fn shift(&self, p: Vec3) -> Vec3 {
        let weight = self.weight(p);
        if weight == 0.0 {
            return Vec3::ZERO;
        }
        let (inward, side, up) = self.axes();
        let q = p - self.at;
        let seed = self.at.dot(Vec3::new(5.0, 3.0, 7.0));
        let (along, side, rise) = (q.dot(inward), q.dot(side), q.dot(up));
        let folds = (side * FOLDS.x + seed).sin() * (rise * FOLDS.y + side * 3.0).cos();
        let wave = (along * FOLDS.z + side * 2.5 + seed).sin();
        let push = self.depth * weight;
        inward * push * (1.0 + CRUMPLE * folds) + up * push * BUCKLE * wave
    }

    /// Déplace un sommet ; rend aussi sa nouvelle normale. `None` : hors de la bosse.
    fn bend(&self, p: Vec3, normal: Vec3) -> Option<(Vec3, Vec3)> {
        const STEP: f32 = 0.01;
        let shift = self.shift(p);
        if shift == Vec3::ZERO {
            return None;
        }
        // La normale suit l'inverse transposée de la déformation, mesurée autour du sommet.
        let slope = |axis: Vec3| axis + (self.shift(p + axis * STEP) - shift) / STEP;
        let bend = Mat3::from_cols(slope(Vec3::X), slope(Vec3::Y), slope(Vec3::Z));
        let bent = if bend.determinant() > 0.05 {
            (bend.inverse().transpose() * normal).normalize_or(normal)
        } else {
            normal
        };
        Some((p + shift, bent))
    }
}

impl Dents {
    /// Ajoute un choc de `dv` m/s en `at`. Les chocs répétés au même endroit s'enfoncent de moins
    /// en moins. Rend faux si la tôle n'a pas bougé.
    fn hit(&mut self, at: Vec3, push: Vec3, dv: f32, width: f32) -> bool {
        let already: f32 = self.list.iter().map(|d| d.depth * d.weight(at)).sum();
        let depth = (dv * DEPTH_PER_MS).min(MAX_DEPTH - already);
        let push = push.normalize_or_zero();
        if self.list.len() >= MAX_DENTS || depth < 0.03 || push == Vec3::ZERO {
            return false;
        }
        self.list.push(Dent {
            at,
            push,
            depth,
            side: (width * 0.5 + 0.45).clamp(REACH_SIDE.0, REACH_SIDE.1),
        });
        true
    }
}

/// Froisse le maillage ; rend faux si ses sommets sont dans un format inconnu.
fn bend_mesh(mesh: &mut Mesh, dents: &[Dent]) -> bool {
    let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        return false;
    };
    let mut positions = positions.clone();
    let mut normals: Vec<Vec3> = match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
        Some(VertexAttributeValues::Float32x3(n)) => n.iter().map(|n| Vec3::from(*n)).collect(),
        Some(VertexAttributeValues::Snorm16x2(n)) => n
            .iter()
            .map(|n| octahedral_decode_signed(Vec2::from(n.map(|c| f32::from(c) / 32767.0))))
            .collect(),
        _ => return false,
    };
    for (p, n) in positions.iter_mut().zip(&mut normals) {
        for dent in dents {
            if let Some((at, normal)) = dent.bend(Vec3::from(*p), *n) {
                (*p, *n) = (at.to_array(), normal);
            }
        }
    }
    match mesh.attribute_mut(Mesh::ATTRIBUTE_NORMAL) {
        Some(VertexAttributeValues::Float32x3(out)) => {
            for (out, n) in out.iter_mut().zip(&normals) {
                *out = n.to_array();
            }
        }
        Some(VertexAttributeValues::Snorm16x2(out)) => {
            for (out, n) in out.iter_mut().zip(&normals) {
                *out = octahedral_encode_signed(*n)
                    .to_array()
                    .map(|c| (c * 32767.0).round() as i16);
            }
        }
        _ => {}
    }
    if let Some(VertexAttributeValues::Float32x3(out)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
    {
        *out = positions;
    }
    true
}

/// Milieu et largeur du contact de `car` avec l'objet qu'elle vient de heurter, et cet objet.
pub(super) fn contact(collisions: &Collisions, car: Entity) -> Option<(Vec3, f32, Entity)> {
    collisions
        .collisions_with(car)
        .filter_map(|pair| {
            let points: Vec<Vec3> = pair
                .manifolds
                .iter()
                .flat_map(|m| &m.points)
                .map(|p| p.point)
                .collect();
            let middle = points.iter().sum::<Vec3>() / points.len().max(1) as f32;
            let width = points
                .iter()
                .map(|p| p.xz().distance(middle.xz()) * 2.0)
                .fold(0.0, f32::max);
            let other = if pair.collider1 == car {
                pair.collider2
            } else {
                pair.collider1
            };
            (!points.is_empty()).then_some((
                middle,
                width,
                other,
                pair.max_normal_impulse_magnitude(),
            ))
        })
        .max_by(|a, b| a.3.total_cmp(&b.3))
        .map(|(middle, width, other, _)| (middle, width, other))
}

/// Range les chocs du moment sur les voitures touchées ; une voiture qui explose est froissée de
/// partout.
pub(super) fn record(
    mut commands: Commands,
    time: Res<Time>,
    mut impacts: MessageReader<Impact>,
    wrecks: Query<Entity, Added<Exploded>>,
    rigs: Query<&Rig>,
    cars: Query<&Transform>,
    mut dents: Query<&mut Dents>,
) {
    let now = time.elapsed_secs();
    let mut hits: Vec<(Entity, Vec3, Vec3, f32, f32)> = Vec::new();
    for hit in impacts.read() {
        let (Some(rig), Ok(tf)) = (rigs.iter().find(|r| r.car() == hit.car), cars.get(hit.car))
        else {
            continue;
        };
        let to_sheet = rig.base().to_matrix().inverse() * tf.to_matrix().inverse();
        hits.push((
            hit.car,
            to_sheet.transform_point3(hit.at),
            to_sheet.transform_vector3(hit.push),
            hit.push.length(),
            hit.width,
        ));
    }
    for car in &wrecks {
        for (at, push) in [
            (Vec3::new(0.0, 0.8, 2.0), Vec3::NEG_Z),
            (Vec3::new(0.0, 0.9, -2.0), Vec3::Z),
            (Vec3::new(0.9, 0.7, 0.3), Vec3::NEG_X),
            (Vec3::new(-0.9, 0.7, -0.4), Vec3::X),
            (Vec3::new(0.2, 1.4, -0.2), Vec3::NEG_Y),
        ] {
            hits.push((car, at, push, 9.0, 1.0));
        }
    }
    // Premières bosses : gardées ici, puis posées en une fois (chaque pose remplace la précédente).
    let mut fresh: HashMap<Entity, Dents> = HashMap::new();
    for (car, at, push, dv, width) in hits {
        let exploded = wrecks.contains(car);
        if let Ok(mut old) = dents.get_mut(car) {
            if exploded || now - old.last > COOLDOWN {
                let old = &mut *old;
                if old.hit(at, push, dv, width) {
                    old.last = now;
                }
            }
        } else if dv >= MIN_DV {
            let first = fresh.entry(car).or_default();
            if exploded || first.list.is_empty() {
                first.hit(at, push, dv, width);
                first.last = now;
            }
        }
    }
    for (car, first) in fresh {
        if !first.list.is_empty() {
            commands.entity(car).try_insert(first);
        }
    }
}

/// Applique aux pièces affichées les bosses qu'elles n'ont pas encore.
pub(super) fn crumple(
    mut commands: Commands,
    cars: Query<(Entity, &Dents)>,
    children: Query<&Children>,
    mut parts: Query<(&mut Mesh3d, Option<&mut Crumpled>), With<Crushable>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    for (car, dents) in &cars {
        for part in children.iter_descendants(car) {
            let Ok((mut shown, crumpled)) = parts.get_mut(part) else {
                continue;
            };
            let done = crumpled.as_ref().map_or(0, |c| c.done);
            if done >= dents.list.len() {
                continue;
            }
            // Pas encore chargé : on réessaie à l'image suivante.
            let Some(mut mesh) = meshes.get(&shown.0).cloned() else {
                continue;
            };
            let bent = bend_mesh(&mut mesh, &dents.list[done..]);
            match crumpled {
                Some(mut crumpled) => {
                    crumpled.done = dents.list.len();
                    if bent {
                        // Le maillage est déjà à cette voiture : on le remplace sur place.
                        let _ = meshes.insert(shown.0.id(), mesh);
                    }
                }
                None => {
                    commands.entity(part).insert(Crumpled {
                        clean: shown.0.clone(),
                        done: dents.list.len(),
                    });
                    if bent {
                        shown.0 = meshes.add(mesh);
                    }
                }
            }
        }
    }
}

/// Carrosserie redressée (atelier) : la voiture retrouve les maillages de son modèle.
pub(super) fn straighten(
    commands: &mut Commands,
    car: Entity,
    children: &Query<&Children>,
    parts: &mut Query<(&mut Mesh3d, &Crumpled)>,
) {
    commands.entity(car).remove::<Dents>();
    for part in children.iter_descendants(car) {
        if let Ok((mut shown, crumpled)) = parts.get_mut(part) {
            shown.0 = crumpled.clean.clone();
            commands.entity(part).remove::<Crumpled>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn front(dv: f32) -> Dents {
        let mut dents = Dents::default();
        assert!(dents.hit(Vec3::new(0.0, 0.7, 2.2), Vec3::NEG_Z, dv, 0.4));
        dents
    }

    #[test]
    fn a_frontal_hit_pushes_the_nose_in_and_leaves_the_rear_alone() {
        let dent = front(15.0).list[0];
        let (nose, _) = dent
            .bend(Vec3::new(0.0, 0.7, 2.2), Vec3::Z)
            .expect("au point de contact");
        assert!((0.1..0.6).contains(&(2.2 - nose.z)), "{nose}");
        assert!(nose.x.abs() < 1e-5, "enfoncé dans l'axe du choc : {nose}");
        assert!(dent.bend(Vec3::new(0.0, 0.7, -2.0), Vec3::NEG_Z).is_none());
    }

    #[test]
    fn the_metal_never_folds_over_itself() {
        for dv in [5.0, 12.0, 40.0] {
            let dent = front(dv).list[0];
            for x in -8..=8 {
                let mut before = f32::MIN;
                for z in 0..200 {
                    let p = Vec3::new(x as f32 * 0.1, 0.7, 1.0 + z as f32 * 0.006);
                    let z = dent.bend(p, Vec3::Y).map_or(p.z, |(p, _)| p.z);
                    assert!(z > before, "dv {dv}, {p}");
                    before = z;
                }
            }
        }
    }

    /// Une voiture encore intacte qui explose prend les cinq bosses, pas seulement la dernière.
    #[test]
    fn an_explosion_crumples_every_side() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<Impact>()
            .add_systems(Update, record);
        let car = app.world_mut().spawn((Transform::default(), Exploded)).id();
        app.update();
        let dents = app.world().get::<Dents>(car).expect("bosses posées");
        assert!(dents.list.len() >= 5, "{} bosses", dents.list.len());
    }

    #[test]
    fn repeated_hits_stop_at_the_maximum_depth() {
        let mut dents = front(30.0);
        for _ in 0..10 {
            dents.hit(Vec3::new(0.0, 0.7, 2.2), Vec3::NEG_Z, 30.0, 0.4);
        }
        let total: f32 = dents.list.iter().map(|d| d.depth).sum();
        assert!(total <= MAX_DEPTH + 1e-4, "{total}");
        assert!(!Dents::default().hit(Vec3::ZERO, Vec3::NEG_Z, 0.5, 0.4));
    }

    #[test]
    fn normals_stay_unit_vectors_in_both_formats() {
        let dents = front(15.0);
        let mut plain = Mesh::from(Cuboid::new(1.8, 1.4, 4.4)).translated_by(Vec3::Y * 0.7);
        let mut packed = plain.clone();
        crate::map::compact(&mut packed);
        assert!(bend_mesh(&mut plain, &dents.list) && bend_mesh(&mut packed, &dents.list));
        let Some(VertexAttributeValues::Float32x3(a)) = plain.attribute(Mesh::ATTRIBUTE_NORMAL)
        else {
            panic!("normales flottantes");
        };
        let Some(VertexAttributeValues::Snorm16x2(b)) = packed.attribute(Mesh::ATTRIBUTE_NORMAL)
        else {
            panic!("normales compactes");
        };
        for (a, b) in a.iter().zip(b) {
            let a = Vec3::from(*a);
            let b = octahedral_decode_signed(Vec2::from(b.map(|c| f32::from(c) / 32767.0)));
            assert!((a.length() - 1.0).abs() < 1e-3 && a.distance(b) < 2e-3);
        }
    }
}
