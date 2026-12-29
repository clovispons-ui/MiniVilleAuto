//! Géométrie pure du rendu de la map (sans Bevy) : murs, façades, polygones.
//!
//! Repère : Y vers le haut, X vers l'est, Z vers le sud. Les points 2D sont `[x, z]`.

use std::collections::HashMap;

use super::facade::{CORNICE_V, facade_bands, facade_u, grand_bands, grand_u};

/// Part de travée où le shader des façades dessine un mur plein (`blank`).
const BLIND_U: f32 = 0.01;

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

/// Côté vers lequel regarde une normale : un des six axes (0 à 5).
fn main_side(n: [f32; 3]) -> u8 {
    let mut axis = 0;
    for k in 1..3 {
        if n[k].abs() > n[axis].abs() {
            axis = k;
        }
    }
    axis as u8 * 2 + u8::from(n[axis] < 0.0)
}

impl MeshData {
    #[cfg(test)]
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// Version allégée pour le lointain : les sommets d'une même case de `cell` m, de même couleur et
    /// tournés du même côté, se fondent en un seul ; les triangles aplatis disparaissent. Les UV sont
    /// ceux du premier sommet : à réserver aux maillages sans texture (couleurs de sommet).
    pub fn simplified(&self, cell: f32) -> MeshData {
        let mut out = MeshData::default();
        let mut slots: HashMap<([i32; 3], u8, [u8; 4]), u32> = HashMap::new();
        let mut counts: Vec<f32> = Vec::new();
        let mut remap = Vec::with_capacity(self.positions.len());
        for (i, (p, n)) in self.positions.iter().zip(&self.normals).enumerate() {
            let color = self.colors.get(i).copied();
            let key = (
                p.map(|v| (v / cell).floor() as i32),
                main_side(*n),
                color.map_or([255; 4], |c| {
                    c.map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
                }),
            );
            let slot = *slots.entry(key).or_insert_with(|| {
                out.positions.push([0.0; 3]);
                out.normals.push([0.0; 3]);
                out.colors.extend(color);
                out.uvs.extend(self.uvs.get(i));
                counts.push(0.0);
                counts.len() as u32 - 1
            });
            let s = slot as usize;
            for k in 0..3 {
                out.positions[s][k] += p[k];
                out.normals[s][k] += n[k];
            }
            counts[s] += 1.0;
            remap.push(slot);
        }
        for (s, count) in counts.iter().enumerate() {
            out.positions[s] = out.positions[s].map(|v| v / count);
            let n = out.normals[s];
            // Jamais nulle : toutes les normales d'une case pointent du même côté.
            let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
            out.normals[s] = n.map(|v| v / length);
        }
        for t in self.indices.as_chunks::<3>().0 {
            let [a, b, c] = t.map(|i| remap[i as usize]);
            if a != b && b != c && a != c {
                out.indices.extend([a, b, c]);
            }
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// Ajoute un triangle `a, b, c` avec sa normale ; le sens est corrigé pour que la face
    /// visible soit celle de `normal`.
    pub(crate) fn push_triangle(&mut self, p: [[f32; 3]; 3], normal: [f32; 3]) {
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
    pub(crate) fn push_quad(
        &mut self,
        p: [[f32; 3]; 4],
        uv: [[f32; 2]; 4],
        normal: [f32; 3],
        color: [f32; 4],
    ) {
        // Produit des diagonales : juste même si deux coins voisins sont confondus (pôle d'une boule).
        let [a, b, c, d] = p;
        let u = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let v = [d[0] - b[0], d[1] - b[1], d[2] - b[2]];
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
    /// décalé de `layout.offset` travées. Façade haussmannienne : u repart à chaque mur, qui porte
    /// un nombre entier de travées (`grand_u`). Couleur `tint`, ou `cornice` pour le bandeau du haut.
    /// `recesses` : vitrines en retrait (P65), le mur est alors percé et garni d'embrasures.
    /// `party` : arêtes mitoyennes ; ce qui dépasse du toit voisin est un pignon aveugle.
    #[allow(clippy::too_many_arguments)]
    pub fn add_facade(
        &mut self,
        ring: &[[f32; 2]],
        height: f32,
        layout: WallLayout,
        tint: [f32; 4],
        cornice: [f32; 4],
        recesses: &[Recess],
        party: &[bool],
    ) {
        let offset = layout.offset;
        let bands = if layout.grand {
            grand_bands(height)
        } else {
            facade_bands(height)
        };
        let mut along = 0.0;
        for (i, a) in ring.iter().enumerate() {
            let b = ring[(i + 1) % ring.len()];
            let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
            let len = dx.hypot(dz);
            if len < 1e-4 {
                continue;
            }
            let (dir, n) = ([dx / len, dz / len], [-dz / len, 0.0, dx / len]);
            for (storey, band) in bands.iter().enumerate() {
                let blind = storey > 0 && party.get(i).is_some_and(|p| *p);
                let (ua, ub) = if layout.grand && blind {
                    let u = grand_u(len, storey, (layout.seed + i as u32) % 16, offset).0;
                    (u.floor() + BLIND_U, u.floor() + BLIND_U)
                } else if layout.grand {
                    grand_u(len, storey, (layout.seed + i as u32) % 16, offset)
                } else {
                    (facade_u(along, offset), facade_u(along + len, offset))
                };
                let color = if band.cornice { cornice } else { tint };
                let mut holes: Vec<&Recess> = recesses
                    .iter()
                    .filter(|r| r.edge == i && !band.cornice && r.y0 >= band.y0 && r.y1 <= band.y1)
                    .collect();
                holes.sort_by(|p, q| p.s0.total_cmp(&q.s0));
                if holes.is_empty() {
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
                    continue;
                }
                // Mur percé : les pans entre les ouvertures, puis dessous et dessus de chacune.
                let v_at =
                    |y: f32| band.v0 + (y - band.y0) / (band.y1 - band.y0) * (band.v1 - band.v0);
                let pos = |s: f32, y: f32, off: f32| {
                    [
                        a[0] + dir[0] * s + n[0] * off,
                        y,
                        a[1] + dir[1] * s + n[2] * off,
                    ]
                };
                let u_at = |s: f32| ua + (ub - ua) * s / len;
                let mut pieces = Vec::with_capacity(holes.len() * 3 + 1);
                let mut done = 0.0;
                for r in &holes {
                    pieces.push((done, r.s0, band.y0, band.y1));
                    pieces.push((r.s0, r.s1, band.y0, r.y0));
                    pieces.push((r.s0, r.s1, r.y1, band.y1));
                    done = r.s1;
                }
                pieces.push((done, len, band.y0, band.y1));
                for (s0, s1, y0, y1) in pieces {
                    if s1 - s0 < 1e-4 || y1 - y0 < 1e-4 {
                        continue;
                    }
                    self.push_quad(
                        [
                            pos(s0, y0, 0.0),
                            pos(s1, y0, 0.0),
                            pos(s1, y1, 0.0),
                            pos(s0, y1, 0.0),
                        ],
                        [
                            [u_at(s0), v_at(y0)],
                            [u_at(s1), v_at(y0)],
                            [u_at(s1), v_at(y1)],
                            [u_at(s0), v_at(y1)],
                        ],
                        n,
                        color,
                    );
                }
                // Embrasures : pierre claire (bandeau de l'atlas), du mur jusqu'au fond.
                let stone = |s: f32| [u_at(s), CORNICE_V];
                for r in holes {
                    let d = -r.depth;
                    let sides = [
                        (
                            [
                                pos(r.s0, r.y0, 0.0),
                                pos(r.s0, r.y0, d),
                                pos(r.s0, r.y1, d),
                                pos(r.s0, r.y1, 0.0),
                            ],
                            [dir[0], 0.0, dir[1]],
                            r.s0,
                        ),
                        (
                            [
                                pos(r.s1, r.y0, d),
                                pos(r.s1, r.y0, 0.0),
                                pos(r.s1, r.y1, 0.0),
                                pos(r.s1, r.y1, d),
                            ],
                            [-dir[0], 0.0, -dir[1]],
                            r.s1,
                        ),
                        (
                            [
                                pos(r.s0, r.y1, 0.0),
                                pos(r.s1, r.y1, 0.0),
                                pos(r.s1, r.y1, d),
                                pos(r.s0, r.y1, d),
                            ],
                            [0.0, -1.0, 0.0],
                            r.s0,
                        ),
                        (
                            [
                                pos(r.s0, r.y0, d),
                                pos(r.s1, r.y0, d),
                                pos(r.s1, r.y0, 0.0),
                                pos(r.s0, r.y0, 0.0),
                            ],
                            [0.0, 1.0, 0.0],
                            r.s0,
                        ),
                    ];
                    for (quad, normal, s) in sides {
                        self.push_quad(quad, [stone(s); 4], normal, tint);
                    }
                }
            }
            along += len;
        }
    }

    /// Polygone horizontal à la hauteur `y`, normale vers le haut, triangulé par earcut.
    /// `holes` : trous du polygone (cours des bâtiments, bassins du sol).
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
}

/// Disposition des travées d'un mur : décalage dans l'atlas, façade haussmannienne ou non, et
/// graine du bâtiment (pièces derrière les vitres).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WallLayout {
    pub offset: f32,
    pub grand: bool,
    pub seed: u32,
}

/// Ouverture percée dans un mur (P65) : une vitrine en retrait. Coordonnées le long de l'arête
/// `edge` du contour (`s0` à `s1`, en mètres depuis son début) et en hauteur (`y0` à `y1`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Recess {
    pub edge: usize,
    pub s0: f32,
    pub s1: f32,
    pub y0: f32,
    pub y1: f32,
    /// Retrait du fond par rapport au mur (m).
    pub depth: f32,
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

    /// Un quad dont deux coins se touchent (le premier anneau d'une boule) garde le bon sens.
    #[test]
    fn a_collapsed_quad_still_faces_its_normal() {
        let pole = [0.0, 0.0, 0.0];
        let (c, d) = ([1.0, 0.2, 0.0], [0.0, 0.2, 1.0]);
        for (corners, n) in [([pole, pole, c, d], -1.0_f32), ([pole, pole, d, c], -1.0)] {
            let mut m = MeshData::default();
            m.push_quad(corners, [[0.0; 2]; 4], [0.0, n, 0.0], [1.0; 4]);
            for t in m.indices.chunks(3) {
                let p = |i: u32| m.positions[i as usize];
                let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
                let (u, v) = ([b[0] - a[0], b[2] - a[2]], [c[0] - a[0], c[2] - a[2]]);
                let up = u[1] * v[0] - u[0] * v[1];
                assert!(up * n >= 0.0, "face retournée : {t:?}");
            }
        }
    }

    #[test]
    fn simplified_meshes_melt_small_details_and_keep_big_faces() {
        // Un mur de 4 × 3 m et une moulure de 2 cm : seule la moulure disparaît.
        let mut d = MeshData::default();
        let mut quad = |x0: f32, x1: f32, y0: f32, y1: f32, z: f32| {
            let base = d.positions.len() as u32;
            d.positions
                .extend([[x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]]);
            d.normals.extend([[0.0, 0.0, 1.0]; 4]);
            d.colors.extend([[0.5, 0.5, 0.5, 1.0]; 4]);
            d.indices.extend([0, 1, 2, 0, 2, 3].map(|i: u32| base + i));
        };
        quad(0.01, 4.01, 0.01, 3.01, 0.0);
        quad(1.01, 1.03, 1.01, 1.03, 0.01);
        let s = d.simplified(0.08);
        assert_eq!(s.triangle_count(), 2, "le mur reste, la moulure disparaît");
        assert_eq!(s.positions.len(), s.normals.len());
        assert_eq!(s.positions.len(), s.colors.len());
        assert!(s.uvs.is_empty());
        // Deux faces dos à dos ne se fondent pas : une plaque mince reste une plaque.
        assert_ne!(main_side([0.0, 0.1, 1.0]), main_side([0.0, 0.1, -1.0]));
    }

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
        m.add_facade(
            &ring,
            7.0,
            WallLayout::default(),
            [1.0; 4],
            [1.0; 4],
            &[],
            &[],
        );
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

    #[test]
    fn recessed_facade_is_pierced_and_lined() {
        // Mur de 10 m le long de +x ; ouverture de 3 à 6 m, de 0,35 à 2,45 m, retrait de 0,3 m.
        let ring = [[0.0, 0.0], [10.0, 0.0], [10.0, -5.0], [0.0, -5.0]];
        let hole = Recess {
            edge: 0,
            s0: 3.0,
            s1: 6.0,
            y0: 0.35,
            y1: 2.45,
            depth: 0.3,
        };
        let (white, mut plain, mut pierced) = ([1.0; 4], MeshData::default(), MeshData::default());
        plain.add_facade(&ring, 7.0, WallLayout::default(), white, white, &[], &[]);
        pierced.add_facade(
            &ring,
            7.0,
            WallLayout::default(),
            white,
            white,
            &[hole],
            &[],
        );
        // Le bas du mur passe de 1 quad à 4 morceaux, plus 4 embrasures : 7 quads de plus.
        assert_eq!(pierced.positions.len(), plain.positions.len() + 7 * 4);
        // Aucun morceau de mur ne recouvre l'ouverture sur le plan du mur (z = 0, y entre les bords).
        for q in pierced.positions.chunks(4) {
            if q.iter().all(|p| p[2].abs() < 1e-5) {
                let (x0, x1) = (q[0][0].min(q[2][0]), q[0][0].max(q[2][0]));
                let (y0, y1) = (q[0][1].min(q[2][1]), q[0][1].max(q[2][1]));
                let covers =
                    x0 < 6.0 - 1e-4 && x1 > 3.0 + 1e-4 && y0 < 2.45 - 1e-4 && y1 > 0.35 + 1e-4;
                assert!(!covers, "{q:?} recouvre la vitrine");
            }
        }
        // Les embrasures s'enfoncent de 0,3 m côté intérieur (z de 0 vers -0,3 : normale sortante +z).
        let deepest = pierced
            .positions
            .iter()
            .filter(|p| (3.0..=6.0).contains(&p[0]) && p[2] > -1.0)
            .map(|p| p[2])
            .fold(0.0f32, f32::min);
        assert!((deepest + 0.3).abs() < 1e-5, "fond à {deepest}");
        // Normales d'embrasure tournées vers l'ouverture.
        let n = &pierced.normals;
        assert!(n.iter().any(|v| v[1] == 1.0) && n.iter().any(|v| v[1] == -1.0));
    }

    /// Deux boutiques sur le même mur : les deux vitrines sont percées, dans n'importe quel ordre.
    #[test]
    fn two_shops_on_one_wall_are_both_pierced() {
        let ring = [[0.0, 0.0], [20.0, 0.0], [20.0, -5.0], [0.0, -5.0]];
        let hole = |s0: f32| Recess {
            edge: 0,
            s0,
            s1: s0 + 3.0,
            y0: 0.35,
            y1: 2.45,
            depth: 0.3,
        };
        let white = [1.0; 4];
        let mut m = MeshData::default();
        let holes = [hole(12.0), hole(3.0)];
        m.add_facade(&ring, 7.0, WallLayout::default(), white, white, &holes, &[]);
        for x in [4.5, 13.5] {
            let walls = m.positions.chunks(4).filter(|q| {
                let on_wall = q.iter().all(|p| p[2].abs() < 1e-5);
                let (x0, x1) = (q[0][0].min(q[2][0]), q[0][0].max(q[2][0]));
                let (y0, y1) = (q[0][1].min(q[2][1]), q[0][1].max(q[2][1]));
                on_wall && x0 < x && x < x1 && y0 < 1.4 && 1.4 < y1
            });
            assert_eq!(walls.count(), 0, "vitrine à {x} m bouchée");
        }
        // Entre les deux, le mur est toujours là.
        assert!(m.positions.chunks(4).any(|q| {
            q.iter().all(|p| p[2].abs() < 1e-5) && q[0][0] < 9.0 && q[2][0] > 9.0 && q[0][1] < 1.4
        }));
    }
}
