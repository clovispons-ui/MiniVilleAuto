//! Monuments générés par le code (hors plan), géométrie pure : tour en treillis, arc de triomphe,
//! fontaine à vasques, pont à arches. Les dimensions viennent du profil de ville
//! (`MonumentStyle`, `Bridge`) ; rien ici n'est propre à une ville.
//!
//! Repère local du monument : pied à l'origine, Y vers le haut ; le jeu tourne l'entité de
//! `yaw_deg`. Les couleurs sont peintes par sommet (sRGB du profil converti en linéaire).

use bevy::math::Vec3;
use mapgen::city::{ArchSpec, FountainSpec, LatticeSpec};
use mapgen::district::Bridge;

use super::geometry::MeshData;

/// Segments d'un demi-cercle (arches, voûtes).
const ARC_SEGMENTS: usize = 20;
/// Segments d'un cercle (bassins, colonnes).
const ROUND_SEGMENTS: usize = 28;
/// Saillie des reliefs de l'arc (m).
const RELIEF: f32 = 0.35;
/// Assombrissement de la pierre dans les voûtes (ombre portée simplifiée).
const VAULT_SHADE: f32 = 0.72;
/// Treillis : panneaux plus serrés près du sol (part de `panel`).
const LOW_PANEL: f32 = 0.6;
/// Plateforme d'un étage : part de la demi-largeur laissée vide au centre.
const FLOOR_VOID: f32 = 0.42;
/// Garde-corps des plateformes et des ponts (m).
const RAIL_H: f32 = 1.2;
/// Pont : hauteur des parapets, des piles sous le tablier, pas des lampadaires (m).
const PARAPET_H: f32 = 1.1;
const PARAPET_W: f32 = 0.6;
const LAMP_STEP: f32 = 24.0;

/// sRGB (profil) → linéaire (couleurs de sommet).
pub fn linear(c: [f32; 3]) -> [f32; 4] {
    let f = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    [f(c[0]), f(c[1]), f(c[2]), 1.0]
}

fn shade(c: [f32; 3], k: f32) -> [f32; 3] {
    [c[0] * k, c[1] * k, c[2] * k]
}

/// Ajoute ce que dessine `f`, peint de `color` (les sommets déjà là gardent leur couleur).
pub fn paint(d: &mut MeshData, color: [f32; 3], f: impl FnOnce(&mut MeshData)) {
    d.colors.resize(d.positions.len(), [1.0; 4]);
    f(d);
    d.colors.resize(d.positions.len(), linear(color));
}

fn quad(d: &mut MeshData, p: [Vec3; 4], n: Vec3) {
    let [a, b, c, e] = p;
    d.push_triangle([a.into(), b.into(), c.into()], n.into());
    d.push_triangle([a.into(), c.into(), e.into()], n.into());
}

/// Poutre de section carrée `w` de `a` à `b` (4 faces latérales, bouts ouverts).
pub fn beam(d: &mut MeshData, a: Vec3, b: Vec3, w: f32) {
    let t = (b - a).normalize_or_zero();
    if t == Vec3::ZERO {
        return;
    }
    let up = if t.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
    let u = t.cross(up).normalize() * (w / 2.0);
    let v = t.cross(u).normalize() * (w / 2.0);
    let corners = [u + v, -u + v, -u - v, u - v];
    for i in 0..4 {
        let (c0, c1) = (corners[i], corners[(i + 1) % 4]);
        let n = (c0 + c1).normalize();
        quad(d, [a + c0, a + c1, b + c1, b + c0], n);
    }
}

/// Pavé aligné sur les axes, six faces tournées vers l'extérieur.
pub fn cuboid(d: &mut MeshData, min: Vec3, max: Vec3) {
    let c = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
    let (a, b) = (min, max);
    quad(
        d,
        [
            c(a.x, a.y, b.z),
            c(b.x, a.y, b.z),
            c(b.x, b.y, b.z),
            c(a.x, b.y, b.z),
        ],
        Vec3::Z,
    );
    quad(
        d,
        [
            c(b.x, a.y, a.z),
            c(a.x, a.y, a.z),
            c(a.x, b.y, a.z),
            c(b.x, b.y, a.z),
        ],
        Vec3::NEG_Z,
    );
    quad(
        d,
        [
            c(b.x, a.y, b.z),
            c(b.x, a.y, a.z),
            c(b.x, b.y, a.z),
            c(b.x, b.y, b.z),
        ],
        Vec3::X,
    );
    quad(
        d,
        [
            c(a.x, a.y, a.z),
            c(a.x, a.y, b.z),
            c(a.x, b.y, b.z),
            c(a.x, b.y, a.z),
        ],
        Vec3::NEG_X,
    );
    quad(
        d,
        [
            c(a.x, b.y, a.z),
            c(a.x, b.y, b.z),
            c(b.x, b.y, b.z),
            c(b.x, b.y, a.z),
        ],
        Vec3::Y,
    );
    quad(
        d,
        [
            c(a.x, a.y, b.z),
            c(a.x, a.y, a.z),
            c(b.x, a.y, a.z),
            c(b.x, a.y, b.z),
        ],
        Vec3::NEG_Y,
    );
}

/// Cylindre (ou tronc de cône) vertical de `r0` en `y0` à `r1` en `y1`, paroi extérieure
/// (`outward`) ou intérieure.
fn cylinder(d: &mut MeshData, c: Vec3, r0: f32, r1: f32, y0: f32, y1: f32, outward: bool) {
    let p = |a: f32, r: f32, y: f32| Vec3::new(c.x + r * a.cos(), y, c.z + r * a.sin());
    for i in 0..ROUND_SEGMENTS {
        let a0 = std::f32::consts::TAU * i as f32 / ROUND_SEGMENTS as f32;
        let a1 = std::f32::consts::TAU * (i + 1) as f32 / ROUND_SEGMENTS as f32;
        let mid = (a0 + a1) / 2.0;
        let slope = (r0 - r1) / (y1 - y0).abs().max(1e-3);
        let mut n = Vec3::new(mid.cos(), slope, mid.sin()).normalize();
        if !outward {
            n = -n;
        }
        quad(
            d,
            [p(a0, r0, y0), p(a1, r0, y0), p(a1, r1, y1), p(a0, r1, y1)],
            n,
        );
    }
}

/// Anneau plat horizontal de `r0` à `r1` (disque plein si `r0` = 0), face vers le haut ou le bas.
fn annulus(d: &mut MeshData, c: Vec3, r0: f32, r1: f32, up: bool) {
    let p = |a: f32, r: f32| Vec3::new(c.x + r * a.cos(), c.y, c.z + r * a.sin());
    let n = if up { Vec3::Y } else { Vec3::NEG_Y };
    for i in 0..ROUND_SEGMENTS {
        let a0 = std::f32::consts::TAU * i as f32 / ROUND_SEGMENTS as f32;
        let a1 = std::f32::consts::TAU * (i + 1) as f32 / ROUND_SEGMENTS as f32;
        if r0 <= 1e-4 {
            d.push_triangle([c.into(), p(a0, r1).into(), p(a1, r1).into()], n.into());
        } else {
            quad(d, [p(a0, r0), p(a1, r0), p(a1, r1), p(a0, r1)], n);
        }
    }
}

/// Valeur d'un profil `[hauteur, valeur]` à la hauteur `y` (interpolation linéaire, bornée).
pub fn profile_at(points: &[[f32; 2]], y: f32) -> f32 {
    let Some(first) = points.first() else {
        return 0.0;
    };
    if y <= first[0] {
        return first[1];
    }
    for w in points.windows(2) {
        if y <= w[1][0] {
            let t = (y - w[0][0]) / (w[1][0] - w[0][0]).max(1e-6);
            return w[0][1] + (w[1][1] - w[0][1]) * t;
        }
    }
    points.last().map_or(0.0, |p| p[1])
}

/// Contour 2D (plan de la face) d'un mur de `w` × `h` percé en bas d'une arche de largeur `a` et
/// de hauteur sous clé `k` (plein cintre), centrée sur 0. Sens anti-horaire dans le plan.
pub fn arched_outline(w: f32, h: f32, a: f32, k: f32) -> Vec<[f32; 2]> {
    let r = a / 2.0;
    let spring = k - r;
    let mut pts = vec![[-w / 2.0, 0.0], [-r, 0.0], [-r, spring]];
    for i in 1..ARC_SEGMENTS {
        let t = std::f32::consts::PI * (1.0 - i as f32 / ARC_SEGMENTS as f32);
        pts.push([r * t.cos(), spring + r * t.sin()]);
    }
    pts.extend([
        [r, spring],
        [r, 0.0],
        [w / 2.0, 0.0],
        [w / 2.0, h],
        [-w / 2.0, h],
    ]);
    pts
}

/// Triangule un contour 2D (u, v) et le pose en 3D : `origin + u · eu + v · ev`, normale `n`.
fn flat_face(d: &mut MeshData, outline: &[[f32; 2]], origin: Vec3, eu: Vec3, ev: Vec3, n: Vec3) {
    let mut tris: Vec<u32> = Vec::new();
    earcut::Earcut::new().earcut_slice(outline, &[], &mut tris);
    let at = |i: u32| {
        let p = outline[i as usize];
        origin + eu * p[0] + ev * p[1]
    };
    for t in tris.as_chunks::<3>().0 {
        d.push_triangle(
            [at(t[0]).into(), at(t[1]).into(), at(t[2]).into()],
            n.into(),
        );
    }
}

/// Voûte en berceau plein cintre : axe de `a` à `b` (horizontal), rayon `r`, naissance à
/// `spring` ; face visible vers l'axe (intrados).
fn barrel(d: &mut MeshData, a: Vec3, b: Vec3, r: f32, spring: f32) {
    let t = (b - a).normalize();
    let side = Vec3::Y.cross(t).normalize();
    let at = |o: Vec3, th: f32| o + side * (r * th.cos()) + Vec3::Y * (spring + r * th.sin());
    for i in 0..ARC_SEGMENTS {
        let t0 = std::f32::consts::PI * i as f32 / ARC_SEGMENTS as f32;
        let t1 = std::f32::consts::PI * (i + 1) as f32 / ARC_SEGMENTS as f32;
        let mid = (t0 + t1) / 2.0;
        let n = -(side * mid.cos() + Vec3::Y * mid.sin());
        quad(d, [at(a, t0), at(b, t0), at(b, t1), at(a, t1)], n);
    }
}

/// Arc de triomphe : bloc percé d'une grande arche (faces de `width`, voûte selon Z) et d'une
/// arche transversale (faces de `depth`, voûte selon X), corniche, attique, reliefs.
pub fn triumphal_arch(a: &ArchSpec, stone: [f32; 3]) -> MeshData {
    let mut d = MeshData::default();
    let (hw, hd) = (a.width / 2.0, a.depth / 2.0);
    let (big, small) = (a.big[0] / 2.0, a.small[0] / 2.0);
    let c0 = a.cornice[0];
    paint(&mut d, stone, |d| {
        // Grandes faces (Z = ±hd) et petites faces (X = ±hw), percées.
        let big_face = arched_outline(a.width, c0, a.big[0], a.big[1]);
        let small_face = arched_outline(a.depth, c0, a.small[0], a.small[1]);
        for s in [1.0f32, -1.0] {
            let o = Vec3::new(0.0, 0.0, s * hd);
            flat_face(d, &big_face, o, Vec3::X, Vec3::Y, Vec3::Z * s);
            let o = Vec3::new(s * hw, 0.0, 0.0);
            flat_face(d, &small_face, o, Vec3::Z, Vec3::Y, Vec3::X * s);
        }
        // Corniche, attique, couronnement.
        let k = 0.8;
        cuboid(
            d,
            Vec3::new(-hw - k, c0, -hd - k),
            Vec3::new(hw + k, a.cornice[1], hd + k),
        );
        let top = a.height - 1.0;
        cuboid(
            d,
            Vec3::new(-hw + 0.3, a.cornice[1], -hd + 0.3),
            Vec3::new(hw - 0.3, top, hd - 0.3),
        );
        cuboid(
            d,
            Vec3::new(-hw - 0.3, top, -hd - 0.3),
            Vec3::new(hw + 0.3, a.height, hd + 0.3),
        );
        // Impostes à la naissance de la grande arche et frise sous la corniche.
        let spring = a.big[1] - big;
        for s in [1.0f32, -1.0] {
            for side in [1.0f32, -1.0] {
                let (x0, x1) = (side * big, side * hw);
                let (lo, hi) = (x0.min(x1), x0.max(x1));
                let z0 = s * hd;
                let z1 = s * (hd + RELIEF);
                cuboid(
                    d,
                    Vec3::new(lo, spring - 0.9, z0.min(z1)),
                    Vec3::new(hi, spring, z0.max(z1)),
                );
                cuboid(
                    d,
                    Vec3::new(lo, c0 - 2.4, z0.min(z1)),
                    Vec3::new(hi, c0 - 1.6, z0.max(z1)),
                );
            }
        }
    });
    // Décor des grandes faces : socle des groupes sculptés, groupes (figures en ronde-bosse),
    // bas-reliefs encadrés au-dessus, archivolte autour de l'arche, frise sous la corniche,
    // boucliers de l'attique.
    let pier_mid = (big + hw) / 2.0;
    let half = ((hw - big) / 2.0 - 1.2).max(1.0);
    let spring = a.big[1] - big;
    paint(&mut d, shade(stone, 0.93), |d| {
        // Soubassement saillant tout autour.
        cuboid(
            d,
            Vec3::new(-hw - 0.5, 0.0, -hd - 0.5),
            Vec3::new(-big, 1.2, hd + 0.5),
        );
        cuboid(
            d,
            Vec3::new(big, 0.0, -hd - 0.5),
            Vec3::new(hw + 0.5, 1.2, hd + 0.5),
        );
        for s in [1.0f32, -1.0] {
            let out = |k: f32| (s * hd, s * (hd + k));
            for side in [1.0f32, -1.0] {
                let x = side * pier_mid;
                // Socle des groupes.
                let (z0, z1) = out(2.6);
                cuboid(
                    d,
                    Vec3::new(x - half - 0.4, 0.0, z0.min(z1)),
                    Vec3::new(x + half + 0.4, 4.4, z0.max(z1)),
                );
                // Cadre du bas-relief, entre l'imposte et la frise.
                let (z0, z1) = out(RELIEF);
                let (y0, y1) = (spring + 0.6, c0 - 3.2);
                for (lo, hi) in [
                    (
                        Vec3::new(x - half, y0, 0.0),
                        Vec3::new(x + half, y0 + 0.5, 0.0),
                    ),
                    (
                        Vec3::new(x - half, y1 - 0.5, 0.0),
                        Vec3::new(x + half, y1, 0.0),
                    ),
                    (
                        Vec3::new(x - half, y0, 0.0),
                        Vec3::new(x - half + 0.5, y1, 0.0),
                    ),
                    (
                        Vec3::new(x + half - 0.5, y0, 0.0),
                        Vec3::new(x + half, y1, 0.0),
                    ),
                ] {
                    cuboid(
                        d,
                        Vec3::new(lo.x, lo.y, z0.min(z1)),
                        Vec3::new(hi.x, hi.y, z0.max(z1)),
                    );
                }
                // Pilastres d'angle.
                let xe = side * (hw - 0.9);
                cuboid(
                    d,
                    Vec3::new(xe - 0.9, 1.2, z0.min(z1)),
                    Vec3::new(xe + 0.9, c0, z0.max(z1)),
                );
            }
            // Archivolte : bandeau en plein cintre autour de la grande arche.
            let (z0, z1) = (s * hd, s * (hd + RELIEF + 0.1));
            for i in 0..ARC_SEGMENTS {
                let t0 = std::f32::consts::PI * i as f32 / ARC_SEGMENTS as f32;
                let t1 = std::f32::consts::PI * (i + 1) as f32 / ARC_SEGMENTS as f32;
                let at = |t: f32, r: f32, z: f32| Vec3::new(r * t.cos(), spring + r * t.sin(), z);
                let (r0, r1) = (big, big + 1.3);
                quad(
                    d,
                    [
                        at(t0, r0, z1),
                        at(t1, r0, z1),
                        at(t1, r1, z1),
                        at(t0, r1, z1),
                    ],
                    Vec3::Z * s,
                );
                quad(
                    d,
                    [
                        at(t0, r1, z0),
                        at(t1, r1, z0),
                        at(t1, r1, z1),
                        at(t0, r1, z1),
                    ],
                    (at(t0, 1.0, 0.0) + at(t1, 1.0, 0.0) - Vec3::Y * 2.0 * spring).normalize(),
                );
            }
            // Grande frise sous la corniche.
            let (z0, z1) = out(RELIEF * 0.6);
            cuboid(
                d,
                Vec3::new(-hw, c0 - 3.0, z0.min(z1)),
                Vec3::new(hw, c0 - 0.2, z0.max(z1)),
            );
        }
        // Frise des petites faces, et archivolte des petites arches.
        for s in [1.0f32, -1.0] {
            let (x0, x1) = (s * hw, s * (hw + RELIEF * 0.6));
            cuboid(
                d,
                Vec3::new(x0.min(x1), c0 - 3.0, -hd),
                Vec3::new(x0.max(x1), c0 - 0.2, hd),
            );
            let spring_s = a.small[1] - small;
            let x = s * (hw + RELIEF);
            for i in 0..ARC_SEGMENTS {
                let t0 = std::f32::consts::PI * i as f32 / ARC_SEGMENTS as f32;
                let t1 = std::f32::consts::PI * (i + 1) as f32 / ARC_SEGMENTS as f32;
                let at = |t: f32, r: f32| Vec3::new(x, spring_s + r * t.sin(), r * t.cos());
                let (r0, r1) = (small, small + 0.9);
                quad(
                    d,
                    [at(t0, r0), at(t1, r0), at(t1, r1), at(t0, r1)],
                    Vec3::X * s,
                );
            }
        }
        // Boucliers de l'attique : une rangée de disques plats sur les quatre faces.
        let y = (a.cornice[1] + a.height) / 2.0 + 0.6;
        let shields = |d: &mut MeshData, origin: Vec3, along: Vec3, n: Vec3, len: f32| {
            let count = (len / 3.0).floor() as usize;
            for k in 0..count {
                let c = origin + along * (-len / 2.0 + (k as f32 + 0.5) * len / count as f32);
                let (u, v) = (along * 0.8, Vec3::Y * 1.0);
                for i in 0..8 {
                    let t0 = std::f32::consts::TAU * i as f32 / 8.0;
                    let t1 = std::f32::consts::TAU * (i + 1) as f32 / 8.0;
                    let p = |t: f32| c + u * t.cos() + v * t.sin();
                    d.push_triangle([c.into(), p(t0).into(), p(t1).into()], n.into());
                }
            }
        };
        for s in [1.0f32, -1.0] {
            shields(
                d,
                Vec3::new(0.0, y, s * (hd + 0.05)),
                Vec3::X,
                Vec3::Z * s,
                a.width - 2.0,
            );
            shields(
                d,
                Vec3::new(s * (hw + 0.05), y, 0.0),
                Vec3::Z,
                Vec3::X * s,
                a.depth - 2.0,
            );
        }
    });
    // Groupes sculptés : quatre à six figures en ronde-bosse, un peu plus sombres.
    paint(&mut d, shade(stone, 0.8), |d| {
        for s in [1.0f32, -1.0] {
            for side in [1.0f32, -1.0] {
                let x = side * pier_mid;
                let z = s * (hd + 1.4);
                let base = Vec3::new(x, 4.4, z);
                let figures = [
                    (-0.62, 0.0, 6.4, 0.15),
                    (-0.25, 0.4, 8.6, -0.1),
                    (0.1, -0.2, 9.8, 0.05),
                    (0.45, 0.3, 7.6, -0.2),
                    (0.7, -0.1, 5.2, 0.25),
                ];
                for (fx, fz, h, lean) in figures {
                    let foot = base + Vec3::new(fx * half, 0.0, fz * s);
                    let head = foot + Vec3::new(lean * h * side, h, 0.3 * s);
                    beam(d, foot, head, 1.5);
                    beam(d, head - Vec3::Y * 0.2, head + Vec3::Y * 0.9, 0.85);
                    // Bras levés (glaive, ailes de la Victoire) sur la figure la plus haute.
                    if h > 9.0 {
                        let hand = head + Vec3::new(-1.8 * side, 3.4, 0.2 * s);
                        beam(d, head - Vec3::Y * 1.0, hand, 0.5);
                    }
                }
            }
        }
    });
    // Intrados (voûtes et piédroits), à l'ombre.
    paint(&mut d, shade(stone, VAULT_SHADE), |d| {
        let wall = arched_outline(a.depth, a.big[1] - big, a.small[0], a.small[1]);
        for s in [1.0f32, -1.0] {
            // Piédroits de la grande voûte, percés par le passage transversal.
            let o = Vec3::new(s * big, 0.0, 0.0);
            flat_face(d, &wall, o, Vec3::Z, Vec3::Y, Vec3::NEG_X * s);
            // Passage transversal dans chaque pilier : deux piédroits et une voûte.
            for side in [1.0f32, -1.0] {
                let spring_s = a.small[1] - small;
                let (x0, x1) = (s * big, s * hw);
                let z = side * small;
                quad(
                    d,
                    [
                        Vec3::new(x0, 0.0, z),
                        Vec3::new(x1, 0.0, z),
                        Vec3::new(x1, spring_s, z),
                        Vec3::new(x0, spring_s, z),
                    ],
                    Vec3::NEG_Z * side,
                );
            }
            barrel(
                d,
                Vec3::new(s * big, 0.0, 0.0),
                Vec3::new(s * hw, 0.0, 0.0),
                small,
                a.small[1] - small,
            );
        }
        // Piédroits restants de la grande voûte au-dessus du passage, puis la voûte elle-même.
        barrel(
            d,
            Vec3::new(0.0, 0.0, -hd),
            Vec3::new(0.0, 0.0, hd),
            big,
            a.big[1] - big,
        );
        // Sous la corniche, dans l'arche : rien (la voûte monte jusqu'à `big[1]` < corniche).
        // Sol de la voûte, légèrement plus sombre que l'esplanade.
        quad(
            d,
            [
                Vec3::new(-big, 0.02, -hd),
                Vec3::new(big, 0.02, -hd),
                Vec3::new(big, 0.02, hd),
                Vec3::new(-big, 0.02, hd),
            ],
            Vec3::Y,
        );
    });
    d
}

/// Piliers de l'arc pour les collisions : centre et demi-taille (m), dans le repère local.
pub fn arch_piers(a: &ArchSpec) -> Vec<(Vec3, Vec3)> {
    let (hw, hd) = (a.width / 2.0, a.depth / 2.0);
    let (big, small) = (a.big[0] / 2.0, a.small[0] / 2.0);
    let half = Vec3::new((hw - big) / 2.0, a.small[1] / 2.0 + 2.0, (hd - small) / 2.0);
    let (cx, cz) = ((hw + big) / 2.0, (hd + small) / 2.0);
    let corners = [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)];
    let mut boxes: Vec<(Vec3, Vec3)> = corners
        .iter()
        .map(|(sx, sz)| (Vec3::new(sx * cx, half.y, sz * cz), half))
        .collect();
    // Socles des groupes sculptés, en saillie sur les grandes faces.
    let group = Vec3::new((hw - big) / 2.0 - 0.8, 2.2, 1.3);
    boxes.extend(
        corners
            .iter()
            .map(|(sx, sz)| (Vec3::new(sx * cx, group.y, sz * (hd + group.z)), group)),
    );
    boxes
}

/// Pile d'une tour en treillis : les quatre coins de sa section à la hauteur `y`.
fn pier_corners(l: &LatticeSpec, sx: f32, sz: f32, y: f32) -> [Vec3; 4] {
    let w = profile_at(&l.outline, y);
    let side = profile_at(&l.pier, y);
    let c = w - side / 2.0;
    let h = side / 2.0;
    let (x, z) = (sx * c, sz * c);
    [
        Vec3::new(x - h, y, z - h),
        Vec3::new(x + h, y, z - h),
        Vec3::new(x + h, y, z + h),
        Vec3::new(x - h, y, z + h),
    ]
}

/// Fût carré au-dessus des piles : ses quatre coins à la hauteur `y`.
fn shaft_corners(l: &LatticeSpec, y: f32) -> [Vec3; 4] {
    let w = profile_at(&l.outline, y);
    [
        Vec3::new(-w, y, -w),
        Vec3::new(w, y, -w),
        Vec3::new(w, y, w),
        Vec3::new(-w, y, w),
    ]
}

/// Treillis entre deux étages de coins : membrures, ceinture et croix de Saint-André sur chaque
/// face.
fn lattice_panel(d: &mut MeshData, lo: [Vec3; 4], hi: [Vec3; 4], chord: f32, brace: f32) {
    for i in 0..4 {
        let j = (i + 1) % 4;
        beam(d, lo[i], hi[i], chord);
        beam(d, lo[i], lo[j], brace);
        beam(d, lo[i], hi[j], brace);
        beam(d, lo[j], hi[i], brace);
    }
}

/// Hauteurs des panneaux de `y0` à `y1` : plus serrés en bas.
fn panel_heights(y0: f32, y1: f32, panel: f32) -> Vec<f32> {
    let mut ys = vec![y0];
    let mut y = y0;
    while y < y1 - 0.5 {
        let t = ((y - y0) / (y1 - y0).max(1.0)).clamp(0.0, 1.0);
        y = (y + panel * (LOW_PANEL + (1.0 - LOW_PANEL) * t)).min(y1);
        ys.push(y);
    }
    ys
}

/// Tour en treillis : quatre piles courbes, grands arcs, plateformes, fût, lanterne et antenne.
pub fn lattice_tower(l: &LatticeSpec, iron: [f32; 3]) -> MeshData {
    let mut d = MeshData::default();
    let quadrants = [(1.0f32, 1.0f32), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)];
    // Socles de pierre.
    paint(&mut d, l.stone, |d| {
        for (sx, sz) in quadrants {
            let c = pier_corners(l, sx, sz, 0.0);
            let m = 1.2;
            cuboid(
                d,
                c[0] + Vec3::new(-m, 0.0, -m),
                c[2] + Vec3::new(m, l.plinth, m),
            );
        }
    });
    paint(&mut d, iron, |d| {
        // Piles, du socle à leur jonction.
        let ys = panel_heights(l.plinth, l.merge, l.panel);
        for (sx, sz) in quadrants {
            for w in ys.windows(2) {
                let (lo, hi) = (pier_corners(l, sx, sz, w[0]), pier_corners(l, sx, sz, w[1]));
                lattice_panel(d, lo, hi, l.chord, l.brace);
            }
            // Ceinture du haut de la pile.
            let top = pier_corners(l, sx, sz, l.merge);
            for i in 0..4 {
                beam(d, top[i], top[(i + 1) % 4], l.brace);
            }
        }
        // Fût, de la jonction au sommet.
        let ys = panel_heights(l.merge, l.top, l.panel * 1.3);
        for w in ys.windows(2) {
            let (lo, hi) = (shaft_corners(l, w[0]), shaft_corners(l, w[1]));
            lattice_panel(d, lo, hi, l.chord * 0.8, l.brace * 0.8);
        }
        // Grands arcs sous le premier étage, sur les quatre faces : poutre double en treillis.
        let spring = l.arch_crown * 0.42;
        for face in 0..4 {
            let arc_point = |t: f32, drop: f32| {
                let y = spring + (l.arch_crown - drop - spring) * t.sin();
                let w = profile_at(&l.outline, y);
                let inner = (w - profile_at(&l.pier, y)).max(1.0);
                let x = inner * t.cos();
                let z = w - 0.6;
                let p = Vec3::new(x, y, z);
                // Face 0 : Z+ ; les autres tournées de 90°.
                match face {
                    0 => p,
                    1 => Vec3::new(z, y, -x),
                    2 => Vec3::new(-x, y, -z),
                    _ => Vec3::new(-z, y, x),
                }
            };
            let n = ARC_SEGMENTS;
            for i in 0..n {
                let t0 = std::f32::consts::PI * i as f32 / n as f32;
                let t1 = std::f32::consts::PI * (i + 1) as f32 / n as f32;
                let (a0, a1) = (arc_point(t0, 0.0), arc_point(t1, 0.0));
                let (b0, b1) = (arc_point(t0, -2.2), arc_point(t1, -2.2));
                beam(d, a0, a1, l.chord * 0.9);
                beam(d, b0, b1, l.chord * 0.7);
                beam(d, a0, b1, l.brace * 0.7);
                // Montants des écoinçons, de l'arc au premier étage.
                if i % 2 == 0 && i > 0 {
                    let y_floor = l
                        .floors
                        .first()
                        .map_or(l.arch_crown + 10.0, |f| f[0] - f[1]);
                    let top = Vec3::new(b0.x, y_floor, b0.z);
                    beam(d, b0, top, l.brace * 0.8);
                }
            }
        }
        // Plateformes : dalle carrée évidée, frise et garde-corps.
        for (k, f) in l.floors.iter().enumerate() {
            let (y, t) = (f[0], f[1]);
            let w = profile_at(&l.outline, y) + 1.5;
            let void = if k + 1 == l.floors.len() {
                0.0
            } else {
                w * FLOOR_VOID
            };
            let ring = |d: &mut MeshData, y0: f32, y1: f32, outer: f32, inner: f32| {
                for (a, b) in [
                    (Vec3::new(-outer, y0, -outer), Vec3::new(outer, y1, -inner)),
                    (Vec3::new(-outer, y0, inner), Vec3::new(outer, y1, outer)),
                    (Vec3::new(-outer, y0, -inner), Vec3::new(-inner, y1, inner)),
                    (Vec3::new(inner, y0, -inner), Vec3::new(outer, y1, inner)),
                ] {
                    cuboid(d, a, b);
                }
            };
            if void > 0.0 {
                ring(d, y - t, y, w, void);
            } else {
                cuboid(d, Vec3::new(-w, y - t, -w), Vec3::new(w, y, w));
            }
            // Garde-corps : lisse haute et montants.
            let rail = w - 0.3;
            let corners = [
                Vec3::new(-rail, y, -rail),
                Vec3::new(rail, y, -rail),
                Vec3::new(rail, y, rail),
                Vec3::new(-rail, y, rail),
            ];
            for i in 0..4 {
                let (a, b) = (corners[i], corners[(i + 1) % 4]);
                let up = Vec3::Y * RAIL_H;
                beam(d, a + up, b + up, 0.12);
                let posts = ((b - a).length() / 3.0).ceil() as usize;
                for p in 0..posts {
                    let q = a.lerp(b, p as f32 / posts as f32);
                    beam(d, q, q + up, 0.08);
                }
            }
            // Pavillons des étages (restaurants, salles), sauf au sommet.
            if void > 0.0 {
                let ph = 4.5;
                for s in [1.0f32, -1.0] {
                    let (a, b) = (void + 1.0, w - 2.0);
                    if b > a + 2.0 {
                        cuboid(
                            d,
                            Vec3::new(-b * 0.6, y, s * a),
                            Vec3::new(b * 0.6, y + ph, s * b),
                        );
                    }
                }
            }
        }
        // Sommet : lanterne et antenne.
        let w = profile_at(&l.outline, l.top);
        cuboid(d, Vec3::new(-w, l.top - 3.0, -w), Vec3::new(w, l.top, w));
        let lantern = w * 0.6;
        cuboid(
            d,
            Vec3::new(-lantern, l.top, -lantern),
            Vec3::new(lantern, l.top + (l.antenna - l.top) * 0.2, lantern),
        );
        beam(
            d,
            Vec3::new(0.0, l.top, 0.0),
            Vec3::new(0.0, l.antenna, 0.0),
            0.9,
        );
    });
    d
}

/// Socles des piles pour les collisions : centre et demi-taille (m), repère local.
pub fn lattice_feet(l: &LatticeSpec) -> Vec<(Vec3, Vec3)> {
    [(1.0f32, 1.0f32), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)]
        .iter()
        .map(|&(sx, sz)| {
            let c = pier_corners(l, sx, sz, 0.0);
            let mid = (c[0] + c[2]) / 2.0;
            let half = (c[2] - c[0]) / 2.0 + Vec3::new(1.2, 0.0, 1.2);
            let h = 6.0;
            (Vec3::new(mid.x, h, mid.z), Vec3::new(half.x, h, half.z))
        })
        .collect()
}

/// Fontaine : bassin rond (margelle), colonne, vasques de bronze, figures au pied. Le plan d'eau
/// est un maillage à part (`fountain_water`), avec une matière brillante.
pub fn fountain(f: &FountainSpec, stone: [f32; 3]) -> MeshData {
    let mut d = MeshData::default();
    let o = Vec3::ZERO;
    let water = f.rim - 0.25;
    paint(&mut d, stone, |d| {
        let r = f.basin;
        cylinder(d, o, r + 0.6, r + 0.6, 0.0, f.rim, true);
        cylinder(d, o, r, r, water - 0.4, f.rim, false);
        annulus(d, o + Vec3::Y * f.rim, r, r + 0.6, true);
        // Socle de la colonne, dans l'eau.
        let base = f.column * 3.0;
        cylinder(d, o, base, base * 0.8, 0.0, f.rim + 0.9, true);
        annulus(d, o + Vec3::Y * (f.rim + 0.9), 0.0, base * 0.8, true);
    });
    paint(&mut d, f.bronze, |d| {
        let top = f.bowls.iter().map(|b| b[0]).fold(f.rim, f32::max) + 0.8;
        cylinder(d, o, f.column, f.column * 0.7, f.rim + 0.9, top, true);
        for b in &f.bowls {
            let (y, r) = (b[0], b[1]);
            // Dessous en cône, lèvre, et le dessus en creux.
            cylinder(d, o, f.column, r, y - r * 0.35, y, true);
            cylinder(d, o, r, r, y, y + 0.25, true);
            annulus(d, o + Vec3::Y * (y + 0.15), f.column, r - 0.05, true);
        }
        // Figures assises autour de la colonne (tritons, néréides) : troncs ronds penchés.
        let n = 6;
        for k in 0..n {
            let a = std::f32::consts::TAU * k as f32 / n as f32;
            let at = Vec3::new(a.cos(), 0.0, a.sin()) * (f.basin * 0.55);
            let foot = at + Vec3::Y * (water - 0.1);
            let head = at * 0.86 + Vec3::Y * (water + 2.2);
            beam(d, foot, head, 0.9);
            beam(d, head, head + Vec3::Y * 0.55, 0.45);
        }
    });
    d
}

/// Plan d'eau du bassin.
pub fn fountain_water(f: &FountainSpec) -> MeshData {
    let mut d = MeshData::default();
    annulus(&mut d, Vec3::Y * (f.rim - 0.25), 0.0, f.basin, true);
    d
}

/// Pont : parapets de pierre, bandeau et arches sur les deux rives du tablier, avant-becs des
/// piles dans l'eau, lampadaires. En coordonnées du monde ; `water_y` : niveau de l'eau.
pub fn bridge(b: &Bridge, water_y: f32, stone: [f32; 3]) -> MeshData {
    let mut d = MeshData::default();
    let a = Vec3::new(b.from[0], 0.0, b.from[1]);
    let e = Vec3::new(b.to[0], 0.0, b.to[1]);
    let len = (e - a).length();
    let t = (e - a) / len.max(1e-3);
    let n = Vec3::Y.cross(t).normalize();
    let half = b.width / 2.0;
    let at = |s: f32, o: f32, y: f32| a + t * s + n * o + Vec3::Y * y;
    paint(&mut d, stone, |d| {
        for side in [1.0f32, -1.0] {
            // Parapet plein (balustrade simplifiée) et sa lisse.
            let o0 = side * (half - PARAPET_W);
            let o1 = side * half;
            let (lo, hi) = (o0.min(o1), o0.max(o1));
            let p = [
                at(0.0, lo, 0.0),
                at(len, lo, 0.0),
                at(len, hi, 0.0),
                at(0.0, hi, 0.0),
            ];
            let up = Vec3::Y * PARAPET_H;
            for i in 0..4 {
                let (c0, c1) = (p[i], p[(i + 1) % 4]);
                let mid = (c0 + c1) / 2.0 - (p[0] + p[2]) / 2.0;
                quad(d, [c0, c1, c1 + up, c0 + up], mid.normalize_or_zero());
            }
            quad(d, [p[0] + up, p[1] + up, p[2] + up, p[3] + up], Vec3::Y);
            // Bandeau de corniche, en saillie sous le parapet.
            let face = side * (half + 0.35);
            quad(
                d,
                [
                    at(0.0, face, -0.6),
                    at(len, face, -0.6),
                    at(len, face, 0.05),
                    at(0.0, face, 0.05),
                ],
                n * side,
            );
        }
        // Avant-becs : une pile en pointe de part et d'autre, entre deux arches.
        for k in 1..b.arches {
            let s = len * k as f32 / b.arches as f32;
            for side in [1.0f32, -1.0] {
                let base = at(s, side * half, 0.0);
                let tip = base + n * (side * 3.2);
                let w = t * 2.4;
                let y0 = Vec3::Y * (water_y - 0.3);
                let y1 = Vec3::Y * -0.6;
                for (c0, c1) in [(base - w, tip), (tip, base + w)] {
                    let mid = (c0 + c1) / 2.0 - base;
                    quad(
                        d,
                        [c0 + y0, c1 + y0, c1 + y1, c0 + y1],
                        mid.normalize_or_zero(),
                    );
                }
                // Chapeau de l'avant-bec, et le socle d'une statue.
                let cap = [base - w, tip, base + w];
                d.push_triangle(
                    [
                        (cap[0] + y1).into(),
                        (cap[1] + y1).into(),
                        (cap[2] + y1).into(),
                    ],
                    [0.0, 1.0, 0.0],
                );
            }
        }
    });
    // Arches peintes à l'ombre sur le flanc, entre les piles.
    paint(&mut d, shade(stone, 0.55), |d| {
        for side in [1.0f32, -1.0] {
            let face = side * (half + 0.36);
            for k in 0..b.arches {
                let s0 = len * k as f32 / b.arches as f32 + 2.4;
                let s1 = len * (k + 1) as f32 / b.arches as f32 - 2.4;
                let segs = 12;
                for i in 0..segs {
                    let u0 = i as f32 / segs as f32;
                    let u1 = (i + 1) as f32 / segs as f32;
                    let y = |u: f32| {
                        (water_y - 0.2) + (water_y.abs() - 0.7) * (std::f32::consts::PI * u).sin()
                    };
                    let s = |u: f32| s0 + (s1 - s0) * u;
                    quad(
                        d,
                        [
                            at(s(u0), face, water_y - 0.2),
                            at(s(u1), face, water_y - 0.2),
                            at(s(u1), face, y(u1)),
                            at(s(u0), face, y(u0)),
                        ],
                        n * side,
                    );
                }
            }
        }
    });
    // Lampadaires sur les parapets (fonte vert sombre).
    paint(&mut d, [0.12, 0.16, 0.13], |d| {
        let count = (len / LAMP_STEP).floor().max(1.0) as usize;
        for k in 0..=count {
            let s = len * k as f32 / count as f32;
            for side in [1.0f32, -1.0] {
                let foot = at(s, side * (half - PARAPET_W / 2.0), PARAPET_H);
                beam(d, foot, foot + Vec3::Y * 4.2, 0.16);
                cuboid(
                    d,
                    foot + Vec3::new(-0.22, 4.2, -0.22),
                    foot + Vec3::new(0.22, 4.8, 0.22),
                );
            }
        }
    });
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lattice() -> LatticeSpec {
        LatticeSpec {
            outline: vec![
                [0.0, 62.5],
                [57.6, 35.3],
                [115.7, 20.5],
                [276.0, 9.3],
                [300.0, 6.0],
            ],
            pier: vec![[0.0, 25.0], [57.6, 16.0], [115.7, 10.0]],
            merge: 115.7,
            floors: vec![[57.6, 4.0], [115.7, 3.0], [276.0, 2.0]],
            top: 300.0,
            antenna: 330.0,
            panel: 6.0,
            chord: 1.1,
            brace: 0.45,
            arch_crown: 39.0,
            plinth: 3.0,
            stone: [0.7, 0.66, 0.6],
        }
    }

    fn arch() -> ArchSpec {
        ArchSpec {
            width: 45.0,
            depth: 22.0,
            height: 50.0,
            big: [14.6, 29.2],
            small: [8.4, 18.7],
            cornice: [37.0, 39.0],
        }
    }

    fn bounds(d: &MeshData) -> (Vec3, Vec3) {
        d.positions.iter().fold(
            (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
            |(lo, hi), p| (lo.min(Vec3::from(*p)), hi.max(Vec3::from(*p))),
        )
    }

    #[test]
    fn profiles_interpolate_and_clamp() {
        let p = [[0.0, 10.0], [10.0, 20.0], [30.0, 0.0]];
        assert_eq!(profile_at(&p, -5.0), 10.0);
        assert_eq!(profile_at(&p, 5.0), 15.0);
        assert_eq!(profile_at(&p, 20.0), 10.0);
        assert_eq!(profile_at(&p, 99.0), 0.0);
    }

    #[test]
    fn lattice_tower_has_the_right_size_and_open_base() {
        let l = lattice();
        let d = lattice_tower(&l, [0.4, 0.33, 0.27]);
        let (lo, hi) = bounds(&d);
        assert!((hi.y - 330.0).abs() < 0.5, "antenne {}", hi.y);
        assert!(hi.x > 62.0 && hi.x < 66.0 && lo.x < -62.0, "base {lo} {hi}");
        assert_eq!(d.colors.len(), d.positions.len(), "chaque sommet est peint");
        // On passe sous la tour : rien entre 0 et 20 m de haut au centre (à ±20 m).
        let under = d
            .positions
            .iter()
            .any(|p| p[1] < 20.0 && p[0].abs() < 20.0 && p[2].abs() < 20.0);
        assert!(!under, "la base est ouverte");
        // Treillis dense mais raisonnable.
        let tris = d.indices.len() / 3;
        assert!(tris > 8_000 && tris < 120_000, "{tris}");
        // Quatre socles de collision, aux coins.
        let feet = lattice_feet(&l);
        assert_eq!(feet.len(), 4);
        assert!(feet.iter().all(|(c, h)| c.x.abs() > 40.0 && h.x > 10.0));
    }

    #[test]
    fn arch_has_through_vaults_and_four_piers() {
        let a = arch();
        let d = triumphal_arch(&a, [0.86, 0.82, 0.72]);
        let (lo, hi) = bounds(&d);
        assert!((hi.y - 50.0).abs() < 1e-3);
        assert!(hi.x >= 22.5 && lo.z <= -11.0);
        // Aucune face ne bouche la grande voûte à hauteur d'homme sur l'axe.
        let blocks = d
            .positions
            .chunks(3)
            .zip(d.normals.chunks(3))
            .any(|(t, n)| {
                let c = (Vec3::from(t[0]) + Vec3::from(t[1]) + Vec3::from(t[2])) / 3.0;
                c.y > 0.5
                    && c.y < 20.0
                    && c.x.abs() < 6.0
                    && c.z.abs() < 10.0
                    && n[0][2].abs() > 0.9
            });
        assert!(!blocks, "la grande arche est traversante");
        let piers = arch_piers(&a);
        assert_eq!(piers.len(), 8, "4 piliers et 4 socles de groupes");
        for (c, h) in &piers[..4] {
            // Un pilier ne déborde ni sur la grande voûte ni sur le passage transversal.
            assert!(
                c.x.abs() - h.x >= 7.3 - 1e-3 && c.z.abs() - h.z >= 4.2 - 1e-3,
                "{c} {h}"
            );
            assert!(c.x.abs() + h.x <= 22.5 + 1e-3 && c.z.abs() + h.z <= 11.0 + 1e-3);
        }
        // Le contour d'une face percée : arche en plein cintre, clé à 29,2 m.
        let o = arched_outline(45.0, 37.0, 14.6, 29.2);
        let key = o
            .iter()
            .map(|p| if p[0].abs() < 1.0 { p[1] } else { 0.0 })
            .fold(0.0, f32::max);
        assert!((key - 29.2).abs() < 0.3, "{key}");
    }

    #[test]
    fn fountain_and_bridge_are_painted_and_in_place() {
        let f = FountainSpec {
            basin: 7.0,
            rim: 0.8,
            column: 0.6,
            bowls: vec![[4.0, 3.2], [6.8, 1.6]],
            bronze: [0.25, 0.3, 0.24],
        };
        let d = fountain(&f, [0.8, 0.78, 0.7]);
        let (lo, hi) = bounds(&d);
        assert!((hi.x - 7.6).abs() < 0.05 && lo.y >= -0.01 && hi.y > 6.8);
        assert_eq!(d.colors.len(), d.positions.len());
        let w = fountain_water(&f);
        assert!(w.positions.iter().all(|p| (p[1] - 0.55).abs() < 1e-4));

        let b = Bridge {
            name: "Pont".into(),
            from: [0.0, 0.0],
            to: [150.0, 0.0],
            width: 36.0,
            arches: 5,
        };
        let d = bridge(&b, -1.5, [0.8, 0.76, 0.68]);
        let (lo, hi) = bounds(&d);
        assert!(lo.x >= -0.5 && hi.x <= 150.5, "{lo} {hi}");
        assert!(hi.z > 18.0 && lo.z < -18.0 && lo.y < -1.5);
        assert_eq!(d.colors.len(), d.positions.len());
        // Rien sur la chaussée : tout est au-delà de ± (18 − 0,6) m de l'axe.
        assert!(d.positions.iter().all(|p| p[2].abs() >= 17.3));
    }
}
