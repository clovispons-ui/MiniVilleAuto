//! Images imprimées des intérieurs, dessinées par le code : affiches, tableaux, menus, écrans,
//! et les sols (parquet, carrelage, damier, béton). Aucune marque ni œuvre réelle.

use crate::map::shops::{ATLAS_SIZE, Canvas};

/// L'atlas : 4 × 4 images carrées de 128 pixels.
const CELL: usize = 128;
const PER_ROW: usize = 4;

pub const MENU: usize = 0;
pub const PRICES: usize = 1;
pub const SALE: usize = 2;
pub const HEALTH: usize = 3;
pub const LANDSCAPE: usize = 4;
pub const ABSTRACT: usize = 5;
pub const PORTRAIT: usize = 6;
pub const OPEN: usize = 7;
pub const CAR: usize = 8;
pub const TARGET: usize = 9;
pub const FILM: usize = 10;
pub const TRAVEL: usize = 11;
pub const NEWS: usize = 12;
pub const DESKTOP: usize = 13;
pub const WORLD: usize = 14;
pub const CLOCK: usize = 15;

/// Rectangle UV d'une image, rogné de 2 px (mipmaps voisines).
pub fn cell_uv(cell: usize) -> [f32; 4] {
    let s = ATLAS_SIZE as f32;
    let (x, y) = (
        (cell % PER_ROW * CELL) as f32,
        (cell / PER_ROW * CELL) as f32,
    );
    let c = CELL as f32;
    [
        (x + 2.0) / s,
        (y + 2.0) / s,
        (x + c - 2.0) / s,
        (y + c - 2.0) / s,
    ]
}

/// Pixels et mipmaps de l'atlas.
pub fn atlas() -> (Vec<u8>, u32) {
    let mut c = Canvas::new();
    for cell in 0..PER_ROW * PER_ROW {
        let (x, y) = (
            (cell % PER_ROW * CELL) as i32,
            (cell / PER_ROW * CELL) as i32,
        );
        draw(&mut c, cell, x, y);
    }
    crate::map::mip_chain(c.px, ATLAS_SIZE as usize)
}

/// Faux texte : des traits de longueurs variées.
fn lines(c: &mut Canvas, x: i32, y: i32, n: i32, step: i32, width: i32, ink: [u8; 3]) {
    for k in 0..n {
        let w = width - (k * 37 % 5) * width / 12;
        c.rect(x, y + k * step, w, 2, ink);
    }
}

fn centered(c: &mut Canvas, x: i32, y: i32, text: &str, scale: i32, ink: [u8; 3]) {
    let w = text.chars().count() as i32 * 6 * scale - scale;
    c.text(x + (CELL as i32 - w) / 2, y, text, scale, ink);
}

fn draw(c: &mut Canvas, cell: usize, x: i32, y: i32) {
    let n = CELL as i32;
    let (fx, fy) = (x as f32, y as f32);
    let fill = |c: &mut Canvas, col| c.rect(x, y, n, n, col);
    let sky = |c: &mut Canvas, top: [f32; 3], low: [f32; 3], h: i32| {
        for k in 0..h {
            let t = k as f32 / h as f32;
            let col = [0, 1, 2].map(|i| (top[i] + (low[i] - top[i]) * t) as u8);
            c.rect(x, y + k, n, 1, col);
        }
    };
    match cell {
        MENU => {
            fill(c, [28, 32, 30]);
            centered(c, x, y + 10, "MENU", 3, [240, 235, 220]);
            c.rect(x + 12, y + 36, n - 24, 2, [200, 170, 90]);
            for k in 0..7 {
                lines(
                    c,
                    x + 12,
                    y + 46 + k * 11,
                    1,
                    1,
                    66 - k * 3 % 17,
                    [215, 212, 200],
                );
                c.rect(x + 100, y + 46 + k * 11, 14, 2, [200, 170, 90]);
            }
        }
        PRICES => {
            fill(c, [246, 243, 234]);
            c.rect(x, y, n, 24, [170, 40, 40]);
            centered(c, x, y + 5, "PROMO", 2, [255, 250, 235]);
            for k in 0..3 {
                let yy = y + 32 + k * 31;
                c.rect(
                    x + 10,
                    yy,
                    26,
                    24,
                    [[214, 150, 60], [90, 150, 70], [70, 110, 170]][k as usize],
                );
                lines(c, x + 44, yy + 4, 3, 7, 60, [70, 66, 60]);
            }
        }
        SALE => {
            fill(c, [196, 40, 52]);
            c.ring(fx + 64.0, fy + 64.0, 58.0, 54.0, [255, 240, 230]);
            centered(c, x, y + 38, "SOLDES", 2, [255, 255, 255]);
            c.ring(fx + 48.0, fy + 72.0, 7.0, 4.0, [255, 255, 255]);
            c.ring(fx + 80.0, fy + 92.0, 7.0, 4.0, [255, 255, 255]);
            c.line(
                (fx + 82.0, fy + 66.0),
                (fx + 46.0, fy + 98.0),
                2.0,
                [255, 255, 255],
            );
        }
        HEALTH => {
            fill(c, [232, 244, 238]);
            c.rect(x, y + 96, n, 32, [30, 140, 86]);
            c.rect(x + 54, y + 16, 20, 64, [30, 140, 86]);
            c.rect(x + 32, y + 38, 64, 20, [30, 140, 86]);
            centered(c, x, y + 105, "SANTE", 2, [255, 255, 255]);
        }
        LANDSCAPE => {
            sky(c, [120.0, 160.0, 205.0], [244.0, 214.0, 170.0], 78);
            c.ring(fx + 92.0, fy + 44.0, 9.0, 0.0, [255, 244, 214]);
            for k in 0..n {
                let hill =
                    (((k as f32) * 0.05).sin() * 9.0 + ((k as f32) * 0.13).sin() * 4.0) as i32;
                c.rect(x + k, y + 62 + hill, 1, n - 62 - hill, [96, 124, 104]);
                let near = (((k as f32) * 0.04 + 2.0).sin() * 8.0) as i32;
                c.rect(x + k, y + 86 + near, 1, n - 86 - near, [74, 98, 58]);
            }
        }
        ABSTRACT => {
            fill(c, [236, 228, 210]);
            c.ring(fx + 44.0, fy + 50.0, 30.0, 0.0, [206, 92, 58]);
            c.ring(fx + 84.0, fy + 76.0, 34.0, 26.0, [36, 60, 92]);
            c.rect(x + 20, y + 88, 70, 8, [214, 168, 62]);
            c.line(
                (fx + 18.0, fy + 112.0),
                (fx + 108.0, fy + 16.0),
                1.6,
                [30, 30, 34],
            );
        }
        PORTRAIT => {
            fill(c, [58, 44, 38]);
            c.ring(fx + 64.0, fy + 124.0, 42.0, 0.0, [70, 82, 104]);
            c.rect(x + 56, y + 70, 16, 18, [196, 150, 120]);
            c.ring(fx + 64.0, fy + 54.0, 21.0, 0.0, [212, 168, 136]);
            c.ring(fx + 64.0, fy + 42.0, 19.0, 0.0, [64, 40, 26]);
            c.rect(x + 46, y + 48, 36, 12, [212, 168, 136]);
            c.rect(x + 54, y + 53, 4, 3, [40, 30, 26]);
            c.rect(x + 70, y + 53, 4, 3, [40, 30, 26]);
        }
        OPEN => {
            fill(c, [18, 60, 48]);
            c.rect(x + 6, y + 6, n - 12, 3, [230, 205, 130]);
            c.rect(x + 6, y + n - 9, n - 12, 3, [230, 205, 130]);
            centered(c, x, y + 40, "OUVERT", 3, [250, 240, 215]);
            lines(c, x + 34, y + 78, 4, 9, 60, [210, 200, 170]);
        }
        CAR => {
            sky(c, [30.0, 44.0, 74.0], [214.0, 110.0, 70.0], 84);
            c.rect(x, y + 84, n, n - 84, [34, 34, 40]);
            c.rect(x + 18, y + 70, 92, 18, [190, 34, 40]);
            for k in 0..18 {
                c.rect(x + 38 + k / 2, y + 70 - k, 50 - k, 1, [150, 26, 34]);
            }
            for w in [36.0, 92.0] {
                c.ring(fx + w, fy + 88.0, 10.0, 0.0, [16, 16, 18]);
                c.ring(fx + w, fy + 88.0, 5.0, 0.0, [170, 174, 180]);
            }
        }
        TARGET => {
            fill(c, [240, 236, 222]);
            for (k, r) in [56.0_f32, 44.0, 32.0, 20.0, 9.0].into_iter().enumerate() {
                let col = if k % 2 == 0 {
                    [30, 30, 34]
                } else {
                    [240, 236, 222]
                };
                c.ring(fx + 64.0, fy + 64.0, r, 0.0, col);
            }
            c.ring(fx + 64.0, fy + 64.0, 4.0, 0.0, [200, 40, 40]);
        }
        FILM => {
            sky(c, [20.0, 14.0, 40.0], [150.0, 40.0, 70.0], n);
            c.ring(fx + 64.0, fy + 48.0, 24.0, 0.0, [250, 214, 120]);
            for k in 0..9 {
                let h = 18 + (k * 53 % 31);
                c.rect(x + k * 15, y + 92 - h, 13, h + 36, [18, 12, 26]);
            }
            centered(c, x, y + 104, "MINUIT", 2, [250, 230, 190]);
        }
        TRAVEL => {
            sky(c, [80.0, 178.0, 214.0], [214.0, 240.0, 240.0], 74);
            c.rect(x, y + 74, n, 26, [38, 132, 160]);
            c.rect(x, y + 100, n, 28, [236, 214, 160]);
            c.line(
                (fx + 92.0, fy + 104.0),
                (fx + 84.0, fy + 46.0),
                2.4,
                [110, 76, 46],
            );
            for a in 0..7 {
                let t = a as f32 * 0.9 - 2.8;
                c.line(
                    (fx + 84.0, fy + 46.0),
                    (fx + 84.0 + 24.0 * t.cos(), fy + 48.0 + 16.0 * t.sin()),
                    2.2,
                    [50, 120, 60],
                );
            }
            centered(c, x, y + 12, "EVASION", 2, [255, 255, 255]);
        }
        NEWS => {
            sky(c, [20.0, 50.0, 110.0], [60.0, 120.0, 190.0], n);
            c.ring(fx + 40.0, fy + 48.0, 15.0, 0.0, [226, 184, 150]);
            c.rect(x + 20, y + 66, 42, 34, [40, 44, 60]);
            c.rect(x + 72, y + 22, 46, 40, [210, 220, 230]);
            c.rect(x, y + 98, n, 18, [190, 30, 36]);
            c.text(x + 8, y + 100, "INFO", 2, [255, 255, 255]);
            lines(c, x + 64, y + 104, 1, 1, 54, [250, 240, 240]);
        }
        DESKTOP => {
            fill(c, [22, 30, 46]);
            c.rect(x + 10, y + 12, 72, 58, [236, 240, 246]);
            c.rect(x + 10, y + 12, 72, 9, [70, 130, 210]);
            lines(c, x + 16, y + 28, 5, 8, 56, [120, 130, 146]);
            c.rect(x + 58, y + 50, 60, 52, [40, 52, 78]);
            for k in 0..5 {
                let h = 8 + (k * 29 % 26);
                c.rect(x + 64 + k * 10, y + 96 - h, 7, h, [90, 214, 180]);
            }
            c.rect(x, y + n - 12, n, 12, [12, 16, 26]);
        }
        WORLD => {
            fill(c, [200, 218, 226]);
            for (cx, cy, r) in [
                (30.0, 44.0, 16.0),
                (38.0, 82.0, 13.0),
                (66.0, 40.0, 11.0),
                (68.0, 72.0, 15.0),
                (94.0, 44.0, 20.0),
                (106.0, 88.0, 10.0),
            ] {
                c.ring(fx + cx, fy + cy, r, 0.0, [196, 178, 128]);
            }
            for k in 1..6 {
                c.rect(x + k * 21, y, 1, n, [150, 176, 190]);
                c.rect(x, y + k * 21, n, 1, [150, 176, 190]);
            }
        }
        _ => {
            fill(c, [70, 48, 32]);
            c.ring(fx + 64.0, fy + 64.0, 56.0, 0.0, [30, 30, 32]);
            c.ring(fx + 64.0, fy + 64.0, 51.0, 0.0, [248, 246, 238]);
            for k in 0..12 {
                let a = std::f32::consts::TAU * k as f32 / 12.0;
                let p = |r: f32| (fx + 64.0 + r * a.cos(), fy + 64.0 + r * a.sin());
                c.line(p(42.0), p(48.0), 1.4, [30, 30, 32]);
            }
            c.line(
                (fx + 64.0, fy + 64.0),
                (fx + 64.0, fy + 26.0),
                1.6,
                [30, 30, 32],
            );
            c.line(
                (fx + 64.0, fy + 64.0),
                (fx + 88.0, fy + 78.0),
                2.2,
                [30, 30, 32],
            );
        }
    }
}

/// Les sols, dessinés dans un carré répété tous les `FLOOR_METRES`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Floor {
    /// Parquet à lames décalées.
    Parquet,
    /// Point de Hongrie, bois clair.
    Chevron,
    /// Grands carreaux clairs.
    Tiles,
    /// Damier noir et blanc.
    Checker,
    /// Marbre en dalles.
    Marble,
    /// Béton lissé.
    Concrete,
    /// Moquette.
    Carpet,
}

pub const FLOOR_METRES: f32 = 3.0;
pub const FLOOR_SIZE: usize = 512;

fn noise(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263) ^ seed;
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 65_535.0
}

/// Bruit doux de maille `cell` pixels, qui se répète tous les `FLOOR_SIZE`.
fn soft(x: i32, y: i32, cell: i32, seed: u32) -> f32 {
    let n = FLOOR_SIZE as i32 / cell;
    let (gx, gy) = (x.div_euclid(cell), y.div_euclid(cell));
    let (tx, ty) = (
        x.rem_euclid(cell) as f32 / cell as f32,
        y.rem_euclid(cell) as f32 / cell as f32,
    );
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let at = |i: i32, j: i32| noise((gx + i).rem_euclid(n), (gy + j).rem_euclid(n), seed);
    let a = at(0, 0) + (at(1, 0) - at(0, 0)) * s(tx);
    let b = at(0, 1) + (at(1, 1) - at(0, 1)) * s(tx);
    a + (b - a) * s(ty)
}

/// Couleur sRGB (0 à 255) d'un sol au pixel `(x, y)`.
fn floor_pixel(kind: Floor, x: i32, y: i32) -> [f32; 3] {
    let size = FLOOR_SIZE as i32;
    let wood = |along: i32, across: i32, board: i32, base: [f32; 3], len: i32| {
        // Teinte propre à la lame, veines dans le sens de la longueur, joint sombre au bord.
        let tone = 0.84 + 0.28 * noise(board, along.div_euclid(len), 7);
        let vein = 0.93 + 0.12 * soft(along / 8, across * 4 + board * 31, 16, 11);
        base.map(|c| c * tone * vein)
    };
    match kind {
        Floor::Parquet => {
            let (w, len) = (32, 256);
            let board = y.div_euclid(w);
            let along = x + board * 101 % len;
            let along = along.rem_euclid(size);
            let mut c = wood(along, y, board, [168.0, 118.0, 74.0], len);
            if y.rem_euclid(w) < 1 || along.rem_euclid(len) < 1 {
                c = c.map(|v| v * 0.55);
            }
            c
        }
        Floor::Chevron => {
            let (col, half) = (x.div_euclid(128), 128);
            let up = col % 2 == 0;
            let inside = x.rem_euclid(half);
            let slant = if up { y + inside } else { y - inside };
            let board = slant.div_euclid(32);
            let mut c = wood(
                inside * 2,
                slant,
                board.rem_euclid(16) + col * 17,
                [196.0, 156.0, 108.0],
                512,
            );
            if slant.rem_euclid(32) < 1 || inside < 1 {
                c = c.map(|v| v * 0.62);
            }
            c
        }
        Floor::Tiles => {
            let t = 128;
            let tone = 0.95 + 0.07 * noise(x.div_euclid(t), y.div_euclid(t), 3);
            let grain = 0.97 + 0.05 * soft(x, y, 16, 5);
            let mut c = [214.0, 210.0, 200.0].map(|v: f32| v * tone * grain);
            if x.rem_euclid(t) < 3 || y.rem_euclid(t) < 3 {
                c = [160.0, 156.0, 148.0];
            }
            c
        }
        Floor::Checker => {
            let t = 64;
            let dark = (x.div_euclid(t) + y.div_euclid(t)) % 2 == 0;
            let grain = 0.95 + 0.08 * soft(x, y, 16, 9);
            let base = if dark {
                [44.0, 44.0, 48.0]
            } else {
                [226.0, 222.0, 212.0]
            };
            let mut c = base.map(|v: f32| v * grain);
            if x.rem_euclid(t) < 1 || y.rem_euclid(t) < 1 {
                c = [120.0, 118.0, 114.0];
            }
            c
        }
        Floor::Marble => {
            let t = 256;
            let warp = 60.0 * soft(x, y, 128, 21) + 24.0 * soft(x, y, 32, 22);
            let v =
                ((x as f32 * 0.7 + y as f32 + warp * 3.0) * std::f32::consts::TAU / 256.0).sin();
            let vein = v.abs().powf(0.35);
            let tone = 0.95 + 0.07 * noise(x.div_euclid(t), y.div_euclid(t), 4);
            let mut c = [226.0, 221.0, 212.0].map(|b: f32| b * tone * (0.92 + 0.08 * vein));
            if x.rem_euclid(t) < 2 || y.rem_euclid(t) < 2 {
                c = [150.0, 146.0, 138.0];
            }
            c
        }
        Floor::Concrete => {
            let blot = 0.86 + 0.20 * soft(x, y, 128, 31) + 0.06 * soft(x, y, 16, 32);
            let mut c = [138.0, 138.0, 140.0].map(|v: f32| v * blot);
            if x < 2 || y < 2 {
                c = [82.0, 82.0, 84.0];
            }
            c
        }
        Floor::Carpet => {
            let loop_ = 0.86 + 0.18 * noise(x / 2, y / 2, 41);
            [96.0, 34.0, 46.0].map(|v: f32| v * loop_)
        }
    }
}

/// Pixels RGBA et mipmaps d'un sol.
pub fn floor(kind: Floor) -> (Vec<u8>, u32) {
    let mut px = Vec::with_capacity(FLOOR_SIZE * FLOOR_SIZE * 4);
    for y in 0..FLOOR_SIZE as i32 {
        for x in 0..FLOOR_SIZE as i32 {
            let c = floor_pixel(kind, x, y).map(|v| v.clamp(0.0, 255.0) as u8);
            px.extend([c[0], c[1], c[2], 255]);
        }
    }
    crate::map::mip_chain(px, FLOOR_SIZE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_picture_is_drawn_and_its_uv_stay_inside_its_cell() {
        let (data, _) = atlas();
        let s = ATLAS_SIZE as usize;
        for cell in 0..16 {
            let (x0, y0) = (cell % PER_ROW * CELL, cell / PER_ROW * CELL);
            let mut colours = std::collections::HashSet::new();
            for y in y0..y0 + CELL {
                for x in x0..x0 + CELL {
                    let i = (y * s + x) * 4;
                    colours.insert([data[i], data[i + 1], data[i + 2]]);
                }
            }
            assert!(colours.len() >= 3, "image {cell} vide");
            let [u0, v0, u1, v1] = cell_uv(cell);
            assert!(u0 < u1 && v0 < v1 && u1 <= 1.0 && v1 <= 1.0);
        }
    }

    /// Les sols se répètent : pas de cassure nette entre le bord droit et le bord gauche.
    #[test]
    fn floors_repeat_and_are_neither_black_nor_white() {
        for kind in [
            Floor::Parquet,
            Floor::Chevron,
            Floor::Tiles,
            Floor::Checker,
            Floor::Marble,
            Floor::Concrete,
            Floor::Carpet,
        ] {
            let mean = |f: &dyn Fn(i32) -> [f32; 3]| {
                (0..FLOOR_SIZE as i32).map(|k| f(k)[0]).sum::<f32>() / FLOOR_SIZE as f32
            };
            let whole = mean(&|k| floor_pixel(kind, k * 7 % 512, k));
            assert!((30.0..235.0).contains(&whole), "{kind:?} : {whole}");
            let left = mean(&|k| floor_pixel(kind, 5, k));
            let right = mean(&|k| floor_pixel(kind, 510, k));
            assert!((left - right).abs() < 45.0, "{kind:?} : {left} / {right}");
        }
    }
}
