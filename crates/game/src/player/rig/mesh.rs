//! Maillage d'un personnage : corps, vêtements, cheveux et accessoires, en un seul mesh skinné
//! (chaque sommet suit une à quatre articulations). Les couleurs sont portées par les sommets,
//! si bien que tous les personnages partagent un seul matériau et coûtent un draw call chacun.
//!
//! Tout est décrit au repos, bras le long du corps, dans le repère du modèle (+Z devant).
//! Les mesures sont données pour un adulte de 1,80 m, puis mises à l'échelle.

use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::math::{Quat, Vec3};

use super::look::{BottomStyle, HairStyle, Headwear, Look, Rgb, Shoes, TopStyle};
use super::skeleton::{JOINTS, Skeleton, j};
use crate::map::FLAG;

/// Poids d'un sommet : jusqu'à quatre articulations.
type Weights = [(usize, f32); 4];

fn w1(a: usize) -> Weights {
    [(a, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]
}

/// `t` = part de `b`.
fn w2(a: usize, b: usize, t: f32) -> Weights {
    let t = t.clamp(0.0, 1.0);
    [(a, 1.0 - t), (b, t), (0, 0.0), (0, 0.0)]
}

fn w3(a: (usize, f32), b: (usize, f32), c: (usize, f32)) -> Weights {
    [a, b, c, (0, 0.0)]
}

/// Géométrie prête à devenir un `Mesh`.
#[derive(Debug, Default, Clone)]
pub struct BodyGeometry {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Couleurs linéaires (Bevy les multiplie à la couleur du matériau).
    pub colors: Vec<[f32; 4]>,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    /// Teinte de peau du personnage : ses sommets de peau sont marqués dans l'alpha.
    pub skin: Rgb,
}

/// Un point de grille : position et poids.
type Point = (Vec3, Weights);

fn shade(c: Rgb, k: f32) -> Rgb {
    c.map(|v| (v * k).clamp(0.0, 1.0))
}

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

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `c` est-elle la peau `skin`, un peu plus claire ou plus sombre ? (Mêmes proportions de rouge,
/// vert et bleu.) Les lèvres, les cheveux et les vêtements répondent non.
fn is_skin(c: Rgb, skin: Rgb) -> bool {
    let k = c[0] / skin[0].max(1e-3);
    (0.8..=1.05).contains(&k) && (0..3).all(|i| (c[i] - skin[i] * k).abs() < 0.004)
}

impl BodyGeometry {
    fn push(&mut self, p: Vec3, n: Vec3, c: Rgb, w: &Weights) -> u32 {
        self.positions.push(p.to_array());
        self.normals.push(n.normalize_or(Vec3::Y).to_array());
        let mut colour = linear(c);
        if is_skin(c, self.skin) {
            // Lu par `fine.wesl` (Cinéma) ; le matériau standard, opaque, ignore l'alpha.
            colour[3] = FLAG;
        }
        self.colors.push(colour);
        let total: f32 = w.iter().map(|(_, v)| v).sum();
        self.joints.push(w.map(|(k, _)| k as u16));
        self.weights.push(w.map(|(_, v)| v / total.max(1e-6)));
        (self.positions.len() - 1) as u32
    }

    /// Nappe de quads sur une grille de points (`rows[ligne][colonne]`), normales lissées.
    /// `closed` : la dernière colonne rejoint la première. `color` : couleur de chaque quad,
    /// `None` pour un trou. Les triangles sont tournés vers l'extérieur de la nappe (loin du
    /// centre de chaque ligne), ou du côté de `outward` pour une nappe ouverte.
    fn sheet(
        &mut self,
        rows: &[Vec<Point>],
        closed: bool,
        outward: Option<Vec3>,
        color: impl Fn(usize, usize) -> Option<Rgb>,
    ) {
        let (Some(first), true) = (rows.first(), rows.len() > 1) else {
            return;
        };
        let cols = first.len();
        let spans = if closed { cols } else { cols - 1 };
        let at = |r: usize, c: usize| rows[r][c % cols].0;
        let mut normals = vec![Vec3::ZERO; rows.len() * cols];
        let mut facing = 0.0;
        for r in 0..rows.len() - 1 {
            let middle =
                (0..cols).map(|c| at(r, c) + at(r + 1, c)).sum::<Vec3>() / (2.0 * cols as f32);
            for c in 0..spans {
                let [a, b, d, e] = [at(r, c), at(r, c + 1), at(r + 1, c + 1), at(r + 1, c)];
                let n = (d - a).cross(e - b);
                for (rr, cc) in [(r, c), (r, c + 1), (r + 1, c + 1), (r + 1, c)] {
                    normals[rr * cols + cc % cols] += n;
                }
                facing += match outward {
                    Some(o) => n.dot(o),
                    None => n.dot((a + b + d + e) / 4.0 - middle),
                };
            }
        }
        let sign = if facing < 0.0 { -1.0 } else { 1.0 };
        // Ligne réduite à un point (pôle) : une seule normale, sinon elle dépend de la colonne.
        for r in 0..rows.len() {
            if (1..cols).all(|c| at(r, c).distance_squared(at(r, 0)) < 1e-10) {
                let sum: Vec3 = normals[r * cols..(r + 1) * cols].iter().sum();
                normals[r * cols..(r + 1) * cols].fill(sum);
            }
        }
        let mut seen: HashMap<(usize, usize, [u32; 3]), u32> = HashMap::new();
        for r in 0..rows.len() - 1 {
            for c in 0..spans {
                let Some(rgb) = color(r, c) else { continue };
                let key = rgb.map(f32::to_bits);
                let ids = [(r, c), (r, c + 1), (r + 1, c + 1), (r + 1, c)].map(|(rr, cc)| {
                    let cc = cc % cols;
                    *seen.entry((rr, cc, key)).or_insert_with(|| {
                        let (p, w) = &rows[rr][cc];
                        self.push(*p, normals[rr * cols + cc] * sign, rgb, w)
                    })
                });
                let mut tri = [[ids[0], ids[1], ids[2]], [ids[0], ids[2], ids[3]]];
                if sign < 0.0 {
                    for t in &mut tri {
                        t.swap(1, 2);
                    }
                }
                for t in tri {
                    let p = t.map(|i| Vec3::from(self.positions[i as usize]));
                    if (p[1] - p[0]).cross(p[2] - p[0]).length() > 1e-9 {
                        self.indices.extend(t);
                    }
                }
            }
        }
    }

    /// Ellipsoïde.
    fn ball(&mut self, center: Vec3, radii: Vec3, rot: Quat, w: Weights, c: Rgb, detail: usize) {
        let rows: Vec<Vec<Point>> = (0..=detail)
            .map(|r| {
                let lat = PI * r as f32 / detail as f32;
                (0..detail * 2)
                    .map(|k| {
                        let lon = TAU * k as f32 / (detail * 2) as f32;
                        let unit =
                            Vec3::new(lat.sin() * lon.cos(), lat.cos(), lat.sin() * lon.sin());
                        (center + rot * (unit * radii), w)
                    })
                    .collect()
            })
            .collect();
        self.sheet(&rows, true, None, |_, _| Some(c));
    }

    /// Boîte aux faces planes, de demi-dimensions `half`.
    fn boxy(&mut self, center: Vec3, half: Vec3, rot: Quat, w: Weights, c: Rgb) {
        for axis in 0..3 {
            for sign in [-1.0_f32, 1.0] {
                let mut n = Vec3::ZERO;
                n[axis] = sign;
                let u = Vec3::from_array(std::array::from_fn(|i| f32::from(i == (axis + 1) % 3)));
                let v = n.cross(u);
                let ids = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(a, b)| {
                    let p = (n + u * a + v * b) * half;
                    self.push(center + rot * p, rot * n, c, &w)
                });
                self.indices
                    .extend([ids[0], ids[1], ids[2], ids[0], ids[2], ids[3]]);
            }
        }
    }
}

/// Section horizontale d'un volume vertical : demi-largeur, profondeurs avant et arrière.
#[derive(Debug, Clone, Copy)]
struct Section {
    center: Vec3,
    half: f32,
    front: f32,
    back: f32,
    /// Exposant de la superellipse : 2 = ellipse, 3 = carré aux coins ronds.
    square: f32,
    weights: Weights,
}

impl Section {
    fn grown(self, by: f32) -> Self {
        Self {
            half: self.half + by,
            front: self.front + by,
            back: self.back + by,
            ..self
        }
    }

    fn point(&self, angle: f32) -> Vec3 {
        let (s, c) = angle.sin_cos();
        let power = |v: f32| v.signum() * v.abs().powf(2.0 / self.square);
        let depth = if s >= 0.0 { self.front } else { self.back };
        self.center + Vec3::new(self.half * power(c), 0.0, depth * power(s))
    }

    /// Anneau de `n` points ; le premier est à gauche du personnage, le quart de tour devant.
    fn ring(&self, n: usize) -> Vec<Point> {
        (0..n)
            .map(|k| (self.point(TAU * k as f32 / n as f32), self.weights))
            .collect()
    }

    /// Anneau de `n` points dont les colonnes suivent l'ouverture d'une veste : le bord du tissu
    /// (`open`) et celui du revers (`lapel`), en radians depuis le devant, tombent sur un sommet.
    fn open_ring(&self, n: usize, open: f32, lapel: f32) -> Vec<Point> {
        let half = n / 2;
        (0..n)
            .map(|k| {
                let step = k as i32 - (n / 4) as i32;
                let step = if step > half as i32 {
                    step - n as i32
                } else {
                    step
                };
                let m = step.unsigned_abs() as usize;
                let off = match m {
                    0 => 0.0,
                    1 => open * 0.5,
                    2 => open,
                    3 => lapel,
                    _ => lerp(lapel, PI, (m - 3) as f32 / (half - 3) as f32),
                };
                let side = if step < 0 { -1.0 } else { 1.0 };
                (self.point(FRAC_PI_2 + side * off), self.weights)
            })
            .collect()
    }

    /// Le même anneau réduit à son centre (bout fermé).
    fn pole(&self, n: usize) -> Vec<Point> {
        vec![(self.center, self.weights); n]
    }
}

fn blend_weights(a: &Weights, b: &Weights, t: f32) -> Weights {
    let mut sum = [0.0_f32; JOINTS];
    for (k, v) in a {
        sum[*k] += v * (1.0 - t);
    }
    for (k, v) in b {
        sum[*k] += v * t;
    }
    let mut best: Vec<(usize, f32)> = sum
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, v)| *v > 1e-4)
        .collect();
    best.sort_by(|x, y| y.1.total_cmp(&x.1));
    let mut out = w1(0);
    out[0].1 = 0.0;
    for (slot, value) in out.iter_mut().zip(best) {
        *slot = value;
    }
    out
}

/// Section à la hauteur `y`, interpolée dans une table triée de bas en haut.
fn section_at(table: &[Section], y: f32) -> Section {
    let last = table.len() - 1;
    if y <= table[0].center.y {
        return table[0];
    }
    if y >= table[last].center.y {
        return table[last];
    }
    let i = table.partition_point(|s| s.center.y <= y).clamp(1, last);
    let (a, b) = (&table[i - 1], &table[i]);
    let t = (y - a.center.y) / (b.center.y - a.center.y).max(1e-6);
    // Interpolation d'Hermite des dimensions : pas de cassure visible entre deux mesures.
    let slope = |f: &dyn Fn(&Section) -> f32, k: usize| -> f32 {
        let (p, n) = (k.saturating_sub(1), (k + 1).min(last));
        (f(&table[n]) - f(&table[p])) / (table[n].center.y - table[p].center.y).max(1e-6)
    };
    let h = b.center.y - a.center.y;
    let curve = |f: &dyn Fn(&Section) -> f32| -> f32 {
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * f(a)
            + (t3 - 2.0 * t2 + t) * h * slope(f, i - 1)
            + (3.0 * t2 - 2.0 * t3) * f(b)
            + (t3 - t2) * h * slope(f, i)
    };
    Section {
        center: Vec3::new(curve(&|s| s.center.x), y, curve(&|s| s.center.z)),
        half: curve(&|s| s.half),
        front: curve(&|s| s.front),
        back: curve(&|s| s.back),
        square: lerp(a.square, b.square, t),
        weights: blend_weights(&a.weights, &b.weights, t),
    }
}

/// Colonnes autour du buste, des membres.
const TORSO_COLS: usize = 24;
const LIMB_COLS: usize = 12;

/// Écart angulaire (rad) entre le milieu du quad `col` et le devant du corps.
fn from_front(col: usize, cols: usize) -> f32 {
    let a = TAU * (col as f32 + 0.5) / cols as f32;
    ((a - FRAC_PI_2 + PI).rem_euclid(TAU) - PI).abs()
}

struct Sculptor<'a> {
    look: &'a Look,
    /// Échelle (taille / 1,80 m).
    k: f32,
    torso: Vec<Section>,
    out: BodyGeometry,
    rest: [Vec3; JOINTS],
}

/// Bâtit le personnage décrit par `look` sur le squelette `sk`.
pub fn sculpt(look: &Look, sk: &Skeleton) -> BodyGeometry {
    let k = sk.build.stature / 1.8;
    let mut s = Sculptor {
        look,
        k,
        torso: torso_table(look, k),
        out: BodyGeometry {
            skin: look.skin,
            ..Default::default()
        },
        rest: sk.model_rest(),
    };
    s.hips();
    s.top();
    s.neck();
    for side in [1.0, -1.0] {
        s.arm(side);
        s.hand(side);
        s.leg(side);
        s.shoe(side);
    }
    s.head();
    s.hair();
    s.headwear();
    s.accessories();
    s.out
}

fn torso_table(look: &Look, k: f32) -> Vec<Section> {
    let f = look.build.female;
    let g = look.build.girth;
    // Embonpoint : surtout au ventre.
    let belly = (g - 1.0).max(0.0);
    let pick = |male: f32, female: f32| if f { female } else { male };
    // hauteur, demi-largeur, avant, arrière, décalage en Z, carrure, poids
    let rows: [(f32, f32, f32, f32, f32, f32, Weights); 12] = [
        (0.830, 0.085, 0.060, 0.070, 0.000, 2.2, w1(j::PELVIS)),
        (
            0.870,
            pick(0.160, 0.166),
            0.092,
            0.108,
            0.000,
            2.4,
            w1(j::PELVIS),
        ),
        (
            0.930,
            pick(0.174, 0.184),
            0.104,
            pick(0.122, 0.130),
            0.000,
            2.4,
            w1(j::PELVIS),
        ),
        (
            0.995,
            pick(0.163, 0.160),
            0.104,
            pick(0.106, 0.108),
            0.000,
            2.4,
            w1(j::PELVIS),
        ),
        (
            1.070,
            pick(0.150, 0.130),
            0.102,
            pick(0.092, 0.086),
            0.000,
            2.3,
            w2(j::PELVIS, j::SPINE, 0.55),
        ),
        (
            1.150,
            pick(0.154, 0.130),
            pick(0.106, 0.098),
            0.094,
            0.000,
            2.3,
            w2(j::SPINE, j::CHEST, 0.15),
        ),
        (
            1.240,
            pick(0.166, 0.142),
            pick(0.114, 0.118),
            0.100,
            0.000,
            2.3,
            w2(j::SPINE, j::CHEST, 0.65),
        ),
        (
            1.320,
            pick(0.174, 0.150),
            pick(0.122, 0.138),
            0.108,
            0.000,
            2.4,
            w1(j::CHEST),
        ),
        (
            1.400,
            pick(0.176, 0.152),
            pick(0.108, 0.104),
            0.110,
            -0.004,
            2.5,
            w1(j::CHEST),
        ),
        (
            1.450,
            pick(0.164, 0.144),
            0.082,
            0.092,
            -0.010,
            2.4,
            w1(j::CHEST),
        ),
        (
            1.482,
            pick(0.132, 0.114),
            0.062,
            0.072,
            -0.012,
            2.1,
            w2(j::CHEST, j::NECK, 0.15),
        ),
        (
            1.520,
            pick(0.060, 0.050),
            0.052,
            0.056,
            -0.010,
            2.0,
            w1(j::NECK),
        ),
    ];
    rows.iter()
        .map(|&(y, half, front, back, z, square, weights)| {
            let round = 1.0 - ((y - 1.08) / 0.28).abs().min(1.0);
            Section {
                center: Vec3::new(0.0, y, z) * k,
                half: half * k * (1.0 + (g - 1.0) * 0.6),
                front: (front * (1.0 + (g - 1.0) * 0.5) + belly * 0.20 * round) * k,
                back: back * k * (1.0 + (g - 1.0) * 0.5),
                square,
                weights,
            }
        })
        .collect()
}

impl Sculptor<'_> {
    fn at(&self, y: f32) -> Section {
        section_at(&self.torso, y * self.k)
    }

    /// Bas du vêtement du haut (m, pour 1,80 m).
    fn hem(&self) -> f32 {
        match self.look.top {
            TopStyle::Jacket => 0.885,
            TopStyle::Coat | TopStyle::Dress => 0.96,
            TopStyle::Uniform => 0.985,
            _ => 0.905,
        }
    }

    /// Épaisseur du tissu du haut (m).
    fn cloth(&self) -> f32 {
        match self.look.top {
            TopStyle::TShirt | TopStyle::Uniform | TopStyle::Dress => 0.006,
            TopStyle::Shirt => 0.008,
            TopStyle::Hoodie => 0.018,
            TopStyle::Jacket => 0.020,
            TopStyle::Coat => 0.024,
        }
    }

    /// Bassin, sous le haut : la couleur du bas.
    fn hips(&mut self) {
        let c = self.look.bottom_color;
        let mut rows = vec![self.at(0.83).pole(TORSO_COLS)];
        for y in [0.835, 0.87, 0.90, 0.93, 0.965, 1.0, 1.04] {
            rows.push(self.at(y).grown(0.004 * self.k).ring(TORSO_COLS));
        }
        self.out.sheet(&rows, true, None, |_, _| Some(c));
    }

    fn top(&mut self) {
        let k = self.k;
        let look = *self.look;
        let hem = self.hem();
        let cloth = self.cloth();
        let ys: Vec<f32> = std::iter::once(hem + 0.01)
            .chain([
                hem,
                hem + 0.03,
                1.03,
                1.08,
                1.13,
                1.18,
                1.23,
                1.28,
                1.33,
                1.38,
                1.42,
                1.455,
                1.48,
                1.503,
            ])
            .collect();
        let open = matches!(look.top, TopStyle::Jacket | TopStyle::Coat);
        let rows: Vec<Vec<Point>> = ys
            .iter()
            .enumerate()
            .map(|(i, &y)| {
                // Première ligne : l'ourlet, replié vers le corps. Taille un peu ample.
                let loose = if look.build.female && look.top != TopStyle::Coat {
                    0.5
                } else {
                    1.0
                };
                let drape = 0.010 * loose * (1.0 - smooth(0.98, 1.25, y))
                    + 0.007 * smooth(0.98, 1.05, y) * loose * (1.0 - smooth(1.10, 1.3, y));
                let by = if i == 0 { -0.002 } else { cloth + drape };
                let by = if y > 1.48 { by.min(0.010) } else { by };
                let section = self.at(y).grown(by * k);
                if open {
                    // Encolure en V, du bas de la veste au cou.
                    let v = 0.09 + 0.36 * smooth(1.12, 1.47, y);
                    let lapel = v + 0.10 + 0.20 * (PI * smooth(1.06, 1.52, y)).sin().max(0.0);
                    section.open_ring(TORSO_COLS, v, lapel)
                } else {
                    section.ring(TORSO_COLS)
                }
            })
            .collect();
        let main = look.top_color;
        let seam = shade(main, 0.72);
        self.out.sheet(&rows, true, None, |r, c| {
            let off = from_front(c, TORSO_COLS);
            let y = (ys[r] + ys[r + 1]) * 0.5;
            Some(if open && off < 0.45 {
                look.accent
            } else if open && off < 0.70 && y > 1.06 {
                shade(main, 0.80) // revers
            } else if matches!(look.top, TopStyle::Shirt | TopStyle::Uniform) && off < 0.14 {
                shade(main, 0.90) // patte de boutonnage
            } else if look.top == TopStyle::Hoodie && off < 0.70 && (0.95..1.09).contains(&y) {
                shade(main, 0.86) // poche ventrale
            } else if r <= 1 && look.top != TopStyle::Dress {
                seam
            } else {
                main
            })
        });
        match look.top {
            TopStyle::Hoodie => {
                self.out.ball(
                    Vec3::new(0.0, 1.475, -0.088) * k,
                    Vec3::new(0.105, 0.062, 0.052) * k,
                    Quat::from_rotation_x(0.35),
                    w1(j::CHEST),
                    shade(main, 0.94),
                    8,
                );
                self.collar(0.024, 0.030, shade(main, 0.9));
            }
            TopStyle::Shirt => self.collar(0.012, 0.030, shade(main, 1.08)),
            TopStyle::Uniform => self.collar(0.012, 0.030, main),
            TopStyle::Jacket | TopStyle::Coat => {
                self.collar(0.022, 0.034, shade(main, 0.86));
            }
            TopStyle::TShirt | TopStyle::Dress => self.collar(0.007, 0.004, shade(main, 0.85)),
        }
        // Pans du manteau, jupe de la robe et jupe.
        if look.top == TopStyle::Coat {
            self.flare(0.97, 0.60, cloth + 0.012, 0.030, main, true);
        }
        if look.bottom == BottomStyle::Skirt {
            let c = if look.top == TopStyle::Dress {
                main
            } else {
                look.bottom_color
            };
            self.flare(1.01, 0.56, 0.010, 0.050, c, false);
        }
    }

    /// Col : anneau autour du cou, ouvert devant.
    fn collar(&mut self, gap: f32, height: f32, c: Rgb) {
        let k = self.k;
        let mut rows = Vec::new();
        for (y, by) in [
            (1.488, gap * 0.9 + 0.004),
            (1.500, gap + 0.004),
            (1.500 + height, gap * 0.85),
            (1.496, gap * 0.4),
        ] {
            let mut section = self.at(1.512);
            section.center.y = y * k;
            section.half = section.half.min(0.062 * k);
            section.weights = w2(j::CHEST, j::NECK, 0.55);
            rows.push(section.grown(by * k).ring(TORSO_COLS));
        }
        let open = height > 0.01;
        self.out.sheet(&rows, true, None, |_, col| {
            (!open || from_front(col, TORSO_COLS) > 0.28).then_some(c)
        });
    }

    /// Vêtement évasé sous la taille (jupe, pans de manteau), entraîné par les cuisses.
    fn flare(&mut self, top: f32, hem: f32, by: f32, out: f32, c: Rgb, open: bool) {
        let k = self.k;
        const ROWS: usize = 7;
        let mut rows = Vec::new();
        for r in 0..=ROWS + 1 {
            // La dernière ligne remonte à l'intérieur : épaisseur de l'ourlet.
            let inner = r > ROWS;
            let t = if inner { 0.94 } else { r as f32 / ROWS as f32 };
            let y = lerp(top, hem, t);
            let mut section = self.at(y.max(0.93));
            section.center.y = y * k;
            let swell = by + out * t - if inner { 0.008 } else { 0.0 };
            let pull = 0.62 * smooth(0.15, 1.0, t);
            let section = section.grown(swell * k);
            let ring = (0..TORSO_COLS)
                .map(|n| {
                    let p = section.point(TAU * n as f32 / TORSO_COLS as f32);
                    let left = (0.5 + 0.5 * p.x / section.half.max(0.01)).clamp(0.0, 1.0);
                    let left = smooth(0.15, 0.85, left);
                    (
                        p,
                        w3(
                            (j::PELVIS, 1.0 - pull),
                            (j::THIGH_L, pull * left),
                            (j::THIGH_R, pull * (1.0 - left)),
                        ),
                    )
                })
                .collect();
            rows.push(ring);
        }
        self.out.sheet(&rows, true, None, |r, col| {
            (!open || from_front(col, TORSO_COLS) > 0.14)
                .then(|| if r + 2 >= ROWS { shade(c, 0.88) } else { c })
        });
    }

    fn neck(&mut self) {
        let k = self.k;
        let f = if self.look.build.female { 0.84 } else { 1.0 };
        let skin = shade(self.look.skin, 0.95);
        let rows: Vec<Vec<Point>> = [
            (1.455, 0.064, 0.050, 0.060, -0.010, w1(j::CHEST)),
            (
                1.500,
                0.058,
                0.052,
                0.056,
                -0.008,
                w2(j::CHEST, j::NECK, 0.7),
            ),
            (1.540, 0.055, 0.052, 0.056, -0.004, w1(j::NECK)),
            (1.580, 0.055, 0.054, 0.058, 0.000, w2(j::NECK, j::HEAD, 0.5)),
            (1.630, 0.054, 0.050, 0.060, 0.000, w1(j::HEAD)),
        ]
        .iter()
        .map(|&(y, half, front, back, z, weights)| {
            Section {
                center: Vec3::new(0.0, y, z) * k,
                half: half * k * f,
                front: front * k * f,
                back: back * k * f,
                square: 2.0,
                weights,
            }
            .ring(LIMB_COLS)
        })
        .collect();
        self.out.sheet(&rows, true, None, |_, _| Some(skin));
    }

    fn limb_scale(&self) -> f32 {
        let g = 1.0 + (self.look.build.girth - 1.0) * 0.55;
        self.k * g * if self.look.build.female { 0.88 } else { 1.0 }
    }

    fn arm(&mut self, side: f32) {
        let k = self.k;
        let limb = self.limb_scale();
        let (upper, fore, hand) = if side > 0.0 {
            (j::UPPER_ARM_L, j::FOREARM_L, j::HAND_L)
        } else {
            (j::UPPER_ARM_R, j::FOREARM_R, j::HAND_R)
        };
        let shoulder = self.rest[upper];
        let sleeve = match self.look.top {
            TopStyle::TShirt | TopStyle::Dress => 0.15,
            _ => 0.545,
        };
        let cloth = self.cloth() * 0.75 * k;
        // distance sous l'épaule, demi-largeur (X), avant, arrière, poids
        let table: [(f32, f32, f32, f32, Weights); 16] = [
            (-0.004, 0.017, 0.024, 0.024, w2(upper, j::CHEST, 0.50)),
            (0.006, 0.032, 0.040, 0.040, w2(upper, j::CHEST, 0.40)),
            (0.028, 0.046, 0.053, 0.052, w2(upper, j::CHEST, 0.22)),
            (0.058, 0.051, 0.056, 0.054, w1(upper)),
            (0.090, 0.048, 0.054, 0.051, w1(upper)),
            (0.150, 0.044, 0.051, 0.048, w1(upper)),
            (0.215, 0.040, 0.045, 0.045, w1(upper)),
            (0.265, 0.038, 0.041, 0.042, w2(upper, fore, 0.15)),
            (0.300, 0.037, 0.040, 0.041, w2(upper, fore, 0.42)),
            (0.325, 0.038, 0.041, 0.040, w2(upper, fore, 0.65)),
            (0.360, 0.040, 0.043, 0.039, w1(fore)),
            (0.410, 0.037, 0.042, 0.037, w1(fore)),
            (0.470, 0.031, 0.036, 0.032, w1(fore)),
            (0.530, 0.024, 0.030, 0.027, w1(fore)),
            (0.560, 0.021, 0.028, 0.025, w2(fore, hand, 0.4)),
            (0.585, 0.018, 0.026, 0.024, w1(hand)),
        ];
        let section = |down: f32, grow: f32| -> Section {
            let i = table
                .partition_point(|r| r.0 <= down)
                .clamp(1, table.len() - 1);
            let (a, b) = (&table[i - 1], &table[i]);
            let t = ((down - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
            Section {
                center: shoulder - Vec3::Y * down * k,
                half: lerp(a.1, b.1, t) * limb + grow,
                front: lerp(a.2, b.2, t) * limb + grow,
                back: lerp(a.3, b.3, t) * limb + grow,
                square: 2.1,
                weights: blend_weights(&a.4, &b.4, t),
            }
        };
        let skin = self.look.skin;
        let main = self.look.top_color;
        // Bras nu sous la manche courte.
        if sleeve < 0.3 {
            let mut rows = Vec::new();
            for down in [
                sleeve - 0.03,
                0.18,
                0.215,
                0.265,
                0.30,
                0.325,
                0.36,
                0.41,
                0.47,
                0.53,
                0.56,
                0.585,
            ] {
                rows.push(section(down, 0.0).ring(LIMB_COLS));
            }
            self.out.sheet(&rows, true, None, |_, _| Some(skin));
        }
        // Manche, du dôme de l'épaule au poignet.
        let mut rows = vec![section(-0.007, 0.0).pole(LIMB_COLS)];
        let mut downs = vec![0.0];
        for down in [
            -0.004, 0.006, 0.028, 0.058, 0.090, 0.150, 0.215, 0.265, 0.300, 0.325, 0.360, 0.410,
            0.470, 0.520,
        ] {
            if down < sleeve - 0.005 {
                rows.push(section(down, cloth).ring(LIMB_COLS));
                downs.push(down);
            }
        }
        for (down, grow) in [
            (sleeve - 0.004, cloth * 1.25),
            (sleeve, cloth * 1.25),
            (sleeve - 0.008, cloth * 0.1),
        ] {
            rows.push(section(down, grow + 0.0015 * k).ring(LIMB_COLS));
            downs.push(down);
        }
        let cuffs = rows.len() - 4;
        let dark = shade(main, 0.80);
        let badge = self.look.top == TopStyle::Uniform;
        let accent = self.look.accent;
        self.out.sheet(&rows, true, None, |r, c| {
            let outside = TAU * (c as f32 + 0.5) / LIMB_COLS as f32;
            let facing_out = outside.cos() * side > 0.8;
            Some(if badge && facing_out && (0.08..0.12).contains(&downs[r]) {
                accent
            } else if r >= cuffs {
                dark
            } else {
                main
            })
        });
    }

    /// Main détendue, doigts repliés vers la paume.
    fn hand(&mut self, side: f32) {
        let k = self.k * if self.look.build.female { 0.90 } else { 1.0 };
        let hand = if side > 0.0 { j::HAND_L } else { j::HAND_R };
        let wrist = self.rest[hand];
        let gloves = matches!(self.look.headwear, Headwear::Helmet(_));
        let c = if gloves {
            [0.05, 0.05, 0.055]
        } else {
            shade(self.look.skin, 0.97)
        };
        // bas, vers la paume, épaisseur, demi-largeur de paume
        let rows: Vec<Vec<Point>> = [
            (-0.004, 0.000, 0.016, 0.024),
            (0.020, 0.000, 0.017, 0.030),
            (0.050, 0.002, 0.018, 0.039),
            (0.080, 0.003, 0.017, 0.042),
            (0.105, 0.007, 0.014, 0.041),
            (0.128, 0.018, 0.012, 0.038),
            (0.140, 0.034, 0.011, 0.034),
            (0.136, 0.048, 0.009, 0.030),
        ]
        .iter()
        .enumerate()
        .map(|(i, &(down, inward, thick, wide))| {
            // Les sections pivotent avec l'enroulement des doigts.
            let curl = [0.0, 0.0, 0.0, 0.05, 0.35, 0.9, 1.5, 1.9][i];
            let center = wrist + Vec3::new(-side * inward, -down, 0.002) * k;
            let across = Quat::from_rotation_z(-side * curl) * Vec3::X;
            (0..LIMB_COLS)
                .map(|n| {
                    let (s, co) = (TAU * n as f32 / LIMB_COLS as f32).sin_cos();
                    (
                        center + (across * co * thick + Vec3::Z * s * wide) * k,
                        w1(hand),
                    )
                })
                .collect()
        })
        .collect();
        let mut rows = rows;
        let tip = rows[rows.len() - 1].iter().map(|p| p.0).sum::<Vec3>() / LIMB_COLS as f32;
        rows.push(vec![(tip, w1(hand)); LIMB_COLS]);
        self.out.sheet(&rows, true, None, |r, n| {
            // Ombre entre les doigts : colonnes alternées sur les phalanges.
            Some(if r >= 4 && n % 2 == 1 {
                shade(c, 0.90)
            } else {
                c
            })
        });
        self.out.ball(
            wrist + Vec3::new(-side * 0.012, -0.062, 0.040) * k,
            Vec3::new(0.011, 0.034, 0.012) * k,
            Quat::from_rotation_x(-0.45) * Quat::from_rotation_z(-side * 0.35),
            w1(hand),
            c,
            5,
        );
    }

    fn leg(&mut self, side: f32) {
        let k = self.k;
        let limb = self.limb_scale() * if self.look.build.female { 1.08 } else { 1.0 };
        let (thigh, shin, foot) = if side > 0.0 {
            (j::THIGH_L, j::SHIN_L, j::FOOT_L)
        } else {
            (j::THIGH_R, j::SHIN_R, j::FOOT_R)
        };
        let hip = self.rest[thigh];
        // hauteur, demi-largeur, avant, arrière, poids
        let table: [(f32, f32, f32, f32, Weights); 13] = [
            (0.085, 0.031, 0.036, 0.040, w1(foot)),
            (0.115, 0.032, 0.035, 0.040, w2(shin, foot, 0.4)),
            (0.180, 0.036, 0.036, 0.044, w1(shin)),
            (0.260, 0.045, 0.042, 0.058, w1(shin)),
            (0.350, 0.053, 0.046, 0.068, w1(shin)),
            (0.420, 0.052, 0.050, 0.060, w2(shin, thigh, 0.05)),
            (0.470, 0.051, 0.055, 0.050, w2(shin, thigh, 0.28)),
            (0.500, 0.053, 0.058, 0.050, w2(shin, thigh, 0.5)),
            (0.535, 0.055, 0.058, 0.052, w2(shin, thigh, 0.75)),
            (0.600, 0.062, 0.062, 0.058, w1(thigh)),
            (0.720, 0.074, 0.074, 0.070, w1(thigh)),
            (0.840, 0.083, 0.084, 0.084, w2(thigh, j::PELVIS, 0.10)),
            (0.925, 0.082, 0.086, 0.096, w2(thigh, j::PELVIS, 0.45)),
        ];
        let table: Vec<Section> = table
            .iter()
            .map(|&(y, half, front, back, weights)| Section {
                center: Vec3::new(hip.x, y * k, hip.z),
                half: half * limb,
                front: front * limb,
                back: back * limb,
                square: 2.1,
                weights,
            })
            .collect();
        let bottom = match self.look.bottom {
            BottomStyle::Trousers => 0.085,
            BottomStyle::Shorts => 0.56,
            BottomStyle::Skirt => 0.90,
        };
        if bottom > 0.1 {
            let mut rows = Vec::new();
            for y in [
                0.09, 0.115, 0.18, 0.26, 0.31, 0.35, 0.42, 0.47, 0.50, 0.535, 0.60, 0.68, 0.76,
                0.84, 0.92,
            ] {
                if y < bottom + 0.06 {
                    rows.push(section_at(&table, y * k).ring(LIMB_COLS));
                }
            }
            // Collants sous la jupe, peau sinon.
            let c = if self.look.bottom == BottomStyle::Skirt && self.look.build.stature < 1.66 {
                [0.07, 0.07, 0.08]
            } else {
                self.look.skin
            };
            self.out.sheet(&rows, true, None, |_, _| Some(c));
        }
        if self.look.bottom != BottomStyle::Skirt {
            let c = self.look.bottom_color;
            let ys: Vec<f32> = [bottom + 0.012, bottom, bottom + 0.02]
                .into_iter()
                .chain(
                    [
                        0.18, 0.26, 0.35, 0.42, 0.47, 0.50, 0.535, 0.60, 0.68, 0.76, 0.84, 0.92,
                    ]
                    .into_iter()
                    .filter(|y| *y > bottom + 0.03),
                )
                .collect();
            let rows: Vec<Vec<Point>> = ys
                .iter()
                .enumerate()
                .map(|(i, &y)| {
                    let mut s = section_at(&table, y * k);
                    // Le tissu tombe droit sous le genou au lieu de mouler le mollet.
                    if y < 0.52 {
                        let straight = lerp(0.056, 0.060, y / 0.5) * limb;
                        s.half = s.half.max(straight);
                        s.front = s.front.max(straight);
                        s.back = s.back.max(straight * 1.05);
                    }
                    let mut p = s
                        .grown(if i == 0 { -0.004 } else { 0.009 } * k)
                        .ring(LIMB_COLS);
                    // Plis aux genoux et sur la chaussure.
                    let crease = 0.004 * k * ((y * 61.0).sin() * (1.0 - smooth(0.12, 0.30, y)));
                    for (q, _) in &mut p {
                        q.z += crease;
                    }
                    p
                })
                .collect();
            self.out.sheet(&rows, true, None, |r, col| {
                let outer = (TAU * (col as f32 + 0.5) / LIMB_COLS as f32).cos() * side > 0.93;
                Some(if r < 2 {
                    shade(c, 0.82)
                } else if outer {
                    shade(c, 0.92) // couture
                } else {
                    c
                })
            });
        }
    }

    fn shoe(&mut self, side: f32) {
        let k = self.k * if self.look.build.female { 0.91 } else { 1.0 };
        let (foot, toe, shin) = if side > 0.0 {
            (j::FOOT_L, j::TOE_L, j::SHIN_L)
        } else {
            (j::FOOT_R, j::TOE_R, j::SHIN_R)
        };
        let ankle = self.rest[foot];
        let ball = self.rest[toe].z - ankle.z;
        const COLS: usize = 14;
        // avancée depuis la cheville, demi-largeur, dessus, décalage vers l'intérieur
        let rows: Vec<Vec<Point>> = [
            (-0.066, 0.0, 0.045, 0.0),
            (-0.064, 0.020, 0.075, 0.0),
            (-0.052, 0.034, 0.100, 0.0),
            (-0.025, 0.040, 0.112, 0.0),
            (0.020, 0.041, 0.112, 0.002),
            (0.060, 0.043, 0.092, 0.004),
            (0.105, 0.048, 0.070, 0.005),
            (0.145, 0.049, 0.057, 0.005),
            (0.180, 0.043, 0.050, 0.007),
            (0.202, 0.029, 0.042, 0.009),
            (0.212, 0.0, 0.028, 0.010),
        ]
        .iter()
        .map(|&(z, half, top, inward)| {
            let bend = smooth(ball - 0.035, ball + 0.02, z * k);
            let center = Vec3::new(ankle.x - side * inward * k, top * 0.5 * k, ankle.z + z * k);
            (0..COLS)
                .map(|n| {
                    let (s, c) = (TAU * n as f32 / COLS as f32).sin_cos();
                    let power = |v: f32| v.signum() * v.abs().powf(0.72);
                    let x = half * power(c) * if s < 0.0 { 1.04 } else { 1.0 };
                    let y = top * 0.5 * power(s);
                    (center + Vec3::new(x, y, 0.0) * k, w2(foot, toe, bend))
                })
                .collect()
        })
        .collect();
        let main = self.look.shoe_color;
        let sole = match self.look.shoes {
            Shoes::Sneakers => [0.80, 0.80, 0.78],
            Shoes::Leather => [0.10, 0.07, 0.05],
            Shoes::Boots => [0.04, 0.04, 0.04],
        };
        let sneakers = self.look.shoes == Shoes::Sneakers;
        self.out.sheet(&rows, true, None, |r, c| {
            let up = (TAU * (c as f32 + 0.5) / COLS as f32).sin();
            Some(if up < -0.35 {
                sole
            } else if sneakers && up > 0.85 && (5..7).contains(&r) {
                shade(sole, 0.95) // lacets
            } else {
                main
            })
        });
        if self.look.shoes == Shoes::Boots {
            let rows: Vec<Vec<Point>> = [
                (0.07, 0.040, 0.3),
                (0.12, 0.042, 0.4),
                (0.17, 0.047, 0.9),
                (0.20, 0.050, 1.0),
                (0.195, 0.044, 1.0),
            ]
            .iter()
            .map(|&(y, r, up)| {
                Section {
                    center: Vec3::new(ankle.x, y * k, ankle.z - 0.002),
                    half: r * k,
                    front: r * k * 1.05,
                    back: r * k * 1.15,
                    square: 2.0,
                    weights: w2(foot, shin, up),
                }
                .ring(LIMB_COLS)
            })
            .collect();
            self.out.sheet(&rows, true, None, |_, _| Some(main));
        }
    }

    fn head_scale(&self) -> f32 {
        // La tête varie moins que la taille.
        lerp(1.0, self.k, 0.55) * if self.look.build.female { 0.955 } else { 1.0 }
    }

    /// Centre du crâne ; le sommet est à la taille du personnage.
    fn skull(&self) -> Vec3 {
        Vec3::new(
            0.0,
            self.look.build.stature - 0.118 * self.head_scale(),
            0.012 * self.k,
        )
    }

    /// Point de la tête : `lat` de −90° (menton) à 90° (sommet), `lon` 0 = gauche, 90° = devant.
    /// `hang` : cheveux qui tombent droit au lieu de suivre la mâchoire.
    fn head_point(&self, lat: f32, lon: f32, grow: f32, hang: bool) -> Vec3 {
        let h = self.head_scale();
        let (sl, cl) = lat.sin_cos();
        let (sn, cs) = lon.sin_cos();
        let low = (-sl).max(0.0);
        let r = if sl < 0.0 {
            cl.max(0.0).powf(0.62)
        } else {
            cl.max(0.0).powf(0.66)
        };
        let jaw = if self.look.build.female { 0.42 } else { 0.32 };
        let (width, front, back) = if hang {
            (0.078, 0.095 - 0.02 * low, 0.106)
        } else {
            (
                0.0765 * (1.0 - jaw * low.powf(1.6)),
                0.0935 + 0.004 * low - 0.010 * sl.max(0.0),
                0.104 * (1.0 - 0.62 * low.powf(1.3)),
            )
        };
        let r = if hang && sl < 0.0 { 1.0 } else { r };
        let depth = if sn >= 0.0 { front } else { back };
        let p = Vec3::new(width * r * cs, 0.118 * sl, depth * r * sn);
        let n = Vec3::new(cl.max(0.15) * cs, sl, cl.max(0.15) * sn).normalize();
        self.skull() + (p + n * grow) * h
    }

    fn head(&mut self) {
        const ROWS: usize = 16;
        const COLS: usize = 22;
        let w = w1(j::HEAD);
        let skin = self.look.skin;
        let rows: Vec<Vec<Point>> = (0..=ROWS)
            .map(|r| {
                let lat = -FRAC_PI_2 + PI * r as f32 / ROWS as f32;
                (0..COLS)
                    .map(|c| {
                        (
                            self.head_point(lat, TAU * c as f32 / COLS as f32, 0.0, false),
                            w,
                        )
                    })
                    .collect()
            })
            .collect();
        let shaved = matches!(self.look.hair, HairStyle::Bald);
        let scalp = [
            lerp(skin[0], self.look.hair_color[0], 0.18),
            lerp(skin[1], self.look.hair_color[1], 0.18),
            lerp(skin[2], self.look.hair_color[2], 0.18),
        ];
        self.out.sheet(&rows, true, None, |r, _| {
            Some(if shaved && r > 11 { scalp } else { skin })
        });
        let h = self.head_scale();
        let face = |lat: f32, lon: f32, grow: f32| {
            self.head_point(lat.to_radians(), lon.to_radians(), grow, false)
        };
        let nose = face(-6.0, 90.0, 0.004);
        let (eye_l, eye_r) = (face(9.0, 68.0, -0.0075), face(9.0, 112.0, -0.0075));
        let (brow_l, brow_r) = (face(20.0, 67.0, 0.0015), face(20.0, 113.0, 0.0015));
        let mouth = face(-37.0, 90.0, -0.001);
        let bridge = face(6.0, 90.0, 0.001);
        let ears = [(face(1.0, 4.0, 0.0), 1.0), (face(1.0, 176.0, 0.0), -1.0)];
        let g = &mut self.out;
        g.ball(
            nose,
            Vec3::new(0.0125, 0.015, 0.014) * h,
            Quat::IDENTITY,
            w,
            shade(skin, 0.97),
            5,
        );
        g.ball(
            bridge,
            Vec3::new(0.0075, 0.026, 0.0085) * h,
            Quat::from_rotation_x(-0.18),
            w,
            shade(skin, 0.99),
            5,
        );
        let iris = [0.13, 0.085, 0.06];
        for (eye, brow, side) in [(eye_l, brow_l, 1.0_f32), (eye_r, brow_r, -1.0)] {
            let out = Vec3::new(side * 0.33, 0.0, 0.94);
            g.ball(
                eye,
                Vec3::new(0.0145, 0.0095, 0.0110) * h,
                Quat::from_rotation_y(side * 0.3),
                w,
                [0.90, 0.89, 0.87],
                6,
            );
            g.ball(
                eye + out * 0.0068 * h,
                Vec3::new(0.0062, 0.0068, 0.0052) * h,
                Quat::IDENTITY,
                w,
                iris,
                5,
            );
            // Paupière : sans elle, le regard est écarquillé.
            g.ball(
                eye + Vec3::new(0.0, 0.0062, 0.0008) * h,
                Vec3::new(0.0158, 0.0062, 0.0122) * h,
                Quat::from_rotation_y(side * 0.3),
                w,
                shade(skin, 0.86),
                6,
            );
            g.ball(
                brow,
                Vec3::new(0.0185, 0.0038, 0.0050) * h,
                Quat::from_rotation_y(side * 0.38) * Quat::from_rotation_z(side * 0.06),
                w,
                shade(self.look.hair_color, 0.85),
                5,
            );
        }
        let lips = if self.look.build.female {
            [skin[0] * 0.86, skin[1] * 0.55, skin[2] * 0.55]
        } else {
            [skin[0] * 0.84, skin[1] * 0.68, skin[2] * 0.66]
        };
        g.ball(
            mouth,
            Vec3::new(0.021, 0.0062, 0.0055) * h,
            Quat::IDENTITY,
            w,
            lips,
            6,
        );
        for (ear, side) in ears {
            g.ball(
                ear,
                Vec3::new(0.0085, 0.030, 0.0165) * h,
                Quat::from_rotation_y(-side * 0.35),
                w,
                shade(skin, 0.93),
                6,
            );
        }
        if self.look.beard {
            self.beard();
        }
        if self.look.glasses {
            self.glasses(eye_l, eye_r);
        }
    }

    fn beard(&mut self) {
        let c = shade(self.look.hair_color, 0.95);
        const ROWS: usize = 6;
        const COLS: usize = 16;
        let rows: Vec<Vec<Point>> = (0..=ROWS)
            .map(|r| {
                (0..=COLS)
                    .map(|n| {
                        let lon = lerp(8.0, 172.0, n as f32 / COLS as f32);
                        // Le bord supérieur passe sous la bouche et remonte vers les tempes.
                        let side = ((lon - 90.0).abs() / 82.0).clamp(0.0, 1.0);
                        let top = lerp(-46.0, 4.0, smooth(0.18, 1.0, side));
                        let t = r as f32 / ROWS as f32;
                        let lat = lerp(top, -84.0, t);
                        let grow =
                            0.006 * (PI * (0.12 + 0.88 * t).min(1.0)).sin().max(0.0) + 0.0005;
                        (
                            self.head_point(lat.to_radians(), lon.to_radians(), grow, false),
                            w1(j::HEAD),
                        )
                    })
                    .collect()
            })
            .collect();
        self.out
            .sheet(&rows, false, Some(Vec3::new(0.0, -0.3, 1.0)), |_, _| {
                Some(c)
            });
        let lip = self.head_point((-29.0_f32).to_radians(), FRAC_PI_2, 0.001, false);
        let h = self.head_scale();
        self.out.ball(
            lip,
            Vec3::new(0.025, 0.0050, 0.0055) * h,
            Quat::IDENTITY,
            w1(j::HEAD),
            c,
            5,
        );
    }

    fn glasses(&mut self, left: Vec3, right: Vec3) {
        let h = self.head_scale();
        let dark = [0.05, 0.05, 0.06];
        let w = w1(j::HEAD);
        for (eye, side) in [(left, 1.0_f32), (right, -1.0)] {
            self.out.ball(
                eye + Vec3::new(side * 0.002, 0.0, 0.017) * h,
                Vec3::new(0.022, 0.0165, 0.003) * h,
                Quat::from_rotation_y(side * 0.22),
                w,
                dark,
                6,
            );
            let hinge = self.head_point(
                0.18,
                if side > 0.0 { 0.55 } else { PI - 0.55 },
                0.004,
                false,
            );
            let ear = self.head_point(
                0.14,
                if side > 0.0 { -0.12 } else { PI + 0.12 },
                0.004,
                false,
            );
            let axis = ear - hinge;
            self.out.boxy(
                (ear + hinge) * 0.5,
                Vec3::new(0.0016, 0.0025, axis.length() / h * 0.5) * h,
                Quat::from_rotation_arc(Vec3::Z, axis.normalize()),
                w,
                dark,
            );
        }
        let bar = (left + right) * 0.5 + Vec3::new(0.0, 0.004, 0.026) * h;
        self.out.boxy(
            bar,
            Vec3::new(0.012, 0.0018, 0.002) * h,
            Quat::IDENTITY,
            w,
            dark,
        );
    }

    /// Calotte de cheveux (ou de chapeau) : de haut en bas jusqu'à la limite donnée par `edge`
    /// (devant, côtés, derrière, en degrés de latitude).
    fn cap_shell(&mut self, edge: [f32; 3], grow: impl Fn(f32, f32) -> f32, hang: bool, c: Rgb) {
        const ROWS: usize = 11;
        const COLS: usize = 24;
        let limit = |lon: f32| {
            let s = lon.sin();
            if s > 0.0 {
                lerp(edge[1], edge[0], smooth(0.25, 0.85, s))
            } else {
                lerp(edge[1], edge[2], (-s).powf(0.8))
            }
        };
        let rows: Vec<Vec<Point>> = (0..=ROWS + 1)
            .map(|r| {
                (0..COLS)
                    .map(|n| {
                        let lon = TAU * n as f32 / COLS as f32;
                        let inner = r > ROWS;
                        let t = (r as f32 / ROWS as f32).min(1.0);
                        let lat = lerp(90.0, limit(lon), t).to_radians();
                        let g = if inner { -0.004 } else { grow(t, lon) };
                        (self.head_point(lat, lon, g, hang), w1(j::HEAD))
                    })
                    .collect()
            })
            .collect();
        self.out.sheet(&rows, true, None, |r, n| {
            // Mèches : variation légère d'une colonne à l'autre.
            let strand = [1.0, 0.93, 1.05, 0.96][(n + r / 3) % 4];
            Some(shade(c, strand))
        });
    }

    fn hair(&mut self) {
        let look = *self.look;
        let k = self.k;
        let h = self.head_scale();
        let c = look.hair_color;
        // Sous un couvre-chef, les cheveux sont aplatis.
        let hat = if look.headwear == Headwear::None {
            1.0
        } else {
            0.25
        };
        if matches!(look.headwear, Headwear::Helmet(_)) {
            return;
        }
        if look.hair == HairStyle::Short && hat == 1.0 {
            // Mèches ramenées vers l'avant et sur le côté : la coupe n'est pas une calotte lisse.
            for (n, tone) in [1.12, 0.96, 1.18, 1.02, 1.14, 0.94, 1.08, 1.0]
                .into_iter()
                .enumerate()
            {
                let a = n as f32 / 7.0;
                let lon = lerp(38.0, 142.0, a).to_radians();
                let lat = (50.0 + 7.0 * (n % 2) as f32).to_radians();
                self.out.ball(
                    self.head_point(lat, lon, 0.017, false),
                    Vec3::new(0.017, 0.012, 0.036) * h,
                    Quat::from_rotation_y(0.45 - 0.5 * a) * Quat::from_rotation_x(0.42),
                    w1(j::HEAD),
                    shade(c, tone),
                    6,
                );
            }
        }
        match look.hair {
            HairStyle::Bald => {}
            HairStyle::Buzz => self.cap_shell([42.0, 14.0, -26.0], |_, _| 0.0035, false, c),
            HairStyle::Short => self.cap_shell(
                [36.0, 8.0, -32.0],
                move |t, lon| {
                    let front = lon.sin().max(0.0);
                    let wave = 0.0022 * (lon * 6.0 + t * 7.0).sin() + 0.0016 * (lon * 11.0).sin();
                    (lerp(0.013 + 0.012 * front, 0.005, t.powf(1.5)) + wave * t.min(0.8)) * hat
                },
                false,
                c,
            ),
            HairStyle::Bob => self.cap_shell(
                [34.0, -62.0, -66.0],
                move |t, _| lerp(0.012 * hat, 0.016, t),
                true,
                c,
            ),
            HairStyle::Long => {
                self.cap_shell(
                    [34.0, -40.0, -50.0],
                    move |_, _| 0.012 * hat.max(0.4),
                    true,
                    c,
                );
                let skull = self.skull();
                let down = |y: f32, half: f32, z: f32, thick: f32, weights: Weights| Section {
                    center: Vec3::new(0.0, y * k, z * k),
                    half: half * h,
                    front: thick * h,
                    back: thick * h,
                    square: 2.4,
                    weights,
                };
                let top = skull.y / k;
                let rows = vec![
                    down(top - 0.01, 0.080, -0.055, 0.045, w1(j::HEAD)).ring(LIMB_COLS),
                    down(top - 0.08, 0.086, -0.070, 0.040, w1(j::HEAD)).ring(LIMB_COLS),
                    down(top - 0.15, 0.088, -0.082, 0.030, w2(j::HEAD, j::NECK, 0.5))
                        .ring(LIMB_COLS),
                    down(1.46, 0.086, -0.112, 0.024, w2(j::NECK, j::CHEST, 0.6)).ring(LIMB_COLS),
                    down(1.38, 0.076, -0.132, 0.020, w1(j::CHEST)).ring(LIMB_COLS),
                    down(1.31, 0.056, -0.136, 0.014, w1(j::CHEST)).ring(LIMB_COLS),
                    down(1.28, 0.040, -0.134, 0.006, w1(j::CHEST)).pole(LIMB_COLS),
                ];
                self.out.sheet(&rows, true, None, |_, n| {
                    Some(shade(c, [1.0, 0.92, 1.04][n % 3]))
                });
            }
            HairStyle::Bun | HairStyle::Ponytail => {
                self.cap_shell(
                    [36.0, 0.0, -30.0],
                    move |_, _| 0.008 * hat.max(0.5),
                    false,
                    c,
                );
                let skull = self.skull();
                if look.hair == HairStyle::Bun {
                    self.out.ball(
                        skull + Vec3::new(0.0, 0.035, -0.122) * h,
                        Vec3::new(0.040, 0.038, 0.034) * h,
                        Quat::IDENTITY,
                        w1(j::HEAD),
                        shade(c, 0.94),
                        8,
                    );
                } else {
                    let ring = |y: f32, z: f32, r: f32, weights: Weights| {
                        Section {
                            center: skull + Vec3::new(0.0, y, z) * h,
                            half: r * h,
                            front: r * h * 0.8,
                            back: r * h * 0.8,
                            square: 2.0,
                            weights,
                        }
                        .ring(LIMB_COLS)
                    };
                    let rows = vec![
                        ring(0.035, -0.098, 0.012, w1(j::HEAD)),
                        ring(0.030, -0.125, 0.020, w1(j::HEAD)),
                        ring(-0.020, -0.146, 0.026, w1(j::HEAD)),
                        ring(-0.090, -0.150, 0.024, w1(j::HEAD)),
                        ring(-0.160, -0.146, 0.016, w2(j::HEAD, j::NECK, 0.5)),
                        ring(-0.200, -0.142, 0.002, w2(j::HEAD, j::NECK, 0.5)),
                    ];
                    self.out
                        .sheet(&rows, true, None, |_, _| Some(shade(c, 0.95)));
                }
            }
        }
    }

    fn visor(&mut self, lat: f32, reach: f32, c: Rgb) {
        let h = self.head_scale();
        let at = self.head_point(lat.to_radians(), FRAC_PI_2, 0.0, false);
        self.out.ball(
            at + Vec3::new(0.0, -0.002, reach * 0.45) * h,
            Vec3::new(0.070, 0.0045, reach) * h,
            Quat::from_rotation_x(0.20),
            w1(j::HEAD),
            c,
            8,
        );
    }

    fn headwear(&mut self) {
        let h = self.head_scale();
        match self.look.headwear {
            Headwear::None => {}
            Headwear::Cap(c) => {
                self.cap_shell([30.0, 18.0, 10.0], |_, _| 0.013, false, c);
                self.visor(27.0, 0.060, shade(c, 0.85));
            }
            Headwear::Beanie(c) => {
                self.cap_shell([28.0, 10.0, 2.0], |t, _| lerp(0.022, 0.013, t), false, c);
            }
            Headwear::Police(c) => {
                let skull = self.skull();
                let ring = |y: f32, by: f32, z: f32| Section {
                    center: skull + Vec3::new(0.0, y, z) * h,
                    half: (0.079 + by) * h,
                    front: (0.092 + by) * h,
                    back: (0.104 + by) * h,
                    square: 2.0,
                    weights: w1(j::HEAD),
                };
                let rows = vec![
                    ring(0.036, -0.006, 0.0).ring(TORSO_COLS),
                    ring(0.036, 0.004, 0.0).ring(TORSO_COLS),
                    ring(0.068, 0.005, 0.0).ring(TORSO_COLS),
                    ring(0.086, 0.028, 0.004).ring(TORSO_COLS),
                    ring(0.102, 0.026, 0.004).ring(TORSO_COLS),
                    ring(0.112, -0.004, 0.0).ring(TORSO_COLS),
                    ring(0.114, 0.0, 0.0).pole(TORSO_COLS),
                ];
                self.out.sheet(&rows, true, None, |r, _| {
                    Some(if r < 2 { [0.06, 0.06, 0.07] } else { c })
                });
                self.visor(20.0, 0.050, [0.03, 0.03, 0.035]);
                self.out.ball(
                    skull + Vec3::new(0.0, 0.066, 0.108) * h,
                    Vec3::new(0.013, 0.016, 0.005) * h,
                    Quat::IDENTITY,
                    w1(j::HEAD),
                    [0.80, 0.78, 0.66],
                    6,
                );
            }
            Headwear::Helmet(c) => {
                self.cap_shell([24.0, -34.0, -40.0], |_, _| 0.028, true, c);
                // Visière relevée et sangle.
                let rows: Vec<Vec<Point>> = (0..=4)
                    .map(|r| {
                        (0..=12)
                            .map(|n| {
                                let lon = lerp(22.0, 158.0, n as f32 / 12.0).to_radians();
                                let lat = lerp(40.0, 14.0, r as f32 / 4.0).to_radians();
                                (self.head_point(lat, lon, 0.036, false), w1(j::HEAD))
                            })
                            .collect()
                    })
                    .collect();
                self.out
                    .sheet(&rows, false, Some(Vec3::Z), |_, _| Some([0.12, 0.15, 0.18]));
                // Cagoule : bas du visage couvert.
                let rows: Vec<Vec<Point>> = (0..=6)
                    .map(|r| {
                        (0..20)
                            .map(|n| {
                                let lon = TAU * n as f32 / 20.0;
                                let lat = lerp(-14.0, -88.0, r as f32 / 6.0).to_radians();
                                (self.head_point(lat, lon, 0.005, false), w1(j::HEAD))
                            })
                            .collect()
                    })
                    .collect();
                self.out
                    .sheet(&rows, true, None, |_, _| Some([0.04, 0.042, 0.048]));
            }
        }
    }

    fn accessories(&mut self) {
        let k = self.k;
        let look = *self.look;
        if let Some(c) = look.vest {
            let heavy = matches!(look.headwear, Headwear::Helmet(_));
            let by = if heavy { 0.034 } else { 0.024 };
            let ys = [1.03, 1.02, 1.08, 1.16, 1.24, 1.32, 1.38, 1.425, 1.43];
            let rows: Vec<Vec<Point>> = ys
                .iter()
                .enumerate()
                .map(|(i, &y)| {
                    let edge = i == 0 || i == ys.len() - 1;
                    let mut s = self.at(y).grown(if edge { 0.004 } else { by } * k);
                    s.square = 3.0;
                    s.ring(TORSO_COLS)
                })
                .collect();
            self.out.sheet(&rows, true, None, |_, _| Some(c));
            let torso = self.torso.clone();
            let plate = |y: f32, front: bool| {
                let s = section_at(&torso, y * k);
                let z = if front {
                    s.front + by * k
                } else {
                    -s.back - by * k
                };
                Vec3::new(0.0, y * k, s.center.z + z)
            };
            let (front, back) = (plate(1.30, true), plate(1.32, false));
            // Bandes réfléchissantes, devant et dans le dos.
            let silver = [0.82, 0.84, 0.86];
            self.out.boxy(
                front,
                Vec3::new(0.060, 0.016, 0.004) * k,
                Quat::IDENTITY,
                w1(j::CHEST),
                silver,
            );
            self.out.boxy(
                back,
                Vec3::new(0.095, 0.022, 0.004) * k,
                Quat::IDENTITY,
                w1(j::CHEST),
                silver,
            );
            for x in [-0.085, 0.0, 0.085] {
                let mut at = plate(1.13, true);
                at.x = x * k;
                at.z -= x.abs() * 0.22 * k;
                self.out.boxy(
                    at,
                    Vec3::new(0.030, 0.040, 0.016) * k,
                    Quat::from_rotation_y(x * 3.0),
                    w2(j::SPINE, j::CHEST, 0.3),
                    shade(c, 1.35),
                );
            }
            // Radio à l'épaule.
            self.out.boxy(
                Vec3::new(0.105, 1.40, 0.125) * k,
                Vec3::new(0.016, 0.030, 0.012) * k,
                Quat::from_rotation_z(-0.2),
                w1(j::CHEST),
                [0.05, 0.05, 0.05],
            );
        }
        let belted = look.bottom == BottomStyle::Trousers
            && matches!(look.top, TopStyle::Uniform | TopStyle::Jacket);
        if look.duty_belt || belted {
            let grow = if look.duty_belt { 0.018 } else { 0.009 };
            let half = if look.duty_belt { 0.024 } else { 0.015 };
            let rows: Vec<Vec<Point>> = [(-half, 0.0), (-half, grow), (half, grow), (half, 0.0)]
                .iter()
                .map(|&(dy, by)| {
                    let mut s = self.at(0.985 + dy).grown(by * k);
                    s.weights = w1(j::PELVIS);
                    s.ring(TORSO_COLS)
                })
                .collect();
            self.out
                .sheet(&rows, true, None, |_, _| Some([0.05, 0.045, 0.04]));
            let front = self.at(0.985).front + grow * k;
            self.out.boxy(
                Vec3::new(0.0, 0.985 * k, front),
                Vec3::new(0.020, half * 0.9, 0.005) * k,
                Quat::IDENTITY,
                w1(j::PELVIS),
                [0.60, 0.58, 0.52],
            );
        }
        if look.duty_belt {
            let side = self.at(0.96).half;
            // Étui à droite, menottes et chargeurs à gauche.
            self.out.boxy(
                Vec3::new(-side - 0.028 * k, 0.91 * k, 0.01),
                Vec3::new(0.018, 0.075, 0.032) * k,
                Quat::from_rotation_z(-0.05),
                w2(j::PELVIS, j::THIGH_R, 0.35),
                [0.045, 0.045, 0.05],
            );
            for z in [-0.035, 0.03] {
                self.out.boxy(
                    Vec3::new(side + 0.024 * k, 0.965 * k, z * k),
                    Vec3::new(0.014, 0.034, 0.022) * k,
                    Quat::IDENTITY,
                    w1(j::PELVIS),
                    [0.06, 0.06, 0.065],
                );
            }
        }
        if look.top == TopStyle::Uniform && look.vest.is_none() {
            let s = self.at(1.34);
            self.out.ball(
                Vec3::new(0.085 * k, 1.34 * k, s.front * 0.88),
                Vec3::new(0.016, 0.020, 0.006) * k,
                Quat::IDENTITY,
                w1(j::CHEST),
                [0.80, 0.78, 0.66],
                6,
            );
        }
        if let Some(c) = look.apron {
            self.apron(c);
        }
        if let Some(c) = look.bag {
            self.bag(c);
        }
    }

    fn apron(&mut self, c: Rgb) {
        let k = self.k;
        let ys = [1.32, 1.26, 1.18, 1.10, 1.02, 0.94, 0.86, 0.78, 0.70, 0.62];
        const COLS: usize = 12;
        let rows: Vec<Vec<Point>> = ys
            .iter()
            .map(|&y: &f32| {
                let mut s = self.at(y.max(0.93)).grown(0.026 * k);
                s.center.y = y * k;
                let spread = lerp(0.85, 1.35, smooth(1.25, 1.02, y).max(0.0));
                let spread = if y > 1.05 {
                    lerp(0.62, spread, smooth(1.3, 1.05, y))
                } else {
                    1.30
                };
                let pull = 0.5 * (1.0 - smooth(0.62, 0.95, y));
                (0..=COLS)
                    .map(|n| {
                        let a = FRAC_PI_2 + lerp(-spread, spread, n as f32 / COLS as f32);
                        let p = s.point(a);
                        let left = smooth(0.2, 0.8, 0.5 + 0.5 * p.x / s.half);
                        let w = if pull > 0.0 {
                            w3(
                                (j::PELVIS, 1.0 - pull),
                                (j::THIGH_L, pull * left),
                                (j::THIGH_R, pull * (1.0 - left)),
                            )
                        } else {
                            s.weights
                        };
                        (p, w)
                    })
                    .collect()
            })
            .collect();
        self.out.sheet(&rows, false, Some(Vec3::Z), |r, _| {
            Some(if r == 0 { shade(c, 0.8) } else { c })
        });
    }

    fn bag(&mut self, c: Rgb) {
        let k = self.k;
        let by = self.cloth() + 0.014;
        const N: usize = 14;
        // Bandoulière : de l'épaule droite à la hanche gauche, devant et derrière.
        for front in [true, false] {
            let line = |shift: f32| -> Vec<Point> {
                (0..=N)
                    .map(|i| {
                        let t = i as f32 / N as f32;
                        let y = lerp(1.468, 0.98, t);
                        let s = self.at(y).grown(by * k);
                        let x = lerp(-0.085, 0.165, t) * k + shift * k;
                        let u = (x / s.half).clamp(-0.985, 0.985);
                        let depth = if front { s.front } else { -s.back };
                        let z =
                            depth * (1.0 - u.abs().powf(s.square)).max(0.0).powf(1.0 / s.square);
                        (
                            Vec3::new(u * s.half, y * k + shift * 0.4 * k, s.center.z + z),
                            s.weights,
                        )
                    })
                    .collect()
            };
            let rows = vec![line(-0.014), line(0.014)];
            let out = if front { Vec3::Z } else { Vec3::NEG_Z };
            self.out
                .sheet(&rows, false, Some(out), |_, _| Some(shade(c, 0.7)));
        }
        let hip = self.at(0.94).half + by * k;
        self.out.boxy(
            Vec3::new(hip + 0.045 * k, 0.90 * k, 0.0),
            Vec3::new(0.040, 0.095, 0.130) * k,
            Quat::from_rotation_z(0.08),
            w1(j::PELVIS),
            c,
        );
        self.out.boxy(
            Vec3::new(hip + 0.083 * k, 0.945 * k, 0.0),
            Vec3::new(0.006, 0.050, 0.132) * k,
            Quat::from_rotation_z(0.08),
            w1(j::PELVIS),
            shade(c, 0.8),
        );
    }
}

/// Distance d'un sommet à l'axe vertical, utile aux tests.
#[cfg(test)]
fn radius(p: [f32; 3]) -> f32 {
    p[0].hypot(p[2])
}

/// Os qui porte le plus de poids sur un sommet.
fn main_joint(joints: [u16; 4], weights: [f32; 4]) -> u16 {
    let mut best = 0;
    for i in 1..4 {
        if weights[i] > weights[best] {
            best = i;
        }
    }
    joints[best]
}

/// Version allégée d'un personnage, pour le voir de loin : les sommets d'une même case de `cell` m
/// se fondent en un seul, et les triangles aplatis disparaissent.
///
/// Deux sommets ne se fondent que s'ils ont la même couleur (un bord de manche reste net) et le
/// même os principal (sinon les deux cuisses, voisines au repos, se colleraient à la marche).
pub fn simplify(g: &BodyGeometry, cell: f32) -> BodyGeometry {
    let mut out = BodyGeometry::default();
    let mut slots: HashMap<([i32; 3], [u8; 3], u16), u32> = HashMap::new();
    let mut remap = Vec::with_capacity(g.positions.len());
    let mut counts: Vec<f32> = Vec::new();
    for i in 0..g.positions.len() {
        let c = g.colors[i];
        let key = (
            g.positions[i].map(|v| (v / cell).floor() as i32),
            [c[0], c[1], c[2]].map(|v| (v * 255.0).round() as u8),
            main_joint(g.joints[i], g.weights[i]),
        );
        let slot = *slots.entry(key).or_insert_with(|| {
            out.positions.push([0.0; 3]);
            out.normals.push([0.0; 3]);
            out.colors.push(c);
            out.joints.push(g.joints[i]);
            out.weights.push(g.weights[i]);
            counts.push(0.0);
            counts.len() as u32 - 1
        });
        let s = slot as usize;
        for k in 0..3 {
            out.positions[s][k] += g.positions[i][k];
            out.normals[s][k] += g.normals[i][k];
        }
        // Normale de secours si la somme s'annule (deux faces opposées d'un tissu mince).
        if counts[s] > 0.0 && Vec3::from(out.normals[s]).length_squared() < 1e-4 {
            out.normals[s] = g.normals[i];
        }
        counts[s] += 1.0;
        remap.push(slot);
    }
    for (s, n) in counts.iter().enumerate() {
        out.positions[s] = out.positions[s].map(|v| v / n);
        out.normals[s] = Vec3::from(out.normals[s]).normalize_or(Vec3::Y).into();
    }
    for t in g.indices.as_chunks::<3>().0 {
        let [a, b, c] = t.map(|i| remap[i as usize]);
        if a != b && b != c && a != c {
            out.indices.extend([a, b, c]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::rig::skeleton::Skeleton;

    #[test]
    fn far_bodies_are_much_lighter_and_keep_their_shape() {
        let (mut near, mut far) = (0, 0);
        for look in all_looks() {
            let g = sculpt(&look, &Skeleton::new(look.build));
            let s = simplify(&g, super::super::FAR_CELL);
            near += g.indices.len() / 3;
            far += s.indices.len() / 3;
            let n = s.positions.len();
            assert!(s.indices.iter().all(|i| (*i as usize) < n));
            for i in 0..n {
                assert!((Vec3::from(s.normals[i]).length() - 1.0).abs() < 1e-3);
                assert!((s.weights[i].iter().sum::<f32>() - 1.0).abs() < 1e-4);
            }
            let size = |g: &BodyGeometry, k: usize| {
                let of = |p: &[f32; 3]| p[k];
                let hi = g.positions.iter().map(of).fold(f32::MIN, f32::max);
                hi - g.positions.iter().map(of).fold(f32::MAX, f32::min)
            };
            for k in 0..3 {
                assert!(
                    (size(&g, k) - size(&s, k)).abs() < 2.0 * super::super::FAR_CELL,
                    "axe {k} : {} puis {}",
                    size(&g, k),
                    size(&s, k)
                );
            }
        }
        let people = all_looks().len();
        println!(
            "de loin : {} triangles au lieu de {}",
            far / people,
            near / people
        );
        assert!(far * 5 < near * 2, "{far} / {near}");
    }

    fn all_looks() -> Vec<Look> {
        (0..60)
            .map(Look::civilian)
            .chain((0..5).map(Look::player))
            .chain((0..6).map(|s| Look::officer(s % 2 == 0, s)))
            .chain((0..6).map(Look::thug))
            .chain((0..3).map(|s| Look::shopkeeper(s, [0.2, 0.4, 0.3])))
            .collect()
    }

    /// P87 : poids d'un personnage, noté dans `docs/PROGRESS.md`. Un seul maillage par personne.
    #[test]
    fn a_person_stays_light() {
        let tris: Vec<usize> = all_looks()
            .iter()
            .map(|look| sculpt(look, &Skeleton::new(look.build)).indices.len() / 3)
            .collect();
        let lo = tris.iter().copied().min().unwrap_or(0);
        let hi = tris.iter().copied().max().unwrap_or(0);
        let mean = tris.iter().sum::<usize>() / tris.len().max(1);
        println!("personnage : {lo} à {hi} triangles, {mean} en moyenne");
        assert!(hi < 20_000, "{hi} triangles");
    }

    #[test]
    fn every_vertex_is_finite_and_fully_weighted() {
        for look in all_looks() {
            let sk = Skeleton::new(look.build);
            let g = sculpt(&look, &sk);
            let n = g.positions.len();
            assert!((1500..12_000).contains(&n), "{n} sommets");
            assert_eq!(n, g.normals.len());
            assert_eq!(n, g.colors.len());
            assert_eq!(n, g.joints.len());
            assert_eq!(n, g.weights.len());
            assert!(g.indices.iter().all(|i| (*i as usize) < n));
            for i in 0..n {
                assert!(g.positions[i].iter().all(|v| v.is_finite()), "{look:?}");
                let length = Vec3::from(g.normals[i]).length();
                assert!((length - 1.0).abs() < 1e-3, "normale {length}");
                let sum: f32 = g.weights[i].iter().sum();
                assert!((sum - 1.0).abs() < 1e-4, "poids {sum}");
                assert!(g.joints[i].iter().all(|k| (*k as usize) < JOINTS));
            }
        }
    }

    #[test]
    fn body_fits_the_stature() {
        for look in all_looks() {
            let sk = Skeleton::new(look.build);
            let g = sculpt(&look, &sk);
            let top = g.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
            let low = g.positions.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
            assert!(low > -0.01 && low < 0.02, "semelles à {low}");
            assert!(
                top >= look.build.stature - 0.01 && top < look.build.stature + 0.09,
                "{top}"
            );
            let wide = g.positions.iter().map(|p| radius(*p)).fold(0.0, f32::max);
            assert!(wide < 0.5, "débord {wide} : {look:?}");
        }
    }

    /// Les triangles sont tournés vers l'extérieur : l'aire signée du corps est positive.
    #[test]
    fn surfaces_face_outwards() {
        for look in all_looks() {
            let g = sculpt(&look, &Skeleton::new(look.build));
            let p = |i: u32| Vec3::from(g.positions[i as usize]);
            let mut agree = 0;
            let mut total = 0;
            for t in g.indices.as_chunks::<3>().0 {
                let n = (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0]));
                let smooth = Vec3::from(g.normals[t[0] as usize]);
                agree += i32::from(n.dot(smooth) > 0.0);
                total += 1;
            }
            assert!(agree * 100 > total * 93, "{agree}/{total}");
        }
    }
}
