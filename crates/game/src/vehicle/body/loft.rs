//! Carrosserie d'une voiture : une seule surface « lofée » (P58). Fonctions pures, sans Bevy.
//!
//! Port en Rust de `buildBody` de `src/vehicles/body.js` (dépôt `pattssun/GTA-Times-Square`,
//! commit `46247fd`, licence MIT, notice dans `assets/CREDITS.md`). Principe : des **stations**
//! le long de la voiture (z) ; à chacune, une **demi-coupe** de ~25 points qui part du centre du
//! dessous, contourne le bas de caisse, monte le long du flanc, passe l'épaule, monte la vitre
//! et traverse le toit jusqu'à l'axe. Les passages de roue sont découpés par un cercle (le bas du
//! flanc suit l'arc). L'autre moitié est le reflet de la première.
//!
//! Chaque quad est rangé dans une pièce : peinture, vitre, garniture, feux avant, feux arrière.
//! Les arêtes plus vives que `crease_deg` restent vives ; le reste est lissé.
//!
//! Écarts avec le JS : pas de portes séparées, de joints, d'habitacle ni de hooks propres à la
//! supercar (P59 ajoute portes, habitacle et détails) ; les extrémités sont recalées pour que la
//! longueur de la fiche soit tenue au centimètre.

use bevy::math::Vec3;

use super::spec::{BodySpec, Style};
use crate::map::MeshData;

/// Niveau de détail : 0 = loin, 1 = moyen, 2 = plein.
pub type Lod = usize;

/// Les cinq pièces, chacune avec son matériau.
#[derive(Default, Debug)]
pub struct BodyMesh {
    pub paint: MeshData,
    pub glass: MeshData,
    pub trim: MeshData,
    pub lamps_front: MeshData,
    pub lamps_rear: MeshData,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Paint,
    Glass,
    Trim,
    LampFront,
    LampRear,
}

impl BodyMesh {
    pub fn parts(&self) -> [&MeshData; 5] {
        [
            &self.paint,
            &self.glass,
            &self.trim,
            &self.lamps_front,
            &self.lamps_rear,
        ]
    }
    fn parts_mut(&mut self) -> [&mut MeshData; 5] {
        [
            &mut self.paint,
            &mut self.glass,
            &mut self.trim,
            &mut self.lamps_front,
            &mut self.lamps_rear,
        ]
    }
    fn part(&mut self, p: Part) -> &mut MeshData {
        match p {
            Part::Paint => &mut self.paint,
            Part::Glass => &mut self.glass,
            Part::Trim => &mut self.trim,
            Part::LampFront => &mut self.lamps_front,
            Part::LampRear => &mut self.lamps_rear,
        }
    }
    pub fn triangle_count(&self) -> usize {
        self.parts().iter().map(|m| m.indices.len() / 3).sum()
    }
}

fn clamp(v: f64, a: f64, b: f64) -> f64 {
    v.clamp(a, b)
}
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
fn sstep(a: f64, b: f64, x: f64) -> f64 {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Arrondi d'un bout (nez ou queue) : 1 loin du bout, `tip` au bout même.
fn end_s(d: f64, r: f64, tip: f64, n: f64) -> f64 {
    if d >= r {
        return 1.0;
    }
    let tau = 1.0 - d.max(0.0) / r;
    tip + (1.0 - tip) * (1.0 - tau.powf(n)).powf(1.0 / n)
}

/// Station : une position z, une priorité, et si elle est dans un passage de roue.
#[derive(Clone, Copy)]
struct Pt {
    z: f64,
    pri: u8,
    arch: Option<bool>,
}

/// Toutes les valeurs dérivées de la fiche, en `f64`.
struct Ctx<'a> {
    s: &'a BodySpec,
    lvl: Lod,
    /// Bouts de la surface lofée (un peu en retrait du nez : la façade bombe vers l'avant).
    zf: f64,
    zr: f64,
    zfa: f64,
    zra: f64,
    w2: f64,
    ra: f64,
    yc: f64,
    y_mid: f64,
    ns: usize,
    ng: usize,
    nt: usize,
    j_c0: usize,
    j_s1: usize,
    j_belt: usize,
    j_rail: usize,
    j_top: usize,
    nr: usize,
    bed: bool,
}

impl<'a> Ctx<'a> {
    fn new(s: &'a BodySpec, lvl: Lod, zf: f64, zr: f64) -> Self {
        let (zfa, zra) = s.axles();
        let ns = [3, 6, 10][lvl];
        let ng = [1, 3, 5][lvl];
        let nt = [2, 4, 8][lvl];
        let j_c0 = 6;
        let j_s1 = j_c0 + ns + 1;
        let j_belt = j_s1 + 1;
        let j_rail = j_belt + ng;
        let j_top = j_rail + 2;
        Ctx {
            s,
            lvl,
            zf,
            zr,
            zfa: zfa as f64,
            zra: zra as f64,
            w2: s.width as f64 / 2.0,
            ra: (s.wheel_radius + s.arch_gap) as f64,
            yc: s.wheel_radius as f64 + 0.005,
            y_mid: (s.ground_clearance + 0.3) as f64,
            ns,
            ng,
            nt,
            j_c0,
            j_s1,
            j_belt,
            j_rail,
            j_top,
            nr: j_top + nt + 1,
            bed: s.style == Style::Truck,
        }
    }

    fn f(&self, v: f32) -> f64 {
        v as f64
    }

    // ---- courbes de profil -----------------------------------------------------------------
    fn e_top(&self, z: f64) -> f64 {
        let s = self.s;
        end_s(self.zf - z, self.f(s.nose_roll), self.f(s.nose_drop), 2.2)
            * end_s(
                z - self.zr,
                if self.bed { 0.06 } else { 0.24 },
                if self.bed { 0.97 } else { 0.84 },
                2.2,
            )
    }
    fn half_w(&self, z: f64) -> f64 {
        let s = self.s;
        let q = z / self.zf;
        self.w2
            * (1.0 - self.f(s.barrel) * q * q)
            * end_s(self.zf - z, self.f(s.nose_radius), self.f(s.tip_front), 2.5)
            * end_s(z - self.zr, self.f(s.tail_radius), self.f(s.tip_rear), 2.6)
    }
    fn bot(&self, z: f64) -> f64 {
        let yb = self.f(self.s.ground_clearance);
        yb + (self.y_mid - yb)
            * (1.0
                - end_s(self.zf - z, 0.32, 0.72, 2.0)
                    * end_s(z - self.zr, 0.3, if self.bed { 0.85 } else { 0.62 }, 2.0))
    }
    fn belt_raw(&self, z: f64) -> f64 {
        let s = self.s;
        let (cowl_z, rw) = (self.f(s.cowl_z), self.f(s.rear_window_base_z));
        if z >= cowl_z {
            let t = (self.s.z_front() as f64 - z) / (self.s.z_front() as f64 - cowl_z);
            let (nh, ch) = (self.f(s.nose_height), self.f(s.cowl_height));
            return nh + (ch - nh) * (1.0 - (1.0 - t).powf(1.7));
        }
        if z >= rw {
            return lerp(
                self.f(s.cowl_height),
                self.f(s.belt_rear),
                (cowl_z - z) / (cowl_z - rw),
            );
        }
        let t = (rw - z) / (rw - s.z_rear() as f64);
        lerp(
            self.f(s.belt_rear),
            self.f(s.tail_height),
            t * t * (3.0 - 2.0 * t),
        )
    }
    fn crown_d(&self, z: f64) -> f64 {
        let s = self.s;
        let (cowl_z, rw) = (self.f(s.cowl_z), self.f(s.rear_window_base_z));
        let hood = self.f(s.crown_hood);
        if z >= cowl_z {
            lerp(hood * 0.5, hood, sstep(0.0, 0.8, s.z_front() as f64 - z))
        } else if z <= rw {
            self.f(s.crown_deck)
        } else {
            lerp(self.f(s.crown_deck), hood, (z - rw) / (cowl_z - rw))
        }
    }
    fn roof_raw(&self, z: f64) -> f64 {
        let s = self.s;
        let (cowl_z, rw) = (self.f(s.cowl_z), self.f(s.rear_window_base_z));
        let (ws, peak, end) = (
            self.f(s.windscreen_top_z),
            self.f(s.roof_peak_z),
            self.f(s.roof_end_z),
        );
        let h = self.f(s.height);
        let (h_ws, h_re) = (h - 0.035, h - 0.055);
        let z = clamp(z, rw, cowl_z);
        if z >= ws {
            let t = (cowl_z - z) / (cowl_z - ws);
            let base = self.f(s.cowl_height) + self.f(s.crown_hood);
            return base + (h_ws - base) * (1.0 - (1.0 - t).powf(1.2));
        }
        if z >= peak {
            let t = (z - peak) / (ws - peak);
            return h - (h - h_ws) * t * t;
        }
        if z >= end {
            let t = (peak - z) / (peak - end);
            return h - (h - h_re) * t * t;
        }
        let t = (end - z) / (end - rw);
        let base = self.f(s.belt_rear) + self.f(s.crown_deck);
        h_re + (base - h_re) * t.powf(1.18)
    }
    fn centre_raw(&self, z: f64) -> f64 {
        let s = self.s;
        let deck = self.belt_raw(z) + self.crown_d(z);
        if z > self.f(s.cowl_z) + 0.001 || z < self.f(s.rear_window_base_z) - 0.001 {
            return deck;
        }
        let r = 0.4 * self.roof_raw(z)
            + 0.24 * (self.roof_raw(z - 0.035) + self.roof_raw(z + 0.035))
            + 0.06 * (self.roof_raw(z - 0.07) + self.roof_raw(z + 0.07));
        deck.max(r)
    }
    fn belt(&self, z: f64) -> f64 {
        self.y_mid + (self.belt_raw(z) - self.y_mid) * self.e_top(z)
    }
    fn centre(&self, z: f64) -> f64 {
        self.y_mid + (self.centre_raw(z) - self.y_mid) * self.e_top(z)
    }
    /// Évasement de la lèvre des passages de roue.
    fn flare(&self, z: f64, y: f64) -> f64 {
        let mut f = 0.0;
        for za in [self.zfa, self.zra] {
            let d = (z - za).hypot(y - self.yc) - self.ra - 0.025;
            f += 0.02 * (-(d * d) / 0.0052).exp();
        }
        f
    }

    /// Demi-coupe à la position `z` : remplit `x` et `y` (une valeur par rangée). Renvoie vrai si
    /// la coupe est dans un passage de roue.
    fn section(&self, z: f64, x: &mut [f64], y: &mut [f64], arch: Option<bool>) -> bool {
        let s = self.s;
        let dza = if (z - self.zfa).abs() < (z - self.zra).abs() {
            z - self.zfa
        } else {
            z - self.zra
        };
        let in_arch = arch.unwrap_or(dza.abs() < self.ra - 1e-4);
        let w = self.half_w(z);
        let yb = self.bot(z);
        let by = self.belt(z);
        let cy = self.centre(z);
        let ys = by - 0.11;
        let tw = self.f(s.tyre_width);
        let w2 = self.w2;
        let xs = |yy: f64| -> f64 {
            let t = clamp((yy - yb) / (ys - yb), 0.0, 1.0);
            let tr = sstep(0.72, 1.0, t);
            let v = w * (1.0 - 0.11 * (t - 0.42) * (t - 0.42))
                - 0.012 * tr * tr
                - 0.013 * sstep(0.4, 0.3, t) * sstep(0.02, 0.12, t)
                + self.flare(z, yy);
            // la lèvre évasée ne dépasse jamais la largeur de la fiche
            v.min(w2)
        };
        let wu = if in_arch {
            (w2 - tw - 0.14).max(0.25)
        } else {
            w - 0.12
        };
        let (j_c0, j_s1, j_belt, j_rail, j_top) =
            (self.j_c0, self.j_s1, self.j_belt, self.j_rail, self.j_top);
        x[0] = 0.0;
        y[0] = yb;
        x[1] = wu * 0.5;
        y[1] = yb;
        x[2] = wu;
        y[2] = yb;
        let y_low;
        if in_arch {
            let ya = (ys - 0.03).min(self.yc + (self.ra * self.ra - dza * dza).max(0.0).sqrt());
            let xa = xs(ya);
            x[3] = wu;
            y[3] = (yb + ya) / 2.0;
            x[4] = wu;
            y[4] = ya;
            x[5] = xa - 0.045;
            y[5] = ya;
            y_low = ya;
        } else {
            y_low = yb + 0.09;
            let x0 = xs(y_low);
            x[3] = x0 - 0.06;
            y[3] = yb + 0.003;
            x[4] = x0 - 0.022;
            y[4] = yb + 0.02;
            x[5] = x0 - 0.005;
            y[5] = yb + 0.052;
        }
        for k in 0..=self.ns {
            let yy = y_low + (ys - y_low) * (1.0 - (1.0 - k as f64 / self.ns as f64).powf(1.2));
            x[j_c0 + k] = xs(yy);
            y[j_c0 + k] = yy;
        }
        let x_s = x[j_c0 + self.ns];
        // épaule douce : le flanc tourne vers le capot ou la base des vitres sur ~10 cm
        x[j_s1] = x_s - 0.024;
        y[j_s1] = ys + 0.068;
        let wb = x_s - 0.072;
        x[j_belt] = wb;
        y[j_belt] = by;
        let g = (cy - (by + self.crown_d(z))).max(0.0);
        let gs = sstep(0.0, 0.16, g);
        let crown_roof = self.f(s.crown_roof);
        let y_edge = lerp(by, cy - crown_roof, gs);
        let y_rail = lerp(by, cy - crown_roof - 0.05, gs);
        let wr = wb - self.f(s.tumble) * (y_rail - by);
        for k in 1..=self.ng {
            let t = k as f64 / self.ng as f64;
            x[j_belt + k] = lerp(wb, wr, t) + 0.02 * (std::f64::consts::PI * t).sin() * gs;
            y[j_belt + k] = lerp(by, y_rail, t);
        }
        x[j_rail + 1] = wr - 0.026 * gs;
        y[j_rail + 1] = lerp(y_rail, y_edge, 0.7);
        let wt = wr - 0.078 * gs;
        x[j_top] = wt;
        y[j_top] = y_edge;
        // capot, toit, coffre : une superellipse, le panneau roule dans l'aile ou le rail de toit
        for k in 1..=self.nt {
            let u = 1.0 - (k as f64 / self.nt as f64).powf(1.45);
            x[j_top + k] = wt * u;
            y[j_top + k] = y_edge + (cy - y_edge) * (1.0 - u.powf(2.5)).powf(0.4);
        }
        in_arch
    }
}

/// La grille de la demi-carrosserie : positions et normales par (station, rangée).
struct Grid {
    nr: usize,
    pz: Vec<f64>,
    px: Vec<f64>,
    py: Vec<f64>,
    n: Vec<[f64; 3]>,
    in_arch: Vec<bool>,
}

fn stations(c: &Ctx) -> Vec<Pt> {
    let s = c.s;
    let lvl = c.lvl;
    let mut pts: Vec<Pt> = Vec::new();
    let mut crit = |z: f64, pri: u8, arch: Option<bool>| pts.push(Pt { z, pri, arch });
    let f = |v: f32| v as f64;
    let (zf, zr) = (s.z_front() as f64, s.z_rear() as f64);
    let z_d0 = c.zfa - c.ra - 0.11;
    let z_d2 = c.zra + c.ra + 0.075;
    let z_bp = f(s.b_pillar_z);
    for z in [
        f(s.cowl_z),
        f(s.cowl_z) + 0.075,
        f(s.cowl_z) - 0.22,
        f(s.windscreen_top_z),
        f(s.roof_end_z),
        f(s.rear_window_base_z),
        f(s.rear_window_base_z) + 0.035,
        f(s.side_glass_rear_z),
        z_d0,
        z_d2,
        z_bp - 0.05,
        z_bp + 0.05,
        f(s.roof_peak_z),
        zf - 0.42,
        zf - 0.5,
        zr + 0.38,
    ] {
        crit(z, 2, None);
    }
    if c.bed {
        crit(f(s.rear_window_base_z) - 0.07, 2, None);
        crit(zr + 0.1, 2, None);
    }
    let ne = [3, 6, 9][lvl];
    for k in 0..=ne {
        let cc = 1.0 - (k as f64 / ne as f64 * std::f64::consts::FRAC_PI_2).cos();
        crit(c.zf - f(s.nose_radius) * cc, 3, None);
        crit(c.zr + f(s.tail_radius).max(0.2) * cc, 3, None);
    }
    let na = [4, 12, 26][lvl];
    for za in [c.zra, c.zfa] {
        for k in 0..=na {
            let z = za - c.ra * (std::f64::consts::PI * k as f64 / na as f64).cos();
            if k == 0 {
                crit(z, 5, Some(false));
                crit(z, 5, Some(true));
            } else if k == na {
                crit(z, 5, Some(true));
                crit(z, 5, Some(false));
            } else {
                crit(z, 4, Some(true));
            }
        }
    }
    pts.sort_by(|a, b| a.z.total_cmp(&b.z));
    let mut st: Vec<Pt> = Vec::new();
    for p in pts {
        if let Some(last) = st.last_mut()
            && p.z - last.z < 0.013
            && !(p.pri == 5 && last.pri == 5)
        {
            if p.pri > last.pri {
                *last = p;
            }
            continue;
        }
        st.push(p);
    }
    let dz_max = [0.55, 0.2, 0.085][lvl];
    let mut out = Vec::new();
    for i in 0..st.len() {
        out.push(st[i]);
        if let Some(next) = st.get(i + 1) {
            let gap = next.z - st[i].z;
            let n = (gap / dz_max).ceil() as usize;
            for k in 1..n {
                out.push(Pt {
                    z: st[i].z + gap * k as f64 / n as f64,
                    pri: 0,
                    arch: None,
                });
            }
        }
    }
    out
}

fn build_grid(c: &Ctx) -> Grid {
    let st = stations(c);
    let (nst, nr) = (st.len(), c.nr);
    let mut g = Grid {
        nr,
        pz: Vec::with_capacity(nst),
        px: vec![0.0; nst * nr],
        py: vec![0.0; nst * nr],
        n: vec![[0.0; 3]; nst * nr],
        in_arch: vec![false; nst],
    };
    let (mut x, mut y) = (vec![0.0; nr], vec![0.0; nr]);
    for (i, p) in st.iter().enumerate() {
        let flag = p
            .arch
            .unwrap_or_else(|| (p.z - c.zfa).abs().min((p.z - c.zra).abs()) < c.ra - 1e-4);
        g.in_arch[i] = c.section(p.z, &mut x, &mut y, Some(flag));
        g.pz.push(p.z);
        g.px[i * nr..(i + 1) * nr].copy_from_slice(&x);
        g.py[i * nr..(i + 1) * nr].copy_from_slice(&y);
    }
    // normales de grille : somme des normales de face (un quad dégénéré ne compte pas)
    for i in 0..nst - 1 {
        let dz = g.pz[i + 1] - g.pz[i];
        if dz < 1e-6 {
            continue;
        }
        for j in 0..nr - 1 {
            let (a, b, cc, d) = (
                i * nr + j,
                i * nr + j + 1,
                (i + 1) * nr + j,
                (i + 1) * nr + j + 1,
            );
            let (ux, uy) = (g.px[d] - g.px[a], g.py[d] - g.py[a]);
            let (vx, vy) = (g.px[cc] - g.px[b], g.py[cc] - g.py[b]);
            let nx = uy * dz - dz * vy;
            let ny = dz * vx - ux * dz;
            let nz = ux * vy - uy * vx;
            for k in [a, b, cc, d] {
                g.n[k][0] += nx;
                g.n[k][1] += ny;
                g.n[k][2] += nz;
            }
        }
    }
    // rangées qui s'effondrent en un point (capot, coffre) : on moyenne leurs normales
    for i in 0..nst {
        let mut j = 0;
        while j < nr {
            let a = i * nr + j;
            let mut e = j;
            while e + 1 < nr
                && (g.px[i * nr + e + 1] - g.px[a]).abs() + (g.py[i * nr + e + 1] - g.py[a]).abs()
                    < 2e-4
            {
                e += 1;
            }
            if e > j {
                let mut sum = [0.0; 3];
                for q in j..=e {
                    for (k, s) in sum.iter_mut().enumerate() {
                        *s += g.n[i * nr + q][k];
                    }
                }
                for q in j..=e {
                    g.n[i * nr + q] = sum;
                }
            }
            j = e + 1;
        }
    }
    // stations doublées aux bouts des passages de roue : normales soudées
    for i in 0..nst - 1 {
        if g.pz[i + 1] - g.pz[i] >= 1e-6 {
            continue;
        }
        for j in c.j_c0..nr {
            let (a, b) = (i * nr + j, (i + 1) * nr + j);
            let s = [
                g.n[a][0] + g.n[b][0],
                g.n[a][1] + g.n[b][1],
                g.n[a][2] + g.n[b][2],
            ];
            g.n[a] = s;
            g.n[b] = s;
        }
    }
    for (k, slot) in g.n.iter_mut().enumerate() {
        let j = k % nr;
        if j == 0 || j == nr - 1 {
            slot[0] = 0.0;
        }
        let n = *slot;
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        *slot = if l > 1e-12 {
            [n[0] / l, n[1] / l, n[2] / l]
        } else {
            [0.0, 1.0, 0.0]
        };
    }
    g
}

/// Dans quelle pièce tombe le quad (station i, rangée j) ?
fn classify(c: &Ctx, g: &Grid, i: usize, j: usize) -> Part {
    let s = c.s;
    let f = |v: f32| v as f64;
    let zm = (g.pz[i] + g.pz[i + 1]) / 2.0;
    let arch = g.in_arch[i] || g.in_arch[i + 1];
    let z_bp = f(s.b_pillar_z);
    let sg_f = f(s.cowl_z) - 0.02;
    let sg_r = f(s.side_glass_rear_z);
    let (zf, zr) = (s.z_front() as f64, s.z_rear() as f64);
    let hi = c.lvl == 2;
    let ns_c = ((c.ns as f64 * 0.24).round() as usize).max(1);
    if j < 2 {
        return Part::Trim;
    }
    if j < 5 {
        return Part::Trim;
    }
    let _ = arch;
    let end_zone = zm > zf - f(s.nose_radius) * 0.9 || zm < zr + f(s.tail_radius).max(0.3) * 0.9;
    if j == 5 {
        return if s.cladding { Part::Trim } else { Part::Paint };
    }
    if j < c.j_belt {
        if s.cladding && j < c.j_c0 + ns_c {
            return Part::Trim;
        }
        if end_zone && j < c.j_c0 && hi {
            return Part::Trim;
        }
        return Part::Paint;
    }
    if j < c.j_rail {
        if zm > sg_f || zm < sg_r {
            return Part::Paint;
        }
        if zm > f(s.cowl_z) - 0.22 || (zm - z_bp).abs() < 0.05 {
            return Part::Trim;
        }
        return Part::Glass;
    }
    if j < c.j_top {
        return Part::Paint;
    }
    let (cowl, ws, end, rw) = (
        f(s.cowl_z),
        f(s.windscreen_top_z),
        f(s.roof_end_z),
        f(s.rear_window_base_z),
    );
    if zm > cowl {
        return if zm < cowl + 0.075 {
            Part::Trim
        } else {
            Part::Paint
        };
    }
    if zm > ws {
        return Part::Glass;
    }
    if zm > end - 0.02 {
        return Part::Paint;
    }
    if zm > rw + 0.035 {
        return if !s.rear_glass || j == c.j_top {
            Part::Paint
        } else {
            Part::Glass
        };
    }
    if c.bed && zm > zr + 0.1 && j > c.j_top {
        return Part::Trim;
    }
    Part::Paint
}

fn vert(m: &mut MeshData, p: [f64; 3], n: [f64; 3]) -> u32 {
    m.positions.push([p[0] as f32, p[1] as f32, p[2] as f32]);
    m.normals.push([n[0] as f32, n[1] as f32, n[2] as f32]);
    (m.positions.len() - 1) as u32
}

/// Deux triangles (a, b, c) et (a, c, d) ; un triangle d'aire nulle n'est pas émis.
fn quad(m: &mut MeshData, a: u32, b: u32, c: u32, d: u32) {
    for t in [[a, b, c], [a, c, d]] {
        let p = |i: u32| Vec3::from(m.positions[i as usize]);
        let area = (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])).length();
        if area > 1e-7 {
            m.indices.extend(t);
        }
    }
}

/// Fait la coque, façades comprises. Renvoie la maille et les extrémités réellement atteintes.
fn shell(c: &Ctx, out: &mut BodyMesh) {
    let g = build_grid(c);
    let nst = g.pz.len();
    let nr = g.nr;
    for side in [1.0_f64, -1.0] {
        for i in 0..nst - 1 {
            let wall = g.pz[i + 1] - g.pz[i] < 1e-6;
            for j in 0..nr - 1 {
                let (a, b, cc, d) = (
                    i * nr + j,
                    i * nr + j + 1,
                    (i + 1) * nr + j,
                    (i + 1) * nr + j + 1,
                );
                let part = if wall {
                    Part::Trim
                } else {
                    classify(c, &g, i, j)
                };
                let m = out.part(part);
                let mk = |m: &mut MeshData, k: usize, z: f64| {
                    let n = g.n[k];
                    vert(m, [side * g.px[k], g.py[k], z], [side * n[0], n[1], n[2]])
                };
                let va = mk(m, a, g.pz[i]);
                let vb = mk(m, b, g.pz[i]);
                let vc = mk(m, cc, g.pz[i + 1]);
                let vd = mk(m, d, g.pz[i + 1]);
                if side > 0.0 || wall {
                    quad(m, va, vb, vd, vc);
                }
                if side < 0.0 || wall {
                    quad(m, va, vc, vd, vb);
                }
            }
        }
    }
    // façades avant et arrière : un coussin qui bombe en largeur et en hauteur
    for end in [1.0_f64, -1.0] {
        cap(c, &g, end, out);
    }
}

fn cap(c: &Ctx, g: &Grid, end: f64, out: &mut BodyMesh) {
    let s = c.s;
    let nr = g.nr;
    let nst = g.pz.len();
    let i = if end > 0.0 { nst - 1 } else { 0 };
    let z0 = g.pz[i];
    let x: Vec<f64> = g.px[i * nr..(i + 1) * nr].to_vec();
    let y: Vec<f64> = g.py[i * nr..(i + 1) * nr].to_vec();
    let xmax = x.iter().cloned().fold(0.0, f64::max);
    let (b, bv) = cap_bulge(c, end);
    let m_of = |e: f64| (e / (0.55 * xmax)).min(1.0);
    let y_c = lerp(y[2], y[c.j_belt], 0.46);
    let h_h = (y[c.j_belt] - y[2]) * 0.54;
    let g_of = |yy: f64| (1.0 - ((yy - y_c) / h_h).powi(2)).max(0.0);
    let dg_of = |yy: f64| {
        if g_of(yy) > 0.0 {
            -2.0 * (yy - y_c) / (h_h * h_h)
        } else {
            0.0
        }
    };
    let a_of = |e: f64, yy: f64| b * m_of(e) + bv * g_of(yy) * (e / (0.3 * xmax)).min(1.0);
    let nxs = [4usize, 8, 14][c.lvl];
    let front = end > 0.0;
    let y_lo = lerp(y[2], y[c.j_belt], if front { 0.5 } else { 0.55 });
    let y_hi = lerp(y[2], y[c.j_belt], if front { 0.86 } else { 0.9 });
    let y_grille_lo = lerp(y[2], y[c.j_belt], 0.1);
    let _ = s;
    for j in 2..nr - 1 {
        if (y[j + 1] - y[j]).abs() < 1e-5 {
            continue;
        }
        let yc = (y[j] + y[j + 1]) / 2.0;
        for k in 0..nxs {
            let s0 = -1.0 + 2.0 * k as f64 / nxs as f64;
            let s1 = -1.0 + 2.0 * (k + 1) as f64 / nxs as f64;
            let sm = ((s0 + s1) / 2.0).abs();
            let part = if j < 5 {
                Part::Trim
            } else if sm > 0.55 && yc > y_lo && yc < y_hi {
                if front {
                    Part::LampFront
                } else {
                    Part::LampRear
                }
            } else if front && sm < 0.4 && yc > y_grille_lo && yc < y_lo {
                Part::Trim
            } else {
                Part::Paint
            };
            let mesh = out.part(part);
            let mut ids = [0u32; 4];
            for (slot, (jj, ss)) in [(j, s0), (j, s1), (j + 1, s1), (j + 1, s0)]
                .into_iter()
                .enumerate()
            {
                let e = x[jj].max(1e-4);
                let px = e * ss;
                let a = a_of(e, y[jj]);
                let mut n = Vec3::new(
                    (2.0 * ss * a / e) as f32,
                    (-(1.0 - ss * ss) * bv * dg_of(y[jj])) as f32,
                    end as f32,
                )
                .normalize();
                // au bord, la façade prend la normale de la coque : le coin est rond
                let wv = ((ss.abs() - 0.55) / 0.45).max(0.0);
                let w2 = (wv * wv) as f32;
                let gn = g.n[i * nr + jj];
                let shell_n = Vec3::new(
                    ss.signum() as f32 * gn[0] as f32,
                    gn[1] as f32,
                    gn[2] as f32,
                );
                n = (n * (1.0 - w2) + shell_n * w2).normalize_or_zero();
                ids[slot] = vert(
                    mesh,
                    [px, y[jj], z0 + end * (1.0 - ss * ss) * a],
                    [n.x as f64, n.y as f64, n.z as f64],
                );
            }
            if end > 0.0 {
                quad(mesh, ids[0], ids[1], ids[2], ids[3]);
            } else {
                quad(mesh, ids[0], ids[3], ids[2], ids[1]);
            }
        }
    }
}

/// Bombé de la façade : (largeur, hauteur). C'est aussi le retrait des bouts de la coque.
fn cap_bulge(c: &Ctx, end: f64) -> (f64, f64) {
    let s = c.s;
    if end > 0.0 {
        (0.055, s.nose_bulge as f64)
    } else if c.bed {
        (0.004, 0.0)
    } else {
        (0.04, s.tail_bulge as f64)
    }
}

/// Caisse en boîte d'un camion : cinq faces, une garniture et des feux à l'arrière.
fn cargo_box(s: &BodySpec, out: &mut BodyMesh) {
    let Some(cargo) = s.cargo else {
        return;
    };
    let zr = s.z_rear() as f64;
    let z1 = zr + cargo.length as f64;
    let hw = cargo.width as f64 / 2.0;
    let (y0, y1) = (cargo.floor as f64, cargo.top as f64);
    let r = |m: &mut MeshData, p: [[f64; 3]; 4], n: [f64; 3]| {
        let ids: Vec<u32> = p.iter().map(|q| vert(m, *q, n)).collect();
        quad(m, ids[0], ids[1], ids[2], ids[3]);
    };
    // sommets : (x, y, z) ; l'ordre donne le sens de la face (vue de l'extérieur, anti-horaire)
    let p = |x: f64, y: f64, z: f64| [x, y, z];
    let m = &mut out.paint;
    r(
        m,
        [p(hw, y0, z1), p(hw, y0, zr), p(hw, y1, zr), p(hw, y1, z1)],
        [1.0, 0.0, 0.0],
    );
    r(
        m,
        [
            p(-hw, y0, zr),
            p(-hw, y0, z1),
            p(-hw, y1, z1),
            p(-hw, y1, zr),
        ],
        [-1.0, 0.0, 0.0],
    );
    r(
        m,
        [p(-hw, y1, z1), p(hw, y1, z1), p(hw, y1, zr), p(-hw, y1, zr)],
        [0.0, 1.0, 0.0],
    );
    r(
        m,
        [p(-hw, y1, z1), p(-hw, y0, z1), p(hw, y0, z1), p(hw, y1, z1)],
        [0.0, 0.0, 1.0],
    );
    r(
        m,
        [p(hw, y1, zr), p(hw, y0, zr), p(-hw, y0, zr), p(-hw, y1, zr)],
        [0.0, 0.0, -1.0],
    );
    // dessous
    let t = &mut out.trim;
    r(
        t,
        [p(-hw, y0, zr), p(hw, y0, zr), p(hw, y0, z1), p(-hw, y0, z1)],
        [0.0, -1.0, 0.0],
    );
    // bande de garniture (pare-chocs arrière) et feux sur la face arrière
    let zb = zr - 0.01;
    r(
        &mut out.trim,
        [
            p(hw, y0 + 0.02, zb),
            p(hw, y0 - 0.0, zb),
            p(-hw, y0 - 0.0, zb),
            p(-hw, y0 + 0.02, zb),
        ],
        [0.0, 0.0, -1.0],
    );
    for sx in [1.0, -1.0] {
        let (xa, xb) = (sx * (hw - 0.05), sx * (hw - 0.3));
        let (ya, yb) = (y0 + 0.2, y0 + 0.5);
        r(
            &mut out.lamps_rear,
            [p(xa, yb, zb), p(xa, ya, zb), p(xb, ya, zb), p(xb, yb, zb)],
            [0.0, 0.0, -1.0],
        );
        if sx < 0.0 {
            let _ = (xa, xb);
        }
    }
}

/// Recalcule les normales : une arête plus vive que `crease_deg` reste vive, le reste est lissé.
/// Les sommets sont rapprochés par position, d'une pièce à l'autre.
pub fn crease_normals(meshes: &mut [&mut MeshData], crease_deg: f32) {
    use std::collections::HashMap;
    let cos_thr = crease_deg.to_radians().cos();
    let key = |p: [f32; 3]| {
        (
            (p[0] * 2000.0).round() as i32,
            (p[1] * 2000.0).round() as i32,
            (p[2] * 2000.0).round() as i32,
        )
    };
    struct Face {
        mesh: usize,
        v: [u32; 3],
        n: Vec3,
        u: Vec3,
    }
    let mut faces: Vec<Face> = Vec::new();
    let mut at: HashMap<(i32, i32, i32), Vec<usize>> = HashMap::new();
    for (mi, m) in meshes.iter().enumerate() {
        for t in m.indices.as_chunks::<3>().0.iter() {
            let p = |i: u32| Vec3::from(m.positions[i as usize]);
            let n = (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0]));
            let l = n.length();
            if l < 1e-9 {
                continue;
            }
            let fi = faces.len();
            faces.push(Face {
                mesh: mi,
                v: [t[0], t[1], t[2]],
                n,
                u: n / l,
            });
            for &vi in &t[..3] {
                at.entry(key(m.positions[vi as usize]))
                    .or_default()
                    .push(fi);
            }
        }
    }
    // une normale par (pièce, sommet, face) : on duplique les sommets partagés par plusieurs faces
    let mut new_meshes: Vec<MeshData> = meshes.iter().map(|_| MeshData::default()).collect();
    for f in &faces {
        let m = &*meshes[f.mesh];
        let mut base = [0u32; 3];
        for (k, &vi) in f.v.iter().enumerate() {
            let pos = m.positions[vi as usize];
            let mut sum = Vec3::ZERO;
            if let Some(list) = at.get(&key(pos)) {
                for &o in list {
                    let of = &faces[o];
                    if of.u.dot(f.u) > cos_thr {
                        sum += of.n;
                    }
                }
            }
            let n = sum.normalize_or_zero();
            let n = if n == Vec3::ZERO { f.u } else { n };
            let nm = &mut new_meshes[f.mesh];
            nm.positions.push(pos);
            nm.normals.push(n.to_array());
            base[k] = (nm.positions.len() - 1) as u32;
        }
        new_meshes[f.mesh].indices.extend(base);
    }
    for (m, nm) in meshes.iter_mut().zip(new_meshes) {
        **m = nm;
    }
}

fn extent_z(m: &BodyMesh) -> (f32, f32) {
    let mut lo = f32::MAX;
    let mut hi = f32::MIN;
    for part in m.parts() {
        for p in &part.positions {
            lo = lo.min(p[2]);
            hi = hi.max(p[2]);
        }
    }
    (lo, hi)
}

/// Construit la carrosserie complète au niveau de détail `lvl`.
pub fn build_body(spec: &BodySpec, lvl: Lod) -> BodyMesh {
    let lvl = lvl.min(2);
    let (zf, zr) = (spec.z_front() as f64, spec.z_rear() as f64);
    // 1re passe : bouts de la coque en retrait du bombé de la façade ; on mesure ce qui dépasse.
    let probe = Ctx::new(spec, lvl, zf, zr);
    let (bf, _) = cap_bulge(&probe, 1.0);
    let (br, _) = cap_bulge(&probe, -1.0);
    let ends = |df: f64, dr: f64| (zf - df, zr + dr);
    let (e0f, e0r) = ends(bf + spec.nose_bulge as f64, br + spec.tail_bulge as f64);
    let mut first = BodyMesh::default();
    shell(&Ctx::new(spec, lvl, e0f, e0r), &mut first);
    let (lo, hi) = extent_z(&first);
    // 2e passe : on recale pour que la longueur soit celle de la fiche
    let (e1f, e1r) = (e0f + (zf - hi as f64), e0r + (zr - lo as f64));
    let mut body = BodyMesh::default();
    shell(&Ctx::new(spec, lvl, e1f, e1r), &mut body);
    cargo_box(spec, &mut body);
    let mut parts = body.parts_mut();
    crease_normals(&mut parts, spec.crease_deg);
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vehicle::body::spec::KINDS;
    use std::collections::HashSet;
    use std::path::Path;

    fn root() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets"))
    }

    fn all_specs() -> Vec<(&'static str, BodySpec)> {
        KINDS
            .iter()
            .map(|k| (*k, BodySpec::load(root(), k).expect("fiche valide")))
            .collect()
    }

    fn vertices(b: &BodyMesh) -> impl Iterator<Item = [f32; 3]> + '_ {
        b.parts()
            .into_iter()
            .flat_map(|m| m.positions.iter().copied())
    }

    #[test]
    fn measure_counts() {
        for (k, s) in all_specs() {
            let c: Vec<usize> = (0..3).map(|l| build_body(&s, l).triangle_count()).collect();
            println!("{k}: {c:?}");
        }
    }

    #[test]
    fn every_sheet_loads_and_validates() {
        assert_eq!(all_specs().len(), 10);
    }

    #[test]
    fn body_is_mirror_symmetric() {
        for (k, s) in all_specs() {
            let b = build_body(&s, 2);
            let key = |p: [f32; 3]| {
                (
                    (p[0] * 500.0).round() as i32,
                    (p[1] * 500.0).round() as i32,
                    (p[2] * 500.0).round() as i32,
                )
            };
            let set: HashSet<_> = vertices(&b).map(key).collect();
            for p in vertices(&b) {
                let m = key([-p[0], p[1], p[2]]);
                // un sommet sur l'axe se reflète sur lui-même ; l'arrondi peut décaler d'un cran
                let near = [-1, 0, 1]
                    .iter()
                    .any(|d| set.contains(&(m.0 + d, m.1, m.2)));
                assert!(near, "{k}: pas de reflet pour {p:?}");
            }
        }
    }

    #[test]
    fn sheet_dimensions_hold_to_one_centimetre() {
        for (k, s) in all_specs() {
            for lvl in 0..3 {
                let b = build_body(&s, lvl);
                let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
                for p in vertices(&b) {
                    lo = lo.min(p.into());
                    hi = hi.max(p.into());
                }
                let cargo_w = s.cargo.map_or(0.0, |c| c.width);
                let width = s.width.max(cargo_w);
                assert!(
                    (hi.x - lo.x - width).abs() < 0.01,
                    "{k}/{lvl} largeur {}",
                    hi.x - lo.x
                );
                assert!(
                    (hi.z - lo.z - s.length).abs() < 0.01,
                    "{k}/{lvl} longueur {}",
                    hi.z - lo.z
                );
                assert!((hi.y - s.top()).abs() < 0.01, "{k}/{lvl} hauteur {}", hi.y);
                assert!((lo.z + hi.z).abs() < 0.01, "{k}/{lvl} décentrée");
            }
        }
    }

    #[test]
    fn wheels_fit_in_their_arches_with_clearance() {
        for (k, s) in all_specs() {
            let (zf, zr) = s.axles();
            let yc = s.wheel_radius + 0.005;
            let x_in = s.width / 2.0 - s.tyre_width - 0.04;
            let x_out = s.width / 2.0 - 0.04;
            for lvl in 0..3 {
                let b = build_body(&s, lvl);
                for p in vertices(&b) {
                    let x = p[0].abs();
                    if x < x_in || x > x_out {
                        continue;
                    }
                    for za in [zf, zr] {
                        let d = ((p[2] - za).powi(2) + (p[1] - yc).powi(2)).sqrt();
                        assert!(
                            d >= s.wheel_radius + 0.01,
                            "{k}/{lvl}: sommet {p:?} dans la roue (distance {d:.3} < {})",
                            s.wheel_radius
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn no_degenerate_triangle_and_unit_normals() {
        for (k, s) in all_specs() {
            for lvl in 0..3 {
                let b = build_body(&s, lvl);
                for m in b.parts() {
                    assert_eq!(m.positions.len(), m.normals.len());
                    for n in &m.normals {
                        let l = Vec3::from(*n).length();
                        assert!((l - 1.0).abs() < 1e-3, "{k}/{lvl} normale {n:?}");
                    }
                    for t in m.indices.as_chunks::<3>().0.iter() {
                        let p = |i: u32| Vec3::from(m.positions[i as usize]);
                        let a = (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])).length() / 2.0;
                        assert!(a > 1e-8, "{k}/{lvl}: triangle dégénéré {t:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn faces_point_outward() {
        for (k, s) in all_specs() {
            let b = build_body(&s, 2);
            let (mut good, mut total) = (0, 0);
            for m in b.parts() {
                for t in m.indices.as_chunks::<3>().0.iter() {
                    let p = |i: u32| Vec3::from(m.positions[i as usize]);
                    let n = (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0]));
                    let vn: Vec3 = t.iter().map(|&i| Vec3::from(m.normals[i as usize])).sum();
                    total += 1;
                    if n.dot(vn) > 0.0 {
                        good += 1;
                    }
                }
            }
            assert!(
                good as f32 / total as f32 > 0.97,
                "{k}: {good}/{total} faces vers l'extérieur"
            );
        }
    }

    #[test]
    fn triangle_counts_are_bounded_per_level() {
        const MAX: [usize; 3] = [3_000, 7_500, 18_000];
        for (k, s) in all_specs() {
            let c: Vec<usize> = (0..3).map(|l| build_body(&s, l).triangle_count()).collect();
            for l in 0..3 {
                assert!(
                    c[l] <= MAX[l],
                    "{k}: niveau {l} a {} triangles (max {})",
                    c[l],
                    MAX[l]
                );
            }
            assert!(
                c[0] < c[1] && c[1] < c[2],
                "{k}: les niveaux doivent s'étoffer {c:?}"
            );
        }
    }

    #[test]
    fn every_class_is_present_at_full_detail() {
        for (k, s) in all_specs() {
            let b = build_body(&s, 2);
            for (name, m) in [
                "peinture",
                "vitre",
                "garniture",
                "feux avant",
                "feux arrière",
            ]
            .iter()
            .zip(b.parts())
            {
                assert!(!m.is_empty(), "{k}: aucune pièce « {name} »");
            }
        }
    }

    #[test]
    fn a_value_out_of_range_is_refused_with_a_clear_message() {
        let text = std::fs::read_to_string(root().join("vehicles/berline.json")).expect("fiche");
        let bad = text.replace("\"wheel_radius\": 0.335", "\"wheel_radius\": 0.9");
        let err = BodySpec::parse(&bad).expect_err("refusée");
        assert!(
            err.contains("wheel_radius") && err.contains("hors de"),
            "{err}"
        );
        let unknown = text.replace("\"style\"", "\"stile\"");
        assert!(BodySpec::parse(&unknown).is_err());
    }
}
