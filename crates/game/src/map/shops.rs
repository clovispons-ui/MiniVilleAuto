//! Vitrines et enseignes des commerces (P29), géométrie et texture générées sans Bevy.
//!
//! Chaque commerce OSM (P26 : catégorie seule, jamais le nom) cherche le mur de bâtiment le
//! plus proche et y reçoit une vitrine (rez-de-chaussée) et une enseigne : pictogramme par
//! catégorie plus un texte générique (« PHARMACIE »), dessinés dans un atlas rastérisé sur
//! CPU avec une police pixel 5 × 7 écrite dans le code. Les banques ont des noms inventés
//! et leur bâtiment est teinté en pierre claire (façade distincte).
//!
//! Repère : Y vers le haut, X vers l'est, Z vers le sud. Les points 2D sont `[x, z]`.

use std::collections::HashMap;
use std::sync::LazyLock;

use mapgen::types::MapFile;

use super::bounds::segment_crossing;
use super::facade::mip_chain;
use super::geometry::MeshData;
use super::props::point_in_ring;
use super::roads::{dist, project, road_chunk_of};

/// Côté de l'atlas (pixels) et taille d'une enseigne : 2 colonnes × 14 rangées en haut.
pub const ATLAS_SIZE: u32 = 512;
const SIGN_PX: (usize, usize) = (256, 32);
/// Les vitrines occupent la bande du bas : y de `GLASS_Y` à 512, une cellule de 256 px par type.
const GLASS_Y: usize = 448;

/// Taille de l'enseigne et de la vitrine sur le mur (m), hauteur du bas de chacune.
const SIGN_M: (f32, f32) = (4.0, 0.46);
pub(super) const SIGN_Y: f32 = 2.56;
const GLASS_H: f32 = 2.05;
const GLASS_BOTTOM: f32 = 0.38;
/// Haut de la devanture (m) : juste au-dessus de l'enseigne, sous les fenêtres du premier.
pub(super) const FRONT_TOP: f32 = 3.10;
/// Décalage devant le mur (m) : l'enseigne est sur le bandeau de la devanture (`shopfront`).
const SIGN_OFF: f32 = 0.085;
const GLASS_OFF: f32 = 0.02;
/// Devanture complète (vitrine, porte, pilastres) : largeur visée, largeur sous laquelle il n'y a
/// plus de vitrine, et largeur minimale (porte et enseigne seules).
const FRONT_W: f32 = 6.2;
const FRONT_WITH_GLASS: f32 = 3.9;
const FRONT_MIN: f32 = 2.4;
/// Distance minimale entre les centres de deux devantures d'un même mur (m).
const FRONT_SPACING: f32 = 3.9;
/// Largeur de la porte et de son encadrement (m), et des bandes de bois autour d'elle.
pub(super) const DOOR_W: f32 = 1.16;
const FRONT_EDGE: f32 = 0.24;
/// Hauteur minimale d'un bâtiment pour porter une enseigne (m).
const MIN_WALL_H: f32 = 3.4;
/// Distance maximale entre le point OSM et le mur choisi (m), et rayon de recherche des bâtiments.
const MAX_WALL_DIST: f32 = 7.0;
const SEARCH_R: f32 = 60.0;
/// Distance à laquelle un commerce doit voir une chaussée (m) : au-delà, c'est une cour.
const STREET_R: f32 = 45.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Icon {
    Cross,
    Plate,
    Cup,
    Glass,
    Bread,
    Columns,
    Bag,
    Eyes,
    Flower,
    Scissors,
    Gem,
    Page,
    Screen,
}

#[derive(Clone, Copy)]
pub struct SignType {
    pub label: &'static str,
    pub bg: [u8; 3],
    pub fg: [u8; 3],
    pub icon: Icon,
}

pub const fn sign(label: &'static str, bg: [u8; 3], fg: [u8; 3], icon: Icon) -> SignType {
    SignType {
        label,
        bg,
        fg,
        icon,
    }
}

const CREAM: [u8; 3] = [245, 235, 210];
const GOLD: [u8; 3] = [230, 190, 80];
const WHITE: [u8; 3] = [248, 248, 248];

/// Types d'enseignes. Les trois enseignes de banque (à partir de `BANK_FIRST`) sont des noms
/// inventés à saveur locale : leur libellé ici n'est qu'une place réservée, remplacée par celui du
/// profil de ville (`signs.banks`) dans `SIGNS`.
const BASE_SIGNS: [SignType; 22] = [
    sign("PHARMACIE", [20, 130, 70], WHITE, Icon::Cross),
    sign("BOULANGERIE", [140, 85, 40], CREAM, Icon::Bread),
    sign("BANQUE", [20, 40, 95], GOLD, Icon::Columns),
    sign("BANQUE", [25, 80, 80], GOLD, Icon::Columns),
    sign("BANQUE", [95, 25, 35], GOLD, Icon::Columns),
    sign("RESTAURANT", [120, 30, 30], CREAM, Icon::Plate),
    sign("CAFE", [85, 55, 35], CREAM, Icon::Cup),
    sign("BAR", [60, 30, 90], [250, 220, 90], Icon::Glass),
    sign("BOUCHERIE", [150, 30, 35], WHITE, Icon::Plate),
    sign("COIFFURE", [30, 30, 35], [250, 150, 190], Icon::Scissors),
    sign("BEAUTE", [200, 90, 140], WHITE, Icon::Flower),
    sign("BOUTIQUE", [25, 40, 80], WHITE, Icon::Bag),
    sign("CHAUSSURES", [100, 60, 35], WHITE, Icon::Bag),
    sign("EPICERIE", [60, 110, 30], [250, 230, 90], Icon::Bag),
    sign("OPTICIEN", [30, 90, 160], WHITE, Icon::Eyes),
    sign("BIJOUTERIE", [25, 25, 30], GOLD, Icon::Gem),
    sign("FLEURISTE", [40, 100, 50], [250, 170, 200], Icon::Flower),
    sign("PRESSE", [70, 70, 75], WHITE, Icon::Page),
    sign("ELECTRONIQUE", [20, 30, 45], [90, 210, 230], Icon::Screen),
    sign("LIBRAIRIE", [90, 60, 40], CREAM, Icon::Page),
    sign("CINEMA", [105, 15, 40], GOLD, Icon::Screen),
    sign("COMMERCE", [85, 85, 90], WHITE, Icon::Bag),
];
/// Indices des enseignes qui reçoivent un néon animé (P62) : croix de pharmacie, bar, cinéma.
pub const PHARMACY: usize = 0;
pub const RESTAURANT: usize = 5;
pub const CAFE: usize = 6;
pub const BAR: usize = 7;
pub const CINEMA: usize = 20;
pub const BANK_FIRST: usize = 2;
pub const BANK_COUNT: usize = 3;

/// Les enseignes du jeu : `BASE_SIGNS` avec les noms de banque du profil de ville.
pub static SIGNS: LazyLock<[SignType; 22]> = LazyLock::new(|| {
    let mut signs = BASE_SIGNS;
    for (slot, name) in signs[BANK_FIRST..BANK_FIRST + BANK_COUNT]
        .iter_mut()
        .zip(&crate::city::profile().signs.banks)
    {
        slot.label = crate::city::leak(name);
    }
    signs
});

/// Indice de l'enseigne d'un point d'intérêt, ou `None` s'il n'en porte pas (distributeur).
/// `h` (hash du point) départage les trois noms de banque.
pub fn sign_type(kind: &str, category: &str, h: u64) -> Option<usize> {
    Some(match (kind, category) {
        ("atm", _) => return None,
        ("bank", _) => BANK_FIRST + (h % BANK_COUNT as u64) as usize,
        ("bar", _) => BAR,
        (_, "pharmacy") => PHARMACY,
        (_, "bakery" | "confectionery" | "chocolate") => 1,
        (_, "restaurant" | "fast_food") => 5,
        (_, "cafe") => 6,
        (_, "butcher" | "cheese") => 8,
        (_, "hairdresser" | "hairdresser_supply" | "tattoo") => 9,
        (_, "beauty" | "cosmetics") => 10,
        (_, "clothes") => 11,
        (_, "shoes" | "shoe_repair") => 12,
        (_, "convenience" | "supermarket" | "wine" | "alcohol" | "convenience;gas") => 13,
        (_, "optician" | "hearing_aids" | "medical_supply") => 14,
        (_, "jewelry") => 15,
        (_, "florist" | "garden_centre") => 16,
        (_, "newsagent" | "copyshop" | "travel_agency") => 17,
        (_, "electronics" | "mobile_phone" | "computer" | "video_games" | "photo") => 18,
        (_, "books" | "culture" | "musical_instrument") => 19,
        (_, "cinema" | "theatre") => CINEMA,
        _ => 21,
    })
}

/// Police pixel 5 × 7, A à Z : 7 rangées de 5 colonnes séparées par « / ».
const FONT: [&str; 26] = [
    "01110/10001/10001/11111/10001/10001/10001",
    "11110/10001/10001/11110/10001/10001/11110",
    "01110/10001/10000/10000/10000/10001/01110",
    "11110/10001/10001/10001/10001/10001/11110",
    "11111/10000/10000/11110/10000/10000/11111",
    "11111/10000/10000/11110/10000/10000/10000",
    "01110/10001/10000/10111/10001/10001/01111",
    "10001/10001/10001/11111/10001/10001/10001",
    "01110/00100/00100/00100/00100/00100/01110",
    "00111/00010/00010/00010/00010/10010/01100",
    "10001/10010/10100/11000/10100/10010/10001",
    "10000/10000/10000/10000/10000/10000/11111",
    "10001/11011/10101/10101/10001/10001/10001",
    "10001/10001/11001/10101/10011/10001/10001",
    "01110/10001/10001/10001/10001/10001/01110",
    "11110/10001/10001/11110/10000/10000/10000",
    "01110/10001/10001/10001/10101/10010/01101",
    "11110/10001/10001/11110/10100/10010/10001",
    "01111/10000/10000/01110/00001/00001/11110",
    "11111/00100/00100/00100/00100/00100/00100",
    "10001/10001/10001/10001/10001/10001/01110",
    "10001/10001/10001/10001/10001/01010/00100",
    "10001/10001/10001/10101/10101/10101/01010",
    "10001/10001/01010/00100/01010/10001/10001",
    "10001/10001/01010/00100/00100/00100/00100",
    "11111/00001/00010/00100/01000/10000/11111",
];

/// Chiffres 0 à 9, même police.
const DIGITS: [&str; 10] = [
    "01110/10001/10011/10101/11001/10001/01110",
    "00100/01100/00100/00100/00100/00100/01110",
    "01110/10001/00001/00110/01000/10000/11111",
    "11110/00001/00001/01110/00001/00001/11110",
    "00010/00110/01010/10010/11111/00010/00010",
    "11111/10000/11110/00001/00001/10001/01110",
    "00110/01000/10000/11110/10001/10001/01110",
    "11111/00001/00010/00100/01000/01000/01000",
    "01110/10001/10001/01110/10001/10001/01110",
    "01110/10001/10001/01111/00001/00010/01100",
];

/// Rangées d'un glyphe (bit 4 = colonne de gauche) : A à Z, 0 à 9, tiret. Le reste est un espace.
pub(crate) fn glyph(c: char) -> [u8; 7] {
    let text = match c {
        'A'..='Z' => FONT[(c as u8 - b'A') as usize],
        '0'..='9' => DIGITS[(c as u8 - b'0') as usize],
        '-' => "00000/00000/00000/01110/00000/00000/00000",
        _ => return [0; 7],
    };
    let mut rows = [0u8; 7];
    for (r, line) in text.split('/').enumerate() {
        rows[r] = line
            .bytes()
            .fold(0, |acc, b| acc << 1 | u8::from(b == b'1'));
    }
    rows
}

pub(crate) struct Canvas {
    pub px: Vec<u8>,
}

impl Canvas {
    pub(crate) fn new() -> Self {
        Self {
            px: vec![255; (ATLAS_SIZE * ATLAS_SIZE * 4) as usize],
        }
    }

    pub(crate) fn put(&mut self, x: i32, y: i32, c: [u8; 3]) {
        if (0..ATLAS_SIZE as i32).contains(&x) && (0..ATLAS_SIZE as i32).contains(&y) {
            let i = (y as usize * ATLAS_SIZE as usize + x as usize) * 4;
            self.px[i..i + 3].copy_from_slice(&c);
        }
    }

    pub(crate) fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: [u8; 3]) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.put(xx, yy, c);
            }
        }
    }

    /// Anneau (ou disque si `r_in` = 0) centré en `(cx, cy)`.
    pub(crate) fn ring(&mut self, cx: f32, cy: f32, r_out: f32, r_in: f32, c: [u8; 3]) {
        let r = r_out.ceil() as i32 + 1;
        for dy in -r..=r {
            for dx in -r..=r {
                let d = ((dx as f32 + 0.5).hypot(dy as f32 + 0.5)).min(1e6);
                if d <= r_out && d >= r_in {
                    self.put(cx as i32 + dx, cy as i32 + dy, c);
                }
            }
        }
    }

    pub(crate) fn line(&mut self, a: (f32, f32), b: (f32, f32), thick: f32, c: [u8; 3]) {
        let n = ((b.0 - a.0).hypot(b.1 - a.1) * 2.0).ceil().max(1.0) as i32;
        for i in 0..=n {
            let t = i as f32 / n as f32;
            self.ring(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, thick, 0.0, c);
        }
    }

    pub(crate) fn text(&mut self, x: i32, y: i32, s: &str, scale: i32, c: [u8; 3]) {
        for (i, ch) in s.chars().enumerate() {
            let rows = glyph(ch);
            for (ry, row) in rows.iter().enumerate() {
                for col in 0..5 {
                    if row >> (4 - col) & 1 == 1 {
                        let (gx, gy) = (x + (i as i32 * 6 + col) * scale, y + ry as i32 * scale);
                        self.rect(gx, gy, scale, scale, c);
                    }
                }
            }
        }
    }

    /// Pictogramme dans une boîte de 28 × 28 px dont le coin haut gauche est `(ox, oy)`.
    pub(crate) fn icon(&mut self, ox: i32, oy: i32, icon: Icon, fg: [u8; 3], bg: [u8; 3]) {
        let (f, o) = (fg, (ox as f32, oy as f32));
        let r = |s: &mut Self, x: i32, y: i32, w: i32, h: i32, c| s.rect(ox + x, oy + y, w, h, c);
        match icon {
            Icon::Cross => {
                r(self, 10, 3, 8, 22, f);
                r(self, 3, 10, 22, 8, f);
            }
            Icon::Plate => {
                self.ring(o.0 + 14.0, o.1 + 14.0, 12.0, 9.0, f);
                self.ring(o.0 + 14.0, o.1 + 14.0, 5.0, 0.0, f);
            }
            Icon::Cup => {
                r(self, 5, 9, 15, 14, f);
                self.ring(o.0 + 21.0, o.1 + 15.0, 5.0, 3.0, f);
                r(self, 3, 24, 20, 2, f);
            }
            Icon::Glass => {
                for y in 3..19 {
                    let half = 11 - (y - 3) * 9 / 16;
                    r(self, 14 - half, y, 2 * half, 1, f);
                }
                r(self, 13, 19, 3, 6, f);
                r(self, 7, 25, 15, 2, f);
            }
            Icon::Bread => {
                for y in 0..28 {
                    for x in 0..28 {
                        let (dx, dy) = ((x as f32 - 14.0) / 13.0, (y as f32 - 15.0) / 9.0);
                        if dx * dx + dy * dy < 1.0 {
                            self.put(ox + x, oy + y, f);
                        }
                    }
                }
                for k in [6.0, 12.0, 18.0] {
                    self.line((o.0 + k, o.1 + 9.0), (o.0 + k + 3.0, o.1 + 20.0), 1.0, bg);
                }
            }
            Icon::Columns => {
                for y in 3..10 {
                    let half = 1 + (y - 3) * 2;
                    r(self, 14 - half, y, 2 * half, 1, f);
                }
                for x in [5, 12, 19] {
                    r(self, x, 11, 4, 12, f);
                }
                r(self, 3, 24, 22, 3, f);
            }
            Icon::Bag => {
                self.ring(o.0 + 14.0, o.1 + 10.0, 6.0, 4.0, f);
                r(self, 5, 11, 18, 15, f);
            }
            Icon::Eyes => {
                self.ring(o.0 + 8.0, o.1 + 14.0, 7.0, 4.0, f);
                self.ring(o.0 + 20.0, o.1 + 14.0, 7.0, 4.0, f);
                r(self, 13, 12, 3, 2, f);
            }
            Icon::Flower => {
                for k in 0..5 {
                    let t = std::f32::consts::TAU * k as f32 / 5.0;
                    self.ring(
                        o.0 + 14.0 + 7.0 * t.cos(),
                        o.1 + 14.0 + 7.0 * t.sin(),
                        5.0,
                        0.0,
                        f,
                    );
                }
                self.ring(o.0 + 14.0, o.1 + 14.0, 3.0, 0.0, bg);
            }
            Icon::Scissors => {
                self.line((o.0 + 6.0, o.1 + 3.0), (o.0 + 21.0, o.1 + 20.0), 1.5, f);
                self.line((o.0 + 22.0, o.1 + 3.0), (o.0 + 7.0, o.1 + 20.0), 1.5, f);
                self.ring(o.0 + 6.0, o.1 + 22.0, 4.5, 2.5, f);
                self.ring(o.0 + 22.0, o.1 + 22.0, 4.5, 2.5, f);
            }
            Icon::Gem => {
                for y in 5..11 {
                    let half = 6 + (y - 5);
                    r(self, 14 - half, y, 2 * half, 1, f);
                }
                for y in 11..25 {
                    let half = 11 - (y - 11) * 11 / 14;
                    r(self, 14 - half, y, 2 * half, 1, f);
                }
            }
            Icon::Page => {
                r(self, 6, 3, 16, 22, f);
                for y in [8, 13, 18] {
                    r(self, 9, y, 10, 2, bg);
                }
            }
            Icon::Screen => {
                r(self, 2, 5, 24, 15, f);
                r(self, 4, 7, 20, 11, bg);
                r(self, 11, 20, 6, 3, f);
                r(self, 6, 23, 16, 2, f);
            }
        }
    }
}

/// Position `(x, y)` en pixels du coin haut gauche de l'enseigne n° `i`.
fn slot_origin(i: usize) -> (usize, usize) {
    ((i % 2) * SIGN_PX.0, (i / 2) * SIGN_PX.1)
}

/// Rectangle UV `(u0, v0, u1, v1)` de l'enseigne n° `i`, rogné de 2 px (mipmaps voisines).
pub fn sign_uv(i: usize) -> [f32; 4] {
    let (x, y) = slot_origin(i);
    let s = ATLAS_SIZE as f32;
    [
        (x + 2) as f32 / s,
        (y + 2) as f32 / s,
        (x + SIGN_PX.0 - 2) as f32 / s,
        (y + SIGN_PX.1 - 2) as f32 / s,
    ]
}

/// Rectangle UV de la vitrine (`bank` : vitrine de banque).
fn glass_uv(bank: bool) -> [f32; 4] {
    let s = ATLAS_SIZE as f32;
    let x = if bank { 256.0 } else { 0.0 };
    [
        (x + 2.0) / s,
        (GLASS_Y as f32 + 2.0) / s,
        (x + 254.0) / s,
        (s - 2.0) / s,
    ]
}

fn draw_glass(c: &mut Canvas, x0: i32, bank: bool) {
    let (w, h, y0) = (256, (ATLAS_SIZE as usize - GLASS_Y) as i32, GLASS_Y as i32);
    let frame = if bank { GOLD } else { [215, 210, 195] };
    for y in 0..h {
        for x in 0..w {
            // Verre sombre, plus clair vers le haut gauche (reflet) et teinté chaud ou froid.
            let k = 1.0 - (x as f32 / w as f32 * 0.5 + y as f32 / h as f32 * 0.5);
            let base: [f32; 3] = if bank {
                [22.0, 38.0, 55.0]
            } else {
                [38.0, 46.0, 54.0]
            };
            let lit = k * 40.0;
            let col =
                [0, 1, 2].map(|i| (base[i] + lit + if i == 0 { k * 25.0 } else { 0.0 }) as u8);
            c.put(x0 + x, y0 + y, col);
        }
    }
    c.rect(x0, y0, w, 3, frame);
    c.rect(x0, y0 + h - 5, w, 5, frame);
    for k in 0..=3 {
        c.rect(x0 + k * (w - 3) / 3, y0, 3, h, frame);
    }
}

/// Pixels RGBA (sRGB) de l'atlas des enseignes et vitrines, puis ses mipmaps.
/// Renvoie `(données, nombre de niveaux)`.
pub fn atlas() -> (Vec<u8>, u32) {
    atlas_of(&SIGNS[..])
}

/// Atlas d'enseignes quelconques (au plus 28), dans l'ordre des cases de `sign_uv`.
pub fn atlas_of(signs: &[SignType]) -> (Vec<u8>, u32) {
    mip_chain(atlas_pixels(signs).px, ATLAS_SIZE as usize)
}

fn atlas_pixels(signs: &[SignType]) -> Canvas {
    let mut c = Canvas::new();
    for (i, s) in signs.iter().enumerate() {
        let (x, y) = slot_origin(i);
        draw_sign(&mut c, x as i32, y as i32, s);
    }
    draw_glass(&mut c, 0, false);
    draw_glass(&mut c, 256, true);
    c
}

/// Atlas des enseignes en haute définition (qualité Cinéma) : `k` fois plus de pixels de côté,
/// même disposition (les UV de `sign_uv` restent justes). Fonds, pictogrammes et vitrines sont
/// agrandis en lissant, les noms sont récrits en capitales à empattements (`lettering`).
pub fn atlas_hd(k: usize) -> (Vec<u8>, u32) {
    let signs = &SIGNS[..];
    let small = atlas_pixels(signs).px;
    let n = ATLAS_SIZE as usize;
    let side = n * k;
    let mut px = vec![0u8; side * side * 4];
    let at =
        |x: usize, y: usize, ch: usize| small[(y.min(n - 1) * n + x.min(n - 1)) * 4 + ch] as f32;
    for y in 0..side {
        let sy = ((y as f32 + 0.5) / k as f32 - 0.5).max(0.0);
        let (y0, ty) = (sy as usize, sy.fract());
        for x in 0..side {
            let sx = ((x as f32 + 0.5) / k as f32 - 0.5).max(0.0);
            let (x0, tx) = (sx as usize, sx.fract());
            for ch in 0..4 {
                let top = at(x0, y0, ch) * (1.0 - tx) + at(x0 + 1, y0, ch) * tx;
                let bottom = at(x0, y0 + 1, ch) * (1.0 - tx) + at(x0 + 1, y0 + 1, ch) * tx;
                px[(y * side + x) * 4 + ch] = (top * (1.0 - ty) + bottom * ty).round() as u8;
            }
        }
    }
    let ki = k as i32;
    for (i, s) in signs.iter().enumerate() {
        let (x, y) = slot_origin(i);
        // Zone du texte de `draw_sign` (après le pictogramme), repeinte puis récrite.
        let frame = [(x as i32 + 34) * ki, (y as i32 + 3) * ki, 218 * ki, 26 * ki];
        for yy in frame[1]..frame[1] + frame[3] {
            for xx in frame[0]..frame[0] + frame[2] {
                let j = (yy as usize * side + xx as usize) * 4;
                px[j..j + 3].copy_from_slice(&s.bg);
            }
        }
        super::lettering::draw(&mut px, side, frame, s.label, s.fg);
    }
    mip_chain(px, side)
}

/// Une enseigne : fond, filet, pictogramme et nom, dans une case de `SIGN_PX`.
fn draw_sign(c: &mut Canvas, x: i32, y: i32, s: &SignType) {
    let (w, h) = (SIGN_PX.0 as i32, SIGN_PX.1 as i32);
    c.rect(x, y, w, h, s.fg);
    c.rect(x + 2, y + 2, w - 4, h - 4, s.bg);
    c.icon(x + 4, y + 2, s.icon, s.fg, s.bg);
    // Plus grande échelle qui tient dans la zone de texte (222 px de large).
    let n = s.label.chars().count() as i32;
    let scale = [3, 2, 1]
        .into_iter()
        .find(|k| n * 6 * k - k <= 218)
        .unwrap_or(1);
    let (tw, th) = (n * 6 * scale - scale, 7 * scale);
    let at = (x + 34 + (218 - tw) / 2, y + (h - th) / 2);
    c.text(at.0, at.1, s.label, scale, s.fg);
}

/// Une devanture posée sur un mur : enseigne, vitrine et porte.
#[derive(Debug, Clone)]
pub struct Placed {
    pub building: String,
    pub bank: bool,
    pub slot: usize,
    /// Quads `[bas gauche, bas droite, haut droite, haut gauche]` vus de la rue.
    pub sign: [[f32; 3]; 4],
    pub glass: Option<[[f32; 3]; 4]>,
    pub normal: [f32; 3],
    /// Mur porteur : indice du bâtiment, de l'arête, et centre le long de l'arête (m).
    pub(super) edge: (usize, usize),
    pub(super) along: f32,
    /// Largeur de la devanture (m).
    pub(super) width: f32,
    /// Milieu de la porte, depuis le milieu de la devanture (m) : à gauche si négatif.
    pub(super) door_at: f32,
    /// Hauteur du mur (m) : un néon posé au-dessus de l'enseigne a besoin de place.
    pub wall_h: f32,
}

fn hash_pos(p: [f32; 2]) -> u64 {
    (p[0].to_bits() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (p[1].to_bits() as u64) >> 3
}

fn quad_on_wall(
    a: [f32; 2],
    dir: [f32; 2],
    n: [f32; 2],
    (s0, s1): (f32, f32),
    (y0, y1): (f32, f32),
    off: f32,
) -> [[f32; 3]; 4] {
    let at = |s: f32, y: f32| {
        [
            a[0] + dir[0] * s + n[0] * off,
            y,
            a[1] + dir[1] * s + n[1] * off,
        ]
    };
    [at(s0, y0), at(s1, y0), at(s1, y1), at(s0, y1)]
}

/// Un point devant un mur donne-t-il sur la rue ? Il faut une chaussée à moins de `STREET_R` m,
/// visible en ligne droite, `near` étant les bâtiments alentour. Une cour fermée ne l'est pas : personne ne pourrait y entrer.
pub fn on_street(map: &MapFile, near: &[usize], p: [f32; 2]) -> bool {
    let rings = || near.iter().map(|&i| &map.buildings[i].outer);
    if rings().any(|r| point_in_ring(p, r)) {
        return false;
    }
    let clear = |q: [f32; 2]| {
        !rings().any(|r| {
            (0..r.len()).any(|i| segment_crossing(p, q, r[i], r[(i + 1) % r.len()]).is_some())
        })
    };
    map.roads.iter().any(|road| {
        road.points.windows(2).any(|w| {
            let (q, d) = project(p, w[0], w[1]);
            d < STREET_R && clear(q)
        })
    })
}

/// Milieu de la devanture sur un mur de `len` m, au plus près du commerce sans dépasser du mur.
fn front_at(along: f32, len: f32) -> f32 {
    let margin = (FRONT_WITH_GLASS / 2.0).min(len / 2.0);
    along.clamp(margin, (len - margin).max(margin))
}

/// Cherche pour chaque commerce le mur sur rue le plus proche et y pose enseigne et vitrine.
pub fn place(map: &MapFile) -> Vec<Placed> {
    let mut out: Vec<Placed> = Vec::new();
    for poi in &map.pois {
        let Some(slot) = sign_type(&poi.kind, &poi.category, hash_pos(poi.pos)) else {
            continue;
        };
        let near: Vec<usize> = (0..map.buildings.len())
            .filter(|&i| {
                map.buildings[i].outer.first().is_some_and(|c| {
                    (c[0] - poi.pos[0]).abs() <= SEARCH_R + 80.0
                        && (c[1] - poi.pos[1]).abs() <= SEARCH_R + 80.0
                })
            })
            .collect();
        // Murs assez longs et assez hauts autour du commerce : (distance, bâtiment, arête, position).
        let mut walls: Vec<(f32, usize, usize, f32)> = Vec::new();
        for &bi in &near {
            let b = &map.buildings[bi];
            if b.wall_h < MIN_WALL_H {
                continue;
            }
            for ei in 0..b.outer.len() {
                let (a, e) = (b.outer[ei], b.outer[(ei + 1) % b.outer.len()]);
                let len = (e[0] - a[0]).hypot(e[1] - a[1]);
                let (at, d) = project(poi.pos, a, e);
                if len >= FRONT_MIN && d <= MAX_WALL_DIST {
                    walls.push((d, bi, ei, dist(a, at)));
                }
            }
        }
        walls.sort_by(|a, b| a.0.total_cmp(&b.0));
        // La rue passe devant la devanture elle-même, pas seulement devant le milieu du mur, et
        // aucun bâtiment accolé ne la couvre.
        let street = |&&(_, bi, ei, along): &&(f32, usize, usize, f32)| {
            let ring = &map.buildings[bi].outer;
            let (a, e) = (ring[ei], ring[(ei + 1) % ring.len()]);
            let len = (e[0] - a[0]).hypot(e[1] - a[1]);
            let out = [-(e[1] - a[1]) / len, (e[0] - a[0]) / len];
            let s = front_at(along, len);
            let at = |off: f32| [0, 1].map(|k| a[k] + (e[k] - a[k]) / len * s + out[k] * off);
            on_street(map, &near, at(1.5))
                && !near
                    .iter()
                    .any(|&i| super::props::point_in_ring(at(0.5), &map.buildings[i].outer))
        };
        let Some(&(_, bi, ei, along)) = walls.iter().find(street) else {
            continue;
        };
        let b = &map.buildings[bi];
        let (a, e) = (b.outer[ei], b.outer[(ei + 1) % b.outer.len()]);
        let len = (e[0] - a[0]).hypot(e[1] - a[1]);
        let dir = [(e[0] - a[0]) / len, (e[1] - a[1]) / len];
        // Face extérieure d'un anneau anti-horaire : à droite du sens de parcours (cf. `add_walls`).
        let n = [-dir[1], dir[0]];
        let s = front_at(along, len);
        let too_close = |p: &Placed| p.edge == (bi, ei) && (p.along - s).abs() < FRONT_SPACING;
        if out.iter().any(too_close) {
            continue;
        }
        let bank = (BANK_FIRST..BANK_FIRST + BANK_COUNT).contains(&slot);
        out.push(Placed {
            building: b.id.clone(),
            bank,
            slot,
            sign: [[0.0; 3]; 4],
            glass: None,
            normal: [n[0], 0.0, n[1]],
            edge: (bi, ei),
            along: s,
            width: FRONT_W,
            door_at: 0.0,
            wall_h: b.wall_h,
        });
    }
    // Chaque devanture dispose du mur jusqu'à mi-chemin de ses voisines : elle prend sa largeur
    // là-dedans, en se décalant s'il le faut (coin de rue).
    let spots: Vec<_> = out.iter().map(|p| (p.edge, p.along)).collect();
    for (i, p) in out.iter_mut().enumerate() {
        let b = &map.buildings[p.edge.0];
        let ei = p.edge.1;
        let (a, e) = (b.outer[ei], b.outer[(ei + 1) % b.outer.len()]);
        let len = (e[0] - a[0]).hypot(e[1] - a[1]);
        let (mut lo, mut hi) = (0.05, len - 0.05);
        for (j, q) in spots.iter().enumerate() {
            if j != i && q.0 == p.edge {
                let mid = (q.1 + p.along) / 2.0;
                if q.1 < p.along {
                    lo = f32::max(lo, mid + 0.02);
                } else {
                    hi = f32::min(hi, mid - 0.02);
                }
            }
        }
        p.width = FRONT_W.min(hi - lo);
        p.along = p.along.max(lo + p.width / 2.0).min(hi - p.width / 2.0);
        p.lay_out(a, [(e[0] - a[0]) / len, (e[1] - a[1]) / len]);
    }
    out
}

impl Placed {
    /// Place l'enseigne, la porte et la vitrine d'une devanture dont la largeur est connue.
    fn lay_out(&mut self, a: [f32; 2], dir: [f32; 2]) {
        let n = [self.normal[0], self.normal[2]];
        let (s, half) = (self.along, self.width / 2.0);
        let sign = SIGN_M.0.min(self.width - 0.5) / 2.0;
        self.sign = quad_on_wall(
            a,
            dir,
            n,
            (s - sign, s + sign),
            (SIGN_Y, SIGN_Y + SIGN_M.1),
            SIGN_OFF,
        );
        if self.width < FRONT_WITH_GLASS {
            return;
        }
        // La porte est d'un côté ou de l'autre, selon la place du commerce dans la rue.
        let right = hash_pos([a[0] + dir[0] * s, a[1] + dir[1] * s]) & 1 == 0;
        self.door_at = (half - FRONT_EDGE - DOOR_W / 2.0) * if right { 1.0 } else { -1.0 };
        let (g0, g1) = self.glass_span();
        self.glass = Some(quad_on_wall(
            a,
            dir,
            n,
            (s + g0, s + g1),
            (GLASS_BOTTOM, GLASS_BOTTOM + GLASS_H),
            GLASS_OFF,
        ));
    }

    /// Bords gauche et droit de la vitrine, depuis le milieu de la devanture (m).
    fn glass_span(&self) -> (f32, f32) {
        let half = self.width / 2.0;
        let (near, far) = (self.door_at.abs() - DOOR_W / 2.0 - 0.14, half - FRONT_EDGE);
        if self.door_at > 0.0 {
            (-far, near)
        } else {
            (-near, far)
        }
    }

    /// Vitrine dans le repère de la devanture : gauche, droite, bas, haut.
    pub(super) fn window(&self) -> Option<(f32, f32, f32, f32)> {
        self.glass?;
        let (g0, g1) = self.glass_span();
        Some((g0, g1, GLASS_BOTTOM, GLASS_BOTTOM + GLASS_H))
    }

    /// Milieu de la devanture, au pied du mur, `[x, z]`.
    pub fn foot(&self) -> [f32; 2] {
        let at = |i: usize| (self.sign[0][i] + self.sign[1][i]) / 2.0 - self.normal[i] * SIGN_OFF;
        [at(0), at(2)]
    }

    /// Milieu de la partie sans porte, depuis le milieu de la devanture (m) : terrasses.
    pub fn clear_side(&self) -> f32 {
        -self.door_at.signum()
            * if self.door_at == 0.0 {
                0.0
            } else {
                DOOR_W / 2.0
            }
    }

    /// Une devanture d'essai : mur de normale +Z passant par l'origine.
    #[cfg(test)]
    pub(super) fn sample(slot: usize, width: f32, door_at: f32) -> Placed {
        let mut p = Placed {
            building: "b".into(),
            bank: false,
            slot,
            sign: [[0.0; 3]; 4],
            glass: None,
            normal: [0.0, 0.0, 1.0],
            edge: (0, 0),
            along: 0.0,
            width,
            door_at: 0.0,
            wall_h: 8.0,
        };
        p.lay_out([0.0, 0.0], [1.0, 0.0]);
        if p.glass.is_some() {
            p.door_at = door_at;
        }
        p
    }
}

/// Porte d'entrée d'un commerce (P38), dans sa devanture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Door {
    /// Pied de la porte sur le mur, `[x, z]`.
    pub pos: [f32; 2],
    /// Normale sortante du mur (vers la rue), unitaire.
    pub normal: [f32; 2],
    pub bank: bool,
    pub slot: usize,
}

/// Une porte par commerce placé.
pub fn doors(placed: &[Placed]) -> Vec<Door> {
    placed
        .iter()
        .map(|p| {
            let (n, foot) = ([p.normal[0], p.normal[2]], p.foot());
            // Le long du mur, vers la droite vue de la rue.
            let dir = [n[1], -n[0]];
            Door {
                pos: [foot[0] + dir[0] * p.door_at, foot[1] + dir[1] * p.door_at],
                normal: n,
                bank: p.bank,
                slot: p.slot,
            }
        })
        .collect()
}

/// Meshes des enseignes et vitrines, un par chunk de route (UV dans l'atlas, couleur blanche).
/// `deep_glass` : sans les vitrines, que `spawn_map` ajoute alors aux murs.
pub fn meshes(placed: &[Placed], deep_glass: bool) -> HashMap<(i32, i32), MeshData> {
    let mut out: HashMap<(i32, i32), MeshData> = HashMap::new();
    let white = [1.0; 4];
    for p in placed {
        let c = [
            (p.sign[0][0] + p.sign[2][0]) / 2.0,
            (p.sign[0][2] + p.sign[2][2]) / 2.0,
        ];
        let d = out.entry(road_chunk_of(c)).or_default();
        let uv = |r: [f32; 4]| [[r[0], r[3]], [r[2], r[3]], [r[2], r[1]], [r[0], r[1]]];
        d.push_quad(p.sign, uv(sign_uv(p.slot)), p.normal, white);
        // Avec les fenêtres en profondeur, la vitrine est dessinée par le shader des murs.
        if let Some(g) = p.glass
            && !deep_glass
        {
            d.push_quad(g, uv(glass_uv(p.bank)), p.normal, white);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use mapgen::types::{Building, Poi};

    fn building(id: &str, ring: &[[f32; 2]]) -> Building {
        Building {
            id: id.into(),
            outer: ring.to_vec(),
            holes: Vec::new(),
            wall_h: 8.0,
            roof_h: 2.0,
        }
    }

    fn poi(kind: &str, category: &str, pos: [f32; 2]) -> Poi {
        Poi {
            kind: kind.into(),
            category: category.into(),
            pos,
        }
    }

    fn map_with(buildings: Vec<Building>, pois: Vec<Poi>) -> MapFile {
        let text = std::fs::read_to_string(crate::city::map_file()).expect("map générée");
        let mut m: MapFile = serde_json::from_str(&text).expect("map lisible");
        m.buildings = buildings;
        m.pois = pois;
        // Une seule rue, au sud des bâtiments d'essai.
        m.roads.truncate(1);
        m.roads[0].points = vec![[-40.0, 15.0], [40.0, 15.0]];
        m
    }

    /// Un commerce au fond d'une cour fermée va sur le mur de la rue, ou n'est pas placé.
    #[test]
    fn a_closed_yard_gets_no_shop() {
        let wall = |x0: f32, x1: f32, z0: f32, z1: f32| [[x0, z1], [x1, z1], [x1, z0], [x0, z0]];
        let yard = [
            wall(-10.0, 10.0, -20.0, -15.0),
            wall(-10.0, 10.0, 0.0, 9.0),
            wall(-15.0, -10.0, -20.0, 9.0),
            wall(10.0, 15.0, -20.0, 9.0),
        ];
        let b = yard.iter().map(|r| building("b", r)).collect();
        let m = map_with(b, vec![poi("shop", "bakery", [0.0, -8.0])]);
        assert!(place(&m).is_empty());
        let m = map_with(m.buildings, vec![poi("shop", "bakery", [0.0, 4.0])]);
        let p = place(&m);
        assert!(p.len() == 1 && p[0].normal[2] > 0.99, "sur la rue");
    }

    /// Carré de 10 m anti-horaire vu de dessus : l'arête sud (z = 0 → x de 0 à 10) regarde +z.
    const SQUARE: [[f32; 2]; 4] = [[0.0, 0.0], [10.0, 0.0], [10.0, -10.0], [0.0, -10.0]];

    #[test]
    fn font_is_complete_and_well_formed() {
        for (i, g) in FONT.iter().chain(&DIGITS).enumerate() {
            let rows: Vec<_> = g.split('/').collect();
            assert!(
                rows.len() == 7 && rows.iter().all(|r| r.len() == 5),
                "glyphe {i}"
            );
            assert!(g.contains('1'));
        }
        assert_eq!(glyph(' '), [0; 7]);
        assert_ne!(glyph('A'), glyph('B'));
        assert_eq!(glyph('A')[3], 0b11111);
    }

    #[test]
    fn labels_fit_and_slots_fit_the_atlas() {
        assert!(SIGNS.len() <= 28);
        for s in SIGNS.iter() {
            assert!(
                s.label.chars().all(|c| c.is_ascii_uppercase() || c == ' '),
                "{}",
                s.label
            );
            assert!(
                s.label.len() * 6 - 1 <= 218,
                "{} trop long à l'échelle 1",
                s.label
            );
        }
        assert_eq!(sign_type("atm", "atm", 0), None);
        assert_eq!(sign_type("shop", "pharmacy", 0), Some(0));
        assert_eq!(sign_type("shop", "bakery", 0), Some(1));
        assert_eq!(sign_type("shop", "never_seen", 0), Some(SIGNS.len() - 1));
        let banks: Vec<_> = (0..3).map(|h| sign_type("bank", "bank", h)).collect();
        assert_eq!(banks, [Some(2), Some(3), Some(4)]);
    }

    #[test]
    fn hd_atlas_keeps_the_layout_and_rewrites_the_names() {
        let (data, levels) = atlas_hd(4);
        let side = ATLAS_SIZE as usize * 4;
        assert_eq!(levels, side.trailing_zeros() + 1);
        assert!(data.len() > side * side * 4);
        // Dans chaque case : le fond, et des pixels de la couleur du texte dans la zone du nom.
        for (i, s) in SIGNS.iter().enumerate() {
            let (x, y) = slot_origin(i);
            let (x, y) = (x * 4, y * 4);
            let px = |xx: usize, yy: usize| {
                let j = (yy * side + xx) * 4;
                [data[j], data[j + 1], data[j + 2]]
            };
            assert_eq!(px(x + 36 * 4, y + 5 * 4), s.bg, "fond de {}", s.label);
            let inked = (y + 3 * 4..y + 29 * 4)
                .flat_map(|yy| (x + 34 * 4..x + 252 * 4).map(move |xx| (xx, yy)))
                .filter(|&(xx, yy)| px(xx, yy) == s.fg)
                .count();
            assert!(inked > 300, "{} : {inked} pixels de texte", s.label);
        }
    }

    #[test]
    fn atlas_draws_text_and_glass_with_a_full_mip_chain() {
        let (data, levels) = atlas();
        assert_eq!(levels, 10);
        let expected: usize = (0..levels)
            .map(|l| ((ATLAS_SIZE >> l) as usize).pow(2) * 4)
            .sum();
        assert_eq!(data.len(), expected);
        // Enseigne de pharmacie : du texte blanc sur fond vert dans la zone de texte.
        let at = |x: usize, y: usize| &data[(y * ATLAS_SIZE as usize + x) * 4..][..3];
        let white = (34..250)
            .flat_map(|x| (2..30).map(move |y| (x, y)))
            .filter(|&(x, y)| at(x, y) == WHITE)
            .count();
        assert!(white > 150, "texte absent : {white} px");
        assert_eq!(at(40, 3), SIGNS[0].bg, "fond de l'enseigne");
        // Vitrine : verre sombre et cadre clair.
        assert!(at(60, GLASS_Y + 30)[0] < 120);
        assert_ne!(at(1, GLASS_Y + 10), at(60, GLASS_Y + 30));
    }

    #[test]
    fn sign_sits_on_the_nearest_wall_facing_outward() {
        let m = map_with(
            vec![building("B1", &SQUARE)],
            vec![poi("shop", "pharmacy", [4.0, 1.5])],
        );
        let p = place(&m);
        assert_eq!(p.len(), 1);
        let s = &p[0];
        assert_eq!(s.building, "B1");
        // Arête sud : normale +z, enseigne devant le mur (z > 0), centrée près de x = 4.
        assert!(s.normal[2] > 0.99);
        assert!(s.sign.iter().all(|c| c[2] > 0.0 && c[2] < 0.1));
        let cx = (s.sign[0][0] + s.sign[1][0]) / 2.0;
        assert!((cx - 5.0).abs() < 1.5, "centre {cx}");
        assert!(
            s.sign[1][0] > s.sign[0][0],
            "de gauche à droite vue de la rue"
        );
        assert!(s.sign[2][1] > s.sign[0][1]);
        assert!(s.glass.is_some() && !s.bank);
        // Deux commerces au même endroit : une seule enseigne. Un commerce loin : aucune.
        let m = map_with(
            vec![building("B1", &SQUARE)],
            vec![
                poi("shop", "pharmacy", [4.0, 1.5]),
                poi("shop", "bakery", [4.5, 1.0]),
                poi("shop", "clothes", [50.0, 50.0]),
            ],
        );
        assert_eq!(place(&m).len(), 1);
    }

    #[test]
    fn banks_are_flagged_and_atms_ignored() {
        let m = map_with(
            vec![building("B1", &SQUARE)],
            vec![
                poi("atm", "atm", [4.0, 1.0]),
                poi("bank", "bank", [5.0, 1.0]),
            ],
        );
        let p = place(&m);
        assert_eq!(p.len(), 1);
        assert!(p[0].bank);
    }

    #[test]
    fn meshes_have_uvs_inside_the_atlas() {
        let m = map_with(
            vec![building("B1", &SQUARE)],
            vec![poi("shop", "pharmacy", [4.0, 1.5])],
        );
        let ms = meshes(&place(&m), false);
        let d = ms.values().next().expect("un chunk");
        assert_eq!(d.uvs.len(), d.positions.len());
        assert_eq!(d.colors.len(), d.positions.len());
        assert_eq!(d.indices.len() / 3, 4); // enseigne + vitrine
        assert!(
            d.uvs
                .iter()
                .all(|uv| uv.iter().all(|v| (0.0..=1.0).contains(v)))
        );
    }

    #[test]
    fn real_map_gets_dozens_of_signs() {
        let text = std::fs::read_to_string(crate::city::map_file()).expect("map générée");
        let map: MapFile = serde_json::from_str(&text).expect("map lisible");
        let p = place(&map);
        let banks = p.iter().filter(|s| s.bank).count();
        assert!(
            p.len() > 120 && banks >= 5,
            "{} enseignes dont {banks} banques",
            p.len()
        );
    }

    /// Porte et vitrine côte à côte, dans la largeur de la devanture, sur le mur de la rue.
    #[test]
    fn doors_sit_beside_the_window_on_the_street_wall() {
        // Immeuble carré de 20 m ; mur sud (z = 10) : pharmacie en son milieu.
        let big = [[-10.0, 10.0], [10.0, 10.0], [10.0, -10.0], [-10.0, -10.0]];
        let m = map_with(
            vec![building("b1", &big)],
            vec![poi("shop", "pharmacy", [0.0, 11.0])],
        );
        let placed = place(&m);
        let d = doors(&placed);
        assert_eq!((placed.len(), d.len()), (1, 1), "une porte par commerce");
        let p = &placed[0];
        assert!((p.width - FRONT_W).abs() < 1e-4);
        assert!((d[0].normal[1] - 1.0).abs() < 1e-5);
        assert!((d[0].pos[1] - 10.0).abs() < 1e-3, "sur le mur : {:?}", d[0]);
        assert!((d[0].pos[0] - p.door_at).abs() < 1e-3);
        let (g0, g1, ..) = p.window().expect("vitrine");
        assert!(g1 - g0 > 4.0, "vitrine de {} m", g1 - g0);
        let gap = (d[0].pos[0] - g0).abs().min((d[0].pos[0] - g1).abs());
        assert!(gap >= DOOR_W / 2.0, "porte dans la vitrine");
        assert!(p.door_at.abs() + DOOR_W / 2.0 < p.width / 2.0);
    }

    /// Deux commerces voisins se serrent sans se chevaucher ; un mur court n'a qu'une porte.
    #[test]
    fn neighbours_share_the_wall_and_short_walls_have_a_plain_door() {
        let m = map_with(
            vec![building("B1", &SQUARE)],
            vec![
                poi("shop", "pharmacy", [2.0, 1.0]),
                poi("shop", "bakery", [8.0, 1.0]),
            ],
        );
        let p = place(&m);
        assert_eq!(p.len(), 2);
        let gap = (p[0].along - p[1].along).abs();
        assert!(gap >= (p[0].width + p[1].width) / 2.0, "chevauchement");
        let narrow = [[0.0, 0.0], [3.0, 0.0], [3.0, -10.0], [0.0, -10.0]];
        let m = map_with(
            vec![building("B1", &narrow)],
            vec![poi("shop", "pharmacy", [1.5, 1.0])],
        );
        let p = place(&m);
        assert!(p.len() == 1 && p[0].glass.is_none() && p[0].door_at == 0.0);
    }
}

#[cfg(test)]
mod hd_dump {
    /// Écrit le haut de l'atlas HD dans `target/sign_atlas_hd.ppm` (planche à regarder) :
    /// `cargo test -p game -- --ignored dump_hd_atlas`.
    #[test]
    #[ignore]
    fn dump_hd_atlas() {
        let (data, _) = super::atlas_hd(4);
        let side = super::ATLAS_SIZE as usize * 4;
        let mut ppm = format!("P6 {side} {} 255\n", side / 4).into_bytes();
        for p in data[..side * side * 4].chunks(4).take(side * side / 4) {
            ppm.extend_from_slice(&p[..3]);
        }
        let out = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../target/sign_atlas_hd.ppm"
        );
        std::fs::write(out, ppm).expect("écriture");
    }
}
