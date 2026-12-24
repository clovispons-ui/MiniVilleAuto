//! Meubles et marchandises des intérieurs, bâtis avec les formes de `set`. Chaque meuble est
//! dessiné dos au mur : l'arrière en z = 0, l'avant vers +Z, centré en x = 0, posé à y = 0.

use super::print;
use super::set::{P3, Rgb, Set, Skin, mix, shade};

pub const OAK: Rgb = [0.62, 0.45, 0.29];
pub const WALNUT: Rgb = [0.34, 0.22, 0.14];
pub const PINE: Rgb = [0.78, 0.62, 0.43];
pub const WHITE: Rgb = [0.93, 0.92, 0.89];
pub const BLACK: Rgb = [0.07, 0.07, 0.08];
pub const STEEL: Rgb = [0.72, 0.74, 0.77];
pub const BRASS: Rgb = [0.80, 0.62, 0.30];
pub const GLASS: Rgb = [0.75, 0.88, 0.92];
const WARM: Rgb = [1.0, 0.86, 0.64];
const COOL: Rgb = [0.92, 0.97, 1.0];

/// Ce qu'on trouve sur une étagère.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goods {
    Boxes,
    Medicine,
    Cans,
    Jars,
    Bottles,
    Books,
    Shoes,
    Folded,
    Bread,
    Gadgets,
    Bags,
    Paint,
    Meat,
    Glasses,
}

const LABELS: [Rgb; 9] = [
    [0.80, 0.18, 0.16],
    [0.95, 0.74, 0.18],
    [0.20, 0.46, 0.72],
    [0.30, 0.58, 0.28],
    [0.94, 0.92, 0.86],
    [0.88, 0.46, 0.16],
    [0.48, 0.26, 0.52],
    [0.16, 0.18, 0.26],
    [0.36, 0.66, 0.66],
];
const CLOTH: [Rgb; 9] = [
    [0.17, 0.20, 0.32],
    [0.84, 0.82, 0.76],
    [0.56, 0.20, 0.20],
    [0.30, 0.36, 0.28],
    [0.10, 0.10, 0.12],
    [0.66, 0.54, 0.40],
    [0.40, 0.52, 0.66],
    [0.76, 0.48, 0.46],
    [0.46, 0.46, 0.48],
];
const LEATHER: [Rgb; 5] = [
    [0.10, 0.09, 0.09],
    [0.36, 0.20, 0.12],
    [0.62, 0.42, 0.26],
    [0.90, 0.88, 0.84],
    [0.52, 0.14, 0.14],
];
const BINDINGS: [Rgb; 8] = [
    [0.44, 0.14, 0.13],
    [0.14, 0.24, 0.36],
    [0.20, 0.32, 0.22],
    [0.80, 0.70, 0.50],
    [0.88, 0.86, 0.80],
    [0.32, 0.22, 0.16],
    [0.62, 0.44, 0.18],
    [0.12, 0.12, 0.14],
];

/// Une bouteille ou un flacon.
fn bottle(s: &mut Set, at: P3, r: f32, h: f32, color: Rgb) {
    s.lathe(
        Skin::Satin,
        at,
        &[
            (r, 0.0),
            (r, h * 0.58),
            (r * 0.42, h * 0.76),
            (r * 0.36, h),
            (0.0, h),
        ],
        7,
        color,
    );
}

/// Remplit une planche de largeur `w` et de profondeur `d`, avec `room` m au-dessus d'elle. Les
/// articles vont par séries identiques, comme dans un vrai rayon.
pub fn stock_shelf(s: &mut Set, goods: Goods, w: f32, d: f32, room: f32) {
    let mut x = -w / 2.0 + 0.03;
    let end = w / 2.0 - 0.03;
    let front = d * 0.86;
    while x < end {
        let run = 2 + (s.roll() * 4.0) as usize;
        let color = s.pick(&LABELS);
        let gap_after = s.roll() < 0.12;
        match goods {
            Goods::Boxes | Goods::Medicine => {
                let small = goods == Goods::Medicine;
                let (bw, bh) = if small {
                    (s.between(0.06, 0.11), s.between(0.07, 0.13))
                } else {
                    (s.between(0.10, 0.19), s.between(0.16, 0.30))
                };
                let bh = bh.min(room * 0.86);
                let base = if small {
                    mix(color, WHITE, 0.62)
                } else {
                    color
                };
                for _ in 0..run {
                    if x + bw > end {
                        break;
                    }
                    let c = [x + bw / 2.0, 0.0, front / 2.0];
                    s.cube(Skin::Matte, c, [bw * 0.94, bh, front], base);
                    // Bandeau de marque sur la face avant.
                    s.slab(
                        Skin::Satin,
                        [x + bw * 0.10, bh * 0.55, front],
                        [x + bw * 0.84, bh * 0.82, front + 0.003],
                        if small {
                            color
                        } else {
                            mix(color, WHITE, 0.75)
                        },
                    );
                    x += bw;
                }
            }
            Goods::Cans | Goods::Jars | Goods::Paint => {
                let (r, h) = match goods {
                    Goods::Cans => (0.036, 0.11),
                    Goods::Jars => (0.042, 0.14),
                    _ => (0.085, 0.20),
                };
                for _ in 0..run {
                    if x + 2.0 * r > end {
                        break;
                    }
                    let rows = ((front / (2.0 * r)) as usize).clamp(1, 2);
                    for k in 0..rows {
                        let at = [x + r, 0.0, front - r - 2.05 * r * k as f32];
                        let body = if goods == Goods::Paint { STEEL } else { color };
                        s.lathe(Skin::Satin, at, &[(r * 0.96, 0.0), (r * 0.96, h)], 8, body);
                        s.lathe(
                            Skin::Metal,
                            [at[0], h, at[2]],
                            &[(r, 0.0), (r, h * 0.08), (0.0, h * 0.08)],
                            8,
                            STEEL,
                        );
                        if goods == Goods::Paint {
                            s.lathe(
                                Skin::Matte,
                                [at[0], h * 0.22, at[2]],
                                &[(r, 0.0), (r, h * 0.5)],
                                8,
                                color,
                            );
                        }
                    }
                    x += 2.05 * r;
                }
            }
            Goods::Bottles => {
                let glass = s.pick(&[
                    [0.12, 0.26, 0.14],
                    [0.34, 0.16, 0.07],
                    [0.72, 0.80, 0.80],
                    [0.62, 0.38, 0.12],
                    [0.42, 0.08, 0.12],
                ]);
                let h = s.between(0.24, 0.32).min(room * 0.92);
                for _ in 0..run {
                    if x + 0.085 > end {
                        break;
                    }
                    bottle(s, [x + 0.042, 0.0, front - 0.05], 0.037, h, glass);
                    s.lathe(
                        Skin::Matte,
                        [x + 0.042, h * 0.18, front - 0.05],
                        &[(0.038, 0.0), (0.038, h * 0.24)],
                        7,
                        mix(color, WHITE, 0.6),
                    );
                    x += 0.088;
                }
            }
            Goods::Books => {
                for _ in 0..run * 3 {
                    let t = s.between(0.018, 0.048);
                    if x + t > end {
                        break;
                    }
                    let h = (room * s.between(0.62, 0.92)).min(0.32);
                    let c = s.pick(&BINDINGS);
                    let deep = d * s.between(0.68, 0.84);
                    s.slab(Skin::Matte, [x, 0.0, 0.02], [x + t * 0.94, h, deep], c);
                    x += t;
                }
            }
            Goods::Shoes => {
                let c = s.pick(&LEATHER);
                for side in 0..2 {
                    if x + 0.11 > end {
                        break;
                    }
                    let cx = x + 0.05;
                    let sole = shade(c, 0.4);
                    s.cube(Skin::Matte, [cx, 0.0, d * 0.5], [0.088, 0.022, 0.27], sole);
                    s.cube(
                        Skin::Satin,
                        [cx, 0.022, d * 0.5 + 0.045],
                        [0.080, 0.050, 0.17],
                        c,
                    );
                    s.cube(
                        Skin::Satin,
                        [cx, 0.022, d * 0.5 - 0.075],
                        [0.074, 0.095, 0.11],
                        c,
                    );
                    x += if side == 0 { 0.10 } else { 0.19 };
                }
            }
            Goods::Folded => {
                let bw = 0.30;
                if x + bw > end {
                    break;
                }
                let n = 3 + (s.roll() * 4.0) as usize;
                let base = s.pick(&CLOTH);
                for k in 0..n {
                    let y = k as f32 * 0.042;
                    if y + 0.04 > room {
                        break;
                    }
                    let tint = s.between(0.82, 1.12);
                    s.cube(
                        Skin::Matte,
                        [x + bw / 2.0, y, d * 0.5],
                        [bw * 0.94, 0.037, d * 0.78],
                        shade(base, tint),
                    );
                }
                x += bw + 0.03;
                continue;
            }
            Goods::Bread => {
                let crust = shade([0.78, 0.50, 0.24], s.between(0.85, 1.15));
                for _ in 0..run {
                    if x + 0.17 > end {
                        break;
                    }
                    s.lathe(
                        Skin::Matte,
                        [x + 0.08, 0.0, d * 0.5],
                        &[(0.07, 0.0), (0.082, 0.035), (0.055, 0.075), (0.0, 0.088)],
                        9,
                        crust,
                    );
                    x += 0.17;
                }
            }
            Goods::Meat => {
                let bw = s.between(0.12, 0.20);
                if x + bw > end {
                    break;
                }
                let red = shade([0.66, 0.18, 0.17], s.between(0.8, 1.2));
                let rows = ((d / 0.16) as usize).clamp(1, 3);
                for k in 0..rows {
                    let z = 0.09 + 0.16 * k as f32;
                    s.cube(
                        Skin::Satin,
                        [x + bw / 2.0, 0.0, z],
                        [bw * 0.94, 0.012, 0.14],
                        WHITE,
                    );
                    s.cube(
                        Skin::Satin,
                        [x + bw / 2.0, 0.012, z],
                        [bw * 0.78, 0.035, 0.105],
                        red,
                    );
                    s.cube(
                        Skin::Satin,
                        [x + bw * 0.20, 0.012, z],
                        [bw * 0.14, 0.038, 0.107],
                        [0.92, 0.80, 0.74],
                    );
                }
                x += bw + 0.02;
                continue;
            }
            Goods::Glasses => {
                if x + 0.16 > end {
                    break;
                }
                let c = s.pick(&LEATHER);
                let (cx, z, y) = (x + 0.075, d * 0.6, 0.075);
                s.cube(Skin::Satin, [cx, 0.0, z - 0.03], [0.05, 0.055, 0.03], WHITE);
                for side in [-1.0_f32, 1.0] {
                    let ex = cx + side * 0.034;
                    s.cube(Skin::Satin, [ex, y - 0.022, z], [0.054, 0.044, 0.006], c);
                    s.cube(
                        Skin::Mirror,
                        [ex, y - 0.016, z + 0.004],
                        [0.040, 0.032, 0.002],
                        GLASS,
                    );
                    s.bar(
                        Skin::Satin,
                        [cx + side * 0.062, y + 0.01, z],
                        [cx + side * 0.062, y + 0.004, z - 0.11],
                        0.003,
                        c,
                    );
                }
                s.cube(Skin::Satin, [cx, y, z], [0.018, 0.006, 0.006], c);
                x += 0.19;
                continue;
            }
            Goods::Gadgets => {
                let bw = s.between(0.16, 0.30);
                if x + bw > end {
                    break;
                }
                s.cube(
                    Skin::Satin,
                    [x + bw / 2.0, 0.0, d * 0.5],
                    [bw * 0.86, (bw * 0.72).min(room * 0.9), 0.045],
                    BLACK,
                );
                let cell = s.pick(&[print::DESKTOP, print::NEWS, print::ABSTRACT]);
                let ph = (bw * 0.72).min(room * 0.9);
                s.picture(
                    Skin::Screen,
                    [x + bw / 2.0, ph / 2.0, d * 0.5 + 0.024],
                    (bw * 0.78, ph * 0.86),
                    cell,
                );
                x += bw + 0.05;
                continue;
            }
            Goods::Bags => {
                let c = s.pick(&LEATHER);
                if x + 0.30 > end {
                    break;
                }
                let cx = x + 0.14;
                let h = 0.20_f32.min(room * 0.6);
                s.cube(Skin::Satin, [cx, 0.0, d * 0.5], [0.25, h, 0.11], c);
                s.bar(
                    Skin::Satin,
                    [cx - 0.06, h, d * 0.5],
                    [cx - 0.03, h + 0.08, d * 0.5],
                    0.008,
                    c,
                );
                s.bar(
                    Skin::Satin,
                    [cx + 0.06, h, d * 0.5],
                    [cx + 0.03, h + 0.08, d * 0.5],
                    0.008,
                    c,
                );
                s.bar(
                    Skin::Satin,
                    [cx - 0.03, h + 0.08, d * 0.5],
                    [cx + 0.03, h + 0.08, d * 0.5],
                    0.008,
                    c,
                );
                x += 0.33;
                continue;
            }
        }
        x += if gap_after { 0.12 } else { 0.012 };
    }
}

/// Étagère murale : fond, montants, `levels` planches garnies, bandeaux de prix.
pub fn shelf(s: &mut Set, size: P3, levels: usize, body: Rgb, goods: &[Goods]) {
    let [w, h, d] = size;
    s.slab(
        Skin::Matte,
        [-w / 2.0, 0.0, 0.0],
        [w / 2.0, h, 0.025],
        shade(body, 0.8),
    );
    for x in [-w / 2.0, w / 2.0 - 0.03] {
        s.slab(Skin::Matte, [x, 0.0, 0.0], [x + 0.03, h, d], body);
    }
    s.slab(
        Skin::Matte,
        [-w / 2.0, 0.0, 0.0],
        [w / 2.0, 0.10, d],
        shade(body, 0.7),
    );
    s.slab(
        Skin::Matte,
        [-w / 2.0, h - 0.04, 0.0],
        [w / 2.0, h, d],
        body,
    );
    let step = (h - 0.14) / levels as f32;
    for k in 0..levels {
        let y = 0.10 + step * k as f32;
        s.slab(
            Skin::Matte,
            [-w / 2.0 + 0.03, y, 0.02],
            [w / 2.0 - 0.03, y + 0.025, d],
            body,
        );
        s.slab(
            Skin::Satin,
            [-w / 2.0 + 0.03, y - 0.012, d],
            [w / 2.0 - 0.03, y + 0.028, d + 0.006],
            WHITE,
        );
        let kind = goods[k % goods.len()];
        s.at([0.0, y + 0.025, 0.02], 0.0, |s| {
            stock_shelf(s, kind, w - 0.08, d - 0.03, step - 0.05)
        });
    }
    s.solid([-w / 2.0, 0.0, 0.0], [w / 2.0, h, d]);
}

/// Gondole à deux faces, au milieu d'une allée : centrée, longueur selon X.
pub fn gondola(s: &mut Set, w: f32, h: f32, body: Rgb, goods: &[Goods]) {
    s.at([0.0; 3], 0.0, |s| shelf(s, [w, h, 0.42], 3, body, goods));
    s.at([0.0; 3], std::f32::consts::PI, |s| {
        shelf(s, [w, h, 0.42], 3, body, goods)
    });
}

/// Comptoir : caisson à panneaux, plinthe en retrait, plateau débordant. L'avant (côté client)
/// est vers +Z.
pub fn counter(s: &mut Set, w: f32, d: f32, body: Rgb, top: Rgb) {
    let h = 1.02;
    s.slab(
        Skin::Matte,
        [-w / 2.0 + 0.04, 0.0, 0.04],
        [w / 2.0 - 0.04, 0.09, d - 0.06],
        BLACK,
    );
    s.slab(Skin::Matte, [-w / 2.0, 0.09, 0.0], [w / 2.0, h, d], body);
    let n = (w / 0.8).round().max(1.0) as usize;
    let step = w / n as f32;
    for k in 0..n {
        let x = -w / 2.0 + step * (k as f32 + 0.5);
        s.slab(
            Skin::Satin,
            [x - step * 0.42, 0.18, d],
            [x + step * 0.42, h - 0.10, d + 0.018],
            shade(body, 1.14),
        );
    }
    s.slab(
        Skin::Satin,
        [-w / 2.0 - 0.04, h, -0.02],
        [w / 2.0 + 0.04, h + 0.05, d + 0.07],
        top,
    );
    s.solid(
        [-w / 2.0 - 0.04, 0.0, -0.02],
        [w / 2.0 + 0.04, h + 0.05, d + 0.07],
    );
}

/// Hauteur du plateau d'un comptoir.
pub const COUNTER_TOP: f32 = 1.07;

/// Caisse enregistreuse : tiroir, écran vers l'employé (−Z), afficheur client, terminal de carte.
pub fn till(s: &mut Set) {
    s.cube(
        Skin::Satin,
        [0.0, 0.0, 0.0],
        [0.42, 0.11, 0.40],
        [0.20, 0.21, 0.23],
    );
    s.cube(Skin::Metal, [0.0, 0.11, 0.0], [0.05, 0.16, 0.05], STEEL);
    s.cube(Skin::Satin, [0.0, 0.24, 0.0], [0.36, 0.26, 0.035], BLACK);
    s.at([0.0, 0.37, -0.019], std::f32::consts::PI, |s| {
        s.picture(Skin::Screen, [0.0; 3], (0.33, 0.23), print::DESKTOP)
    });
    s.cube(
        Skin::Glow,
        [0.0, 0.40, 0.018],
        [0.16, 0.045, 0.004],
        [0.35, 0.95, 0.65],
    );
    s.cube(
        Skin::Satin,
        [0.38, 0.0, 0.12],
        [0.085, 0.05, 0.16],
        [0.14, 0.15, 0.17],
    );
    s.cube(
        Skin::Glow,
        [0.38, 0.05, 0.08],
        [0.06, 0.003, 0.05],
        [0.55, 0.80, 0.95],
    );
}

/// Vitrine réfrigérée ou de présentation : socle, étages garnis, vitres et éclairage.
pub fn display_case(s: &mut Set, w: f32, body: Rgb, goods: &[Goods]) {
    let (d, h) = (0.70, 1.28);
    s.slab(Skin::Matte, [-w / 2.0, 0.0, 0.0], [w / 2.0, 0.42, d], body);
    s.slab(
        Skin::Matte,
        [-w / 2.0, 0.42, 0.0],
        [w / 2.0, h, 0.03],
        WHITE,
    );
    for (k, y) in [0.44_f32, 0.72, 0.98].into_iter().enumerate() {
        let depth = d - 0.06 - 0.10 * k as f32;
        s.slab(
            if k == 0 { Skin::Satin } else { Skin::Glass },
            [-w / 2.0 + 0.03, y, 0.03],
            [w / 2.0 - 0.03, y + 0.014, depth],
            WHITE,
        );
        let kind = goods[k % goods.len()];
        s.at([0.0, y + 0.015, 0.05], 0.0, |s| {
            stock_shelf(s, kind, w - 0.14, depth - 0.08, 0.20)
        });
        s.slab(
            Skin::Glow,
            [-w / 2.0 + 0.05, y + 0.225, 0.03],
            [w / 2.0 - 0.05, y + 0.24, 0.05],
            WARM,
        );
    }
    s.slab(
        Skin::Glass,
        [-w / 2.0, 0.42, d - 0.012],
        [w / 2.0, h, d],
        GLASS,
    );
    s.slab(
        Skin::Metal,
        [-w / 2.0, h, 0.0],
        [w / 2.0, h + 0.025, d],
        STEEL,
    );
    for x in [-w / 2.0, w / 2.0 - 0.02] {
        s.slab(
            Skin::Metal,
            [x, 0.42, d - 0.03],
            [x + 0.02, h, d + 0.004],
            STEEL,
        );
    }
    s.solid([-w / 2.0, 0.0, 0.0], [w / 2.0, h, d]);
}

/// Armoires réfrigérées à portes vitrées, éclairées de l'intérieur.
pub fn fridges(s: &mut Set, doors: usize) {
    let (dw, h, d) = (0.72, 2.05, 0.66);
    let w = dw * doors as f32;
    let body = [0.20, 0.21, 0.23];
    s.slab(Skin::Satin, [-w / 2.0, 0.0, 0.0], [w / 2.0, 0.16, d], body);
    s.slab(
        Skin::Satin,
        [-w / 2.0, h - 0.18, 0.0],
        [w / 2.0, h, d],
        body,
    );
    s.slab(
        Skin::Matte,
        [-w / 2.0, 0.16, 0.0],
        [w / 2.0, h - 0.18, 0.04],
        COOL,
    );
    s.slab(
        Skin::Glow,
        [-w / 2.0 + 0.1, h - 0.15, d],
        [w / 2.0 - 0.1, h - 0.04, d + 0.006],
        [0.55, 0.85, 1.1],
    );
    for k in 0..doors {
        let x = -w / 2.0 + dw * (k as f32 + 0.5);
        s.at([x, 0.0, 0.0], 0.0, |s| {
            for lvl in 0..4 {
                let y = 0.20 + 0.40 * lvl as f32;
                s.slab(
                    Skin::Metal,
                    [-0.32, y, 0.05],
                    [0.32, y + 0.012, d - 0.10],
                    STEEL,
                );
                let kind = if (k + lvl) % 3 == 0 {
                    Goods::Cans
                } else {
                    Goods::Bottles
                };
                s.at([0.0, y + 0.012, 0.05], 0.0, |s| {
                    stock_shelf(s, kind, 0.62, d - 0.18, 0.36)
                });
            }
            s.slab(
                Skin::Glow,
                [-0.335, 0.2, d - 0.09],
                [-0.32, h - 0.22, d - 0.075],
                COOL,
            );
            for e in [-0.36_f32, 0.325] {
                s.slab(
                    Skin::Satin,
                    [e, 0.16, d - 0.04],
                    [e + 0.035, h - 0.18, d],
                    body,
                );
            }
            s.slab(
                Skin::Glass,
                [-0.33, 0.16, d - 0.02],
                [0.33, h - 0.18, d - 0.01],
                GLASS,
            );
            s.bar(
                Skin::Metal,
                [0.27, 0.8, d + 0.03],
                [0.27, 1.3, d + 0.03],
                0.012,
                STEEL,
            );
        });
    }
    s.solid([-w / 2.0, 0.0, 0.0], [w / 2.0, h, d]);
}

/// Portant de vêtements : cintres et pièces rangées par couleur. Centré, longueur selon X.
pub fn clothes_rail(s: &mut Set, w: f32) {
    let h = 1.56;
    for x in [-w / 2.0, w / 2.0] {
        s.bar(Skin::Metal, [x, 0.03, 0.0], [x, h, 0.0], 0.016, BLACK);
        s.bar(Skin::Metal, [x, 0.03, -0.26], [x, 0.03, 0.26], 0.016, BLACK);
    }
    s.bar(
        Skin::Metal,
        [-w / 2.0, h, 0.0],
        [w / 2.0, h, 0.0],
        0.014,
        BLACK,
    );
    let mut x = -w / 2.0 + 0.10;
    while x < w / 2.0 - 0.10 {
        let run = 3 + (s.roll() * 4.0) as usize;
        let base = s.pick(&CLOTH);
        let long = s.between(0.62, 1.02);
        for _ in 0..run {
            if x > w / 2.0 - 0.10 {
                break;
            }
            let c = shade(base, s.between(0.86, 1.1));
            // Cintre, épaules, puis le tissu qui tombe et s'évase un peu.
            s.bar(Skin::Metal, [x, h, 0.0], [x, h - 0.09, 0.0], 0.005, STEEL);
            s.slab(
                Skin::Matte,
                [x - 0.022, h - 0.16, -0.17],
                [x + 0.022, h - 0.09, 0.17],
                c,
            );
            s.slab(
                Skin::Matte,
                [x - 0.027, h - 0.10 - long, -0.215],
                [x + 0.027, h - 0.15, 0.215],
                c,
            );
            x += s.between(0.062, 0.085);
        }
        x += 0.05;
    }
    s.solid([-w / 2.0, 0.0, -0.26], [w / 2.0, h, 0.26]);
}

/// Mannequin de vitrine habillé : haut, puis jupe ou pantalon.
pub fn mannequin(s: &mut Set) {
    let (top, bottom) = (s.pick(&CLOTH), s.pick(&CLOTH));
    let skin = [0.90, 0.87, 0.82];
    s.tube(Skin::Metal, [0.0; 3], 0.19, 0.02, STEEL);
    s.bar(
        Skin::Metal,
        [0.0, 0.02, 0.0],
        [0.0, 0.85, 0.0],
        0.014,
        STEEL,
    );
    if s.roll() < 0.5 {
        s.lathe(
            Skin::Matte,
            [0.0, 0.0, 0.0],
            &[(0.25, 0.52), (0.20, 0.75), (0.155, 0.95), (0.125, 1.06)],
            14,
            bottom,
        );
    } else {
        for x in [-0.075_f32, 0.075] {
            s.lathe(
                Skin::Matte,
                [x, 0.0, 0.0],
                &[(0.055, 0.08), (0.062, 0.50), (0.088, 0.90), (0.09, 1.02)],
                10,
                bottom,
            );
            s.cube(Skin::Satin, [x, 0.02, 0.03], [0.08, 0.06, 0.22], BLACK);
        }
    }
    s.lathe(
        Skin::Matte,
        [0.0, 0.0, 0.0],
        &[
            (0.150, 0.98),
            (0.125, 1.10),
            (0.150, 1.28),
            (0.165, 1.40),
            (0.120, 1.48),
            (0.050, 1.51),
        ],
        14,
        top,
    );
    for x in [-1.0_f32, 1.0] {
        s.bar(
            Skin::Matte,
            [x * 0.155, 1.42, 0.0],
            [x * 0.21, 1.14, 0.02],
            0.046,
            top,
        );
        s.bar(
            Skin::Satin,
            [x * 0.21, 1.14, 0.02],
            [x * 0.20, 0.90, 0.09],
            0.032,
            skin,
        );
    }
    s.lathe(
        Skin::Satin,
        [0.0, 0.0, 0.0],
        &[(0.048, 1.49), (0.044, 1.60)],
        10,
        skin,
    );
    s.lathe(
        Skin::Satin,
        [0.0, 1.70, 0.012],
        &[
            (0.0, -0.115),
            (0.062, -0.07),
            (0.080, 0.02),
            (0.055, 0.095),
            (0.0, 0.12),
        ],
        12,
        skin,
    );
    s.solid([-0.24, 0.0, -0.22], [0.24, 1.8, 0.22]);
}

/// Miroir en pied, encadré.
pub fn mirror(s: &mut Set, w: f32, h: f32, y: f32, frame: Rgb) {
    s.slab(
        Skin::Satin,
        [-w / 2.0 - 0.05, y - 0.05, 0.0],
        [w / 2.0 + 0.05, y + h + 0.05, 0.03],
        frame,
    );
    s.slab(
        Skin::Mirror,
        [-w / 2.0, y, 0.0],
        [w / 2.0, y + h, 0.036],
        [0.92, 0.94, 0.95],
    );
}

/// Plante en pot, `h` mètres de haut.
pub fn plant(s: &mut Set, h: f32) {
    let pot = s.pick(&[[0.72, 0.42, 0.30], [0.88, 0.86, 0.82], [0.22, 0.23, 0.25]]);
    let r = 0.16 * (h / 1.2).sqrt();
    s.lathe(
        Skin::Matte,
        [0.0; 3],
        &[
            (r * 0.72, 0.0),
            (r, r * 1.9),
            (r * 0.92, r * 1.9),
            (0.0, r * 1.7),
        ],
        12,
        pot,
    );
    let base = r * 1.7;
    let top = h - base;
    for k in 0..9 {
        let a = k as f32 * 2.4;
        let lean = 0.10 + 0.24 * s.roll();
        let y = base + top * (0.35 + 0.55 * s.roll());
        let tip = [a.cos() * lean, y, a.sin() * lean];
        s.bar(
            Skin::Matte,
            [a.cos() * 0.02, base * 0.9, a.sin() * 0.02],
            tip,
            0.008,
            [0.30, 0.34, 0.16],
        );
        let green = mix([0.14, 0.32, 0.14], [0.34, 0.52, 0.22], s.roll());
        let leaf = 0.09 + 0.07 * s.roll();
        s.lathe(
            Skin::Matte,
            tip,
            &[
                (0.0, -leaf * 0.7),
                (leaf, 0.0),
                (leaf * 0.5, leaf * 0.7),
                (0.0, leaf),
            ],
            7,
            green,
        );
    }
    s.solid([-r, 0.0, -r], [r, h, r]);
}

/// Chaise ; l'assise regarde vers +Z.
pub fn chair(s: &mut Set, wood: Rgb, seat: Rgb) {
    for (x, z) in [(-0.19, -0.19), (0.19, -0.19), (-0.19, 0.19), (0.19, 0.19)] {
        let top = if z < 0.0 { 0.90 } else { 0.45 };
        s.bar(Skin::Matte, [x, 0.0, z], [x * 0.95, top, z], 0.018, wood);
    }
    s.cube(Skin::Matte, [0.0, 0.44, 0.0], [0.42, 0.045, 0.42], seat);
    for y in [0.62_f32, 0.80] {
        s.cube(Skin::Matte, [0.0, y, -0.19], [0.38, 0.075, 0.022], wood);
    }
    s.solid([-0.22, 0.0, -0.22], [0.22, 0.9, 0.22]);
}

/// Distance du centre d'une table de bistrot au centre de ses chaises (m).
pub const CHAIR_RING: f32 = 0.68;

/// Table ronde de bistrot et ses chaises.
pub fn bistro_table(s: &mut Set, chairs: usize, top: Rgb, seat: Rgb) {
    s.lathe(
        Skin::Metal,
        [0.0; 3],
        &[(0.24, 0.0), (0.22, 0.025), (0.035, 0.05), (0.035, 0.70)],
        12,
        BLACK,
    );
    s.lathe(
        Skin::Satin,
        [0.0; 3],
        &[
            (0.0, 0.70),
            (0.36, 0.70),
            (0.37, 0.72),
            (0.36, 0.74),
            (0.0, 0.74),
        ],
        20,
        top,
    );
    s.solid([-0.30, 0.0, -0.30], [0.30, 0.74, 0.30]);
    for k in 0..chairs {
        let a = std::f32::consts::TAU * k as f32 / chairs as f32 + 0.5;
        s.at(
            [a.sin() * CHAIR_RING, 0.0, a.cos() * CHAIR_RING],
            a + std::f32::consts::PI,
            |s| chair(s, WALNUT, seat),
        );
        cup(s, [a.sin() * 0.20, 0.74, a.cos() * 0.20]);
    }
}

fn cup(s: &mut Set, at: P3) {
    s.lathe(
        Skin::Satin,
        at,
        &[(0.0, 0.0), (0.065, 0.008), (0.066, 0.012), (0.0, 0.012)],
        10,
        WHITE,
    );
    s.lathe(
        Skin::Satin,
        [at[0], at[1] + 0.01, at[2]],
        &[(0.022, 0.0), (0.036, 0.05), (0.030, 0.05), (0.0, 0.042)],
        9,
        WHITE,
    );
}

pub fn stool(s: &mut Set, seat: Rgb) {
    s.lathe(
        Skin::Metal,
        [0.0; 3],
        &[(0.20, 0.0), (0.19, 0.02), (0.028, 0.045), (0.028, 0.70)],
        12,
        STEEL,
    );
    s.lathe(
        Skin::Metal,
        [0.0, 0.26, 0.0],
        &[(0.15, 0.0), (0.16, 0.012), (0.15, 0.024)],
        12,
        STEEL,
    );
    s.lathe(
        Skin::Satin,
        [0.0, 0.70, 0.0],
        &[(0.15, 0.0), (0.175, 0.03), (0.165, 0.07), (0.0, 0.08)],
        14,
        seat,
    );
    s.solid([-0.17, 0.0, -0.17], [0.17, 0.78, 0.17]);
}

/// Canapé ou fauteuil de largeur `w`, avec coussins.
pub fn sofa(s: &mut Set, w: f32, cloth: Rgb) {
    let d = 0.88;
    let dark = shade(cloth, 0.82);
    s.slab(
        Skin::Matte,
        [-w / 2.0, 0.10, 0.02],
        [w / 2.0, 0.40, d],
        dark,
    );
    s.slab(
        Skin::Matte,
        [-w / 2.0, 0.40, 0.02],
        [w / 2.0, 0.80, 0.24],
        cloth,
    );
    for x in [-w / 2.0, w / 2.0 - 0.17] {
        s.slab(Skin::Matte, [x, 0.40, 0.02], [x + 0.17, 0.60, d], cloth);
    }
    let n = (w / 0.75).round().max(1.0) as usize;
    let inner = w - 0.36;
    for k in 0..n {
        let x0 = -inner / 2.0 + inner * k as f32 / n as f32;
        let x1 = x0 + inner / n as f32 - 0.015;
        s.slab(
            Skin::Matte,
            [x0, 0.40, 0.25],
            [x1, 0.52, d + 0.02],
            shade(cloth, 1.10),
        );
        s.slab(
            Skin::Matte,
            [x0 + 0.02, 0.53, 0.24],
            [x1 - 0.02, 0.86, 0.38],
            shade(cloth, 1.06),
        );
    }
    for (x, z) in [
        (-1.0_f32, 0.08),
        (1.0, 0.08),
        (-1.0, d - 0.06),
        (1.0, d - 0.06),
    ] {
        s.cube(
            Skin::Matte,
            [x * (w / 2.0 - 0.07), 0.0, z],
            [0.05, 0.10, 0.05],
            WALNUT,
        );
    }
    s.solid([-w / 2.0, 0.0, 0.0], [w / 2.0, 0.85, d]);
}

/// Table basse nue (présentoir).
pub fn low_table(s: &mut Set, w: f32, d: f32) {
    s.cube(Skin::Satin, [0.0, 0.36, 0.0], [w, 0.05, d], OAK);
    s.cube(
        Skin::Matte,
        [0.0, 0.14, 0.0],
        [w - 0.12, 0.02, d - 0.12],
        OAK,
    );
    for (x, z) in [(-1.0_f32, -1.0_f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        s.cube(
            Skin::Matte,
            [x * (w / 2.0 - 0.05), 0.0, z * (d / 2.0 - 0.05)],
            [0.05, 0.36, 0.05],
            WALNUT,
        );
    }
    s.solid([-w / 2.0, 0.0, -d / 2.0], [w / 2.0, 0.42, d / 2.0]);
}

/// Table basse de salon : deux revues et une tasse.
pub fn coffee_table(s: &mut Set, w: f32, d: f32) {
    low_table(s, w, d);
    s.cube(
        Skin::Matte,
        [-w * 0.22, 0.41, 0.0],
        [0.22, 0.012, 0.29],
        [0.76, 0.30, 0.24],
    );
    s.cube(
        Skin::Matte,
        [-w * 0.20, 0.422, 0.02],
        [0.21, 0.010, 0.28],
        [0.24, 0.40, 0.56],
    );
    cup(s, [w * 0.24, 0.41, 0.05]);
}

/// Suspension au bout de son fil : `drop` mètres sous le plafond `ceiling`.
pub fn pendant(s: &mut Set, ceiling: f32, drop: f32, shade_color: Rgb) {
    let y = ceiling - drop;
    s.bar(
        Skin::Matte,
        [0.0, y + 0.18, 0.0],
        [0.0, ceiling, 0.0],
        0.006,
        BLACK,
    );
    s.lathe(
        Skin::Satin,
        [0.0, y, 0.0],
        &[(0.19, 0.0), (0.15, 0.11), (0.045, 0.18), (0.0, 0.19)],
        16,
        shade_color,
    );
    s.lathe(
        Skin::Matte,
        [0.0, y + 0.004, 0.0],
        &[(0.0, 0.17), (0.04, 0.16), (0.14, 0.10), (0.182, 0.0)],
        16,
        shade(shade_color, 1.3),
    );
    s.ball(Skin::Glow, [0.0, y + 0.05, 0.0], 0.055, [2.2, 1.8, 1.25]);
}

/// Dalle lumineuse encastrée au plafond.
pub fn light_panel(s: &mut Set, ceiling: f32, w: f32, d: f32) {
    s.cube(
        Skin::Satin,
        [0.0, ceiling - 0.045, 0.0],
        [w + 0.08, 0.044, d + 0.08],
        WHITE,
    );
    s.cube(
        Skin::Glow,
        [0.0, ceiling - 0.052, 0.0],
        [w, 0.010, d],
        [1.7, 1.66, 1.55],
    );
}

/// Cageot de fruits ou légumes, incliné vers le client par des cales.
pub fn fruit_crate(s: &mut Set, color: Rgb) {
    let (w, d) = (0.52, 0.38);
    for z in [-d / 2.0, d / 2.0] {
        s.cube(Skin::Matte, [0.0, 0.0, z], [w, 0.14, 0.015], PINE);
    }
    for x in [-w / 2.0, w / 2.0] {
        s.cube(Skin::Matte, [x, 0.0, 0.0], [0.015, 0.14, d], PINE);
    }
    s.cube(
        Skin::Matte,
        [0.0, 0.01, 0.0],
        [w, 0.05, d],
        shade(PINE, 0.6),
    );
    for i in 0..5 {
        for k in 0..4 {
            let r = 0.043 + 0.006 * s.roll();
            let c = shade(color, s.between(0.84, 1.14));
            let bump = 0.025 * s.roll();
            s.ball(
                Skin::Satin,
                [
                    -0.20 + 0.10 * i as f32,
                    0.11 + bump,
                    -0.135 + 0.09 * k as f32,
                ],
                r,
                c,
            );
        }
    }
}

/// Étal de fruits et légumes : deux gradins de cageots.
pub fn fruit_stand(s: &mut Set, crates: usize) {
    let w = 0.56 * crates as f32;
    s.slab(
        Skin::Matte,
        [-w / 2.0, 0.0, 0.0],
        [w / 2.0, 0.78, 0.42],
        WALNUT,
    );
    s.slab(
        Skin::Matte,
        [-w / 2.0, 0.0, 0.42],
        [w / 2.0, 0.50, 0.86],
        WALNUT,
    );
    let fruit = [
        [0.82, 0.16, 0.12],
        [0.94, 0.52, 0.10],
        [0.46, 0.64, 0.18],
        [0.94, 0.80, 0.22],
        [0.40, 0.16, 0.30],
        [0.86, 0.34, 0.20],
        [0.72, 0.60, 0.40],
        [0.24, 0.46, 0.18],
    ];
    for row in 0..2 {
        for k in 0..crates {
            let x = -w / 2.0 + 0.56 * (k as f32 + 0.5);
            let (y, z) = if row == 0 { (0.78, 0.21) } else { (0.50, 0.64) };
            let c = fruit[(k + row * 3) % fruit.len()];
            s.at([x, y, z], 0.0, |s| fruit_crate(s, c));
        }
    }
    s.solid([-w / 2.0, 0.0, 0.0], [w / 2.0, 0.92, 0.86]);
}

/// Cadre accroché au mur, avec une image imprimée ; `y` : bas du cadre.
pub fn framed(s: &mut Set, w: f32, h: f32, y: f32, cell: usize, frame: Rgb) {
    s.slab(
        Skin::Satin,
        [-w / 2.0 - 0.035, y - 0.035, 0.0],
        [w / 2.0 + 0.035, y + h + 0.035, 0.03],
        frame,
    );
    s.picture(Skin::Print, [0.0, y + h / 2.0, 0.032], (w, h), cell);
}

/// Écran mural allumé.
pub fn wall_screen(s: &mut Set, w: f32, y: f32, cell: usize) {
    let h = w * 0.58;
    s.slab(
        Skin::Satin,
        [-w / 2.0, y, 0.0],
        [w / 2.0, y + h, 0.05],
        BLACK,
    );
    s.picture(
        Skin::Screen,
        [0.0, y + h / 2.0, 0.052],
        (w - 0.05, h - 0.05),
        cell,
    );
}

/// Poste de coiffure : miroir cerclé d'ampoules, tablette et flacons.
pub fn salon_station(s: &mut Set, accent: Rgb) {
    mirror(s, 0.80, 1.05, 0.98, WHITE);
    for k in 0..5 {
        let y = 1.03 + 0.235 * k as f32;
        for x in [-0.47_f32, 0.47] {
            s.ball(Skin::Glow, [x, y, 0.05], 0.028, [2.0, 1.75, 1.35]);
        }
    }
    s.slab(Skin::Satin, [-0.55, 0.80, 0.0], [0.55, 0.85, 0.34], WHITE);
    for (k, x) in [-0.44_f32, -0.36, -0.27, 0.30, 0.39]
        .into_iter()
        .enumerate()
    {
        let c = LABELS[(k * 2) % LABELS.len()];
        bottle(s, [x, 0.85, 0.16], 0.026, 0.17, c);
    }
    s.solid([-0.55, 0.0, 0.0], [0.55, 0.85, 0.34]);
    s.at([0.0, 0.0, 1.05], std::f32::consts::PI, |s| {
        salon_chair(s, accent)
    });
}

fn salon_chair(s: &mut Set, leather: Rgb) {
    s.lathe(
        Skin::Metal,
        [0.0; 3],
        &[(0.29, 0.0), (0.28, 0.03), (0.05, 0.06), (0.05, 0.42)],
        16,
        STEEL,
    );
    s.cube(Skin::Satin, [0.0, 0.42, 0.0], [0.54, 0.13, 0.52], leather);
    s.cube(Skin::Satin, [0.0, 0.55, -0.24], [0.50, 0.52, 0.10], leather);
    s.cube(Skin::Satin, [0.0, 1.09, -0.24], [0.26, 0.14, 0.08], leather);
    for x in [-0.30_f32, 0.30] {
        s.cube(Skin::Satin, [x, 0.66, 0.0], [0.06, 0.05, 0.42], BLACK);
        s.bar(Skin::Metal, [x, 0.46, 0.1], [x, 0.66, 0.1], 0.014, STEEL);
    }
    s.cube(Skin::Metal, [0.0, 0.16, 0.38], [0.34, 0.02, 0.14], STEEL);
    s.solid([-0.33, 0.0, -0.30], [0.33, 1.2, 0.42]);
}

/// Machine à café de comptoir (repère : posée sur le plateau).
pub fn coffee_machine(s: &mut Set) {
    s.cube(Skin::Metal, [0.0, 0.0, 0.0], [0.72, 0.06, 0.46], STEEL);
    s.cube(Skin::Metal, [0.0, 0.06, -0.10], [0.72, 0.34, 0.26], STEEL);
    s.cube(
        Skin::Satin,
        [0.0, 0.30, 0.06],
        [0.72, 0.12, 0.18],
        [0.60, 0.12, 0.12],
    );
    for x in [-0.20_f32, 0.20] {
        s.tube(Skin::Metal, [x, 0.23, 0.08], 0.035, 0.07, BLACK);
        s.bar(Skin::Matte, [x, 0.25, 0.10], [x, 0.23, 0.26], 0.014, BLACK);
        cup(s, [x, 0.06, 0.08]);
    }
    for k in 0..6 {
        cup(s, [-0.28 + 0.11 * k as f32, 0.40, -0.10]);
    }
}

/// Arrière-bar : bouteilles sur étagères éclairées, devant un miroir.
pub fn back_bar(s: &mut Set, w: f32) {
    s.slab(
        Skin::Matte,
        [-w / 2.0, 0.0, 0.0],
        [w / 2.0, 0.92, 0.48],
        WALNUT,
    );
    s.slab(
        Skin::Satin,
        [-w / 2.0, 0.92, 0.0],
        [w / 2.0, 0.96, 0.52],
        BLACK,
    );
    s.slab(
        Skin::Mirror,
        [-w / 2.0, 0.98, 0.0],
        [w / 2.0, 2.5, 0.02],
        [0.80, 0.82, 0.82],
    );
    for k in 0..3 {
        let y = 1.20 + 0.42 * k as f32;
        s.slab(
            Skin::Glass,
            [-w / 2.0, y, 0.02],
            [w / 2.0, y + 0.02, 0.26],
            GLASS,
        );
        s.slab(
            Skin::Glow,
            [-w / 2.0, y - 0.012, 0.02],
            [w / 2.0, y - 0.002, 0.035],
            [1.3, 0.95, 0.5],
        );
        s.at([0.0, y + 0.02, 0.03], 0.0, |s| {
            stock_shelf(s, Goods::Bottles, w - 0.1, 0.20, 0.36)
        });
    }
    s.solid([-w / 2.0, 0.0, 0.0], [w / 2.0, 2.5, 0.52]);
}

/// Tireuse à bière (posée sur le plateau).
pub fn beer_taps(s: &mut Set) {
    s.bar(
        Skin::Metal,
        [-0.18, 0.0, 0.0],
        [-0.18, 0.34, 0.0],
        0.03,
        BRASS,
    );
    s.bar(
        Skin::Metal,
        [0.18, 0.0, 0.0],
        [0.18, 0.34, 0.0],
        0.03,
        BRASS,
    );
    s.bar(
        Skin::Metal,
        [-0.22, 0.34, 0.0],
        [0.22, 0.34, 0.0],
        0.035,
        BRASS,
    );
    for (k, x) in [-0.13_f32, 0.0, 0.13].into_iter().enumerate() {
        s.bar(Skin::Metal, [x, 0.33, 0.0], [x, 0.27, -0.10], 0.012, STEEL);
        s.cube(
            Skin::Satin,
            [x, 0.36, -0.02],
            [0.035, 0.13, 0.03],
            LABELS[k],
        );
    }
}

/// Seaux de fleurs sur un gradin.
pub fn flower_stand(s: &mut Set, buckets: usize) {
    let w = 0.36 * buckets as f32;
    s.slab(
        Skin::Matte,
        [-w / 2.0, 0.0, 0.0],
        [w / 2.0, 0.55, 0.36],
        OAK,
    );
    s.slab(
        Skin::Matte,
        [-w / 2.0, 0.0, 0.36],
        [w / 2.0, 0.24, 0.74],
        OAK,
    );
    let petals = [
        [0.86, 0.20, 0.30],
        [0.96, 0.78, 0.26],
        [0.94, 0.92, 0.90],
        [0.72, 0.42, 0.74],
        [0.96, 0.54, 0.62],
        [0.94, 0.50, 0.20],
    ];
    for row in 0..2 {
        for k in 0..buckets {
            let (y, z) = if row == 0 { (0.55, 0.18) } else { (0.24, 0.55) };
            let at = [-w / 2.0 + 0.36 * (k as f32 + 0.5), y, z];
            let c = petals[(k * 2 + row * 3) % petals.len()];
            bouquet(s, at, c);
        }
    }
    s.solid([-w / 2.0, 0.0, 0.0], [w / 2.0, 1.1, 0.74]);
}

fn bouquet(s: &mut Set, at: P3, petal: Rgb) {
    s.lathe(
        Skin::Metal,
        at,
        &[(0.085, 0.0), (0.115, 0.22), (0.105, 0.22), (0.0, 0.20)],
        10,
        STEEL,
    );
    for k in 0..9 {
        let a = k as f32 * 2.4;
        let r = 0.03 + 0.10 * (k as f32 / 9.0).sqrt();
        let y = at[1] + 0.40 + 0.09 * s.roll();
        let head = [at[0] + a.cos() * r, y, at[2] + a.sin() * r];
        s.bar(
            Skin::Matte,
            [
                at[0] + a.cos() * r * 0.4,
                at[1] + 0.18,
                at[2] + a.sin() * r * 0.4,
            ],
            head,
            0.005,
            [0.24, 0.44, 0.18],
        );
        let c = shade(petal, s.between(0.86, 1.08));
        s.ball(Skin::Matte, head, 0.038, c);
    }
}

/// Table de démonstration avec des écrans et des téléphones.
pub fn tech_table(s: &mut Set, w: f32) {
    s.cube(Skin::Satin, [0.0, 0.84, 0.0], [w, 0.06, 0.95], PINE);
    for x in [-1.0_f32, 1.0] {
        s.cube(
            Skin::Satin,
            [x * (w / 2.0 - 0.10), 0.0, 0.0],
            [0.08, 0.84, 0.80],
            WHITE,
        );
    }
    let n = (w / 0.62) as usize;
    for k in 0..n {
        let x = -w / 2.0 + w * (k as f32 + 0.5) / n as f32;
        for (z, yaw) in [(0.24_f32, 0.0), (-0.24, std::f32::consts::PI)] {
            let laptop = (k + usize::from(z > 0.0)) % 2 == 0;
            s.at([x, 0.90, z], yaw, |s| {
                if laptop {
                    s.cube(Skin::Metal, [0.0, 0.0, 0.0], [0.32, 0.014, 0.22], STEEL);
                    s.cube(Skin::Metal, [0.0, 0.014, -0.11], [0.32, 0.21, 0.010], STEEL);
                    s.picture(
                        Skin::Screen,
                        [0.0, 0.122, -0.104],
                        (0.30, 0.19),
                        print::DESKTOP,
                    );
                } else {
                    for x in [-0.12_f32, 0.0, 0.12] {
                        s.cube(Skin::Satin, [x, 0.0, 0.0], [0.05, 0.05, 0.05], BLACK);
                        s.cube(Skin::Satin, [x, 0.05, 0.0], [0.075, 0.15, 0.010], BLACK);
                        s.picture(
                            Skin::Screen,
                            [x, 0.125, 0.006],
                            (0.068, 0.135),
                            print::ABSTRACT,
                        );
                    }
                }
            });
        }
    }
    s.solid([-w / 2.0, 0.0, -0.475], [w / 2.0, 0.92, 0.475]);
}

/// Îlot vitré (bijoux, lunettes, montres).
pub fn jewel_case(s: &mut Set, w: f32) {
    let d = 0.62;
    s.cube(
        Skin::Satin,
        [0.0, 0.0, 0.0],
        [w, 0.82, d],
        [0.16, 0.13, 0.12],
    );
    s.cube(
        Skin::Metal,
        [0.0, 0.82, 0.0],
        [w + 0.02, 0.02, d + 0.02],
        BRASS,
    );
    s.cube(
        Skin::Matte,
        [0.0, 0.84, 0.0],
        [w - 0.06, 0.012, d - 0.06],
        [0.42, 0.10, 0.16],
    );
    let n = (w / 0.16) as usize;
    for k in 0..n {
        let x = -w / 2.0 + w * (k as f32 + 0.5) / n as f32;
        for z in [-0.14_f32, 0.12] {
            if s.roll() < 0.5 {
                s.lathe(
                    Skin::Metal,
                    [x, 0.852, z],
                    &[(0.030, 0.0), (0.034, 0.008), (0.026, 0.012)],
                    12,
                    BRASS,
                );
                s.ball(Skin::Satin, [x + 0.03, 0.866, z], 0.010, [0.70, 0.92, 1.0]);
            } else {
                s.cube(Skin::Satin, [x, 0.852, z], [0.05, 0.05, 0.05], WHITE);
                s.ball(Skin::Metal, [x, 0.918, z], 0.014, BRASS);
            }
        }
    }
    s.cube(Skin::Glass, [0.0, 0.84, 0.0], [w, 0.24, d], GLASS);
    s.solid([-w / 2.0, 0.0, -d / 2.0], [w / 2.0, 1.08, d / 2.0]);
}

/// Machine à pop-corn sur roulettes.
pub fn popcorn(s: &mut Set) {
    let red = [0.78, 0.12, 0.12];
    s.cube(Skin::Satin, [0.0, 0.10, 0.0], [0.74, 0.82, 0.56], red);
    for x in [-0.28_f32, 0.28] {
        s.tube(Skin::Metal, [x, 0.0, 0.0], 0.07, 0.10, BLACK);
    }
    s.cube(
        Skin::Matte,
        [0.0, 0.92, 0.0],
        [0.68, 0.10, 0.50],
        [0.96, 0.86, 0.55],
    );
    for k in 0..60 {
        let (x, z) = (s.between(-0.31, 0.31), s.between(-0.22, 0.22));
        let y = 1.02 + 0.10 * s.roll() + 0.02 * (k % 3) as f32;
        s.ball(Skin::Matte, [x, y, z], 0.026, [0.98, 0.90, 0.66]);
    }
    s.cube(Skin::Glass, [0.0, 0.92, 0.0], [0.72, 0.62, 0.54], GLASS);
    s.cube(
        Skin::Glow,
        [0.0, 1.50, 0.0],
        [0.5, 0.02, 0.3],
        [1.8, 1.4, 0.8],
    );
    s.cube(Skin::Satin, [0.0, 1.54, 0.0], [0.78, 0.18, 0.60], red);
    s.solid([-0.38, 0.0, -0.30], [0.38, 1.72, 0.30]);
}

/// Poteaux et corde de guidage, de `n` travées selon X.
pub fn rope_line(s: &mut Set, n: usize) {
    let step = 1.25;
    let w = step * n as f32;
    for k in 0..=n {
        let x = -w / 2.0 + step * k as f32;
        s.lathe(
            Skin::Metal,
            [x, 0.0, 0.0],
            &[
                (0.15, 0.0),
                (0.14, 0.025),
                (0.026, 0.05),
                (0.026, 0.92),
                (0.045, 0.94),
                (0.0, 0.99),
            ],
            12,
            BRASS,
        );
        if k < n {
            // La corde pend entre deux poteaux.
            let sag = |t: f32| {
                [
                    x + step * t,
                    0.88 - 0.24 * (1.0 - (2.0 * t - 1.0).powi(2)),
                    0.0,
                ]
            };
            for i in 0..8 {
                let (a, b) = (i as f32 / 8.0, (i + 1) as f32 / 8.0);
                s.bar(Skin::Matte, sag(a), sag(b), 0.018, [0.52, 0.10, 0.14]);
            }
        }
    }
    s.solid([-w / 2.0 - 0.1, 0.0, -0.1], [w / 2.0 + 0.1, 0.95, 0.1]);
}

/// Colonne à base et chapiteau.
pub fn column(s: &mut Set, h: f32, stone: Rgb) {
    s.cube(Skin::Satin, [0.0; 3], [0.82, 0.16, 0.82], stone);
    s.lathe(
        Skin::Satin,
        [0.0; 3],
        &[
            (0.38, 0.16),
            (0.38, 0.24),
            (0.30, 0.32),
            (0.285, h * 0.5),
            (0.255, h - 0.42),
            (0.27, h - 0.36),
            (0.36, h - 0.20),
        ],
        24,
        stone,
    );
    s.cube(Skin::Satin, [0.0, h - 0.20, 0.0], [0.80, 0.20, 0.80], stone);
    s.solid([-0.40, 0.0, -0.40], [0.40, h, 0.40]);
}

/// Guichet de banque : comptoir, vitre à passe-monnaie, écran et lampe.
pub fn teller(s: &mut Set, w: f32, accent: Rgb, number: usize) {
    counter(s, w, 0.62, WALNUT, [0.86, 0.83, 0.78]);
    let y = COUNTER_TOP;
    s.slab(
        Skin::Glass,
        [-w / 2.0 + 0.10, y + 0.16, 0.30],
        [w / 2.0 - 0.10, 2.15, 0.315],
        GLASS,
    );
    for x in [-w / 2.0 + 0.05, w / 2.0 - 0.05] {
        s.cube(Skin::Metal, [x, y, 0.31], [0.07, 2.35 - y, 0.07], BRASS);
    }
    s.slab(
        Skin::Satin,
        [-w / 2.0, 2.15, 0.22],
        [w / 2.0, 2.42, 0.40],
        accent,
    );
    s.slab(
        Skin::Glow,
        [-0.16, 2.21, 0.40],
        [0.16, 2.36, 0.406],
        if number.is_multiple_of(3) {
            [1.1, 0.30, 0.22]
        } else {
            [0.30, 1.1, 0.50]
        },
    );
    s.cube(Skin::Satin, [w * 0.24, y, 0.10], [0.42, 0.30, 0.03], BLACK);
    s.at([w * 0.24, y + 0.15, 0.08], std::f32::consts::PI, |s| {
        s.picture(Skin::Screen, [0.0; 3], (0.38, 0.26), print::DESKTOP)
    });
    s.cube(
        Skin::Matte,
        [-w * 0.24, y, 0.14],
        [0.24, 0.035, 0.32],
        WHITE,
    );
}

/// Porte de coffre ronde dans son mur blindé ; l'ouverture regarde vers +Z.
pub fn vault_door(s: &mut Set) {
    let grey = [0.46, 0.48, 0.51];
    s.slab(Skin::Metal, [-1.7, 0.0, 0.0], [1.7, 3.1, 0.30], grey);
    // Le battant : disques empilés vers l'avant (tour d'axe Z, à la main).
    let ring = |s: &mut Set, r: f32, z: f32, c: Rgb| {
        const N: usize = 28;
        for k in 0..N {
            let a = std::f32::consts::TAU * k as f32 / N as f32;
            let b = std::f32::consts::TAU * (k + 1) as f32 / N as f32;
            let p = |t: f32| [r * t.cos(), 1.55 + r * t.sin(), z];
            s.bar(Skin::Metal, p(a), p(b), 0.05, c);
        }
    };
    for (w, z) in [(1.0_f32, 0.42_f32), (0.86, 0.50)] {
        // Disque plein, en tranches horizontales.
        for k in 0..24 {
            let y = -w + 2.0 * w * k as f32 / 24.0;
            let mid = y + w / 24.0;
            let half = (w * w - mid * mid).max(0.0).sqrt();
            s.slab(
                Skin::Metal,
                [-half, 1.55 + y, 0.30],
                [half, 1.55 + y + 2.0 * w / 24.0, z],
                shade(STEEL, if z > 0.45 { 0.95 } else { 0.78 }),
            );
        }
    }
    ring(s, 1.06, 0.36, BRASS);
    ring(s, 0.86, 0.50, BRASS);
    ring(s, 0.30, 0.66, BRASS);
    for k in 0..5 {
        let a = std::f32::consts::TAU * k as f32 / 5.0;
        s.bar(
            Skin::Metal,
            [0.0, 1.55, 0.62],
            [0.36 * a.cos(), 1.55 + 0.36 * a.sin(), 0.66],
            0.022,
            BRASS,
        );
    }
    for k in 0..12 {
        let a = std::f32::consts::TAU * k as f32 / 12.0;
        s.ball(
            Skin::Metal,
            [0.70 * a.cos(), 1.55 + 0.70 * a.sin(), 0.51],
            0.045,
            shade(STEEL, 0.7),
        );
    }
    s.cube(
        Skin::Glow,
        [1.38, 1.62, 0.31],
        [0.16, 0.10, 0.01],
        [0.2, 1.2, 0.45],
    );
    s.cube(Skin::Satin, [1.38, 1.30, 0.32], [0.20, 0.28, 0.03], BLACK);
    s.solid([-1.7, 0.0, 0.0], [1.7, 3.1, 0.55]);
}

/// Mur de coffres individuels.
pub fn deposit_boxes(s: &mut Set, w: f32) {
    let h = 2.4;
    s.slab(
        Skin::Metal,
        [-w / 2.0, 0.0, 0.0],
        [w / 2.0, h, 0.22],
        [0.40, 0.42, 0.45],
    );
    let (cols, rows) = ((w / 0.32) as usize, 9);
    for c in 0..cols {
        for r in 0..rows {
            let x = -w / 2.0 + w * (c as f32 + 0.5) / cols as f32;
            let y = 0.06 + (h - 0.12) * r as f32 / rows as f32;
            let (bw, bh) = (w / cols as f32 - 0.03, (h - 0.12) / rows as f32 - 0.03);
            let tone = s.between(0.90, 1.05);
            s.cube(
                Skin::Metal,
                [x, y, 0.225],
                [bw, bh, 0.02],
                shade(STEEL, tone),
            );
            s.ball(
                Skin::Metal,
                [x + bw * 0.32, y + bh * 0.5, 0.24],
                0.014,
                BRASS,
            );
        }
    }
    s.solid([-w / 2.0, 0.0, 0.0], [w / 2.0, h, 0.25]);
}

/// Banquette d'attente rembourrée.
pub fn bench(s: &mut Set, w: f32, cloth: Rgb) {
    s.cube(Skin::Satin, [0.0, 0.32, 0.0], [w, 0.14, 0.56], cloth);
    s.cube(
        Skin::Matte,
        [0.0, 0.26, 0.0],
        [w - 0.06, 0.06, 0.50],
        WALNUT,
    );
    for x in [-1.0_f32, 1.0] {
        s.cube(
            Skin::Metal,
            [x * (w / 2.0 - 0.14), 0.0, 0.0],
            [0.05, 0.26, 0.46],
            BRASS,
        );
    }
    s.solid([-w / 2.0, 0.0, -0.28], [w / 2.0, 0.46, 0.28]);
}

/// Distributeur de billets.
pub fn cash_machine(s: &mut Set, accent: Rgb) {
    s.slab(
        Skin::Satin,
        [-0.40, 0.0, 0.0],
        [0.40, 1.85, 0.42],
        shade(accent, 0.9),
    );
    s.slab(
        Skin::Satin,
        [-0.32, 0.95, 0.42],
        [0.32, 1.60, 0.45],
        [0.24, 0.25, 0.27],
    );
    s.picture(
        Skin::Screen,
        [-0.05, 1.36, 0.452],
        (0.36, 0.28),
        print::DESKTOP,
    );
    s.cube(Skin::Metal, [0.0, 0.98, 0.50], [0.26, 0.03, 0.14], STEEL);
    s.cube(
        Skin::Glow,
        [0.23, 1.34, 0.452],
        [0.09, 0.02, 0.004],
        [0.3, 1.2, 0.5],
    );
    s.solid([-0.40, 0.0, 0.0], [0.40, 1.85, 0.45]);
}

/// Lit double, tête contre le mur du fond, avec deux chevets et leurs lampes.
pub fn bed(s: &mut Set, sheet: Rgb) {
    let (w, d) = (1.7, 2.1);
    s.slab(
        Skin::Matte,
        [-w / 2.0 - 0.06, 0.0, 0.0],
        [w / 2.0 + 0.06, 1.10, 0.09],
        WALNUT,
    );
    s.slab(
        Skin::Matte,
        [-w / 2.0, 0.10, 0.09],
        [w / 2.0, 0.32, d],
        WALNUT,
    );
    s.slab(
        Skin::Matte,
        [-w / 2.0 + 0.03, 0.32, 0.10],
        [w / 2.0 - 0.03, 0.54, d - 0.02],
        WHITE,
    );
    s.slab(
        Skin::Matte,
        [-w / 2.0 - 0.02, 0.40, 0.62],
        [w / 2.0 + 0.02, 0.59, d + 0.01],
        sheet,
    );
    s.slab(
        Skin::Matte,
        [-w / 2.0 - 0.025, 0.585, 0.62],
        [w / 2.0 + 0.025, 0.61, 0.95],
        mix(sheet, WHITE, 0.7),
    );
    for x in [-0.42_f32, 0.42] {
        s.cube(Skin::Matte, [x, 0.54, 0.34], [0.66, 0.13, 0.40], WHITE);
    }
    s.solid([-w / 2.0 - 0.06, 0.0, 0.0], [w / 2.0 + 0.06, 0.62, d]);
    for side in [-1.0_f32, 1.0] {
        let x = side * (w / 2.0 + 0.36);
        s.block(Skin::Matte, [x, 0.0, 0.24], [0.46, 0.50, 0.40], WALNUT);
        s.cube(Skin::Metal, [x, 0.30, 0.445], [0.12, 0.02, 0.015], BRASS);
        table_lamp(s, [x, 0.50, 0.24]);
    }
}

pub fn table_lamp(s: &mut Set, at: P3) {
    s.lathe(
        Skin::Satin,
        at,
        &[(0.07, 0.0), (0.075, 0.04), (0.025, 0.09), (0.02, 0.20)],
        12,
        [0.30, 0.42, 0.44],
    );
    s.lathe(
        Skin::Glow,
        at,
        &[(0.14, 0.19), (0.10, 0.38)],
        14,
        [1.35, 1.05, 0.66],
    );
}

/// Armoire à deux portes.
pub fn wardrobe(s: &mut Set, w: f32, wood: Rgb) {
    let (h, d) = (2.2, 0.60);
    s.slab(Skin::Matte, [-w / 2.0, 0.0, 0.0], [w / 2.0, h, d], wood);
    for side in [-1.0_f32, 1.0] {
        let x = side * w / 4.0;
        s.slab(
            Skin::Satin,
            [x - w / 4.0 + 0.02, 0.10, d],
            [x + w / 4.0 - 0.02, h - 0.06, d + 0.02],
            shade(wood, 1.12),
        );
        s.bar(
            Skin::Metal,
            [side * 0.05, 0.95, d + 0.045],
            [side * 0.05, 1.20, d + 0.045],
            0.010,
            STEEL,
        );
    }
    s.solid([-w / 2.0, 0.0, 0.0], [w / 2.0, h, d + 0.02]);
}

/// Cuisine : meubles bas et hauts, évier, plaque, four, réfrigérateur au bout.
pub fn kitchen(s: &mut Set, w: f32, front: Rgb) {
    let (h, d) = (0.88, 0.62);
    let units = ((w - 0.75) / 0.6) as usize;
    let run = 0.6 * units as f32;
    let x0 = -w / 2.0;
    s.slab(
        Skin::Matte,
        [x0, 0.0, 0.0],
        [x0 + run, 0.09, d - 0.06],
        BLACK,
    );
    s.slab(Skin::Matte, [x0, 0.09, 0.0], [x0 + run, h, d - 0.02], WHITE);
    s.slab(
        Skin::Satin,
        [x0, h, 0.0],
        [x0 + run, h + 0.035, d + 0.02],
        [0.24, 0.24, 0.26],
    );
    s.slab(
        Skin::Satin,
        [x0, h + 0.035, 0.0],
        [x0 + run, 1.46, 0.012],
        [0.86, 0.90, 0.88],
    );
    for k in 0..units {
        let x = x0 + 0.6 * k as f32;
        let oven = k == units / 2;
        let face = if oven { BLACK } else { front };
        s.slab(
            Skin::Satin,
            [x + 0.012, 0.12, d - 0.02],
            [x + 0.588, h - 0.02, d],
            face,
        );
        s.bar(
            Skin::Metal,
            [x + 0.14, h - 0.09, d + 0.03],
            [x + 0.46, h - 0.09, d + 0.03],
            0.010,
            STEEL,
        );
        if oven {
            // Plaque et casserole au-dessus du four, puis la hotte.
            s.slab(
                Skin::Satin,
                [x + 0.03, h + 0.035, 0.08],
                [x + 0.57, h + 0.042, 0.56],
                BLACK,
            );
            s.lathe(
                Skin::Metal,
                [x + 0.20, h + 0.043, 0.30],
                &[(0.10, 0.0), (0.10, 0.12), (0.0, 0.12)],
                14,
                STEEL,
            );
            s.slab(Skin::Metal, [x, 1.52, 0.0], [x + 0.6, 1.62, 0.48], STEEL);
            s.slab(
                Skin::Metal,
                [x + 0.18, 1.62, 0.0],
                [x + 0.42, 2.3, 0.26],
                STEEL,
            );
        } else {
            s.slab(Skin::Matte, [x, 1.46, 0.0], [x + 0.6, 2.18, 0.34], WHITE);
            s.slab(
                Skin::Satin,
                [x + 0.012, 1.475, 0.34],
                [x + 0.588, 2.165, 0.355],
                front,
            );
        }
        if k == 1 {
            s.slab(
                Skin::Metal,
                [x + 0.06, h + 0.036, 0.10],
                [x + 0.54, h + 0.044, 0.52],
                STEEL,
            );
            s.bar(
                Skin::Metal,
                [x + 0.3, h, 0.09],
                [x + 0.3, h + 0.30, 0.09],
                0.014,
                STEEL,
            );
            s.bar(
                Skin::Metal,
                [x + 0.3, h + 0.30, 0.09],
                [x + 0.3, h + 0.26, 0.28],
                0.012,
                STEEL,
            );
        }
    }
    s.solid([x0, 0.0, 0.0], [x0 + run, 1.0, d + 0.02]);
    let fx = x0 + run + 0.03;
    s.slab(Skin::Satin, [fx, 0.03, 0.0], [fx + 0.68, 1.86, 0.64], STEEL);
    s.slab(
        Skin::Matte,
        [fx, 0.62, 0.64],
        [fx + 0.68, 0.63, 0.645],
        BLACK,
    );
    for (a, b) in [(0.72, 1.20), (0.20, 0.52)] {
        s.bar(
            Skin::Metal,
            [fx + 0.07, a, 0.68],
            [fx + 0.07, b, 0.68],
            0.012,
            BLACK,
        );
    }
    s.solid([fx, 0.0, 0.0], [fx + 0.68, 1.86, 0.66]);
}

/// Meuble de télévision avec son écran.
pub fn tv_unit(s: &mut Set, w: f32) {
    s.slab(
        Skin::Matte,
        [-w / 2.0, 0.08, 0.0],
        [w / 2.0, 0.46, 0.42],
        OAK,
    );
    for x in [-w / 4.0, w / 4.0] {
        s.cube(
            Skin::Satin,
            [x, 0.12, 0.425],
            [w / 2.0 - 0.05, 0.30, 0.012],
            shade(OAK, 1.15),
        );
    }
    s.cube(Skin::Matte, [0.0, 0.46, 0.20], [0.40, 0.03, 0.20], BLACK);
    s.at([0.0, 0.0, 0.16], 0.0, |s| {
        wall_screen(s, 1.35, 0.50, print::NEWS)
    });
    s.solid([-w / 2.0, 0.0, 0.0], [w / 2.0, 0.50, 0.44]);
}

pub fn floor_lamp(s: &mut Set) {
    s.tube(Skin::Metal, [0.0; 3], 0.15, 0.02, BLACK);
    s.bar(
        Skin::Metal,
        [0.0, 0.02, 0.0],
        [0.0, 1.45, 0.0],
        0.012,
        BLACK,
    );
    s.lathe(
        Skin::Glow,
        [0.0; 3],
        &[(0.20, 1.40), (0.14, 1.68)],
        16,
        [1.35, 1.05, 0.66],
    );
    s.solid([-0.15, 0.0, -0.15], [0.15, 1.7, 0.15]);
}

/// Tapis à bordure.
pub fn rug(s: &mut Set, w: f32, d: f32, color: Rgb) {
    s.cube(
        Skin::Matte,
        [0.0, 0.006, 0.0],
        [w, 0.008, d],
        shade(color, 0.62),
    );
    s.cube(
        Skin::Matte,
        [0.0, 0.010, 0.0],
        [w - 0.24, 0.008, d - 0.24],
        color,
    );
    s.cube(
        Skin::Matte,
        [0.0, 0.014, 0.0],
        [w - 0.56, 0.008, d - 0.56],
        shade(color, 1.22),
    );
}

/// Établi d'atelier : plateau épais, étau, tiroirs.
pub fn workbench(s: &mut Set, w: f32) {
    let d = 0.72;
    s.slab(Skin::Matte, [-w / 2.0, 0.86, 0.0], [w / 2.0, 0.94, d], OAK);
    for x in [-w / 2.0 + 0.05, w / 2.0 - 0.05] {
        s.cube(
            Skin::Metal,
            [x, 0.0, d / 2.0],
            [0.08, 0.86, d - 0.08],
            [0.24, 0.30, 0.36],
        );
    }
    s.slab(
        Skin::Matte,
        [-w / 2.0 + 0.1, 0.22, 0.04],
        [w / 2.0 - 0.1, 0.25, d - 0.06],
        STEEL,
    );
    s.at([0.0, 0.25, 0.10], 0.0, |s| {
        stock_shelf(s, Goods::Paint, w - 0.4, 0.40, 0.4)
    });
    s.cube(
        Skin::Metal,
        [-w * 0.34, 0.94, d - 0.16],
        [0.12, 0.13, 0.24],
        [0.16, 0.32, 0.52],
    );
    s.bar(
        Skin::Metal,
        [-w * 0.34, 1.0, d - 0.05],
        [-w * 0.34, 1.0, d + 0.12],
        0.014,
        STEEL,
    );
    for k in 0..4 {
        let x = -w * 0.10 + 0.22 * k as f32;
        s.bar(
            Skin::Metal,
            [x, 0.955, 0.24],
            [x + 0.10, 0.955, 0.52],
            0.012,
            STEEL,
        );
    }
    s.solid([-w / 2.0, 0.0, 0.0], [w / 2.0, 1.0, d]);
}

/// Panneau perforé couvert d'outils.
pub fn tool_wall(s: &mut Set, w: f32) {
    let (y, h) = (1.15, 1.15);
    s.slab(
        Skin::Matte,
        [-w / 2.0, y, 0.0],
        [w / 2.0, y + h, 0.03],
        [0.30, 0.34, 0.38],
    );
    let n = (w / 0.17) as usize;
    for k in 0..n {
        let x = -w / 2.0 + w * (k as f32 + 0.5) / n as f32;
        for row in 0..2 {
            let top = y + h - 0.12 - 0.54 * row as f32;
            let len = s.between(0.20, 0.38);
            let grip = s.pick(&[
                [0.82, 0.16, 0.12],
                [0.92, 0.68, 0.14],
                BLACK,
                [0.16, 0.34, 0.62],
            ]);
            s.bar(
                Skin::Metal,
                [x, top, 0.05],
                [x, top - len, 0.05],
                0.011,
                STEEL,
            );
            s.bar(
                Skin::Satin,
                [x, top - len * 0.55, 0.05],
                [x, top - len, 0.05],
                0.019,
                grip,
            );
            if (k + row) % 3 == 0 {
                s.cube(
                    Skin::Metal,
                    [x, top - 0.03, 0.05],
                    [0.10, 0.04, 0.04],
                    STEEL,
                );
            }
        }
    }
}

pub fn tyre(s: &mut Set, at: P3) {
    s.lathe(
        Skin::Matte,
        at,
        &[
            (0.19, 0.02),
            (0.30, 0.0),
            (0.335, 0.05),
            (0.335, 0.17),
            (0.30, 0.22),
            (0.19, 0.20),
            (0.19, 0.02),
        ],
        20,
        [0.06, 0.06, 0.065],
    );
}

pub fn tyre_stack(s: &mut Set, n: usize) {
    for k in 0..n {
        let (dx, dz) = (s.between(-0.02, 0.02), s.between(-0.02, 0.02));
        tyre(s, [dx, 0.22 * k as f32, dz]);
    }
    s.solid([-0.34, 0.0, -0.34], [0.34, 0.22 * n as f32, 0.34]);
}

/// Servante d'atelier à tiroirs.
pub fn tool_chest(s: &mut Set, color: Rgb) {
    let (w, d) = (0.74, 0.48);
    s.slab(
        Skin::Satin,
        [-w / 2.0, 0.12, 0.0],
        [w / 2.0, 0.98, d],
        color,
    );
    for k in 0..5 {
        let y = 0.16 + 0.16 * k as f32;
        s.slab(
            Skin::Satin,
            [-w / 2.0 + 0.03, y, d],
            [w / 2.0 - 0.03, y + 0.14, d + 0.015],
            shade(color, 1.16),
        );
        s.slab(
            Skin::Metal,
            [-w / 2.0 + 0.08, y + 0.105, d + 0.015],
            [w / 2.0 - 0.08, y + 0.122, d + 0.035],
            STEEL,
        );
    }
    s.slab(Skin::Matte, [-w / 2.0, 0.98, 0.0], [w / 2.0, 1.0, d], BLACK);
    for (x, z) in [(-0.30, 0.07), (0.30, 0.07), (-0.30, 0.41), (0.30, 0.41)] {
        s.tube(Skin::Matte, [x, 0.0, z], 0.05, 0.12, BLACK);
    }
    s.solid([-w / 2.0, 0.0, 0.0], [w / 2.0, 1.0, d + 0.03]);
}

pub fn oil_drum(s: &mut Set, color: Rgb) {
    let mut profile = vec![(0.0, 0.0), (0.285, 0.0)];
    for k in 0..3 {
        let y = 0.28 * (k + 1) as f32;
        profile.extend([(0.285, y - 0.02), (0.30, y), (0.285, y + 0.02)]);
    }
    profile.extend([(0.285, 0.88), (0.265, 0.88), (0.265, 0.86), (0.0, 0.86)]);
    s.lathe(Skin::Satin, [0.0; 3], &profile, 18, color);
    s.solid([-0.30, 0.0, -0.30], [0.30, 0.88, 0.30]);
}

/// Emplacement de voiture peint au sol, `w` × `d`, avec son liseré jaune.
pub fn car_bay(s: &mut Set, w: f32, d: f32) {
    let yellow = [0.90, 0.72, 0.16];
    for x in [-w / 2.0, w / 2.0] {
        s.cube(Skin::Matte, [x, 0.004, 0.0], [0.10, 0.004, d], yellow);
    }
    s.cube(
        Skin::Matte,
        [0.0, 0.004, -d / 2.0],
        [w + 0.10, 0.004, 0.10],
        yellow,
    );
}

/// Podium bas de concession.
pub fn podium(s: &mut Set, r: f32) {
    s.lathe(
        Skin::Satin,
        [0.0; 3],
        &[(r, 0.0), (r, 0.05), (r - 0.03, 0.07), (0.0, 0.07)],
        40,
        [0.16, 0.17, 0.19],
    );
    s.lathe(
        Skin::Glow,
        [0.0; 3],
        &[(r + 0.004, 0.030), (r + 0.004, 0.042)],
        40,
        [1.0, 1.25, 1.5],
    );
}

/// Tringle à crochets d'une boucherie : jambons et saucissons pendus.
pub fn hooks(s: &mut Set, w: f32) {
    let y = 2.55;
    s.bar(
        Skin::Metal,
        [-w / 2.0, y, 0.34],
        [w / 2.0, y, 0.34],
        0.018,
        STEEL,
    );
    for x in [-w / 2.0, 0.0, w / 2.0] {
        s.bar(Skin::Metal, [x, y, 0.34], [x, y + 0.2, 0.0], 0.016, STEEL);
    }
    let n = (w / 0.42) as usize;
    for k in 0..n {
        let x = -w / 2.0 + w * (k as f32 + 0.5) / n as f32;
        s.bar(Skin::Metal, [x, y, 0.34], [x, y - 0.12, 0.34], 0.006, STEEL);
        if k % 3 == 0 {
            let ham = shade([0.62, 0.30, 0.20], s.between(0.85, 1.15));
            s.lathe(
                Skin::Satin,
                [x, y - 0.72, 0.34],
                &[
                    (0.0, 0.0),
                    (0.09, 0.05),
                    (0.115, 0.20),
                    (0.07, 0.42),
                    (0.028, 0.56),
                    (0.0, 0.60),
                ],
                12,
                ham,
            );
        } else {
            for dx in [-0.06_f32, 0.06] {
                let len = s.between(0.30, 0.44);
                s.lathe(
                    Skin::Matte,
                    [x + dx, y - 0.12 - len, 0.34],
                    &[(0.0, 0.0), (0.030, 0.03), (0.032, len - 0.04), (0.0, len)],
                    8,
                    [0.42, 0.20, 0.16],
                );
            }
        }
    }
}

/// Cabines d'essayage : cloisons et rideaux froncés.
pub fn fitting_rooms(s: &mut Set, n: usize, curtain: Rgb) {
    let (cw, d, h) = (1.15, 1.15, 2.15);
    let w = cw * n as f32;
    for k in 0..=n {
        let x = -w / 2.0 + cw * k as f32;
        s.slab(Skin::Matte, [x - 0.025, 0.0, 0.0], [x + 0.025, h, d], WHITE);
    }
    s.bar(
        Skin::Metal,
        [-w / 2.0, h - 0.06, d],
        [w / 2.0, h - 0.06, d],
        0.014,
        BRASS,
    );
    for k in 0..n {
        let x0 = -w / 2.0 + cw * k as f32 + 0.05;
        // La première cabine est ouverte.
        let folds = if k == 0 { 4 } else { 11 };
        for i in 0..folds {
            let x = x0 + 0.095 * i as f32 + 0.045;
            s.lathe(
                Skin::Matte,
                [x, 0.10, d + 0.01 * (i % 2) as f32],
                &[(0.055, 0.0), (0.045, h - 0.18)],
                8,
                curtain,
            );
        }
        s.at([x0 + cw / 2.0 - 0.05, 0.0, 0.0], 0.0, |s| {
            mirror(s, 0.5, 1.5, 0.35, OAK)
        });
    }
    s.solid([-w / 2.0, 0.0, 0.0], [w / 2.0, h, d + 0.05]);
}

/// Mur d'armes : panneau à rainures, éclairage rasant, tablettes et meuble bas à tiroirs.
pub fn gun_wall(s: &mut Set, w: f32, accent: Rgb) {
    s.slab(
        Skin::Matte,
        [-w / 2.0, 0.95, 0.0],
        [w / 2.0, 2.85, 0.05],
        [0.13, 0.13, 0.14],
    );
    for k in 0..12 {
        let y = 1.05 + 0.15 * k as f32;
        s.slab(
            Skin::Satin,
            [-w / 2.0, y, 0.05],
            [w / 2.0, y + 0.10, 0.062],
            [0.20, 0.20, 0.21],
        );
    }
    s.slab(
        Skin::Satin,
        [-w / 2.0, 2.85, 0.0],
        [w / 2.0, 3.05, 0.22],
        accent,
    );
    s.slab(
        Skin::Glow,
        [-w / 2.0 + 0.1, 2.835, 0.14],
        [w / 2.0 - 0.1, 2.85, 0.19],
        [1.9, 1.8, 1.6],
    );
    s.slab(
        Skin::Satin,
        [-w / 2.0, 0.0, 0.0],
        [w / 2.0, 0.92, 0.42],
        [0.17, 0.18, 0.18],
    );
    s.slab(
        Skin::Satin,
        [-w / 2.0, 0.92, 0.0],
        [w / 2.0, 0.95, 0.45],
        BLACK,
    );
    let n = (w / 0.8) as usize;
    for k in 0..n {
        let x = -w / 2.0 + w * (k as f32 + 0.5) / n as f32;
        for row in 0..3 {
            let y = 0.08 + 0.28 * row as f32;
            s.cube(
                Skin::Satin,
                [x, y, 0.42],
                [w / n as f32 - 0.05, 0.25, 0.02],
                [0.25, 0.26, 0.26],
            );
            s.cube(Skin::Metal, [x, y + 0.18, 0.44], [0.16, 0.02, 0.02], STEEL);
        }
    }
    s.solid([-w / 2.0, 0.0, 0.0], [w / 2.0, 3.05, 0.45]);
}

// --- Presse, beauté, carrosserie, café, restaurant ------------------------------------------

/// Couvertures de magazines : photo de une imprimée.
const COVERS: [usize; 7] = [
    print::PORTRAIT,
    print::TRAVEL,
    print::FILM,
    print::LANDSCAPE,
    print::CAR,
    print::WORLD,
    print::ABSTRACT,
];

/// Un magazine debout, vu de face : fond coloré, photo de une et bandeau du titre.
fn magazine(s: &mut Set, at: P3, w: f32, h: f32) {
    let color = s.pick(&LABELS);
    let [x, y, z] = at;
    s.slab(
        Skin::Satin,
        [x - w / 2.0, y, z],
        [x + w / 2.0, y + h, z + 0.012],
        color,
    );
    let cell = s.pick(&COVERS);
    s.picture(
        Skin::Print,
        [x, y + h * 0.44, z + 0.013],
        (w * 0.84, h * 0.62),
        cell,
    );
    let band = if s.roll() < 0.5 { WHITE } else { BLACK };
    s.slab(
        Skin::Satin,
        [x - w * 0.42, y + h * 0.80, z + 0.012],
        [x + w * 0.42, y + h * 0.93, z + 0.014],
        band,
    );
}

/// Présentoir mural à magazines, en gradins : les couvertures se chevauchent, la une visible.
/// Dos au mur (z = 0), l'avant vers +Z.
pub fn magazine_rack(s: &mut Set, w: f32, body: Rgb) {
    let h = 1.95;
    s.slab(Skin::Matte, [-w / 2.0, 0.0, 0.0], [w / 2.0, h, 0.03], body);
    for x in [-w / 2.0, w / 2.0 - 0.03] {
        s.slab(Skin::Matte, [x, 0.0, 0.0], [x + 0.03, h, 0.46], body);
    }
    s.slab(
        Skin::Matte,
        [-w / 2.0, 0.0, 0.0],
        [w / 2.0, 0.16, 0.46],
        shade(body, 0.7),
    );
    let n = ((w - 0.06) / 0.23).floor().max(1.0) as usize;
    let cell = (w - 0.06) / n as f32;
    for k in 0..5 {
        let y = 0.16 + 0.35 * k as f32;
        let front = 0.44 - 0.07 * k as f32;
        s.slab(
            Skin::Matte,
            [-w / 2.0 + 0.03, y, 0.03],
            [w / 2.0 - 0.03, y + 0.02, front],
            body,
        );
        s.slab(
            Skin::Glass,
            [-w / 2.0 + 0.03, y, front - 0.01],
            [w / 2.0 - 0.03, y + 0.07, front],
            GLASS,
        );
        for i in 0..n {
            let x = -w / 2.0 + 0.03 + cell * (i as f32 + 0.5);
            let lean = 0.02 * (i % 2) as f32;
            magazine(s, [x, y + 0.02, front - 0.05 - lean], cell - 0.02, 0.29);
        }
    }
    s.solid([-w / 2.0, 0.0, 0.0], [w / 2.0, h, 0.46]);
}

/// Présentoir à journaux posé au sol : trois gradins de piles, la une affichée sur chaque
/// contremarche. Centré, l'avant vers +Z.
pub fn newspaper_stand(s: &mut Set, w: f32) {
    let paper = [0.90, 0.89, 0.84];
    for k in 0..3 {
        let (y, z0) = (0.30 + 0.24 * k as f32, -0.30 + 0.0 * k as f32);
        let z1 = 0.30 - 0.18 * k as f32;
        s.slab(Skin::Matte, [-w / 2.0, 0.0, z0], [w / 2.0, y, z1], WALNUT);
        let piles = ((w / 0.40).floor() as usize).max(1);
        let pw = w / piles as f32;
        for i in 0..piles {
            let x = -w / 2.0 + pw * (i as f32 + 0.5);
            let height = s.between(0.03, 0.08);
            s.slab(
                Skin::Matte,
                [x - pw * 0.42, y, z1 - 0.30 + 0.12],
                [x + pw * 0.42, y + height, z1 - 0.02],
                paper,
            );
            s.slab(
                Skin::Matte,
                [x - pw * 0.36, y + height, z1 - 0.10],
                [x + pw * 0.36, y + height + 0.004, z1 - 0.06],
                BLACK,
            );
            s.picture(
                Skin::Print,
                [x, y - 0.11, z1 + 0.002],
                (pw * 0.84, 0.20),
                print::NEWS,
            );
        }
    }
    s.solid([-w / 2.0, 0.0, -0.30], [w / 2.0, 0.78, 0.30]);
}

/// Tourniquet de cartes postales : un mât et quatre faces de cartes. Centré.
pub fn card_spinner(s: &mut Set) {
    s.lathe(
        Skin::Metal,
        [0.0; 3],
        &[(0.22, 0.0), (0.20, 0.03), (0.02, 0.05), (0.02, 1.80)],
        10,
        BLACK,
    );
    let cards = [
        print::LANDSCAPE,
        print::TRAVEL,
        print::WORLD,
        print::PORTRAIT,
    ];
    for face in 0..4 {
        s.at([0.0; 3], std::f32::consts::FRAC_PI_2 * face as f32, |s| {
            s.slab(
                Skin::Metal,
                [-0.17, 0.55, 0.04],
                [0.17, 1.72, 0.05],
                shade(STEEL, 0.7),
            );
            for row in 0..5 {
                for col in 0..2 {
                    let x = -0.085 + 0.17 * col as f32;
                    let y = 0.66 + 0.21 * row as f32;
                    let cell = cards[(row + col + face) % cards.len()];
                    s.picture(Skin::Print, [x, y, 0.06], (0.15, 0.10), cell);
                }
            }
        });
    }
    s.solid([-0.22, 0.0, -0.22], [0.22, 1.8, 0.22]);
}

/// Table de manucure : lampe, coussin pour la main, rangée de vernis. Le côté cliente est vers
/// +Z, la praticienne de l'autre côté ; une chaise de chaque côté.
pub fn manicure_table(s: &mut Set, top: Rgb, seat: Rgb) {
    let (w, d, h) = (1.0, 0.50, 0.74);
    for (x, z) in [(-0.45, -0.20), (0.45, -0.20), (-0.45, 0.20), (0.45, 0.20)] {
        s.bar(Skin::Metal, [x, 0.0, z], [x, h - 0.03, z], 0.016, STEEL);
    }
    s.slab(
        Skin::Satin,
        [-w / 2.0, h - 0.03, -d / 2.0],
        [w / 2.0, h, d / 2.0],
        top,
    );
    s.slab(
        Skin::Satin,
        [-w / 2.0 + 0.04, h - 0.18, -d / 2.0 + 0.03],
        [w / 2.0 - 0.04, h - 0.04, -0.02],
        shade(top, 0.9),
    );
    // Coussin pour poser la main et petite serviette.
    s.cube(Skin::Matte, [0.0, h, 0.08], [0.22, 0.05, 0.16], seat);
    s.cube(Skin::Matte, [0.18, h, 0.10], [0.16, 0.01, 0.20], WHITE);
    // Lampe articulée.
    s.tube(Skin::Metal, [-0.38, h, -0.14], 0.06, 0.02, BLACK);
    s.bar(
        Skin::Metal,
        [-0.38, h, -0.14],
        [-0.34, h + 0.36, -0.10],
        0.010,
        BLACK,
    );
    s.bar(
        Skin::Metal,
        [-0.34, h + 0.36, -0.10],
        [-0.16, h + 0.40, 0.02],
        0.010,
        BLACK,
    );
    s.lathe(
        Skin::Metal,
        [-0.16, h + 0.31, 0.02],
        &[(0.0, 0.10), (0.04, 0.10), (0.07, 0.0)],
        8,
        BLACK,
    );
    s.ball(Skin::Glow, [-0.16, h + 0.32, 0.02], 0.025, [2.2, 2.1, 1.9]);
    // Vernis de toutes les couleurs, au fond de la table.
    for k in 0..9 {
        let x = -0.05 + 0.055 * k as f32;
        bottle(s, [x, h, -0.17], 0.016, 0.075, POLISH[k % POLISH.len()]);
    }
    s.solid([-w / 2.0, 0.0, -d / 2.0], [w / 2.0, h, d / 2.0]);
    s.at([0.0, 0.0, MANICURE_CLIENT], std::f32::consts::PI, |s| {
        chair(s, WHITE, seat)
    });
    s.at([0.0, 0.0, -MANICURE_STAFF], 0.0, |s| chair(s, WHITE, seat));
}

/// Table de manucure : distance de son centre à la chaise de la cliente et à celle de la
/// praticienne (m).
pub const MANICURE_CLIENT: f32 = 0.62;
pub const MANICURE_STAFF: f32 = 0.58;

/// Couleurs de vernis à ongles.
const POLISH: [Rgb; 12] = [
    [0.80, 0.06, 0.10],
    [0.92, 0.36, 0.52],
    [0.98, 0.70, 0.74],
    [0.55, 0.06, 0.20],
    [0.62, 0.20, 0.62],
    [0.18, 0.20, 0.62],
    [0.10, 0.52, 0.66],
    [0.16, 0.56, 0.34],
    [0.96, 0.78, 0.22],
    [0.96, 0.46, 0.18],
    [0.88, 0.82, 0.76],
    [0.08, 0.08, 0.10],
];

/// Mur de vernis : fines étagères garnies de flacons, couleur par couleur. Dos au mur.
pub fn polish_wall(s: &mut Set, w: f32, body: Rgb) {
    let h = 1.9;
    s.slab(Skin::Satin, [-w / 2.0, 0.6, 0.0], [w / 2.0, h, 0.03], body);
    let n = ((w - 0.08) / 0.045) as usize;
    for row in 0..8 {
        let y = 0.70 + 0.15 * row as f32;
        s.slab(
            Skin::Glass,
            [-w / 2.0 + 0.02, y, 0.03],
            [w / 2.0 - 0.02, y + 0.012, 0.11],
            GLASS,
        );
        for i in 0..n {
            let x = -w / 2.0 + 0.04 + 0.045 * i as f32 + 0.022;
            let c = POLISH[(i * POLISH.len() / n.max(1) + row) % POLISH.len()];
            bottle(s, [x, y + 0.012, 0.07], 0.014, 0.065, c);
        }
    }
    s.solid([-w / 2.0, 0.6, 0.0], [w / 2.0, h, 0.12]);
}

/// Lit de soin : matelas rembourré, têtière, serviette pliée, et une desserte de pots. Long selon
/// Z, tête vers −Z, centré.
pub fn treatment_bed(s: &mut Set, cover: Rgb) {
    let (w, l, h) = (0.70, 1.90, 0.66);
    for (x, z) in [(-0.30, -0.85), (0.30, -0.85), (-0.30, 0.85), (0.30, 0.85)] {
        s.bar(Skin::Metal, [x, 0.0, z], [x, h - 0.10, z], 0.022, STEEL);
    }
    s.slab(
        Skin::Matte,
        [-w / 2.0, h - 0.12, -l / 2.0],
        [w / 2.0, h - 0.06, l / 2.0],
        shade(cover, 0.6),
    );
    s.slab(
        Skin::Satin,
        [-w / 2.0, h - 0.06, -l / 2.0 + 0.30],
        [w / 2.0, h + 0.05, l / 2.0],
        cover,
    );
    // Têtière relevée, drap de papier blanc et serviette roulée.
    s.slab(
        Skin::Satin,
        [-w / 2.0, h - 0.04, -l / 2.0],
        [w / 2.0, h + 0.16, -l / 2.0 + 0.30],
        cover,
    );
    s.slab(
        Skin::Matte,
        [-0.24, h + 0.05, -0.40],
        [0.24, h + 0.054, l / 2.0 - 0.05],
        WHITE,
    );
    s.bar(
        Skin::Matte,
        [-0.22, h + 0.10, l / 2.0 - 0.18],
        [0.22, h + 0.10, l / 2.0 - 0.18],
        0.05,
        WHITE,
    );
    s.solid([-w / 2.0, 0.0, -l / 2.0], [w / 2.0, h + 0.16, l / 2.0]);
    // Desserte à roulettes, deux plateaux de pots et de flacons.
    s.at([w / 2.0 + 0.36, 0.0, -0.45], 0.0, |s| {
        for y in [0.30_f32, 0.78] {
            s.slab(
                Skin::Satin,
                [-0.22, y, -0.18],
                [0.22, y + 0.02, 0.18],
                WHITE,
            );
        }
        for (x, z) in [(-0.20, -0.16), (0.20, -0.16), (-0.20, 0.16), (0.20, 0.16)] {
            s.bar(Skin::Metal, [x, 0.04, z], [x, 0.80, z], 0.010, STEEL);
            s.ball(Skin::Satin, [x, 0.03, z], 0.03, BLACK);
        }
        for k in 0..5 {
            let x = -0.16 + 0.08 * k as f32;
            let c = LABELS[(k * 3) % LABELS.len()];
            s.tube(Skin::Satin, [x, 0.80, -0.06], 0.03, 0.05, c);
            bottle(s, [x, 0.80, 0.08], 0.018, 0.12, shade(c, 1.2));
        }
        s.solid([-0.22, 0.0, -0.18], [0.22, 0.82, 0.18]);
    });
}

/// Îlot de parfums : socle rond à gradins, flacons de toutes formes et bouchons dorés. Centré.
pub fn perfume_island(s: &mut Set, body: Rgb) {
    s.lathe(
        Skin::Satin,
        [0.0; 3],
        &[
            (0.0, 0.0),
            (0.55, 0.0),
            (0.55, 0.80),
            (0.36, 0.80),
            (0.36, 0.98),
            (0.18, 0.98),
            (0.18, 1.14),
            (0.0, 1.14),
        ],
        24,
        body,
    );
    let tiers = [(0.80_f32, 0.46_f32, 10), (0.98, 0.27, 6), (1.14, 0.0, 1)];
    for (t, (y, r, n)) in tiers.into_iter().enumerate() {
        for k in 0..n {
            let a = std::f32::consts::TAU * k as f32 / n as f32 + 0.3 * t as f32;
            let at = [a.sin() * r, y, a.cos() * r];
            let tint = mix(LABELS[(k + t * 4) % LABELS.len()], GLASS, 0.45);
            if (k + t) % 2 == 0 {
                bottle(s, at, 0.035, 0.15, tint);
            } else {
                s.cube(Skin::Glass, at, [0.07, 0.10, 0.04], tint);
            }
            let cap = [at[0], y + if (k + t) % 2 == 0 { 0.15 } else { 0.10 }, at[2]];
            s.cube(Skin::Metal, cap, [0.035, 0.03, 0.035], BRASS);
        }
    }
    s.solid([-0.55, 0.0, -0.55], [0.55, 1.14, 0.55]);
}

/// Cabine de peinture ouverte à l'avant (+Z) : montants d'acier, parois blanches vitrées en
/// haut, plafond filtrant éclairé et caillebotis au sol. `w` × `d` au sol, `h` de haut, centrée.
pub fn paint_booth(s: &mut Set, w: f32, d: f32, h: f32) {
    let (x0, x1, z0, z1) = (-w / 2.0, w / 2.0, -d / 2.0, d / 2.0);
    let panel = [0.90, 0.91, 0.90];
    // Caillebotis : bandes sombres au sol.
    let mut z = z0 + 0.15;
    while z < z1 - 0.1 {
        s.slab(
            Skin::Metal,
            [x0 + 0.1, 0.0, z],
            [x1 - 0.1, 0.012, z + 0.12],
            [0.20, 0.21, 0.22],
        );
        z += 0.20;
    }
    // Parois : basses pleines, hautes vitrées, et le fond plein.
    for x in [x0, x1 - 0.06] {
        s.slab(Skin::Satin, [x, 0.0, z0], [x + 0.06, 1.3, z1], panel);
        s.slab(
            Skin::Glass,
            [x + 0.02, 1.3, z0],
            [x + 0.04, h - 0.2, z1],
            GLASS,
        );
        s.slab(Skin::Satin, [x, h - 0.2, z0], [x + 0.06, h, z1], panel);
        s.solid([x, 0.0, z0], [x + 0.06, h, z1]);
    }
    s.slab(Skin::Satin, [x0, 0.0, z0], [x1, h, z0 + 0.06], panel);
    s.solid([x0, 0.0, z0], [x1, h, z0 + 0.06]);
    // Montants, linteau et toit.
    for (x, z) in [(x0, z0), (x1, z0), (x0, z1), (x1, z1)] {
        s.cube(
            Skin::Metal,
            [x, 0.0, z],
            [0.10, h + 0.1, 0.10],
            shade(STEEL, 0.8),
        );
    }
    s.slab(
        Skin::Metal,
        [x0 - 0.05, h - 0.25, z1 - 0.05],
        [x1 + 0.05, h, z1 + 0.05],
        shade(STEEL, 0.8),
    );
    s.slab(Skin::Satin, [x0, h, z0], [x1, h + 0.1, z1], panel);
    for k in 0..3 {
        let zz = z0 + d * (k as f32 + 0.5) / 3.0;
        s.slab(
            Skin::Glow,
            [x0 + 0.3, h - 0.02, zz - 0.35],
            [x1 - 0.3, h, zz + 0.35],
            [1.8, 1.8, 1.75],
        );
    }
    // Pistolet et tuyau accrochés à la paroi, filtres au fond.
    s.at(
        [x0 + 0.06, 0.0, z0 + 0.8],
        std::f32::consts::FRAC_PI_2,
        |s| {
            s.cube(Skin::Metal, [0.0, 1.35, 0.05], [0.06, 0.10, 0.08], STEEL);
            s.bar(
                Skin::Metal,
                [0.0, 1.30, 0.08],
                [0.0, 1.18, 0.12],
                0.012,
                BLACK,
            );
            s.bar(
                Skin::Matte,
                [0.0, 1.30, 0.05],
                [0.0, 0.40, 0.05],
                0.01,
                [0.10, 0.30, 0.60],
            );
        },
    );
    for k in 0..3 {
        let x = x0 + w * (k as f32 + 0.5) / 3.0;
        s.slab(
            Skin::Matte,
            [x - 0.45, 0.25, z0 + 0.06],
            [x + 0.45, 1.05, z0 + 0.08],
            [0.70, 0.70, 0.62],
        );
    }
}

/// Compresseur sur roues : réservoir couché, moteur, manomètre et tuyau enroulé. Centré.
pub fn compressor(s: &mut Set, color: Rgb) {
    s.bar(
        Skin::Satin,
        [-0.40, 0.32, 0.0],
        [0.40, 0.32, 0.0],
        0.20,
        color,
    );
    for z in [-0.20_f32, 0.20] {
        s.bar(
            Skin::Matte,
            [0.32, 0.10, z],
            [0.32, 0.10, z + 0.06 * z.signum()],
            0.10,
            BLACK,
        );
    }
    s.bar(
        Skin::Metal,
        [-0.32, 0.0, 0.0],
        [-0.32, 0.14, 0.0],
        0.02,
        STEEL,
    );
    s.cube(
        Skin::Satin,
        [0.05, 0.52, 0.0],
        [0.36, 0.22, 0.26],
        shade(color, 0.6),
    );
    s.tube(Skin::Metal, [-0.22, 0.52, 0.10], 0.05, 0.03, WHITE);
    s.bar(
        Skin::Metal,
        [-0.45, 0.60, 0.0],
        [-0.45, 0.85, 0.0],
        0.015,
        STEEL,
    );
    s.bar(
        Skin::Metal,
        [-0.45, 0.85, -0.15],
        [-0.45, 0.85, 0.15],
        0.015,
        STEEL,
    );
    for k in 0..10 {
        let a = std::f32::consts::TAU * k as f32 / 10.0;
        let b = std::f32::consts::TAU * (k + 1) as f32 / 10.0;
        let p = |a: f32| [0.18 * a.cos(), 0.75 + 0.12 * a.sin(), 0.24];
        s.bar(Skin::Matte, p(a), p(b), 0.014, [0.85, 0.25, 0.12]);
    }
    s.solid([-0.50, 0.0, -0.26], [0.50, 0.85, 0.30]);
}

/// Tréteau portant une portière en apprêt gris, un pan masqué de papier. Centré, la portière
/// face à +Z.
pub fn panel_stand(s: &mut Set, primer: Rgb) {
    for x in [-0.50_f32, 0.50] {
        s.bar(Skin::Metal, [x, 0.02, -0.30], [x, 1.0, 0.0], 0.02, BLACK);
        s.bar(Skin::Metal, [x, 0.02, 0.30], [x, 1.0, 0.0], 0.02, BLACK);
    }
    s.bar(
        Skin::Metal,
        [-0.55, 1.0, 0.0],
        [0.55, 1.0, 0.0],
        0.02,
        BLACK,
    );
    // La portière : caisson bas, montants de vitre.
    s.slab(
        Skin::Satin,
        [-0.55, 0.40, -0.03],
        [0.55, 1.02, 0.03],
        primer,
    );
    s.slab(
        Skin::Satin,
        [-0.55, 1.02, -0.02],
        [-0.47, 1.40, 0.02],
        primer,
    );
    s.slab(Skin::Satin, [0.40, 1.02, -0.02], [0.55, 1.40, 0.02], primer);
    s.slab(
        Skin::Satin,
        [-0.55, 1.36, -0.02],
        [0.55, 1.42, 0.02],
        primer,
    );
    s.slab(
        Skin::Matte,
        [-0.46, 1.02, -0.01],
        [0.39, 1.36, 0.01],
        [0.86, 0.80, 0.62],
    );
    s.cube(Skin::Metal, [0.30, 0.86, 0.035], [0.14, 0.03, 0.02], BLACK);
    s.solid([-0.55, 0.0, -0.30], [0.55, 1.42, 0.30]);
}

/// Nuancier mural : une grille de pastilles de peinture. Dos au mur.
pub fn color_chart(s: &mut Set, w: f32, h: f32, y: f32) {
    s.slab(
        Skin::Satin,
        [-w / 2.0 - 0.03, y - 0.03, 0.0],
        [w / 2.0 + 0.03, y + h + 0.03, 0.02],
        WHITE,
    );
    let (cols, rows) = (((w / 0.11) as usize).max(1), ((h / 0.11) as usize).max(1));
    for r in 0..rows {
        for c in 0..cols {
            let hue = c as f32 / cols as f32;
            let light = 0.25 + 0.65 * r as f32 / rows as f32;
            let x = -w / 2.0 + w * (c as f32 + 0.5) / cols as f32;
            let yy = y + h * (r as f32 + 0.5) / rows as f32;
            s.slab(
                Skin::Satin,
                [x - 0.04, yy - 0.04, 0.02],
                [x + 0.04, yy + 0.04, 0.026],
                hue_color(hue, light),
            );
        }
    }
}

/// Une teinte franche (0 à 1 sur le cercle des couleurs), foncée sous 0,5 de `light`,
/// éclaircie au-dessus.
fn hue_color(hue: f32, light: f32) -> Rgb {
    let h = hue.fract() * 6.0;
    let pure = [
        ((h - 3.0).abs() - 1.0).clamp(0.0, 1.0),
        (2.0 - (h - 2.0).abs()).clamp(0.0, 1.0),
        (2.0 - (h - 4.0).abs()).clamp(0.0, 1.0),
    ];
    if light < 0.5 {
        shade(pure, light * 2.0)
    } else {
        mix(pure, WHITE, (light - 0.5) * 1.6)
    }
}

/// Ardoise du jour : cadre de bois et lignes à la craie. Dos au mur, bas du cadre à `y`.
pub fn chalkboard(s: &mut Set, w: f32, h: f32, y: f32) {
    s.slab(
        Skin::Matte,
        [-w / 2.0 - 0.05, y - 0.05, 0.0],
        [w / 2.0 + 0.05, y + h + 0.05, 0.03],
        WALNUT,
    );
    s.slab(
        Skin::Matte,
        [-w / 2.0, y, 0.03],
        [w / 2.0, y + h, 0.035],
        [0.10, 0.12, 0.11],
    );
    let chalk = [0.86, 0.86, 0.82];
    let lines = ((h - 0.2) / 0.11) as usize;
    s.slab(
        Skin::Matte,
        [-w * 0.30, y + h - 0.14, 0.035],
        [w * 0.30, y + h - 0.08, 0.037],
        chalk,
    );
    for k in 1..lines {
        let yy = y + h - 0.12 - 0.11 * k as f32;
        let len = s.between(0.35, 0.62) * w;
        s.slab(
            Skin::Matte,
            [-w / 2.0 + 0.08, yy, 0.035],
            [-w / 2.0 + 0.08 + len, yy + 0.022, 0.037],
            chalk,
        );
        s.slab(
            Skin::Matte,
            [w / 2.0 - 0.20, yy, 0.035],
            [w / 2.0 - 0.08, yy + 0.022, 0.037],
            chalk,
        );
    }
}

/// Porte-journaux mural : journaux pliés sur leurs baguettes de bois. Dos au mur.
pub fn newspaper_poles(s: &mut Set, n: usize) {
    let w = 0.42 * n as f32;
    s.slab(
        Skin::Matte,
        [-w / 2.0, 1.62, 0.0],
        [w / 2.0, 1.70, 0.05],
        WALNUT,
    );
    for k in 0..n {
        let x = -w / 2.0 + 0.42 * (k as f32 + 0.5);
        s.bar(
            Skin::Matte,
            [x - 0.20, 1.58, 0.07],
            [x + 0.20, 1.58, 0.07],
            0.012,
            OAK,
        );
        s.slab(
            Skin::Matte,
            [x - 0.17, 1.12, 0.06],
            [x + 0.17, 1.57, 0.075],
            [0.90, 0.89, 0.84],
        );
        s.picture(Skin::Print, [x, 1.40, 0.077], (0.30, 0.26), print::NEWS);
    }
}

/// Gâteau sous cloche de verre, sur son pied. Repère : posé sur le plateau.
pub fn cake_stand(s: &mut Set, cake: Rgb) {
    s.lathe(
        Skin::Satin,
        [0.0; 3],
        &[
            (0.08, 0.0),
            (0.03, 0.02),
            (0.025, 0.10),
            (0.16, 0.11),
            (0.16, 0.12),
            (0.0, 0.12),
        ],
        14,
        WHITE,
    );
    s.lathe(
        Skin::Satin,
        [0.0, 0.12, 0.0],
        &[(0.12, 0.0), (0.12, 0.08), (0.0, 0.08)],
        14,
        cake,
    );
    s.lathe(
        Skin::Satin,
        [0.0, 0.20, 0.0],
        &[(0.12, 0.0), (0.11, 0.012), (0.0, 0.016)],
        14,
        [0.96, 0.93, 0.86],
    );
    s.lathe(
        Skin::Glass,
        [0.0, 0.12, 0.0],
        &[(0.15, 0.0), (0.15, 0.18), (0.10, 0.25), (0.0, 0.27)],
        14,
        GLASS,
    );
}

/// Table de restaurant dressée : nappe, et à chaque place assiette, verre, couverts ; carafe et
/// bougie au milieu. Mêmes chaises que `bistro_table`.
pub fn dinner_table(s: &mut Set, chairs: usize, cloth: Rgb, seat: Rgb) {
    let top = 0.74;
    s.lathe(
        Skin::Metal,
        [0.0; 3],
        &[
            (0.24, 0.0),
            (0.22, 0.025),
            (0.035, 0.05),
            (0.035, top - 0.02),
        ],
        12,
        BLACK,
    );
    s.lathe(
        Skin::Matte,
        [0.0; 3],
        &[
            (0.0, top + 0.004),
            (0.40, top + 0.004),
            (0.43, top - 0.03),
            (0.45, top - 0.26),
        ],
        20,
        cloth,
    );
    s.solid([-0.32, 0.0, -0.32], [0.32, top, 0.32]);
    // Carafe d'eau et bougie.
    bottle(s, [0.04, top, -0.04], 0.04, 0.22, GLASS);
    s.tube(Skin::Satin, [-0.06, top, 0.05], 0.018, 0.10, WHITE);
    s.ball(
        Skin::Glow,
        [-0.06, top + 0.12, 0.05],
        0.012,
        [2.4, 1.6, 0.6],
    );
    for k in 0..chairs {
        let a = std::f32::consts::TAU * k as f32 / chairs as f32 + 0.5;
        s.at(
            [a.sin() * CHAIR_RING, 0.0, a.cos() * CHAIR_RING],
            a + std::f32::consts::PI,
            |s| chair(s, WALNUT, seat),
        );
        // La place : repère tourné vers l'assis, assiette devant lui.
        s.at([0.0, top + 0.004, 0.0], a, |s| {
            s.lathe(
                Skin::Satin,
                [0.0, 0.0, 0.26],
                &[
                    (0.0, 0.0),
                    (0.075, 0.0),
                    (0.11, 0.015),
                    (0.115, 0.018),
                    (0.0, 0.010),
                ],
                14,
                WHITE,
            );
            s.cube(Skin::Metal, [-0.14, 0.0, 0.26], [0.016, 0.004, 0.17], STEEL);
            s.cube(Skin::Metal, [0.14, 0.0, 0.26], [0.016, 0.004, 0.19], STEEL);
            s.lathe(
                Skin::Glass,
                [0.12, 0.0, 0.12],
                &[
                    (0.03, 0.0),
                    (0.005, 0.01),
                    (0.005, 0.07),
                    (0.035, 0.10),
                    (0.04, 0.15),
                ],
                9,
                GLASS,
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tous les meubles : dos au mur, posés au sol, et assez légers.
    #[test]
    fn furniture_is_light_and_never_dips_into_the_floor() {
        type Piece = (&'static str, fn(&mut Set));
        let pieces: [Piece; 32] = [
            ("étagère", |s| {
                shelf(s, [2.0, 2.2, 0.4], 5, OAK, &[Goods::Bottles])
            }),
            ("gondole", |s| {
                gondola(s, 2.4, 1.5, WHITE, &[Goods::Cans, Goods::Boxes])
            }),
            ("vitrine", |s| display_case(s, 2.0, OAK, &[Goods::Bread])),
            ("frigos", |s| fridges(s, 3)),
            ("portant", |s| clothes_rail(s, 1.8)),
            ("mannequin", mannequin),
            ("plante", |s| plant(s, 1.4)),
            ("bistrot", |s| bistro_table(s, 3, OAK, BLACK)),
            ("canapé", |s| sofa(s, 2.1, WHITE)),
            ("fruits", |s| fruit_stand(s, 4)),
            ("coiffure", |s| salon_station(s, BLACK)),
            ("bar", |s| back_bar(s, 4.0)),
            ("fleurs", |s| flower_stand(s, 5)),
            ("coffre", vault_door),
            ("lit", |s| bed(s, WHITE)),
            ("cuisine", |s| kitchen(s, 4.4, WHITE)),
            ("outils", |s| tool_wall(s, 3.0)),
            ("servante", |s| tool_chest(s, BLACK)),
            ("magazines", |s| magazine_rack(s, 2.7, OAK)),
            ("journaux", |s| newspaper_stand(s, 1.6)),
            ("cartes", card_spinner),
            ("manucure", |s| manicure_table(s, WHITE, BLACK)),
            ("vernis", |s| polish_wall(s, 2.4, WHITE)),
            ("soin", |s| treatment_bed(s, WHITE)),
            ("parfums", |s| perfume_island(s, WHITE)),
            ("cabine", |s| paint_booth(s, 3.9, 6.4, 3.0)),
            ("compresseur", |s| compressor(s, BLACK)),
            ("portière", |s| panel_stand(s, STEEL)),
            ("nuancier", |s| color_chart(s, 1.8, 0.9, 2.5)),
            ("ardoise", |s| chalkboard(s, 1.1, 0.85, 1.3)),
            ("porte-journaux", |s| newspaper_poles(s, 3)),
            ("table dressée", |s| dinner_table(s, 3, WHITE, BLACK)),
        ];
        for (name, build) in pieces {
            let mut s = Set::new(9);
            build(&mut s);
            let n = s.triangles();
            assert!((60..26_000).contains(&n), "{name} : {n} triangles");
            for p in s.parts.iter().flat_map(|m| &m.positions) {
                assert!(p[1] > -1e-3, "{name} sous le sol : {p:?}");
                assert!(p.iter().all(|v| v.is_finite()), "{name}");
            }
        }
    }
}
