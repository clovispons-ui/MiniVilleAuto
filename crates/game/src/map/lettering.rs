//! Lettres d'enseigne fines (qualité Cinéma, hors plan) : des capitales à empattements dans
//! l'esprit des Didot, avec des pleins verticaux épais et des déliés horizontaux fins, tracées
//! dans le code sans fichier de police. Elles remplacent la police pixel 5 × 7 de `shops.rs` sur
//! l'atlas des enseignes en haute définition.
//!
//! Chaque lettre est une liste de traits (lignes brisées et arcs d'ellipse) dans une boîte où la
//! ligne de base est à y = 0 et le haut des capitales à y = 1. L'épaisseur d'un trait dépend de sa
//! direction, comme avec une plume : vertical = plein, horizontal = délié. Les empattements sont
//! ajoutés aux bouts libres des traits. Fonctions pures, sans Bevy.

/// Épaisseur d'un plein et d'un délié, en hauteur de capitale.
const THICK: f32 = 0.15;
const THIN: f32 = 0.036;
/// Demi-longueur d'un empattement, longueur d'un bec (bout d'un trait horizontal ou d'un arc).
const SERIF: f32 = 0.15;
const BEAK: f32 = 0.17;
/// Un bout de trait plus proche que ça d'un autre trait est une jointure : pas d'empattement.
const JOINT: f32 = 0.07;
/// Blanc de chaque côté de l'encre d'une lettre et largeur d'une espace (hauteur de capitale).
const SIDE: f32 = 0.07;
const SPACE: f32 = 0.42;
/// Part de la hauteur du cadre prise par les capitales, au plus.
const CAP_SHARE: f32 = 0.6;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Weight {
    /// Selon la direction (plume).
    Auto,
    /// Toujours fin, ou toujours épais (pleins et déliés imposés : N, M, Z).
    Thin,
    Thick,
}

#[derive(Clone, Copy, Debug)]
enum Stroke {
    /// Ligne brisée, avec des empattements à ses bouts libres.
    Line(&'static [(f32, f32)], Weight),
    /// Ligne brisée sans empattement (trait d'union, barre du G).
    Bar(&'static [(f32, f32)]),
    /// Arc d'ellipse : centre, rayons, angles de début et de fin (degrés, sens trigonométrique).
    Arc((f32, f32), (f32, f32), f32, f32),
}

use Stroke::{Arc, Bar, Line};
use Weight::{Auto, Thick, Thin};

/// Une lettre : ses traits. Sa largeur se déduit de l'encre (`ink`).
#[derive(Clone, Copy, Debug)]
struct Glyph {
    strokes: &'static [Stroke],
}

const fn g(strokes: &'static [Stroke]) -> Glyph {
    Glyph { strokes }
}

const O_RING: Stroke = Arc((0.39, 0.5), (0.39, 0.5), 0.0, 360.0);
const P_BOWL: [Stroke; 4] = [
    Line(&[(0.0, 0.0), (0.0, 1.0)], Auto),
    Bar(&[(0.0, 1.0), (0.32, 1.0)]),
    Arc((0.32, 0.74), (0.26, 0.26), 90.0, -90.0),
    Bar(&[(0.32, 0.48), (0.0, 0.48)]),
];

/// Dessin d'un caractère (capitales sans accent, chiffres, trait d'union), ou `None`.
fn glyph(c: char) -> Option<Glyph> {
    Some(match c {
        'A' => g(&[
            Line(&[(0.0, 0.0), (0.36, 1.0)], Auto),
            Line(&[(0.36, 1.0), (0.72, 0.0)], Auto),
            Bar(&[(0.15, 0.33), (0.57, 0.33)]),
        ]),
        'B' => g(&[
            Line(&[(0.0, 0.0), (0.0, 1.0)], Auto),
            Bar(&[(0.0, 1.0), (0.34, 1.0)]),
            Arc((0.34, 0.765), (0.22, 0.235), 90.0, -90.0),
            Bar(&[(0.34, 0.53), (0.0, 0.53)]),
            Bar(&[(0.0, 0.53), (0.37, 0.53)]),
            Arc((0.37, 0.265), (0.25, 0.265), 90.0, -90.0),
            Bar(&[(0.37, 0.0), (0.0, 0.0)]),
        ]),
        'C' => g(&[Arc((0.37, 0.5), (0.35, 0.5), 50.0, 310.0)]),
        'D' => g(&[
            Line(&[(0.0, 0.0), (0.0, 1.0)], Auto),
            Bar(&[(0.0, 1.0), (0.3, 1.0)]),
            Arc((0.3, 0.5), (0.38, 0.5), 90.0, -90.0),
            Bar(&[(0.3, 0.0), (0.0, 0.0)]),
        ]),
        'E' => g(&[
            Line(&[(0.56, 1.0), (0.0, 1.0), (0.0, 0.0), (0.58, 0.0)], Auto),
            Line(&[(0.0, 0.52), (0.44, 0.52)], Auto),
        ]),
        'F' => g(&[
            Line(&[(0.56, 1.0), (0.0, 1.0), (0.0, 0.0)], Auto),
            Line(&[(0.0, 0.52), (0.42, 0.52)], Auto),
        ]),
        'G' => g(&[
            Arc((0.37, 0.5), (0.35, 0.5), 50.0, 330.0),
            Line(&[(0.70, 0.45), (0.70, 0.02)], Thick),
            Bar(&[(0.50, 0.45), (0.80, 0.45)]),
        ]),
        'H' => g(&[
            Line(&[(0.0, 0.0), (0.0, 1.0)], Auto),
            Line(&[(0.72, 0.0), (0.72, 1.0)], Auto),
            Bar(&[(0.0, 0.52), (0.72, 0.52)]),
        ]),
        'I' => g(&[Line(&[(0.0, 0.0), (0.0, 1.0)], Auto)]),
        'J' => g(&[
            Line(&[(0.45, 1.0), (0.45, 0.25)], Auto),
            Arc((0.22, 0.25), (0.23, 0.25), 0.0, -170.0),
        ]),
        'K' => g(&[
            Line(&[(0.0, 0.0), (0.0, 1.0)], Auto),
            Line(&[(0.66, 1.0), (0.04, 0.38)], Auto),
            Line(&[(0.22, 0.56), (0.70, 0.0)], Auto),
        ]),
        'L' => g(&[Line(&[(0.0, 1.0), (0.0, 0.0), (0.56, 0.0)], Auto)]),
        'M' => g(&[
            Line(&[(0.0, 0.0), (0.0, 1.0)], Thin),
            Line(&[(0.0, 1.0), (0.43, 0.0)], Thick),
            Line(&[(0.43, 0.0), (0.86, 1.0)], Thin),
            Line(&[(0.86, 1.0), (0.86, 0.0)], Thick),
        ]),
        'N' => g(&[
            Line(&[(0.0, 0.0), (0.0, 1.0)], Thin),
            Line(&[(0.0, 1.0), (0.72, 0.0)], Thick),
            Line(&[(0.72, 0.0), (0.72, 1.0)], Thin),
        ]),
        'O' => g(&[O_RING]),
        'P' => g(&P_BOWL),
        'Q' => g(&[O_RING, Line(&[(0.42, 0.18), (0.74, -0.12)], Thick)]),
        'R' => g(&[
            P_BOWL[0],
            P_BOWL[1],
            P_BOWL[2],
            P_BOWL[3],
            Line(&[(0.26, 0.48), (0.66, 0.0)], Auto),
        ]),
        'S' => g(&[
            Arc((0.29, 0.75), (0.27, 0.25), 20.0, 270.0),
            Arc((0.29, 0.25), (0.29, 0.25), 90.0, -160.0),
        ]),
        'T' => g(&[
            Line(&[(0.0, 1.0), (0.66, 1.0)], Auto),
            Line(&[(0.33, 1.0), (0.33, 0.0)], Auto),
        ]),
        'U' => g(&[
            Line(&[(0.0, 1.0), (0.0, 0.3)], Auto),
            Arc((0.36, 0.3), (0.36, 0.3), 180.0, 360.0),
            Line(&[(0.72, 0.3), (0.72, 1.0)], Auto),
        ]),
        'V' => g(&[
            Line(&[(0.0, 1.0), (0.35, 0.0)], Auto),
            Line(&[(0.35, 0.0), (0.70, 1.0)], Auto),
        ]),
        'W' => g(&[
            Line(&[(0.0, 1.0), (0.25, 0.0)], Auto),
            Line(&[(0.25, 0.0), (0.5, 1.0)], Auto),
            Line(&[(0.5, 1.0), (0.75, 0.0)], Auto),
            Line(&[(0.75, 0.0), (1.0, 1.0)], Auto),
        ]),
        'X' => g(&[
            Line(&[(0.0, 1.0), (0.68, 0.0)], Auto),
            Line(&[(0.68, 1.0), (0.0, 0.0)], Auto),
        ]),
        'Y' => g(&[
            Line(&[(0.0, 1.0), (0.35, 0.48)], Auto),
            Line(&[(0.70, 1.0), (0.35, 0.48)], Auto),
            Line(&[(0.35, 0.48), (0.35, 0.0)], Auto),
        ]),
        'Z' => g(&[
            Line(&[(0.02, 1.0), (0.62, 1.0)], Auto),
            Line(&[(0.62, 1.0), (0.0, 0.0)], Thick),
            Line(&[(0.0, 0.0), (0.62, 0.0)], Auto),
        ]),
        '0' => g(&[Arc((0.28, 0.5), (0.28, 0.5), 0.0, 360.0)]),
        '1' => g(&[
            Bar(&[(0.22, 0.0), (0.22, 1.0)]),
            Bar(&[(0.22, 1.0), (0.02, 0.82)]),
            Bar(&[(0.02, 0.0), (0.42, 0.0)]),
        ]),
        '2' => g(&[
            Arc((0.28, 0.72), (0.27, 0.28), 160.0, -20.0),
            Line(&[(0.534, 0.624), (0.0, 0.0), (0.58, 0.0)], Auto),
        ]),
        '3' => g(&[
            Arc((0.26, 0.76), (0.25, 0.24), 150.0, -90.0),
            Arc((0.26, 0.27), (0.28, 0.27), 90.0, -150.0),
        ]),
        '4' => g(&[
            Line(&[(0.44, 0.0), (0.44, 1.0)], Thick),
            Bar(&[(0.44, 1.0), (0.0, 0.3), (0.62, 0.3)]),
        ]),
        '5' => g(&[
            Line(&[(0.50, 1.0), (0.06, 1.0), (0.03, 0.56)], Auto),
            Arc((0.26, 0.31), (0.28, 0.31), 125.0, -150.0),
        ]),
        '6' => g(&[
            Arc((0.28, 0.3), (0.28, 0.3), 0.0, 360.0),
            Arc((0.5, 0.32), (0.5, 0.68), 95.0, 180.0),
        ]),
        '7' => g(&[
            Line(&[(0.0, 1.0), (0.54, 1.0)], Auto),
            Line(&[(0.54, 1.0), (0.18, 0.0)], Thick),
        ]),
        '8' => g(&[
            Arc((0.28, 0.76), (0.23, 0.24), 0.0, 360.0),
            Arc((0.28, 0.27), (0.28, 0.27), 0.0, 360.0),
        ]),
        '9' => g(&[
            Arc((0.28, 0.7), (0.28, 0.3), 0.0, 360.0),
            Arc((0.06, 0.68), (0.5, 0.68), -85.0, 0.0),
        ]),
        '-' => g(&[Bar(&[(0.0, 0.42), (0.36, 0.42)])]),
        _ => return None,
    })
}

/// Le caractère a un dessin (l'espace compte, les autres caractères sont sautés).
pub fn supports(c: char) -> bool {
    c == ' ' || glyph(c).is_some()
}

/// Un segment épais, en hauteur de capitale.
#[derive(Clone, Copy, Debug)]
struct Seg {
    a: (f32, f32),
    b: (f32, f32),
    w: f32,
}

/// Épaisseur d'un trait de direction `a` → `b` : la plume.
fn pen(a: (f32, f32), b: (f32, f32), weight: Weight, arc: bool) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx.hypot(dy).max(1e-6);
    let (vertical, slant) = (dy.abs() / len, dx.abs() / len);
    let k = match weight {
        Thin => 0.0,
        Thick => 1.0,
        // Arcs : le plein n'est épais que sur les flancs.
        Auto if arc => vertical * vertical,
        // « \ » est un plein, « / » un délié (sauf presque vertical).
        Auto if dx * dy < 0.0 => vertical,
        Auto => (1.0 - 3.0 * slant).max(0.0),
    };
    THIN + (THICK - THIN) * k
}

fn arc_points(c: (f32, f32), r: (f32, f32), a0: f32, a1: f32) -> Vec<(f32, f32)> {
    let n = ((a1 - a0).abs() / 360.0 * 64.0).ceil().max(8.0) as usize;
    (0..=n)
        .map(|i| {
            let t = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
            (c.0 + r.0 * t.cos(), c.1 + r.1 * t.sin())
        })
        .collect()
}

fn dist_to_seg(p: (f32, f32), s: &Seg) -> f32 {
    let (ax, ay, bx, by) = (s.a.0, s.a.1, s.b.0, s.b.1);
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = (dx * dx + dy * dy).max(1e-12);
    let t = (((p.0 - ax) * dx + (p.1 - ay) * dy) / len2).clamp(0.0, 1.0);
    (p.0 - ax - t * dx).hypot(p.1 - ay - t * dy)
}

/// Segments d'une lettre, empattements compris, en hauteur de capitale.
fn outline(glyph: &Glyph) -> Vec<Seg> {
    // Traits seuls, puis bouts libres : (bout, voisin dans le trait, sorte, indice du trait).
    let mut per_stroke: Vec<Vec<Seg>> = Vec::new();
    let mut ends = Vec::new();
    for (i, stroke) in glyph.strokes.iter().enumerate() {
        let (points, weight, arc, serifs) = match *stroke {
            Line(p, w) => (p.to_vec(), w, false, true),
            Bar(p) => (p.to_vec(), Auto, false, false),
            Arc(c, r, a0, a1) => (
                arc_points(c, r, a0, a1),
                Auto,
                true,
                (a1 - a0).abs() < 359.0,
            ),
        };
        let segs = points
            .windows(2)
            .map(|w| Seg {
                a: w[0],
                b: w[1],
                w: pen(w[0], w[1], weight, arc),
            })
            .collect();
        per_stroke.push(segs);
        if serifs && points.len() >= 2 {
            let n = points.len();
            ends.push((points[0], points[1], arc, i));
            ends.push((points[n - 1], points[n - 2], arc, i));
        }
    }
    let mut out: Vec<Seg> = per_stroke.iter().flatten().copied().collect();
    for (p, q, arc, own) in ends {
        let joint = per_stroke
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != own)
            .flat_map(|(_, s)| s)
            .any(|s| dist_to_seg(p, s) < JOINT);
        if joint {
            continue;
        }
        let (dx, dy) = (p.0 - q.0, p.1 - q.1);
        if arc {
            // Bec d'un arc (C, G, S, J, chiffres) : vers le bord le plus proche.
            let to = if p.1 > 0.5 { 1.0 } else { 0.0 };
            if (to - p.1).abs() > 0.03 {
                out.push(Seg {
                    a: p,
                    b: (p.0, to),
                    w: THICK * 0.42,
                });
            }
        } else if dy.abs() >= dx.abs() {
            // Fût ou diagonale qui touche la ligne de base ou le haut : empattement horizontal.
            if p.1 <= 0.05 || p.1 >= 0.95 {
                out.push(Seg {
                    a: (p.0 - SERIF, p.1),
                    b: (p.0 + SERIF, p.1),
                    w: THIN * 1.2,
                });
            }
        } else if p.1 > 0.8 || p.1 < 0.2 {
            // Bout d'un bras horizontal en haut ou en bas : bec vertical vers l'intérieur.
            let dir = if p.1 > 0.5 { -BEAK } else { BEAK };
            out.push(Seg {
                a: p,
                b: (p.0, p.1 + dir),
                w: THIN * 1.1,
            });
        } else {
            // Bras du milieu (E, F) : petit bec des deux côtés.
            out.push(Seg {
                a: (p.0, p.1 - BEAK * 0.35),
                b: (p.0, p.1 + BEAK * 0.35),
                w: THIN * 1.1,
            });
        }
    }
    out
}

/// Bords gauche et droit de l'encre d'une lettre (empattements et épaisseurs compris).
fn ink(segs: &[Seg]) -> (f32, f32) {
    segs.iter().fold((f32::MAX, f32::MIN), |(lo, hi), s| {
        let r = s.w / 2.0;
        (lo.min(s.a.0.min(s.b.0) - r), hi.max(s.a.0.max(s.b.0) + r))
    })
}

/// Avance d'un caractère (hauteur de capitale) : son encre et un blanc de chaque côté.
fn advance(c: char) -> f32 {
    glyph(c).map_or(SPACE, |g| {
        let (lo, hi) = ink(&outline(&g));
        hi - lo + 2.0 * SIDE
    })
}

/// Largeur d'un texte (hauteur de capitale), sans les blancs extérieurs.
fn text_width(text: &str) -> f32 {
    let chars = text.chars().filter(|c| supports(*c));
    (chars.map(advance).sum::<f32>() - 2.0 * SIDE).max(0.0)
}

/// Écrit `text` centré dans le cadre `(x, y, largeur, hauteur)` (pixels, y vers le bas) d'une
/// image RGBA de `stride` pixels de large, en couleur `fg`, lissé. Les capitales prennent au plus
/// 60 % de la hauteur, moins si le texte est long. Rien n'est dessiné hors du cadre.
pub fn draw(px: &mut [u8], stride: usize, frame: [i32; 4], text: &str, fg: [u8; 3]) {
    let [fx, fy, fw, fh] = frame;
    let width = text_width(text);
    if width <= 0.0 || fw <= 0 || fh <= 0 {
        return;
    }
    let cap = (fh as f32 * CAP_SHARE).min(fw as f32 * 0.96 / width);
    let base = fy as f32 + (fh as f32 + cap) / 2.0;
    let mut pen_x = fx as f32 + (fw as f32 - width * cap) / 2.0 - SIDE * cap;
    // Les bouts ronds des traits s'arrêtent à la ligne de base et au haut des capitales (pieds
    // plats) ; seuls les traits qui en sortent exprès (queue du Q) passent.
    let flat = (base - (1.0 + THIN / 2.0) * cap, base + THIN / 2.0 * cap);
    // Couverture de chaque pixel du cadre (le maximum des traits), puis mélange.
    let mut cover = vec![0.0f32; (fw * fh) as usize];
    for c in text.chars().filter(|c| supports(*c)) {
        if let Some(glyph) = glyph(c) {
            let segs = outline(&glyph);
            let left = pen_x + (SIDE - ink(&segs).0) * cap;
            let to_px = |(x, y): (f32, f32)| (left + x * cap, base - y * cap);
            for s in segs {
                let (a, b) = (to_px(s.a), to_px(s.b));
                let r = (s.w * cap / 2.0).max(0.6);
                let inside = |y: f32| (-0.01..=1.01).contains(&y);
                let rows = if inside(s.a.1) && inside(s.b.1) {
                    flat
                } else {
                    (f32::MIN, f32::MAX)
                };
                stamp(&mut cover, frame, a, b, r, rows);
            }
        }
        pen_x += advance(c) * cap;
    }
    for yy in 0..fh {
        for xx in 0..fw {
            let a = cover[(yy * fw + xx) as usize];
            if a <= 0.0 {
                continue;
            }
            let i = (((fy + yy) as usize) * stride + (fx + xx) as usize) * 4;
            for (ch, f) in fg.iter().enumerate() {
                let v = px[i + ch] as f32 * (1.0 - a) + *f as f32 * a;
                px[i + ch] = v.round() as u8;
            }
        }
    }
}

/// Segment épais à bouts ronds, de rayon `r`, posé dans la couverture du cadre.
/// `rows` : seules les lignes de pixels entre ces deux hauteurs sont touchées.
fn stamp(
    cover: &mut [f32],
    frame: [i32; 4],
    a: (f32, f32),
    b: (f32, f32),
    r: f32,
    rows: (f32, f32),
) {
    let [fx, fy, fw, fh] = frame;
    let seg = Seg { a, b, w: 0.0 };
    let x0 = ((a.0.min(b.0) - r - 1.0).floor() as i32).max(fx);
    let x1 = ((a.0.max(b.0) + r + 1.0).ceil() as i32).min(fx + fw - 1);
    let y0 = ((a.1.min(b.1) - r - 1.0).floor() as i32).max(fy);
    let y1 = ((a.1.max(b.1) + r + 1.0).ceil() as i32).min(fy + fh - 1);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = dist_to_seg((x as f32 + 0.5, y as f32 + 0.5), &seg);
            let row = y as f32 + 0.5;
            let edge = (row - rows.0 + 0.5).min(rows.1 - row + 0.5).clamp(0.0, 1.0);
            let c = (r - d + 0.5).clamp(0.0, 1.0) * edge;
            let i = ((y - fy) * fw + (x - fx)) as usize;
            if c > cover[i] {
                cover[i] = c;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 400;
    const H: usize = 120;

    fn canvas() -> Vec<u8> {
        vec![0; W * H * 4]
    }

    fn red(px: &[u8], x: usize, y: usize) -> u8 {
        px[(y * W + x) * 4]
    }

    #[test]
    fn every_sign_label_can_be_written() {
        for s in super::super::shops::SIGNS.iter() {
            for c in s.label.chars() {
                assert!(supports(c), "« {c} » de {}", s.label);
            }
        }
        for c in ('A'..='Z').chain('0'..='9') {
            assert!(glyph(c).is_some(), "{c}");
        }
    }

    #[test]
    fn h_has_two_stems_a_bar_and_an_open_counter() {
        let mut px = canvas();
        draw(&mut px, W, [0, 0, W as i32, H as i32], "H", [255, 255, 255]);
        // Capitale de 72 px, centrée : de y = 24 à 96, lettre de 0,96 × 72 px de large au milieu.
        let cap = H as f32 * CAP_SHARE;
        let segs = outline(&glyph('H').expect("H"));
        let left = (W as f32 - text_width("H") * cap) / 2.0 - ink(&segs).0 * cap;
        let right = left + 0.72 * cap;
        let mid_y = (H as f32 / 2.0) as usize;
        assert_eq!(red(&px, left as usize, mid_y), 255, "fût gauche");
        assert_eq!(red(&px, right as usize, mid_y), 255, "fût droit");
        let bar_y = ((H as f32 + cap) / 2.0 - 0.52 * cap) as usize;
        assert_eq!(
            red(&px, ((left + right) / 2.0) as usize, bar_y),
            255,
            "barre"
        );
        let counter_y = ((H as f32 + cap) / 2.0 - 0.8 * cap) as usize;
        assert_eq!(
            red(&px, ((left + right) / 2.0) as usize, counter_y),
            0,
            "œil"
        );
        // Plein épais, délié fin : le fût fait plusieurs fois la barre.
        let stem = (0..W).filter(|&x| red(&px, x, mid_y) > 128).count();
        assert!(stem >= 2 * (THICK * cap * 0.8) as usize, "{stem}");
    }

    #[test]
    fn o_is_hollow_and_thicker_on_its_sides() {
        let mut px = canvas();
        draw(&mut px, W, [0, 0, W as i32, H as i32], "O", [255, 255, 255]);
        let (cx, cy) = (W / 2, H / 2);
        assert_eq!(red(&px, cx, cy), 0, "œil du O");
        let side = (0..cx).filter(|&x| red(&px, x, cy) > 128).count();
        let top = (0..cy).filter(|&y| red(&px, cx, y) > 128).count();
        assert!(side > 2 * top, "flanc {side} px, haut {top} px");
    }

    #[test]
    fn long_text_shrinks_and_stays_inside_the_frame() {
        let mut px = canvas();
        let frame = [50, 20, 200, 60];
        draw(&mut px, W, frame, "ELECTRONIQUE", [200, 0, 0]);
        let mut inked = 0;
        for y in 0..H {
            for x in 0..W {
                let inside = (50..250).contains(&x) && (20..80).contains(&y);
                if red(&px, x, y) > 0 {
                    assert!(inside, "pixel hors du cadre en {x}, {y}");
                    inked += 1;
                }
            }
        }
        assert!(inked > 500, "{inked}");
    }

    #[test]
    fn serifs_only_on_free_ends() {
        // I : deux empattements ; A : pieds seulement (le sommet est une jointure).
        let extra = |c| {
            let g = glyph(c).expect("lettre");
            let plain: usize = g
                .strokes
                .iter()
                .map(|s| match s {
                    Line(p, _) | Bar(p) => p.len() - 1,
                    Arc(c, r, a0, a1) => arc_points(*c, *r, *a0, *a1).len() - 1,
                })
                .sum();
            outline(&g).len() - plain
        };
        assert_eq!(extra('I'), 2);
        assert_eq!(extra('A'), 2);
        assert_eq!(extra('O'), 0);
        assert_eq!(extra('H'), 4);
    }
}
