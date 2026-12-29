//! Décor du terrain d'aviation : sols et marquages, aérogare, tour, hangars, base militaire. Tout
//! est construit depuis le plan partagé `mapgen::airfield`, en couleurs de sommets.
//! Sans système Bevy : `build` rend des maillages, des boîtes solides et des points de lumière.

use std::collections::HashMap;
use std::f32::consts::PI;

use bevy::math::{Mat4, Quat, Vec3};
use mapgen::airfield::{self as plan, AirfieldProfile, Block};

use super::levels;
use super::models::{self, Rgb};
use super::terminal;
use crate::map::MeshData;
use crate::vehicle::body::mesh::{append, cuboid, cylinder, xf};

/// Côté d'une case de décor (m) : les cases loin de la caméra sont masquées.
pub const CELL: f32 = 200.0;

const CONCRETE: Rgb = [0.42, 0.41, 0.39];
const PALE: Rgb = [0.62, 0.62, 0.60];
const WHITE: Rgb = [0.78, 0.79, 0.80];
const PAINT: Rgb = [0.72, 0.72, 0.70];
const YELLOW: Rgb = [0.72, 0.48, 0.04];
const RED: Rgb = [0.55, 0.05, 0.04];
const STEEL: Rgb = [0.32, 0.34, 0.36];
const DARK: Rgb = [0.05, 0.05, 0.055];
const GLASS: Rgb = [0.03, 0.055, 0.075];
const SHEET: Rgb = [0.46, 0.49, 0.52];
const BLUE: Rgb = [0.07, 0.16, 0.30];
const SAND: Rgb = [0.40, 0.33, 0.21];
const OLIVE: Rgb = [0.12, 0.145, 0.08];
const ROOF: Rgb = [0.16, 0.18, 0.15];
const BRICK: Rgb = [0.33, 0.19, 0.13];
const EARTH: Rgb = [0.16, 0.13, 0.08];
const LEAF: Rgb = [0.035, 0.085, 0.025];
const TRUNK: Rgb = [0.09, 0.06, 0.04];

// Lumières (affichées sans ombrage).
const LAMP_WHITE: Rgb = [1.0, 0.93, 0.78];
const LAMP_GREEN: Rgb = [0.10, 1.0, 0.25];
const LAMP_RED: Rgb = [1.0, 0.08, 0.05];
const LAMP_BLUE: Rgb = [0.10, 0.25, 1.0];
const WINDOW: Rgb = [0.95, 0.78, 0.45];

/// Hauteurs des couches de sol (m), du bas vers le haut : elles ne doivent pas se confondre.
const GRASS_Y: f32 = -0.02;
pub const PAVED_Y: f32 = 0.004;
const RUNWAY_Y: f32 = 0.012;
const MARK_Y: f32 = 0.028;

const FENCE_H: f32 = 3.2;
/// Hauteur des murs invisibles qui doublent les clôtures et les bâtiments ouverts.
const BLOCK_H: f32 = 4.0;

/// Une boîte pleine, en mètres du monde.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Solid {
    pub min: Vec3,
    pub max: Vec3,
}

/// Le décor d'une case.
#[derive(Default)]
pub struct Cell {
    pub solid: MeshData,
    pub glow: MeshData,
}

pub struct Site {
    origin: [f32; 2],
    pub cells: HashMap<(i32, i32), Cell>,
    /// Sols (avec coordonnées de texture en mètres) : herbe, dalles de béton, asphalte.
    pub grass: MeshData,
    pub slabs: MeshData,
    pub tarmac: MeshData,
    pub solids: Vec<Solid>,
    /// Têtes des mâts d'éclairage, allumées la nuit.
    pub lamps: Vec<Vec3>,
}

impl Site {
    fn world(&self, u: f32, v: f32) -> [f32; 2] {
        [self.origin[0] + u, self.origin[1] + v]
    }

    fn cell(&mut self, u: f32, v: f32) -> &mut Cell {
        let key = ((u / CELL).floor() as i32, (v / CELL).floor() as i32);
        self.cells.entry(key).or_default()
    }

    /// Pièce posée au point `(u, v)` du plan ; `m` : sa place autour de ce point.
    fn put(&mut self, [u, v]: [f32; 2], m: Mat4, src: &MeshData, c: Option<Rgb>) {
        let [x, z] = self.world(u, v);
        let at = Mat4::from_translation(Vec3::new(x, 0.0, z)) * m;
        append(&mut self.cell(u, v).solid, src, at, c);
    }

    /// Boîte entre deux coins du plan, de `y0` à `y1`.
    fn bx(&mut self, [u0, v0, u1, v1]: Block, y0: f32, y1: f32, c: Rgb) {
        let mid = Mat4::from_translation(Vec3::Y * (y0 + y1) / 2.0);
        let src = cuboid(u1 - u0, y1 - y0, v1 - v0);
        self.put([(u0 + u1) / 2.0, (v0 + v1) / 2.0], mid, &src, Some(c));
    }

    /// La même boîte, qui en plus arrête tout le monde.
    fn wall(&mut self, b: Block, y0: f32, y1: f32, c: Rgb) {
        self.bx(b, y0, y1, c);
        self.block(b, y0, y1);
    }

    fn block(&mut self, [u0, v0, u1, v1]: Block, y0: f32, y1: f32) {
        let ([x0, z0], [x1, z1]) = (self.world(u0, v0), self.world(u1, v1));
        self.solids.push(Solid {
            min: Vec3::new(x0, y0, z0),
            max: Vec3::new(x1, y1, z1),
        });
    }

    /// Cylindre debout : base en `(u, v)`, rayons bas et haut.
    fn pole(&mut self, p: [f32; 2], y0: f32, y1: f32, (r0, r1): (f32, f32), seg: usize, c: Rgb) {
        let mid = Mat4::from_translation(Vec3::Y * (y0 + y1) / 2.0);
        self.put(p, mid, &cylinder(r0, r1, y1 - y0, seg), Some(c));
    }

    fn glow_box(&mut self, [u0, v0, u1, v1]: Block, y0: f32, y1: f32, c: Rgb) {
        let (u, v) = ((u0 + u1) / 2.0, (v0 + v1) / 2.0);
        let [x, z] = self.world(u, v);
        let at = Mat4::from_translation(Vec3::new(x, (y0 + y1) / 2.0, z));
        let src = cuboid(u1 - u0, y1 - y0, v1 - v0);
        append(&mut self.cell(u, v).glow, &src, at, Some(c));
    }

    /// Petit feu au sol.
    fn light(&mut self, u: f32, v: f32, c: Rgb) {
        self.glow_box([u - 0.16, v - 0.16, u + 0.16, v + 0.16], 0.02, 0.3, c);
    }

    /// Marque peinte au sol.
    fn mark(&mut self, [u0, v0, u1, v1]: Block, c: Rgb) {
        let ([x0, z0], [x1, z1]) = (self.world(u0, v0), self.world(u1, v1));
        let cell = self.cell((u0 + u1) / 2.0, (v0 + v1) / 2.0);
        push_plain(
            &mut cell.solid,
            [
                [x0, MARK_Y, z1],
                [x1, MARK_Y, z1],
                [x1, MARK_Y, z0],
                [x0, MARK_Y, z0],
            ],
            c,
        );
    }

    /// Texte peint au sol ou accroché à un mur : un quad par suite de points allumés de la police
    /// 5 × 7. `at` place le milieu bas du texte, `x` vers la droite du lecteur, `y` vers le haut.
    fn text(&mut self, [u, v]: [f32; 2], at: Mat4, height: f32, s: &str, c: Rgb, glow: bool) {
        let px = height / 7.0;
        let width = (s.chars().count() as f32 * 6.0 - 1.0) * px;
        let [x, z] = self.world(u, v);
        let place = Mat4::from_translation(Vec3::new(x, 0.0, z)) * at;
        let mut m = MeshData::default();
        for (i, ch) in s.chars().enumerate() {
            for (row, bits) in crate::map::shops::glyph(ch).iter().enumerate() {
                let lit = |col: i32| (0..5).contains(&col) && bits >> (4 - col) & 1 == 1;
                let mut col = 0;
                while col < 5 {
                    if !lit(col) {
                        col += 1;
                        continue;
                    }
                    let from = col;
                    while lit(col) {
                        col += 1;
                    }
                    let x0 = (i as f32 * 6.0 + from as f32) * px - width / 2.0;
                    let x1 = (i as f32 * 6.0 + col as f32) * px - width / 2.0;
                    let y1 = height - row as f32 * px;
                    let y0 = y1 - px;
                    let q = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
                        .map(|[a, b]| place.transform_point3(Vec3::new(a, b, 0.0)).to_array());
                    push_plain(&mut m, q, c);
                }
            }
        }
        let cell = self.cell(u, v);
        let target = if glow {
            &mut cell.glow
        } else {
            &mut cell.solid
        };
        append(target, &m, Mat4::IDENTITY, None);
    }

    fn floor(&mut self, kind: Floor, b: Block, y: f32) {
        let ([x0, z0], [x1, z1]) = (self.world(b[0], b[1]), self.world(b[2], b[3]));
        let d = match kind {
            Floor::Grass => &mut self.grass,
            Floor::Slabs => &mut self.slabs,
            Floor::Tarmac => &mut self.tarmac,
        };
        push_ground(d, [[x0, z1], [x1, z1], [x1, z0], [x0, z0]], y);
    }

    fn tree(&mut self, u: f32, v: f32, k: usize) {
        let s = 0.9 + (k * 37 % 10) as f32 * 0.06;
        self.pole([u, v], 0.0, 2.6 * s, (0.2 * s, 0.13 * s), 6, TRUNK);
        self.pole([u, v], 2.0 * s, 3.6 * s, (0.9 * s, 2.2 * s), 8, LEAF);
        self.pole([u, v], 3.6 * s, 6.4 * s, (2.2 * s, 0.7 * s), 8, LEAF);
    }

    /// Clôture grillagée le long d'un segment (parallèle à un axe), avec son mur invisible.
    fn fence(&mut self, a: [f32; 2], b: [f32; 2]) {
        let len = (b[0] - a[0]).abs() + (b[1] - a[1]).abs();
        let along_u = (b[0] - a[0]).abs() > (b[1] - a[1]).abs();
        let n = (len / 5.0).ceil().max(1.0) as usize;
        let at = |t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        for i in 0..=n {
            self.pole(
                at(i as f32 / n as f32),
                0.0,
                FENCE_H,
                (0.05, 0.05),
                6,
                STEEL,
            );
        }
        // Les lisses par tronçons, pour rester dans la bonne case de décor.
        for i in 0..n {
            let (p, q) = (at(i as f32 / n as f32), at((i + 1) as f32 / n as f32));
            let t = 0.02;
            let (lo, hi) = (
                [p[0].min(q[0]), p[1].min(q[1])],
                [p[0].max(q[0]), p[1].max(q[1])],
            );
            let flat = if along_u {
                [lo[0], lo[1] - t, hi[0], hi[1] + t]
            } else {
                [lo[0] - t, lo[1], hi[0] + t, hi[1]]
            };
            for y in [0.15, 0.6, 1.05, 1.5, 1.95, 2.4] {
                self.bx(flat, y, y + 0.025, STEEL);
            }
            for y in [2.72, 2.92, 3.12] {
                self.bx(flat, y, y + 0.03, DARK); // barbelés
            }
            // Mailles verticales.
            for k in 1..5 {
                let t = (i as f32 + k as f32 / 5.0) / n as f32;
                self.pole(at(t), 0.1, 2.5, (0.012, 0.012), 3, STEEL);
            }
        }
        let t = 0.12;
        let flat = if along_u {
            [a[0].min(b[0]), a[1] - t, a[0].max(b[0]), a[1] + t]
        } else {
            [a[0] - t, a[1].min(b[1]), a[0] + t, a[1].max(b[1])]
        };
        self.block(flat, 0.0, FENCE_H);
    }

    /// Hangar à toit cintré, ouvert au nord. Le vide intérieur est praticable.
    fn hangar(&mut self, b: Block, height: f32, c: Rgb) {
        let [u0, v0, u1, v1] = b;
        let t = 0.4;
        let eave = height * 0.62;
        self.wall([u0, v0, u0 + t, v1], 0.0, eave, c);
        self.wall([u1 - t, v0, u1, v1], 0.0, eave, c);
        self.wall([u0, v1 - t, u1, v1], 0.0, eave, c);
        // Toit : un arc extérieur et sa sous-face, puis les deux pignons.
        let (cx, half, seg) = ((u0 + u1) / 2.0, (u1 - u0) / 2.0, 12);
        let arc = |k: usize, inset: f32| {
            let a = PI * k as f32 / seg as f32;
            (
                cx - (half - inset) * a.cos(),
                eave + (height - eave - inset) * a.sin(),
            )
        };
        let [ox, oz] = self.origin;
        let mut m = MeshData::default();
        let mut tri = |p: [[f32; 3]; 3], n: Vec3| {
            m.push_triangle(p.map(|[u, y, v]| [u + ox, y, v + oz]), n.to_array());
        };
        for k in 0..seg {
            for (inset, side) in [(0.0, 1.0), (0.3, -1.0)] {
                let ((a, ya), (b, yb)) = (arc(k, inset), arc(k + 1, inset));
                let n = Vec3::new(ya - yb, b - a, 0.0).normalize_or(Vec3::Y) * side;
                tri([[a, ya, v0], [b, yb, v0], [b, yb, v1]], n);
                tri([[a, ya, v0], [b, yb, v1], [a, ya, v1]], n);
            }
            let ((a, ya), (b, yb)) = (arc(k, 0.0), arc(k + 1, 0.0));
            // Pignon du fond (des deux côtés) et bandeau au-dessus de la porte.
            for (v, n) in [(v1, Vec3::Z), (v1 - 0.3, Vec3::NEG_Z)] {
                tri([[a, eave, v], [b, eave, v], [b, yb, v]], n);
                tri([[a, eave, v], [b, yb, v], [a, ya, v]], n);
            }
            let ((c, yc), (d, yd)) = (arc(k, 0.9), arc(k + 1, 0.9));
            tri([[a, ya, v0], [b, yb, v0], [d, yd, v0]], Vec3::NEG_Z);
            tri([[a, ya, v0], [d, yd, v0], [c, yc, v0]], Vec3::NEG_Z);
        }
        m.colors = vec![[c[0], c[1], c[2], 1.0]; m.positions.len()];
        append(
            &mut self.cell(cx, (v0 + v1) / 2.0).solid,
            &m,
            Mat4::IDENTITY,
            None,
        );
        // Nervures du bardage et rail de porte.
        for i in 1..8 {
            let v = v0 + (v1 - v0) * i as f32 / 8.0;
            self.bx([u0 - 0.08, v - 0.15, u0, v + 0.15], 0.0, eave, STEEL);
            self.bx([u1, v - 0.15, u1 + 0.08, v + 0.15], 0.0, eave, STEEL);
        }
        for s in [u0 + t, u1 - t - (u1 - u0) * 0.12] {
            self.wall([s, v0, s + (u1 - u0) * 0.12, v0 + 0.25], 0.0, eave, SHEET);
        }
        for i in 1..4 {
            let v = v0 + (v1 - v0) * i as f32 / 4.0;
            self.glow_box(
                [cx - 1.6, v - 0.2, cx + 1.6, v + 0.2],
                height - 0.9,
                height - 0.75,
                WINDOW,
            );
        }
        // Le toit, pour ce qui vole : par bandes, pour suivre l'arc.
        for k in 0..seg / 2 {
            let ((a, _), (_, top), (b, _)) =
                (arc(2 * k, 0.0), arc(2 * k + 1, 0.0), arc(2 * k + 2, 0.0));
            self.block([a, v0, b, v1], eave, top);
        }
        self.floor(Floor::Slabs, b, PAVED_Y + 0.004);
    }

    /// Bâtiment à étages : fenêtres en bandes (une sur trois allumée la nuit), toit plat à acrotère.
    fn offices(&mut self, b: Block, height: f32, floor_h: f32, c: Rgb) {
        let [u0, v0, u1, v1] = b;
        self.wall(b, 0.0, height, c);
        let floors = (height / floor_h).floor() as usize;
        let bays = ((u1 - u0) / 3.2).floor() as usize;
        for f in 0..floors {
            let y = f as f32 * floor_h + 0.95;
            for i in 0..bays {
                let u = u0 + (u1 - u0) * (i as f32 + 0.5) / bays as f32;
                for (v, side) in [(v0, -1.0_f32), (v1, 1.0)] {
                    if f == 0 && i == bays / 2 && side > 0.0 {
                        continue; // l'entrée
                    }
                    let (a, b) = (v.min(v + side * 0.06), v.max(v + side * 0.06));
                    let pane = [u - 0.95, a, u + 0.95, b];
                    if (i * 7 + f * 5) % 3 == 0 {
                        self.glow_box(pane, y, y + 1.4, WINDOW.map(|x| x * 0.55));
                    } else {
                        self.bx(pane, y, y + 1.4, GLASS);
                    }
                    let (a, b) = (v.min(v + side * 0.14), v.max(v + side * 0.14));
                    self.bx([u - 1.1, a, u + 1.1, b], y - 0.1, y, PALE);
                }
            }
        }
        self.bx(
            [u0 - 0.2, v0 - 0.2, u1 + 0.2, v1 + 0.2],
            height,
            height + 0.5,
            PALE,
        );
        let u = u0 + (u1 - u0) * (bays / 2) as f32 / bays as f32 + (u1 - u0) / bays as f32 / 2.0;
        self.bx([u - 1.3, v1, u + 1.3, v1 + 0.1], 0.0, 2.5, GLASS);
        self.bx([u - 2.0, v1, u + 2.0, v1 + 2.0], 2.7, 2.95, PALE);
        // Climatiseurs sur le toit.
        for i in 0..3 {
            let u = u0 + (u1 - u0) * (0.25 + 0.25 * i as f32);
            let v = (v0 + v1) / 2.0;
            self.bx(
                [u - 1.3, v - 1.0, u + 1.3, v + 1.0],
                height + 0.5,
                height + 1.9,
                STEEL,
            );
        }
    }

    /// Mât d'éclairage de tarmac.
    fn mast(&mut self, u: f32, v: f32, h: f32) {
        self.pole([u, v], 0.0, h, (0.22, 0.12), 8, STEEL);
        self.bx(
            [u - 1.5, v - 0.15, u + 1.5, v + 0.15],
            h - 0.2,
            h + 0.1,
            STEEL,
        );
        self.glow_box(
            [u - 1.4, v - 0.35, u + 1.4, v + 0.35],
            h - 0.35,
            h - 0.2,
            LAMP_WHITE,
        );
        let [x, z] = self.world(u, v);
        self.lamps.push(Vec3::new(x, h - 0.4, z));
        self.block([u - 0.25, v - 0.25, u + 0.25, v + 0.25], 0.0, BLOCK_H);
    }
}

#[derive(Clone, Copy)]
enum Floor {
    Grass,
    Slabs,
    Tarmac,
}

/// Sol horizontal à quatre coins. Pas de coordonnées de texture : le shader des sols part de la
/// position dans le monde.
fn push_ground(d: &mut MeshData, p: [[f32; 2]; 4], y: f32) {
    let [a, b, c, e] = p.map(|[x, z]| [x, y, z]);
    d.push_triangle([a, b, c], [0.0, 1.0, 0.0]);
    d.push_triangle([a, c, e], [0.0, 1.0, 0.0]);
}

/// Quad peint ; sa face visible est celle où ses coins tournent dans le sens anti-horaire.
fn push_plain(d: &mut MeshData, [a, b, c, e]: [[f32; 3]; 4], color: Rgb) {
    let (p, q, r) = (Vec3::from(a), Vec3::from(b), Vec3::from(c));
    let n = (q - p).cross(r - p).normalize_or(Vec3::Y).to_array();
    d.push_triangle([a, b, c], n);
    d.push_triangle([a, c, e], n);
    d.colors
        .resize(d.positions.len(), [color[0], color[1], color[2], 1.0]);
}

/// Construit tout le décor.
pub fn build(profile: &AirfieldProfile) -> Site {
    let mut s = Site {
        origin: profile.min,
        cells: HashMap::new(),
        grass: MeshData::default(),
        slabs: MeshData::default(),
        tarmac: MeshData::default(),
        solids: Vec::new(),
        lamps: Vec::new(),
    };
    grounds(&mut s, profile);
    runway(&mut s);
    airport(&mut s, profile);
    base(&mut s, profile);
    s
}

fn grounds(s: &mut Site, profile: &AirfieldProfile) {
    let (w, d) = (
        profile.max[0] - profile.min[0],
        profile.max[1] - profile.min[1],
    );
    // L'herbe déborde de la zone, pour que le bord ne soit pas une ligne nette dans le vide.
    s.floor(Floor::Grass, [-120.0, -120.0, w, d + 120.0], GRASS_Y);
    for part in profile.link.windows(2) {
        let (a, b) = (part[0], part[1]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-3);
        let k = (plan::LINK_HALF + 10.0) / len;
        let n = [-(b[1] - a[1]) * k, (b[0] - a[0]) * k];
        let ring = [
            [a[0] + n[0], a[1] + n[1]],
            [b[0] + n[0], b[1] + n[1]],
            [b[0] - n[0], b[1] - n[1]],
            [a[0] - n[0], a[1] - n[1]],
        ];
        push_ground(&mut s.grass, ring, GRASS_Y - 0.01);
    }
    s.floor(Floor::Tarmac, plan::RUNWAY, RUNWAY_Y);
    for b in plan::CONNECTORS.into_iter().chain([plan::TAXIWAY]) {
        s.floor(Floor::Tarmac, b, PAVED_Y);
    }
    for b in [
        plan::APRON,
        plan::BASE_APRON,
        plan::MOTOR_POOL,
        plan::PARADE_GROUND,
        plan::FUEL_FARM,
    ] {
        s.floor(Floor::Slabs, b, PAVED_Y);
    }
    for b in
        plan::BASE_STREETS
            .into_iter()
            .chain([plan::CAR_PARK, plan::LONG_STAY, plan::SERVICE_ROAD])
    {
        s.floor(Floor::Tarmac, b, PAVED_Y + 0.004);
    }
    // Accès des hangars et de l'aérogare au réseau : parvis.
    let [u0, v0, u1, v1] = plan::TERMINAL;
    s.floor(Floor::Slabs, [u0 - 10.0, v1, u1 + 10.0, 498.0], PAVED_Y);
    let apron = plan::APRON[3];
    s.floor(Floor::Slabs, [u0 - 10.0, apron, u1 + 10.0, v0], PAVED_Y);
}

fn runway(s: &mut Site) {
    let [u0, v0, u1, v1] = plan::RUNWAY;
    let mid = (v0 + v1) / 2.0;
    s.mark([u0, v0 + 0.8, u1, v0 + 1.7], PAINT);
    s.mark([u0, v1 - 1.7, u1, v1 - 0.8], PAINT);
    let mut u = u0 + 110.0;
    while u < u1 - 110.0 {
        s.mark([u, mid - 0.45, u + 30.0, mid + 0.45], PAINT);
        u += 50.0;
    }
    for (edge, dir) in [(u0, 1.0_f32), (u1, -1.0)] {
        let span = |a: f32, b: f32| {
            let (p, q) = (edge + dir * a, edge + dir * b);
            (p.min(q), p.max(q))
        };
        // Peigne du seuil, blocs de la zone de toucher, numéro de piste.
        for i in 0..8 {
            for side in [-1.0, 1.0] {
                let v = mid + side * (2.6 + i as f32 * 2.4);
                let (a, b) = span(6.0, 36.0);
                s.mark([a, v - 0.8, b, v + 0.8], PAINT);
            }
        }
        for side in [-1.0, 1.0] {
            let (a, b) = span(170.0, 215.0);
            let v = mid + side * 8.0;
            s.mark([a, v - 2.0, b, v + 2.0], PAINT);
        }
        let name = if dir > 0.0 { "09" } else { "27" };
        // Lisible en approche : le haut des chiffres vers le milieu de la piste.
        let flat = Mat4::from_translation(Vec3::Y * MARK_Y)
            * Mat4::from_rotation_y(-dir * PI / 2.0)
            * Mat4::from_rotation_x(-PI / 2.0);
        s.text([edge + dir * 46.0, mid], flat, 14.0, name, PAINT, false);
        for i in 0..12 {
            let v = v0 + (v1 - v0) * (i as f32 + 0.5) / 12.0;
            s.light(
                edge - dir * 1.5,
                v,
                if dir > 0.0 { LAMP_GREEN } else { LAMP_RED },
            );
        }
        // Rampe d'approche, dans l'herbe.
        for i in 1..5 {
            for k in -2_i32..=2 {
                s.light(
                    edge - dir * i as f32 * 14.0,
                    mid + k as f32 * 1.6,
                    LAMP_WHITE,
                );
            }
        }
    }
    let mut u = u0;
    while u <= u1 {
        s.light(u, v0 - 1.5, LAMP_WHITE);
        s.light(u, v1 + 1.5, LAMP_WHITE);
        u += 40.0;
    }
    // Voie de circulation : axe jaune et balises bleues.
    let [tu0, tv0, tu1, tv1] = plan::TAXIWAY;
    let tm = (tv0 + tv1) / 2.0;
    s.mark([tu0, tm - 0.12, tu1, tm + 0.12], YELLOW);
    let mut u = tu0;
    while u <= tu1 {
        s.light(u, tv0 - 1.0, LAMP_BLUE);
        u += 40.0;
    }
    for [u0, v0, u1, v1] in plan::CONNECTORS {
        let m = (u0 + u1) / 2.0;
        s.mark([m - 0.12, v0, m + 0.12, tm], YELLOW);
        // Point d'arrêt avant la piste.
        for k in 0..2 {
            let v = v0 + 14.0 + k as f32 * 0.7;
            s.mark([u0 + 1.0, v, u1 - 1.0, v + 0.3], YELLOW);
        }
        s.light(u0 - 0.8, (v0 + v1) / 2.0, LAMP_BLUE);
        s.light(u1 + 0.8, (v0 + v1) / 2.0, LAMP_BLUE);
    }
    // Manche à air, panneaux de piste.
    let sock = [700.0, 165.0];
    s.pole(sock, 0.0, 7.0, (0.1, 0.06), 6, STEEL);
    for i in 0..5 {
        let c = if i % 2 == 0 { [0.75, 0.2, 0.03] } else { WHITE };
        let r = 0.55 - i as f32 * 0.07;
        let at = xf(
            [0.7 + i as f32 * 0.8, 6.7 - i as f32 * 0.08, 0.0],
            [0.0, 0.0, -PI / 2.0 - 0.1],
            [1.0; 3],
        );
        s.put(sock, at, &cylinder(r, r - 0.07, 0.8, 10), Some(c));
    }
}

fn airport(s: &mut Site, profile: &AirfieldProfile) {
    // --- Aérogare : un long hall vitré sous un toit ondulé.
    let [u0, v0, u1, v1] = plan::TERMINAL;
    // Murs vitrés, portes et intérieur : `terminal`. Ici, seulement leurs volumes pleins.
    let mid = [(u0 + u1) / 2.0, (v0 + v1) / 2.0];
    for b in terminal::shell().solids {
        let (lo, hi) = (b.min, b.max);
        let flat = [
            mid[0] + lo[0],
            mid[1] + lo[2],
            mid[0] + hi[0],
            mid[1] + hi[2],
        ];
        s.block(flat, lo[1], hi[1]);
    }
    let wave = |t: f32| terminal::roof_y((t - 0.5) * (u1 - u0));
    let n = 60;
    for i in 0..n {
        let (a, b) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
        let y = (wave(a) + wave(b)) / 2.0;
        let tilt = ((wave(b) - wave(a)) / ((u1 - u0) / n as f32)).atan();
        let at = xf([0.0, y, 0.0], [0.0, 0.0, tilt], [1.0; 3]);
        let mid = [u0 + (u1 - u0) * (a + b) / 2.0, (v0 + v1) / 2.0 + 2.0];
        let src = cuboid(
            (u1 - u0) / n as f32 / tilt.cos() + 0.05,
            0.35,
            v1 - v0 + 14.0,
        );
        s.put(mid, at, &src, Some(WHITE));
    }
    // Auvent du dépose-minute, portes, enseigne.
    s.bx([u0 + 10.0, v1, u1 - 10.0, v1 + 9.0], 5.6, 5.95, PALE);
    for i in 0..10 {
        // Entre deux portes, jamais devant.
        let u = u0 + 33.0 + i as f32 * 26.0;
        s.pole([u, v1 + 8.4], 0.0, 5.6, (0.18, 0.18), 10, WHITE);
        s.block([u - 0.2, v1 + 8.2, u + 0.2, v1 + 8.6], 0.0, BLOCK_H);
        s.glow_box([u - 0.8, v1 + 3.0, u + 0.8, v1 + 3.3], 5.5, 5.6, LAMP_WHITE);
    }
    let front = Mat4::from_translation(Vec3::Y * 6.3);
    s.text(
        [(u0 + u1) / 2.0, v1 + 9.05],
        front,
        3.4,
        &profile.names.airport,
        [0.55, 0.8, 1.0],
        true,
    );

    // --- Portes : passerelle vitrée, avion garé, marquage, engins de piste.
    for (i, gate) in plan::GATES.into_iter().enumerate() {
        s.mark(
            [gate - 0.15, 235.0, gate + 0.15, plan::GATE_NOSE_V + 4.0],
            YELLOW,
        );
        s.mark(
            [
                gate - 3.0,
                plan::GATE_NOSE_V + 1.0,
                gate + 3.0,
                plan::GATE_NOSE_V + 1.4,
            ],
            YELLOW,
        );
        // Passerelle praticable (`levels`) : un tube ouvert aux deux bouts, plancher, toit et
        // flancs (tôle, bandeau vitré, tôle), puis la cabine contre le fuselage.
        let arm = levels::arm(i);
        let (y0, y1) = (levels::FLOOR_Y, levels::FLOOR_Y + levels::BRIDGE_H);
        let [cu0, vn, cu1, _] = levels::corridor(i);
        let [_, _, ku1, ks] = levels::cab(i);
        s.bx([cu0, vn, cu1, v0], y0 - 0.15, y0, SHEET);
        s.bx([cu0, vn, cu1, v0], y1, y1 + 0.15, SHEET);
        for (a, b, from) in [(cu0, cu0 + 0.1, vn), (cu1 - 0.1, cu1, ks)] {
            s.bx([a, from, b, v0], y0, 4.4, SHEET);
            s.bx([a, from, b, v0], 4.4, 5.5, GLASS);
            s.bx([a, from, b, v0], 5.5, y1, SHEET);
        }
        s.bx([cu1, vn, ku1, ks], y0 - 0.2, y0, STEEL);
        s.bx([cu1, vn, ku1, ks], y1, y1 + 0.2, STEEL);
        s.bx([cu0, vn - 0.12, ku1, vn], y0 - 0.2, y1 + 0.2, STEEL);
        s.bx([cu1, ks, ku1, ks + 0.12], y0 - 0.2, y1 + 0.2, STEEL);
        for v in [plan::GATE_NOSE_V - 3.0, v0 - 8.0] {
            s.pole([arm, v], 0.0, y0 - 0.15, (0.35, 0.35), 10, STEEL);
            // Sous le plancher seulement : on marche dans la passerelle au-dessus.
            s.block([arm - 0.4, v - 0.4, arm + 0.4, v + 0.4], 0.0, y0 - 0.4);
        }
        if i == 2 {
            continue; // une porte libre : c'est là que se range un avion qui arrive
        }
        // L'avion de ligne de cette porte est pilotable (`aircraft`) : ici, ses engins de piste.
        let v = plan::GATE_NOSE_V - 18.4;
        for (du, dv, c) in [
            (9.0, 10.0, YELLOW),
            (9.5, 4.0, WHITE),
            (-10.0, -2.0, YELLOW),
        ] {
            let b = [gate + du - 0.9, v + dv - 1.6, gate + du + 0.9, v + dv + 1.6];
            s.wall(b, 0.25, 1.15, c);
            s.bx([b[0], b[1], b[2], b[1] + 1.1], 1.15, 2.0, GLASS);
        }
    }

    // --- Tour de contrôle.
    let [u, v] = plan::TOWER;
    let top = plan::TOWER_H;
    s.offices([u - 8.0, v - 8.0, u + 8.0, v + 8.0], 7.0, 3.4, PALE);
    s.pole([u, v], 7.0, top - 8.0, (3.4, 2.6), 16, CONCRETE);
    s.pole([u, v], top - 8.0, top - 5.5, (2.6, 6.6), 16, PALE);
    s.pole([u, v], top - 5.5, top - 1.6, (6.0, 6.9), 16, GLASS);
    s.pole([u, v], top - 1.6, top - 1.0, (7.4, 7.4), 16, WHITE);
    s.pole([u, v], top - 1.0, top + 1.0, (2.4, 2.4), 12, PALE);
    s.pole([u, v], top + 1.0, top + 8.0, (0.14, 0.05), 6, RED);
    s.glow_box(
        [u - 0.25, v - 0.25, u + 0.25, v + 0.25],
        top + 8.0,
        top + 8.5,
        LAMP_RED,
    );
    s.block([u - 7.0, v - 7.0, u + 7.0, v + 7.0], 0.0, top);

    // --- Aviation légère.
    for b in plan::CIVIL_HANGARS {
        s.hangar(b, plan::HANGAR_H, SHEET);
    }
    // --- Parkings : lignes et arbres.
    for (b, rows) in [(plan::CAR_PARK, 6), (plan::LONG_STAY, 5)] {
        for row in park_rows(b, rows) {
            let mut u = b[0] + 6.0;
            while u <= b[2] - 6.0 {
                s.mark([u - 0.07, row - 2.6, u + 0.07, row + 2.6], PAINT);
                u += 2.9;
            }
        }
    }
    let [a, b, c, d] = plan::CAR_PARK;
    for i in 0..5 {
        let v = b + (d - b) * (i as f32 + 0.5) / 5.0;
        s.mast(a + 2.0, v, 9.0);
        s.mast(c - 2.0, v, 9.0);
    }
    // --- Fret : entrepôts à quais.
    for (i, b) in plan::WAREHOUSES.into_iter().enumerate() {
        let c = [BLUE, SHEET, BRICK][i % 3];
        let wh = plan::WAREHOUSE_H;
        s.wall(b, 0.0, wh, c);
        s.bx(
            [b[0] - 0.3, b[1] - 0.3, b[2] + 0.3, b[3] + 0.3],
            wh,
            wh + 0.7,
            STEEL,
        );
        for k in 0..12 {
            let v = b[1] + (b[3] - b[1]) * (k as f32 + 0.5) / 12.0;
            for u in [b[0], b[2]] {
                s.bx([u - 0.08, v - 0.2, u + 0.08, v + 0.2], 0.0, wh, STEEL);
            }
        }
        for k in 0..6 {
            let u = b[0] + 7.0 + k as f32 * 11.0;
            s.bx([u - 2.0, b[3], u + 2.0, b[3] + 0.12], 1.0, 4.6, WHITE);
            s.bx([u - 2.2, b[3], u + 2.2, b[3] + 0.8], 0.3, 1.0, DARK);
            s.glow_box([u - 0.4, b[3], u + 0.4, b[3] + 0.3], 5.2, 5.4, LAMP_WHITE);
            // Conteneurs devant un quai sur deux.
            if (k + i) % 2 == 0 {
                let c = [RED, BLUE, OLIVE, YELLOW][(k + i * 2) % 4];
                s.wall([u - 1.25, b[3] + 5.0, u + 1.25, b[3] + 17.0], 0.0, 2.7, c);
                for r in 0..5 {
                    let v = b[3] + 7.0 + r as f32 * 2.0;
                    s.bx([u - 1.31, v - 0.1, u + 1.31, v + 0.1], 0.0, 2.72, DARK);
                }
            }
        }
    }
    // --- Dépôt de carburant.
    let [u0, v0, u1, v1] = plan::FUEL_FARM;
    for i in 0..3 {
        for k in 0..2 {
            let p = [u0 + 20.0 + i as f32 * 34.0, v0 + 28.0 + k as f32 * 52.0];
            s.pole(p, 0.0, 11.0, (11.0, 11.0), 24, WHITE);
            s.pole(p, 11.0, 12.6, (11.0, 0.6), 24, PALE);
            s.pole(p, 5.0, 6.2, (11.05, 11.05), 24, RED);
            s.block([p[0] - 9.5, p[1] - 9.5, p[0] + 9.5, p[1] + 9.5], 0.0, 12.0);
        }
    }
    s.fence([u0, v0], [u1, v0]);
    s.fence([u0, v1], [u1, v1]);
    s.fence([u1, v0], [u1, v1]);
    s.fence([u0, v0], [u0, (v0 + v1) / 2.0 - 5.0]);
    s.fence([u0, (v0 + v1) / 2.0 + 5.0], [u0, v1]);
    // --- Hôtel.
    s.offices(plan::HOTEL, plan::HOTEL_H, 3.5, PALE);
    let [u0, _, u1, v1] = plan::HOTEL;
    let sign = Mat4::from_translation(Vec3::Y * (plan::HOTEL_H + 0.7));
    s.text(
        [(u0 + u1) / 2.0, v1],
        sign,
        3.0,
        "HOTEL",
        [1.0, 0.45, 0.2],
        true,
    );
    // --- Éclairage du tarmac, arbres de l'avenue.
    let [u0, _, u1, v1] = plan::APRON;
    for i in 0..9 {
        let u = u0 + 20.0 + i as f32 * (u1 - u0 - 40.0) / 8.0;
        if (u - 1210.0).abs() > 12.0 {
            s.mast(
                u,
                v1 - 4.0
                    + if (760.0..1060.0).contains(&u) {
                        16.0
                    } else {
                        0.0
                    },
                18.0,
            );
        }
    }
    let mut k = 0;
    for v in [plan::AVENUE_V - 14.5, plan::AVENUE_V + 14.5] {
        let mut u = 620.0;
        while u < 1390.0 {
            // Pas d'arbre dans un carrefour ni devant une entrée.
            let clear = [740.0, 1080.0, 1290.0, 1210.0, 910.0, 860.0, 700.0]
                .iter()
                .all(|c: &f32| (u - c).abs() > 14.0);
            if clear {
                s.tree(u, v, k);
            }
            k += 1;
            u += 13.0;
        }
    }
    for i in 0..60 {
        // Rideau d'arbres au sud et à l'est, un peu irrégulier.
        let j = (i * 7919 % 13) as f32;
        s.tree(596.0 + i as f32 * 13.2, 918.0 + j * 1.6, i);
        if i < 34 {
            s.tree(1366.0 + j * 1.6, 180.0 + i as f32 * 14.0, i);
        }
    }
    // Bretelles d'accès : parkings et cour du fret reliés à l'avenue.
    for b in [
        [905.0, 676.0, 915.0, 693.0],
        [695.0, 707.0, 705.0, 724.0],
        [856.0, 707.0, 866.0, 724.0],
        [820.0, 846.0, 1230.0, 876.0],
        [1064.0, 575.0, 1130.0, 583.0],
    ] {
        s.floor(Floor::Tarmac, b, PAVED_Y + 0.004);
    }
}

/// Rangées de stationnement d'un parking (ordonnées du plan).
pub fn park_rows(b: Block, rows: usize) -> Vec<f32> {
    (0..rows)
        .map(|i| b[1] + (b[3] - b[1]) * (i as f32 + 0.5) / rows as f32)
        .collect()
}

fn base(s: &mut Site, profile: &AirfieldProfile) {
    let [u0, v0, u1, v1] = plan::BASE;
    let (gate, half) = (plan::GATE_V, plan::GATE_HALF);
    let [taxi0, taxi1] = plan::TAXI_GATE;
    // --- Clôture, avec l'entrée à l'est et le passage des avions au nord.
    s.fence([u0, v0], [taxi0, v0]);
    s.fence([taxi1, v0], [u1, v0]);
    s.fence([u0, v0], [u0, v1]);
    s.fence([u0, v1], [u1, v1]);
    s.fence([u1, v0], [u1, gate - half]);
    s.fence([u1, gate + half], [u1, v1]);

    // --- Poste de garde : portique au nom de la base, guérites, barrières levées, chicane.
    for v in [gate - half - 1.2, gate + half + 1.2] {
        s.wall([u1 - 1.2, v - 1.2, u1 + 1.2, v + 1.2], 0.0, 6.6, SAND);
    }
    s.bx(
        [u1 - 0.9, gate - half, u1 + 0.9, gate + half],
        5.4,
        6.6,
        SAND,
    );
    let sign = Mat4::from_translation(Vec3::new(0.95, 5.6, 0.0)) * Mat4::from_rotation_y(PI / 2.0);
    s.text(
        [u1, gate],
        sign,
        0.8,
        &profile.names.base,
        [1.0, 0.9, 0.7],
        true,
    );
    let booth = [u1 - 14.0, gate + half + 1.0, u1 - 9.0, gate + half + 5.0];
    s.wall(booth, 0.0, 1.1, SAND);
    s.bx(
        [
            booth[0] + 0.1,
            booth[1] + 0.1,
            booth[2] - 0.1,
            booth[3] - 0.1,
        ],
        1.1,
        2.4,
        GLASS,
    );
    s.bx(
        [
            booth[0] - 0.4,
            booth[1] - 0.4,
            booth[2] + 0.4,
            booth[3] + 0.4,
        ],
        2.4,
        2.7,
        OLIVE,
    );
    for side in [-1.0, 1.0] {
        let p = [u1 - 6.0, gate + side * (half - 0.4)];
        s.pole(p, 0.0, 1.2, (0.22, 0.22), 8, STEEL);
        for k in 0..6 {
            let c = if k % 2 == 0 { RED } else { WHITE };
            let y = 1.2 + 0.5 + k as f32;
            let lean = Mat4::from_translation(Vec3::new(0.0, y, -side * k as f32 * 0.15));
            s.put(p, lean, &cuboid(0.14, 1.02, 0.14), Some(c));
        }
    }
    let warn = Mat4::from_translation(Vec3::new(0.0, 1.6, 0.0)) * Mat4::from_rotation_y(PI / 2.0);
    for v in [gate - half - 7.0, gate + half + 7.0] {
        s.wall([u1 + 1.6, v - 3.4, u1 + 1.8, v + 3.4], 0.9, 3.1, RED);
        s.text([u1 + 1.83, v], warn, 0.62, "ZONE", WHITE, false);
        let low = Mat4::from_translation(Vec3::Y * -0.6) * warn;
        s.text([u1 + 1.83, v], low, 0.42, "INTERDITE", WHITE, false);
        for d in [-3.0, 3.0] {
            s.pole([u1 + 1.7, v + d], 0.0, 0.9, (0.06, 0.06), 6, STEEL);
        }
    }
    for (u, v) in [(u1 - 24.0, gate - 4.5), (u1 - 38.0, gate + 4.5)] {
        barrier(s, u, v);
    }

    // --- Miradors.
    for [u, v] in plan::WATCHTOWERS {
        for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            s.pole([u + a * 1.5, v + b * 1.5], 0.0, 8.0, (0.16, 0.12), 6, STEEL);
        }
        for y in [2.5, 5.0] {
            s.bx([u - 1.6, v - 1.55, u + 1.6, v - 1.45], y, y + 0.12, STEEL);
            s.bx([u - 1.6, v + 1.45, u + 1.6, v + 1.55], y, y + 0.12, STEEL);
        }
        s.bx([u - 2.2, v - 2.2, u + 2.2, v + 2.2], 7.8, 8.0, OLIVE);
        for (a, b) in [(-2.2, -2.1), (2.1, 2.2)] {
            s.bx([u - 2.2, v + a, u + 2.2, v + b], 8.0, 9.0, OLIVE);
            s.bx([u + a, v - 2.2, u + b, v + 2.2], 8.0, 9.0, OLIVE);
        }
        for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            s.pole(
                [u + a * 2.0, v + b * 2.0],
                9.0,
                10.4,
                (0.07, 0.07),
                5,
                STEEL,
            );
        }
        s.pole([u, v], 10.4, 11.6, (3.3, 0.2), 4, OLIVE);
        s.glow_box([u - 0.4, v - 0.4, u + 0.4, v + 0.4], 10.0, 10.3, LAMP_WHITE);
        // Les pieds et la plate-forme, puis le toit : entre les deux, le garde se voit et se vise.
        s.block([u - 1.7, v - 1.7, u + 1.7, v + 1.7], 0.0, 8.0);
        s.block([u - 1.7, v - 1.7, u + 1.7, v + 1.7], 10.4, 11.6);
        let [x, z] = s.world(u, v);
        s.lamps.push(Vec3::new(x, 9.9, z));
    }

    // --- Abris et hangars.
    for b in plan::JET_SHELTERS {
        s.hangar(b, plan::SHELTER_H, OLIVE);
    }
    for b in plan::BASE_HANGARS {
        s.hangar(b, plan::HANGAR_H, ROOF);
    }
    // Deux chasseurs de décor au fond des abris ; les autres se pilotent.
    for b in [plan::JET_SHELTERS[1], plan::JET_SHELTERS[3]] {
        let p = [(b[0] + b[2]) / 2.0, b[1] + 12.0];
        s.put(p, Mat4::IDENTITY, &models::fighter().body, None);
        s.block([p[0] - 1.2, p[1] - 7.5, p[0] + 1.2, p[1] + 6.5], 0.0, 3.0);
        s.block([p[0] - 4.5, p[1] + 1.0, p[0] + 4.5, p[1] + 5.0], 0.0, 2.2);
    }
    for [u, v] in plan::HELIPADS {
        s.mark([u - 9.0, v - 9.0, u + 9.0, v - 8.6], YELLOW);
        s.mark([u - 9.0, v + 8.6, u + 9.0, v + 9.0], YELLOW);
        s.mark([u - 9.0, v - 9.0, u - 8.6, v + 9.0], YELLOW);
        s.mark([u + 8.6, v - 9.0, u + 9.0, v + 9.0], YELLOW);
        for d in [-2.4, 2.4] {
            s.mark([u + d - 0.4, v - 4.0, u + d + 0.4, v + 4.0], PAINT);
        }
        s.mark([u - 2.4, v - 0.4, u + 2.4, v + 0.4], PAINT);
    }

    // --- Casernes : murs clairs, toit à deux pentes.
    for b in plan::BARRACKS {
        let h = plan::BARRACKS_H - 2.2;
        s.offices(b, h, h, SAND);
        let (half, slope) = ((b[3] - b[1]) / 2.0 + 0.6, 0.27_f32);
        for side in [-1.0, 1.0] {
            let at = xf(
                [0.0, h + 0.5 + half * slope.tan() / 2.0, side * half / 2.0],
                [side * slope, 0.0, 0.0],
                [1.0; 3],
            );
            let roof = cuboid(b[2] - b[0] + 1.0, 0.2, half / slope.cos() + 0.1);
            s.put(
                [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0],
                at,
                &roof,
                Some(ROOF),
            );
        }
    }
    // --- État-major, place d'armes, mât au drapeau.
    s.offices(plan::HEADQUARTERS, plan::HEADQUARTERS_H, 3.8, SAND);
    let [a, b, c, d] = plan::PARADE_GROUND;
    let mast = [(a + c) / 2.0, (b + d) / 2.0];
    s.pole(mast, 0.0, 0.5, (1.8, 1.8), 20, PALE);
    s.pole(mast, 0.5, 14.0, (0.12, 0.06), 8, WHITE);
    s.block(
        [mast[0] - 1.5, mast[1] - 1.5, mast[0] + 1.5, mast[1] + 1.5],
        0.0,
        BLOCK_H,
    );
    s.block(
        [mast[0] - 0.3, mast[1] - 0.3, mast[0] + 0.3, mast[1] + 0.3],
        BLOCK_H,
        14.0,
    );
    for (i, c) in [OLIVE, WHITE, OLIVE].into_iter().enumerate() {
        let flag = Mat4::from_translation(Vec3::new(0.65 + i as f32 * 1.1, 12.8, 0.0))
            * Mat4::from_rotation_y(0.2 * (i as f32 - 1.0));
        s.put(mast, flag, &cuboid(1.12, 2.0, 0.04), Some(c));
    }

    // --- Parc des blindés : garages, camions, murs de sacs de sable.
    for b in plan::MOTOR_GARAGES {
        let [u0, v0, u1, v1] = b;
        s.wall([u0, v1 - 0.4, u1, v1], 0.0, 6.0, SAND);
        for k in 0..=6 {
            let u = u0 + (u1 - u0 - 0.4) * k as f32 / 6.0;
            s.wall([u, v0, u + 0.4, v1], 0.0, 6.0, SAND);
        }
        s.bx([u0 - 0.4, v0 - 1.0, u1 + 0.4, v1 + 0.4], 6.0, 6.4, ROOF);
        s.block(b, 6.0, 6.4);
        s.floor(Floor::Slabs, b, PAVED_Y + 0.004);
    }
    let truck = models::army_truck();
    let [u0, v0, u1, _] = plan::MOTOR_POOL;
    for i in 0..7 {
        let p = [u0 + 14.0 + i as f32 * 5.5, v0 + 14.0];
        s.put(p, Mat4::from_rotation_y(PI), &truck, None);
        s.block([p[0] - 1.2, p[1] - 3.7, p[0] + 1.2, p[1] + 3.7], 0.0, 3.2);
    }
    let (hull, turret) = models::tank();
    for i in 0..3 {
        let p = [u1 - 14.0 - i as f32 * 9.0, v0 + 14.0];
        let turn = Mat4::from_rotation_y(PI);
        s.put(p, turn, &hull, None);
        s.put(
            p,
            turn * Mat4::from_translation(models::TURRET_PIVOT),
            &turret,
            None,
        );
        s.block([p[0] - 1.8, p[1] - 3.6, p[0] + 1.8, p[1] + 3.6], 0.0, 2.6);
    }

    // --- Dépôts de munitions : bunkers enterrés, ouverts au nord ; caisses dedans.
    for b in plan::BUNKERS {
        let [u0, v0, u1, v1] = b;
        let (h, t) = (plan::BUNKER_H - 1.6, 0.8);
        s.wall([u0, v0, u0 + t, v1], 0.0, h, CONCRETE);
        s.wall([u1 - t, v0, u1, v1], 0.0, h, CONCRETE);
        s.wall([u0, v1 - t, u1, v1], 0.0, h, CONCRETE);
        let (w, door) = (u1 - u0, 4.0);
        s.wall([u0, v0, u0 + (w - door) / 2.0, v0 + t], 0.0, h, CONCRETE);
        s.wall([u1 - (w - door) / 2.0, v0, u1, v0 + t], 0.0, h, CONCRETE);
        s.bx(
            [u0 - 0.4, v0 - 0.8, u1 + 0.4, v1 + 0.4],
            h,
            h + 0.6,
            CONCRETE,
        );
        s.block(b, h, plan::BUNKER_H);
        s.put(
            [(u0 + u1) / 2.0, (v0 + v1) / 2.0 + 0.4],
            xf([0.0, h + 1.1, 0.0], [0.0, PI / 4.0, 0.0], [1.0; 3]),
            &cylinder((v1 - v0) * 0.72, (v1 - v0) * 0.45, 1.0, 4),
            Some(EARTH),
        );
        s.floor(Floor::Slabs, b, PAVED_Y + 0.004);
        s.glow_box(
            [u0 + 9.0, v1 - 1.2, u0 + 11.0, v1 - 0.8],
            h - 0.3,
            h - 0.15,
            LAMP_WHITE,
        );
        for k in 0..4 {
            let p = [u0 + 2.4 + k as f32 * 1.4, v1 - 2.4];
            s.wall(
                [p[0] - 0.6, p[1] - 0.4, p[0] + 0.6, p[1] + 0.4],
                0.0,
                0.7,
                OLIVE,
            );
            s.bx(
                [p[0] - 0.62, p[1] - 0.05, p[0] + 0.62, p[1] + 0.05],
                0.0,
                0.72,
                DARK,
            );
        }
    }

    // --- Champ de tir : cibles et butte de terre.
    let [u0, v0, u1, v1] = plan::FIRING_RANGE;
    for i in 0..8 {
        let u = u0 + 20.0 + i as f32 * (u1 - u0 - 40.0) / 7.0;
        let v = v1 - 24.0 - (i % 3) as f32 * 16.0;
        s.pole([u, v], 0.0, 1.1, (0.05, 0.05), 5, TRUNK);
        s.bx([u - 0.3, v - 0.03, u + 0.3, v + 0.03], 1.0, 1.7, PALE);
        s.bx([u - 0.14, v - 0.03, u + 0.14, v + 0.03], 1.7, 2.0, PALE);
        s.bx([u - 0.1, v - 0.05, u + 0.1, v - 0.03], 1.3, 1.5, RED);
        s.bx([u - 2.0, v0 + 6.0, u + 2.0, v0 + 6.6], 0.0, 1.0, SAND);
    }
    for i in 0..16 {
        let u = u0 + (u1 - u0) * (i as f32 + 0.5) / 16.0;
        s.pole([u, v1 - 6.0], 0.0, 3.4, (11.0, 1.4), 8, EARTH);
    }
    s.block([u0, v1 - 10.0, u1, v1 - 2.0], 0.0, 3.4);

    // --- Radar sous son dôme et château d'eau. L'antenne tournante est une entité à part.
    let [u, v] = plan::RADAR;
    s.wall([u - 5.0, v - 5.0, u + 5.0, v + 5.0], 0.0, 5.0, SAND);
    s.pole([u, v], 5.0, 11.0, (1.6, 1.2), 12, STEEL);
    s.block([u - 1.4, v - 1.4, u + 1.4, v + 1.4], 5.0, 11.0);
    let dome = [u - 22.0, v + 8.0];
    s.pole(dome, 0.0, 4.0, (5.0, 5.0), 20, PALE);
    for k in 0..6 {
        let (a, b) = (PI / 2.0 * k as f32 / 6.0, PI / 2.0 * (k + 1) as f32 / 6.0);
        let (r0, r1) = (6.0 * a.cos(), 6.0 * b.cos());
        s.pole(
            dome,
            4.0 + 6.0 * a.sin(),
            4.0 + 6.0 * b.sin(),
            (r0, r1),
            20,
            WHITE,
        );
    }
    s.block(
        [dome[0] - 5.0, dome[1] - 5.0, dome[0] + 5.0, dome[1] + 5.0],
        0.0,
        9.0,
    );
    let [u, v] = plan::WATER_TOWER;
    for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        s.pole([u + a * 4.0, v + b * 4.0], 0.0, 18.0, (0.3, 0.24), 8, STEEL);
    }
    s.pole([u, v], 0.0, 18.0, (0.5, 0.5), 10, STEEL);
    s.pole([u, v], 18.0, 24.0, (6.0, 6.0), 20, PALE);
    s.pole([u, v], 24.0, 26.0, (6.0, 0.4), 20, OLIVE);
    s.pole([u, v], 20.2, 21.6, (6.05, 6.05), 20, RED);
    s.block([u - 4.4, v - 4.4, u + 4.4, v + 4.4], 0.0, 18.0);
    s.block([u - 6.0, v - 6.0, u + 6.0, v + 6.0], 18.0, 25.0);

    // --- Éclairage et protections.
    for (u, v) in [
        (60.0, 345.0),
        (208.0, 348.0),
        (380.0, 345.0),
        (536.0, 330.0),
        (292.0, 470.0),
        (60.0, 620.0),
        (418.0, 540.0),
        (320.0, 712.0),
        (180.0, 712.0),
        (100.0, 770.0),
        (480.0, 712.0),
    ] {
        s.mast(u, v, 12.0);
    }
    for (u, v) in [
        (100.0, 686.0),
        (220.0, 686.0),
        (330.0, 686.0),
        (450.0, 716.0),
        (62.0, 540.0),
    ] {
        barrier(s, u, v);
    }
}

/// Muret de protection en béton, avec des sacs de sable au pied : une couverture au combat.
fn barrier(s: &mut Site, u: f32, v: f32) {
    s.wall([u - 0.35, v - 1.8, u + 0.35, v + 1.8], 0.0, 0.9, CONCRETE);
    s.bx([u - 0.2, v - 1.8, u + 0.2, v + 1.8], 0.9, 1.15, CONCRETE);
    for k in 0..4 {
        let at = Mat4::from_rotation_translation(
            Quat::from_rotation_z(PI / 2.0),
            Vec3::new(0.65, 0.16, -1.35 + k as f32 * 0.9),
        );
        s.put([u, v], at, &cylinder(0.17, 0.17, 0.5, 8), Some(SAND));
    }
}

#[cfg(test)]
pub fn test_profile() -> AirfieldProfile {
    AirfieldProfile {
        min: [-4298.5, -1658.4],
        max: [-2898.5, -708.4],
        link: vec![[-2835.5, -927.9], [-2898.5, -958.4]],
        names: plan::Names {
            airport: "AEROPORT TEST".into(),
            base: "CAMP TEST".into(),
            avenue: "Avenue".into(),
            airlines: vec![("UN".into(), [0.1, 0.2, 0.6])],
            flights: vec!["ICI".into(), "AILLEURS".into()],
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_site_is_painted_everywhere_and_stays_in_budget() {
        let s = build(&test_profile());
        let mut tris = 0;
        for c in s.cells.values() {
            for m in [&c.solid, &c.glow] {
                assert_eq!(m.colors.len(), m.positions.len());
                assert_eq!(m.normals.len(), m.positions.len());
                tris += m.triangle_count();
            }
        }
        assert!((20_000..400_000).contains(&tris), "{tris} triangles");
        assert!(
            s.cells.len() < 60 && s.solids.len() < 900,
            "{}",
            s.solids.len()
        );
        assert!(s.lamps.len() > 20);
    }

    /// Les passages restent ouverts : entrées, hangars, dépôts, pistes, routes.
    #[test]
    fn nothing_blocks_gates_hangars_or_runways() {
        let p = test_profile();
        let s = build(&p);
        let free = |u: f32, v: f32| {
            let [x, z] = p.at([u, v]);
            let hit = s.solids.iter().find(|b| {
                b.min.y < 1.5 && x > b.min.x && x < b.max.x && z > b.min.z && z < b.max.z
            });
            assert!(hit.is_none(), "bloqué en ({u}, {v}) : {hit:?}");
        };
        for i in 0..200 {
            let t = i as f32 / 200.0;
            free(plan::RUNWAY[0] + 1240.0 * t, 112.0);
            free(plan::TAXIWAY[0] + 1240.0 * t, 215.0);
            free(600.0 + 790.0 * t, plan::AVENUE_V);
            free(1210.0, 230.0 + 465.0 * t);
            free(550.0 + 40.0 * t, plan::GATE_V);
        }
        for b in plan::BASE_HANGARS.into_iter().chain(plan::CIVIL_HANGARS) {
            for k in 0..10 {
                free((b[0] + b[2]) / 2.0, b[1] - 3.0 + k as f32 * 3.0);
            }
        }
        for b in plan::BUNKERS {
            for k in 0..12 {
                free((b[0] + b[2]) / 2.0 + 1.0, b[1] - 2.0 + k as f32);
            }
        }
        for u in [plan::TAXI_GATE[0] + 5.0, 300.0, plan::TAXI_GATE[1] - 5.0] {
            free(u, plan::BASE[1]);
        }
    }
}
