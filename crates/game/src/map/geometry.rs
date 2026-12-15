//! Géométrie pure du rendu de la map (sans Bevy) : murs, polygones, routes, disques.
//!
//! Repère : Y vers le haut, X vers l'est, Z vers le sud. Les points 2D sont `[x, z]`.

use std::f32::consts::TAU;

use super::facade::{facade_bands, facade_u};

/// Taille d'un chunk (m) : les bâtiments d'un même carré de 100 m sont fusionnés.
pub const CHUNK_SIZE: f32 = 100.0;

/// Maillage brut : trois tableaux prêts à être donnés à Bevy.
#[derive(Default, Debug)]
pub struct MeshData {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
    /// UV et couleurs de sommet : remplis seulement par `add_facade` (vides sinon).
    pub uvs: Vec<[f32; 2]>,
    pub colors: Vec<[f32; 4]>,
}

impl MeshData {
    #[cfg(test)]
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// Ajoute un triangle `a, b, c` avec sa normale ; le sens est corrigé pour que la face
    /// visible soit celle de `normal`.
    pub(super) fn push_triangle(&mut self, p: [[f32; 3]; 3], normal: [f32; 3]) {
        let [a, b, c] = p;
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let cross = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let dot = cross[0] * normal[0] + cross[1] * normal[1] + cross[2] * normal[2];
        let p = if dot >= 0.0 { [a, b, c] } else { [a, c, b] };
        let base = self.positions.len() as u32;
        self.positions.extend(p);
        self.normals.extend([normal; 3]);
        self.indices.extend([base, base + 1, base + 2]);
    }

    /// Un quad vertical par arête de l'anneau (de y = 0 à `height`), normales vers l'extérieur.
    /// L'anneau est ouvert et anti-horaire vu de dessus (convention de `mapgen`).
    pub fn add_walls(&mut self, ring: &[[f32; 2]], height: f32) {
        self.add_walls_between(ring, 0.0, height);
    }

    /// Comme `add_walls`, mais de `y0` à `y1` (parois de quai sous le sol, par exemple).
    pub fn add_walls_between(&mut self, ring: &[[f32; 2]], y0: f32, y1: f32) {
        for (i, a) in ring.iter().enumerate() {
            let b = ring[(i + 1) % ring.len()];
            let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
            let len = dx.hypot(dz);
            if len < 1e-4 {
                continue;
            }
            // Extérieur d'un anneau anti-horaire vu de dessus : à droite de la direction.
            let n = [-dz / len, 0.0, dx / len];
            let (a0, b0) = ([a[0], y0, a[1]], [b[0], y0, b[1]]);
            let (a1, b1) = ([a[0], y1, a[1]], [b[0], y1, b[1]]);
            self.push_triangle([a0, b0, b1], n);
            self.push_triangle([a0, b1, a1], n);
        }
    }

    /// Quad `a0, b0, b1, a1` (4 sommets partagés) avec UV et couleur ; sens corrigé selon `normal`.
    fn push_quad(
        &mut self,
        p: [[f32; 3]; 4],
        uv: [[f32; 2]; 4],
        normal: [f32; 3],
        color: [f32; 4],
    ) {
        let [a, b, c, _] = p;
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let cross = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let dot = cross[0] * normal[0] + cross[1] * normal[1] + cross[2] * normal[2];
        let base = self.positions.len() as u32;
        self.positions.extend(p);
        self.normals.extend([normal; 4]);
        self.uvs.extend(uv);
        self.colors.extend([color; 4]);
        let order = if dot >= 0.0 {
            [0, 1, 2, 0, 2, 3]
        } else {
            [0, 2, 1, 0, 3, 2]
        };
        self.indices.extend(order.map(|i| base + i));
    }

    /// Murs texturés d'un bâtiment : un quad par arête et par bande d'étage (`facade_bands`).
    /// u suit la distance cumulée le long du contour (pas d'étirement, pas de saut aux coins),
    /// décalé de `offset` travées. Couleur `tint`, ou `cornice` pour le bandeau du haut.
    pub fn add_facade(
        &mut self,
        ring: &[[f32; 2]],
        height: f32,
        offset: f32,
        tint: [f32; 4],
        cornice: [f32; 4],
    ) {
        let bands = facade_bands(height);
        let mut along = 0.0;
        for (i, a) in ring.iter().enumerate() {
            let b = ring[(i + 1) % ring.len()];
            let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
            let len = dx.hypot(dz);
            if len < 1e-4 {
                continue;
            }
            let n = [-dz / len, 0.0, dx / len];
            let (ua, ub) = (facade_u(along, offset), facade_u(along + len, offset));
            for band in &bands {
                let color = if band.cornice { cornice } else { tint };
                self.push_quad(
                    [
                        [a[0], band.y0, a[1]],
                        [b[0], band.y0, b[1]],
                        [b[0], band.y1, b[1]],
                        [a[0], band.y1, a[1]],
                    ],
                    [[ua, band.v0], [ub, band.v0], [ub, band.v1], [ua, band.v1]],
                    n,
                    color,
                );
            }
            along += len;
        }
    }

    /// Polygone horizontal à la hauteur `y`, normale vers le haut, triangulé par earcut.
    /// `holes` : trous du polygone (vide pour ignorer les cours des bâtiments).
    pub fn add_flat_polygon(&mut self, outer: &[[f32; 2]], holes: &[Vec<[f32; 2]>], y: f32) {
        let mut pts: Vec<[f32; 2]> = outer.to_vec();
        let mut hole_starts: Vec<u32> = Vec::new();
        for h in holes {
            hole_starts.push(pts.len() as u32);
            pts.extend_from_slice(h);
        }
        let mut tris: Vec<u32> = Vec::new();
        earcut::Earcut::new().earcut_slice(&pts, &hole_starts, &mut tris);
        for t in tris.as_chunks::<3>().0 {
            let p = |i: u32| [pts[i as usize][0], y, pts[i as usize][1]];
            self.push_triangle([p(t[0]), p(t[1]), p(t[2])], [0.0, 1.0, 0.0]);
        }
    }

    /// Un quad de largeur `width` le long du segment `a` → `b`, à la hauteur `y`.
    pub fn add_road_segment(&mut self, a: [f32; 2], b: [f32; 2], width: f32, y: f32) {
        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dz);
        if len < 1e-4 {
            return;
        }
        let h = width / 2.0;
        let (nx, nz) = (-dz / len * h, dx / len * h);
        let p = |x: f32, z: f32| [x, y, z];
        let (a0, a1) = (p(a[0] + nx, a[1] + nz), p(a[0] - nx, a[1] - nz));
        let (b0, b1) = (p(b[0] + nx, b[1] + nz), p(b[0] - nx, b[1] - nz));
        let up = [0.0, 1.0, 0.0];
        self.push_triangle([a0, a1, b1], up);
        self.push_triangle([a0, b1, b0], up);
    }

    /// Disque (polygone régulier à `sides` côtés) à plat, normale vers le haut.
    pub fn add_disc(&mut self, center: [f32; 2], radius: f32, sides: u32, y: f32) {
        let pt = |i: u32| {
            let t = TAU * i as f32 / sides as f32;
            [
                center[0] + radius * t.cos(),
                y,
                center[1] + radius * t.sin(),
            ]
        };
        for i in 0..sides {
            self.push_triangle(
                [[center[0], y, center[1]], pt(i), pt(i + 1)],
                [0.0, 1.0, 0.0],
            );
        }
    }
}

/// Chunk `(cx, cz)` qui contient le point `[x, z]`.
pub fn chunk_of(p: [f32; 2]) -> (i32, i32) {
    (
        (p[0] / CHUNK_SIZE).floor() as i32,
        (p[1] / CHUNK_SIZE).floor() as i32,
    )
}

/// Centroïde d'un anneau (moyenne des sommets : suffisant pour choisir un chunk).
pub fn ring_centroid(ring: &[[f32; 2]]) -> [f32; 2] {
    let n = ring.len().max(1) as f32;
    let (sx, sz) = ring
        .iter()
        .fold((0.0, 0.0), |s, p| (s.0 + p[0], s.1 + p[1]));
    [sx / n, sz / n]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Carré de 10 m, anti-horaire vu de dessus (comme dans `libourne.json`).
    const SQUARE: [[f32; 2]; 4] = [[0.0, 0.0], [10.0, 0.0], [10.0, -10.0], [0.0, -10.0]];

    #[test]
    fn cube_has_12_triangles_with_outward_normals() {
        let mut m = MeshData::default();
        m.add_walls(&SQUARE, 5.0);
        m.add_flat_polygon(&SQUARE, &[], 5.0);
        assert_eq!(m.triangle_count(), 8 + 2); // 4 murs × 2 + toit × 2 (le dessous manque)
        let c = ring_centroid(&SQUARE);
        for (t, n) in m.indices.chunks(3).zip(m.normals.chunks(3)) {
            let a = m.positions[t[0] as usize];
            let n = n[0];
            // La normale pointe à l'opposé du centre du bâtiment (ou vers le haut pour le toit).
            let out = (a[0] - c[0]) * n[0] + (a[2] - c[1]) * n[2] + (a[1] - 2.5) * n[1];
            assert!(out > 0.0, "normale vers l'intérieur : {n:?}");
        }
    }

    #[test]
    fn triangle_winding_matches_normal() {
        let mut m = MeshData::default();
        m.add_walls(&SQUARE, 5.0);
        m.add_flat_polygon(&SQUARE, &[], 5.0);
        m.add_road_segment([0.0, 0.0], [10.0, 0.0], 4.0, 0.02);
        m.add_disc([0.0, 0.0], 2.0, 10, 0.02);
        for (t, n) in m.indices.chunks(3).zip(m.normals.chunks(3)) {
            let [a, b, c] = [0, 1, 2].map(|i| m.positions[t[i] as usize]);
            let (u, v) = (
                [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
                [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
            );
            let cross = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            assert!(cross[0] * n[0][0] + cross[1] * n[0][1] + cross[2] * n[0][2] > 0.0);
        }
    }

    #[test]
    fn polygon_with_hole_and_concave_shape() {
        // L concave : 4 triangles. Carré troué (4 + 4 sommets) : 8 triangles.
        let l = [
            [0.0, 0.0],
            [4.0, 0.0],
            [4.0, -2.0],
            [2.0, -2.0],
            [2.0, -4.0],
            [0.0, -4.0],
        ];
        let mut m = MeshData::default();
        m.add_flat_polygon(&l, &[], 0.0);
        assert_eq!(m.triangle_count(), 4);
        // Carré troué (4 + 4 sommets) : 8 triangles. Le trou est horaire vu de dessus.
        let hole = vec![[2.0, -2.0], [2.0, -8.0], [8.0, -8.0], [8.0, -2.0]];
        let mut m = MeshData::default();
        m.add_flat_polygon(&SQUARE, &[hole], 0.0);
        assert_eq!(m.triangle_count(), 8);
    }

    #[test]
    fn facade_uv_follow_meters_on_skewed_short_walls() {
        // Triangle en biais avec un côté court : u / mètre identique sur chaque mur.
        let ring = [[0.0, 0.0], [7.0, -3.0], [1.0, -1.5]];
        let mut m = MeshData::default();
        m.add_facade(&ring, 7.0, 0.0, [1.0; 4], [1.0; 4]);
        assert_eq!(m.uvs.len(), m.positions.len());
        assert_eq!(m.colors.len(), m.positions.len());
        for q in 0..m.positions.len() / 4 {
            let (p0, p1) = (m.positions[4 * q], m.positions[4 * q + 1]);
            let len = (p1[0] - p0[0]).hypot(p1[2] - p0[2]);
            let du = m.uvs[4 * q + 1][0] - m.uvs[4 * q][0];
            assert!(
                (du - len / 16.0).abs() < 1e-5,
                "u étiré sur un mur de {len} m"
            );
        }
        // Normales vers l'extérieur et sens des triangles cohérent.
        for t in m.indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|i| m.positions[t[i] as usize]);
            let n = m.normals[t[0] as usize];
            let (u, v) = (
                [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
                [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
            );
            let cross = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            assert!(cross[0] * n[0] + cross[1] * n[1] + cross[2] * n[2] > 0.0);
        }
    }

    #[test]
    fn chunks_use_floor() {
        assert_eq!(chunk_of([5.0, -5.0]), (0, -1));
        assert_eq!(chunk_of([-0.1, 100.0]), (-1, 1));
    }
}
