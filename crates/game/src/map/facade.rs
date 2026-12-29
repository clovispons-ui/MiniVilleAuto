//! Façades (sans Bevy) : atlas de texture généré dans le code, bandes d'étages et UV des murs.
//!
//! Atlas : 4 travées (colonnes) × 2 rangées. Rangée du haut (v de 0 à 0,5) : rez-de-chaussée
//! (porte, vitrine, porte cochère, boutique). Rangée du bas (v de 0,5 à 1) : étage à fenêtres
//! hautes et volets. Une cellule = une travée de 4 m × un étage de 3 m.

/// Largeur d'une travée (m) : u avance d'une cellule tous les `BAY_W` mètres.
pub const BAY_W: f32 = 4.0;
/// Hauteur d'un étage (m).
pub const STOREY_H: f32 = 3.0;
/// Hauteur du bandeau de corniche en haut du mur (m).
pub const CORNICE_H: f32 = 0.35;
/// Colonnes de l'atlas (travées différentes).
pub const ATLAS_COLS: u32 = 4;
/// Côté de l'atlas (pixels).
pub const ATLAS_SIZE: u32 = 2048;
/// v constant du bandeau de corniche : bandeau d'étage uni, au bas de l'atlas (v bloqué au bord).
pub const CORNICE_V: f32 = 0.99;

/// Largeur visée d'une travée d'étage haussmannienne (m) : elle s'ajuste pour que chaque mur porte
/// un nombre entier de fenêtres.
pub const UPPER_BAY_W: f32 = 2.7;
/// Mur trop court pour une fenêtre (m) : pierre nue.
const MIN_WINDOW_WALL: f32 = 1.9;
/// Mur trop court pour une porte ou une vitrine au rez-de-chaussée (m).
const MIN_DOOR_WALL: f32 = 2.6;

/// Nombre de fenêtres d'un étage haussmannien sur un mur de `len` m (0 : pierre nue).
pub fn upper_bays(len: f32) -> usize {
    if len < MIN_WINDOW_WALL {
        0
    } else {
        (len / UPPER_BAY_W).round().max(1.0) as usize
    }
}

/// Étage qui ne désigne que les lucarnes et les pignons, où aucune pièce modélisée n'est posée. Le
/// dernier des 16 que le shader sait lire (`facade.wesl`) : aucun immeuble ne monte si haut.
pub const DORMER_STOREY: u32 = 15;

/// u de début et de fin d'un mur haussmannien, à l'étage `storey` (0 : rez-de-chaussée). `seed`
/// distingue les murs (0 à 15). À l'étage, `u` = travée + 64 × étage + 1024 × `seed` ; le shader
/// des façades relit ces trois nombres. Au rez-de-chaussée, `u` compte les cellules de l'atlas.
pub fn grand_u(len: f32, storey: usize, seed: u32, offset: f32) -> (f32, f32) {
    if storey == 0 {
        let start = (offset + 1024.0 * seed as f32) / ATLAS_COLS as f32;
        if len < MIN_DOOR_WALL {
            // Bord gauche de la cellule « porte cochère » : de la pierre.
            let stone = (2.02 + 1024.0 * seed as f32) / ATLAS_COLS as f32;
            return (stone, stone);
        }
        let cells = (len / BAY_W).round().max(1.0);
        return (start, start + cells / ATLAS_COLS as f32);
    }
    let start = (64 * storey.min(DORMER_STOREY as usize - 1) as u32 + 1024 * seed) as f32;
    match upper_bays(len) {
        0 => (start + 0.01, start + 0.01),
        n => (start, start + n as f32),
    }
}

/// UV d'une vitrine posée devant un mur : la vitrine de la cellule 1 de l'atlas, sans son cadre.
/// `index` distingue les boutiques. Ordre des coins : bas gauche, bas droite, haut droite, haut gauche.
pub fn shop_window_uv(index: usize) -> [[f32; 2]; 4] {
    let cell = (4 * (index % 256) + 1) as f32;
    let u = |x: f32| (cell + x / BAY_W) / ATLAS_COLS as f32;
    let v = |y: f32| 0.5 * (1.0 - y / STOREY_H);
    let (u0, u1, v0, v1) = (u(0.40), u(3.60), v(0.30), v(2.40));
    [[u0, v0], [u1, v0], [u1, v1], [u0, v1]]
}

/// Étages d'un mur haussmannien de hauteur `h` : rez-de-chaussée de 3 m, puis des étages entiers
/// de hauteur égale (proche de 3 m), puis la corniche. Pas de fenêtre coupée sous le toit.
pub fn grand_bands(h: f32) -> Vec<Band> {
    let top = h - CORNICE_H;
    let storeys = ((top - STOREY_H) / STOREY_H).round();
    if !has_grand_storeys(h) {
        return facade_bands(h);
    }
    let sh = (top - STOREY_H) / storeys;
    let mut bands = vec![Band {
        y0: 0.0,
        y1: STOREY_H,
        v0: 0.5,
        v1: 0.0,
        cornice: false,
    }];
    for k in 0..storeys as usize {
        bands.push(Band {
            y0: STOREY_H + k as f32 * sh,
            y1: STOREY_H + (k + 1) as f32 * sh,
            // Juste sous 1 : la limite 0,985 sépare les étages du bandeau de corniche.
            v0: 0.98,
            v1: 0.5,
            cornice: false,
        });
    }
    bands.push(Band {
        y0: top,
        y1: h,
        v0: CORNICE_V,
        v1: CORNICE_V,
        cornice: true,
    });
    bands
}

/// Vrai si un mur de hauteur `h` a au moins un étage haussmannien au-dessus du rez-de-chaussée ;
/// sinon `grand_bands` retombe sur `facade_bands`.
pub fn has_grand_storeys(h: f32) -> bool {
    ((h - CORNICE_H - STOREY_H) / STOREY_H).round() >= 1.0
}

/// Morceau horizontal d'un mur, de `y0` à `y1`, avec le v de la texture à ces deux hauteurs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    pub y0: f32,
    pub y1: f32,
    pub v0: f32,
    pub v1: f32,
    pub cornice: bool,
}

/// Découpe un mur de hauteur `h` en étages de 3 m (le premier sur la rangée du rez-de-chaussée,
/// les autres sur la rangée des étages), puis le bandeau de corniche en haut.
/// Le dernier étage peut être partiel : il montre le bas de sa cellule, sans étirement.
pub fn facade_bands(h: f32) -> Vec<Band> {
    let cornice = if h > 2.0 * CORNICE_H { CORNICE_H } else { 0.0 };
    let top = h - cornice;
    let mut bands = Vec::new();
    let mut k = 0;
    while (k as f32) * STOREY_H < top {
        let base = k as f32 * STOREY_H;
        let row = if k == 0 { 0.0 } else { 0.5 };
        let v = |y: f32| row + 0.5 * (1.0 - (y - base) / STOREY_H);
        let y1 = (base + STOREY_H).min(top);
        bands.push(Band {
            y0: base,
            y1,
            v0: v(base),
            v1: v(y1),
            cornice: false,
        });
        k += 1;
    }
    if cornice > 0.0 {
        bands.push(Band {
            y0: top,
            y1: h,
            v0: CORNICE_V,
            v1: CORNICE_V,
            cornice: true,
        });
    }
    bands
}

/// u de la texture à `along` mètres du début du contour, décalé de `offset` travées.
pub fn facade_u(along: f32, offset: f32) -> f32 {
    (along / BAY_W + offset) / ATLAS_COLS as f32
}

/// Hash FNV-1a de l'identifiant d'un bâtiment : stable d'une partie à l'autre.
pub fn building_hash(id: &str) -> u64 {
    id.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Choix d'options d'un bâtiment (P65), tirés de son hash et du `facade_style` du profil.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuildingStyle {
    /// Couleur des volets (indice dans `shutter_colors`), ou `None` : fenêtres sans volets.
    pub shutters: Option<usize>,
    /// Balcons en fer forgé à l'étage.
    pub balcony: bool,
    /// Vitrine des commerces en retrait du mur.
    pub recessed: bool,
}

/// Nombre tiré dans [0, 1) du hash `h` et d'un `salt` (SplitMix64) : chaque option a son sel,
/// donc ses tirages sont indépendants les uns des autres.
fn unit(h: u64, salt: u64) -> f32 {
    let mut z = h.wrapping_add(salt.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 40) as f32 / (1u64 << 24) as f32
}

/// Options du bâtiment de hash `h` : une part `*_share` du profil de bâtiments en reçoit chacune.
/// Même hash, même profil, même résultat : la ville ne change pas d'une partie à l'autre.
pub fn style_for(h: u64, s: &mapgen::city::FacadeStyle) -> BuildingStyle {
    let shutters = (!s.shutter_colors.is_empty() && unit(h, 1) < s.shutter_share)
        .then(|| (unit(h, 2) * s.shutter_colors.len() as f32) as usize % s.shutter_colors.len());
    BuildingStyle {
        shutters,
        balcony: unit(h, 3) < s.balcony_share,
        recessed: unit(h, 4) < s.recessed_shop_share,
    }
}

/// Alpha de la couleur de sommet des murs : il porte le choix de volets au shader.
/// 1,0 = pas une façade (pignon, corniche : le shader n'y touche pas) ; sinon `1 - L / 8` avec
/// `L` = 1 (fenêtres sans volets) ou 2 à 5 (volets, couleur d'indice `L - 2`).
pub fn style_alpha(shutters: Option<usize>) -> f32 {
    let level = shutters.map_or(1, |i| 2 + i.min(3));
    1.0 - level as f32 / 8.0
}

/// Positions (m le long du mur, de 0 à `len`) des balcons d'un mur de longueur `len` dont les
/// travées sont décalées de `offset` : au centre d'une fenêtre ordinaire (cellules 0, 1 et 3 de
/// l'atlas, pas la cellule 2 aux volets fermés), à plus de `BALCONY_MARGIN` des bords.
pub fn balcony_bays(len: f32, offset: f32) -> Vec<f32> {
    let first = (offset - 0.5).ceil() as i32; // plus petite travée dont le centre est ≥ 0
    (first..)
        .map(|m| BAY_W * (m as f32 + 0.5 - offset))
        .take_while(|&a| a <= len - BALCONY_MARGIN)
        .zip(first..)
        .filter(|&(a, m)| a >= BALCONY_MARGIN && m.rem_euclid(ATLAS_COLS as i32) != 2)
        .map(|(a, _)| a)
        .collect()
}

/// Marge entre un balcon et le bord du mur (m) : demi-largeur du balcon plus un peu d'air.
pub const BALCONY_MARGIN: f32 = 1.4;

/// Pixels RGBA (sRGB) de l'atlas, puis ses niveaux de mipmap à la suite (moyenne 2 × 2),
/// jusqu'à 1 × 1. Renvoie `(données, nombre de niveaux)`.
pub fn facade_atlas() -> (Vec<u8>, u32) {
    let s = ATLAS_SIZE as usize;
    let mut level = Vec::with_capacity(s * s * 4);
    let cell_w = s / ATLAS_COLS as usize;
    let row_h = s / 2;
    for py in 0..s {
        for px in 0..s {
            let (row, cell) = (py / row_h, px / cell_w);
            // Coordonnées en mètres dans la cellule : x vers la droite, y vers le haut.
            let x = (px % cell_w) as f32 + 0.5;
            let x = x / cell_w as f32 * BAY_W;
            let y = STOREY_H * (1.0 - ((py % row_h) as f32 + 0.5) / row_h as f32);
            let c = if row == 0 {
                ground_cell(cell, x, y)
            } else {
                upper_cell(cell, x, y)
            };
            let n = 1.0 + 0.04 * (noise(px as u32, py as u32) - 0.5);
            level.extend(c.map(|v| ((v * n).clamp(0.0, 1.0) * 255.0) as u8));
            level.push(255);
        }
    }
    mip_chain(level, s)
}

/// Atlas émissif (nuit) : seules les vitres de `facade_atlas` brillent, d'une lumière chaude.
/// Par blocs de 160 × 192 px (à peu près un carreau), une vitre sur deux est allumée.
pub fn emissive_atlas() -> (Vec<u8>, u32) {
    let (data, _) = facade_atlas();
    let s = ATLAS_SIZE as usize;
    let mut out = vec![0u8; s * s * 4];
    for py in 0..s {
        for px in 0..s {
            let i = (py * s + px) * 4;
            let (r, g, b) = (data[i], data[i + 1], data[i + 2]);
            // Les vitres sont le seul gris-bleu sombre de l'atlas (b > g > r, b < 90).
            let glass = b > g && g > r && b >= r + 8 && b < 90;
            let lit = noise((px / 160) as u32 + 1000, (py / 192) as u32) > 0.5;
            if glass && lit {
                out[i..i + 3].copy_from_slice(&[255, 196, 110]);
            }
            out[i + 3] = 255;
        }
    }
    mip_chain(out, s)
}

/// Ajoute à une image RGBA carrée `size` × `size` (côté en puissance de 2) ses niveaux de
/// mipmap à la suite (moyenne 2 × 2), jusqu'à 1 × 1. Renvoie `(données, nombre de niveaux)`.
pub fn mip_chain(mut level: Vec<u8>, size: usize) -> (Vec<u8>, u32) {
    let mut data = level.clone();
    let (mut size, mut levels) = (size, 1);
    while size > 1 {
        let half = size / 2;
        let mut next = Vec::with_capacity(half * half * 4);
        for y in 0..half {
            for x in 0..half {
                for ch in 0..4 {
                    let at = |dx, dy| level[((2 * y + dy) * size + 2 * x + dx) * 4 + ch] as u32;
                    next.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
                }
            }
        }
        data.extend_from_slice(&next);
        level = next;
        size = half;
        levels += 1;
    }
    (data, levels)
}

type Rgb = [f32; 3];

/// Pierre blonde presque blanche : la teinte du bâtiment (couleur de sommet) la colore.
const STONE: Rgb = [0.96, 0.93, 0.86];
const STONE_LIGHT: Rgb = [1.0, 0.98, 0.93];
const JOINT: Rgb = [0.82, 0.78, 0.70];
const GLASS: Rgb = [0.13, 0.16, 0.20];
const FRAME: Rgb = [0.90, 0.90, 0.86];
const SHUTTER: Rgb = [0.45, 0.56, 0.58];
const WOOD: Rgb = [0.38, 0.24, 0.15];
const COCHERE: Rgb = [0.22, 0.32, 0.27];
const SIGN: Rgb = [0.30, 0.10, 0.10];

fn inside(x: f32, y: f32, x0: f32, x1: f32, y0: f32, y1: f32) -> bool {
    (x0..x1).contains(&x) && (y0..y1).contains(&y)
}

/// Pierre de taille : joints horizontaux tous les `course` m, verticaux décalés d'une assise sur deux.
fn stone(x: f32, y: f32, course: f32) -> Rgb {
    let row = (y / course).floor();
    let block = (x / 1.0 + 0.5 * (row % 2.0)).fract();
    if (y / course).fract() < 0.04 || block < 0.03 {
        JOINT
    } else {
        STONE
    }
}

/// Rez-de-chaussée : 0 porte, 1 vitrine, 2 porte cochère, 3 boutique avec porte vitrée.
fn ground_cell(cell: usize, x: f32, y: f32) -> Rgb {
    match cell {
        0 => {
            if inside(x, y, 1.45, 2.55, 0.0, 2.55) {
                if !inside(x, y, 1.55, 2.45, 0.0, 2.45) {
                    FRAME
                } else if y > 2.0 {
                    GLASS // imposte vitrée
                } else if (x - 2.0).abs() < 0.02 || inside(x, y, 1.7, 2.3, 0.5, 1.7) {
                    [WOOD[0] * 0.8, WOOD[1] * 0.8, WOOD[2] * 0.8]
                } else {
                    WOOD
                }
            } else {
                stone(x, y, 0.5)
            }
        }
        1 | 3 => {
            let sign = if cell == 1 { SIGN } else { [0.12, 0.22, 0.35] };
            if inside(x, y, 0.35, 3.65, 2.5, 2.85) {
                sign
            } else if inside(x, y, 0.35, 3.65, 0.25, 2.45) {
                let door = cell == 3 && inside(x, y, 1.6, 2.4, 0.25, 2.45);
                let door_frame = door && ((x - 1.6).abs() < 0.08 || (x - 2.4).abs() < 0.08);
                if !inside(x, y, 0.45, 3.55, 0.35, 2.35) || door_frame || (door && y < 0.4) {
                    FRAME
                } else {
                    GLASS
                }
            } else {
                stone(x, y, 0.5)
            }
        }
        _ => {
            // Porte cochère à arc : rectangle surmonté d'un demi-cercle.
            let (cx, r) = (2.0, 1.25);
            let in_arch = |rr: f32| y < 1.55 || (x - cx).hypot(y - 1.55) < rr;
            if (x - cx).abs() < r + 0.15 && in_arch(r + 0.15) && !((x - cx).abs() < r && in_arch(r))
            {
                STONE_LIGHT
            } else if (x - cx).abs() < r && in_arch(r) {
                let plank = ((x - cx + r) / 0.18).fract() < 0.12;
                if plank || (x - cx).abs() < 0.03 {
                    [COCHERE[0] * 0.7, COCHERE[1] * 0.7, COCHERE[2] * 0.7]
                } else {
                    COCHERE
                }
            } else {
                stone(x, y, 0.5)
            }
        }
    }
}

/// Étage : fenêtre haute au centre, volets ouverts (fermés dans la cellule 2), appui de pierre.
fn upper_cell(cell: usize, x: f32, y: f32) -> Rgb {
    let (wx0, wx1, wy0, wy1) = (1.45, 2.55, 0.75, 2.55);
    if y < 0.12 {
        return STONE_LIGHT; // bandeau d'étage
    }
    if inside(x, y, wx0 - 0.15, wx1 + 0.15, wy0 - 0.12, wy0) {
        return STONE_LIGHT; // appui
    }
    let closed = cell == 2;
    let shutter = || {
        // Lames horizontales des persiennes.
        if ((y - wy0) / 0.08).fract() < 0.25 {
            [SHUTTER[0] * 0.8, SHUTTER[1] * 0.8, SHUTTER[2] * 0.8]
        } else {
            SHUTTER
        }
    };
    if inside(x, y, wx0, wx1, wy0, wy1) {
        if closed {
            return if (x - 2.0).abs() < 0.02 {
                JOINT
            } else {
                shutter()
            };
        }
        let mullion = (x - 2.0).abs() < 0.03 || ((y - wy0) / 0.6).fract() < 0.05;
        if !inside(x, y, wx0 + 0.07, wx1 - 0.07, wy0, wy1 - 0.07) || mullion {
            return FRAME;
        }
        // Haut de la baie dans l'ombre de l'embrasure.
        return if y > wy1 - 0.25 {
            [GLASS[0] * 0.6, GLASS[1] * 0.6, GLASS[2] * 0.6]
        } else {
            GLASS
        };
    }
    if !closed
        && (inside(x, y, wx0 - 0.55, wx0, wy0, wy1) || inside(x, y, wx1, wx1 + 0.55, wy0, wy1))
    {
        return shutter();
    }
    if inside(x, y, wx0 - 0.15, wx1 + 0.15, wy1, wy1 + 0.2) {
        return STONE_LIGHT; // linteau
    }
    stone(x, y, 0.4)
}

/// Bruit de valeur dans [0, 1] par pixel (grain de la pierre).
fn noise(x: u32, y: u32) -> f32 {
    let mut h = x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    (h >> 8) as f32 / (1u32 << 24) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pente de v par mètre : la même partout (pas d'étirement vertical).
    const DV_DY: f32 = -0.5 / STOREY_H;

    #[test]
    fn bands_cover_the_wall_without_stretch() {
        for h in [0.5, 2.0, 3.0, 6.9, 8.9, 15.0] {
            let b = facade_bands(h);
            assert_eq!(b[0].y0, 0.0);
            assert!((b.last().map(|b| b.y1).unwrap_or(0.0) - h).abs() < 1e-5);
            for w in b.windows(2) {
                assert_eq!(w[0].y1, w[1].y0, "trou entre deux bandes (h = {h})");
            }
            for band in b.iter().filter(|b| !b.cornice) {
                assert!(band.y1 - band.y0 <= STOREY_H + 1e-5);
                let slope = (band.v1 - band.v0) / (band.y1 - band.y0);
                assert!((slope - DV_DY).abs() < 1e-5, "v étiré (h = {h})");
            }
        }
    }

    #[test]
    fn ground_floor_on_first_row_upper_floors_on_second() {
        let b = facade_bands(8.9);
        assert_eq!(b.len(), 4); // 0-3, 3-6, 6-8.55, corniche
        assert_eq!((b[0].v0, b[0].v1), (0.5, 0.0));
        for band in &b[1..3] {
            assert!(band.v0 <= 1.0 && band.v1 >= 0.5);
        }
        assert!(b[3].cornice && (b[3].y1 - b[3].y0 - CORNICE_H).abs() < 1e-5);
    }

    #[test]
    fn u_is_one_cell_per_bay_whatever_the_wall() {
        // 4 m = une cellule = 1 / ATLAS_COLS de la texture, sur un mur de 1 m comme de 37 m.
        let cell = 1.0 / ATLAS_COLS as f32;
        assert!((facade_u(4.0, 0.0) - cell).abs() < 1e-6);
        assert!((facade_u(1.0, 0.0) - cell / 4.0).abs() < 1e-6);
        assert!((facade_u(37.0, 2.0) - facade_u(33.0, 2.0) - cell).abs() < 1e-5);
        assert!((facade_u(0.0, 1.0) - cell).abs() < 1e-6);
    }

    #[test]
    fn hash_is_stable_and_spread() {
        assert_eq!(building_hash("BATIMENT0001"), building_hash("BATIMENT0001"));
        let tints: std::collections::HashSet<u64> = (0..50)
            .map(|i| building_hash(&format!("BATIMENT{i:04}")) % 5)
            .collect();
        assert_eq!(tints.len(), 5);
    }

    #[test]
    fn emissive_atlas_lights_some_windows_only() {
        let (data, levels) = emissive_atlas();
        assert_eq!(levels, 12);
        let s = ATLAS_SIZE as usize;
        let lit = data[..s * s * 4].chunks(4).filter(|p| p[0] > 200).count();
        assert!(lit > 24_000 && lit < s * s / 4, "{lit} px allumés");
        // Pierre claire de la façade : jamais émissive.
        let stone = (256, 1024 + 20);
        assert_eq!(data[(stone.1 * s + stone.0) * 4], 0);
    }

    #[test]
    fn mip_chain_averages_2x2() {
        // 2 × 2 : noir, blanc, blanc, noir → niveau 1 gris moyen.
        let px = |v: u8| [v, v, v, 255];
        let level: Vec<u8> = [0, 255, 255, 0].into_iter().flat_map(px).collect();
        let (data, levels) = mip_chain(level, 2);
        assert_eq!(levels, 2);
        assert_eq!(&data[16..], &[128, 128, 128, 255]);
    }

    #[test]
    fn atlas_has_full_mip_chain() {
        let (data, levels) = facade_atlas();
        assert_eq!(levels, ATLAS_SIZE.ilog2() + 1); // jusqu'à 1 × 1
        let expected: usize = (0..levels)
            .map(|l| ((ATLAS_SIZE >> l) as usize).pow(2) * 4)
            .sum();
        assert_eq!(data.len(), expected);
        // Fenêtre d'étage sombre, pierre claire au-dessus.
        let px = |x: usize, y: usize| data[(y * ATLAS_SIZE as usize + x) * 4];
        assert!(
            px(200, 1024 + 640) < 80,
            "vitre attendue au centre d'une cellule d'étage"
        );
        assert!(
            px(256, 1024 + 20) > 200,
            "pierre attendue en haut d'une cellule d'étage"
        );
    }

    fn style(shutter: f32, balcony: f32, recessed: f32) -> mapgen::city::FacadeStyle {
        mapgen::city::FacadeStyle {
            shutter_share: shutter,
            shutter_colors: vec![[0.5; 3]; 3],
            balcony_share: balcony,
            recessed_shop_share: recessed,
            ..Default::default()
        }
    }

    fn ids() -> impl Iterator<Item = u64> {
        (0..4000).map(|i| building_hash(&format!("BATIMENT{i:07}")))
    }

    #[test]
    fn style_shares_are_respected_and_independent() {
        let s = style(0.65, 0.2, 0.4);
        let all: Vec<_> = ids().map(|h| style_for(h, &s)).collect();
        let share = |f: &dyn Fn(&BuildingStyle) -> bool| {
            all.iter().filter(|b| f(b)).count() as f32 / all.len() as f32
        };
        assert!((share(&|b| b.shutters.is_some()) - 0.65).abs() < 0.04);
        assert!((share(&|b| b.balcony) - 0.2).abs() < 0.04);
        assert!((share(&|b| b.recessed) - 0.4).abs() < 0.04);
        // Indépendance : parmi les bâtiments à balcon, la part de volets reste la même.
        let with_balcony: Vec<_> = all.iter().filter(|b| b.balcony).collect();
        let part = with_balcony.iter().filter(|b| b.shutters.is_some()).count() as f32
            / with_balcony.len() as f32;
        assert!((part - 0.65).abs() < 0.08, "{part}");
        // Les trois couleurs de volets sont toutes utilisées.
        let colors: std::collections::HashSet<_> = all.iter().filter_map(|b| b.shutters).collect();
        assert_eq!(colors.len(), 3);
    }

    #[test]
    fn style_is_stable_and_follows_the_profile() {
        let s = style(0.5, 0.5, 0.5);
        for h in ids().take(50) {
            assert_eq!(style_for(h, &s), style_for(h, &s));
        }
        // Parts à 0 : rien. Parts à 1 : tout.
        let none = style(0.0, 0.0, 0.0);
        assert!(ids().all(|h| style_for(h, &none)
            == BuildingStyle {
                shutters: None,
                balcony: false,
                recessed: false
            }));
        let all = style(1.0, 1.0, 1.0);
        assert!(ids().all(|h| {
            let b = style_for(h, &all);
            b.shutters.is_some() && b.balcony && b.recessed
        }));
        // Sans couleur de volet, pas de volets même avec une part de 1.
        let bare = mapgen::city::FacadeStyle {
            shutter_share: 1.0,
            ..Default::default()
        };
        assert!(ids().all(|h| style_for(h, &bare).shutters.is_none()));
    }

    #[test]
    fn style_alpha_is_decoded_by_the_shader_formula() {
        // Le shader lit L = round((1 - alpha) * 8) : 1 sans volets, 2 à 5 avec.
        let level = |s: Option<usize>| ((1.0 - style_alpha(s)) * 8.0).round() as i32;
        assert_eq!(level(None), 1);
        assert_eq!(level(Some(0)), 2);
        assert_eq!(level(Some(3)), 5);
        assert!(style_alpha(Some(3)) < 1.0 && style_alpha(None) < 1.0);
    }

    #[test]
    fn balconies_sit_at_window_centres_and_skip_closed_bays() {
        for offset in [0.0, 1.0, 2.0, 3.0] {
            let bays = balcony_bays(30.0, offset);
            assert!(!bays.is_empty());
            for a in bays {
                assert!((BALCONY_MARGIN..=30.0 - BALCONY_MARGIN).contains(&a));
                // Centre de fenêtre : milieu de cellule, jamais la cellule 2 (volets fermés).
                let cell_pos = a / BAY_W + offset;
                assert!((cell_pos.fract() - 0.5).abs() < 1e-4, "{a}");
                assert_ne!((cell_pos.floor() as i32).rem_euclid(ATLAS_COLS as i32), 2);
            }
        }
        assert!(balcony_bays(2.0, 0.0).is_empty(), "mur trop court");
    }
}
