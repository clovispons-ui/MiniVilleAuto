//! Où poser les pièces du kit de façade (`kit.rs`), sans Bevy.
//!
//! Blender ne modélise que ce qui se répète : un encadrement de fenêtre, un garde-corps, une
//! console… Ce module parcourt chaque mur et note où va chaque pièce, à quelle échelle et de quelle
//! teinte. Les notes sont rangées par cases de `CELL` m ; `kit.rs` ne pose que les cases proches de
//! la caméra. Au-delà, le shader `facade.wesl` dessine les mêmes éléments à plat.

use std::collections::HashMap;

use super::balcony;
use super::facade::{UPPER_BAY_W, grand_bands, upper_bays};
use super::mansard::{
    BALCONY_MIN_WALL, BALCONY_OUT, SLAB, long_balcony_floors, long_balcony_top, rail_spans,
};
use super::relief::{Wall, bays};

/// Côté d'une case (m). Le même nombre est dans `facade.wesl` (`KIT_CELL`).
pub const CELL: f32 = 25.0;
/// Hauteur de caméra (m) à partir de laquelle on s'éloigne vraiment des façades (`KIT_TOP` du shader).
const TOP: f32 = 20.0;
/// Garde-corps du kit : bas et hauteur du fer, demi-largeur (m), comme dans `blender_kit.py`.
const RAIL_BASE: f32 = 0.27;
const RAIL_H: f32 = 0.89;
const RAIL_HALF_W: f32 = 0.60;
/// Saillie du garde-corps d'une fenêtre dans son propre repère (m).
const RAIL_OUT: f32 = 0.10;
/// Dessus des modillons, sous le haut du mur (m) : il entre dans la moulure de la corniche.
const MODILLION_DROP: f32 = 0.33;
/// Dessus d'une console, sous le dessous de la dalle (m) : il entre un peu dans la pierre.
const CONSOLE_DROP: f32 = 0.03;
/// Consoles de balcon : retrait des deux du bout (m).
const CONSOLE_MARGIN: f32 = 0.42;
/// Dernier étage qui a une corniche de fenêtre (les étages nobles).
const HOOD_LAST_FLOOR: usize = 3;

/// Les pièces modélisées, dans l'ordre des maillages de `facade.glb` (alphabétique).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Piece {
    BalconyConsole,
    LongRail,
    Modillions,
    Rail,
    WindowArch,
    WindowHood,
    WindowPlain,
    WindowTriangle,
}

impl Piece {
    pub const ALL: [Piece; 8] = [
        Piece::BalconyConsole,
        Piece::LongRail,
        Piece::Modillions,
        Piece::Rail,
        Piece::WindowArch,
        Piece::WindowHood,
        Piece::WindowPlain,
        Piece::WindowTriangle,
    ];

    /// Numéro du maillage dans le fichier : chaque pièce y est suivie de sa version allégée.
    pub fn mesh(self, far: bool) -> usize {
        2 * self as usize + usize::from(far)
    }
}

/// Une pièce à poser.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub piece: Piece,
    pub pos: [f32; 3],
    /// Axe X de la pièce, à plat (l'axe Z, vers la rue, s'en déduit).
    pub along: [f32; 2],
    pub scale: [f32; 3],
    /// Teinte de la pierre, sRGB sur 24 bits (lue par `kit.wesl`).
    pub tag: u32,
}

pub type Cell = (i32, i32);

/// Pièces rangées par case.
#[derive(Default)]
pub struct Spots(pub HashMap<Cell, Vec<Spot>>);

impl Spots {
    fn add(&mut self, spot: Spot) {
        let cell = cell_of([spot.pos[0], spot.pos[2]]);
        self.0.entry(cell).or_default().push(spot);
    }

    pub fn len(&self) -> usize {
        self.0.values().map(Vec::len).sum()
    }
}

pub fn cell_of(p: [f32; 2]) -> Cell {
    ((p[0] / CELL).floor() as i32, (p[1] / CELL).floor() as i32)
}

/// La case est-elle garnie, vue de `eye` ? Même règle dans `facade.wesl` (`kit_here`) : c'est elle
/// qui décide si le shader dessine encore le garde-corps à plat.
pub fn shown(cell: Cell, eye: [f32; 3], reach: f32) -> bool {
    let c = |i: i32| (i as f32 + 0.5) * CELL;
    let flat = (c(cell.0) - eye[0]).hypot(c(cell.1) - eye[2]);
    flat.hypot((eye[1] - TOP).max(0.0)) < reach
}

/// Teinte linéaire en étiquette sRGB de 24 bits.
pub fn tag(linear: [f32; 4]) -> u32 {
    let byte = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        let s = if c <= 0.003_130_8 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        (s * 255.0).round() as u32
    };
    byte(linear[0]) | byte(linear[1]) << 8 | byte(linear[2]) << 16
}

/// Un anneau de murs à habiller.
pub struct Front<'a> {
    pub ring: &'a [[f32; 2]],
    /// Arêtes mitoyennes : rien n'y est posé.
    pub party: &'a [bool],
    pub wall_h: f32,
    /// Hash du bâtiment : choisit ses frontons.
    pub hash: u64,
    /// Le bâtiment a des balcons filants sur ce contour.
    pub balconies: bool,
    /// Il a une corniche de toit.
    pub cornice: bool,
    /// Teinte linéaire de ses moulures.
    pub trim: [f32; 4],
}

/// Encadrement d'une fenêtre. Sous un balcon filant, rien ne dépasse ; le balcon de l'étage noble
/// porte les frontons, choisis par bâtiment.
fn window(storey: usize, travee: usize, floors: &[usize], hash: u64) -> Piece {
    if storey > HOOD_LAST_FLOOR || floors.contains(&(storey + 1)) {
        return Piece::WindowPlain;
    }
    if storey != 2 {
        return Piece::WindowHood;
    }
    match (hash >> 40) % 4 {
        0 => Piece::WindowTriangle,
        1 => Piece::WindowArch,
        // Frontons alternés, comme au Louvre.
        2 if travee.is_multiple_of(2) => Piece::WindowTriangle,
        2 => Piece::WindowArch,
        _ => Piece::WindowHood,
    }
}

/// Note toutes les pièces d'un anneau de murs.
pub fn dress(spots: &mut Spots, f: &Front) {
    let tag = tag(f.trim);
    let floors = if f.balconies {
        long_balcony_floors(f.wall_h)
    } else {
        Vec::new()
    };
    let bands = grand_bands(f.wall_h);
    let has_balcony =
        |w: &Wall, storey: usize| w.len >= BALCONY_MIN_WALL && floors.contains(&storey);

    for (i, bay) in bays(f.ring, f.wall_h, f.party).iter().enumerate() {
        let Some(w) = Wall::of(f.ring, bay.edge) else {
            continue;
        };
        let local: &[usize] = if w.len >= BALCONY_MIN_WALL {
            &floors
        } else {
            &[]
        };
        let mut put = |piece| {
            spots.add(Spot {
                piece,
                pos: w.at(bay.centre, 0.0, bay.y0),
                along: w.dir,
                scale: [bay.kx, bay.ky, 1.0],
                tag,
            });
        };
        put(window(bay.storey, i, local, f.hash));
        if !has_balcony(&w, bay.storey) {
            put(Piece::Rail);
        }
    }

    for i in 0..f.ring.len() {
        let Some(w) = Wall::of(f.ring, i) else {
            continue;
        };
        if f.party.get(i).copied().unwrap_or(false) {
            continue;
        }
        let n = upper_bays(w.len);
        if f.cornice && n > 0 {
            let bay_w = w.len / n as f32;
            for k in 0..n {
                spots.add(Spot {
                    piece: Piece::Modillions,
                    pos: w.at((k as f32 + 0.5) * bay_w, 0.0, f.wall_h - MODILLION_DROP),
                    along: w.dir,
                    scale: [bay_w / UPPER_BAY_W, 1.0, 1.0],
                    tag,
                });
            }
        }
        if w.len < BALCONY_MIN_WALL {
            continue;
        }
        for &floor in &floors {
            long_balcony(spots, &w, long_balcony_top(&bands, floor), n, tag);
        }
    }
}

/// Garde-corps et consoles d'un balcon filant dont le dessus de dalle est à la hauteur `top`.
fn long_balcony(spots: &mut Spots, w: &Wall, top: f32, bays: usize, tag: u32) {
    let ky = balcony::RAIL_H / RAIL_H;
    let y = top - RAIL_BASE * ky;
    let r = BALCONY_OUT - 0.05;
    let spans = rail_spans(w.len);
    for &(centre, width) in &spans {
        spots.add(Spot {
            piece: Piece::LongRail,
            pos: w.at(centre, r, y),
            along: w.dir,
            scale: [width / UPPER_BAY_W, ky, 1.0],
            tag,
        });
    }
    // Retours au mur, aux deux bouts : un garde-corps de fenêtre, tourné d'un quart de tour.
    let ends = [
        (spans.first().map(|s| s.0 - s.1 / 2.0 + RAIL_OUT), 1.0),
        (spans.last().map(|s| s.0 + s.1 / 2.0 - RAIL_OUT), -1.0),
    ];
    for (s, sign) in ends {
        let Some(s) = s else { continue };
        spots.add(Spot {
            piece: Piece::Rail,
            pos: w.at(s, r / 2.0, y),
            along: [w.n[0] * sign, w.n[1] * sign],
            scale: [r / (2.0 * RAIL_HALF_W), ky, 1.0],
            tag,
        });
    }
    let bay_w = w.len / bays.max(1) as f32;
    for k in 0..=bays {
        spots.add(Spot {
            piece: Piece::BalconyConsole,
            pos: w.at(
                (k as f32 * bay_w).clamp(CONSOLE_MARGIN, w.len - CONSOLE_MARGIN),
                0.0,
                top - SLAB - CONSOLE_DROP,
            ),
            along: w.dir,
            scale: [1.0; 3],
            tag,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un mur de 13,5 m le long de +x (5 travées de 2,7 m), face sortante vers +z.
    fn ring() -> Vec<[f32; 2]> {
        vec![[0.0, 0.0], [13.5, 0.0], [13.5, -10.0], [0.0, -10.0]]
    }

    fn spots(balconies: bool, hash: u64) -> Vec<Spot> {
        let mut s = Spots::default();
        dress(
            &mut s,
            &Front {
                ring: &ring(),
                party: &[false, true, true, true],
                wall_h: 18.0,
                hash,
                balconies,
                cornice: true,
                trim: [0.5, 0.4, 0.3, 1.0],
            },
        );
        s.0.into_values().flatten().collect()
    }

    fn count(s: &[Spot], pick: impl Fn(Piece) -> bool) -> usize {
        s.iter().filter(|s| pick(s.piece)).count()
    }

    fn is_window(p: Piece) -> bool {
        matches!(
            p,
            Piece::WindowArch | Piece::WindowHood | Piece::WindowPlain | Piece::WindowTriangle
        )
    }

    #[test]
    fn every_window_gets_a_frame_and_a_rail() {
        let s = spots(false, 0);
        let storeys = grand_bands(18.0).iter().filter(|b| !b.cornice).count() - 1;
        assert_eq!(count(&s, is_window), 5 * storeys);
        assert_eq!(count(&s, |p| p == Piece::Rail), 5 * storeys);
        assert_eq!(count(&s, |p| p == Piece::Modillions), 5);
        assert_eq!(count(&s, |p| p == Piece::LongRail), 0);
        // Tout est sur le mur de rue, tourné vers la rue : rien sur les murs mitoyens.
        assert!(s.iter().all(|s| s.pos[2] == 0.0 && s.along == [1.0, 0.0]));
        assert!(s.iter().all(|s| s.pos[0] > 0.0 && s.pos[0] < 13.5));
    }

    #[test]
    fn long_balconies_replace_window_rails() {
        let (without, with) = (spots(false, 3), spots(true, 3));
        let floors = long_balcony_floors(18.0).len();
        assert!(floors >= 1);
        assert_eq!(count(&with, is_window), count(&without, is_window));
        // Cinq garde-corps de fenêtre en moins par étage, deux retours au mur en plus.
        assert_eq!(
            count(&with, |p| p == Piece::Rail) + 5 * floors,
            count(&without, |p| p == Piece::Rail) + 2 * floors
        );
        let rails: Vec<_> = with.iter().filter(|s| s.piece == Piece::LongRail).collect();
        assert_eq!(rails.len(), rail_spans(13.5).len() * floors);
        assert!(rails.iter().all(|s| s.pos[2] > 0.5), "devant le mur");
        assert_eq!(count(&with, |p| p == Piece::BalconyConsole), 6 * floors);
    }

    #[test]
    fn nothing_sticks_out_under_a_long_balcony() {
        for hash in [0, 1 << 40, 2 << 40, 3 << 40] {
            assert_eq!(window(1, 0, &[2], hash), Piece::WindowPlain);
            assert_eq!(window(1, 0, &[], hash), Piece::WindowHood);
            assert_eq!(window(5, 0, &[], hash), Piece::WindowPlain);
        }
        assert_eq!(window(2, 0, &[2], 2 << 40), Piece::WindowTriangle);
        assert_eq!(window(2, 1, &[2], 2 << 40), Piece::WindowArch);
    }

    #[test]
    fn pieces_follow_the_order_of_the_blender_file() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/models/kit/facade.glb"
        );
        let glb = std::fs::read(path).expect("kit de façade");
        let len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let json: serde_json::Value = serde_json::from_slice(&glb[20..20 + len]).unwrap();
        let names: Vec<&str> = json["meshes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["name"].as_str().unwrap())
            .collect();
        assert_eq!(names.len(), 2 * Piece::ALL.len());
        for p in Piece::ALL {
            // `WindowHood` → `window_hood`.
            let snake = format!("{p:?}")
                .chars()
                .enumerate()
                .fold(String::new(), |s, (i, c)| {
                    let gap = if i > 0 && c.is_uppercase() { "_" } else { "" };
                    s + gap + &c.to_lowercase().to_string()
                });
            assert_eq!(names[p.mesh(false)], snake);
            assert_eq!(names[p.mesh(true)], format!("{snake}_far"));
        }
    }

    #[test]
    fn cells_appear_around_the_eye() {
        assert_eq!(cell_of([-0.1, 25.0]), (-1, 1));
        let eye = [12.5, 1.8, 12.5];
        assert!(shown((0, 0), eye, 1.0));
        assert!(shown((2, 0), eye, 55.0));
        assert!(!shown((3, 0), eye, 55.0));
        assert!(!shown((0, 0), eye, 0.0), "portée nulle : aucune");
        assert!(!shown((0, 0), [12.5, 90.0, 12.5], 55.0), "vu d'avion");
    }

    #[test]
    fn tints_are_stored_as_srgb() {
        assert_eq!(tag([0.0, 0.0, 0.0, 1.0]), 0);
        assert_eq!(tag([1.0, 1.0, 1.0, 1.0]), 0xff_ffff);
        assert_eq!(tag([1.0, 0.0, 0.0, 0.0]), 0xff, "le rouge en bas");
        assert_eq!(tag([0.214, 0.0, 0.0, 1.0]), 127);
    }
}
