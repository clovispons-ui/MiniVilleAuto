//! Tout ce qui se pose sur la coque (P59) : feux, calandre, plaques, échappements, rétroviseurs,
//! poignées, essuie-glaces, habitacle, gyrophare de la police, enseigne du taxi, caisse du
//! camion. `build_car` assemble un type de voiture à un niveau de détail.
//!
//! Port, très simplifié, de `src/vehicles/details.js` (`buildCar`, `addLamps`, `addFascia`,
//! habitacle) du dépôt `pattssun/GTA-Times-Square` (MIT, voir `assets/CREDITS.md`).

use bevy::math::{Mat4, Vec3};

use super::loft::{BodyMesh, Door, Kit, Slot};
use super::mesh::{append, cuboid, cylinder, quad, torus, vert, vert_uv};
use super::spec::{BodySpec, Equipment, Style};
use super::wheel::{WheelMesh, WheelMount, build_wheel, wheel_mounts};
use crate::map::MeshData;

/// Une voiture complète, prête à devenir des entités.
pub struct Car {
    pub body: BodyMesh,
    /// Les deux portes avant (niveau 2 seulement ; sinon elles sont dans la coque).
    pub doors: Vec<Door>,
    pub wheel: WheelMesh,
    pub mounts: [WheelMount; 4],
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Côté du volant et du siège conducteur (x > 0 dans la fiche = gauche une fois la voiture
/// retournée vers -Z).
const DRIVER_X: f32 = 0.37;

/// Milieu des sièges avant, le long de la voiture.
fn front_seat_z(s: &BodySpec) -> f64 {
    lerp(s.b_pillar_z as f64, s.cowl_z as f64, 0.38)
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

const FELT: [f32; 3] = [0.2, 0.165, 0.13];
const DASH: [f32; 3] = [0.075, 0.075, 0.08];
const FLOOR: [f32; 3] = [0.07, 0.065, 0.06];

impl<'a> Kit<'a> {
    /// Une plaque posée sur la coque : `z0 < z1`, rangées fractionnaires `r0` à `r1`, décollée de
    /// `off` le long de la normale.
    #[allow(clippy::too_many_arguments)]
    fn patch(
        &self,
        m: &mut MeshData,
        z0: f64,
        z1: f64,
        r0: f64,
        r1: f64,
        nz: usize,
        nr: usize,
        off: f64,
        side: f64,
    ) {
        let mut ids = Vec::new();
        for a in 0..=nz {
            let z = lerp(z0, z1, a as f64 / nz as f64);
            for b in 0..=nr {
                let r = lerp(r0, r1, b as f64 / nr as f64);
                let p = self.surf(z, r, side);
                let n = self.surf_n(z, r, side);
                let q = p + n * off as f32;
                ids.push(vert(
                    m,
                    [q.x as f64, q.y as f64, q.z as f64],
                    [n.x as f64, n.y as f64, n.z as f64],
                ));
            }
        }
        for a in 0..nz {
            for b in 0..nr {
                let i0 = a * (nr + 1) + b;
                let (i1, i2, i3) = (i0 + 1, i0 + nr + 1, i0 + nr + 2);
                if side > 0.0 {
                    quad(m, ids[i0], ids[i1], ids[i3], ids[i2]);
                } else {
                    quad(m, ids[i0], ids[i2], ids[i3], ids[i1]);
                }
            }
        }
    }

    /// Une plaque sur la façade (`end` = +1 avant, -1 arrière), `x0 < x1`, `y0 < y1`.
    #[allow(clippy::too_many_arguments)]
    fn cap_patch(
        &self,
        m: &mut MeshData,
        end: f64,
        x0: f64,
        x1: f64,
        y0: f64,
        y1: f64,
        nx: usize,
        ny: usize,
        off: f64,
        uv: bool,
    ) {
        let cap = self.cap(end);
        let lvl = self.c.lvl;
        let nx = nx.max(((x1 - x0) / [0.3, 0.16, 0.085][lvl]).ceil() as usize);
        let ny = ny.max(((y1 - y0) / [0.12, 0.06, 0.035][lvl]).ceil() as usize);
        let off = off * [3.0, 2.0, 1.4][lvl];
        let mut ids = Vec::new();
        for a in 0..=nx {
            for b in 0..=ny {
                let x = lerp(x0, x1, a as f64 / nx as f64);
                let y = lerp(y0, y1, b as f64 / ny as f64);
                let n = cap.n_at(x, y);
                let p = [x, y, cap.z_at(x, y) + end * off];
                let (u, w) = (a as f32 / nx as f32, b as f32 / ny as f32);
                let uvs = [if end > 0.0 { u } else { 1.0 - u }, w];
                ids.push(if uv {
                    vert_uv(m, p, n, uvs)
                } else {
                    vert(m, p, n)
                });
            }
        }
        for a in 0..nx {
            for b in 0..ny {
                let i0 = a * (ny + 1) + b;
                let (i1, i2, i3) = (i0 + 1, i0 + ny + 1, i0 + ny + 2);
                if end > 0.0 {
                    quad(m, ids[i0], ids[i2], ids[i3], ids[i1]);
                } else {
                    quad(m, ids[i0], ids[i1], ids[i3], ids[i2]);
                }
            }
        }
    }

    /// Un disque légèrement bombé sur la façade, en éventail.
    #[allow(clippy::too_many_arguments)]
    fn cap_disc(
        &self,
        m: &mut MeshData,
        end: f64,
        cx: f64,
        cy: f64,
        r: f64,
        seg: usize,
        off: f64,
        dome: f64,
    ) {
        let cap = self.cap(end);
        let off = off * [3.0, 2.0, 1.4][self.c.lvl];
        let n0 = cap.n_at(cx, cy);
        let centre = vert(m, [cx, cy, cap.z_at(cx, cy) + end * (off + dome)], n0);
        let mut ring = Vec::new();
        for b in 0..seg {
            let a = b as f64 / seg as f64 * std::f64::consts::TAU;
            let (ca, sa) = (a.cos(), a.sin());
            let (x, y) = (cx + ca * r, cy + sa * r);
            let mut n = Vec3::new(
                cap.n_at(x, y)[0] as f32,
                cap.n_at(x, y)[1] as f32,
                cap.n_at(x, y)[2] as f32,
            );
            n += Vec3::new(
                (ca * 2.0 * dome / r) as f32,
                (sa * 2.0 * dome / r) as f32,
                0.0,
            );
            let n = n.normalize();
            ring.push(vert(
                m,
                [x, y, cap.z_at(x, y) + end * off],
                [n.x as f64, n.y as f64, n.z as f64],
            ));
        }
        for b in 0..seg {
            let (p0, p1) = (ring[b], ring[(b + 1) % seg]);
            if end > 0.0 {
                quad(m, centre, p1, p0, p0);
            } else {
                quad(m, centre, p0, p1, p1);
            }
        }
    }

    /// Ruban qui suit la surface entre deux points (traits de porte, essuie-glaces).
    #[allow(clippy::too_many_arguments)]
    fn ribbon(
        &self,
        m: &mut MeshData,
        a: (f64, f64),
        b: (f64, f64),
        n: usize,
        side: f64,
        hw: f64,
        lift: f64,
    ) {
        let pts: Vec<(Vec3, Vec3)> = (0..=n)
            .map(|k| {
                let t = k as f64 / n as f64;
                let (z, r) = (lerp(a.0, b.0, t), lerp(a.1, b.1, t));
                (self.surf(z, r, side), self.surf_n(z, r, side))
            })
            .collect();
        let mut ids = Vec::new();
        for k in 0..pts.len() {
            let p0 = pts[k.saturating_sub(1)].0;
            let p1 = pts[(k + 1).min(pts.len() - 1)].0;
            let (p, nn) = pts[k];
            let t = (p1 - p0).normalize_or_zero();
            let bn = nn.cross(t).normalize_or_zero();
            for sgn in [-1.0_f32, 1.0] {
                let q = p + bn * (sgn * hw as f32) + nn * lift as f32;
                ids.push(vert(
                    m,
                    [q.x as f64, q.y as f64, q.z as f64],
                    [nn.x as f64, nn.y as f64, nn.z as f64],
                ));
            }
        }
        for k in 0..pts.len() - 1 {
            quad(
                m,
                ids[k * 2],
                ids[k * 2 + 2],
                ids[k * 2 + 3],
                ids[k * 2 + 1],
            );
        }
    }

    // ---- feux ---------------------------------------------------------------------------------
    fn add_lamps(&mut self) {
        let lvl = self.c.lvl;
        let seg = [6, 10, 20][lvl];
        let (zf, zr) = (self.c.s.z_front() as f64, self.c.s.z_rear() as f64);
        // avant
        for sx in [1.0_f64, -1.0] {
            let cap = self.cap(1.0);
            let y0 = lerp(cap.y_bot, cap.y_belt, 0.5);
            let y1 = lerp(cap.y_bot, cap.y_belt, 0.86);
            let xo = cap.xe(lerp(y0, y1, 0.5)) - 0.03;
            let xi = xo - 0.3;
            let (a, b) = if sx > 0.0 { (xi, xo) } else { (-xo, -xi) };
            let er = (0.056_f64).min((y1 - y0) * 0.37);
            let cy = lerp(y0, y1, 0.46);
            let mut head = MeshData::default();
            let mut chrome = MeshData::default();
            for cx in [xo - er - 0.016, xo - er * 3.25 - 0.016] {
                self.cap_disc(&mut chrome, 1.0, sx * cx, cy, er, seg, 0.0054, 0.0);
                self.cap_disc(&mut head, 1.0, sx * cx, cy, er * 0.86, seg, 0.006, er * 0.3);
            }
            let mut drl = MeshData::default();
            self.cap_patch(
                &mut drl,
                1.0,
                a + 0.012 * sx.signum().abs() * 0.0 + if sx > 0.0 { 0.012 } else { 0.0 },
                b - if sx > 0.0 { 0.0 } else { 0.012 },
                lerp(y0, y1, 0.84),
                lerp(y0, y1, 0.94),
                3,
                1,
                0.0055,
                false,
            );
            let mut ind = MeshData::default();
            let (ia, ib) = if sx > 0.0 {
                (xo - 0.09, xo - 0.01)
            } else {
                (-(xo - 0.01), -(xo - 0.09))
            };
            self.cap_patch(
                &mut ind,
                1.0,
                ia,
                ib,
                lerp(y0, y1, 0.08),
                lerp(y0, y1, 0.26),
                2,
                1,
                0.0055,
                false,
            );
            for (slot, m) in [
                (Slot::Head, head),
                (Slot::Chrome, chrome),
                (Slot::Drl, drl),
                (Slot::Indicator, ind),
            ] {
                append(&mut self.body[slot], &m, Mat4::IDENTITY, None);
            }
            // arrière
            let cap = self.cap(-1.0);
            let ty0 = lerp(cap.y_bot, cap.y_belt, 0.55);
            let ty1 = lerp(cap.y_bot, cap.y_belt, 0.9);
            let rxo = cap.xe(lerp(ty0, ty1, 0.5)) - 0.03;
            let rxi = rxo - 0.3;
            let rw = rxo - rxi;
            let ty = |f: f64| lerp(ty0, ty1, f);
            let sxr = |p: f64, q: f64| if sx > 0.0 { (p, q) } else { (-q, -p) };
            let mut tail = MeshData::default();
            let (p, q) = sxr(rxi + 0.01, rxo);
            self.cap_patch(
                &mut tail,
                -1.0,
                p,
                q,
                ty(0.74),
                ty(0.9),
                3,
                1,
                0.0055,
                false,
            );
            self.cap_patch(
                &mut tail,
                -1.0,
                p,
                q,
                ty(0.1),
                ty(0.25),
                3,
                1,
                0.0055,
                false,
            );
            let mut brake = MeshData::default();
            let (p, q) = sxr(rxi + rw * 0.36, rxo - 0.014);
            self.cap_patch(
                &mut brake,
                -1.0,
                p,
                q,
                ty(0.36),
                ty(0.63),
                2,
                1,
                0.0055,
                false,
            );
            let mut ind = MeshData::default();
            let (p, q) = sxr(rxi + rw * 0.17, rxi + rw * 0.32);
            self.cap_patch(
                &mut ind,
                -1.0,
                p,
                q,
                ty(0.36),
                ty(0.63),
                1,
                1,
                0.0055,
                false,
            );
            let mut rev = MeshData::default();
            let (p, q) = sxr(rxi + 0.012, rxi + rw * 0.13);
            self.cap_patch(
                &mut rev,
                -1.0,
                p,
                q,
                ty(0.36),
                ty(0.63),
                1,
                1,
                0.0055,
                false,
            );
            for (slot, m) in [
                (Slot::Tail, tail),
                (Slot::Brake, brake),
                (Slot::Indicator, ind),
                (Slot::Reverse, rev),
            ] {
                append(&mut self.body[slot], &m, Mat4::IDENTITY, None);
            }
        }
        // troisième feu stop, en haut de la lunette
        let s = self.c.s;
        if s.rear_glass && s.style != Style::Truck {
            let z = s.roof_end_z as f64 - 0.07;
            let y = self.c.centre(s.roof_end_z as f64 - 0.06) - 0.012;
            let m = cuboid(0.26, 0.016, 0.022);
            append(
                &mut self.body[Slot::Brake],
                &m,
                Mat4::from_rotation_translation(
                    bevy::math::Quat::from_rotation_x(-0.5),
                    Vec3::new(0.0, y as f32, z as f32),
                ),
                None,
            );
        }
        let _ = (zf, zr);
    }

    // ---- façades : calandre, plaques, échappements ---------------------------------------------
    fn add_fascia(&mut self) {
        let hi = self.c.lvl == 2;
        let f = self.cap(1.0);
        let (yb, ybelt) = (f.y_bot, f.y_belt);
        let gx = f.xe(lerp(yb, ybelt, 0.3)) * 0.38;
        if hi {
            let mut bars = MeshData::default();
            for k in 0..4 {
                let y = lerp(yb, ybelt, 0.16 + 0.1 * k as f64);
                self.cap_patch(
                    &mut bars,
                    1.0,
                    -gx,
                    gx,
                    y - 0.007,
                    y + 0.007,
                    6,
                    1,
                    0.012,
                    false,
                );
            }
            append(&mut self.body[Slot::Chrome], &bars, Mat4::IDENTITY, None);
        }
        // plaques au format inventé (30 × 15 cm)
        let mut plates = MeshData::default();
        self.cap_patch(
            &mut plates,
            1.0,
            -0.152,
            0.152,
            lerp(yb, ybelt, 0.16) - 0.076,
            lerp(yb, ybelt, 0.16) + 0.076,
            2,
            1,
            0.014,
            true,
        );
        let (r_bot, r_belt) = (self.cap(-1.0).y_bot, self.cap(-1.0).y_belt);
        let py = if self.c.bed {
            r_bot + 0.2
        } else {
            lerp(r_bot, r_belt, 0.3)
        };
        self.cap_patch(
            &mut plates,
            -1.0,
            -0.152,
            0.152,
            py - 0.076,
            py + 0.076,
            2,
            1,
            0.014,
            true,
        );
        append(&mut self.body[Slot::Plate], &plates, Mat4::IDENTITY, None);
        // échappements
        let zr = self.cap(-1.0).z0 - 0.02;
        let tube = cylinder(0.035, 0.035, 0.16, [8, 10, 16][self.c.lvl]);
        for x in [-0.55_f32, 0.55] {
            let m = Mat4::from_translation(Vec3::new(x, (r_bot + 0.07) as f32, zr as f32))
                * Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2);
            append(&mut self.body[Slot::Chrome], &tube, m, None);
        }
    }

    // ---- rétroviseurs, poignées, traits de porte, essuie-glaces ---------------------------------
    fn add_side_details(&mut self) {
        if self.c.lvl < 1 {
            return;
        }
        let c = &self.c;
        let s = c.s;
        let z_d0 = c.zfa - c.ra - 0.11;
        let z_d2 = c.zra + c.ra + 0.075;
        let z_bp = s.b_pillar_z as f64;
        let hi = c.lvl == 2;
        let j_belt = c.j_belt as f64;
        let mirror = cuboid(0.1, 0.075, 0.16);
        let stalk = cuboid(0.09, 0.02, 0.03);
        let handle = cuboid(0.014, 0.02, 0.14);
        for (si, side) in [1.0_f64, -1.0].into_iter().enumerate() {
            let zm = z_d0 - 0.16;
            let p = self.surf(zm, j_belt, side);
            let mut matte = MeshData::default();
            append(
                &mut matte,
                &stalk,
                Mat4::from_translation(p + Vec3::new(side as f32 * 0.04, 0.02, 0.0)),
                None,
            );
            append(
                &mut matte,
                &mirror,
                Mat4::from_translation(p + Vec3::new(side as f32 * 0.1, 0.05, 0.0)),
                None,
            );
            let hz = z_bp + 0.22;
            let hp = self.surf(hz, j_belt - 1.2, side);
            let mut chrome = MeshData::default();
            append(
                &mut chrome,
                &handle,
                Mat4::from_translation(hp + Vec3::new(side as f32 * 0.008, 0.0, 0.0)),
                None,
            );
            // 4 portes : une poignée sur la porte arrière aussi
            let mut rear = MeshData::default();
            if matches!(s.style, Style::Sedan | Style::Hatch | Style::Suv) {
                let rp = self.surf(z_bp - 0.55, j_belt - 1.2, side);
                append(
                    &mut rear,
                    &handle,
                    Mat4::from_translation(rp + Vec3::new(side as f32 * 0.008, 0.0, 0.0)),
                    None,
                );
            }
            if hi && !self.doors.is_empty() {
                let d = &mut self.doors[si].mesh;
                append(&mut d[Slot::Matte], &matte, Mat4::IDENTITY, None);
                append(&mut d[Slot::Chrome], &chrome, Mat4::IDENTITY, None);
            } else {
                append(&mut self.body[Slot::Matte], &matte, Mat4::IDENTITY, None);
                append(&mut self.body[Slot::Chrome], &chrome, Mat4::IDENTITY, None);
            }
            append(&mut self.body[Slot::Chrome], &rear, Mat4::IDENTITY, None);
            if hi {
                // trait de la porte arrière, et essuie-glaces
                let mut line = MeshData::default();
                if matches!(s.style, Style::Sedan | Style::Hatch | Style::Suv) {
                    self.ribbon(
                        &mut line,
                        (z_d2, c.j_c0 as f64 + 1.0),
                        (z_d2, c.j_rail as f64),
                        6,
                        side,
                        0.004,
                        0.001,
                    );
                }
                let (cowl, nt) = (s.cowl_z as f64, c.nt as f64);
                let jt = c.j_top as f64;
                self.ribbon(
                    &mut line,
                    (cowl - 0.08, jt + 0.6),
                    (cowl - 0.1, jt + nt * 0.78),
                    5,
                    side,
                    0.009,
                    0.004,
                );
                append(&mut self.body[Slot::Matte], &line, Mat4::IDENTITY, None);
            }
        }
    }

    // ---- police et taxi -------------------------------------------------------------------------
    fn add_equipment(&mut self) {
        let s = self.c.s;
        let z_mid = (s.windscreen_top_z as f64 + s.roof_end_z as f64) / 2.0;
        let y = self.c.centre(z_mid) as f32;
        match s.equipment {
            Equipment::Police => {
                let base = cuboid(1.0, 0.03, 0.3);
                append(
                    &mut self.body[Slot::Matte],
                    &base,
                    Mat4::from_translation(Vec3::new(0.0, y + 0.015, z_mid as f32)),
                    None,
                );
                let half = cuboid(0.46, 0.09, 0.26);
                append(
                    &mut self.body[Slot::SirenRed],
                    &half,
                    Mat4::from_translation(Vec3::new(0.25, y + 0.075, z_mid as f32)),
                    None,
                );
                append(
                    &mut self.body[Slot::SirenBlue],
                    &half,
                    Mat4::from_translation(Vec3::new(-0.25, y + 0.075, z_mid as f32)),
                    None,
                );
                self.add_police_text();
            }
            Equipment::Taxi => {
                let base = cuboid(0.3, 0.03, 0.14);
                append(
                    &mut self.body[Slot::Matte],
                    &base,
                    Mat4::from_translation(Vec3::new(0.0, y + 0.015, z_mid as f32)),
                    None,
                );
                let sign = cuboid(0.5, 0.13, 0.2);
                append(
                    &mut self.body[Slot::TaxiSign],
                    &sign,
                    Mat4::from_translation(Vec3::new(0.0, y + 0.095, z_mid as f32)),
                    None,
                );
            }
            Equipment::None => {}
        }
    }

    /// « POLICE » en petits blocs sur chaque porte avant (livrée générique, sans logo).
    fn add_police_text(&mut self) {
        const GLYPHS: [[u8; 7]; 6] = [
            [
                0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
            ], // P
            [
                0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
            ], // O
            [
                0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
            ], // L
            [
                0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
            ], // I
            [
                0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110,
            ], // C
            [
                0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
            ], // E
        ];
        let c = &self.c;
        let cell = 0.014_f64;
        let (z_bp, z_d0) = (c.s.b_pillar_z as f64, c.zfa - c.ra - 0.11);
        let zc = (z_bp + z_d0) / 2.0;
        let total = (6.0 * 5.0 + 5.0 * 1.0) * cell;
        let ym = {
            let p = self.surf(zc, c.j_c0 as f64 + c.ns as f64 * 0.5, 1.0);
            p.y as f64
        };
        let hi = c.lvl == 2 && !self.doors.is_empty();
        for (si, side) in [1.0_f64, -1.0].into_iter().enumerate() {
            let mut deco = MeshData::default();
            for (gi, g) in GLYPHS.iter().enumerate() {
                // la gauche de la voiture (x > 0) se lit vers -z : P devant ; la droite l'inverse
                let off = gi as f64 * 6.0 * cell;
                for (row, bits) in g.iter().enumerate() {
                    for col in 0..5 {
                        if bits >> (4 - col) & 1 == 0 {
                            continue;
                        }
                        let u = off + col as f64 * cell;
                        let (za, zb) = if side > 0.0 {
                            (zc + total / 2.0 - u - cell, zc + total / 2.0 - u)
                        } else {
                            (zc - total / 2.0 + u, zc - total / 2.0 + u + cell)
                        };
                        let y1 = ym + (7.0 - row as f64) * cell - 3.5 * cell;
                        let y0 = y1 - cell;
                        let zq = (za + zb) / 2.0;
                        let (r0, r1) = (self.row_at_y(zq, y0), self.row_at_y(zq, y1));
                        self.patch(&mut deco, za, zb, r0, r1, 1, 1, 0.002, side);
                    }
                }
            }
            if hi {
                append(
                    &mut self.doors[si].mesh[Slot::Decal],
                    &deco,
                    Mat4::IDENTITY,
                    None,
                );
            } else {
                append(&mut self.body[Slot::Decal], &deco, Mat4::IDENTITY, None);
            }
        }
    }

    // ---- habitacle ------------------------------------------------------------------------------
    fn add_interior(&mut self) {
        if self.c.lvl == 0 {
            return;
        }
        let c = &self.c;
        let s = c.s;
        let w2 = c.w2 as f32;
        let (cowl, rw) = (s.cowl_z as f64, s.rear_window_base_z as f64);
        let floor_y = s.ground_clearance + 0.12;
        let belt = c.belt(cowl) as f32;
        let mut m = MeshData::default();
        let put = |m: &mut MeshData, mesh: &MeshData, mat: Mat4, col: [f32; 3]| {
            append(m, mesh, mat, Some(col))
        };
        // plancher, du fond de l'habitacle au tableau de bord
        let zlen = (cowl - rw) as f32;
        put(
            &mut m,
            &cuboid((w2 - 0.2) * 2.0, 0.03, zlen),
            Mat4::from_translation(Vec3::new(0.0, floor_y, (cowl + rw) as f32 / 2.0)),
            FLOOR,
        );
        // tableau de bord
        put(
            &mut m,
            &cuboid((w2 - 0.14) * 2.0, 0.24, 0.42),
            Mat4::from_translation(Vec3::new(0.0, belt - 0.16, cowl as f32 - 0.3)),
            DASH,
        );
        // volant (côté gauche, x > 0) : un anneau incliné sur sa colonne
        let (zw, yw) = (cowl as f32 - 0.62, belt + 0.01);
        let ring = torus(0.17, 0.014, 20, 6);
        put(
            &mut m,
            &ring,
            Mat4::from_translation(Vec3::new(DRIVER_X, yw, zw)) * Mat4::from_rotation_x(-0.55),
            [0.05, 0.05, 0.055],
        );
        put(
            &mut m,
            &cylinder(0.02, 0.02, 0.3, 8),
            Mat4::from_translation(Vec3::new(DRIVER_X, yw - 0.1, zw + 0.12))
                * Mat4::from_rotation_x(-0.9),
            [0.05, 0.05, 0.055],
        );
        // sièges avant
        let zs = front_seat_z(s) as f32;
        let seat_y = seat_y(s);
        let base = cuboid(0.5, 0.14, 0.5);
        let back = cuboid(0.5, 0.56, 0.12);
        for x in [DRIVER_X, -DRIVER_X] {
            put(
                &mut m,
                &base,
                Mat4::from_translation(Vec3::new(x, seat_y, zs)),
                FELT,
            );
            put(
                &mut m,
                &back,
                Mat4::from_translation(Vec3::new(x, seat_y + 0.33, zs - 0.27))
                    * Mat4::from_rotation_x(0.18),
                FELT,
            );
        }
        // banquette arrière
        if !matches!(s.style, Style::Truck | Style::Van) {
            let zb = (zs - 0.85).max(rw as f32 + 0.35);
            put(
                &mut m,
                &cuboid((w2 - 0.2) * 2.0, 0.14, 0.5),
                Mat4::from_translation(Vec3::new(0.0, seat_y, zb)),
                FELT,
            );
            put(
                &mut m,
                &cuboid((w2 - 0.2) * 2.0, 0.5, 0.12),
                Mat4::from_translation(Vec3::new(0.0, seat_y + 0.3, zb - 0.27))
                    * Mat4::from_rotation_x(0.18),
                FELT,
            );
        }
        // le maillage a ses couleurs par sommet : on le joint à celui de la coque
        let dst = &mut self.body[Slot::Interior];
        append(dst, &m, Mat4::IDENTITY, None);
    }

    // ---- caisse du camion -----------------------------------------------------------------------
    fn add_cargo(&mut self) {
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

/// Assemble une voiture : coque, portes, détails, habitacle, roues.
pub fn build_car(spec: &BodySpec, lvl: usize) -> Car {
    let lvl = lvl.min(2);
    let mut kit = Kit::build(spec, lvl);
    kit.add_lamps();
    kit.add_fascia();
    kit.add_side_details();
    kit.add_equipment();
    kit.add_interior();
    kit.add_cargo();
    let Kit { body, doors, .. } = kit;
    Car {
        body,
        doors,
        wheel: build_wheel(spec, lvl),
        mounts: wheel_mounts(spec),
    }
}
