//! Emplacements des feux d'une voiture (P61), lus sur les maillages de P59 : centre des
//! sommets de chaque emplacement de matériau (`Slot::Head`, `Slot::Brake`…), côté gauche puis droit.
//! Repère de la fiche : avant +Z, gauche +X, origine au sol au centre de l'empreinte.

use bevy::math::Vec3;

use super::body::loft::{BodyMesh, Slot};
use super::body::spec::BodySpec;
use crate::map::MeshData;

/// Pour chaque feu : [gauche (+X), droite (-X)].
#[derive(Clone, Copy, Debug, Default)]
pub struct LampPoints {
    pub head: [Vec3; 2],
    pub tail: [Vec3; 2],
    pub brake: [Vec3; 2],
    pub reverse: [Vec3; 2],
    pub ind_front: [Vec3; 2],
    pub ind_rear: [Vec3; 2],
    /// Gyrophare : rouge (gauche), bleu (droite). Nul hors de la police.
    pub siren: [Vec3; 2],
}

/// Centre des sommets de `mesh` retenus par `keep`.
fn centroid(mesh: &MeshData, keep: impl Fn(Vec3) -> bool) -> Option<Vec3> {
    let (mut sum, mut n) = (Vec3::ZERO, 0.0);
    for p in mesh
        .positions
        .iter()
        .map(|p| Vec3::from(*p))
        .filter(|p| keep(*p))
    {
        sum += p;
        n += 1.0;
    }
    (n > 0.0).then(|| sum / n)
}

/// Les deux points d'un feu : centre côté gauche (x > 0) et côté droit (x < 0) du côté `end`
/// (+1 avant, -1 arrière). Sans sommets, un point de secours symétrique.
fn pair(mesh: &MeshData, end: f32, fallback: Vec3) -> [Vec3; 2] {
    let side = |sx: f32| {
        centroid(mesh, |p| p.x * sx > 0.01 && p.z * end > 0.0).unwrap_or(Vec3::new(
            fallback.x * sx,
            fallback.y,
            fallback.z,
        ))
    };
    [side(1.0), side(-1.0)]
}

/// Emplacements des feux d'une carrosserie construite pour `spec`.
pub fn from_body(body: &BodyMesh, spec: &BodySpec) -> LampPoints {
    let (zf, zr) = (spec.z_front(), spec.z_rear());
    let x = spec.width * 0.36;
    let front = Vec3::new(x, spec.nose_height * 0.9, zf);
    let rear = Vec3::new(x, spec.tail_height * 0.85, zr);
    let siren = |slot: Slot, fallback: Vec3| centroid(&body[slot], |_| true).unwrap_or(fallback);
    LampPoints {
        head: pair(&body[Slot::Head], 1.0, front),
        tail: pair(&body[Slot::Tail], -1.0, rear),
        brake: pair(&body[Slot::Brake], -1.0, rear),
        reverse: pair(&body[Slot::Reverse], -1.0, rear),
        ind_front: pair(&body[Slot::Indicator], 1.0, front),
        ind_rear: pair(&body[Slot::Indicator], -1.0, rear),
        siren: if spec.police() {
            [
                siren(Slot::SirenRed, Vec3::ZERO),
                siren(Slot::SirenBlue, Vec3::ZERO),
            ]
        } else {
            [Vec3::ZERO; 2]
        },
    }
}

#[cfg(test)]
mod tests {
    use super::super::body::details::build_car;
    use super::super::body::spec::KINDS;
    use super::*;

    /// Sur les dix types : phares devant, feux arrière derrière, gauche et droite symétriques.
    #[test]
    fn lamps_sit_at_the_right_end_and_side() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        for id in KINDS {
            let spec = BodySpec::load(&root, id).unwrap();
            let l = from_body(&build_car(&spec, 1).body, &spec);
            for (name, pair, front) in [
                ("head", l.head, true),
                ("tail", l.tail, false),
                ("brake", l.brake, false),
                ("reverse", l.reverse, false),
                ("ind_front", l.ind_front, true),
                ("ind_rear", l.ind_rear, false),
            ] {
                assert!(pair[0].x > 0.0 && pair[1].x < 0.0, "{id} {name}");
                assert!(
                    (pair[0].x + pair[1].x).abs() < 0.02,
                    "{id} {name} asymétrique"
                );
                assert!(
                    (pair[0].z > 0.0) == front && (pair[1].z > 0.0) == front,
                    "{id} {name} du mauvais côté"
                );
                assert!(
                    pair[0].y > 0.2 && pair[0].y < spec.top(),
                    "{id} {name} hauteur"
                );
            }
            assert_eq!(l.siren[0] != Vec3::ZERO, spec.police(), "{id} gyrophare");
        }
    }
}
