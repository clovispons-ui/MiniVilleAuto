//! Petits outils pour construire des `MeshData` : sommets, quads, boîtes, cylindres, tours de
//! révolution (« lathe », comme `LatheGeometry` de three.js) et tores. Sans Bevy sauf `glam`.

use bevy::math::{Mat3, Mat4, Vec3};

use crate::map::MeshData;

pub fn vert(m: &mut MeshData, p: [f64; 3], n: [f64; 3]) -> u32 {
    m.positions.push([p[0] as f32, p[1] as f32, p[2] as f32]);
    m.normals.push([n[0] as f32, n[1] as f32, n[2] as f32]);
    (m.positions.len() - 1) as u32
}

/// Sommet avec une couleur (le maillage doit alors avoir une couleur pour tous ses sommets).
pub fn vert_c(m: &mut MeshData, p: [f64; 3], n: [f64; 3], c: [f32; 3]) -> u32 {
    m.colors.push([c[0], c[1], c[2], 1.0]);
    vert(m, p, n)
}

/// Deux triangles (a, b, c) et (a, c, d) ; un triangle d'aire nulle n'est pas émis.
pub fn quad(m: &mut MeshData, a: u32, b: u32, c: u32, d: u32) {
    for t in [[a, b, c], [a, c, d]] {
        let p = |i: u32| Vec3::from(m.positions[i as usize]);
        let area = (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])).length();
        if area > 1e-7 {
            m.indices.extend(t);
        }
    }
}

/// Ajoute `src` transformé par `m` (positions et normales), teinté de `color` s'il y en a une.
pub fn append(dst: &mut MeshData, src: &MeshData, m: Mat4, color: Option<[f32; 3]>) {
    let nm = Mat3::from_mat4(m).inverse().transpose();
    let flip = m.determinant() < 0.0;
    let base = dst.positions.len() as u32;
    for (i, p) in src.positions.iter().enumerate() {
        dst.positions
            .push(m.transform_point3(Vec3::from(*p)).to_array());
        dst.normals.push(
            (nm * Vec3::from(src.normals[i]))
                .normalize_or_zero()
                .to_array(),
        );
        if let Some(c) = color {
            dst.colors.push([c[0], c[1], c[2], 1.0]);
        } else if let Some(c) = src.colors.get(i) {
            dst.colors.push(*c);
        }
        if let Some(uv) = src.uvs.get(i) {
            dst.uvs.push(*uv);
        }
    }
    for t in src.indices.as_chunks::<3>().0 {
        if flip {
            dst.indices.extend([base + t[0], base + t[2], base + t[1]]);
        } else {
            dst.indices.extend([base + t[0], base + t[1], base + t[2]]);
        }
    }
}

/// Boîte centrée sur l'origine, normales plates.
pub fn cuboid(w: f32, h: f32, d: f32) -> MeshData {
    let mut m = MeshData::default();
    let (x, y, z) = (w as f64 / 2.0, h as f64 / 2.0, d as f64 / 2.0);
    let faces: [([f64; 3], [[f64; 3]; 4]); 6] = [
        (
            [1.0, 0.0, 0.0],
            [[x, -y, z], [x, -y, -z], [x, y, -z], [x, y, z]],
        ),
        (
            [-1.0, 0.0, 0.0],
            [[-x, -y, -z], [-x, -y, z], [-x, y, z], [-x, y, -z]],
        ),
        (
            [0.0, 1.0, 0.0],
            [[-x, y, z], [x, y, z], [x, y, -z], [-x, y, -z]],
        ),
        (
            [0.0, -1.0, 0.0],
            [[-x, -y, -z], [x, -y, -z], [x, -y, z], [-x, -y, z]],
        ),
        (
            [0.0, 0.0, 1.0],
            [[-x, -y, z], [x, -y, z], [x, y, z], [-x, y, z]],
        ),
        (
            [0.0, 0.0, -1.0],
            [[x, -y, -z], [-x, -y, -z], [-x, y, -z], [x, y, -z]],
        ),
    ];
    for (n, p) in faces {
        let ids: Vec<u32> = p.iter().map(|q| vert(&mut m, *q, n)).collect();
        quad(&mut m, ids[0], ids[1], ids[2], ids[3]);
    }
    m
}

/// Cylindre d'axe Y, de hauteur `h`, rayons `r0` (bas) et `r1` (haut), fermé aux deux bouts.
pub fn cylinder(r0: f32, r1: f32, h: f32, seg: usize) -> MeshData {
    let mut m = MeshData::default();
    let (hh, dr) = (h as f64 / 2.0, (r0 - r1) as f64);
    let slope = dr.atan2(h as f64);
    for k in 0..seg {
        let (a0, a1) = (
            k as f64 / seg as f64 * std::f64::consts::TAU,
            (k + 1) as f64 / seg as f64 * std::f64::consts::TAU,
        );
        let mut ids = [0u32; 4];
        for (s, (a, y, r)) in [(a0, -hh, r0), (a1, -hh, r0), (a1, hh, r1), (a0, hh, r1)]
            .into_iter()
            .enumerate()
        {
            let (c, sn) = (a.cos(), a.sin());
            let n = [c * slope.cos(), slope.sin(), sn * slope.cos()];
            ids[s] = vert(&mut m, [c * r as f64, y, sn * r as f64], n);
        }
        quad(&mut m, ids[1], ids[0], ids[3], ids[2]);
        for (r, y, ny, flip) in [(r0, -hh, -1.0, true), (r1, hh, 1.0, false)] {
            let c = vert(&mut m, [0.0, y, 0.0], [0.0, ny, 0.0]);
            let p0 = vert(
                &mut m,
                [a0.cos() * r as f64, y, a0.sin() * r as f64],
                [0.0, ny, 0.0],
            );
            let p1 = vert(
                &mut m,
                [a1.cos() * r as f64, y, a1.sin() * r as f64],
                [0.0, ny, 0.0],
            );
            if flip {
                quad(&mut m, c, p0, p1, p1);
            } else {
                quad(&mut m, c, p1, p0, p0);
            }
        }
    }
    m
}

/// Surface de révolution autour de l'axe X : `profile` est une liste de (rayon, position sur
/// l'axe), parcourue dans le sens où la normale sort de la surface.
pub fn lathe_x(profile: &[(f32, f32)], seg: usize) -> MeshData {
    let mut m = MeshData::default();
    let n = profile.len();
    if n < 2 {
        return m;
    }
    // normale du profil en chaque point : perpendiculaire à la tangente
    let normal2d = |i: usize| -> (f64, f64) {
        let a = profile[i.saturating_sub(1)];
        let b = profile[(i + 1).min(n - 1)];
        let (dr, dx) = ((b.0 - a.0) as f64, (b.1 - a.1) as f64);
        let l = dr.hypot(dx).max(1e-9);
        // tangente (dr, dx) ; la normale (rayon, axe) = (dx, -dr) / l
        (dx / l, -dr / l)
    };
    for k in 0..seg {
        let (a0, a1) = (
            k as f64 / seg as f64 * std::f64::consts::TAU,
            (k + 1) as f64 / seg as f64 * std::f64::consts::TAU,
        );
        let mut prev: Option<[u32; 2]> = None;
        for (i, &(r, x)) in profile.iter().enumerate() {
            let (nr, nx) = normal2d(i);
            let mut ids = [0u32; 2];
            for (s, a) in [a0, a1].into_iter().enumerate() {
                let (c, sn) = (a.cos(), a.sin());
                ids[s] = vert(
                    &mut m,
                    [x as f64, c * r as f64, sn * r as f64],
                    [nx, c * nr, sn * nr],
                );
            }
            if let Some(p) = prev {
                quad(&mut m, p[0], p[1], ids[1], ids[0]);
            }
            prev = Some(ids);
        }
    }
    m
}

/// Tore (anneau) d'axe Z, de rayon `big`, section `small`.
pub fn torus(big: f32, small: f32, seg: usize, side: usize) -> MeshData {
    let mut m = MeshData::default();
    let tau = std::f64::consts::TAU;
    for i in 0..seg {
        for j in 0..side {
            let mut ids = [0u32; 4];
            for (s, (ii, jj)) in [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)]
                .into_iter()
                .enumerate()
            {
                let (u, v) = (ii as f64 / seg as f64 * tau, jj as f64 / side as f64 * tau);
                let (cu, su, cv, sv) = (u.cos(), u.sin(), v.cos(), v.sin());
                let r = big as f64 + small as f64 * cv;
                ids[s] = vert(
                    &mut m,
                    [r * cu, r * su, small as f64 * sv],
                    [cv * cu, cv * su, sv],
                );
            }
            quad(&mut m, ids[0], ids[3], ids[2], ids[1]);
        }
    }
    m
}

/// Transformation « position, rotation d'Euler Y-X-Z, échelle » comme `xf` du JS.
pub fn xf(p: [f32; 3], rot: [f32; 3], scale: [f32; 3]) -> Mat4 {
    Mat4::from_scale_rotation_translation(
        Vec3::from(scale),
        bevy::math::Quat::from_euler(bevy::math::EulerRot::YXZ, rot[1], rot[0], rot[2]),
        Vec3::from(p),
    )
}

/// Un point d'une surface : position et normale sortante.
pub type Point = (Vec3, Vec3);

/// Nappe : des rangées de points de même longueur, reliées par des quads tournés du côté des
/// normales. `uv` : U le long d'une rangée, V d'une rangée à l'autre.
pub fn sheet(m: &mut MeshData, rows: &[Vec<Point>], uv: bool) {
    let (nr, nc) = (rows.len(), rows.first().map_or(0, Vec::len));
    if nr < 2 || nc < 2 {
        return;
    }
    let base = m.positions.len() as u32;
    for (i, row) in rows.iter().enumerate() {
        for (j, (p, n)) in row.iter().enumerate() {
            m.positions.push(p.to_array());
            m.normals.push(n.to_array());
            if uv {
                m.uvs
                    .push([j as f32 / (nc - 1) as f32, i as f32 / (nr - 1) as f32]);
            }
        }
    }
    let id = |i: usize, j: usize| base + (i * nc + j) as u32;
    for i in 0..nr - 1 {
        for j in 0..nc - 1 {
            let q = [
                rows[i][j],
                rows[i][j + 1],
                rows[i + 1][j + 1],
                rows[i + 1][j],
            ];
            let area = (q[2].0 - q[0].0).cross(q[3].0 - q[1].0);
            let n = q[0].1 + q[1].1 + q[2].1 + q[3].1;
            let ids = [id(i, j), id(i, j + 1), id(i + 1, j + 1), id(i + 1, j)];
            if area.dot(n) >= 0.0 {
                quad(m, ids[0], ids[1], ids[2], ids[3]);
            } else {
                quad(m, ids[0], ids[3], ids[2], ids[1]);
            }
        }
    }
}

/// Ruban de demi-largeur `hw` qui suit des points d'une surface, décollé de `lift`.
pub fn strip(m: &mut MeshData, pts: &[Point], hw: f32, lift: f32) {
    if pts.len() < 2 {
        return;
    }
    let edge = |s: f32| -> Vec<Point> {
        (0..pts.len())
            .map(|k| {
                let ahead = pts[(k + 1).min(pts.len() - 1)].0 - pts[k.saturating_sub(1)].0;
                let (p, n) = pts[k];
                let side = n.cross(ahead).normalize_or_zero();
                (p + side * (s * hw) + n * lift, n)
            })
            .collect()
    };
    sheet(m, &[edge(-1.0), edge(1.0)], false);
}

/// Tube de rayon `r` le long d'une ligne brisée, ouvert aux deux bouts.
pub fn tube(m: &mut MeshData, pts: &[Vec3], r: f32, sides: usize) {
    if pts.len() < 2 {
        return;
    }
    let rows: Vec<Vec<Point>> = (0..pts.len())
        .map(|k| {
            let t =
                (pts[(k + 1).min(pts.len() - 1)] - pts[k.saturating_sub(1)]).normalize_or_zero();
            let a = if t.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
            let u = t.cross(a).normalize_or_zero();
            let v = t.cross(u);
            (0..=sides)
                .map(|i| {
                    let (s, c) = (i as f32 / sides as f32 * std::f32::consts::TAU).sin_cos();
                    let n = u * c + v * s;
                    (pts[k] + n * r, n)
                })
                .collect()
        })
        .collect();
    sheet(m, &rows, false);
}

/// Coussin aux coins ronds, centré : ellipsoïde plus ou moins carré (`e` = 1 : rond, 0,3 : boîte).
pub fn pod(r: [f32; 3], e: f32, seg: usize) -> MeshData {
    let mut m = MeshData::default();
    let pw = |v: f32, e: f32| v.signum() * v.abs().powf(e);
    let half = std::f32::consts::FRAC_PI_2;
    let rows: Vec<Vec<Point>> = (0..=seg)
        .map(|i| {
            let (sa, ca) = (-half + std::f32::consts::PI * i as f32 / seg as f32).sin_cos();
            (0..=2 * seg)
                .map(|j| {
                    let (sb, cb) = (std::f32::consts::PI * j as f32 / seg as f32).sin_cos();
                    let ca = ca.max(0.0);
                    let at =
                        |k: f32| Vec3::new(pw(ca, k) * pw(cb, k), pw(sa, k), pw(ca, k) * pw(sb, k));
                    let n = at(2.0 - e) / Vec3::from(r);
                    (at(e) * Vec3::from(r), n.normalize_or(Vec3::Y * sa.signum()))
                })
                .collect()
        })
        .collect();
    sheet(&mut m, &rows, false);
    m
}

/// Pastille elliptique posée sur une surface : `up` et `r` donnent ses axes, `dome` son bombé.
pub fn disc(m: &mut MeshData, (p, n): Point, up: Vec3, r: [f32; 2], seg: usize, dome: f32) {
    let x = up.cross(n).normalize_or(Vec3::X);
    let y = n.cross(x);
    let ring: Vec<Point> = (0..=seg)
        .map(|k| {
            let (s, c) = (k as f32 / seg as f32 * std::f32::consts::TAU).sin_cos();
            let out = x * (c * r[0]) + y * (s * r[1]);
            let tilt = out.normalize_or_zero() * (2.0 * dome / r[0].min(r[1]));
            (p + out, (n + tilt).normalize_or(n))
        })
        .collect();
    let centre = vec![(p + n * dome, n); seg + 1];
    sheet(m, &[centre, ring], false);
}
