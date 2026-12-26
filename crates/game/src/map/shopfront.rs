//! Devantures des commerces : coffrage peint, pilastres, soubassement, bandeau d'enseigne,
//! montants de vitrine, porte vitrée, store rayé, enseigne drapeau et étals. Tout est en couleurs
//! de sommet, ajouté au maillage du mobilier de rue de chaque chunk : aucun appel de dessin de
//! plus. Les portes des planques et des lieux spéciaux sont faites avec les mêmes pièces.
//!
//! Repère local d'une devanture : origine au milieu, au pied du mur ; X le long du mur (vers la
//! droite vue de la rue), Z vers la rue.

use std::collections::HashMap;

use super::geometry::MeshData;
use super::roads::road_chunk_of;
use super::shops::{CAFE, DOOR_W, FRONT_TOP, Placed, RESTAURANT, SIGN_Y, SIGNS};
use crate::interior::layout::{Kind, Trade};
use crate::interior::set::{Rgb, Set, Skin, mix, shade};
use crate::interior::stand;

const WHITE: Rgb = [0.93, 0.91, 0.86];
const DARK: Rgb = [0.09, 0.09, 0.10];
const BRASS: Rgb = [0.74, 0.58, 0.30];
const STEEL: Rgb = [0.55, 0.57, 0.60];
/// Verre des portes : sombre, comme les vitrines le jour.
const PANE: Rgb = [0.13, 0.18, 0.22];
const STONE: Rgb = [0.44, 0.43, 0.41];

/// Épaisseur du coffrage devant le mur, et saillie des stores (m).
const BOX: f32 = 0.05;
const AWNING_OUT: f32 = 1.05;
const AWNING_DROP: f32 = 0.42;

/// Les couleurs d'une devanture : bois peint et filets, d'après l'enseigne.
fn colors(slot: usize) -> (Rgb, Rgb) {
    let s = &SIGNS[slot];
    let to = |c: [u8; 3]| c.map(|v| f32::from(v) / 255.0);
    (shade(to(s.bg), 0.85), to(s.fg))
}

/// Un commerce de rue a-t-il un store ? (Le café a des parasols à la place.)
pub fn has_awning(slot: usize) -> bool {
    slot == RESTAURANT
        || matches!(
            Trade::of(SIGNS[slot].label, None),
            Trade::Bakery | Trade::Butcher | Trade::Grocery | Trade::Florist | Trade::Press
        )
}

/// Lacet du repère local d'un mur de normale `n`.
fn yaw_of(n: [f32; 3]) -> f32 {
    n[0].atan2(n[2])
}

/// Ajoute les devantures aux maillages de rue, par chunk de route.
pub fn build(placed: &[Placed], out: &mut HashMap<(i32, i32), MeshData>) {
    for p in placed {
        let foot = p.foot();
        let mut s = Set::new((foot[0] * 7.0) as i32 as u32 ^ ((foot[1] * 13.0) as i32 as u32) << 8);
        s.at([foot[0], 0.0, foot[1]], yaw_of(p.normal), |s| front(s, p));
        merge(s, out.entry(road_chunk_of(foot)).or_default());
    }
}

/// Verse toutes les matières d'un décor (sauf le verre) dans un seul maillage.
pub fn merge(set: Set, out: &mut MeshData) {
    let glass = Skin::Glass as usize;
    for (i, part) in set.parts.into_iter().enumerate() {
        if i == glass || part.is_empty() {
            continue;
        }
        let base = out.positions.len() as u32;
        // Les maillages de rue n'ont pas tous des UV : on complète avant d'ajouter les nôtres.
        out.uvs.resize(base as usize, [0.0; 2]);
        out.colors.resize(base as usize, [1.0; 4]);
        out.positions.extend(part.positions);
        out.normals.extend(part.normals);
        out.uvs.extend(part.uvs);
        out.colors.extend(part.colors);
        out.indices.extend(part.indices.iter().map(|i| base + i));
    }
}

fn front(s: &mut Set, p: &Placed) {
    let (paint, trim) = colors(p.slot);
    let half = p.width / 2.0;
    let door = p.door_at;
    let (d0, d1) = (door - DOOR_W / 2.0, door + DOOR_W / 2.0);
    // Coffrage : tout sauf la vitrine et la porte.
    let glass = p.window();
    let mut board = |a: f32, b: f32, y0: f32, y1: f32| {
        if b - a > 0.02 {
            s.panel(Skin::Matte, [a, y0, 0.0], [b, y1, BOX], paint);
        }
    };
    if let Some((g0, g1, y0, y1)) = glass {
        let (left, right) = if door > 0.0 { (g1, d0) } else { (d1, g0) };
        board(left, right, 0.0, SIGN_Y);
        if door > 0.0 {
            board(-half, g0, 0.0, SIGN_Y);
            board(d1, half, 0.0, SIGN_Y);
        } else {
            board(g1, half, 0.0, SIGN_Y);
            board(-half, d0, 0.0, SIGN_Y);
        }
        board(g0, g1, 0.0, y0);
        board(g0, g1, y1, SIGN_Y);
        window(s, (g0, g1, y0, y1), shade(paint, 0.7), trim);
    } else {
        board(-half, d0, 0.0, SIGN_Y);
        board(d1, half, 0.0, SIGN_Y);
    }
    s.at([door, 0.0, 0.0], 0.0, |s| {
        leaf(s, shade(paint, 0.8), trim, true)
    });
    for x in [-half + 0.10, half - 0.10] {
        pilaster(s, x, paint, trim);
    }
    fascia(s, half, paint, trim);
    if has_awning(p.slot) {
        let cloth = Skin::Matte as usize;
        let from = s.parts[cloth].colors.len();
        awning(s, half - 0.05, paint, WHITE);
        // L'alpha marque la toile : en Cinéma, le soleil la traverse (`fine.wesl`).
        for c in &mut s.parts[cloth].colors[from..] {
            c[3] = super::fine::FLAG;
        }
    } else if p.slot != CAFE {
        for x in [-half * 0.5, 0.0, half * 0.5] {
            sconce(s, x);
        }
    }
    hanging_sign(
        s,
        if door > 0.0 {
            -half + 0.05
        } else {
            half - 0.05
        },
        paint,
        trim,
    );
    if let Some((g0, g1, ..)) = glass {
        s.at([(g0 + g1) / 2.0, super::roads::CURB_H, 0.12], 0.0, |s| {
            stand(s, Trade::of(SIGNS[p.slot].label, None), g1 - g0)
        });
    }
}

/// Montants, traverse, appui et panneaux du soubassement d'une vitrine.
fn window(s: &mut Set, (g0, g1, y0, y1): (f32, f32, f32, f32), frame: Rgb, trim: Rgb) {
    let (w, z) = (g1 - g0, BOX + 0.03);
    let n = (w / 1.4).round().max(1.0) as usize;
    for k in 0..=n {
        let x = g0 + w * k as f32 / n as f32;
        s.panel(Skin::Satin, [x - 0.035, y0, 0.0], [x + 0.035, y1, z], frame);
        if k < n {
            let step = w / n as f32;
            s.panel(
                Skin::Satin,
                [x + 0.12, 0.10, BOX],
                [x + step - 0.12, y0 - 0.05, BOX + 0.02],
                shade(frame, 1.5),
            );
        }
    }
    s.panel(
        Skin::Satin,
        [g0, y1 - 0.42, 0.0],
        [g1, y1 - 0.37, z - 0.01],
        frame,
    );
    s.panel(Skin::Satin, [g0, y1 - 0.05, 0.0], [g1, y1, z], frame);
    s.panel(
        Skin::Satin,
        [g0 - 0.05, y0 - 0.04, 0.0],
        [g1 + 0.05, y0 + 0.03, 0.15],
        trim,
    );
}

fn pilaster(s: &mut Set, x: f32, paint: Rgb, trim: Rgb) {
    s.panel(
        Skin::Matte,
        [x - 0.10, 0.0, 0.0],
        [x + 0.10, SIGN_Y, 0.11],
        shade(paint, 1.12),
    );
    s.panel(
        Skin::Matte,
        [x - 0.13, 0.0, 0.0],
        [x + 0.13, 0.34, 0.14],
        STONE,
    );
    s.panel(
        Skin::Satin,
        [x - 0.13, SIGN_Y - 0.14, 0.0],
        [x + 0.13, SIGN_Y, 0.15],
        trim,
    );
}

/// Bandeau qui porte l'enseigne, et sa corniche.
fn fascia(s: &mut Set, half: f32, paint: Rgb, trim: Rgb) {
    s.panel(
        Skin::Matte,
        [-half, SIGN_Y - 0.02, 0.0],
        [half, FRONT_TOP - 0.06, 0.08],
        paint,
    );
    s.panel(
        Skin::Satin,
        [-half, SIGN_Y - 0.05, 0.0],
        [half, SIGN_Y - 0.01, 0.12],
        trim,
    );
    s.panel(
        Skin::Matte,
        [-half - 0.06, FRONT_TOP - 0.06, 0.0],
        [half + 0.06, FRONT_TOP, 0.20],
        shade(paint, 1.2),
    );
}

/// Store de toile rayé, en pente, avec son lambrequin.
fn awning(s: &mut Set, half: f32, a: Rgb, b: Rgb) {
    let n = ((2.0 * half / 0.42).round() as usize).max(3);
    let step = 2.0 * half / n as f32;
    let (top, low) = (SIGN_Y - 0.08, SIGN_Y - 0.08 - AWNING_DROP);
    let len = AWNING_OUT.hypot(AWNING_DROP);
    let up = [0.0, AWNING_OUT / len, AWNING_DROP / len];
    for k in 0..n {
        let (x0, x1) = (-half + step * k as f32, -half + step * (k + 1) as f32);
        let c = if k % 2 == 0 { a } else { b };
        let cloth = [
            [x0, low, AWNING_OUT],
            [x1, low, AWNING_OUT],
            [x1, top, 0.0],
            [x0, top, 0.0],
        ];
        s.face(Skin::Matte, cloth, up, c);
        s.face(
            Skin::Matte,
            cloth.map(|p| [p[0], p[1] - 0.012, p[2]]),
            up.map(|v| -v),
            shade(c, 0.6),
        );
        let fringe = |z: f32| {
            [
                [x0, low - 0.20, z],
                [x1, low - 0.20, z],
                [x1, low, z],
                [x0, low, z],
            ]
        };
        s.face(
            Skin::Matte,
            fringe(AWNING_OUT),
            [0.0, 0.0, 1.0],
            shade(c, 0.94),
        );
        s.face(
            Skin::Matte,
            fringe(AWNING_OUT - 0.01),
            [0.0, 0.0, -1.0],
            shade(c, 0.6),
        );
    }
    for x in [-half + 0.02, half - 0.02] {
        s.bar(
            Skin::Metal,
            [x, low, AWNING_OUT - 0.02],
            [x, low - 0.10, 0.06],
            0.014,
            DARK,
        );
    }
}

/// Applique en col de cygne au-dessus de l'enseigne.
fn sconce(s: &mut Set, x: f32) {
    let y = FRONT_TOP - 0.02;
    s.bar(Skin::Metal, [x, y, 0.10], [x, y + 0.16, 0.34], 0.012, DARK);
    s.bar(
        Skin::Metal,
        [x, y + 0.16, 0.34],
        [x, y + 0.04, 0.40],
        0.012,
        DARK,
    );
    s.lathe(
        Skin::Metal,
        [x, y - 0.06, 0.40],
        &[(0.075, 0.0), (0.025, 0.10)],
        7,
        DARK,
    );
}

/// Enseigne drapeau : potence et caisson à deux faces, au ras d'un pilastre.
fn hanging_sign(s: &mut Set, x: f32, paint: Rgb, trim: Rgb) {
    let y = SIGN_Y - 0.06;
    s.bar(
        Skin::Metal,
        [x, y + 0.02, 0.10],
        [x, y + 0.02, 0.86],
        0.016,
        DARK,
    );
    s.slab(
        Skin::Satin,
        [x - 0.035, y - 0.52, 0.32],
        [x + 0.035, y - 0.02, 0.82],
        trim,
    );
    s.slab(
        Skin::Satin,
        [x - 0.045, y - 0.48, 0.36],
        [x + 0.045, y - 0.06, 0.78],
        paint,
    );
    s.slab(
        Skin::Satin,
        [x - 0.052, y - 0.36, 0.46],
        [x + 0.052, y - 0.18, 0.68],
        trim,
    );
}

/// Porte d'une devanture ou d'un immeuble, centrée en x = 0 : encadrement, battant, imposte,
/// poignée, seuil. `glazed` : porte vitrée de commerce ; sinon porte pleine à panneaux.
fn leaf(s: &mut Set, paint: Rgb, trim: Rgb, glazed: bool) {
    let half = DOOR_W / 2.0;
    let (sill, head) = (super::roads::CURB_H, 2.22);
    let z = BOX + 0.01;
    for x in [-half, half - 0.09] {
        s.panel(
            Skin::Satin,
            [x, 0.0, 0.0],
            [x + 0.09, SIGN_Y, 0.12],
            shade(paint, 1.25),
        );
    }
    s.panel(
        Skin::Satin,
        [-half, head, 0.0],
        [half, head + 0.07, 0.12],
        shade(paint, 1.25),
    );
    let (a, b) = (-half + 0.09, half - 0.09);
    s.panel(
        Skin::Satin,
        [a, head + 0.07, 0.0],
        [b, SIGN_Y, BOX - 0.02],
        PANE,
    );
    if glazed {
        s.panel(Skin::Satin, [a, sill, 0.0], [b, head, BOX - 0.02], PANE);
        for (x0, x1) in [(a, a + 0.11), (b - 0.11, b)] {
            s.panel(Skin::Satin, [x0, sill, 0.0], [x1, head, z], paint);
        }
        s.panel(Skin::Satin, [a, sill, 0.0], [b, sill + 0.34, z], paint);
        s.panel(Skin::Satin, [a, head - 0.12, 0.0], [b, head, z], paint);
        s.panel(
            Skin::Satin,
            [-0.17, 1.42, z - 0.02],
            [0.17, 1.66, z],
            mix(trim, WHITE, 0.5),
        );
    } else {
        s.panel(Skin::Satin, [a, sill, 0.0], [b, head, z], paint);
        for (y0, y1) in [(0.28, 0.98), (1.12, 2.06)] {
            for (x0, x1) in [(a + 0.09, -0.05), (0.05, b - 0.09)] {
                s.panel(
                    Skin::Satin,
                    [x0, y0, z],
                    [x1, y1, z + 0.025],
                    shade(paint, 1.2),
                );
            }
        }
        s.ball(Skin::Metal, [0.0, 1.45, z + 0.04], 0.05, BRASS);
    }
    s.bar(
        Skin::Metal,
        [b - 0.05, 0.98, z + 0.05],
        [b - 0.05, 1.32, z + 0.05],
        0.016,
        BRASS,
    );
    s.panel(
        Skin::Matte,
        [-half - 0.06, 0.0, 0.0],
        [half + 0.06, sill + 0.035, 0.34],
        STONE,
    );
}

/// Porte d'une planque : porte d'immeuble encadrée de pierre, ou porte de garage à lames.
pub fn house_door(kind: Kind) -> MeshData {
    let mut s = Set::new(3);
    if kind == Kind::Garage {
        let grey: Rgb = [0.52, 0.54, 0.57];
        for x in [-1.62_f32, 1.42] {
            s.panel(Skin::Matte, [x, 0.0, 0.0], [x + 0.20, 2.75, 0.14], STONE);
        }
        s.panel(Skin::Matte, [-1.62, 2.55, 0.0], [1.62, 2.85, 0.16], STONE);
        for k in 0..12 {
            let y = 0.04 + 0.21 * k as f32;
            s.panel(
                Skin::Satin,
                [-1.42, y, 0.0],
                [1.42, y + 0.18, 0.07],
                shade(grey, if k % 2 == 0 { 1.0 } else { 0.92 }),
            );
        }
        s.panel(Skin::Metal, [-0.18, 0.72, 0.07], [0.18, 0.78, 0.11], DARK);
    } else {
        for x in [-0.98_f32, 0.72] {
            s.panel(
                Skin::Matte,
                [x, 0.0, 0.0],
                [x + 0.26, 2.66, 0.13],
                [0.80, 0.77, 0.69],
            );
        }
        s.panel(
            Skin::Matte,
            [-1.06, 2.60, 0.0],
            [1.06, 2.90, 0.20],
            [0.80, 0.77, 0.69],
        );
        leaf(&mut s, [0.12, 0.26, 0.24], BRASS, false);
        // Lanterne et plaque de numéro.
        s.panel(
            Skin::Satin,
            [0.78, 1.60, 0.13],
            [0.94, 1.76, 0.145],
            [0.14, 0.24, 0.52],
        );
        s.bar(
            Skin::Metal,
            [-0.85, 2.18, 0.13],
            [-0.85, 2.18, 0.26],
            0.014,
            DARK,
        );
        s.cube(
            Skin::Glow,
            [-0.85, 1.98, 0.27],
            [0.11, 0.18, 0.11],
            [0.95, 0.85, 0.6],
        );
    }
    let mut out = MeshData::default();
    merge(s, &mut out);
    out
}

/// Largeur de la devanture d'un lieu spécial (concession, carrosserie, armurerie).
const VENUE_W: f32 = 5.4;

/// Devanture d'un lieu spécial, porte au milieu : l'enseigne écrite est posée par `interior`
/// dans `venue_sign`.
pub fn venue_front(accent: Rgb) -> MeshData {
    let mut s = Set::new(5);
    let half = VENUE_W / 2.0;
    let paint = shade(accent, 0.75);
    let door = DOOR_W / 2.0;
    for side in [-1.0_f32, 1.0] {
        let (a, b) = if side < 0.0 {
            (-half, -door)
        } else {
            (door, half)
        };
        s.panel(Skin::Matte, [a, 0.0, 0.0], [b, SIGN_Y, BOX], paint);
        let (g0, g1) = (a + 0.26, b - 0.26);
        s.panel(Skin::Satin, [g0, 0.45, BOX], [g1, 2.30, BOX + 0.01], PANE);
        window(&mut s, (g0, g1, 0.45, 2.32), shade(paint, 0.6), STEEL);
        pilaster(&mut s, side * (half - 0.10), paint, STEEL);
    }
    leaf(&mut s, shade(paint, 0.7), STEEL, true);
    fascia(&mut s, half, paint, STEEL);
    for x in [-1.7_f32, 0.0, 1.7] {
        sconce(&mut s, x);
    }
    hanging_sign(&mut s, -half + 0.05, accent, WHITE);
    let mut out = MeshData::default();
    merge(s, &mut out);
    out
}

/// Rectangle de l'enseigne d'un lieu spécial : `(largeur, bas, hauteur, saillie)`.
pub const VENUE_SIGN: (f32, f32, f32, f32) = (4.0, SIGN_Y, 0.44, 0.095);

#[cfg(test)]
mod tests {
    use super::*;

    fn shop(slot: usize, width: f32, door_at: f32) -> Placed {
        Placed::sample(slot, width, door_at)
    }

    /// Les devantures restent devant leur mur, sous le premier étage, et légères.
    #[test]
    fn a_front_stays_on_its_wall_and_is_light() {
        for slot in 0..SIGNS.len() {
            for (w, door) in [(6.2, 2.2), (6.2, -2.2), (3.0, 0.0)] {
                let mut out = HashMap::new();
                build(&[shop(slot, w, door)], &mut out);
                let d = out.values().next().expect("un chunk");
                let n = d.indices.len() / 3;
                assert!((120..8_000).contains(&n), "{} : {n}", SIGNS[slot].label);
                assert_eq!(d.uvs.len(), d.positions.len());
                assert_eq!(d.colors.len(), d.positions.len());
                for p in &d.positions {
                    assert!(p[0].abs() <= w / 2.0 + 0.2, "{p:?}");
                    assert!(p[1] >= -1e-4 && p[1] < FRONT_TOP + 0.35, "{p:?}");
                    assert!((-1e-3..1.4).contains(&p[2]), "{p:?}");
                }
            }
        }
    }

    /// La vitrine et la porte ne se recouvrent pas, et la vitrine n'est pas bouchée par le bois.
    #[test]
    fn nothing_covers_the_window() {
        let p = shop(11, 6.2, 2.2);
        let (g0, g1, y0, y1) = p.window().expect("vitrine");
        assert!(g1 < p.door_at - DOOR_W / 2.0);
        let mut s = Set::new(1);
        front(&mut s, &p);
        let c = [g0 + (g1 - g0) * 0.36, (y0 + y1) / 2.0];
        for part in &s.parts {
            for t in part.indices.chunks(3) {
                let q = |i: usize| part.positions[t[i] as usize];
                let (lo, hi) = (0..3).fold(([f32::MAX; 2], [f32::MIN; 2]), |(lo, hi), i| {
                    let v = q(i);
                    (
                        [lo[0].min(v[0]), lo[1].min(v[1])],
                        [hi[0].max(v[0]), hi[1].max(v[1])],
                    )
                });
                let over = (0..2).all(|k| lo[k] < c[k] && hi[k] > c[k]);
                assert!(!over, "vitrine recouverte : {:?}", [q(0), q(1), q(2)]);
            }
        }
    }

    /// Toute la ville : moins de deux millions de triangles, répartis par chunk de 100 m.
    #[test]
    fn the_whole_city_stays_affordable() {
        let text = std::fs::read_to_string(crate::city::map_file()).expect("map générée");
        let map = serde_json::from_str(&text).expect("map lisible");
        let placed = super::super::shops::place(&map);
        let mut out = HashMap::new();
        build(&placed, &mut out);
        let of = |d: &MeshData| d.indices.len() / 3;
        let (total, worst) = (
            out.values().map(of).sum::<usize>(),
            out.values().map(of).max().unwrap_or(0),
        );
        println!(
            "{} devantures, {total} triangles, pire chunk {worst}",
            placed.len()
        );
        assert!(total < 2_000_000 && worst < 80_000, "{total} / {worst}");
    }

    #[test]
    fn special_doors_exist_for_every_place() {
        for d in [
            house_door(Kind::Home),
            house_door(Kind::Garage),
            venue_front([0.3, 0.4, 0.5]),
        ] {
            assert!(d.indices.len() / 3 > 60);
            assert_eq!(d.colors.len(), d.positions.len());
        }
        assert!(has_awning(1) && !has_awning(CAFE) && !has_awning(super::super::shops::BANK_FIRST));
    }
}
