//! Assemblage d'une voiture à un niveau de détail (`build_car`) : coque, faces avant et arrière
//! (`face`), flancs et toit (`trim`), puis ici l'habitacle, l'équipement de la police et du taxi,
//! et la caisse du camion.
//!
//! Port, très simplifié, de `src/vehicles/details.js` (`buildCar`, `addLamps`, `addFascia`,
//! habitacle) du dépôt `pattssun/GTA-Times-Square` (MIT, voir `assets/CREDITS.md`).

use bevy::math::{Mat4, Vec3};

use super::loft::{BodyMesh, Door, Kit, Slot};
use super::mesh::{Point, append, cuboid, cylinder, pod, quad, sheet, torus, tube, vert};
use super::spec::{BodySpec, Equipment, Face, Style};
use super::wheel::{WheelMesh, WheelMount, build_wheel, wheel_mounts};
use crate::map::MeshData;
use crate::map::shops::glyph;

/// Une voiture complète, prête à devenir des entités.
pub struct Car {
    pub body: BodyMesh,
    /// Les deux portes avant (niveau 2 seulement ; sinon elles sont dans la coque).
    pub doors: Vec<Door>,
    pub wheel: WheelMesh,
    pub mounts: [WheelMount; 4],
}

/// Côté du volant et du siège conducteur (x > 0 dans la fiche = gauche une fois la voiture
/// retournée vers -Z).
const DRIVER_X: f32 = 0.37;

/// Milieu des sièges avant, le long de la voiture : à portée de bras du volant, qui est à 62 cm
/// derrière le bas du pare-brise.
fn front_seat_z(s: &BodySpec) -> f64 {
    s.cowl_z as f64 - 0.83
}

/// Hauteur du centre de l'assise des sièges avant.
fn seat_y(s: &BodySpec) -> f32 {
    s.ground_clearance + 0.12 + 0.2
}

/// Place du conducteur dans le repère de la fiche (avant +Z) : son bassin, posé sur le siège avant
/// gauche contre le dossier, et la hauteur intérieure du toit au-dessus de sa tête.
pub fn driver_seat(spec: &BodySpec) -> (Vec3, f32) {
    let kit = Kit::build(spec, 0);
    // bassin : 10 cm au-dessus du coussin (épais de 14 cm), 12 cm devant le milieu du siège
    let z = front_seat_z(spec) - 0.12;
    let hip = Vec3::new(DRIVER_X, seat_y(spec) + 0.07 + 0.1, z as f32);
    // toit le plus bas sur la longueur de la tête, moins l'épaisseur de la tôle et du ciel de toit
    let roof = [-0.12, 0.0, 0.12]
        .map(|dz| kit.c.centre(z + dz))
        .into_iter()
        .fold(f64::INFINITY, f64::min) as f32
        - 0.05;
    (hip, roof)
}

const DASH: [f32; 3] = [0.075, 0.075, 0.08];
const FLOOR: [f32; 3] = [0.07, 0.065, 0.06];
const BLACK: [f32; 3] = [0.03, 0.03, 0.033];
const SCREEN: [f32; 3] = [0.10, 0.26, 0.38];
/// Lettres de la livrée de police : foncées sur les portes blanches, claires sur le capot noir.
const NAVY: [f32; 3] = [0.02, 0.05, 0.20];
const WHITE: [f32; 3] = [0.92, 0.92, 0.95];

/// Couleurs des sièges : assise et dossier, puis bourrelets.
fn upholstery(face: Face) -> [[f32; 3]; 2] {
    match face {
        Face::Classic => [[0.20, 0.165, 0.13], [0.13, 0.105, 0.085]],
        Face::Small => [[0.13, 0.15, 0.18], [0.07, 0.075, 0.085]],
        Face::Luxe => [[0.36, 0.23, 0.13], [0.27, 0.165, 0.09]],
        Face::Sport => [[0.05, 0.05, 0.055], [0.42, 0.03, 0.03]],
        Face::Work => [[0.09, 0.095, 0.10], [0.06, 0.06, 0.065]],
    }
}

/// Dessine `text` en police pixel sur une surface : `at(u, v)` donne le point à `u` m à droite et
/// `v` m au-dessus du milieu du texte, vu par le lecteur.
fn letters(
    m: &mut MeshData,
    text: &str,
    cell: f32,
    color: [f32; 3],
    at: impl Fn(f32, f32) -> Point,
) {
    let n = text.chars().count() as f32;
    let left = -(n * 6.0 - 1.0) * cell / 2.0;
    for (i, c) in text.chars().enumerate() {
        for (row, bits) in glyph(c).into_iter().enumerate() {
            let lit = |col: u32| col < 5 && bits >> (4 - col) & 1 == 1;
            let mut col = 0;
            while col < 5 {
                if !lit(col) {
                    col += 1;
                    continue;
                }
                // une suite de pixels allumés fait une seule plaque
                let from = col;
                while lit(col) {
                    col += 1;
                }
                let u = |k: u32| left + (i as f32 * 6.0 + k as f32) * cell;
                let top = (3.5 - row as f32) * cell;
                let line = |v: f32| (from..=col).map(|k| at(u(k), v)).collect::<Vec<_>>();
                sheet(m, &[line(top), line(top - cell)], false);
            }
        }
    }
    m.colors
        .resize(m.positions.len(), [color[0], color[1], color[2], 1.0]);
}

impl Kit<'_> {
    fn add_equipment(&mut self) {
        let s = self.c.s;
        let z_mid = (s.windscreen_top_z + s.roof_end_z) / 2.0;
        let y = self.c.centre(z_mid as f64) as f32;
        let on_roof = |x: f32, h: f32| Mat4::from_translation(Vec3::new(x, y + h, z_mid));
        match s.equipment {
            Equipment::Police => {
                self.add_light_bar(on_roof);
                self.add_police_text();
                self.add_push_bar();
            }
            Equipment::Taxi => {
                let base = cuboid(0.34, 0.03, 0.16);
                append(
                    &mut self.body[Slot::Matte],
                    &base,
                    on_roof(0.0, 0.015),
                    None,
                );
                let sign = match self.c.lvl {
                    0 => cuboid(0.54, 0.15, 0.19),
                    lvl => pod([0.27, 0.075, 0.095], 0.3, 4 * lvl),
                };
                append(
                    &mut self.body[Slot::TaxiSign],
                    &sign,
                    on_roof(0.0, 0.10),
                    None,
                );
                if self.c.lvl > 0 {
                    for dir in [1.0_f32, -1.0] {
                        let at = |u: f32, v: f32| {
                            let p = Vec3::new(u * dir, y + 0.10 + v, z_mid + dir * 0.097);
                            (p, Vec3::Z * dir)
                        };
                        let mut text = MeshData::default();
                        letters(&mut text, "TAXI", 0.0145, BLACK, at);
                        text.colors.clear();
                        append(&mut self.body[Slot::Matte], &text, Mat4::IDENTITY, None);
                    }
                }
            }
            Equipment::None => {}
        }
    }

    /// Rampe de toit : socle, deux coques colorées, projecteur au milieu, pieds.
    fn add_light_bar(&mut self, on_roof: impl Fn(f32, f32) -> Mat4) {
        // de loin, de simples boîtes
        let block = |r: [f32; 3], e: f32| match self.c.lvl {
            0 => cuboid(r[0] * 2.0, r[1] * 2.0, r[2] * 2.0),
            lvl => pod(r, e, 4 * lvl),
        };
        let base = block([0.60, 0.022, 0.16], 0.3);
        append(
            &mut self.body[Slot::Matte],
            &base,
            on_roof(0.0, 0.035),
            None,
        );
        let half = block([0.255, 0.055, 0.14], 0.35);
        append(
            &mut self.body[Slot::SirenRed],
            &half,
            on_roof(0.33, 0.095),
            None,
        );
        append(
            &mut self.body[Slot::SirenBlue],
            &half,
            on_roof(-0.33, 0.095),
            None,
        );
        let middle = block([0.07, 0.048, 0.12], 0.35);
        append(
            &mut self.body[Slot::Chrome],
            &middle,
            on_roof(0.0, 0.092),
            None,
        );
        for x in [-0.52, 0.52] {
            let foot = cuboid(0.05, 0.05, 0.12);
            append(&mut self.body[Slot::Matte], &foot, on_roof(x, 0.01), None);
        }
    }

    /// « POLICE » sur les portes avant, le capot et le coffre (livrée générique, sans logo).
    fn add_police_text(&mut self) {
        let c = &self.c;
        let s = c.s;
        let zc = (s.b_pillar_z as f64 + c.door_front()) / 2.0;
        let ym = self.surf(zc, c.j_c0 as f64 + c.ns as f64 * 0.42, 1.0).y;
        let lift = [0.012, 0.006, 0.0025][c.lvl];
        let apart = !self.doors.is_empty();
        for (si, side) in [1.0_f64, -1.0].into_iter().enumerate() {
            let mut text = MeshData::default();
            // vu de l'extérieur, la droite est vers l'arrière à gauche de la voiture, et inversement
            letters(&mut text, "POLICE", 0.0245, NAVY, |u, v| {
                let z = zc - side * f64::from(u);
                let row = self.row_at_y(z, f64::from(ym + v));
                let (p, n) = (self.surf(z, row, side), self.surf_n(z, row, side));
                (p + n * lift, n)
            });
            let to = if apart {
                &mut self.doors[si].mesh[Slot::Decal]
            } else {
                &mut self.body[Slot::Decal]
            };
            append(to, &text, Mat4::IDENTITY, None);
        }
        let hood = (s.cowl_z as f64 + self.c.zf) / 2.0 + 0.10;
        let deck = (s.rear_window_base_z as f64 + self.c.zr) / 2.0;
        for (z0, dir) in [(hood, 1.0), (deck, -1.0)] {
            let mut text = MeshData::default();
            letters(&mut text, "POLICE", 0.026, WHITE, |u, v| {
                let (p, n) = self.above(z0 - dir * f64::from(v), dir * f64::from(u));
                (p + n * lift, n)
            });
            append(&mut self.body[Slot::Decal], &text, Mat4::IDENTITY, None);
        }
    }

    /// Pare-buffle devant la calandre et antennes sur le coffre.
    fn add_push_bar(&mut self) {
        if self.c.lvl == 0 {
            return;
        }
        let cap = self.cap(1.0);
        let (y0, y1) = (cap.y_bot as f32 + 0.02, cap.y_belt as f32 - 0.04);
        let z = self.c.s.z_front();
        let m = &mut self.body[Slot::Matte];
        for x in [-0.30_f32, 0.30] {
            let post = pod([0.022, (y1 - y0) / 2.0, 0.035], 0.4, 4);
            append(
                m,
                &post,
                Mat4::from_translation(Vec3::new(x, (y0 + y1) / 2.0, z + 0.045)),
                None,
            );
        }
        for t in [0.15_f32, 0.80] {
            let y = y0 + (y1 - y0) * t;
            let bend = [-0.62_f32, -0.44, 0.44, 0.62]
                .map(|x| Vec3::new(x, y, z + if x.abs() > 0.5 { -0.05 } else { 0.05 }));
            tube(m, &bend, 0.02, 8);
        }
        let z = f64::from(self.c.s.rear_window_base_z) - 0.12;
        for x in [-0.45, 0.45] {
            let (p, _) = self.above(z, x);
            let mast = [p, p + Vec3::new(0.0, 0.55, -0.10)];
            tube(&mut self.body[Slot::Matte], &mast, 0.004, 4);
        }
    }

    // ---- habitacle ------------------------------------------------------------------------------
    fn add_interior(&mut self) {
        if self.c.lvl == 0 {
            return;
        }
        let c = &self.c;
        let s = c.s;
        let hi = c.lvl == 2;
        let seg = if hi { 7 } else { 3 };
        let w2 = c.w2 as f32;
        let (cowl, rw) = (s.cowl_z, s.rear_window_base_z);
        let floor_y = s.ground_clearance + 0.12;
        let belt = c.belt(cowl as f64) as f32;
        let [seat, bolster] = upholstery(s.face);
        let mut m = MeshData::default();
        let mut put =
            |mesh: &MeshData, mat: Mat4, col: [f32; 3]| append(&mut m, mesh, mat, Some(col));
        let to = |x: f32, y: f32, z: f32| Mat4::from_translation(Vec3::new(x, y, z));
        // plancher, du fond de l'habitacle au tableau de bord
        put(
            &cuboid((w2 - 0.2) * 2.0, 0.03, cowl - rw),
            to(0.0, floor_y, (cowl + rw) / 2.0),
            FLOOR,
        );
        // tableau de bord : planche arrondie, bandeau, casquette des compteurs, écran, aérateurs
        let dash_z = cowl - 0.30;
        put(
            &pod([w2 - 0.14, 0.13, 0.22], 0.35, seg + 2),
            to(0.0, belt - 0.15, dash_z),
            DASH,
        );
        put(
            &cuboid((w2 - 0.2) * 1.9, 0.035, 0.02),
            to(0.0, belt - 0.16, dash_z - 0.215),
            bolster,
        );
        put(
            &pod([0.17, 0.06, 0.10], 0.6, seg),
            to(DRIVER_X, belt + 0.0, dash_z - 0.10),
            BLACK,
        );
        put(
            &cuboid(0.24, 0.07, 0.01),
            to(DRIVER_X, belt - 0.015, dash_z - 0.205),
            SCREEN,
        );
        put(
            &cuboid(0.27, 0.16, 0.02),
            to(0.0, belt - 0.02, dash_z - 0.215),
            BLACK,
        );
        put(
            &cuboid(0.245, 0.135, 0.006),
            to(0.0, belt - 0.02, dash_z - 0.229),
            SCREEN,
        );
        if hi {
            for x in [-0.62_f32, -0.20, 0.20, 0.62] {
                put(
                    &cuboid(0.12, 0.05, 0.012),
                    to(x, belt - 0.12, dash_z - 0.222),
                    BLACK,
                );
            }
        }
        // volant (côté gauche, x > 0) : jante, moyeu, trois branches, colonne
        let (zw, yw) = (cowl - 0.62, belt + 0.01);
        // Le haut du volant part vers l'avant (+Z) : sa face regarde le conducteur.
        let wheel = to(DRIVER_X, yw, zw) * Mat4::from_rotation_x(0.55);
        let ring = torus(
            0.175,
            0.015,
            if hi { 28 } else { 14 },
            if hi { 8 } else { 5 },
        );
        put(&ring, wheel, BLACK);
        put(
            &pod([0.058, 0.052, 0.024], 0.6, seg),
            wheel,
            [0.05, 0.05, 0.055],
        );
        for a in [0.0_f32, std::f32::consts::PI, -std::f32::consts::FRAC_PI_2] {
            let arm = Mat4::from_rotation_z(a) * to(0.11, 0.0, 0.0);
            put(
                &cuboid(0.12, 0.028, 0.012),
                wheel * arm,
                [0.09, 0.09, 0.095],
            );
        }
        let column = to(DRIVER_X, yw - 0.1, zw + 0.12) * Mat4::from_rotation_x(-0.9);
        put(&cylinder(0.025, 0.025, 0.3, 8), column, BLACK);
        // sièges avant : coussin, dossier, bourrelets, appuie-tête
        let zs = front_seat_z(s) as f32;
        let y = seat_y(s);
        // Dossiers penchés vers l'arrière (-Z).
        let lean = Mat4::from_rotation_x(-0.18);
        let cushion = pod([0.245, 0.075, 0.26], 0.45, seg);
        let back = pod([0.235, 0.31, 0.065], 0.45, seg);
        let rest = pod([0.125, 0.085, 0.05], 0.55, seg);
        let side = pod([0.04, 0.27, 0.075], 0.5, seg.min(5));
        let wing = pod([0.04, 0.06, 0.24], 0.5, seg.min(5));
        // un dossier tient sous le toit : on le tasse dans les voitures basses
        let squash = |z: f32| ((c.centre(z as f64) as f32 - 0.05 - y) / 0.86).clamp(0.5, 1.0);
        let k = squash(zs - 0.40);
        let short = Mat4::from_scale(Vec3::new(1.0, k, 1.0));
        for x in [DRIVER_X, -DRIVER_X] {
            put(&cushion, to(x, y, zs), seat);
            let back_at = to(x, y + 0.33 * k, zs - 0.27) * short * lean;
            put(&back, back_at, seat);
            put(&rest, back_at * to(0.0, 0.42, -0.005), bolster);
            for dx in [-0.225_f32, 0.225] {
                put(&side, back_at * to(dx, -0.03, 0.03), bolster);
                put(&wing, to(x + dx, y + 0.045, zs), bolster);
            }
            if hi {
                for dx in [-0.05_f32, 0.05] {
                    put(
                        &cuboid(0.012, 0.12, 0.012),
                        back_at * to(dx, 0.33, 0.0),
                        [0.5, 0.5, 0.52],
                    );
                }
            }
        }
        // console centrale, levier de vitesses et frein à main
        put(
            &cuboid(0.20, 0.24, 0.95),
            to(0.0, floor_y + 0.13, zs + 0.18),
            DASH,
        );
        put(
            &pod([0.09, 0.05, 0.17], 0.45, seg),
            to(0.0, floor_y + 0.29, zs - 0.12),
            bolster,
        );
        put(
            &cylinder(0.010, 0.008, 0.13, 6),
            to(0.0, floor_y + 0.31, zs + 0.32),
            [0.4, 0.4, 0.42],
        );
        put(
            &pod([0.024, 0.026, 0.024], 1.0, 4),
            to(0.0, floor_y + 0.385, zs + 0.32),
            BLACK,
        );
        // rétroviseur intérieur, pendu au pavillon
        let top = c.centre(s.windscreen_top_z as f64 + 0.08) as f32;
        put(
            &pod([0.12, 0.036, 0.018], 0.5, seg),
            to(0.0, top - 0.12, s.windscreen_top_z + 0.04),
            BLACK,
        );
        // banquette arrière et ses appuie-tête
        if !matches!(s.style, Style::Truck | Style::Van) {
            let zb = (zs - 0.85).max(rw + 0.35);
            let half = w2 - 0.2;
            put(&pod([half, 0.075, 0.26], 0.3, seg), to(0.0, y, zb), seat);
            let k = squash(zb - 0.36);
            let short = Mat4::from_scale(Vec3::new(1.0, k, 1.0));
            let back_at = to(0.0, y + 0.30 * k, zb - 0.27) * short * lean;
            put(&pod([half, 0.27, 0.065], 0.3, seg), back_at, seat);
            for x in [-0.40_f32, 0.40] {
                put(&rest, back_at * to(x, 0.32, -0.01), bolster);
            }
        }
        // le maillage a ses couleurs par sommet : on le joint à celui de la coque
        append(&mut self.body[Slot::Interior], &m, Mat4::IDENTITY, None);
    }

    // ---- caisse du camion -----------------------------------------------------------------------
    pub(super) fn add_cargo(&mut self) {
        let s = self.c.s;
        let Some(cargo) = s.cargo else {
            return;
        };
        let zr = s.z_rear() as f64;
        let z1 = zr + cargo.length as f64;
        let hw = cargo.width as f64 / 2.0;
        let (y0, y1) = (cargo.floor as f64, cargo.top as f64);
        let face = |m: &mut MeshData, p: [[f64; 3]; 4], n: [f64; 3]| {
            let ids: Vec<u32> = p.iter().map(|q| vert(m, *q, n)).collect();
            quad(m, ids[0], ids[1], ids[2], ids[3]);
        };
        let p = |x: f64, y: f64, z: f64| [x, y, z];
        let m = &mut self.body[Slot::Paint];
        face(
            m,
            [p(hw, y0, z1), p(hw, y0, zr), p(hw, y1, zr), p(hw, y1, z1)],
            [1.0, 0.0, 0.0],
        );
        face(
            m,
            [
                p(-hw, y0, zr),
                p(-hw, y0, z1),
                p(-hw, y1, z1),
                p(-hw, y1, zr),
            ],
            [-1.0, 0.0, 0.0],
        );
        face(
            m,
            [p(-hw, y1, z1), p(hw, y1, z1), p(hw, y1, zr), p(-hw, y1, zr)],
            [0.0, 1.0, 0.0],
        );
        face(
            m,
            [p(-hw, y1, z1), p(-hw, y0, z1), p(hw, y0, z1), p(hw, y1, z1)],
            [0.0, 0.0, 1.0],
        );
        face(
            m,
            [p(hw, y1, zr), p(hw, y0, zr), p(-hw, y0, zr), p(-hw, y1, zr)],
            [0.0, 0.0, -1.0],
        );
        face(
            &mut self.body[Slot::Trim],
            [p(-hw, y0, zr), p(hw, y0, zr), p(hw, y0, z1), p(-hw, y0, z1)],
            [0.0, -1.0, 0.0],
        );
        let zb = zr - 0.004;
        face(
            &mut self.body[Slot::Trim],
            [
                p(hw, y0 + 0.05, zb),
                p(hw, y0, zb),
                p(-hw, y0, zb),
                p(-hw, y0 + 0.05, zb),
            ],
            [0.0, 0.0, -1.0],
        );
        for sx in [1.0, -1.0] {
            let (xa, xb) = (sx * (hw - 0.05), sx * (hw - 0.3));
            let (ya, yb) = (y0 + 0.2, y0 + 0.5);
            face(
                &mut self.body[Slot::Lens],
                [p(xa, yb, zb), p(xa, ya, zb), p(xb, ya, zb), p(xb, yb, zb)],
                [0.0, 0.0, -1.0],
            );
            let zb2 = zb - 0.003;
            face(
                &mut self.body[Slot::Tail],
                [
                    p(xa - sx * 0.02, ya + 0.2, zb2),
                    p(xa - sx * 0.02, ya + 0.04, zb2),
                    p(xb + sx * 0.02, ya + 0.04, zb2),
                    p(xb + sx * 0.02, ya + 0.2, zb2),
                ],
                [0.0, 0.0, -1.0],
            );
        }
    }
}

impl Kit<'_> {
    /// Équipement du camion : cornières et portes de la caisse, réservoir, barres latérales,
    /// bavettes, déflecteur de cabine.
    fn add_truck_gear(&mut self) {
        let s = self.c.s;
        let Some(cargo) = s.cargo else { return };
        let zr = s.z_rear();
        let z1 = zr + cargo.length;
        let hw = cargo.width / 2.0;
        let (y0, y1) = (cargo.floor, cargo.top);
        // déflecteur, du toit de la cabine au haut de la caisse
        let roof = self.c.centre(s.roof_peak_z as f64) as f32;
        let (za, zb) = (s.windscreen_top_z - 0.15, z1 + 0.05);
        if y1 > roof + 0.1 && za > zb {
            let half = s.width / 2.0 * 0.78;
            let curve = |k: usize| {
                let u = k as f32 / 8.0;
                (
                    za + (zb - za) * u,
                    roof - 0.03 + (y1 - roof) * (u * (2.0 - u)),
                )
            };
            let row = |x: f32| -> Vec<Point> {
                (0..=8)
                    .map(|k| {
                        let (z, y) = curve(k);
                        (Vec3::new(x, y, z), Vec3::new(0.0, 0.8, 0.6))
                    })
                    .collect()
            };
            sheet(&mut self.body[Slot::Paint], &[row(-half), row(half)], false);
            for x in [-half, half] {
                let n = Vec3::X * x.signum();
                let up: Vec<Point> = row(x).into_iter().map(|(p, _)| (p, n)).collect();
                let low = up
                    .iter()
                    .map(|(p, _)| (Vec3::new(p.x, roof - 0.08, p.z), n))
                    .collect();
                sheet(&mut self.body[Slot::Paint], &[up, low], false);
            }
        }
        if self.c.lvl == 0 {
            return;
        }
        let (ym, zm) = ((y0 + y1) / 2.0, (zr + z1) / 2.0);
        let hi = self.c.lvl == 2;
        let to = |x: f32, y: f32, z: f32| Mat4::from_translation(Vec3::new(x, y, z));
        let chrome = &mut self.body[Slot::Chrome];
        for x in [-hw, hw] {
            // cornières verticales et longerons
            for z in [zr + 0.03, z1 - 0.03] {
                append(chrome, &cuboid(0.03, y1 - y0, 0.07), to(x, ym, z), None);
            }
            for y in [y0 + 0.04, y1 - 0.03] {
                append(
                    chrome,
                    &cuboid(0.03, 0.07, cargo.length),
                    to(x, y, zm),
                    None,
                );
            }
            // nervures des flancs
            let n = if hi { (cargo.length / 0.5) as usize } else { 0 };
            for k in 1..n {
                let z = zr + cargo.length * k as f32 / n as f32;
                append(
                    chrome,
                    &cuboid(0.018, y1 - y0 - 0.16, 0.035),
                    to(x, ym, z),
                    None,
                );
            }
        }
        // portes arrière : barres de verrouillage et charnières
        for x in [-0.42_f32, -0.10, 0.10, 0.42] {
            append(
                chrome,
                &cuboid(0.025, y1 - y0 - 0.12, 0.025),
                to(x, ym, zr - 0.02),
                None,
            );
        }
        for (x, k) in [-1.0_f32, 1.0]
            .into_iter()
            .flat_map(|x| [0.2, 0.5, 0.8].map(|k| (x, k)))
        {
            let at = to(x * (hw - 0.07), y0 + (y1 - y0) * k, zr - 0.012);
            append(chrome, &cuboid(0.14, 0.05, 0.02), at, None);
        }
        // réservoir sous la caisse, à gauche
        let (zfa, zra) = s.axles();
        let r = s.wheel_radius;
        let (from, end) = (zra + r + 0.35, zfa - r - 0.35);
        let tank = Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let at = to(hw - 0.36, r + 0.15, end - 0.55);
        append(
            chrome,
            &cylinder(0.26, 0.26, 0.95, if hi { 20 } else { 10 }),
            at * tank,
            None,
        );
        let matte = &mut self.body[Slot::Matte];
        append(
            matte,
            &cuboid(0.012, y1 - y0 - 0.04, 0.012),
            to(0.0, ym, zr - 0.006),
            None,
        );
        for x in [-hw + 0.03, hw - 0.03] {
            // barres anti-encastrement
            for y in [r, r + 0.24] {
                append(
                    matte,
                    &cuboid(0.03, 0.08, end - from),
                    to(x, y, (from + end) / 2.0),
                    None,
                );
            }
            append(
                matte,
                &cuboid(0.34, 0.46, 0.015),
                to(x * 0.86, r + 0.10, zra - r - 0.16),
                None,
            );
        }
        append(
            matte,
            &cuboid(hw * 1.8, 0.10, 0.06),
            to(0.0, r + 0.02, zr + 0.06),
            None,
        );
        // feux de gabarit, éteints
        for x in [-hw + 0.12, 0.0, hw - 0.12] {
            append(
                &mut self.body[Slot::Lens],
                &cuboid(0.09, 0.03, 0.02),
                to(x, y1 - 0.05, zr - 0.012),
                None,
            );
        }
    }
}

/// Assemble une voiture : coque, portes, détails, habitacle, roues.
pub fn build_car(spec: &BodySpec, lvl: usize) -> Car {
    let lvl = lvl.min(2);
    let mut kit = Kit::build(spec, lvl);
    kit.add_front();
    kit.add_rear();
    kit.add_sides();
    kit.add_equipment();
    kit.add_interior();
    kit.add_cargo();
    kit.add_truck_gear();
    let Kit { body, doors, .. } = kit;
    Car {
        body,
        doors,
        wheel: build_wheel(spec, lvl),
        mounts: wheel_mounts(spec),
    }
}
