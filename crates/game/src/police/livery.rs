//! Livrée générique : bandeau « POLICE » dessiné en pixels (police bitmap 5 × 7), sans logo réel.

/// Lettres de « POLICE », 7 lignes de 5 pixels (`#` = allumé).
const GLYPHS: [[&str; 7]; 6] = [
    [
        "####.", "#...#", "#...#", "####.", "#....", "#....", "#....",
    ],
    [
        ".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###.",
    ],
    [
        "#....", "#....", "#....", "#....", "#....", "#....", "#####",
    ],
    [
        "#####", "..#..", "..#..", "..#..", "..#..", "..#..", "#####",
    ],
    [
        ".###.", "#...#", "#....", "#....", "#....", "#...#", ".###.",
    ],
    [
        "#####", "#....", "#....", "####.", "#....", "#....", "#####",
    ],
];
/// Marge autour du texte (pixels).
const MARGIN: usize = 1;
pub const WIDTH: u32 = (GLYPHS.len() * 6 - 1 + 2 * MARGIN) as u32;
pub const HEIGHT: u32 = (7 + 2 * MARGIN) as u32;
const INK: [u8; 4] = [20, 35, 110, 255];
const PAPER: [u8; 4] = [235, 238, 245, 255];

/// Pixels RGBA (ligne du haut en premier) : lettres bleu nuit sur fond blanc.
pub fn label_pixels() -> Vec<u8> {
    let (w, h) = (WIDTH as usize, HEIGHT as usize);
    let mut px = PAPER.repeat(w * h);
    for (i, glyph) in GLYPHS.iter().enumerate() {
        for (row, line) in glyph.iter().enumerate() {
            for (col, c) in line.bytes().enumerate() {
                if c == b'#' {
                    let (x, y) = (MARGIN + i * 6 + col, MARGIN + row);
                    px[(y * w + x) * 4..][..4].copy_from_slice(&INK);
                }
            }
        }
    }
    px
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_has_ink_inside_margin_only() {
        let px = label_pixels();
        let (w, h) = (WIDTH as usize, HEIGHT as usize);
        assert_eq!(px.len(), w * h * 4);
        let ink = |x: usize, y: usize| px[(y * w + x) * 4..][..4] == INK;
        assert!((0..w).all(|x| !ink(x, 0) && !ink(x, h - 1)));
        assert!((0..h).all(|y| !ink(0, y) && !ink(w - 1, y)));
        // Haut du P et barre du L.
        assert!(ink(1, 1) && ink(13, 7) && ink(17, 7));
        assert!(GLYPHS.iter().flatten().all(|l| l.len() == 5));
    }
}
