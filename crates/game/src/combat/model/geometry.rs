//! Primitives géométriques pures pour les armes générées.

use crate::map::MeshData;

#[derive(Clone, Copy)]
enum ExtrusionAxis {
    X,
    Z,
}

const FACE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const WORN: [f32; 4] = [1.2, 1.16, 1.08, 1.0];

pub(super) fn profile_extruded(points: &[[f32; 2]], width: f32, bevel: f32) -> MeshData {
    extrude(points, width, bevel, ExtrusionAxis::X)
}

pub(super) fn section_extruded(points: &[[f32; 2]], z0: f32, z1: f32, bevel: f32) -> MeshData {
    translate(
        extrude(points, z1 - z0, bevel, ExtrusionAxis::Z),
        [0.0, 0.0, (z0 + z1) * 0.5],
    )
}

pub(super) fn cuboid(size: [f32; 3], center: [f32; 3], bevel: f32) -> MeshData {
    let [sx, sy, sz] = size;
    let points = [
        [-sy * 0.5, -sz * 0.5],
        [sy * 0.5, -sz * 0.5],
        [sy * 0.5, sz * 0.5],
        [-sy * 0.5, sz * 0.5],
    ];
    translate(
        profile_extruded(&points, sx, bevel),
        [center[0], center[1], center[2]],
    )
}

pub(super) fn translate(mut mesh: MeshData, offset: [f32; 3]) -> MeshData {
    for p in &mut mesh.positions {
        p[0] += offset[0];
        p[1] += offset[1];
        p[2] += offset[2];
    }
    mesh
}

pub(super) fn rotate_x(mut mesh: MeshData, angle: f32) -> MeshData {
    let (sin, cos) = angle.sin_cos();
    for vector in mesh.positions.iter_mut().chain(&mut mesh.normals) {
        let y = vector[1];
        let z = vector[2];
        vector[1] = y * cos - z * sin;
        vector[2] = y * sin + z * cos;
    }
    mesh
}

pub(super) fn rotate_y(mut mesh: MeshData, angle: f32) -> MeshData {
    let (sin, cos) = angle.sin_cos();
    for vector in mesh.positions.iter_mut().chain(&mut mesh.normals) {
        let x = vector[0];
        let z = vector[2];
        vector[0] = x * cos + z * sin;
        vector[2] = z * cos - x * sin;
    }
    mesh
}

pub(super) fn append(target: &mut MeshData, mut other: MeshData) {
    let offset = target.positions.len() as u32;
    target.positions.append(&mut other.positions);
    target.normals.append(&mut other.normals);
    target.colors.append(&mut other.colors);
    target.uvs.append(&mut other.uvs);
    target
        .indices
        .extend(other.indices.into_iter().map(|index| index + offset));
}

pub(super) fn tube(radius: f32, z0: f32, z1: f32, sides: usize) -> MeshData {
    lathe(&[[z0, radius], [z1, radius]], sides)
}

pub(super) fn lathe(profile: &[[f32; 2]], sides: usize) -> MeshData {
    let mut mesh = MeshData::default();
    if profile.len() < 2 {
        return mesh;
    }

    let sides = sides.max(6);
    for pair in profile.windows(2) {
        let [[z0, r0], [z1, r1]] = [pair[0], pair[1]];
        if r0 <= 0.0 && r1 <= 0.0 {
            continue;
        }
        for i in 0..sides {
            let a0 = std::f32::consts::TAU * i as f32 / sides as f32;
            let a1 = std::f32::consts::TAU * (i + 1) as f32 / sides as f32;
            let mid = (a0 + a1) * 0.5;
            let p = [
                [r0 * a0.cos(), r0 * a0.sin(), z0],
                [r0 * a1.cos(), r0 * a1.sin(), z0],
                [r1 * a1.cos(), r1 * a1.sin(), z1],
                [r1 * a0.cos(), r1 * a0.sin(), z1],
            ];
            let normal = [mid.cos(), mid.sin(), 0.0];
            quad(&mut mesh, p, normal, FACE);
        }
    }

    cap_lathe(&mut mesh, profile[0], sides, -1.0);
    cap_lathe(&mut mesh, profile[profile.len() - 1], sides, 1.0);
    mesh
}

/// Couronne creuse : le contour fermé `[z, rayon]`, donné dans le sens direct, tourne autour de Z.
/// On voit à travers, comme dans une lunette.
pub(super) fn hollow(outline: &[[f32; 2]], sides: usize) -> MeshData {
    let mut mesh = MeshData::default();
    let sides = sides.max(6);
    for (i, &[z0, r0]) in outline.iter().enumerate() {
        let [z1, r1] = outline[(i + 1) % outline.len()];
        let (along, across) = (r1 - r0, z0 - z1);
        for i in 0..sides {
            let a0 = std::f32::consts::TAU * i as f32 / sides as f32;
            let a1 = std::f32::consts::TAU * (i + 1) as f32 / sides as f32;
            let mid = (a0 + a1) * 0.5;
            let points = [
                [r0 * a0.cos(), r0 * a0.sin(), z0],
                [r0 * a1.cos(), r0 * a1.sin(), z0],
                [r1 * a1.cos(), r1 * a1.sin(), z1],
                [r1 * a0.cos(), r1 * a0.sin(), z1],
            ];
            let normal = [across * mid.cos(), across * mid.sin(), along];
            quad(&mut mesh, points, normal, FACE);
        }
    }
    mesh
}

/// Tronc de cône fermé de `from` (rayon `r0`) à `to` (rayon `r1`) : un avant-bras, un doigt.
pub(super) fn limb(from: [f32; 3], to: [f32; 3], r0: f32, r1: f32, sides: usize) -> MeshData {
    let axis = sub3(to, from);
    let length = dot3(axis, axis).sqrt();
    let forward = normalize3(axis);
    let hint = if forward[1].abs() > 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let side = normalize3(cross3(hint, forward));
    let up = cross3(forward, side);
    let turn = |v: [f32; 3]| {
        let part = |k: usize| side[k] * v[0] + up[k] * v[1] + forward[k] * v[2];
        [part(0), part(1), part(2)]
    };
    // Bouts arrondis : la forme se lit mieux qu'avec un disque plat.
    let mut mesh = lathe(
        &[
            [-r0 * 0.45, r0 * 0.55],
            [-r0 * 0.12, r0 * 0.92],
            [0.0, r0],
            [length, r1],
            [length + r1 * 0.12, r1 * 0.92],
            [length + r1 * 0.45, r1 * 0.55],
        ],
        sides,
    );
    for (p, n) in mesh.positions.iter_mut().zip(&mut mesh.normals) {
        // Normales lissées : un bras rond, sans facettes.
        let beyond = p[2].min(0.0) + (p[2] - length).max(0.0);
        *n = turn(normalize3([p[0], p[1], beyond * 1.6 + n[2] * 1e-3]));
        let moved = turn(*p);
        *p = [moved[0] + from[0], moved[1] + from[1], moved[2] + from[2]];
    }
    mesh
}

pub(super) fn ribbed_ring(
    radius: f32,
    center_z: f32,
    width: f32,
    ribs: usize,
    sides: usize,
) -> MeshData {
    let ribs = ribs.max(1);
    let step = width / ribs as f32;
    let mut profile = vec![[center_z - width * 0.5, radius * 0.92]];
    for i in 0..ribs {
        let z = center_z - width * 0.5 + step * i as f32;
        profile.extend([
            [z + step * 0.2, radius],
            [z + step * 0.72, radius],
            [z + step * 0.82, radius * 0.91],
        ]);
    }
    profile.push([center_z + width * 0.5, radius * 0.92]);
    lathe(&profile, sides)
}

pub(super) fn rail(z0: f32, z1: f32, y: f32, width: f32) -> MeshData {
    let base = [
        [-width * 0.5, y],
        [width * 0.5, y],
        [width * 0.42, y + 0.004],
        [-width * 0.42, y + 0.004],
    ];
    let mut mesh = section_extruded(&base, z0, z1, 0.0005);
    let mut z = z0 + 0.002;
    while z + 0.004 < z1 {
        let lug = [
            [-width * 0.62, y + 0.003],
            [width * 0.62, y + 0.003],
            [width * 0.48, y + 0.009],
            [-width * 0.48, y + 0.009],
        ];
        append(&mut mesh, section_extruded(&lug, z, z + 0.004, 0.0004));
        z += 0.01;
    }
    mesh
}

fn extrude(points: &[[f32; 2]], depth: f32, bevel: f32, axis: ExtrusionAxis) -> MeshData {
    let mut mesh = MeshData::default();
    if points.len() < 3 || depth <= 0.0 {
        return mesh;
    }
    let area = signed_area(points);
    if area.abs() < 1e-8 {
        return mesh;
    }
    let half = depth * 0.5;
    let bevel = bevel.clamp(0.0, half * 0.45);
    let inset = if bevel > 0.0 {
        inset_convex(points, bevel, area.signum())
    } else {
        None
    };
    let bevel = if inset.is_some() { bevel } else { 0.0 };
    let inner = inset.as_deref().unwrap_or(points);
    let inner_depth = half - bevel;

    for (index, point) in points.iter().enumerate() {
        let next = points[(index + 1) % points.len()];
        let edge = [next[0] - point[0], next[1] - point[1]];
        let outward = if area > 0.0 {
            [edge[1], -edge[0]]
        } else {
            [-edge[1], edge[0]]
        };
        let normal = profile_normal(axis, outward);
        quad(
            &mut mesh,
            [
                map_point(axis, inner_depth, point),
                map_point(axis, inner_depth, &next),
                map_point(axis, -inner_depth, &next),
                map_point(axis, -inner_depth, point),
            ],
            normal,
            FACE,
        );

        if bevel > 0.0 {
            let inner_next = inner[(index + 1) % inner.len()];
            for sign in [-1.0, 1.0] {
                let mut chamfer_normal = profile_normal(axis, outward);
                match axis {
                    ExtrusionAxis::X => chamfer_normal[0] = sign,
                    ExtrusionAxis::Z => chamfer_normal[2] = sign,
                }
                quad(
                    &mut mesh,
                    [
                        map_point(axis, sign * inner_depth, point),
                        map_point(axis, sign * inner_depth, &next),
                        map_point(axis, sign * half, &inner_next),
                        map_point(axis, sign * half, &inner[index]),
                    ],
                    normalize3(chamfer_normal),
                    WORN,
                );
            }
        }
    }

    let center = inner.iter().fold([0.0, 0.0], |sum, p| {
        [
            sum[0] + p[0] / inner.len() as f32,
            sum[1] + p[1] / inner.len() as f32,
        ]
    });
    for (index, point) in inner.iter().enumerate() {
        let next = inner[(index + 1) % inner.len()];
        for sign in [-1.0, 1.0] {
            let normal = axis_normal(axis, sign);
            triangle(
                &mut mesh,
                [
                    map_point(axis, sign * half, &center),
                    map_point(axis, sign * half, point),
                    map_point(axis, sign * half, &next),
                ],
                normal,
                FACE,
            );
        }
    }
    mesh
}

fn inset_convex(points: &[[f32; 2]], distance: f32, orientation: f32) -> Option<Vec<[f32; 2]>> {
    let mut inset = Vec::with_capacity(points.len());
    for i in 0..points.len() {
        let previous = points[(i + points.len() - 1) % points.len()];
        let current = points[i];
        let next = points[(i + 1) % points.len()];
        let previous_edge = [current[0] - previous[0], current[1] - previous[1]];
        let next_edge = [next[0] - current[0], next[1] - current[1]];
        let previous_normal = inward_normal(previous_edge, orientation);
        let next_normal = inward_normal(next_edge, orientation);
        let previous_origin = [
            current[0] + previous_normal[0] * distance,
            current[1] + previous_normal[1] * distance,
        ];
        let next_origin = [
            current[0] + next_normal[0] * distance,
            current[1] + next_normal[1] * distance,
        ];
        let denominator = cross2(previous_edge, next_edge);
        if denominator.abs() < 1e-7 {
            return None;
        }
        let between = [
            next_origin[0] - previous_origin[0],
            next_origin[1] - previous_origin[1],
        ];
        let t = cross2(between, next_edge) / denominator;
        let point = [
            previous_origin[0] + previous_edge[0] * t,
            previous_origin[1] + previous_edge[1] * t,
        ];
        if !point[0].is_finite() || !point[1].is_finite() {
            return None;
        }
        inset.push(point);
    }
    Some(inset)
}

fn inward_normal(edge: [f32; 2], orientation: f32) -> [f32; 2] {
    let length = edge[0].hypot(edge[1]).max(1e-8);
    if orientation > 0.0 {
        [-edge[1] / length, edge[0] / length]
    } else {
        [edge[1] / length, -edge[0] / length]
    }
}

fn signed_area(points: &[[f32; 2]]) -> f32 {
    (0..points.len())
        .map(|i| {
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f32>()
        * 0.5
}

fn cross2(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[1] - a[1] * b[0]
}

fn map_point(axis: ExtrusionAxis, depth: f32, point: &[f32; 2]) -> [f32; 3] {
    match axis {
        ExtrusionAxis::X => [depth, point[0], point[1]],
        ExtrusionAxis::Z => [point[0], point[1], depth],
    }
}

fn profile_normal(axis: ExtrusionAxis, outward: [f32; 2]) -> [f32; 3] {
    match axis {
        ExtrusionAxis::X => normalize3([0.0, outward[0], outward[1]]),
        ExtrusionAxis::Z => normalize3([outward[0], outward[1], 0.0]),
    }
}

fn axis_normal(axis: ExtrusionAxis, sign: f32) -> [f32; 3] {
    match axis {
        ExtrusionAxis::X => [sign, 0.0, 0.0],
        ExtrusionAxis::Z => [0.0, 0.0, sign],
    }
}

fn cap_lathe(mesh: &mut MeshData, end: [f32; 2], sides: usize, sign: f32) {
    let [z, radius] = end;
    if radius <= 0.0 {
        return;
    }
    let center = [0.0, 0.0, z];
    for i in 0..sides {
        let a0 = std::f32::consts::TAU * i as f32 / sides as f32;
        let a1 = std::f32::consts::TAU * (i + 1) as f32 / sides as f32;
        triangle(
            mesh,
            [
                center,
                [radius * a0.cos(), radius * a0.sin(), z],
                [radius * a1.cos(), radius * a1.sin(), z],
            ],
            [0.0, 0.0, sign],
            FACE,
        );
    }
}

fn quad(mesh: &mut MeshData, points: [[f32; 3]; 4], normal: [f32; 3], color: [f32; 4]) {
    triangle(mesh, [points[0], points[1], points[2]], normal, color);
    triangle(mesh, [points[0], points[2], points[3]], normal, color);
}

fn triangle(mesh: &mut MeshData, mut points: [[f32; 3]; 3], normal: [f32; 3], color: [f32; 4]) {
    let mut face = cross3(sub3(points[1], points[0]), sub3(points[2], points[0]));
    let length = dot3(face, face).sqrt();
    if length <= 1e-7 {
        return;
    }
    let normal = normalize3(normal);
    if dot3(face, normal) < 0.0 {
        points.swap(1, 2);
        face = cross3(sub3(points[1], points[0]), sub3(points[2], points[0]));
    }
    let actual = normalize3(face);
    let base = mesh.positions.len() as u32;
    mesh.positions.extend(points);
    mesh.normals.extend([actual; 3]);
    mesh.colors.extend([color; 3]);
    mesh.indices.extend([base, base + 1, base + 2]);
}

fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let length = dot3(v, v).sqrt().max(1e-8);
    [v[0] / length, v[1] / length, v[2] / length]
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beveled_profile_has_no_degenerate_triangles() {
        let profile = [[-0.05, -0.1], [0.04, -0.1], [0.05, 0.1], [-0.04, 0.1]];
        let mesh = profile_extruded(&profile, 0.03, 0.003);
        assert!(!mesh.indices.is_empty());
        for triangle in mesh.indices.as_chunks::<3>().0 {
            let a = mesh.positions[triangle[0] as usize];
            let b = mesh.positions[triangle[1] as usize];
            let c = mesh.positions[triangle[2] as usize];
            assert!(
                dot3(
                    cross3(sub3(b, a), sub3(c, a)),
                    cross3(sub3(b, a), sub3(c, a))
                ) > 1e-14
            );
        }
    }

    /// Un profil convexe donne un solide convexe : tout est derrière chaque facette. Un biseau à
    /// l'envers creuserait les bouts, et ses facettes regarderaient dedans.
    #[test]
    fn bevels_are_chamfers_not_hollows() {
        let clockwise = [[-0.04, 0.1], [0.05, 0.1], [0.04, -0.1], [-0.05, -0.1]];
        let mut other_way = clockwise;
        other_way.reverse();
        for profile in [clockwise, other_way] {
            for mesh in [
                profile_extruded(&profile, 0.03, 0.003),
                extrude(&profile, 0.03, 0.003, ExtrusionAxis::Z),
            ] {
                for triangle in mesh.indices.as_chunks::<3>().0 {
                    let a = mesh.positions[triangle[0] as usize];
                    let n = mesh.normals[triangle[0] as usize];
                    for p in &mesh.positions {
                        assert!(dot3(sub3(*p, a), n) < 1e-5, "{p:?} dépasse de {a:?}");
                    }
                }
            }
        }
    }
}
