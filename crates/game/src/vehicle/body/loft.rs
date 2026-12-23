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

use super::mesh::{quad, vert, vert_c};

use super::spec::{BodySpec, Style};
use crate::map::MeshData;

/// Niveau de détail : 0 = loin, 1 = moyen, 2 = plein.
pub type Lod = usize;

/// Les emplacements de matériau d'une voiture. Chacun aura son propre matériau en P60, et les
/// feux (Head à Indicator) leur propre émission la nuit en P61.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Slot {
    Paint,
    Glass,
    /// Garniture noire : bas de caisse, montants, dessous, bandeaux.
    Trim,
    /// Verre rouge des feux arrière (non allumé) et catadioptres.
    Lens,
    /// Noir laqué : boîtier des phares, calandre, montants, antenne.
    Gloss,
    Head,
    /// Feux de jour (bandeau blanc).
    Drl,
    Tail,
    Brake,
    Reverse,
    Indicator,
    Chrome,
    Matte,
    Plate,
    /// Lettres de la livrée (police).
    Decal,
    /// Habitacle : couleurs par sommet.
    Interior,
    SirenRed,
    SirenBlue,
    TaxiSign,
}

impl Slot {
    pub const ALL: [Slot; 19] = [
        Slot::Paint,
        Slot::Glass,
        Slot::Trim,
        Slot::Lens,
        Slot::Gloss,
        Slot::Head,
        Slot::Drl,
        Slot::Tail,
        Slot::Brake,
        Slot::Reverse,
        Slot::Indicator,
        Slot::Chrome,
        Slot::Matte,
        Slot::Plate,
        Slot::Decal,
        Slot::Interior,
        Slot::SirenRed,
        Slot::SirenBlue,
        Slot::TaxiSign,
    ];
}

/// Une maille par emplacement.
#[derive(Debug)]
pub struct BodyMesh {
    slots: Vec<MeshData>,
}

impl Default for BodyMesh {
    fn default() -> Self {
        BodyMesh {
            slots: Slot::ALL.iter().map(|_| MeshData::default()).collect(),
        }
    }
}

impl std::ops::Index<Slot> for BodyMesh {
    type Output = MeshData;
    fn index(&self, s: Slot) -> &MeshData {
        &self.slots[s as usize]
    }
}
impl std::ops::IndexMut<Slot> for BodyMesh {
    fn index_mut(&mut self, s: Slot) -> &mut MeshData {
        &mut self.slots[s as usize]
    }
}

impl BodyMesh {
    pub fn iter(&self) -> impl Iterator<Item = (Slot, &MeshData)> {
        Slot::ALL.iter().map(|s| (*s, &self[*s]))
    }
    pub fn into_parts(self) -> impl Iterator<Item = (Slot, MeshData)> {
        Slot::ALL.into_iter().zip(self.slots)
    }
    pub fn triangle_count(&self) -> usize {
        self.slots.iter().map(|m| m.indices.len() / 3).sum()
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

/// Arête de caractère du flanc, à `t` de sa hauteur (0 bas de caisse, 1 épaule) : la tôle sort
/// peu à peu, puis rentre net sous l'épaule.
fn crease(t: f64) -> f64 {
    0.013 * sstep(0.5, 0.79, t) * sstep(0.88, 0.80, t)
}

/// Nervures du capot, à la fraction `u` de sa demi-largeur (0 au milieu, 1 au bord).
fn hood_rib(u: f64) -> f64 {
    0.009 * (-((u - 0.62) / 0.09).powi(2)).exp()
}

/// Station : une position z, une priorité, et si elle est dans un passage de roue.
#[derive(Clone, Copy)]
struct Pt {
    z: f64,
    pri: u8,
    arch: Option<bool>,
}

/// Toutes les valeurs dérivées de la fiche, en `f64`.
pub(super) struct Ctx<'a> {
    pub(super) s: &'a BodySpec,
    pub(super) lvl: Lod,
    /// Bouts de la surface lofée (un peu en retrait du nez : la façade bombe vers l'avant).
    pub(super) zf: f64,
    pub(super) zr: f64,
    pub(super) zfa: f64,
    pub(super) zra: f64,
    pub(super) w2: f64,
    pub(super) ra: f64,
    pub(super) yc: f64,
    pub(super) y_mid: f64,
    pub(super) ns: usize,
    pub(super) ng: usize,
    pub(super) nt: usize,
    pub(super) j_c0: usize,
    pub(super) j_s1: usize,
    pub(super) j_belt: usize,
    pub(super) j_rail: usize,
    pub(super) j_top: usize,
    pub(super) nr: usize,
    pub(super) bed: bool,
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

    pub(super) fn f(&self, v: f32) -> f64 {
        v as f64
    }
    /// Bord avant des portes avant, et bord arrière des portes arrière (z).
    pub(super) fn door_front(&self) -> f64 {
        self.zfa - self.ra - 0.11
    }
    pub(super) fn door_rear(&self) -> f64 {
        self.zra + self.ra + 0.075
    }

    // ---- courbes de profil -----------------------------------------------------------------
    pub(super) fn e_top(&self, z: f64) -> f64 {
        let s = self.s;
        end_s(self.zf - z, self.f(s.nose_roll), self.f(s.nose_drop), 2.2)
            * end_s(
                z - self.zr,
                if self.bed { 0.06 } else { 0.24 },
                if self.bed { 0.97 } else { 0.84 },
                2.2,
            )
    }
    pub(super) fn half_w(&self, z: f64) -> f64 {
        let s = self.s;
        let q = z / self.zf;
        self.w2
            * (1.0 - self.f(s.barrel) * q * q)
            * end_s(self.zf - z, self.f(s.nose_radius), self.f(s.tip_front), 2.5)
            * end_s(z - self.zr, self.f(s.tail_radius), self.f(s.tip_rear), 2.6)
    }
    pub(super) fn bot(&self, z: f64) -> f64 {
        let yb = self.f(self.s.ground_clearance);
        yb + (self.y_mid - yb)
            * (1.0
                - end_s(self.zf - z, 0.32, 0.72, 2.0)
                    * end_s(z - self.zr, 0.3, if self.bed { 0.85 } else { 0.62 }, 2.0))
    }
    pub(super) fn belt_raw(&self, z: f64) -> f64 {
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
    pub(super) fn crown_d(&self, z: f64) -> f64 {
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
    pub(super) fn roof_raw(&self, z: f64) -> f64 {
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
    pub(super) fn centre_raw(&self, z: f64) -> f64 {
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
    pub(super) fn belt(&self, z: f64) -> f64 {
        self.y_mid + (self.belt_raw(z) - self.y_mid) * self.e_top(z)
    }
    pub(super) fn centre(&self, z: f64) -> f64 {
        self.y_mid + (self.centre_raw(z) - self.y_mid) * self.e_top(z)
    }
    /// Évasement de la lèvre des passages de roue.
    pub(super) fn flare(&self, z: f64, y: f64) -> f64 {
        let mut f = 0.0;
        for za in [self.zfa, self.zra] {
            let d = (z - za).hypot(y - self.yc) - self.ra - 0.025;
            f += 0.02 * (-(d * d) / 0.0052).exp();
        }
        f
    }

    /// Demi-coupe à la position `z` : remplit `x` et `y` (une valeur par rangée). Renvoie vrai si
    /// la coupe est dans un passage de roue.
    pub(super) fn section(&self, z: f64, x: &mut [f64], y: &mut [f64], arch: Option<bool>) -> bool {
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
        // l'arête s'efface au-dessus des roues, où les rangées se resserrent
        let fold = sstep(self.ra * 1.02, self.ra * 1.5, dza.abs());
        let xs = |yy: f64| -> f64 {
            let t = clamp((yy - yb) / (ys - yb), 0.0, 1.0);
            let tr = sstep(0.72, 1.0, t);
            let v = w * (1.0 - 0.11 * (t - 0.42) * (t - 0.42))
                - 0.012 * tr * tr
                - 0.013 * sstep(0.4, 0.3, t) * sstep(0.02, 0.12, t)
                + fold * crease(t)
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
        let rib = sstep(0.0, 0.12, z - self.f(s.cowl_z)) * sstep(0.02, 0.4, self.zf - z);
        // capot, toit, coffre : une superellipse, le panneau roule dans l'aile ou le rail de toit
        for k in 1..=self.nt {
            let u = 1.0 - (k as f64 / self.nt as f64).powf(1.45);
            x[j_top + k] = wt * u;
            y[j_top + k] =
                y_edge + (cy - y_edge) * (1.0 - u.powf(2.5)).powf(0.4) + rib * hood_rib(u);
        }
        in_arch
    }
}

/// La grille de la demi-carrosserie : positions et normales par (station, rangée).
pub(super) struct Grid {
    pub(super) nr: usize,
    pub(super) pz: Vec<f64>,
    pub(super) px: Vec<f64>,
    pub(super) py: Vec<f64>,
    pub(super) n: Vec<[f64; 3]>,
    pub(super) in_arch: Vec<bool>,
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
fn classify(c: &Ctx, g: &Grid, i: usize, j: usize) -> Slot {
    let s = c.s;
    let f = |v: f32| v as f64;
    let zm = (g.pz[i] + g.pz[i + 1]) / 2.0;
    let z_bp = f(s.b_pillar_z);
    let sg_f = f(s.cowl_z) - 0.02;
    let sg_r = f(s.side_glass_rear_z);
    let (zf, zr) = (s.z_front() as f64, s.z_rear() as f64);
    let hi = c.lvl == 2;
    let ns_c = ((c.ns as f64 * 0.24).round() as usize).max(1);
    if j < 5 {
        return Slot::Trim;
    }
    let end_zone = zm > zf - f(s.nose_radius) * 0.9 || zm < zr + f(s.tail_radius).max(0.3) * 0.9;
    if j == 5 {
        return if s.cladding { Slot::Trim } else { Slot::Paint };
    }
    if j < c.j_belt {
        if s.cladding && j < c.j_c0 + ns_c {
            return Slot::Trim;
        }
        if end_zone && j < c.j_c0 && hi {
            return Slot::Trim;
        }
        return Slot::Paint;
    }
    if j < c.j_rail {
        if zm > sg_f || zm < sg_r {
            return Slot::Paint;
        }
        if zm > f(s.cowl_z) - 0.22 || (zm - z_bp).abs() < 0.05 {
            return Slot::Trim;
        }
        return Slot::Glass;
    }
    if j < c.j_top {
        return Slot::Paint;
    }
    let (cowl, ws, end, rw) = (
        f(s.cowl_z),
        f(s.windscreen_top_z),
        f(s.roof_end_z),
        f(s.rear_window_base_z),
    );
    if zm > cowl {
        return if zm < cowl + 0.075 {
            Slot::Trim
        } else {
            Slot::Paint
        };
    }
    if zm > ws {
        return Slot::Glass;
    }
    if zm > end - 0.02 {
        return Slot::Paint;
    }
    if zm > rw + 0.035 {
        return if !s.rear_glass || j == c.j_top {
            Slot::Paint
        } else {
            Slot::Glass
        };
    }
    if c.bed && zm > zr + 0.1 && j > c.j_top {
        return Slot::Trim;
    }
    Slot::Paint
}

/// Surface bombée d'une façade (avant ou arrière) : sert à poser feux, calandre et plaques.
pub(super) struct CapSurf {
    pub z0: f64,
    pub dir: f64,
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub xmax: f64,
    pub b: f64,
    pub bv: f64,
    y_c: f64,
    h_h: f64,
    pub y_bot: f64,
    pub y_belt: f64,
}

impl CapSurf {
    fn new(c: &Ctx, g: &Grid, end: f64) -> CapSurf {
        let nr = g.nr;
        let i = if end > 0.0 { g.pz.len() - 1 } else { 0 };
        let x: Vec<f64> = g.px[i * nr..(i + 1) * nr].to_vec();
        let y: Vec<f64> = g.py[i * nr..(i + 1) * nr].to_vec();
        let xmax = x.iter().cloned().fold(0.0, f64::max);
        let (b, bv) = cap_bulge(c, end);
        let y_c = lerp(y[2], y[c.j_belt], 0.46);
        let h_h = (y[c.j_belt] - y[2]) * 0.54;
        CapSurf {
            z0: g.pz[i],
            dir: end,
            y_bot: y[2],
            y_belt: y[c.j_belt],
            x,
            y,
            xmax,
            b,
            bv,
            y_c,
            h_h,
        }
    }
    /// Demi-largeur de la façade à la hauteur `yy`.
    pub fn xe(&self, yy: f64) -> f64 {
        let nr = self.x.len();
        for j in 2..nr - 1 {
            if self.y[j + 1] > self.y[j] + 1e-6 && yy >= self.y[j] && yy <= self.y[j + 1] {
                return lerp(
                    self.x[j],
                    self.x[j + 1],
                    (yy - self.y[j]) / (self.y[j + 1] - self.y[j]),
                );
            }
        }
        if yy < self.y[2] { self.x[2] } else { 0.001 }
    }
    fn m_of(&self, e: f64) -> f64 {
        (e / (0.55 * self.xmax)).min(1.0)
    }
    fn g_of(&self, yy: f64) -> f64 {
        (1.0 - ((yy - self.y_c) / self.h_h).powi(2)).max(0.0)
    }
    fn dg_of(&self, yy: f64) -> f64 {
        if self.g_of(yy) > 0.0 {
            -2.0 * (yy - self.y_c) / (self.h_h * self.h_h)
        } else {
            0.0
        }
    }
    fn a_of(&self, e: f64, yy: f64) -> f64 {
        self.b * self.m_of(e) + self.bv * self.g_of(yy) * (e / (0.3 * self.xmax)).min(1.0)
    }
    /// Profondeur (z) de la façade au point (x, y).
    pub fn z_at(&self, x: f64, yy: f64) -> f64 {
        let e = self.xe(yy).max(0.02);
        let sx = (x / e).clamp(-1.0, 1.0);
        self.z0 + self.dir * (1.0 - sx * sx) * self.a_of(e, yy)
    }
    /// Normale (unitaire) de la façade au point (x, y).
    pub fn n_at(&self, x: f64, yy: f64) -> [f64; 3] {
        let e = self.xe(yy).max(0.02);
        let sx = (x / e).clamp(-1.0, 1.0);
        let n = Vec3::new(
            (2.0 * sx * self.a_of(e, yy) / e) as f32,
            (-(1.0 - sx * sx) * self.bv * self.dg_of(yy)) as f32,
            self.dir as f32,
        )
        .normalize();
        [n.x as f64, n.y as f64, n.z as f64]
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

/// Une porte avant : pièce à part, avec sa charnière sur le bord avant.
pub struct Door {
    /// +1 : côté gauche (x > 0, le conducteur), -1 : côté droit.
    pub side: f32,
    /// Point de la charnière (axe vertical, vers le haut).
    pub hinge: [f32; 3],
    pub mesh: BodyMesh,
}

const LINER: [f32; 3] = [0.1, 0.092, 0.085];
const HEADLINER: [f32; 3] = [0.2, 0.195, 0.19];
const DOOR_PANEL: [f32; 3] = [0.05, 0.047, 0.045];
const DOOR_T: f64 = 0.06;

/// La coque, ses façades, ses portes : tout ce qui est « surface », prêt pour les détails.
pub(super) struct Kit<'a> {
    pub c: Ctx<'a>,
    pub g: Grid,
    pub caps: [CapSurf; 2],
    pub body: BodyMesh,
    pub doors: Vec<Door>,
}

impl<'a> Kit<'a> {
    pub fn cap(&self, end: f64) -> &CapSurf {
        if end > 0.0 {
            &self.caps[0]
        } else {
            &self.caps[1]
        }
    }

    /// Le côté gauche (x > 0) de la coupe à `z`, par rangée.
    fn rows_at(&self, z: f64) -> (Vec<f64>, Vec<f64>) {
        let mut x = vec![0.0; self.c.nr];
        let mut y = vec![0.0; self.c.nr];
        self.c.section(z, &mut x, &mut y, None);
        (x, y)
    }

    /// Point de la surface à la position `z`, rangée fractionnaire `rf`, du côté `side`.
    pub fn surf(&self, z: f64, rf: f64, side: f64) -> Vec3 {
        let (x, y) = self.rows_at(z);
        let j = (rf.floor() as usize).min(self.c.nr - 2);
        let f = rf - j as f64;
        Vec3::new(
            (side * lerp(x[j], x[j + 1], f)) as f32,
            lerp(y[j], y[j + 1], f) as f32,
            z as f32,
        )
    }

    /// Normale sortante de la surface au même point.
    pub fn surf_n(&self, z: f64, rf: f64, side: f64) -> Vec3 {
        let a = self.surf(z, (rf - 0.3).max(0.0), 1.0);
        let b = self.surf(z, (rf + 0.3).min(self.c.nr as f64 - 1.0), 1.0);
        let c = self.surf(z - 0.012, rf, 1.0);
        let d = self.surf(z + 0.012, rf, 1.0);
        let mut n = (b - a).cross(d - c).normalize_or_zero();
        n.x *= side as f32;
        n
    }

    /// Rangée fractionnaire du flanc qui porte la hauteur `y` à la position `z`.
    pub fn row_at_y(&self, z: f64, yy: f64) -> f64 {
        let (_, y) = self.rows_at(z);
        for j in self.c.j_c0..self.c.j_belt {
            if yy >= y[j] && yy <= y[j + 1] {
                return j as f64 + (yy - y[j]) / (y[j + 1] - y[j]).max(1e-6);
            }
        }
        if yy < y[self.c.j_c0] {
            self.c.j_c0 as f64
        } else {
            self.c.j_belt as f64
        }
    }

    /// Livrée de la police : noir, avec les portes et le toit blancs.
    pub fn paint_color(&self, zm: f64, j: usize) -> Option<[f32; 3]> {
        if !self.c.s.police() {
            return None;
        }
        let c = &self.c;
        let s = c.s;
        let z_d0 = c.zfa - c.ra - 0.11;
        let z_d2 = c.zra + c.ra + 0.075;
        let (black, white) = ([0.035, 0.036, 0.04], [1.0, 1.0, 1.0]);
        let white_on = if j < c.j_top {
            zm < z_d0 && zm > z_d2 && j >= 5
        } else {
            zm < s.windscreen_top_z as f64 + 0.02 && zm > s.roof_end_z as f64 - 0.02
        };
        Some(if white_on { white } else { black })
    }

    /// Construit coque, façades et portes. `zf` et `zr` sont les bouts de la surface lofée.
    fn build_once(spec: &'a BodySpec, lvl: Lod, zf: f64, zr: f64) -> Kit<'a> {
        let c = Ctx::new(spec, lvl, zf, zr);
        let g = build_grid(&c);
        let caps = [CapSurf::new(&c, &g, 1.0), CapSurf::new(&c, &g, -1.0)];
        let mut kit = Kit {
            c,
            g,
            caps,
            body: BodyMesh::default(),
            doors: Vec::new(),
        };
        kit.emit_shell();
        kit.emit_caps();
        kit
    }

    fn emit_shell(&mut self) {
        let hi = self.c.lvl == 2;
        let (nst, nr) = (self.g.pz.len(), self.g.nr);
        let c = &self.c;
        let s = c.s;
        let z_bp = s.b_pillar_z as f64;
        let z_d0 = c.zfa - c.ra - 0.11;
        let trunk = matches!(s.style, Style::Sedan);
        let liner_r = if trunk || c.bed {
            s.rear_window_base_z as f64 - 0.02
        } else {
            s.z_rear() as f64 + 0.1
        };
        let mut doors = [BodyMesh::default(), BodyMesh::default()];
        let mut body = BodyMesh::default();
        for (si, side) in [1.0_f64, -1.0].into_iter().enumerate() {
            for i in 0..nst - 1 {
                let wall = self.g.pz[i + 1] - self.g.pz[i] < 1e-6;
                let zm = (self.g.pz[i] + self.g.pz[i + 1]) / 2.0;
                for j in 0..nr - 1 {
                    let (a, b, cc, d) = (
                        i * nr + j,
                        i * nr + j + 1,
                        (i + 1) * nr + j,
                        (i + 1) * nr + j + 1,
                    );
                    let dr = hi
                        && !wall
                        && j >= c.j_c0
                        && j < c.j_rail
                        && self.g.pz[i] > z_bp - 1e-4
                        && self.g.pz[i + 1] < z_d0 + 1e-4;
                    let slot = if wall {
                        Slot::Trim
                    } else {
                        classify(c, &self.g, i, j)
                    };
                    let target = if dr { &mut doors[si] } else { &mut body };
                    let color = if slot == Slot::Paint {
                        self.paint_color(zm, j)
                    } else {
                        None
                    };
                    let g = &self.g;
                    let mk = |m: &mut MeshData, k: usize, z: f64| {
                        let n = g.n[k];
                        let p = [side * g.px[k], g.py[k], z];
                        let nn = [side * n[0], n[1], n[2]];
                        match color {
                            Some(col) => vert_c(m, p, nn, col),
                            None => vert(m, p, nn),
                        }
                    };
                    {
                        let m = &mut target[slot];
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
                    if dr && slot == Slot::Glass {
                        // la vitre d'une porte se voit des deux côtés une fois ouverte
                        let m = &mut target[Slot::Glass];
                        let ids: Vec<u32> = [
                            (a, g.pz[i]),
                            (b, g.pz[i]),
                            (cc, g.pz[i + 1]),
                            (d, g.pz[i + 1]),
                        ]
                        .iter()
                        .map(|&(k, z)| {
                            let n = g.n[k];
                            vert(
                                m,
                                [side * g.px[k], g.py[k], z],
                                [-side * n[0], -n[1], -n[2]],
                            )
                        })
                        .collect();
                        if side > 0.0 {
                            quad(m, ids[0], ids[2], ids[3], ids[1]);
                        } else {
                            quad(m, ids[0], ids[1], ids[3], ids[2]);
                        }
                    }
                    if dr && j < c.j_belt {
                        // panneau intérieur de la porte, un cran en retrait de la peau
                        let m = &mut target[Slot::Interior];
                        let n = [-side, 0.0, 0.0];
                        let pts = [
                            (a, g.pz[i]),
                            (b, g.pz[i]),
                            (cc, g.pz[i + 1]),
                            (d, g.pz[i + 1]),
                        ];
                        let ids: Vec<u32> = pts
                            .iter()
                            .map(|&(k, z)| {
                                vert_c(m, [side * (g.px[k] - DOOR_T), g.py[k], z], n, DOOR_PANEL)
                            })
                            .collect();
                        if side > 0.0 {
                            quad(m, ids[0], ids[2], ids[3], ids[1]);
                        } else {
                            quad(m, ids[0], ids[1], ids[3], ids[2]);
                        }
                    } else if hi
                        && !wall
                        && j >= c.j_c0
                        && slot != Slot::Glass
                        && zm < s.cowl_z as f64 + 0.03
                        && zm > liner_r
                    {
                        // doublure de l'habitacle : la face intérieure de la coque
                        let m = &mut target[Slot::Interior];
                        let o = 0.012;
                        let col = if j >= c.j_rail { HEADLINER } else { LINER };
                        let pts = [
                            (a, g.pz[i]),
                            (b, g.pz[i]),
                            (cc, g.pz[i + 1]),
                            (d, g.pz[i + 1]),
                        ];
                        let ids: Vec<u32> = pts
                            .iter()
                            .map(|&(k, z)| {
                                let n = g.n[k];
                                vert_c(
                                    m,
                                    [
                                        side * (g.px[k] - n[0] * o),
                                        g.py[k] - n[1] * o,
                                        z - n[2] * o,
                                    ],
                                    [-side * n[0], -n[1], -n[2]],
                                    col,
                                )
                            })
                            .collect();
                        if side > 0.0 {
                            quad(m, ids[0], ids[2], ids[3], ids[1]);
                        } else {
                            quad(m, ids[0], ids[1], ids[3], ids[2]);
                        }
                    }
                }
            }
        }
        self.body = body;
        if hi {
            self.emit_door_edges(&mut doors);
            // charnière : sur le bord avant de la porte, à fleur de peau
            let i_b = (0..nst).filter(|&i| self.g.pz[i] <= z_d0 + 1e-4).max();
            if let Some(ib) = i_b {
                for (si, side) in [1.0_f32, -1.0].into_iter().enumerate() {
                    let x = self.g.px[ib * nr + self.c.j_c0] as f32 * side;
                    let z = self.g.pz[ib] as f32;
                    self.doors.push(Door {
                        side,
                        hinge: [x, 0.0, z],
                        mesh: std::mem::take(&mut doors[si]),
                    });
                }
            }
        }
    }

    /// Chants des portes et feuillures : la porte est fermée sur ses bords, la caisse garde un
    /// jambage autour de l'ouverture et une marche de seuil jusqu'au plancher.
    fn emit_door_edges(&mut self, doors: &mut [BodyMesh; 2]) {
        let c = &self.c;
        let nr = self.g.nr;
        let z_bp = c.s.b_pillar_z as f64;
        let z_d0 = c.zfa - c.ra - 0.11;
        let (mut ia, mut ib) = (usize::MAX, usize::MAX);
        for (i, &z) in self.g.pz.iter().enumerate() {
            if ia == usize::MAX && z >= z_bp - 1e-4 {
                ia = i;
            }
            if z <= z_d0 + 1e-4 {
                ib = i;
            }
        }
        if ia == usize::MAX || ib == usize::MAX || ia >= ib {
            return;
        }
        let edge = [0.04, 0.038, 0.037];
        let jamb = [0.05, 0.047, 0.045];
        let fy = c.s.ground_clearance as f64 + 0.16;
        let xi = c.w2 - 0.1;
        for (si, side) in [1.0_f64, -1.0].into_iter().enumerate() {
            let g = &self.g;
            let o = |i: usize, j: usize, d: f64, dz: f64| {
                [
                    side * (g.px[i * nr + j] - d),
                    g.py[i * nr + j],
                    g.pz[i] + dz,
                ]
            };
            let q2 = |m: &mut MeshData, p: [[f64; 3]; 4], n: [f64; 3], col: [f32; 3]| {
                let ids: Vec<u32> = p.iter().map(|q| vert_c(m, *q, n, col)).collect();
                quad(m, ids[0], ids[1], ids[2], ids[3]);
                quad(m, ids[0], ids[3], ids[2], ids[1]);
            };
            for i in ia..ib {
                let dm = &mut doors[si][Slot::Interior];
                q2(
                    dm,
                    [
                        o(i, c.j_c0, 0.0, 0.0),
                        o(i + 1, c.j_c0, 0.0, 0.0),
                        o(i + 1, c.j_c0, DOOR_T, 0.0),
                        o(i, c.j_c0, DOOR_T, 0.0),
                    ],
                    [0.0, -1.0, 0.0],
                    edge,
                );
                q2(
                    dm,
                    [
                        o(i, c.j_belt, 0.01, 0.0),
                        o(i + 1, c.j_belt, 0.01, 0.0),
                        o(i + 1, c.j_belt, DOOR_T, 0.0),
                        o(i, c.j_belt, DOOR_T, 0.0),
                    ],
                    [0.0, 1.0, 0.0],
                    edge,
                );
                let bm = &mut self.body[Slot::Interior];
                q2(
                    bm,
                    [
                        o(i, c.j_c0, 0.0, 0.0),
                        o(i + 1, c.j_c0, 0.0, 0.0),
                        [side * xi, fy, g.pz[i + 1]],
                        [side * xi, fy, g.pz[i]],
                    ],
                    [0.0, 1.0, 0.0],
                    jamb,
                );
                q2(
                    bm,
                    [
                        o(i, c.j_rail, 0.0, 0.0),
                        o(i + 1, c.j_rail, 0.0, 0.0),
                        o(i + 1, c.j_rail, 0.07, 0.0),
                        o(i, c.j_rail, 0.07, 0.0),
                    ],
                    [0.0, -1.0, 0.0],
                    jamb,
                );
            }
            for j in c.j_c0..c.j_rail {
                if j < c.j_belt {
                    let dm = &mut doors[si][Slot::Interior];
                    q2(
                        dm,
                        [
                            o(ia, j, 0.0, 0.0),
                            o(ia, j + 1, 0.0, 0.0),
                            o(ia, j + 1, DOOR_T, 0.0),
                            o(ia, j, DOOR_T, 0.0),
                        ],
                        [0.0, 0.0, -1.0],
                        edge,
                    );
                    q2(
                        dm,
                        [
                            o(ib, j, 0.0, 0.0),
                            o(ib, j + 1, 0.0, 0.0),
                            o(ib, j + 1, DOOR_T, 0.0),
                            o(ib, j, DOOR_T, 0.0),
                        ],
                        [0.0, 0.0, 1.0],
                        edge,
                    );
                }
                let bm = &mut self.body[Slot::Interior];
                q2(
                    bm,
                    [
                        o(ia, j, 0.0, -0.004),
                        o(ia, j + 1, 0.0, -0.004),
                        o(ia, j + 1, 0.11, -0.004),
                        o(ia, j, 0.11, -0.004),
                    ],
                    [0.0, 0.0, 1.0],
                    jamb,
                );
                q2(
                    bm,
                    [
                        o(ib, j, 0.0, 0.004),
                        o(ib, j + 1, 0.0, 0.004),
                        o(ib, j + 1, 0.11, 0.004),
                        o(ib, j, 0.11, 0.004),
                    ],
                    [0.0, 0.0, -1.0],
                    jamb,
                );
            }
        }
    }

    /// Façades avant et arrière : un coussin qui bombe en largeur et en hauteur.
    fn emit_caps(&mut self) {
        for end in [1.0_f64, -1.0] {
            let cap = if end > 0.0 {
                &self.caps[0]
            } else {
                &self.caps[1]
            };
            let c = &self.c;
            let g = &self.g;
            let nr = g.nr;
            let i = if end > 0.0 { g.pz.len() - 1 } else { 0 };
            let (x, y) = (&cap.x, &cap.y);
            let nxs = [4usize, 8, 14][c.lvl];
            for j in 2..nr - 1 {
                if (y[j + 1] - y[j]).abs() < 1e-5 {
                    continue;
                }
                for k in 0..nxs {
                    let s0 = -1.0 + 2.0 * k as f64 / nxs as f64;
                    let s1 = -1.0 + 2.0 * (k + 1) as f64 / nxs as f64;
                    // feux et calandre sont posés dessus (`face`)
                    let slot = if j < 5 { Slot::Trim } else { Slot::Paint };
                    let color = if slot == Slot::Paint && c.s.police() {
                        Some([0.035, 0.036, 0.04])
                    } else {
                        None
                    };
                    let mesh = &mut self.body[slot];
                    let mut ids = [0u32; 4];
                    for (slotn, (jj, ss)) in [(j, s0), (j, s1), (j + 1, s1), (j + 1, s0)]
                        .into_iter()
                        .enumerate()
                    {
                        let e = x[jj].max(1e-4);
                        let px = e * ss;
                        let a = cap.a_of(e, y[jj]);
                        let mut n = Vec3::new(
                            (2.0 * ss * a / e) as f32,
                            (-(1.0 - ss * ss) * cap.bv * cap.dg_of(y[jj])) as f32,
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
                        let p = [px, y[jj], cap.z0 + end * (1.0 - ss * ss) * a];
                        let nn = [n.x as f64, n.y as f64, n.z as f64];
                        ids[slotn] = match color {
                            Some(col) => vert_c(mesh, p, nn, col),
                            None => vert(mesh, p, nn),
                        };
                    }
                    if end > 0.0 {
                        quad(mesh, ids[0], ids[1], ids[2], ids[3]);
                    } else {
                        quad(mesh, ids[0], ids[3], ids[2], ids[1]);
                    }
                }
            }
        }
    }

    /// Les deux passes (recalage des bouts), puis les arêtes vives.
    pub fn build(spec: &'a BodySpec, lvl: Lod) -> Kit<'a> {
        let lvl = lvl.min(2);
        let (zf, zr) = (spec.z_front() as f64, spec.z_rear() as f64);
        // 1re passe : bouts de la coque en retrait du bombé de la façade ; on mesure ce qui dépasse.
        let probe = Ctx::new(spec, lvl, zf, zr);
        let (bf, _) = cap_bulge(&probe, 1.0);
        let (br, _) = cap_bulge(&probe, -1.0);
        let (e0f, e0r) = (
            zf - (bf + spec.nose_bulge as f64),
            zr + (br + spec.tail_bulge as f64),
        );
        let first = Kit::build_once(spec, lvl, e0f, e0r);
        let (lo, hi) = extent_z(&first.body);
        // 2e passe : on recale pour que la longueur soit celle de la fiche
        let (e1f, e1r) = (e0f + (zf - hi as f64), e0r + (zr - lo as f64));
        let mut kit = Kit::build_once(spec, lvl, e1f, e1r);
        let deg = spec.crease_deg;
        let sharp = |b: &mut BodyMesh| {
            let mut parts: Vec<&mut MeshData> = b
                .slots
                .iter_mut()
                .enumerate()
                .filter(|(i, _)| {
                    matches!(
                        Slot::ALL[*i],
                        Slot::Paint | Slot::Glass | Slot::Trim | Slot::Lens
                    )
                })
                .map(|(_, m)| m)
                .collect();
            crease_normals(&mut parts, deg);
        };
        sharp(&mut kit.body);
        for d in &mut kit.doors {
            sharp(&mut d.mesh);
        }
        kit
    }
}

/// Recalcule les normales : une arête plus vive que `crease_deg` reste vive, le reste est lissé.
/// Les sommets sont rapprochés par position, d'une pièce à l'autre. Les couleurs et les UV
/// suivent leur sommet.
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
            if let Some(c) = m.colors.get(vi as usize) {
                nm.colors.push(*c);
            }
            if let Some(uv) = m.uvs.get(vi as usize) {
                nm.uvs.push(*uv);
            }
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
    for (_, part) in m.iter() {
        for p in &part.positions {
            lo = lo.min(p[2]);
            hi = hi.max(p[2]);
        }
    }
    (lo, hi)
}
