//! Façades en relief (qualité Cinéma, hors plan 23/12/2026), géométrie pure sans Bevy.
//!
//! Sur un mur haussmannien, le shader `facade.wesl` dessine à plat les fenêtres, les chambranles,
//! les appuis et les bandeaux d'étage. En Cinéma, ces pièces deviennent de la vraie géométrie,
//! posée exactement sur le dessin du shader (mêmes travées, mêmes cotes) :
//! - chaque fenêtre d'étage est un trou de `DEPTH` m dans le mur (`window_recesses`, percé et
//!   garni d'embrasures par `MeshData::add_facade`) ; au fond, un quad porte la fenêtre avec
//!   `v + 2` : le shader sait qu'il est déjà au fond et ne redessine pas l'embrasure ;
//! - chambranle, appui, corniche de fenêtre (trois premiers étages) et bandeau d'étage en saillie ;
//! - garde-corps en fonte devant la baie (`rails`), sauf aux étages des balcons filants.
//!
//! Les cotes sont celles de `upper_storey` dans `facade.wesl`, écrites pour une travée de
//! `UPPER_BAY_W` m et un étage de 3 m, puis mises à l'échelle de la vraie travée et du vrai étage.
//! Toute modification de l'une doit être reportée dans l'autre.

use super::balcony;
use super::facade::{CORNICE_V, UPPER_BAY_W, grand_bands, grand_u, has_grand_storeys, upper_bays};
use super::geometry::{MeshData, Recess};

/// Profondeur des fenêtres creusées (m) : celle de l'embrasure dessinée par le shader.
pub const DEPTH: f32 = 0.24;
/// Hauteur de référence d'un étage dans les cotes du shader (m).
const REF_STOREY: f32 = 3.0;
/// Baie : demi-largeur et hauteurs (bas, haut), en cotes du shader.
const OPEN_HALF_W: f32 = 0.56;
const OPEN_Y: (f32, f32) = (0.26, 2.54);
/// Chambranle : demi-largeur extérieure, haut, saillie (m).
const SURROUND_HALF_W: f32 = 0.73;
const SURROUND_TOP: f32 = 2.72;
const SURROUND_OUT: f32 = 0.04;
/// Appui de fenêtre : demi-largeur, bas (le haut est le bas de la baie), saillie.
const SILL_HALF_W: f32 = 0.70;
const SILL_BOTTOM: f32 = 0.15;
const SILL_OUT: f32 = 0.10;
/// Corniche de fenêtre des étages nobles (étages 1 à `HOOD_LAST_FLOOR`).
const HOOD_HALF_W: f32 = 0.86;
const HOOD_Y: (f32, f32) = (2.73, 2.87);
const HOOD_OUT: f32 = 0.13;
const HOOD_LAST_FLOOR: usize = 3;
/// Bandeau d'étage : hauteur et saillie.
const BAND_H: f32 = 0.13;
const BAND_OUT: f32 = 0.05;
/// Garde-corps devant la baie : demi-largeur, haut, avancée devant le mur.
const RAIL_HALF_W: f32 = 0.60;
const RAIL_TOP: f32 = 1.14;
const RAIL_OUT: f32 = 0.07;

/// u, v des pièces de pierre : le bandeau uni de l'atlas (le shader n'y dessine rien).
const PLAIN_UV: [[f32; 2]; 4] = [[0.0, CORNICE_V]; 4];

/// Un mur droit du contour : début, direction, longueur, face sortante (2D).
#[derive(Clone, Copy)]
struct Wall {
    a: [f32; 2],
    dir: [f32; 2],
    n: [f32; 2],
    len: f32,
}

impl Wall {
    /// Même découpe que `add_facade` : les arêtes de moins de 0,1 mm sont sautées.
    fn of(ring: &[[f32; 2]], i: usize) -> Option<Wall> {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dz);
        (len >= 1e-4).then_some(Wall {
            a,
            dir: [dx / len, dz / len],
            n: [-dz / len, dx / len],
            len,
        })
    }

    fn at(&self, s: f32, out: f32, y: f32) -> [f32; 3] {
        [
            self.a[0] + self.dir[0] * s + self.n[0] * out,
            y,
            self.a[1] + self.dir[1] * s + self.n[1] * out,
        ]
    }

    fn out(&self) -> [f32; 3] {
        [self.n[0], 0.0, self.n[1]]
    }

    fn along(&self, sign: f32) -> [f32; 3] {
        [self.dir[0] * sign, 0.0, self.dir[1] * sign]
    }

    /// Bloc collé au mur, de `s0` à `s1` le long du mur, de `y0` à `y1`, saillie `out` : face
    /// avant, dessus, dessous et deux bouts (le dos est contre le mur).
    fn slab(
        &self,
        d: &mut MeshData,
        (s0, s1): (f32, f32),
        (y0, y1): (f32, f32),
        out: f32,
        c: [f32; 4],
    ) {
        if s1 - s0 < 1e-3 || y1 - y0 < 1e-3 {
            return;
        }
        let at = |s, o, y| self.at(s, o, y);
        let quads = [
            (
                [
                    at(s0, out, y0),
                    at(s1, out, y0),
                    at(s1, out, y1),
                    at(s0, out, y1),
                ],
                self.out(),
            ),
            (
                [
                    at(s0, 0.0, y1),
                    at(s1, 0.0, y1),
                    at(s1, out, y1),
                    at(s0, out, y1),
                ],
                [0.0, 1.0, 0.0],
            ),
            (
                [
                    at(s0, 0.0, y0),
                    at(s1, 0.0, y0),
                    at(s1, out, y0),
                    at(s0, out, y0),
                ],
                [0.0, -1.0, 0.0],
            ),
            (
                [
                    at(s0, 0.0, y0),
                    at(s0, out, y0),
                    at(s0, out, y1),
                    at(s0, 0.0, y1),
                ],
                self.along(-1.0),
            ),
            (
                [
                    at(s1, 0.0, y0),
                    at(s1, out, y0),
                    at(s1, out, y1),
                    at(s1, 0.0, y1),
                ],
                self.along(1.0),
            ),
        ];
        for (q, n) in quads {
            d.push_quad(q, PLAIN_UV, n, c);
        }
    }
}

/// Une fenêtre d'étage : son mur, son étage (indice de `grand_bands`), son centre et sa travée.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Bay {
    edge: usize,
    storey: usize,
    centre: f32,
    /// Échelles du dessin du shader vers le mur : en largeur (travée réelle / `UPPER_BAY_W`) et en
    /// hauteur (étage réel / 3 m).
    kx: f32,
    ky: f32,
    y0: f32,
}

impl Bay {
    fn x(&self, x: f32) -> f32 {
        self.centre + x * self.kx
    }

    fn y(&self, y: f32) -> f32 {
        self.y0 + y * self.ky
    }

    fn opening(&self) -> Recess {
        Recess {
            edge: self.edge,
            s0: self.x(-OPEN_HALF_W),
            s1: self.x(OPEN_HALF_W),
            y0: self.y(OPEN_Y.0),
            y1: self.y(OPEN_Y.1),
            depth: DEPTH,
        }
    }
}

/// Fenêtres d'étage d'un contour (`party[i]` : l'arête `i` est mitoyenne, on n'y perce rien).
fn bays(ring: &[[f32; 2]], height: f32, party: &[bool]) -> Vec<Bay> {
    let mut out = Vec::new();
    if !has_grand_storeys(height) {
        return out;
    }
    let bands = grand_bands(height);
    for i in 0..ring.len() {
        let Some(w) = Wall::of(ring, i) else { continue };
        if party.get(i).copied().unwrap_or(false) {
            continue;
        }
        let n = upper_bays(w.len);
        if n == 0 {
            continue;
        }
        let bay_w = w.len / n as f32;
        for (storey, band) in bands.iter().enumerate().skip(1) {
            if band.cornice {
                continue;
            }
            for k in 0..n {
                out.push(Bay {
                    edge: i,
                    storey,
                    centre: (k as f32 + 0.5) * bay_w,
                    kx: bay_w / UPPER_BAY_W,
                    ky: (band.y1 - band.y0) / REF_STOREY,
                    y0: band.y0,
                });
            }
        }
    }
    out
}

/// Ouvertures à percer dans le mur pour les fenêtres d'étage (à passer à `add_facade`).
pub fn window_recesses(ring: &[[f32; 2]], height: f32, party: &[bool]) -> Vec<Recess> {
    bays(ring, height, party).iter().map(Bay::opening).collect()
}

/// Ce qui habille un contour en relief.
pub struct Dressing {
    /// Graine des travées du contour (`WallLayout::seed`) : le fond des fenêtres reprend les u du
    /// mur, donc les mêmes pièces et les mêmes volets que le dessin du shader.
    pub seed: u32,
    /// Couleur du mur (alpha : choix de volets, lu par le shader) et des moulures.
    pub tint: [f32; 4],
    pub trim: [f32; 4],
    /// Le bâtiment a des balcons filants : pas de garde-corps de fenêtre à ces étages-là.
    pub long_balconies: bool,
}

/// Fonds de fenêtre, moulures en saillie et garde-corps d'un contour. `walls` : le maillage des
/// murs (matériau des façades) ; `rails` : celui des balcons (fonte à barreaux).
pub fn add_relief(
    walls: &mut MeshData,
    rails: &mut MeshData,
    ring: &[[f32; 2]],
    height: f32,
    party: &[bool],
    dress: &Dressing,
) {
    if !has_grand_storeys(height) {
        return;
    }
    let bands = grand_bands(height);
    let balcony_floors = if dress.long_balconies {
        super::mansard::long_balcony_floors(height)
    } else {
        Vec::new()
    };
    let has_long_balcony = |w: &Wall, storey: usize| {
        w.len >= super::mansard::BALCONY_MIN_WALL && balcony_floors.contains(&storey)
    };
    let (tint, trim) = (dress.tint, dress.trim);

    // Bandeaux d'étage sur toute la longueur du mur (le balcon filant les remplace).
    for i in 0..ring.len() {
        let Some(w) = Wall::of(ring, i) else { continue };
        if party.get(i).copied().unwrap_or(false) {
            continue;
        }
        for (storey, band) in bands.iter().enumerate().skip(1) {
            if band.cornice || has_long_balcony(&w, storey) {
                continue;
            }
            let ky = (band.y1 - band.y0) / REF_STOREY;
            w.slab(
                walls,
                (0.0, w.len),
                (band.y0, band.y0 + BAND_H * ky),
                BAND_OUT,
                trim,
            );
        }
    }

    for bay in bays(ring, height, party) {
        let Some(w) = Wall::of(ring, bay.edge) else {
            continue;
        };
        let band = bands[bay.storey];
        let (ua, ub) = grand_u(w.len, bay.storey, (dress.seed + bay.edge as u32) % 16, 0.0);
        let u_at = |s: f32| ua + (ub - ua) * s / w.len;
        let v_at = |y: f32| band.v0 + (y - band.y0) / (band.y1 - band.y0) * (band.v1 - band.v0);
        let o = bay.opening();

        // Fond de la baie : la fenêtre, avec v + 2 (« déjà au fond de l'embrasure »).
        walls.push_quad(
            [
                w.at(o.s0, -DEPTH, o.y0),
                w.at(o.s1, -DEPTH, o.y0),
                w.at(o.s1, -DEPTH, o.y1),
                w.at(o.s0, -DEPTH, o.y1),
            ],
            [
                [u_at(o.s0), v_at(o.y0) + 2.0],
                [u_at(o.s1), v_at(o.y0) + 2.0],
                [u_at(o.s1), v_at(o.y1) + 2.0],
                [u_at(o.s0), v_at(o.y1) + 2.0],
            ],
            w.out(),
            tint,
        );

        // Chambranle : deux montants posés sur l'appui, un linteau entre eux.
        let top = bay.y(SURROUND_TOP);
        for (x0, x1) in [
            (-SURROUND_HALF_W, -OPEN_HALF_W),
            (OPEN_HALF_W, SURROUND_HALF_W),
        ] {
            w.slab(
                walls,
                (bay.x(x0), bay.x(x1)),
                (o.y0, top),
                SURROUND_OUT,
                trim,
            );
        }
        w.slab(walls, (o.s0, o.s1), (o.y1, top), SURROUND_OUT, trim);
        // Appui saillant sous la baie.
        w.slab(
            walls,
            (bay.x(-SILL_HALF_W), bay.x(SILL_HALF_W)),
            (bay.y(SILL_BOTTOM), o.y0),
            SILL_OUT,
            trim,
        );
        // Corniche de fenêtre aux étages nobles.
        if bay.storey <= HOOD_LAST_FLOOR {
            w.slab(
                walls,
                (bay.x(-HOOD_HALF_W), bay.x(HOOD_HALF_W)),
                (bay.y(HOOD_Y.0), bay.y(HOOD_Y.1)),
                HOOD_OUT,
                trim,
            );
        }
        // Garde-corps en fonte, debout sur l'appui (sauf derrière un balcon filant).
        if !has_long_balcony(&w, bay.storey) {
            let (s0, s1) = (bay.x(-RAIL_HALF_W), bay.x(RAIL_HALF_W));
            let u1 = (s1 - s0) / balcony::WIDTH;
            rails.push_quad(
                [
                    w.at(s0, RAIL_OUT, o.y0),
                    w.at(s1, RAIL_OUT, o.y0),
                    w.at(s1, RAIL_OUT, bay.y(RAIL_TOP)),
                    w.at(s0, RAIL_OUT, bay.y(RAIL_TOP)),
                ],
                [
                    [0.0, balcony::RAIL_V],
                    [u1, balcony::RAIL_V],
                    [u1, 0.0],
                    [0.0, 0.0],
                ],
                w.out(),
                [1.0; 4],
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un mur de 13,5 m le long de +x (5 travées de 2,7 m), face sortante vers +z.
    fn street_wall() -> Vec<[f32; 2]> {
        vec![[0.0, 0.0], [13.5, 0.0], [13.5, -10.0], [0.0, -10.0]]
    }

    fn dress() -> Dressing {
        Dressing {
            seed: 3,
            tint: [0.8, 0.7, 0.6, 0.875],
            trim: [0.9, 0.8, 0.7, 1.0],
            long_balconies: false,
        }
    }

    #[test]
    fn openings_sit_inside_their_storey_and_bay() {
        let ring = street_wall();
        let bands = grand_bands(18.0);
        let holes = window_recesses(&ring, 18.0, &[false; 4]);
        let first: Vec<_> = holes.iter().filter(|r| r.edge == 0).collect();
        let storeys = bands.iter().filter(|b| !b.cornice).count() - 1;
        assert_eq!(first.len(), 5 * storeys, "5 fenêtres par étage");
        for r in &holes {
            assert!(r.s0 > 0.0 && r.s1 < 13.5 && r.s1 - r.s0 > 1.0);
            // Toute ouverture tient dans un seul étage : `add_facade` ne perce que dans sa bande.
            assert!(
                bands
                    .iter()
                    .any(|b| !b.cornice && r.y0 >= b.y0 && r.y1 <= b.y1),
                "{r:?}"
            );
            assert!(r.y0 >= 3.0, "pas de fenêtre percée au rez-de-chaussée");
            assert_eq!(r.depth, DEPTH);
        }
        // Les ouvertures d'un même étage ne se touchent pas.
        let mut row: Vec<_> = first.iter().filter(|r| r.y0 < 5.0).collect();
        row.sort_by(|a, b| a.s0.total_cmp(&b.s0));
        for pair in row.windows(2) {
            assert!(pair[1].s0 > pair[0].s1 + 0.5);
        }
    }

    #[test]
    fn party_walls_and_short_walls_are_left_flat() {
        let ring = street_wall();
        let holes = window_recesses(&ring, 18.0, &[true, false, true, false]);
        assert!(holes.iter().all(|r| r.edge == 1 || r.edge == 3));
        let tiny = vec![[0.0, 0.0], [1.5, 0.0], [1.5, -1.5], [0.0, -1.5]];
        assert!(window_recesses(&tiny, 18.0, &[false; 4]).is_empty());
        // Trop bas pour un étage haussmannien : le mur reste comme avant.
        assert!(window_recesses(&ring, 4.5, &[false; 4]).is_empty());
        let (mut walls, mut rails) = (MeshData::default(), MeshData::default());
        add_relief(&mut walls, &mut rails, &ring, 4.5, &[false; 4], &dress());
        assert!(walls.is_empty() && rails.is_empty());
    }

    #[test]
    fn window_backs_are_recessed_and_flagged_for_the_shader() {
        let ring = street_wall();
        let (mut walls, mut rails) = (MeshData::default(), MeshData::default());
        add_relief(
            &mut walls,
            &mut rails,
            &ring,
            18.0,
            &[false, true, true, true],
            &dress(),
        );
        // Fonds de fenêtre : seuls sommets dont le v dépasse 1,5 ; tous à `DEPTH` derrière le mur.
        let backs: Vec<usize> = (0..walls.uvs.len())
            .filter(|&i| walls.uvs[i][1] > 1.5)
            .collect();
        assert!(!backs.is_empty());
        for &i in &backs {
            assert!((walls.positions[i][2] + DEPTH).abs() < 1e-5);
            let v = walls.uvs[i][1] - 2.0;
            assert!((0.5..0.985).contains(&v), "v d'étage attendu, {v}");
        }
        // Le reste (moulures) est devant le mur ou dessus, jamais derrière.
        for (i, p) in walls.positions.iter().enumerate() {
            if walls.uvs[i][1] < 1.5 {
                assert!(p[2] >= -1e-5 && p[2] <= HOOD_OUT + 1e-5, "{p:?}");
            }
        }
        // Un garde-corps par fenêtre d'étage, devant le mur.
        let windows = window_recesses(&ring, 18.0, &[false, true, true, true]).len();
        assert_eq!(rails.positions.len(), 4 * windows);
        assert!(
            rails
                .positions
                .iter()
                .all(|p| (p[2] - RAIL_OUT).abs() < 1e-5)
        );
    }

    #[test]
    fn long_balconies_replace_bands_and_window_rails() {
        let ring = street_wall();
        let party = [false, true, true, true];
        let count = |long| {
            let (mut walls, mut rails) = (MeshData::default(), MeshData::default());
            let d = Dressing {
                long_balconies: long,
                ..dress()
            };
            add_relief(&mut walls, &mut rails, &ring, 18.0, &party, &d);
            (walls.positions.len(), rails.positions.len())
        };
        let (plain, plain_rails) = count(false);
        let (balcony, balcony_rails) = count(true);
        let floors = super::super::mansard::long_balcony_floors(18.0).len();
        assert!(floors >= 1);
        assert_eq!(
            plain_rails - balcony_rails,
            4 * 5 * floors,
            "5 fenêtres par étage à balcon"
        );
        assert_eq!(
            plain - balcony,
            20 * floors,
            "un bandeau de 5 faces en moins par étage à balcon"
        );
    }

    #[test]
    fn hoods_only_on_the_first_three_floors() {
        let ring = street_wall();
        let (mut walls, mut rails) = (MeshData::default(), MeshData::default());
        add_relief(
            &mut walls,
            &mut rails,
            &ring,
            18.0,
            &[false, true, true, true],
            &dress(),
        );
        let hood_out: Vec<f32> = walls
            .positions
            .iter()
            .filter(|p| (p[2] - HOOD_OUT).abs() < 1e-5)
            .map(|p| p[1])
            .collect();
        assert!(!hood_out.is_empty());
        let fourth = grand_bands(18.0)[4].y0;
        assert!(
            hood_out.iter().all(|&y| y < fourth),
            "corniche au-dessus du 3e étage"
        );
    }
}
