//! Parois de quai en pierre de taille : appareil de blocs généré par le code (texture répétée)
//! et salissures de l'eau en couleurs de sommet (pied mouillé et verdi, laisse de crue).
//! Sans système Bevy : un maillage, une image, des tests.

use super::geometry::MeshData;

/// Côté de la texture (px) et ce qu'elle couvre sur le mur (m).
pub const ASHLAR_SIZE: usize = 256;
pub const ASHLAR_SPAN: f32 = 4.0;
/// Hauteur d'une assise (m) et longueurs de bloc, de la plus courte à la plus longue (m).
const COURSE: f32 = 0.5;
const BLOCK: (f32, f32) = (0.7, 1.6);
/// Joint (px) et sa teinte, sur une pierre de 1.
const JOINT_PX: usize = 2;
const JOINT: f32 = 0.55;
/// Teintes multipliées à la couleur du quai : au ras de l'eau, à la laisse, puis pierre propre.
const WET: [f32; 3] = [0.32, 0.35, 0.28];
const DAMP: [f32; 3] = [0.62, 0.62, 0.56];
const CLEAN: [f32; 3] = [1.0, 1.0, 1.0];
/// Hauteurs (m au-dessus de l'eau) de la laisse et du début de la pierre propre.
const DAMP_UP: f32 = 0.9;
const CLEAN_UP: f32 = 2.2;

/// Petit hachage entier : la même assise donne toujours les mêmes blocs.
fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

fn unit(x: u32) -> f32 {
    (hash(x) & 0xffff) as f32 / 65535.0
}

/// Débuts des blocs d'une assise (px), dans `[0, ASHLAR_SIZE)`. Le motif boucle : le dernier
/// bloc continue au début de la ligne suivante de la texture répétée.
fn joints(course: u32) -> Vec<usize> {
    let px = ASHLAR_SIZE as f32 / ASHLAR_SPAN;
    let mut at = unit(course * 31 + 7) * BLOCK.1 * px;
    let mut out = Vec::new();
    let mut k = 0;
    while at < ASHLAR_SIZE as f32 - BLOCK.0 * px * 0.5 {
        out.push(at as usize);
        let len = BLOCK.0 + (BLOCK.1 - BLOCK.0) * unit(course * 977 + k);
        at += len * px;
        k += 1;
    }
    out
}

/// Image de l'appareil (gris, avec ses mipmaps) : blocs de teinte un peu différente, joints
/// sombres, grain fin.
pub fn ashlar_texture() -> (Vec<u8>, u32) {
    let px = ASHLAR_SIZE as f32 / ASHLAR_SPAN;
    let course_px = (COURSE * px) as usize;
    let mut level = Vec::with_capacity(ASHLAR_SIZE * ASHLAR_SIZE * 4);
    let rows: Vec<Vec<usize>> = (0..(ASHLAR_SIZE / course_px) as u32).map(joints).collect();
    for y in 0..ASHLAR_SIZE {
        let course = y / course_px;
        let starts = &rows[course % rows.len()];
        for x in 0..ASHLAR_SIZE {
            // Bloc courant : le dernier début à gauche (ou le dernier de la ligne, qui boucle).
            let block = starts
                .iter()
                .rposition(|&s| s <= x)
                .unwrap_or(starts.len() - 1);
            let joint =
                y % course_px < JOINT_PX || starts.iter().any(|&s| x >= s && x < s + JOINT_PX);
            let tone = 0.86 + 0.14 * unit((course as u32) << 8 | block as u32);
            let grain = 0.05 * unit((y * ASHLAR_SIZE + x) as u32) - 0.025;
            let v = if joint { JOINT } else { tone + grain };
            let b = (v.clamp(0.0, 1.0) * 255.0) as u8;
            level.extend([b, b, b, 255]);
        }
    }
    super::facade::mip_chain(level, ASHLAR_SIZE)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 4] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        1.0,
    ]
}

/// Teinte du mur à `up` mètres au-dessus de l'eau.
fn stain(up: f32) -> [f32; 4] {
    if up < DAMP_UP {
        mix(WET, DAMP, up / DAMP_UP)
    } else {
        mix(DAMP, CLEAN, (up - DAMP_UP) / (CLEAN_UP - DAMP_UP))
    }
}

/// Parois de `ring` entre `water` et `top`, face visible à droite du sens de parcours (comme
/// `add_walls_between`), avec UV (assises horizontales) et salissures.
pub fn add_quay(d: &mut MeshData, ring: &[[f32; 2]], water: f32, top: f32) {
    d.uvs.resize(d.positions.len(), [0.0; 2]);
    d.colors.resize(d.positions.len(), [1.0; 4]);
    // Bandes : eau, laisse, pierre propre, sol (celles qui dépassent le sol sont coupées).
    let mut ys: Vec<f32> = [water, water + DAMP_UP, water + CLEAN_UP, top]
        .into_iter()
        .filter(|y| *y <= top)
        .collect();
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
    let mut u = 0.0f32;
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dz);
        if len < 1e-4 {
            continue;
        }
        let n = [-dz / len, 0.0, dx / len];
        let (u0, u1) = (u / ASHLAR_SPAN, (u + len) / ASHLAR_SPAN);
        for w in ys.windows(2) {
            let (y0, y1) = (w[0], w[1]);
            let (v0, v1) = ((top - y0) / ASHLAR_SPAN, (top - y1) / ASHLAR_SPAN);
            let (c0, c1) = (stain(y0 - water), stain(y1 - water));
            d.push_quad(
                [
                    [a[0], y0, a[1]],
                    [b[0], y0, b[1]],
                    [b[0], y1, b[1]],
                    [a[0], y1, a[1]],
                ],
                [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
                n,
                c0,
            );
            // `push_quad` peint ses quatre sommets d'une couleur : le haut prend la sienne.
            let k = d.colors.len();
            d.colors[k - 2] = c1;
            d.colors[k - 1] = c1;
        }
        u += len;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wall_is_stained_at_the_foot_and_clean_on_top() {
        let mut d = MeshData::default();
        let ring = [[0.0, 0.0], [10.0, 0.0], [10.0, 5.0]];
        add_quay(&mut d, &ring, -6.0, 0.0);
        assert_eq!(d.positions.len(), d.uvs.len());
        assert_eq!(d.positions.len(), d.colors.len());
        // Trois arêtes, trois bandes, quatre sommets par quad.
        assert_eq!(d.positions.len(), 3 * 3 * 4);
        for (p, c) in d.positions.iter().zip(&d.colors) {
            let expected = stain(p[1] + 6.0);
            assert!((c[0] - expected[0]).abs() < 1e-5, "{p:?} {c:?}");
        }
        assert!(stain(0.0)[1] < 0.4 && stain(6.0) == [1.0; 4]);
        // Même orientation que `add_walls_between` : l'arête vers +x regarde +z.
        assert!(d.normals[0][2] > 0.99);
        // Un quai bas (1,5 m) : laisse comprise, pas de bande au-dessus du sol.
        let mut low = MeshData::default();
        add_quay(&mut low, &ring, -1.5, 0.0);
        assert!(low.positions.iter().all(|p| p[1] <= 0.0 && p[1] >= -1.5));
    }

    #[test]
    fn the_stone_pattern_tiles_and_has_joints() {
        let (data, levels) = ashlar_texture();
        assert!(levels > 4);
        let px = |x: usize, y: usize| data[(y * ASHLAR_SIZE + x) * 4];
        // Les joints d'assise sont sombres, la pierre claire.
        assert!(px(100, 0) < 150 && px(100, 10) > 200);
        // Chaque assise a plusieurs blocs, de longueurs plausibles.
        for c in 0..8 {
            let j = joints(c);
            assert!(j.len() >= 2 && j.len() <= 6, "{j:?}");
        }
    }
}
