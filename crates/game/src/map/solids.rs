//! Décor en dur (hors plan, 24/12/2026), géométrie pure sans Bevy.
//!
//! Avant, arbres, lampadaires, mâts de feux, bancs, abribus, bacs, potelets et colonnes n'étaient
//! que des maillages : voitures et joueur passaient au travers. Chaque objet posé par `props.rs`,
//! `clutter.rs` ou `squares.rs` déclare ici son emprise vue de dessus (`Solid`) : un fût rond ou un
//! pavé tourné. `map/mod.rs` en fait des colliders fixes, réunis par case de `CELL` m (la
//! physique ne teste que les cases voisines). Les piétons lisent la même liste (`SolidGrid`) pour
//! contourner les obstacles.
//!
//! Repère : Y vers le haut, X vers l'est, Z vers le sud. Les points 2D sont `[x, z]`.

use std::collections::HashMap;

use super::props::Frame;

/// Côté d'une case de colliders (m) : un collider composé par case.
pub const CELL: f32 = 50.0;
/// Rayon et demi-épaisseur minimaux (m) : un poteau plus fin ne serait pas plus réaliste, mais
/// la détection continue des collisions le rate plus facilement.
pub const MIN_HALF: f32 = 0.08;
/// Côté d'une case de la grille de recherche (m).
const GRID: f32 = 8.0;

/// Emprise vue de dessus d'un obstacle du décor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// Fût rond de ce rayon (m).
    Round(f32),
    /// Pavé : demi-côtés (m) le long des `x` et `z` locaux, repère tourné de `yaw` autour de Y
    /// (même angle que `Quat::from_rotation_y` : le `z` local regarde `[sin yaw, cos yaw]`).
    Box { half: [f32; 2], yaw: f32 },
}

/// Un obstacle du décor : centre au sol, emprise et hauteur (m, depuis y = 0).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Solid {
    pub at: [f32; 2],
    pub shape: Shape,
    pub h: f32,
}

impl Solid {
    /// Fût rond de rayon `r` (au moins `MIN_HALF`).
    pub fn round(at: [f32; 2], r: f32, h: f32) -> Self {
        Self {
            at,
            shape: Shape::Round(r.max(MIN_HALF)),
            h,
        }
    }

    /// Pavé centré en `(lx, lz)` dans le repère `f`, de côtés `sx` × `sz` (m, le long de `x` et
    /// `z` du repère). Les parois fines sont épaissies à `2 × MIN_HALF`.
    pub(super) fn boxed(f: Frame, (lx, lz): (f32, f32), (sx, sz): (f32, f32), h: f32) -> Self {
        Self {
            at: f.at(lx, lz),
            shape: Shape::Box {
                half: [(sx / 2.0).max(MIN_HALF), (sz / 2.0).max(MIN_HALF)],
                yaw: f.z[0].atan2(f.z[1]),
            },
            h,
        }
    }

    /// Rayon du cercle qui contient l'emprise.
    pub fn reach(&self) -> f32 {
        match self.shape {
            Shape::Round(r) => r,
            Shape::Box { half, .. } => half[0].hypot(half[1]),
        }
    }

    /// Distance (m) du bord de l'emprise à `p`, négative à l'intérieur.
    pub fn gap(&self, p: [f32; 2]) -> f32 {
        let d = [p[0] - self.at[0], p[1] - self.at[1]];
        match self.shape {
            Shape::Round(r) => d[0].hypot(d[1]) - r,
            Shape::Box { half, yaw } => {
                let (s, c) = yaw.sin_cos();
                // Axes locaux : z = [sin, cos], x = [cos, −sin].
                let lx = (d[0] * c - d[1] * s).abs() - half[0];
                let lz = (d[0] * s + d[1] * c).abs() - half[1];
                let outside = lx.max(0.0).hypot(lz.max(0.0));
                outside + lx.max(lz).min(0.0)
            }
        }
    }

    /// Demi-largeur de l'emprise projetée sur l'axe unitaire `axis` : la moitié de la place
    /// qu'elle prend dans cette direction.
    pub fn half_along(&self, axis: [f32; 2]) -> f32 {
        match self.shape {
            Shape::Round(r) => r,
            Shape::Box { half, yaw } => {
                let (s, c) = yaw.sin_cos();
                // Axes locaux : x = [cos, −sin], z = [sin, cos].
                let ax = (axis[0] * c - axis[1] * s).abs();
                let az = (axis[0] * s + axis[1] * c).abs();
                ax * half[0] + az * half[1]
            }
        }
    }
}

/// Les solides réunis par case de `CELL` m, pour un collider composé par case.
pub fn by_cell(solids: &[Solid]) -> HashMap<(i32, i32), Vec<Solid>> {
    let mut out: HashMap<(i32, i32), Vec<Solid>> = HashMap::new();
    for s in solids {
        let key = (
            (s.at[0] / CELL).floor() as i32,
            (s.at[1] / CELL).floor() as i32,
        );
        out.entry(key).or_default().push(*s);
    }
    out
}

/// Les solides rangés par case de `GRID` m : qui est près d'un point.
#[derive(Default, Clone)]
pub struct SolidGrid {
    solids: Vec<Solid>,
    cells: HashMap<(i32, i32), Vec<u32>>,
    /// Plus grand rayon englobant : jusqu'où un solide d'une case voisine peut déborder.
    widest: f32,
}

impl SolidGrid {
    pub fn new(solids: Vec<Solid>) -> Self {
        let mut cells: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (i, s) in solids.iter().enumerate() {
            cells.entry(Self::cell(s.at)).or_default().push(i as u32);
        }
        let widest = solids.iter().map(Solid::reach).fold(0.0, f32::max);
        Self {
            solids,
            cells,
            widest,
        }
    }

    fn cell(p: [f32; 2]) -> (i32, i32) {
        ((p[0] / GRID).floor() as i32, (p[1] / GRID).floor() as i32)
    }

    /// Tous les solides, dans l'ordre de construction.
    pub fn iter(&self) -> impl Iterator<Item = &Solid> {
        self.solids.iter()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.solids.len()
    }

    /// Les solides dont l'emprise passe à moins de `r` m de `p`.
    pub fn near(&self, p: [f32; 2], r: f32) -> impl Iterator<Item = &Solid> {
        let reach = r + self.widest;
        let (lo, hi) = (
            Self::cell([p[0] - reach, p[1] - reach]),
            Self::cell([p[0] + reach, p[1] + reach]),
        );
        (lo.0..=hi.0)
            .flat_map(move |x| (lo.1..=hi.1).map(move |z| (x, z)))
            .filter_map(|c| self.cells.get(&c))
            .flatten()
            .map(|&i| &self.solids[i as usize])
            .filter(move |s| s.gap(p) < r)
    }

    /// Vrai si un solide touche le rectangle centré en `center`, de demi-côtés `half`
    /// (`[largeur, longueur] / 2`), la longueur dans la direction unitaire `dir` (une voiture).
    /// Chaque solide compte pour le cercle qui le contient.
    pub fn hits_rect(&self, center: [f32; 2], dir: [f32; 2], half: [f32; 2]) -> bool {
        self.near(center, half[0].hypot(half[1])).any(|s| {
            let d = [s.at[0] - center[0], s.at[1] - center[1]];
            let along = (d[0] * dir[0] + d[1] * dir[1]).abs() - half[1];
            let across = (d[0] * -dir[1] + d[1] * dir[0]).abs() - half[0];
            along.max(0.0).hypot(across.max(0.0)) < s.reach()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AXES: Frame = Frame {
        origin: [0.0, 0.0],
        x: [1.0, 0.0],
        z: [0.0, 1.0],
    };

    #[test]
    fn round_gap_and_width() {
        let s = Solid::round([2.0, 0.0], 0.5, 3.0);
        assert!((s.gap([4.0, 0.0]) - 1.5).abs() < 1e-5);
        assert!(s.gap([2.1, 0.0]) < 0.0);
        assert_eq!(s.half_along([0.6, 0.8]), 0.5);
        // Un poteau trop fin est épaissi.
        assert_eq!(Solid::round([0.0, 0.0], 0.01, 1.0).reach(), MIN_HALF);
    }

    #[test]
    fn box_follows_its_frame() {
        // Repère tourné d'un quart : x local vers +z du monde, z local vers −x du monde.
        let f = Frame {
            origin: [10.0, 10.0],
            x: [0.0, 1.0],
            z: [-1.0, 0.0],
        };
        // Banc de 1,6 m le long de x local, 0,5 m de profondeur.
        let s = Solid::boxed(f, (0.0, 0.0), (1.6, 0.5), 0.9);
        // Le long du banc (z du monde) : dedans jusqu'à 0,8 m.
        assert!(s.gap([10.0, 10.7]) < 0.0);
        assert!((s.gap([10.0, 11.3]) - 0.5).abs() < 1e-4);
        // En travers (x du monde) : 0,25 m.
        assert!((s.gap([10.75, 10.0]) - 0.5).abs() < 1e-4);
        // Largeur prise : 0,8 m le long de la rue, 0,25 m en travers, entre les deux en biais.
        assert!((s.half_along([0.0, 1.0]) - 0.8).abs() < 1e-4);
        assert!((s.half_along([1.0, 0.0]) - 0.25).abs() < 1e-4);
        let d = std::f32::consts::FRAC_1_SQRT_2;
        assert!((s.half_along([d, d]) - 1.05 * d).abs() < 1e-4);
    }

    #[test]
    fn box_center_moves_with_the_local_offset() {
        let s = Solid::boxed(AXES, (1.0, -2.0), (0.2, 0.2), 1.0);
        assert_eq!(s.at, [1.0, -2.0]);
        // Paroi fine épaissie.
        let Shape::Box { half, .. } = Solid::boxed(AXES, (0.0, 0.0), (3.0, 0.02), 2.0).shape else {
            panic!("pavé attendu");
        };
        assert_eq!(half, [1.5, MIN_HALF]);
    }

    #[test]
    fn grid_finds_only_what_is_near() {
        let grid = SolidGrid::new(vec![
            Solid::round([0.0, 0.0], 0.3, 2.0),
            Solid::round([20.0, 0.0], 0.3, 2.0),
            Solid::boxed(AXES, (7.9, 0.0), (3.0, 0.4), 1.0),
        ]);
        assert_eq!(grid.len(), 3);
        assert_eq!(grid.near([0.5, 0.0], 0.25).count(), 1);
        assert_eq!(grid.near([0.7, 0.0], 0.25).count(), 0);
        // Le pavé centré dans la case voisine déborde jusqu'en x = 6,4.
        assert_eq!(grid.near([6.2, 0.0], 0.3).count(), 1);
        assert_eq!(grid.near([19.0, 0.0], 1.0).count(), 1);
    }

    #[test]
    fn a_parked_car_must_not_sit_on_a_pole() {
        let grid = SolidGrid::new(vec![Solid::round([0.0, 0.0], 0.1, 6.0)]);
        // Voiture de 1,8 × 4,4 m le long de x.
        let half = [0.9, 2.2];
        assert!(grid.hits_rect([1.5, 0.5], [1.0, 0.0], half));
        assert!(!grid.hits_rect([1.5, 1.1], [1.0, 0.0], half), "à côté");
        assert!(!grid.hits_rect([2.4, 0.0], [1.0, 0.0], half), "derrière");
        assert!(grid.hits_rect([0.0, 2.2], [0.0, 1.0], half), "en long");
    }

    #[test]
    fn cells_split_the_city() {
        let cells = by_cell(&[
            Solid::round([1.0, 1.0], 0.2, 1.0),
            Solid::round([CELL + 1.0, 1.0], 0.2, 1.0),
            Solid::round([2.0, 3.0], 0.2, 1.0),
        ]);
        assert_eq!(cells.len(), 2);
        assert_eq!(cells[&(0, 0)].len(), 2);
    }
}
