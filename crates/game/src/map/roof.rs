//! Toits des bâtiments (sans Bevy) : à deux pans pour les emprises presque rectangulaires,
//! plats avec acrotère sinon (cours intérieures comprises).
//!
//! Calcul fait dans le jeu et non dans `mapgen` : il ne dépend que de `outer`, `holes`,
//! `wall_h` et `roof_h`, déjà dans `libourne.json`. Pas de changement de format ni de régénération.

use mapgen::types::Building;

use super::facade::CORNICE_V;
use super::geometry::MeshData;

/// Part minimale du rectangle orienté remplie par l'emprise pour un toit à deux pans.
pub const GABLE_MIN_FILL: f32 = 0.90;
/// Aire maximale (m²) d'une emprise à deux pans : au-delà, toit plat (halles, immeubles).
pub const GABLE_MAX_AREA: f32 = 600.0;
/// Hauteur de toit minimale (m) pour un toit à deux pans.
pub const GABLE_MIN_ROOF_H: f32 = 1.0;
/// Hauteur de l'acrotère d'un toit plat (m).
pub const PARAPET_H: f32 = 0.4;

/// Rectangle orienté : centre, grand axe (unitaire), demi-longueur et demi-largeur.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrientedRect {
    pub center: [f32; 2],
    pub axis: [f32; 2],
    pub half_len: f32,
    pub half_wid: f32,
}

impl OrientedRect {
    pub fn area(&self) -> f32 {
        4.0 * self.half_len * self.half_wid
    }
}

/// Aire (m², positive) d'un anneau, par la formule du lacet.
pub fn ring_area(ring: &[[f32; 2]]) -> f32 {
    let n = ring.len();
    let twice: f32 = (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    twice.abs() / 2.0
}

/// Rectangle orienté d'aire minimale : un de ses côtés porte toujours une arête de l'enveloppe
/// convexe, donc on essaie la direction de chaque arête (n² sur ~10 sommets : négligeable).
pub fn min_area_rect(ring: &[[f32; 2]]) -> Option<OrientedRect> {
    let n = ring.len();
    let mut best: Option<OrientedRect> = None;
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        if len < 1e-4 {
            continue;
        }
        let u = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
        let v = [-u[1], u[0]];
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in ring {
            for (k, dir) in [u, v].iter().enumerate() {
                let t = p[0] * dir[0] + p[1] * dir[1];
                lo[k] = lo[k].min(t);
                hi[k] = hi[k].max(t);
            }
        }
        let (hu, hv) = ((hi[0] - lo[0]) / 2.0, (hi[1] - lo[1]) / 2.0);
        let (mu, mv) = ((hi[0] + lo[0]) / 2.0, (hi[1] + lo[1]) / 2.0);
        let center = [mu * u[0] + mv * v[0], mu * u[1] + mv * v[1]];
        let r = if hu >= hv {
            OrientedRect {
                center,
                axis: u,
                half_len: hu,
                half_wid: hv,
            }
        } else {
            OrientedRect {
                center,
                axis: v,
                half_len: hv,
                half_wid: hu,
            }
        };
        if best.is_none_or(|b| r.area() < b.area()) {
            best = Some(r);
        }
    }
    best
}

/// Taux de remplissage : aire de l'emprise / aire de son rectangle orienté minimal.
pub fn fill_ratio(ring: &[[f32; 2]], rect: &OrientedRect) -> f32 {
    let a = rect.area();
    if a > 0.0 { ring_area(ring) / a } else { 0.0 }
}

/// Hauteur du faîtage : gouttière + hauteur du toit.
pub fn ridge_height(wall_h: f32, roof_h: f32) -> f32 {
    wall_h + roof_h
}

/// Rectangle orienté si le bâtiment reçoit un toit à deux pans, `None` pour un toit plat.
pub fn gable_rect(b: &Building) -> Option<OrientedRect> {
    if !b.holes.is_empty() || b.roof_h < GABLE_MIN_ROOF_H {
        return None;
    }
    let r = min_area_rect(&b.outer)?;
    let ok = ring_area(&b.outer) < GABLE_MAX_AREA
        && fill_ratio(&b.outer, &r) >= GABLE_MIN_FILL
        && r.half_wid > 0.5;
    ok.then_some(r)
}

/// Garde la partie de l'anneau où `f(p) ≥ 0` (Sutherland–Hodgman, un demi-plan).
fn clip(ring: &[[f32; 2]], f: impl Fn([f32; 2]) -> f32) -> Vec<[f32; 2]> {
    let n = ring.len();
    let mut out = Vec::with_capacity(n + 2);
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        let (fa, fb) = (f(a), f(b));
        if fa >= 0.0 {
            out.push(a);
        }
        if (fa > 0.0 && fb < 0.0) || (fa < 0.0 && fb > 0.0) {
            let t = fa / (fa - fb);
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    out
}

impl MeshData {
    /// Donne `color` (et un v de bandeau uni si `plain`) aux sommets ajoutés depuis le dernier appel.
    fn paint(&mut self, color: [f32; 4], plain: bool) {
        let n = self.positions.len();
        self.colors.resize(n, color);
        if plain {
            self.uvs.resize(n, [0.0, CORNICE_V]);
        } else {
            // Vu de dessus, en mètres : la texture de zinc garde la même échelle partout.
            let new = self.uvs.len()..n;
            self.uvs
                .extend(self.positions[new].iter().map(|p| [p[0], p[2]]));
        }
    }
}

/// Ajoute le toit du bâtiment `b`. `walls` (maillage texturé des façades) reçoit les pignons et
/// la face extérieure de l'acrotère, en teinte `tint` / `cornice` ; `roofs` reçoit les pans
/// (couleur `tile`) ou le toit plat et la face intérieure de l'acrotère (couleur `flat`).
/// Renvoie `true` pour un toit à deux pans.
pub fn add_roof(
    walls: &mut MeshData,
    roofs: &mut MeshData,
    b: &Building,
    colors: RoofColors,
) -> bool {
    match gable_rect(b) {
        Some(r) => {
            add_gable(walls, roofs, &b.outer, &r, b.wall_h, b.roof_h, colors);
            true
        }
        None => {
            add_flat(walls, roofs, b, colors);
            false
        }
    }
}

/// Couleurs (linéaires) d'un toit.
#[derive(Debug, Clone, Copy)]
pub struct RoofColors {
    pub tint: [f32; 4],
    pub cornice: [f32; 4],
    pub tile: [f32; 4],
    pub flat: [f32; 4],
}

fn add_flat(walls: &mut MeshData, roofs: &mut MeshData, b: &Building, c: RoofColors) {
    let (y0, y1) = (b.wall_h, b.wall_h + PARAPET_H);
    roofs.add_flat_polygon(&b.outer, &b.holes, y0);
    for ring in std::iter::once(&b.outer).chain(&b.holes) {
        // Face extérieure dans le prolongement de la corniche, face intérieure vers le toit.
        walls.add_walls_between(ring, y0, y1);
        let rev: Vec<_> = ring.iter().rev().copied().collect();
        roofs.add_walls_between(&rev, y0, y1);
    }
    walls.paint(c.cornice, true);
    roofs.paint(c.flat, false);
}

fn add_gable(
    walls: &mut MeshData,
    roofs: &mut MeshData,
    ring: &[[f32; 2]],
    r: &OrientedRect,
    wall_h: f32,
    roof_h: f32,
    c: RoofColors,
) {
    // `d` : distance signée au faîtage (droite du grand axe passant par le centre).
    let n = [-r.axis[1], r.axis[0]];
    let d = |p: [f32; 2]| (p[0] - r.center[0]) * n[0] + (p[1] - r.center[1]) * n[1];
    let top = ridge_height(wall_h, roof_h);
    let y = |p: [f32; 2]| top - roof_h * (d(p).abs() / r.half_wid).min(1.0);
    let k = roof_h / r.half_wid;

    // Pans : chaque moitié de l'emprise, triangulée puis relevée sur son plan.
    for side in [1.0f32, -1.0] {
        let half = clip(ring, |p| side * d(p));
        if half.len() < 3 {
            continue;
        }
        let mut tris: Vec<u32> = Vec::new();
        earcut::Earcut::new().earcut_slice(&half, &[], &mut tris);
        let len = (k * k + 1.0).sqrt();
        let normal = [side * k * n[0] / len, 1.0 / len, side * k * n[1] / len];
        for t in tris.as_chunks::<3>().0 {
            let p = |i: u32| {
                let q = half[i as usize];
                [q[0], y(q), q[1]]
            };
            roofs.push_triangle([p(t[0]), p(t[1]), p(t[2])], normal);
        }
    }
    roofs.paint(c.tile, false);

    // Pignons : sous le toit, au-dessus de la gouttière, sur chaque mur (vide le long des égouts).
    for (i, &a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dz);
        if len < 1e-4 {
            continue;
        }
        let wn = [-dz / len, 0.0, dx / len];
        let (a0, b0) = ([a[0], wall_h, a[1]], [b[0], wall_h, b[1]]);
        let (a1, b1) = ([a[0], y(a), a[1]], [b[0], y(b), b[1]]);
        let (da, db) = (d(a), d(b));
        // Contour sous le toit, convexe : éventail depuis a0, sans les triangles plats.
        let mut pts = vec![b0, b1];
        if (da > 0.0 && db < 0.0) || (da < 0.0 && db > 0.0) {
            // Le faîtage coupe ce mur : pointe du pignon.
            let t = da / (da - db);
            pts.push([a[0] + dx * t, top, a[1] + dz * t]);
        }
        pts.push(a1);
        for w in pts.windows(2) {
            let (p, q) = (w[0], w[1]);
            // Mur vertical : l'aire du triangle vaut |Δhorizontal × Δy| / 2 dans son plan.
            let h = |r: [f32; 3]| (r[0] - a0[0]).hypot(r[2] - a0[2]);
            if (h(p) * (q[1] - wall_h) - h(q) * (p[1] - wall_h)).abs() > 1e-4 {
                walls.push_triangle([a0, p, q], wn);
            }
        }
    }
    walls.paint(c.tint, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn building(outer: Vec<[f32; 2]>, roof_h: f32) -> Building {
        Building {
            id: "t".into(),
            outer,
            holes: vec![],
            wall_h: 6.0,
            roof_h,
        }
    }

    /// Rectangle 20 × 8 m tourné de 30°, anti-horaire vu de dessus (aire signée négative).
    fn rotated_rect() -> Vec<[f32; 2]> {
        let (c, s) = (30f32.to_radians().cos(), 30f32.to_radians().sin());
        [[-10.0, 4.0], [10.0, 4.0], [10.0, -4.0], [-10.0, -4.0]]
            .iter()
            .map(|p| [5.0 + p[0] * c - p[1] * s, 3.0 + p[0] * s + p[1] * c])
            .collect()
    }

    const COLORS: RoofColors = RoofColors {
        tint: [1.0; 4],
        cornice: [1.0; 4],
        tile: [1.0; 4],
        flat: [1.0; 4],
    };

    #[test]
    fn oriented_rect_of_rotated_rectangle() {
        let r = min_area_rect(&rotated_rect()).expect("rectangle");
        assert!((r.half_len - 10.0).abs() < 1e-3 && (r.half_wid - 4.0).abs() < 1e-3);
        assert!((r.center[0] - 5.0).abs() < 1e-3 && (r.center[1] - 3.0).abs() < 1e-3);
        // Grand axe parallèle au côté de 20 m (au signe près).
        let cos = r.axis[0] * 30f32.to_radians().cos() + r.axis[1] * 30f32.to_radians().sin();
        assert!((cos.abs() - 1.0).abs() < 1e-4);
        assert!((fill_ratio(&rotated_rect(), &r) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn fill_ratio_of_l_shape() {
        // L de 4 × 4 privé d'un carré 2 × 2 : 12 / 16.
        let l = [
            [0.0, 0.0],
            [4.0, 0.0],
            [4.0, -2.0],
            [2.0, -2.0],
            [2.0, -4.0],
            [0.0, -4.0],
        ];
        let r = min_area_rect(&l).expect("L");
        assert!((fill_ratio(&l, &r) - 0.75).abs() < 1e-4);
        assert!(gable_rect(&building(l.to_vec(), 3.0)).is_none());
    }

    #[test]
    fn gable_rules() {
        assert!(gable_rect(&building(rotated_rect(), 3.0)).is_some());
        assert!(
            gable_rect(&building(rotated_rect(), 0.5)).is_none(),
            "roof_h < 1 m"
        );
        let big: Vec<_> = rotated_rect()
            .iter()
            .map(|p| [p[0] * 2.0, p[1] * 2.0])
            .collect();
        assert!(gable_rect(&building(big, 3.0)).is_none(), "640 m² ≥ 600");
        let mut court = building(rotated_rect(), 3.0);
        court.holes.push(vec![[4.0, 3.0], [4.0, 2.0], [6.0, 2.0]]);
        assert!(gable_rect(&court).is_none(), "cour intérieure");
    }

    #[test]
    fn ridge_is_wall_plus_roof_and_pans_face_up() {
        assert_eq!(ridge_height(6.0, 2.5), 8.5);
        let b = building(rotated_rect(), 2.5);
        let (mut walls, mut roofs) = (MeshData::default(), MeshData::default());
        add_roof(&mut walls, &mut roofs, &b, COLORS);
        let max = roofs
            .positions
            .iter()
            .map(|p| p[1])
            .fold(f32::MIN, f32::max);
        let min = roofs
            .positions
            .iter()
            .map(|p| p[1])
            .fold(f32::MAX, f32::min);
        assert!((max - 8.5).abs() < 1e-4 && (min - 6.0).abs() < 1e-4);
        // Deux pans de 2 triangles, deux pignons triangulaires.
        assert_eq!(roofs.triangle_count(), 4);
        assert_eq!(walls.triangle_count(), 2);
        assert_eq!(walls.uvs.len(), walls.positions.len());
        assert_eq!(roofs.colors.len(), roofs.positions.len());
        // Aucun triangle inversé : normales des pans vers le haut, sens cohérent partout.
        assert!(roofs.normals.iter().all(|n| n[1] > 0.5));
        for m in [&walls, &roofs] {
            for t in m.indices.chunks(3) {
                let [a, b, c] = [0, 1, 2].map(|i| m.positions[t[i] as usize]);
                let n = m.normals[t[0] as usize];
                let (u, v) = (
                    [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
                    [c[0] - a[0], c[1] - a[1], c[2] - a[2]],
                );
                let cross = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                assert!(cross[0] * n[0] + cross[1] * n[1] + cross[2] * n[2] >= 0.0);
            }
        }
        // Le toit couvre toute l'emprise : aire projetée des pans = 160 m².
        let area: f32 = roofs
            .indices
            .chunks(3)
            .map(|t| {
                let [a, b, c] = [0, 1, 2].map(|i| roofs.positions[t[i] as usize]);
                ((b[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (b[2] - a[2])).abs() / 2.0
            })
            .sum();
        assert!((area - 160.0).abs() < 1e-2, "aire {area}");
    }

    #[test]
    fn flat_roof_with_courtyard_has_parapet() {
        let outer = vec![[0.0, 0.0], [30.0, 0.0], [30.0, -30.0], [0.0, -30.0]];
        let hole = vec![[10.0, -10.0], [10.0, -20.0], [20.0, -20.0], [20.0, -10.0]];
        let mut b = building(outer, 3.0);
        b.holes.push(hole);
        let (mut walls, mut roofs) = (MeshData::default(), MeshData::default());
        add_roof(&mut walls, &mut roofs, &b, COLORS);
        // Toit troué (8) + acrotère intérieur (8 arêtes × 2) ; acrotère extérieur (8 × 2).
        assert_eq!(roofs.triangle_count(), 8 + 16);
        assert_eq!(walls.triangle_count(), 16);
        let max = walls
            .positions
            .iter()
            .map(|p| p[1])
            .fold(f32::MIN, f32::max);
        assert!((max - 6.4).abs() < 1e-5);
    }

    /// Sur la vraie map : chaque toit couvre exactement son emprise (cours exclues), sans
    /// triangle inversé. Aire projetée signée : un triangle retourné la ferait baisser.
    #[test]
    fn real_map_roofs_cover_footprints() {
        let path = crate::city::map_file();
        let text = std::fs::read_to_string(path).expect("map absente");
        let map: mapgen::types::MapFile = serde_json::from_str(&text).expect("map illisible");
        let mut bad = Vec::new();
        for b in &map.buildings {
            let (mut walls, mut roofs) = (MeshData::default(), MeshData::default());
            add_roof(&mut walls, &mut roofs, b, COLORS);
            // Aire vue du dessus, positive si le triangle regarde vers le haut.
            let up: f32 = roofs
                .indices
                .chunks(3)
                .map(|t| {
                    let [a, b, c] = [0, 1, 2].map(|i| roofs.positions[t[i] as usize]);
                    ((c[0] - a[0]) * (b[2] - a[2]) - (b[0] - a[0]) * (c[2] - a[2])) / 2.0
                })
                .sum();
            let want = ring_area(&b.outer) - b.holes.iter().map(|h| ring_area(h)).sum::<f32>();
            if (up - want).abs() > 0.01 * want + 0.5 {
                bad.push((b.id.clone(), want, up));
            }
        }
        assert!(
            bad.len() * 200 < map.buildings.len(),
            "{} toits faux : {:?}",
            bad.len(),
            &bad[..bad.len().min(10)]
        );
    }
}
