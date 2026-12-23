//! Flancs, toit et vitrage : joints de portes, poignées, rétroviseurs, enjoliveurs de vitres,
//! protections, barres de toit, essuie-glaces. Une pièce posée sur une porte avant suit cette
//! porte quand elle s'ouvre.
//!
//! Un point de la coque est donné par `(z, rangée)` : la position le long de la voiture et la
//! rangée (fractionnaire) de la demi-coupe, comme dans `loft`.

use std::f32::consts::{PI, TAU};

use bevy::math::{Mat4, Quat, Vec3};

use super::loft::{Kit, Slot};
use super::mesh::{Point, append, disc, pod, sheet, strip, tube};
use super::spec::{Equipment, Face, Style};
use crate::map::MeshData;

/// Demi-largeur (m) et décollement d'un joint de carrosserie.
const JOINT: f32 = 0.0035;
const JOINT_LIFT: f32 = 0.0012;

impl Kit<'_> {
    fn at(&self, z: f64, r: f64, side: f64) -> Point {
        (self.surf(z, r, side), self.surf_n(z, r, side))
    }

    fn four_doors(&self) -> bool {
        matches!(self.c.s.style, Style::Sedan | Style::Hatch | Style::Suv)
            && self.c.s.face != Face::Sport
    }

    /// Un point `(z, rangée)` est-il sur la porte avant détachée ?
    fn on_door(&self, z: f64, r: f64) -> bool {
        !self.doors.is_empty()
            && z > self.c.s.b_pillar_z as f64
            && z < self.c.door_front()
            && r > self.c.j_c0 as f64
            && r < self.c.j_rail as f64
    }

    /// Le maillage qui porte une pièce : la porte avant du côté `si`, ou la coque.
    fn mount(&mut self, si: usize, door: bool, slot: Slot) -> &mut MeshData {
        if door {
            &mut self.doors[si].mesh[slot]
        } else {
            &mut self.body[slot]
        }
    }

    /// Pièce peinte de la couleur de la caisse (la police a sa livrée dans les sommets).
    fn painted(&mut self, si: usize, door: bool, m: &MeshData, at: Mat4, (z, row): (f64, usize)) {
        let color = self.paint_color(z, row);
        append(self.mount(si, door, Slot::Paint), m, at, color);
    }

    /// Ruban le long de points `(z, rangée)`, des deux côtés, coupé aux bords des portes.
    fn trace(&mut self, slot: Slot, path: &[(f64, f64)], hw: f32, lift: f32) {
        let mut pts = vec![path[0]];
        for w in path.windows(2) {
            let ((z0, r0), (z1, r1)) = (w[0], w[1]);
            let n = ((z1 - z0).abs() / 0.07)
                .max((r1 - r0).abs() / 0.5)
                .ceil()
                .max(1.0) as usize;
            pts.extend((1..=n).map(|k| {
                let u = k as f64 / n as f64;
                (z0 + (z1 - z0) * u, r0 + (r1 - r0) * u)
            }));
        }
        for (si, side) in [1.0, -1.0].into_iter().enumerate() {
            let door_at = |k: usize| {
                let (a, b) = (pts[k], pts[k + 1]);
                self.on_door((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
            };
            let mut runs: Vec<(bool, Vec<Point>)> = Vec::new();
            for k in 0..pts.len() - 1 {
                let door = door_at(k);
                let next = self.at(pts[k + 1].0, pts[k + 1].1, side);
                match runs.last_mut() {
                    Some((d, run)) if *d == door => run.push(next),
                    _ => runs.push((door, vec![self.at(pts[k].0, pts[k].1, side), next])),
                }
            }
            for (door, run) in runs {
                strip(self.mount(si, door, slot), &run, hw, lift);
            }
        }
    }

    pub(super) fn add_sides(&mut self) {
        if self.c.lvl == 0 {
            return;
        }
        self.add_mirrors();
        self.add_handles();
        self.add_window_trim();
        if self.c.s.cladding {
            self.add_arch_guards();
        }
        if self.c.lvl == 2 {
            self.add_joints();
            self.add_rear_joints();
            self.add_fuel_flap();
            self.add_wipers();
        }
        self.add_roof();
    }

    fn add_joints(&mut self) {
        let c = &self.c;
        let s = c.s;
        let (low, belt, rail) = (c.j_c0 as f64, c.j_belt as f64, c.j_rail as f64);
        let (top, end) = (c.j_top as f64, c.nr as f64 - 1.0);
        let (z_bp, z_d0, z_d2) = (s.b_pillar_z as f64, c.door_front(), c.door_rear());
        let (cowl, rw, re) = (
            s.cowl_z as f64,
            s.rear_window_base_z as f64,
            s.roof_end_z as f64,
        );
        let (zf, zr) = (c.zf, c.zr);
        let mut paths = vec![
            // porte avant : bord avant, montant, bas
            vec![(z_d0 + 0.004, low), (z_d0 + 0.004, rail)],
            vec![(z_bp - 0.004, low), (z_bp - 0.004, belt)],
            vec![(z_bp, low - 0.02), (z_d0, low - 0.02)],
            // capot
            vec![(cowl + 0.09, top + 0.3), (zf - 0.05, top + 0.3)],
            vec![(zf - 0.05, top + 0.3), (zf - 0.05, end)],
        ];
        if self.four_doors() {
            paths.push(vec![(z_bp, low - 0.02), (z_d2, low - 0.02)]);
            paths.push(vec![(z_d2, low), (z_d2, rail)]);
        }
        match s.style {
            Style::Sedan => paths.push(vec![(rw - 0.02, top + 0.3), (zr + 0.01, top + 0.3)]),
            Style::Hatch | Style::Suv => {
                paths.push(vec![(re + 0.01, end), (re + 0.01, top + 0.4)]);
                paths.push(vec![(re + 0.01, top + 0.4), (zr + 0.01, top + 0.4)]);
            }
            Style::Van => {
                // porte coulissante : son contour et son rail
                let z = z_bp - 1.05;
                paths.push(vec![
                    (z_bp, low - 0.02),
                    (z, low - 0.02),
                    (z, rail),
                    (z_bp, rail),
                ]);
                paths.push(vec![(z, belt - 0.8), (zr + 0.25, belt - 0.8)]);
                paths.push(vec![(re, end), (zr + 0.01, end)]);
            }
            Style::Truck => {}
        }
        for p in paths {
            self.trace(Slot::Matte, &p, JOINT, JOINT_LIFT);
        }
        // montant de custode, entre la vitre de la porte arrière et la suivante
        if self.four_doors() && s.side_glass_rear_z as f64 + 0.12 < z_d2 {
            self.trace(Slot::Gloss, &[(z_d2, belt), (z_d2, rail)], 0.02, 0.0016);
        }
        // gouttières du toit
        let ws = s.windscreen_top_z as f64;
        self.trace(
            Slot::Matte,
            &[(ws, top - 0.1), (re, top - 0.1)],
            0.005,
            JOINT_LIFT,
        );
    }

    /// Tour des vitres latérales : chromé sur les métallisées, noir laqué sinon.
    fn add_window_trim(&mut self) {
        let (c, s) = (&self.c, self.c.s);
        let hi = c.lvl == 2;
        let bright = s.metallic && s.face != Face::Sport;
        let slot = if bright { Slot::Chrome } else { Slot::Gloss };
        let (belt, rail) = (c.j_belt as f64 + 0.03, c.j_rail as f64 - 0.08);
        let (a, b) = (s.cowl_z as f64 - 0.06, s.side_glass_rear_z as f64);
        let hw = if hi { 0.009 } else { 0.014 };
        self.trace(slot, &[(a, belt), (b, belt)], hw, 0.003);
        if hi {
            self.trace(
                slot,
                &[(b, belt), (b, rail), (a - 0.45, rail)],
                hw * 0.8,
                0.003,
            );
        }
        // montant central noir
        let z = s.b_pillar_z as f64;
        self.trace(
            Slot::Gloss,
            &[(z - 0.03, belt), (z - 0.03, rail)],
            0.022,
            0.0014,
        );
    }

    fn add_mirrors(&mut self) {
        let c = &self.c;
        let z = c.door_front() - 0.15;
        let row = c.j_belt;
        let (seg, hi) = (if c.lvl == 2 { 8 } else { 5 }, c.lvl == 2);
        let shell = pod([0.115, 0.072, 0.066], 0.62, seg);
        let foot = pod([0.07, 0.022, 0.04], 0.7, 4);
        let door = self.on_door(z, row as f64 - 0.1);
        for (si, side) in [1.0_f32, -1.0].into_iter().enumerate() {
            let p = self.surf(z, row as f64, side as f64);
            let head = p + Vec3::new(side * 0.155, 0.085, 0.0);
            let lean = Quat::from_rotation_y(side * 0.10);
            let at = Mat4::from_rotation_translation(lean, head);
            self.painted(si, door, &shell, at, (z, row - 1));
            append(
                self.mount(si, door, Slot::Gloss),
                &foot,
                Mat4::from_translation(p + Vec3::new(side * 0.055, 0.022, 0.0)),
                None,
            );
            if hi {
                // miroir, tourné vers l'arrière
                let back = lean * Vec3::NEG_Z;
                let glass = (head + back * 0.064, back);
                let m = self.mount(si, door, Slot::Gloss);
                disc(m, glass, Vec3::Y, [0.100, 0.060], 18, 0.0);
                let glass = (head + back * 0.066, back);
                let m = self.mount(si, door, Slot::Chrome);
                disc(m, glass, Vec3::Y, [0.088, 0.050], 18, 0.0);
            }
        }
    }

    fn add_handles(&mut self) {
        let s = self.c.s;
        let z_bp = s.b_pillar_z as f64;
        let bar = pod(
            [0.011, 0.013, 0.095],
            0.7,
            if self.c.lvl == 2 { 6 } else { 3 },
        );
        let mut spots = vec![z_bp + 0.17];
        if self.four_doors() {
            spots.push(self.c.door_rear() + 0.18);
        }
        if s.style == Style::Van {
            spots.push(z_bp - 0.16);
        }
        let work = s.face == Face::Work;
        for z in spots {
            let y = self.c.belt(z) - 0.15;
            let row = self.row_at_y(z, y);
            let door = self.on_door(z, row);
            for (si, side) in [1.0, -1.0].into_iter().enumerate() {
                let (p, n) = self.at(z, row, side);
                if self.c.lvl == 2 {
                    let cup = (p + n * 0.0015, n);
                    let m = self.mount(si, door, Slot::Gloss);
                    disc(m, cup, Vec3::Y, [0.075, 0.030], 16, 0.0);
                }
                let at = Mat4::from_translation(p + n * 0.024);
                if s.metallic || work {
                    let slot = if work { Slot::Matte } else { Slot::Chrome };
                    append(self.mount(si, door, slot), &bar, at, None);
                } else {
                    self.painted(si, door, &bar, at, (z, row as usize));
                }
            }
        }
    }

    /// Élargisseurs d'ailes en plastique noir.
    fn add_arch_guards(&mut self) {
        let (r, yc) = (self.c.ra + 0.032, self.c.yc);
        let n = if self.c.lvl == 2 { 22 } else { 10 };
        for za in [self.c.zfa, self.c.zra] {
            for side in [1.0, -1.0] {
                let pts: Vec<Point> = (0..=n)
                    .map(|k| {
                        let a = f64::from(PI) * (0.03 + 0.94 * k as f64 / n as f64);
                        let (z, y) = (za + r * a.cos(), yc + r * a.sin());
                        self.at(z, self.row_at_y(z, y), side)
                    })
                    .collect();
                strip(&mut self.body[Slot::Matte], &pts, 0.032, 0.007);
            }
        }
    }

    /// Trappe à carburant, sur l'aile arrière droite.
    fn add_fuel_flap(&mut self) {
        if self.c.bed {
            return;
        }
        let z0 = self.c.zra - self.c.ra * 0.55;
        let y0 = (self.c.yc + self.c.ra + 0.13).min(self.c.belt(z0) - 0.13);
        let pts: Vec<Point> = (0..=20)
            .map(|k| {
                let (sn, cs) = (TAU * k as f32 / 20.0).sin_cos();
                let (z, y) = (z0 + 0.075 * f64::from(cs), y0 + 0.07 * f64::from(sn));
                self.at(z, self.row_at_y(z, y), -1.0)
            })
            .collect();
        strip(&mut self.body[Slot::Matte], &pts, 0.0028, JOINT_LIFT);
    }

    /// Rangée du pare-brise, du toit ou de la lunette qui passe à `x` mètres de l'axe.
    pub(super) fn row_at_x(&self, z: f64, x: f64) -> f64 {
        let (top, end) = (self.c.j_top, self.c.nr - 1);
        let px = |j: usize| f64::from(self.surf(z, j as f64, 1.0).x);
        for j in top..end {
            let (a, b) = (px(j), px(j + 1));
            if x <= a && x >= b {
                return j as f64 + (a - x) / (a - b).max(1e-6);
            }
        }
        if x > px(top) { top as f64 } else { end as f64 }
    }

    /// Point du dessus de la caisse à `x` (signé) mètres de l'axe.
    pub(super) fn above(&self, z: f64, x: f64) -> Point {
        let side = if x < 0.0 { -1.0 } else { 1.0 };
        self.at(z, self.row_at_x(z, x.abs()), side)
    }

    fn blade(&mut self, a: (f64, f64), b: (f64, f64)) {
        let pts: Vec<Point> = (0..=8)
            .map(|k| {
                let u = k as f64 / 8.0;
                self.above(a.0 + (b.0 - a.0) * u, a.1 + (b.1 - a.1) * u)
            })
            .collect();
        strip(&mut self.body[Slot::Matte], &pts, 0.009, 0.007);
        let arm: Vec<Vec3> = pts[..5].iter().map(|(p, n)| *p + *n * 0.018).collect();
        tube(&mut self.body[Slot::Matte], &arm, 0.006, 5);
    }

    fn add_wipers(&mut self) {
        let s = self.c.s;
        let cowl = s.cowl_z as f64;
        let w = self.c.w2;
        // deux balais couchés au bas du pare-brise, dans le même sens
        self.blade((cowl - 0.02, w * 0.62), (cowl - 0.10, w * 0.02));
        self.blade((cowl - 0.02, -w * 0.06), (cowl - 0.10, -w * 0.66));
        if s.rear_glass && matches!(s.style, Style::Hatch | Style::Suv) {
            let rw = s.rear_window_base_z as f64;
            self.blade((rw + 0.05, 0.0), (rw + 0.09, 0.36));
        }
    }

    /// Plaque posée sur le toit entre `z0` et `z1`, à partir de `x` mètres de l'axe vers l'autre côté.
    fn roof_panel(&mut self, slot: Slot, (z0, z1): (f64, f64), x: f64, lift: f32) {
        let rows: Vec<Vec<Point>> = (0..=8)
            .map(|i| {
                let z = z0 + (z1 - z0) * i as f64 / 8.0;
                (0..=12)
                    .map(|k| {
                        let (p, n) = self.above(z, -x + 2.0 * x * k as f64 / 12.0);
                        (p + n * lift, n)
                    })
                    .collect()
            })
            .collect();
        sheet(&mut self.body[slot], &rows, false);
    }

    fn add_roof(&mut self) {
        let s = self.c.s;
        let (ws, re) = (s.windscreen_top_z as f64, s.roof_end_z as f64);
        let plain = s.equipment == Equipment::None;
        // antenne « aileron de requin »
        if plain && s.style != Style::Truck && s.style != Style::Van {
            let (p, _) = self.above(re + 0.20, 0.0);
            let fin = pod([0.018, 0.042, 0.075], 1.0, 6);
            append(
                &mut self.body[Slot::Gloss],
                &fin,
                Mat4::from_translation(p),
                None,
            );
        }
        // toit vitré
        if self.c.lvl == 2 && plain && s.metallic && s.style != Style::Truck && re < ws - 0.9 {
            let x = f64::from(self.surf(ws - 0.4, self.c.j_top as f64, 1.0).x) - 0.12;
            let end = (ws - 0.16 - 0.95).max(re + 0.35);
            self.roof_panel(Slot::Gloss, (ws - 0.14, end), x, 0.0015);
        }
        // barres de toit des SUV
        if s.style == Style::Suv {
            for side in [1.0, -1.0] {
                let row = self.c.j_top as f64 + 0.15;
                let (za, zb) = (ws - 0.12, re + 0.16);
                let pts: Vec<Vec3> = (0..=10)
                    .map(|k| {
                        let u = k as f64 / 10.0;
                        let (p, _) = self.at(za + (zb - za) * u, row, side);
                        let rise = (f64::from(PI) * u).sin().max(0.0).powf(0.25) as f32;
                        p + Vec3::Y * (0.012 + 0.038 * rise)
                    })
                    .collect();
                tube(&mut self.body[Slot::Chrome], &pts, 0.013, 6);
            }
        }
        // aileron des sportives, becquet des compactes
        if s.face == Face::Sport {
            self.add_wing();
        } else if matches!(s.style, Style::Hatch | Style::Suv) {
            let y = self.c.centre(re + 0.02) as f32;
            let half = self.surf(re + 0.02, self.c.j_top as f64, 1.0).x;
            let lip = pod(
                [half * 0.93, 0.018, 0.10],
                0.35,
                if self.c.lvl == 2 { 8 } else { 4 },
            );
            let at = Mat4::from_translation(Vec3::new(0.0, y - 0.022, re as f32 - 0.05));
            self.painted(0, false, &lip, at, (re, self.c.j_top));
        }
    }

    fn add_wing(&mut self) {
        let s = self.c.s;
        let race = s.height < 1.2;
        let (z, up) = if race {
            (s.z_rear() + 0.22, 0.24)
        } else {
            (s.z_rear() + 0.16, 0.085)
        };
        let deck = self.above(f64::from(z), 0.0).0.y;
        let half = s.width / 2.0 * if race { 0.86 } else { 0.70 };
        let plank = pod([half, 0.014, 0.11], 0.35, 8);
        let tilt = Quat::from_rotation_x(0.10);
        let at = Mat4::from_rotation_translation(tilt, Vec3::new(0.0, deck + up, z));
        if race {
            append(&mut self.body[Slot::Gloss], &plank, at, None);
        } else {
            self.painted(0, false, &plank, at, (f64::from(z), self.c.nr - 2));
        }
        for x in [-half * 0.62, half * 0.62] {
            let post = pod([0.012, up / 2.0 + 0.02, 0.06], 0.5, 4);
            let at = Mat4::from_translation(Vec3::new(x, deck + up / 2.0 - 0.01, z + 0.01));
            append(&mut self.body[Slot::Gloss], &post, at, None);
        }
    }
}
