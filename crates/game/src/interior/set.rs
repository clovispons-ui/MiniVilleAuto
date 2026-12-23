//! Boîte à outils des décors intérieurs, sans Bevy : on pose des formes simples (pavés, tours,
//! images imprimées) dans un repère local que l'on peut déplacer et tourner. Tout ce qui partage
//! une même matière finit dans un seul maillage : une pièce remplie de centaines d'objets ne
//! coûte que quelques appels de dessin.
//!
//! Repère : X vers la droite, Y vers le haut, Z vers l'avant (vers le client, face visible).

use std::f32::consts::{FRAC_PI_2, TAU};

use crate::map::MeshData;

pub type Rgb = [f32; 3];
pub type P3 = [f32; 3];

/// Matières : une par matériau Bevy (voir `super::build`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skin {
    /// Mat : tissu, plâtre, carton, bois brut.
    Matte,
    /// Satiné : laque, plastique, céramique, fruits.
    Satin,
    Metal,
    Glass,
    /// Émet de la lumière (couleur au-delà de 1 permise).
    Glow,
    /// Image de l'atlas imprimé (`print`).
    Print,
    /// Comme `Print`, mais lumineux : écrans, panneaux rétroéclairés.
    Screen,
    /// Miroir.
    Mirror,
}

impl Skin {
    pub const ALL: [Skin; 8] = [
        Skin::Matte,
        Skin::Satin,
        Skin::Metal,
        Skin::Glass,
        Skin::Glow,
        Skin::Print,
        Skin::Screen,
        Skin::Mirror,
    ];
}

/// Volume qui bloque le joueur : coins min et max, dans le repère de la pièce.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Solid {
    pub min: P3,
    pub max: P3,
}

/// Déplacement et lacet courants (rotation autour de Y).
#[derive(Debug, Clone, Copy)]
struct Frame {
    at: P3,
    sin: f32,
    cos: f32,
}

impl Frame {
    const HOME: Frame = Frame {
        at: [0.0; 3],
        sin: 0.0,
        cos: 1.0,
    };

    fn turn(&self, v: P3) -> P3 {
        [
            v[0] * self.cos + v[2] * self.sin,
            v[1],
            -v[0] * self.sin + v[2] * self.cos,
        ]
    }

    fn point(&self, p: P3) -> P3 {
        let t = self.turn(p);
        [t[0] + self.at[0], t[1] + self.at[1], t[2] + self.at[2]]
    }
}

/// Le décor en cours de construction.
#[derive(Debug)]
pub struct Set {
    pub parts: [MeshData; 8],
    pub solids: Vec<Solid>,
    frame: Frame,
    seed: u32,
}

/// Couleur sRGB vers linéaire (les couleurs de sommet sont linéaires).
fn linear(c: Rgb) -> [f32; 4] {
    let f = |v: f32| {
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    [f(c[0]), f(c[1]), f(c[2]), 1.0]
}

/// Mélange deux couleurs.
pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

/// Assombrit ou éclaircit une couleur.
pub fn shade(c: Rgb, k: f32) -> Rgb {
    c.map(|v| (v * k).clamp(0.0, 1.0))
}

impl Set {
    pub fn new(seed: u32) -> Self {
        Self {
            parts: Default::default(),
            solids: Vec::new(),
            frame: Frame::HOME,
            seed: seed | 1,
        }
    }

    /// Nombre pseudo-aléatoire dans [0, 1[ : le même commerce est toujours rangé pareil.
    pub fn roll(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed >> 8) as f32 / (1u32 << 24) as f32
    }

    pub fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.roll()
    }

    pub fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        let i = (self.roll() * from.len() as f32) as usize;
        from[i.min(from.len() - 1)]
    }

    /// Dessine `f` dans un repère posé en `at` et tourné de `yaw` (radians) : une rotation de 90°
    /// amène l'avant (+Z) vers +X.
    pub fn at(&mut self, at: P3, yaw: f32, f: impl FnOnce(&mut Set)) {
        let before = self.frame;
        let (sin, cos) = yaw.sin_cos();
        self.frame = Frame {
            at: before.point(at),
            sin: before.sin * cos + before.cos * sin,
            cos: before.cos * cos - before.sin * sin,
        };
        f(self);
        self.frame = before;
    }

    /// Un volume bloquant, donné dans le repère courant.
    pub fn solid(&mut self, min: P3, max: P3) {
        let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for x in [min[0], max[0]] {
            for z in [min[2], max[2]] {
                for y in [min[1], max[1]] {
                    let p = self.frame.point([x, y, z]);
                    for i in 0..3 {
                        lo[i] = lo[i].min(p[i]);
                        hi[i] = hi[i].max(p[i]);
                    }
                }
            }
        }
        self.solids.push(Solid { min: lo, max: hi });
    }

    fn quad(&mut self, skin: Skin, p: [P3; 4], uv: [[f32; 2]; 4], n: P3, color: [f32; 4]) {
        let p = p.map(|q| self.frame.point(q));
        let n = self.frame.turn(n);
        self.parts[skin as usize].push_quad(p, uv, n, color);
    }

    /// Une seule face, de normale `n`.
    pub fn face(&mut self, skin: Skin, p: [P3; 4], n: P3, color: Rgb) {
        self.quad(skin, p, [[0.0, 0.0]; 4], n, linear(color));
    }

    /// Un pavé, de coins `min` et `max`. La face du dessous est omise quand il touche le sol.
    pub fn slab(&mut self, skin: Skin, min: P3, max: P3, color: Rgb) {
        self.panel(skin, min, max, color);
        let ([x0, y0, z0], [x1, y1, _]) = (min, max);
        self.face(
            skin,
            [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]],
            [0.0, 0.0, -1.0],
            color,
        );
    }

    /// Un pavé plaqué contre un mur : pas de face arrière (−Z).
    pub fn panel(&mut self, skin: Skin, min: P3, max: P3, color: Rgb) {
        let c = linear(color);
        let ([x0, y0, z0], [x1, y1, z1]) = (min, max);
        let uv = [[0.0, 0.0]; 4];
        let mut face = |p: [P3; 4], n: P3| self.quad(skin, p, uv, n, c);
        face(
            [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
            [0.0, 0.0, 1.0],
        );
        face(
            [[x1, y0, z0], [x1, y0, z1], [x1, y1, z1], [x1, y1, z0]],
            [1.0, 0.0, 0.0],
        );
        face(
            [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
            [-1.0, 0.0, 0.0],
        );
        face(
            [[x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]],
            [0.0, 1.0, 0.0],
        );
        if y0 > 0.01 {
            face(
                [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
                [0.0, -1.0, 0.0],
            );
        }
    }

    /// Un pavé centré en `c` (centre de la base), de taille `[largeur, hauteur, profondeur]`.
    pub fn cube(&mut self, skin: Skin, c: P3, size: P3, color: Rgb) {
        self.slab(
            skin,
            [c[0] - size[0] / 2.0, c[1], c[2] - size[2] / 2.0],
            [c[0] + size[0] / 2.0, c[1] + size[1], c[2] + size[2] / 2.0],
            color,
        );
    }

    /// Un pavé bloquant, posé sur sa base.
    pub fn block(&mut self, skin: Skin, c: P3, size: P3, color: Rgb) {
        self.cube(skin, c, size, color);
        self.solid(
            [c[0] - size[0] / 2.0, c[1], c[2] - size[2] / 2.0],
            [c[0] + size[0] / 2.0, c[1] + size[1], c[2] + size[2] / 2.0],
        );
    }

    /// Objet tourné autour d'un axe vertical : `profile` liste (rayon, hauteur) de bas en haut.
    /// `sides` côtés. Sert aux bouteilles, pots, tabourets, lampes, colonnes, fruits…
    pub fn lathe(&mut self, skin: Skin, c: P3, profile: &[(f32, f32)], sides: usize, color: Rgb) {
        let col = linear(color);
        let ring = |k: usize| {
            let a = TAU * k as f32 / sides as f32;
            (a.cos(), a.sin())
        };
        for w in profile.windows(2) {
            let ((r0, y0), (r1, y1)) = (w[0], w[1]);
            let (dr, dy) = (r1 - r0, y1 - y0);
            let len = dr.hypot(dy);
            if len < 1e-5 {
                continue;
            }
            for k in 0..sides {
                let ((ca, sa), (cb, sb)) = (ring(k), ring(k + 1));
                let p = |r: f32, y: f32, cs: f32, sn: f32| [c[0] + r * cs, c[1] + y, c[2] + r * sn];
                let quad = [
                    p(r0, y0, ca, sa),
                    p(r0, y0, cb, sb),
                    p(r1, y1, cb, sb),
                    p(r1, y1, ca, sa),
                ];
                self.smooth(
                    skin,
                    quad,
                    col,
                    |cs, sn| [cs * dy / len, -dr / len, sn * dy / len],
                    [(ca, sa), (cb, sb), (cb, sb), (ca, sa)],
                );
            }
        }
    }

    /// Quad aux normales différentes par sommet (surfaces rondes).
    fn smooth(
        &mut self,
        skin: Skin,
        p: [P3; 4],
        color: [f32; 4],
        normal: impl Fn(f32, f32) -> P3,
        around: [(f32, f32); 4],
    ) {
        let mid = |i: usize, j: usize| (around[i].0 + around[j].0, around[i].1 + around[j].1);
        let m = mid(0, 1);
        let face = normal(m.0 / 2.0, m.1 / 2.0);
        self.quad(skin, p, [[0.0, 0.0]; 4], face, color);
        let frame = self.frame;
        let normals = &mut self.parts[skin as usize].normals;
        let base = normals.len() - 4;
        for (i, (cs, sn)) in around.into_iter().enumerate() {
            normals[base + i] = frame.turn(normal(cs, sn));
        }
    }

    /// Cylindre vertical plein : flanc et dessus.
    pub fn tube(&mut self, skin: Skin, c: P3, r: f32, h: f32, color: Rgb) {
        let sides = if r > 0.12 { 16 } else { 8 };
        self.lathe(skin, c, &[(r, 0.0), (r, h), (0.0, h)], sides, color);
    }

    /// Boule (fruits, têtes de mannequin, globes).
    pub fn ball(&mut self, skin: Skin, c: P3, r: f32, color: Rgb) {
        let n = if r > 0.1 { 8 } else { 4 };
        let profile: Vec<(f32, f32)> = (0..=n)
            .map(|k| {
                let a = -FRAC_PI_2 + std::f32::consts::PI * k as f32 / n as f32;
                (r * a.cos(), r * a.sin())
            })
            .collect();
        self.lathe(skin, c, &profile, if r > 0.1 { 14 } else { 7 }, color);
    }

    /// Barre ronde entre deux points quelconques (pieds, tringles, cordes).
    pub fn bar(&mut self, skin: Skin, a: P3, b: P3, r: f32, color: Rgb) {
        let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-5);
        let axis = d.map(|v| v / len);
        let cross = |u: P3, v: P3| {
            [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ]
        };
        let helper = if axis[1].abs() > 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let side = cross(axis, helper);
        let l = (side[0].powi(2) + side[1].powi(2) + side[2].powi(2)).sqrt();
        let side = side.map(|v| v / l);
        let up = cross(side, axis);
        let col = linear(color);
        const SIDES: usize = 6;
        let dir = |k: usize| {
            let a = TAU * k as f32 / SIDES as f32;
            [0, 1, 2].map(|i| side[i] * a.cos() + up[i] * a.sin())
        };
        let on = |p: P3, n: P3| [0, 1, 2].map(|i| p[i] + n[i] * r);
        for k in 0..SIDES {
            let (n0, n1) = (dir(k), dir(k + 1));
            let half = (TAU / SIDES as f32 / 2.0).cos();
            let mid = [0, 1, 2].map(|i| (n0[i] + n1[i]) / 2.0 / half);
            self.quad(
                skin,
                [on(a, n0), on(a, n1), on(b, n1), on(b, n0)],
                [[0.0, 0.0]; 4],
                mid,
                col,
            );
        }
    }

    /// Image n° `cell` de l'atlas imprimé, sur un panneau vertical tourné vers l'avant, de centre
    /// `c` et de taille `(largeur, hauteur)`. `skin` : `Print` ou `Screen`.
    pub fn picture(&mut self, skin: Skin, c: P3, size: (f32, f32), cell: usize) {
        let [u0, v0, u1, v1] = super::print::cell_uv(cell);
        let (w, h) = (size.0 / 2.0, size.1 / 2.0);
        self.quad(
            skin,
            [
                [c[0] - w, c[1] - h, c[2]],
                [c[0] + w, c[1] - h, c[2]],
                [c[0] + w, c[1] + h, c[2]],
                [c[0] - w, c[1] + h, c[2]],
            ],
            [[u0, v1], [u1, v1], [u1, v0], [u0, v0]],
            [0.0, 0.0, 1.0],
            [1.0; 4],
        );
    }

    #[cfg(test)]
    pub fn triangles(&self) -> usize {
        self.parts.iter().map(|p| p.indices.len() / 3).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_stack_and_come_back() {
        let mut s = Set::new(1);
        s.at([10.0, 0.0, 0.0], FRAC_PI_2, |s| {
            // L'avant du repère tourné regarde vers +X.
            s.solid([-1.0, 0.0, 0.0], [1.0, 1.0, 0.5]);
            s.at([0.0, 0.0, 1.0], 0.0, |s| {
                s.solid([-0.1, 0.0, -0.1], [0.1, 1.0, 0.1])
            });
        });
        s.solid([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        let near = |a: P3, b: P3| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4);
        assert!(
            near(s.solids[0].min, [10.0, 0.0, -1.0]),
            "{:?}",
            s.solids[0]
        );
        assert!(near(s.solids[0].max, [10.5, 1.0, 1.0]));
        assert!(near(s.solids[1].min, [10.9, 0.0, -0.1]));
        assert_eq!(s.solids[2].min, [0.0; 3]);
    }

    #[test]
    fn every_shape_has_unit_normals_facing_out() {
        let mut s = Set::new(1);
        let c = [0.5; 3];
        s.cube(Skin::Matte, [0.0, 1.0, 0.0], [1.0, 1.0, 1.0], c);
        s.ball(Skin::Matte, [0.0, 1.5, 0.0], 0.5, c);
        s.bar(Skin::Matte, [0.0, 1.0, 0.0], [0.0, 2.0, 0.0], 0.2, c);
        let m = &s.parts[Skin::Matte as usize];
        assert_eq!(m.colors.len(), m.positions.len());
        assert_eq!(m.uvs.len(), m.positions.len());
        for (p, n) in m.positions.iter().zip(&m.normals) {
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            assert!((len - 1.0).abs() < 0.05, "{n:?}");
            let out = p[0] * n[0] + (p[1] - 1.5) * n[1] + p[2] * n[2];
            assert!(out > -0.01, "normale rentrante en {p:?} : {n:?}");
        }
    }

    #[test]
    fn rolls_are_repeatable_and_in_range() {
        let run = || {
            let mut s = Set::new(42);
            (0..100).map(|_| s.roll()).collect::<Vec<_>>()
        };
        assert_eq!(run(), run());
        assert!(run().iter().all(|r| (0.0..1.0).contains(r)));
    }
}
