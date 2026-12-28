//! Mains gantées et manches vues en première personne, posées sur les prises de chaque arme.
//!
//! Repère de l'arme : canon vers +Z, haut vers +Y. À l'écran, +X est à gauche.

use super::{
    PartNode, Surface, WeaponKind, WeaponPart, build_weapon,
    geometry::{append, limb},
};
use crate::map::MeshData;

/// Où partent les coudes, depuis la main (m) : bas, en arrière, vers l'extérieur.
const RIGHT_ELBOW: [f32; 3] = [-0.13, -0.2, -0.34];
/// Le coude gauche est levé : la manche se voit au bas de l'écran, à gauche de l'optique.
const LEFT_ELBOW: [f32; 3] = [0.28, -0.03, -0.11];

/// Du coude à l'épaule : le bras sort de l'écran par le bas, on n'en voit jamais le bout.
const RIGHT_SHOULDER: [f32; 3] = [0.03, -0.1, -0.3];
const LEFT_SHOULDER: [f32; 3] = [-0.05, -0.2, -0.36];

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn between(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// Doigt plié : une chaîne de petits troncs de cône.
fn finger(glove: &mut MeshData, joints: &[[f32; 3]], radius: f32) {
    for pair in joints.windows(2) {
        append(glove, limb(pair[0], pair[1], radius, radius * 0.92, 10));
    }
}

/// Avant-bras : poignet serré par le gant, manche qui s'élargit vers le coude.
fn forearm(
    glove: &mut MeshData,
    sleeve: &mut MeshData,
    wrist: [f32; 3],
    elbow: [f32; 3],
    shoulder: [f32; 3],
) {
    append(
        glove,
        limb(wrist, between(wrist, elbow, 0.16), 0.027, 0.031, 16),
    );
    let cuff = between(wrist, elbow, 0.13);
    append(
        sleeve,
        limb(cuff, between(wrist, elbow, 0.2), 0.037, 0.036, 16),
    );
    append(
        sleeve,
        limb(between(wrist, elbow, 0.17), elbow, 0.034, 0.05, 16),
    );
    append(sleeve, limb(elbow, add(elbow, shoulder), 0.05, 0.065, 20));
}

/// Main droite fermée sur la poignée, index le long de la détente.
fn right_hand(glove: &mut MeshData, sleeve: &mut MeshData) {
    // Paume derrière la poignée, dos de la main sur le flanc droit.
    append(
        glove,
        limb(
            [-0.02, -0.02, -0.02],
            [-0.018, -0.085, -0.045],
            0.021,
            0.02,
            14,
        ),
    );
    for i in 0..3 {
        let y = -0.046 - i as f32 * 0.02;
        let z = -i as f32 * 0.005;
        finger(
            glove,
            &[
                [-0.031, y, -0.03 + z],
                [-0.026, y, 0.012 + z],
                [0.01, y, 0.02 + z],
                [0.026, y, -0.004 + z],
            ],
            0.0098,
        );
    }
    finger(
        glove,
        &[
            [-0.031, -0.02, -0.02],
            [-0.028, -0.02, 0.02],
            [-0.004, -0.026, 0.044],
        ],
        0.0092,
    );
    // Pouce, par-dessus, sur le flanc gauche.
    finger(
        glove,
        &[
            [0.0, -0.008, -0.052],
            [0.026, -0.006, -0.028],
            [0.028, -0.01, 0.006],
        ],
        0.0105,
    );
    let wrist = [-0.02, -0.075, -0.066];
    forearm(
        glove,
        sleeve,
        wrist,
        add(wrist, RIGHT_ELBOW),
        RIGHT_SHOULDER,
    );
}

/// Main gauche en coupe sous le garde-main, centrée en `at`.
fn left_hand(glove: &mut MeshData, sleeve: &mut MeshData, at: [f32; 3]) {
    let p = |x: f32, y: f32, z: f32| add(at, [x, y, z]);
    append(
        glove,
        limb(
            p(0.018, -0.036, -0.045),
            p(0.012, -0.036, 0.035),
            0.022,
            0.02,
            14,
        ),
    );
    for i in 0..4 {
        let z = -0.034 + i as f32 * 0.0215;
        finger(
            glove,
            &[
                p(0.012, -0.044, z),
                p(-0.026, -0.036, z + 0.004),
                p(-0.034, -0.004, z + 0.008),
                p(-0.028, 0.014, z + 0.01),
            ],
            0.0102,
        );
    }
    // Pouce le long du flanc gauche, vers l'avant.
    finger(
        glove,
        &[
            p(0.034, -0.028, -0.04),
            p(0.037, 0.002, -0.01),
            p(0.034, 0.012, 0.032),
        ],
        0.0112,
    );
    let wrist = p(0.046, -0.026, -0.045);
    forearm(glove, sleeve, wrist, add(wrist, LEFT_ELBOW), LEFT_SHOULDER);
}

/// Les deux mains d'une arme : la droite sur la poignée, la gauche sur sa prise s'il y en a une.
pub(crate) fn build_arms(kind: WeaponKind) -> Vec<WeaponPart> {
    let (mut glove, mut sleeve) = (MeshData::default(), MeshData::default());
    right_hand(&mut glove, &mut sleeve);
    match (kind, build_weapon(kind).points.left_hand) {
        // Au pistolet, la main gauche enveloppe la droite.
        (WeaponKind::Pistol, _) => left_hand(&mut glove, &mut sleeve, [0.014, -0.028, 0.008]),
        (_, Some(at)) => left_hand(&mut glove, &mut sleeve, at),
        (_, None) => {}
    }
    [(Surface::Glove, glove), (Surface::Sleeve, sleeve)]
        .into_iter()
        .map(|(surface, mesh)| WeaponPart {
            node: PartNode::Arm,
            surface,
            mesh,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arms_are_light_and_stay_out_of_the_lens() {
        for kind in WeaponKind::ALL {
            let arms = build_arms(kind);
            let triangles: usize = arms.iter().map(|p| p.mesh.indices.len() / 3).sum();
            assert!(
                triangles > 200 && triangles < 6_000,
                "{kind:?} : {triangles}"
            );
            if kind == WeaponKind::SniperRifle {
                continue; // sa lunette remplit l'écran
            }
            let points = build_weapon(kind).points;
            let (Some(eye), Some(optic)) = (points.eye, points.optic) else {
                continue;
            };
            let clear = optic.radius / (optic.lens[2] - eye[2]) * 0.8;
            for p in arms.iter().flat_map(|part| &part.mesh.positions) {
                let ahead = p[2] - eye[2];
                let off = (p[0] - eye[0]).hypot(p[1] - eye[1]) / ahead;
                assert!(
                    ahead < 0.05 || off > clear,
                    "{kind:?} : une main dans le verre"
                );
            }
        }
    }
}
