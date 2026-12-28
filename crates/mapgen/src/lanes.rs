//! Disposition des voies d'une rue : combien par sens, et où. Une seule règle pour tout le jeu :
//! le trafic y roule (`traffic`), le marquage les sépare (`map::roads`) et le stationnement leur
//! laisse la place (`parking`).
//!
//! Les décalages se comptent depuis l'axe de la rue, positifs à droite du sens de marche.

use crate::parking::{MIN_WIDTH, PARKING_CLASSES};

/// Une voie fait au moins cette largeur (m) ; au-delà de `LANE_MAX`, elle ne s'élargit plus.
pub const LANE_MIN: f32 = 2.7;
pub const LANE_MAX: f32 = 3.5;
/// Au plus autant de voies par sens.
pub const MAX_LANES: usize = 4;
/// Marge (m) gardée le long de chaque trottoir.
const CURB_MARGIN: f32 = 0.15;
/// Rangée de stationnement, du trottoir au flanc des voitures garées, marge comprise (m).
pub const PARKING_ROW: f32 = 2.2;
/// Une rue à double sens n'a de stationnement que si elle est au moins aussi large (m) : sinon
/// deux voitures ne se croiseraient plus à côté des voitures garées.
pub const TWO_WAY_PARKING_MIN: f32 = 9.5;

/// Se gare-t-on dans cette rue ?
pub fn parks(class: &str, width: f32, oneway: bool) -> bool {
    let wide_enough = if oneway {
        MIN_WIDTH
    } else {
        TWO_WAY_PARKING_MIN
    };
    PARKING_CLASSES.contains(&class) && width >= wide_enough
}

/// Les voies d'un sens de circulation, de gauche à droite.
#[derive(Debug, Clone, PartialEq)]
pub struct Lanes {
    /// Milieu de chaque voie.
    pub offsets: Vec<f32>,
    /// Largeur d'une voie (m).
    pub width: f32,
}

impl Lanes {
    /// Les séparations entre deux voies voisines de même sens.
    pub fn dividers(&self) -> impl Iterator<Item = f32> + '_ {
        self.offsets.windows(2).map(|w| (w[0] + w[1]) / 2.0)
    }
}

/// Voies d'un sens d'une rue de largeur `width`. `parked` : des voitures y sont garées (à droite
/// seulement dans une rue à sens unique, des deux côtés sinon).
pub fn lanes(width: f32, oneway: bool, parked: bool) -> Lanes {
    let row = if parked { PARKING_ROW } else { CURB_MARGIN };
    let right = width / 2.0 - row;
    let left = if oneway {
        CURB_MARGIN - width / 2.0
    } else {
        0.0
    };
    let room = (right - left).max(0.0);
    let n = ((room / LANE_MIN) as usize).clamp(1, MAX_LANES);
    let lane = (room / n as f32).min(LANE_MAX);
    // Une chaussée plus large que ses voies : elles se serrent contre l'axe à double sens, et se
    // centrent à sens unique.
    let start = if oneway {
        (left + right) / 2.0 - lane * n as f32 / 2.0
    } else {
        left
    };
    Lanes {
        offsets: (0..n).map(|k| start + lane * (k as f32 + 0.5)).collect(),
        width: lane,
    }
}

/// Distance (m) entre le nœud d'un carrefour à feux et le milieu des lignes d'arrêt, quand sa rue
/// la plus large fait `widest` mètres.
pub fn stop_line(widest: f32) -> f32 {
    widest / 2.0 + 1.2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_streets_have_several_lanes_each_way() {
        for (width, oneway, n) in [
            (4.0, true, 1),
            (6.0, true, 2),
            (8.0, true, 2),
            (9.0, true, 3),
            (6.0, false, 1),
            (10.0, false, 1),
            (12.0, false, 2),
            (16.0, false, 2),
            (18.0, false, 3),
            (28.0, false, 4),
        ] {
            assert_eq!(
                lanes(width, oneway, false).offsets.len(),
                n,
                "{width} m, sens unique {oneway}"
            );
        }
    }

    /// Les voies tiennent dans la chaussée, ne se chevauchent pas, et celles d'un double sens
    /// restent à droite de l'axe.
    #[test]
    fn lanes_fit_inside_the_carriageway() {
        for oneway in [true, false] {
            for parked in [true, false] {
                for w in 0..60 {
                    let width = 4.0 + w as f32 * 0.5;
                    if parked && !parks("residential", width, oneway) {
                        continue;
                    }
                    let l = lanes(width, oneway, parked);
                    let right = width / 2.0 - if parked { PARKING_ROW } else { 0.0 };
                    let left = if oneway { -width / 2.0 } else { 0.0 };
                    let half = l.width / 2.0;
                    let ctx = format!("{width} m, sens unique {oneway}, garées {parked} : {l:?}");
                    assert!(l.offsets[0] - half >= left - 1e-4, "{ctx}");
                    assert!(l.offsets.last().unwrap() + half <= right + 1e-4, "{ctx}");
                    assert!(l.width >= 1.8, "une voiture tient : {ctx}");
                    assert!(
                        l.offsets.windows(2).all(|p| p[1] - p[0] >= LANE_MIN - 1e-4),
                        "{ctx}"
                    );
                    assert_eq!(l.dividers().count(), l.offsets.len() - 1);
                }
            }
        }
    }

    #[test]
    fn narrow_two_way_streets_have_no_parking() {
        assert!(parks("residential", 6.0, true));
        assert!(
            !parks("residential", 6.0, false),
            "on ne se croiserait plus"
        );
        assert!(parks("tertiary", 10.0, false));
        assert!(!parks("primary", 20.0, false));
    }
}
