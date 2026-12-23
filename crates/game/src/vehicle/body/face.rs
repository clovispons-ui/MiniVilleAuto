//! Faces avant et arrière : phares, calandre, prises d'air, plaques, feux arrière, diffuseur et
//! échappements. Chaque pièce est dessinée **sur** la coque : on donne son contour en coordonnées
//! de façade, la surface s'occupe du relief.
//!
//! Coordonnées de façade `(t, f)` : `t` va de 0 (milieu) à 1 (coin), signé selon le côté ; au-delà
//! de 1, le point passe sur le flanc, à `t - 1` mètres du coin. `f` va de 0 (bas du pare-chocs) à
//! 1 (haut de la façade).

use bevy::math::Vec3;

use super::loft::{Kit, Slot};
use super::mesh::{Point, disc, sheet, strip, tube};
use super::spec::{Face, Style};
use crate::map::MeshData;

/// Contour d'une pièce : pour des `t` croissants, bas et haut `(t, f_bas, f_haut)`.
type Outline<'a> = &'a [(f64, f64, f64)];

const LIFT: f64 = 0.004;

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Bas et haut d'un contour à l'abscisse `t`.
fn span(keys: Outline, t: f64) -> (f64, f64) {
    let k = keys
        .windows(2)
        .find(|w| t <= w[1].0)
        .unwrap_or(&keys[keys.len() - 2..]);
    let u = ((t - k[0].0) / (k[1].0 - k[0].0)).clamp(0.0, 1.0);
    (lerp(k[0].1, k[1].1, u), lerp(k[0].2, k[1].2, u))
}

/// Partie d'un contour : de `a` à `b` en longueur, de `v0` à `v1` en hauteur (fractions).
fn part(keys: Outline, (a, b): (f64, f64), (v0, v1): (f64, f64)) -> Vec<(f64, f64, f64)> {
    let (t0, t1) = (keys[0].0, keys[keys.len() - 1].0);
    let (ta, tb) = (lerp(t0, t1, a), lerp(t0, t1, b));
    let mut ts = vec![ta];
    ts.extend(keys.iter().map(|k| k.0).filter(|t| *t > ta && *t < tb));
    ts.push(tb);
    ts.into_iter()
        .map(|t| {
            let (lo, hi) = span(keys, t);
            (t, lerp(lo, hi, v0), lerp(lo, hi, v1))
        })
        .collect()
}

/// Fractions (0 compris, 1 exclu) où couper le segment de `a` à `b` pour suivre la façade : tous
/// les `step`, et quatre fois plus serré autour du coin, qui tourne court.
fn steps(a: f64, b: f64, step: f64) -> Vec<f64> {
    if (b - a).abs() < 1e-6 {
        return vec![0.0, 0.5];
    }
    let mut out = vec![0.0];
    loop {
        let u = out[out.len() - 1];
        let t = lerp(a, b, u).abs();
        let next = u + if (0.96..1.10).contains(&t) {
            step / 4.0
        } else {
            step
        } / (b - a).abs();
        // on s'arrête au coin plutôt que de le couper
        let corner = [1.0, -1.0]
            .map(|c| (c - a) / (b - a))
            .into_iter()
            .find(|c| *c > u + 1e-6 && *c < next);
        let next = corner.unwrap_or(next);
        if next >= 1.0 - 1e-6 {
            return out;
        }
        out.push(next);
    }
}

/// Dessin d'une face avant.
struct Front {
    lamp: Outline<'static>,
    /// Calandre haute, si elle existe, et prise d'air basse (contours sur toute la largeur).
    grille: Option<Outline<'static>>,
    intake: Outline<'static>,
    /// Barres verticales au lieu d'horizontales.
    upright: bool,
    plate: f64,
}

fn front_of(face: Face) -> Front {
    match face {
        Face::Classic => Front {
            lamp: &[
                (0.50, 0.69, 0.82),
                (0.76, 0.62, 0.88),
                (1.0, 0.60, 0.92),
                (1.17, 0.74, 0.90),
            ],
            grille: Some(&[
                (-0.42, 0.66, 0.80),
                (-0.34, 0.50, 0.85),
                (0.34, 0.50, 0.85),
                (0.42, 0.66, 0.80),
            ]),
            intake: &[
                (-0.66, 0.14, 0.24),
                (-0.56, 0.09, 0.32),
                (0.56, 0.09, 0.32),
                (0.66, 0.14, 0.24),
            ],
            upright: false,
            plate: 0.38,
        },
        Face::Small => Front {
            lamp: &[
                (0.56, 0.62, 0.82),
                (0.74, 0.52, 0.92),
                (1.0, 0.52, 0.95),
                (1.13, 0.66, 0.93),
            ],
            grille: Some(&[(-0.52, 0.71, 0.77), (0.52, 0.71, 0.77)]),
            intake: &[
                (-0.60, 0.16, 0.30),
                (-0.48, 0.09, 0.50),
                (0.48, 0.09, 0.50),
                (0.60, 0.16, 0.30),
            ],
            upright: false,
            plate: 0.40,
        },
        Face::Luxe => Front {
            lamp: &[
                (0.52, 0.70, 0.88),
                (0.8, 0.66, 0.90),
                (1.0, 0.65, 0.92),
                (1.16, 0.77, 0.91),
            ],
            grille: Some(&[
                (-0.44, 0.52, 0.86),
                (-0.36, 0.34, 0.92),
                (0.36, 0.34, 0.92),
                (0.44, 0.52, 0.86),
            ]),
            intake: &[
                (-0.78, 0.10, 0.20),
                (-0.70, 0.07, 0.24),
                (0.70, 0.07, 0.24),
                (0.78, 0.10, 0.20),
            ],
            upright: true,
            plate: 0.30,
        },
        Face::Sport => Front {
            lamp: &[
                (0.46, 0.74, 0.78),
                (0.76, 0.66, 0.86),
                (1.0, 0.65, 0.92),
                (1.28, 0.86, 0.94),
            ],
            grille: None,
            intake: &[
                (-0.58, 0.24, 0.34),
                (-0.46, 0.10, 0.54),
                (0.46, 0.10, 0.54),
                (0.58, 0.24, 0.34),
            ],
            upright: false,
            plate: 0.42,
        },
        Face::Work => Front {
            lamp: &[
                (0.62, 0.50, 0.80),
                (0.80, 0.44, 0.90),
                (1.0, 0.44, 0.93),
                (1.09, 0.54, 0.90),
            ],
            grille: Some(&[
                (-0.54, 0.44, 0.74),
                (-0.50, 0.42, 0.78),
                (0.50, 0.42, 0.78),
                (0.54, 0.44, 0.74),
            ]),
            intake: &[(-0.50, 0.09, 0.22), (0.50, 0.09, 0.22)],
            upright: false,
            plate: 0.31,
        },
    }
}

/// Feux arrière, hauteur de la plaque, et bandeau lumineux entre les feux.
fn rear_of(face: Face) -> (Outline<'static>, f64, bool) {
    match face {
        Face::Classic => (
            &[
                (0.50, 0.68, 0.84),
                (0.72, 0.63, 0.88),
                (1.0, 0.61, 0.90),
                (1.24, 0.72, 0.89),
            ],
            0.56,
            false,
        ),
        Face::Small => (
            &[
                (0.66, 0.56, 0.90),
                (0.84, 0.48, 0.95),
                (1.0, 0.47, 0.96),
                (1.12, 0.62, 0.95),
            ],
            0.56,
            false,
        ),
        Face::Luxe => (
            &[
                (0.46, 0.73, 0.84),
                (0.8, 0.68, 0.88),
                (1.0, 0.66, 0.90),
                (1.22, 0.76, 0.89),
            ],
            0.54,
            true,
        ),
        Face::Sport => (
            &[
                (0.40, 0.77, 0.84),
                (0.74, 0.70, 0.88),
                (1.0, 0.68, 0.90),
                (1.28, 0.82, 0.89),
            ],
            0.40,
            true,
        ),
        Face::Work => (
            &[
                (0.80, 0.42, 0.88),
                (0.86, 0.40, 0.92),
                (1.0, 0.40, 0.92),
                (1.05, 0.46, 0.90),
            ],
            0.38,
            false,
        ),
    }
}

impl Kit<'_> {
    /// Point et normale de la façade `end` (+1 avant, -1 arrière) aux coordonnées `(t, f)`.
    pub(super) fn face(&self, end: f64, t: f64, f: f64) -> Point {
        let cap = self.cap(end);
        let (a, side) = (t.abs(), if t < 0.0 { -1.0 } else { 1.0 });
        let y = lerp(cap.y_bot, cap.y_belt, f);
        let z = cap.z0 - end * (a - 1.0).max(0.002);
        let row = self.row_at_y(z, y);
        let shell = self.surf_n(z, row, side);
        if a > 1.0 {
            return (self.surf(z, row, side), shell);
        }
        let x = side * a * cap.xe(y);
        let n = Vec3::from(cap.n_at(x, y).map(|v| v as f32));
        // Le coin est rond : la normale rejoint celle du flanc.
        let w = (((a - 0.55) / 0.45).max(0.0).powi(2)) as f32;
        let p = [x, y, cap.z_at(x, y)].map(|v| v as f32);
        (Vec3::from(p), (n * (1.0 - w) + shell * w).normalize_or(n))
    }

    /// Décollement d'une pièce : plus grand aux niveaux grossiers, où la coque est à facettes.
    fn lift(&self, off: f64) -> f32 {
        (off * [4.0, 2.0, 1.0][self.c.lvl]) as f32
    }

    /// Une plaque au contour `keys`, d'un seul tenant.
    fn panel(&mut self, slot: Slot, end: f64, keys: Outline, off: f64) {
        self.panel_on(slot, end, keys, off, 1.0);
    }

    /// La même, ou son reflet de l'autre côté de l'axe (`side` = -1).
    fn panel_on(&mut self, slot: Slot, end: f64, keys: Outline, off: f64, side: f64) {
        let step = [0.4, 0.18, 0.05][self.c.lvl];
        let mut ts = Vec::new();
        for w in keys.windows(2) {
            ts.extend(
                steps(w[0].0, w[1].0, step)
                    .into_iter()
                    .map(|u| lerp(w[0].0, w[1].0, u)),
            );
        }
        ts.push(keys[keys.len() - 1].0);
        let height = keys.iter().map(|k| k.2 - k.1).fold(0.0, f64::max);
        let nf = ((height / [0.5, 0.2, 0.07][self.c.lvl]).ceil() as usize).max(1);
        let lift = self.lift(off);
        let rows: Vec<Vec<Point>> = (0..=nf)
            .map(|i| {
                ts.iter()
                    .map(|&t| {
                        let (lo, hi) = span(keys, t);
                        let (p, n) = self.face(end, t * side, lerp(lo, hi, i as f64 / nf as f64));
                        (p + n * lift, n)
                    })
                    .collect()
            })
            .collect();
        sheet(&mut self.body[slot], &rows, false);
    }

    /// La même pièce des deux côtés.
    fn pair(&mut self, slot: Slot, end: f64, keys: Outline, off: f64) {
        for side in [1.0, -1.0] {
            self.panel_on(slot, end, keys, off, side);
        }
    }

    /// Un filet de demi-largeur `hw` (m) le long de points `(t, f)`.
    fn line(&mut self, slot: Slot, end: f64, path: &[(f64, f64)], hw: f32, off: f64) {
        let step = [0.4, 0.15, 0.05][self.c.lvl];
        let mut pts = Vec::new();
        for w in path.windows(2) {
            let rise = ((w[1].1 - w[0].1).abs() / (w[1].0 - w[0].0).abs().max(1e-6)).max(1.0);
            for u in steps(w[0].0, w[1].0, step / rise) {
                pts.push(self.face(end, lerp(w[0].0, w[1].0, u), lerp(w[0].1, w[1].1, u)));
            }
        }
        let Some(last) = path.last() else { return };
        pts.push(self.face(end, last.0, last.1));
        let lift = self.lift(off);
        strip(
            &mut self.body[slot],
            &pts,
            hw * [2.5, 1.5, 1.0][self.c.lvl],
            lift,
        );
    }

    fn lines(&mut self, slot: Slot, end: f64, path: &[(f64, f64)], hw: f32, off: f64) {
        self.line(slot, end, path, hw, off);
        let other: Vec<_> = path.iter().map(|p| (-p.0, p.1)).collect();
        self.line(slot, end, &other, hw, off);
    }

    /// Tour d'un contour, en filet fermé.
    fn outline(&mut self, slot: Slot, end: f64, keys: Outline, hw: f32, off: f64) {
        let mut path: Vec<_> = keys.iter().map(|k| (k.0, k.1)).collect();
        path.extend(keys.iter().rev().map(|k| (k.0, k.2)));
        path.push((keys[0].0, keys[0].1));
        self.line(slot, end, &path, hw, off);
    }

    /// Plaque d'immatriculation de 52 × 11 cm, lisible de l'extérieur, sur son support noir.
    fn plate(&mut self, end: f64, f: f64) {
        let cap = self.cap(end);
        let (y, h) = (lerp(cap.y_bot, cap.y_belt, f), cap.y_belt - cap.y_bot);
        let wide = cap.xe(y);
        let rows = |kit: &Self, w: f64, dy: f64, off: f64| -> Vec<Vec<Point>> {
            let nx = [1, 2, 6][kit.c.lvl];
            [dy, -dy]
                .map(|d| {
                    (0..=nx)
                        .map(|k| {
                            let x = lerp(-w, w, k as f64 / nx as f64) * end;
                            let (p, n) = kit.face(end, x / wide, f + d / h);
                            (p + n * kit.lift(off), n)
                        })
                        .collect()
                })
                .to_vec()
        };
        let back = rows(self, 0.275, 0.066, 0.009);
        let front = rows(self, 0.26, 0.055, 0.013);
        sheet(&mut self.body[Slot::Matte], &back, false);
        sheet(&mut self.body[Slot::Plate], &front, true);
    }

    /// Pastille ronde ou ovale posée sur la façade.
    fn spot(&mut self, slot: Slot, end: f64, (t, f): (f64, f64), r: [f32; 2], off: f64, dome: f32) {
        let (p, n) = self.face(end, t, f);
        let at = (p + n * self.lift(off), n);
        let seg = [6, 10, 20][self.c.lvl];
        disc(&mut self.body[slot], at, Vec3::Y, r, seg, dome);
    }

    pub(super) fn add_front(&mut self) {
        let look = self.c.s.face;
        let front = front_of(look);
        let lvl = self.c.lvl;
        let height = (self.cap(1.0).y_belt - self.cap(1.0).y_bot) as f32;
        // pare-chocs en plastique des utilitaires, sous tout le reste
        if look == Face::Work {
            self.panel(
                Slot::Matte,
                1.0,
                &[
                    (-1.24, 0.03, 0.36),
                    (-1.0, 0.03, 0.40),
                    (1.0, 0.03, 0.40),
                    (1.24, 0.03, 0.36),
                ],
                LIFT * 0.6,
            );
        }
        // calandre : fond noir, barres, cadre
        for (keys, main) in [(front.grille, true), (Some(front.intake), false)] {
            let Some(keys) = keys else { continue };
            self.panel(Slot::Matte, 1.0, keys, LIFT);
            if lvl == 0 {
                continue;
            }
            let (t0, t1) = (keys[1].0.min(-0.3), keys[keys.len() - 2].0.max(0.3));
            let bars = Slot::Chrome;
            let bright = main && !matches!(look, Face::Work | Face::Small);
            let slot = if bright { bars } else { Slot::Gloss };
            if main && front.upright {
                let n = if lvl == 2 { 17 } else { 9 };
                for k in 0..n {
                    let t = lerp(t0, t1, (k as f64 + 0.5) / n as f64);
                    let (lo, hi) = span(keys, t);
                    self.line(
                        slot,
                        1.0,
                        &[(t, lo + 0.02), (t, hi - 0.02)],
                        0.006,
                        LIFT * 2.0,
                    );
                }
            } else {
                let h = keys[1].2 - keys[1].1;
                let n = ((h / 0.075) as usize).clamp(1, if lvl == 2 { 6 } else { 3 });
                for k in 1..=n {
                    let f = lerp(keys[1].1, keys[1].2, k as f64 / (n + 1) as f64);
                    self.line(
                        slot,
                        1.0,
                        &[(t0 * 0.98, f), (t1 * 0.98, f)],
                        0.006,
                        LIFT * 2.0,
                    );
                }
            }
            if bright && lvl == 2 {
                self.outline(Slot::Chrome, 1.0, keys, 0.008, LIFT * 2.4);
            }
        }
        // antibrouillards dans leur niche, et lame sous le pare-chocs
        if lvl > 0 {
            let (a, b) = if look == Face::Sport {
                (0.70, 0.94)
            } else {
                (0.74, 0.93)
            };
            let top = if look == Face::Sport { 0.44 } else { 0.30 };
            self.pair(
                Slot::Matte,
                1.0,
                &[(a, 0.13, top - 0.08), (b, 0.12, top)],
                LIFT * 1.5,
            );
            if look != Face::Sport && lvl == 2 {
                for t in [-0.84, 0.84] {
                    self.spot(
                        Slot::Chrome,
                        1.0,
                        (t, 0.20),
                        [0.034, 0.034],
                        LIFT * 2.2,
                        0.0,
                    );
                    self.spot(
                        Slot::Gloss,
                        1.0,
                        (t, 0.20),
                        [0.026, 0.026],
                        LIFT * 2.6,
                        0.008,
                    );
                }
            }
            if look == Face::Sport {
                self.panel(
                    Slot::Gloss,
                    1.0,
                    &[(-1.1, 0.01, 0.05), (0.0, 0.01, 0.07), (1.1, 0.01, 0.05)],
                    LIFT * 3.0,
                );
            }
        }
        // phares : boîtier noir laqué, deux optiques, feu de jour, clignotant dans l'angle
        let lamp = front.lamp;
        self.pair(Slot::Gloss, 1.0, lamp, LIFT * 1.2);
        for u in [0.30, 0.62] {
            let t = lerp(lamp[0].0, 1.0, u);
            let (lo, hi) = span(lamp, t);
            let r = (((hi - lo) as f32) * height * 0.36).min(0.058);
            let f = lerp(lo, hi, 0.52);
            for t in [t, -t] {
                if lvl > 0 {
                    self.spot(Slot::Chrome, 1.0, (t, f), [r, r], LIFT * 1.7, 0.0);
                }
                self.spot(
                    Slot::Head,
                    1.0,
                    (t, f),
                    [r * 0.8, r * 0.8],
                    LIFT * 2.0,
                    r * 0.25,
                );
            }
        }
        let low = part(lamp, (0.03, 0.97), (0.10, 0.90));
        let path: Vec<_> = low.iter().map(|k| (k.0, k.1)).collect();
        self.lines(Slot::Drl, 1.0, &path, 0.007, LIFT * 2.0);
        let corner = part(lamp, (0.84, 0.96), (0.35, 0.80));
        self.pair(Slot::Indicator, 1.0, &corner, LIFT * 1.9);
        self.plate(1.0, front.plate);
        if lvl > 0 {
            let f = front.grille.map_or(0.76, |g| {
                let (lo, hi) = span(g, 0.0);
                if hi - lo > 0.2 {
                    lerp(lo, hi, 0.70)
                } else {
                    0.88
                }
            });
            self.badge(1.0, f);
        }
    }

    /// Écusson inventé : un ovale chromé, un fond noir et deux barres.
    fn badge(&mut self, end: f64, f: f64) {
        self.spot(Slot::Chrome, end, (0.0, f), [0.052, 0.042], LIFT * 3.2, 0.0);
        self.spot(Slot::Gloss, end, (0.0, f), [0.042, 0.033], LIFT * 3.6, 0.0);
        if self.c.lvl == 2 {
            for t in [-0.014, 0.014] {
                let path = [(t, f - 0.03), (t, f + 0.03)];
                self.line(Slot::Chrome, end, &path, 0.004, LIFT * 4.0);
            }
        }
    }

    pub(super) fn add_rear(&mut self) {
        let s = self.c.s;
        let (look, lvl) = (s.face, self.c.lvl);
        let (lamp, plate, bar) = rear_of(look);
        // bouclier : plastique des utilitaires et des SUV, diffuseur des autres
        if look == Face::Work || s.cladding {
            self.panel(
                Slot::Matte,
                -1.0,
                &[
                    (-1.2, 0.03, 0.24),
                    (-1.0, 0.03, 0.27),
                    (1.0, 0.03, 0.27),
                    (1.2, 0.03, 0.24),
                ],
                LIFT * 0.6,
            );
        } else if lvl > 0 {
            self.panel(
                Slot::Matte,
                -1.0,
                &[
                    (-0.72, 0.02, 0.05),
                    (-0.58, 0.02, 0.16),
                    (0.58, 0.02, 0.16),
                    (0.72, 0.02, 0.05),
                ],
                LIFT,
            );
            let fins = if look == Face::Sport { 6 } else { 0 };
            for k in 0..fins {
                let t = lerp(-0.42, 0.42, k as f64 / (fins - 1) as f64);
                self.line(
                    Slot::Gloss,
                    -1.0,
                    &[(t, 0.02), (t, 0.15)],
                    0.007,
                    LIFT * 5.0,
                );
            }
        }
        // feux : verre rouge, signature lumineuse, stop, clignotant, recul
        self.pair(Slot::Lens, -1.0, lamp, LIFT);
        let edge = part(lamp, (0.04, 0.95), (0.13, 0.87));
        let mut path: Vec<_> = edge.iter().map(|k| (k.0, k.1)).collect();
        path.extend(edge.iter().rev().map(|k| (k.0, k.2)));
        self.lines(Slot::Tail, -1.0, &path, 0.008, LIFT * 1.7);
        for (slot, along) in [
            (Slot::Brake, (0.46, 0.80)),
            (Slot::Indicator, (0.28, 0.42)),
            (Slot::Reverse, (0.12, 0.24)),
        ] {
            let keys = part(lamp, along, (0.32, 0.68));
            self.pair(slot, -1.0, &keys, LIFT * 1.7);
        }
        if bar && lvl > 0 {
            let (lo, hi) = (lamp[0].1, lamp[0].2);
            let t = lamp[0].0;
            self.panel(Slot::Lens, -1.0, &[(-t, lo, hi), (t, lo, hi)], LIFT);
            let mid = (lo + hi) / 2.0;
            self.line(Slot::Tail, -1.0, &[(-t, mid), (t, mid)], 0.008, LIFT * 1.7);
        }
        self.plate(-1.0, plate);
        if lvl == 0 {
            return;
        }
        self.pair(
            Slot::Lens,
            -1.0,
            &[(0.74, 0.30, 0.34), (0.94, 0.30, 0.34)],
            LIFT * 1.6,
        );
        if s.style != Style::Truck {
            self.badge(-1.0, if bar { 0.95 } else { 0.78 });
            // jonc au-dessus de la plaque
            self.line(
                Slot::Chrome,
                -1.0,
                &[(-0.36, plate + 0.17), (0.36, plate + 0.17)],
                0.009,
                LIFT * 2.0,
            );
        }
        self.add_exhausts();
    }

    fn add_exhausts(&mut self) {
        let look = self.c.s.face;
        let at: &[f64] = match look {
            Face::Sport => &[-0.64, -0.50, 0.50, 0.64],
            Face::Luxe => &[-0.62, 0.62],
            Face::Work => &[0.60],
            _ => &[-0.60, -0.50],
        };
        let r = if look == Face::Sport { 0.042 } else { 0.032 };
        for &t in at {
            let (p, _) = self.face(-1.0, t, 0.06);
            let back = Vec3::new(0.0, 0.0, -0.012);
            let ends = [p - back * 10.0, p + back];
            let sides = [6, 10, 16][self.c.lvl];
            tube(&mut self.body[Slot::Chrome], &ends, r, sides);
            let mut hole = MeshData::default();
            disc(
                &mut hole,
                (ends[1], Vec3::NEG_Z),
                Vec3::Y,
                [r * 0.99; 2],
                sides,
                0.0,
            );
            super::mesh::append(
                &mut self.body[Slot::Matte],
                &hole,
                bevy::math::Mat4::IDENTITY,
                None,
            );
        }
    }

    /// Joints de la face arrière : pare-chocs, coffre ou hayon, portes battantes.
    pub(super) fn add_rear_joints(&mut self) {
        let s = self.c.s;
        let (hw, off) = (0.0035, 0.0012);
        let low = if s.face == Face::Work || s.cladding {
            0.28
        } else {
            0.38
        };
        let zb = self.c.zr;
        let to_arch = 1.0 + (self.c.zra - self.c.ra - 0.03 - zb).max(0.02);
        self.lines(
            Slot::Matte,
            -1.0,
            &[(0.0, low), (1.0, low), (to_arch, low)],
            hw,
            off,
        );
        match s.style {
            Style::Sedan => {
                let out = rear_of(s.face).0[0].0 + 0.08;
                self.lines(
                    Slot::Matte,
                    -1.0,
                    &[(0.82, 0.985), (0.80, 0.93), (out, 0.90), (out - 0.02, low)],
                    hw,
                    off,
                );
            }
            Style::Hatch | Style::Suv => {
                self.lines(Slot::Matte, -1.0, &[(0.90, 0.985), (0.84, low)], hw, off);
            }
            Style::Van => {
                self.line(Slot::Matte, -1.0, &[(0.0, 0.985), (0.0, low)], hw, off);
                self.lines(Slot::Matte, -1.0, &[(0.94, 0.985), (0.94, low)], hw, off);
            }
            Style::Truck => {}
        }
        // avant : du bas du phare au passage de roue
        let lamp = front_of(s.face).lamp;
        let (t, lo, _) = lamp[lamp.len() - 2];
        let to_arch = 1.0 + (self.c.zf - self.c.zfa - self.c.ra - 0.03).max(0.02);
        self.lines(Slot::Matte, 1.0, &[(t, lo), (to_arch, lo - 0.04)], hw, off);
    }
}
