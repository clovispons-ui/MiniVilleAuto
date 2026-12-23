//! Plaques d'immatriculation inventées : une image de 16 plaques « AB-123-CD » entre deux bandes
//! bleues, dessinée par le code. Le tirage est fixe : les mêmes plaques à chaque lancement.

use crate::core::XorShift64;
use crate::map::mip_chain;
use crate::map::shops::{ATLAS_SIZE, Canvas};

pub const COUNT: usize = 16;
/// Taille d'une plaque dans l'image (px) : le rapport de 52 × 11 cm.
const SIZE: (usize, usize) = (256, 54);

/// Place de la plaque `i` dans l'image : `[u, v, largeur, hauteur]`.
pub fn cell(i: usize) -> [f32; 4] {
    let s = ATLAS_SIZE as f32;
    let (x, y) = ((i % 2) * SIZE.0, (i / 2) * SIZE.1);
    [
        x as f32 / s,
        y as f32 / s,
        SIZE.0 as f32 / s,
        SIZE.1 as f32 / s,
    ]
}

/// Les numéros, tirés une fois pour toutes. Ni I, ni O, ni U : on les confond.
fn numbers() -> Vec<String> {
    const LETTERS: &[u8] = b"ABCDEFGHJKLMNPQRSTVWXYZ";
    let mut rng = XorShift64::new(0x504C_4154);
    let mut pick = |n: usize| (rng.next_f32() * n as f32) as usize % n;
    (0..COUNT)
        .map(|_| {
            let mut pair = || {
                (0..2)
                    .map(|_| char::from(LETTERS[pick(LETTERS.len())]))
                    .collect::<String>()
            };
            let (a, b) = (pair(), pair());
            format!("{a}-{:03}-{b}", 1 + pick(999))
        })
        .collect()
}

/// L'image des plaques et ses mipmaps : `(données, nombre de niveaux)`.
pub fn atlas() -> (Vec<u8>, u32) {
    let mut c = Canvas::new();
    let (w, h) = (SIZE.0 as i32, SIZE.1 as i32);
    for (i, number) in numbers().iter().enumerate() {
        let (x, y) = ((i % 2) as i32 * w, (i / 2) as i32 * h);
        c.rect(x, y, w, h, [40, 42, 46]);
        c.rect(x + 2, y + 2, w - 4, h - 4, [238, 238, 232]);
        for band in [x + 2, x + w - 20] {
            c.rect(band, y + 2, 18, h - 4, [18, 52, 142]);
        }
        // le tiret prend moins de place qu'une lettre
        let step = |ch: char| if ch == '-' { 18 } else { 24 };
        let wide = number.chars().map(step).sum::<i32>() - 4;
        let mut pen = x + (w - wide) / 2;
        for ch in number.chars() {
            let nudge = if ch == '-' { 3 } else { 0 };
            c.text(
                pen - nudge,
                y + (h - 28) / 2,
                &ch.to_string(),
                4,
                [18, 18, 22],
            );
            pen += step(ch);
        }
    }
    mip_chain(c.px, ATLAS_SIZE as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plates_are_distinct_and_fit_the_image() {
        let all = numbers();
        let set: std::collections::HashSet<_> = all.iter().collect();
        assert_eq!(set.len(), COUNT);
        assert!(all.iter().all(|n| n.len() == 9), "{all:?}");
        for i in 0..COUNT {
            let [u, v, w, h] = cell(i);
            assert!(u + w <= 1.0 && v + h <= 1.0, "plaque {i}");
        }
        let (data, levels) = atlas();
        assert_eq!(levels, 10);
        assert!(data.len() > (ATLAS_SIZE * ATLAS_SIZE * 4) as usize);
    }
}
