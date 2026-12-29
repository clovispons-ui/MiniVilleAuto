//! Jardins et places meublés (hors plan, 24/12/2026), géométrie pure sans Bevy.
//!
//! Dans OSM, beaucoup d'espaces verts et de places piétonnes n'ont ni arbre ni banc : à l'écran,
//! de grandes surfaces vides. On les garnit d'après leur seule forme, sans aucune valeur propre à
//! une ville :
//! - pelouses peu boisées : arbres en bordure et en bosquets, bancs le long des allées (ou du bord,
//!   tournés vers l'intérieur) ;
//! - places minérales sans arbre : bacs plantés et bancs alignés à quelques mètres du bord, le
//!   centre reste libre pour la foule.
//!
//! Rien n'est posé sur une chaussée, un chemin piéton, dans un bâtiment, hors de la zone jouable
//! ni près d'un point du jeu (apparition, commissariat, garage, hôpital, repères).
//!
//! Repère : Y vers le haut, X vers l'est, Z vers le sud. Les points 2D sont `[x, z]`.

use std::collections::{HashMap, HashSet};

use mapgen::types::{Area, MapFile};

use super::geometry::MeshData;
use super::props::{Blocked, Frame, add_box, add_frustum, point_in_ring, spot_hash};
use super::roads::{dist, project};

/// Une pelouse plus petite que ça reste telle quelle (m²).
const GREEN_MIN_AREA: f32 = 400.0;
/// Au-delà de cette densité d'arbres OSM (par hectare), une pelouse est déjà boisée.
const GREEN_WOODED: f32 = 25.0;
/// Grille des arbres ajoutés (m), et décalage aléatoire de chaque point (m).
const TREE_GRID: f32 = 9.0;
const TREE_JITTER: f32 = 2.5;
/// Les arbres ajoutés vont dans cette bande le long du bord (m)...
const GREEN_EDGE: f32 = 8.0;
/// ... ou en bosquets, sur cette part du reste de la pelouse.
const GROVE_SHARE: f32 = 0.22;
/// Écart minimal entre deux arbres (m).
const TREE_GAP: f32 = 5.0;
/// Bancs : pas le long d'une allée ou du bord, recul (m), écart minimal entre deux bancs (m).
const BENCH_STEP: f32 = 40.0;
const BENCH_PATH_SIDE: f32 = 1.5;
const BENCH_EDGE_IN: f32 = 2.5;
const BENCH_GAP: f32 = 12.0;
/// Une pelouse a des bancs à partir de cette surface (m²), sauf si OSM en compte déjà au moins
/// autant par hectare.
const BENCH_MIN_AREA: f32 = 1500.0;
const BENCHED: f32 = 4.0;
/// Place minérale : surface minimale (m²), largeur moyenne minimale (m) pour écarter les simples
/// trottoirs larges, et densité d'arbres OSM (par hectare) au-delà de laquelle on n'ajoute rien.
const PLAZA_MIN_AREA: f32 = 600.0;
const PLAZA_MIN_WIDTH: f32 = 9.0;
const PLAZA_WOODED: f32 = 15.0;
/// Bacs plantés : recul depuis le bord de la place, pas entre deux bacs (m).
const PLANTER_IN: f32 = 3.5;
const PLANTER_STEP: f32 = 12.0;
/// Kiosque à journaux (P85) : un seul, à la place du premier bac, dans une place d'au moins
/// cette surface (m²).
const KIOSK_MIN_AREA: f32 = 2500.0;
/// Points de rencontre des places (npc/haunts.rs) : grille et décalage (m), part des cases
/// retenues, recul depuis le bord et écart au mobilier (m).
const MEET_GRID: f32 = 11.0;
const MEET_JITTER: f32 = 3.0;
const MEET_SHARE: f32 = 0.5;
const MEET_IN: f32 = 2.0;
const MEET_GAP: f32 = 2.2;
/// Distances libres (m) : au bord d'une chaussée, à un chemin piéton, à un point du jeu.
const ROAD_CLEAR: f32 = 2.5;
const PATH_CLEAR: f32 = 1.8;
const SPOT_CLEAR: f32 = 8.0;
/// Côté des cellules des grilles de recherche (m).
const CELL: f32 = 20.0;

const PLANTER_WOOD: [f32; 4] = [0.10, 0.20, 0.14, 1.0];
const PLANTER_RIM: [f32; 4] = [0.05, 0.10, 0.07, 1.0];
const SOIL: [f32; 4] = [0.16, 0.11, 0.07, 1.0];
const BUSH: [[f32; 4]; 3] = [
    [0.10, 0.26, 0.09, 1.0],
    [0.14, 0.30, 0.10, 1.0],
    [0.08, 0.22, 0.10, 1.0],
];
const STEM: [f32; 4] = [0.28, 0.20, 0.12, 1.0];
const COUNTER: [f32; 4] = [0.36, 0.25, 0.15, 1.0];
const SIGN_CREAM: [f32; 4] = [0.80, 0.74, 0.55, 1.0];
/// Couvertures de magazines et affiches (couleurs de sommet, linéaires).
const COVERS: [[f32; 4]; 8] = [
    [0.70, 0.08, 0.06, 1.0],
    [0.80, 0.78, 0.74, 1.0],
    [0.06, 0.14, 0.45, 1.0],
    [0.85, 0.55, 0.05, 1.0],
    [0.08, 0.08, 0.09, 1.0],
    [0.55, 0.10, 0.35, 1.0],
    [0.10, 0.40, 0.25, 1.0],
    [0.65, 0.65, 0.20, 1.0],
];

/// Ce qu'on ajoute : arbres (dessinés avec les autres arbres), bancs (repère : on regarde vers
/// +z), bacs plantés, kiosques (repère : le comptoir est vers +z) et points où des passants
/// s'arrêtent sur les places (repère : le centre est vers +z).
#[derive(Default)]
pub struct Extra {
    pub trees: Vec<[f32; 2]>,
    pub benches: Vec<Frame>,
    pub planters: Vec<[f32; 2]>,
    pub kiosks: Vec<Frame>,
    pub meets: Vec<Frame>,
}

/// Grille de points pour chercher vite le plus proche.
#[derive(Default)]
struct Points(HashMap<(i32, i32), Vec<[f32; 2]>>);

fn cell(p: [f32; 2]) -> (i32, i32) {
    ((p[0] / CELL).floor() as i32, (p[1] / CELL).floor() as i32)
}

impl Points {
    fn add(&mut self, p: [f32; 2]) {
        self.0.entry(cell(p)).or_default().push(p);
    }

    /// Un point à moins de `r` (r ≤ `CELL`) ?
    fn near(&self, p: [f32; 2], r: f32) -> bool {
        let (cx, cz) = cell(p);
        (cx - 1..=cx + 1).any(|x| {
            (cz - 1..=cz + 1).any(|z| {
                self.0
                    .get(&(x, z))
                    .is_some_and(|v| v.iter().any(|q| dist(p, *q) < r))
            })
        })
    }
}

/// Grille de segments (chaussées avec leur demi-largeur, chemins piétons).
#[derive(Default)]
struct Segments(HashMap<(i32, i32), Vec<([f32; 2], [f32; 2], f32)>>);

impl Segments {
    fn add(&mut self, a: [f32; 2], b: [f32; 2], half: f32) {
        let reach = half + CELL;
        let (x0, x1) = (a[0].min(b[0]) - reach, a[0].max(b[0]) + reach);
        let (z0, z1) = (a[1].min(b[1]) - reach, a[1].max(b[1]) + reach);
        for x in cell([x0, 0.0]).0..=cell([x1, 0.0]).0 {
            for z in cell([0.0, z0]).1..=cell([0.0, z1]).1 {
                self.0.entry((x, z)).or_default().push((a, b, half));
            }
        }
    }

    /// À moins de `margin` du bord d'un segment ? (`margin` ≤ `CELL`)
    fn near(&self, p: [f32; 2], margin: f32) -> bool {
        self.0
            .get(&cell(p))
            .is_some_and(|v| v.iter().any(|&(a, b, h)| project(p, a, b).1 < h + margin))
    }
}

/// Surface d'un anneau (m²), trous non déduits.
fn ring_area(r: &[[f32; 2]]) -> f32 {
    let n = r.len();
    (0..n)
        .map(|i| {
            let (a, b) = (r[i], r[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f32>()
        .abs()
        / 2.0
}

fn perimeter(r: &[[f32; 2]]) -> f32 {
    let n = r.len();
    (0..n).map(|i| dist(r[i], r[(i + 1) % n])).sum()
}

/// Surface utile d'une zone : l'anneau moins ses trous (m²).
fn area_of(a: &Area) -> f32 {
    ring_area(&a.outer) - a.holes.iter().map(|h| ring_area(h)).sum::<f32>()
}

fn inside(a: &Area, p: [f32; 2]) -> bool {
    point_in_ring(p, &a.outer) && !a.holes.iter().any(|h| point_in_ring(p, h))
}

/// Distance au bord de la zone (anneau et trous).
fn edge_distance(a: &Area, p: [f32; 2]) -> f32 {
    std::iter::once(&a.outer)
        .chain(&a.holes)
        .flat_map(|r| (0..r.len()).map(move |i| (r[i], r[(i + 1) % r.len()])))
        .map(|(u, v)| project(p, u, v).1)
        .fold(f32::MAX, f32::min)
}

/// Nombre pseudo-aléatoire stable dans [0, 1) pour une position et un sel.
fn noise(p: [f32; 2], salt: u64) -> f32 {
    ((spot_hash(p) ^ salt.wrapping_mul(0x9E37_79B9)) % 10_000) as f32 / 10_000.0
}

/// Points tous les `step` m le long de l'anneau, reculés de `inset` vers l'intérieur, avec la
/// normale intérieure. Les points qui sortent de la zone sont écartés.
fn inset_walk(a: &Area, inset: f32, step: f32) -> Vec<([f32; 2], [f32; 2])> {
    let r = &a.outer;
    let mut out = Vec::new();
    let mut carry = step / 2.0;
    for i in 0..r.len() {
        let (u, v) = (r[i], r[(i + 1) % r.len()]);
        let len = dist(u, v);
        if len < 1e-3 {
            continue;
        }
        let t = [(v[0] - u[0]) / len, (v[1] - u[1]) / len];
        let mid = [(u[0] + v[0]) / 2.0, (u[1] + v[1]) / 2.0];
        let left = [-t[1], t[0]];
        let n = if point_in_ring([mid[0] + left[0] * 0.5, mid[1] + left[1] * 0.5], r) {
            left
        } else {
            [t[1], -t[0]]
        };
        let mut s = carry;
        while s < len {
            let p = [
                u[0] + t[0] * s + n[0] * inset,
                u[1] + t[1] * s + n[1] * inset,
            ];
            if inside(a, p) && edge_distance(a, p) > inset - 0.5 {
                out.push((p, n));
            }
            s += step;
        }
        carry = s - len;
    }
    out
}

/// Repère d'un banc posé en `p` qui regarde vers `z` (unitaire).
fn facing(p: [f32; 2], z: [f32; 2]) -> Frame {
    Frame {
        origin: p,
        x: [-z[1], z[0]],
        z,
    }
}

/// Tout ce qu'on ajoute aux jardins et aux places de la carte.
pub(super) fn furnish(map: &MapFile, blocked: &Blocked) -> Extra {
    let play = map.play_ring();
    let mut roads = Segments::default();
    for r in &map.roads {
        for w in r.points.windows(2) {
            roads.add(w[0], w[1], r.width / 2.0);
        }
    }
    let mut paths = Segments::default();
    for f in &map.footways {
        for w in f.windows(2) {
            paths.add(w[0], w[1], 0.0);
        }
    }
    let mut spots = Points::default();
    for p in [map.spawn, map.police_station, map.garage, map.hospital]
        .into_iter()
        .chain(map.landmarks.iter().map(|l| l.pos))
    {
        spots.add(p);
    }
    let mut trees = Points::default();
    for &p in &map.trees {
        trees.add(p);
    }
    let mut benches = Points::default();
    for &p in &map.benches {
        benches.add(p);
    }
    let free = |p: [f32; 2]| {
        point_in_ring(p, &play)
            && !roads.near(p, ROAD_CLEAR)
            && !paths.near(p, PATH_CLEAR)
            && !spots.near(p, SPOT_CLEAR)
            && !blocked.in_building(p)
            && !blocked.on_water(p)
    };
    let mut out = Extra::default();
    // Les zones en double (même contour) ne sont garnies qu'une fois.
    let mut seen = HashSet::new();
    let mut fresh = |a: &Area| {
        let key = a.outer.first().map(|p| (p[0].to_bits(), p[1].to_bits()));
        seen.insert((key, a.outer.len()))
    };
    let count_trees = |a: &Area| map.trees.iter().filter(|&&p| inside(a, p)).count() as f32;

    for a in &map.green {
        let area = area_of(a);
        if area < GREEN_MIN_AREA || !fresh(a) {
            continue;
        }
        let (lo, hi) = bounds(&a.outer);
        let in_box = |p: [f32; 2]| p[0] >= lo[0] && p[0] <= hi[0] && p[1] >= lo[1] && p[1] <= hi[1];
        if count_trees(a) / (area / 1e4) < GREEN_WOODED {
            for (p, g) in grid(lo, hi, TREE_GRID, TREE_JITTER) {
                let keep = inside(a, p)
                    && (edge_distance(a, p) <= GREEN_EDGE || noise(g, 3) < GROVE_SHARE)
                    && !trees.near(p, TREE_GAP)
                    && free(p);
                if keep {
                    trees.add(p);
                    out.trees.push(p);
                }
            }
        }
        let osm_benches = map.benches.iter().filter(|&&p| inside(a, p)).count() as f32;
        if area < BENCH_MIN_AREA || osm_benches / (area / 1e4) >= BENCHED {
            continue;
        }
        // Bancs le long des allées qui traversent la pelouse, sinon le long du bord.
        let mut placed = 0;
        for f in &map.footways {
            for (p, toward) in super::props::along(f, BENCH_STEP) {
                // `toward` : direction de l'allée ; le banc se met à côté et la regarde.
                let side = [-toward[1], toward[0]];
                let b = [
                    p[0] + side[0] * BENCH_PATH_SIDE,
                    p[1] + side[1] * BENCH_PATH_SIDE,
                ];
                let ok = in_box(b)
                    && inside(a, b)
                    && !benches.near(b, BENCH_GAP)
                    && !trees.near(b, 1.5)
                    && point_in_ring(b, &play)
                    && !roads.near(b, ROAD_CLEAR)
                    && !spots.near(b, SPOT_CLEAR)
                    && !blocked.in_building(b)
                    && !blocked.on_water(b);
                if ok {
                    benches.add(b);
                    out.benches.push(facing(b, [-side[0], -side[1]]));
                    placed += 1;
                }
            }
        }
        if placed == 0 {
            for (p, n) in inset_walk(a, BENCH_EDGE_IN, BENCH_STEP) {
                if !benches.near(p, BENCH_GAP) && !trees.near(p, 1.5) && free(p) {
                    benches.add(p);
                    out.benches.push(facing(p, n));
                }
            }
        }
    }

    for a in &map.plazas {
        let area = area_of(a);
        let width = 2.0 * area / perimeter(&a.outer).max(1.0);
        if area < PLAZA_MIN_AREA || width < PLAZA_MIN_WIDTH || !fresh(a) {
            continue;
        }
        let bare = count_trees(a) / (area / 1e4) < PLAZA_WOODED;
        let row: Vec<([f32; 2], [f32; 2])> = inset_walk(a, PLANTER_IN, PLANTER_STEP / 2.0)
            .into_iter()
            .filter(|&(p, _)| bare && !trees.near(p, 3.0) && free(p))
            .collect();
        // En alternance : un bac, un banc tourné vers le centre, un bac… Dans une grande place,
        // le premier bac laisse sa place à un kiosque, comptoir vers le centre.
        let mut kiosk = area >= KIOSK_MIN_AREA;
        for (k, &(p, n)) in row.iter().enumerate() {
            if k % 2 == 0 && kiosk {
                kiosk = false;
                trees.add(p);
                benches.add(p);
                out.kiosks.push(facing(p, n));
            } else if k % 2 == 0 {
                trees.add(p);
                out.planters.push(p);
            } else if !benches.near(p, BENCH_GAP / 2.0) {
                benches.add(p);
                out.benches.push(facing(p, n));
            }
        }
        let (lo, hi) = bounds(&a.outer);
        let center = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        for (p, _) in grid(lo, hi, MEET_GRID, MEET_JITTER) {
            let toward = [center[0] - p[0], center[1] - p[1]];
            let far = toward[0].hypot(toward[1]);
            let keep = noise(p, 4) < MEET_SHARE
                && far > 1.0
                && inside(a, p)
                && edge_distance(a, p) > MEET_IN
                && !trees.near(p, MEET_GAP)
                && !benches.near(p, MEET_GAP)
                && free(p);
            if keep {
                out.meets
                    .push(facing(p, [toward[0] / far, toward[1] / far]));
            }
        }
    }
    out
}

/// Coins opposés du rectangle qui contient l'anneau.
fn bounds(ring: &[[f32; 2]]) -> ([f32; 2], [f32; 2]) {
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in ring {
        lo = [lo[0].min(p[0]), lo[1].min(p[1])];
        hi = [hi[0].max(p[0]), hi[1].max(p[1])];
    }
    (lo, hi)
}

/// Un point au hasard (stable) par case de `step` m entre `lo` et `hi`, et le centre de la case.
fn grid(
    lo: [f32; 2],
    hi: [f32; 2],
    step: f32,
    jitter: f32,
) -> impl Iterator<Item = ([f32; 2], [f32; 2])> {
    let (nx, nz) = (
        ((hi[0] - lo[0]) / step) as i32,
        ((hi[1] - lo[1]) / step) as i32,
    );
    (0..=nx).flat_map(move |i| {
        (0..=nz).map(move |k| {
            let g = [
                lo[0] + step * (i as f32 + 0.5),
                lo[1] + step * (k as f32 + 0.5),
            ];
            let p = [
                g[0] + jitter * (2.0 * noise(g, 1) - 1.0),
                g[1] + jitter * (2.0 * noise(g, 2) - 1.0),
            ];
            (p, g)
        })
    })
}

/// Emprise d'un bac planté (`add_planter`) : un mètre de côté.
pub(super) fn planter_solid(p: [f32; 2]) -> super::solids::Solid {
    let f = Frame {
        origin: p,
        x: [1.0, 0.0],
        z: [0.0, 1.0],
    };
    super::solids::Solid::boxed(f, (0.0, 0.0), (1.0, 1.0), 1.0)
}

/// Emprise d'un kiosque (`add_kiosk`) : son socle, 2,8 × 2 m, toit compris (3,1 m).
pub(super) fn kiosk_solid(f: Frame) -> super::solids::Solid {
    super::solids::Solid::boxed(f, (0.0, 0.0), (2.8, 2.0), 3.1)
}

/// Kiosque à journaux (2,6 × 1,8 m, 3,5 m de haut) : socle, parois de fonte peinte `iron`,
/// affiches sur les côtés, comptoir ouvert vers +z avec un mur de magazines au fond, auvent,
/// bandeau d'enseigne crème et toit en gradins coiffé d'un épi.
pub(super) fn add_kiosk(d: &mut MeshData, f: Frame, iron: [f32; 4]) {
    let h = spot_hash(f.origin);
    let cover = |k: u64| COVERS[((h >> (k % 48)) as usize + k as usize) % COVERS.len()];
    let dark = [iron[0] * 0.6, iron[1] * 0.6, iron[2] * 0.6, 1.0];
    add_box(d, f, (0.0, 0.0), 0.0, (2.8, 0.12, 2.0), dark);
    add_box(d, f, (0.0, -0.87), 0.12, (2.6, 2.2, 0.06), iron);
    for sx in [-1.27, 1.27] {
        add_box(d, f, (sx, 0.0), 0.12, (0.06, 2.2, 1.8), iron);
        add_box(d, f, (sx, 0.87), 0.12, (0.14, 2.2, 0.14), iron);
        // Affiche sous verre sur le flanc.
        let out = sx + 0.04 * sx.signum();
        add_box(
            d,
            f,
            (out, -0.05),
            0.75,
            (0.02, 1.2, 1.3),
            cover(sx as u64 + 3),
        );
    }
    add_box(d, f, (0.0, 0.87), 0.12, (2.4, 0.83, 0.06), iron);
    add_box(d, f, (0.0, 0.98), 0.95, (2.5, 0.05, 0.32), COUNTER);
    // Mur de magazines au fond, trois rangées ; une pile de quotidiens sur le comptoir.
    for (row, y) in [1.05, 1.42, 1.79].into_iter().enumerate() {
        for k in 0..8 {
            let x = -1.05 + 0.3 * k as f32;
            add_box(
                d,
                f,
                (x, -0.82),
                y,
                (0.26, 0.34, 0.025),
                cover((row * 8 + k) as u64),
            );
        }
    }
    for k in 0..5 {
        let x = -0.9 + 0.45 * k as f32;
        add_box(d, f, (x, 1.0), 1.0, (0.36, 0.05, 0.26), cover(30 + k));
    }
    // Auvent, bandeau, toit en gradins et épi.
    add_box(d, f, (0.0, 1.2), 2.2, (2.7, 0.05, 0.6), iron);
    add_box(d, f, (0.0, 0.0), 2.32, (2.9, 0.36, 2.1), iron);
    add_box(d, f, (0.0, 1.06), 2.39, (2.3, 0.2, 0.02), SIGN_CREAM);
    add_box(d, f, (0.0, 0.0), 2.68, (2.7, 0.16, 1.9), iron);
    add_box(d, f, (0.0, 0.0), 2.84, (2.2, 0.15, 1.45), iron);
    add_box(d, f, (0.0, 0.0), 2.99, (1.5, 0.12, 0.9), iron);
    add_frustum(d, f.origin, 3.11, (0.13, 0.0, 0.45), 6, iron);
}

/// Bac planté : caisse vert sombre à montants, terre et arbuste taillé en boule sur sa tige.
pub(super) fn add_planter(d: &mut MeshData, p: [f32; 2]) {
    let f = Frame {
        origin: p,
        x: [1.0, 0.0],
        z: [0.0, 1.0],
    };
    let h = spot_hash(p);
    add_box(d, f, (0.0, 0.0), 0.0, (1.0, 0.85, 1.0), PLANTER_WOOD);
    for (x, z) in [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)] {
        add_box(d, f, (x, z), 0.0, (0.09, 0.95, 0.09), PLANTER_RIM);
        add_frustum(d, f.at(x, z), 0.95, (0.05, 0.0, 0.08), 4, PLANTER_RIM);
    }
    add_box(d, f, (0.0, 0.0), 0.85, (0.92, 0.03, 0.92), SOIL);
    let s = 0.85 + (h % 30) as f32 / 100.0;
    let leaves = BUSH[((h >> 5) % BUSH.len() as u64) as usize];
    add_frustum(d, p, 0.85, (0.05, 0.04, 0.9 * s), 5, STEM);
    add_frustum(
        d,
        p,
        0.85 + 0.75 * s,
        (0.25 * s, 0.62 * s, 0.45 * s),
        8,
        leaves,
    );
    add_frustum(
        d,
        p,
        0.85 + 1.2 * s,
        (0.62 * s, 0.22 * s, 0.5 * s),
        8,
        leaves,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(c: [f32; 2], half: f32) -> Area {
        Area {
            outer: vec![
                [c[0] - half, c[1] + half],
                [c[0] + half, c[1] + half],
                [c[0] + half, c[1] - half],
                [c[0] - half, c[1] - half],
            ],
            holes: Vec::new(),
        }
    }

    fn empty_map() -> MapFile {
        let text = std::fs::read_to_string(crate::city::map_file()).expect("map générée");
        let mut m: MapFile = serde_json::from_str(&text).expect("map lisible");
        m.trees.clear();
        m.tree_rows.clear();
        m.benches.clear();
        m.roads.clear();
        m.buildings.clear();
        m.footways.clear();
        m.landmarks.clear();
        m.green.clear();
        m.plazas.clear();
        m
    }

    #[test]
    fn helpers_measure_shapes() {
        let a = square([0.0, 0.0], 10.0);
        assert!((area_of(&a) - 400.0).abs() < 1e-3);
        assert!((perimeter(&a.outer) - 80.0).abs() < 1e-3);
        assert!((edge_distance(&a, [0.0, 0.0]) - 10.0).abs() < 1e-3);
        assert!((edge_distance(&a, [7.0, 0.0]) - 3.0).abs() < 1e-3);
        // Les points reculés restent dedans, à la bonne distance du bord, normale vers le centre.
        let walk = inset_walk(&a, 3.0, 4.0);
        assert!(walk.len() >= 8);
        for (p, n) in walk {
            assert!((edge_distance(&a, p) - 3.0).abs() < 0.6, "{p:?}");
            assert!(p[0] * n[0] + p[1] * n[1] < 0.0, "{p:?} {n:?}");
        }
    }

    /// Une pelouse nue reçoit des arbres en bordure et des bancs ; une place minérale, des bacs
    /// et des bancs à quelques mètres du bord, le centre restant libre.
    #[test]
    fn empty_lawns_and_squares_get_furnished() {
        let mut map = empty_map();
        let c = map.spawn;
        let lawn = [c[0] + 200.0, c[1]];
        let plaza = [c[0] - 200.0, c[1]];
        map.green = vec![square(lawn, 40.0), square(lawn, 40.0)];
        map.plazas = vec![square(plaza, 30.0)];
        let blocked = Blocked::new(&map);
        let extra = furnish(&map, &blocked);
        let near =
            |p: [f32; 2], c: [f32; 2], h: f32| (p[0] - c[0]).abs() <= h && (p[1] - c[1]).abs() <= h;
        let lawn_trees: Vec<_> = extra
            .trees
            .iter()
            .filter(|p| near(**p, lawn, 40.0))
            .collect();
        // 0,64 ha : la bordure de 8 m et des bosquets, pas toute la pelouse.
        assert!(
            lawn_trees.len() >= 25 && lawn_trees.len() <= 70,
            "{}",
            lawn_trees.len()
        );
        for (i, a) in extra.trees.iter().enumerate() {
            for b in &extra.trees[i + 1..] {
                assert!(dist(*a, *b) >= TREE_GAP - 1e-3, "{a:?} {b:?}");
            }
        }
        assert!(extra.benches.iter().any(|b| near(b.origin, lawn, 40.0)));
        let planters: Vec<_> = extra
            .planters
            .iter()
            .filter(|p| near(**p, plaza, 30.0))
            .collect();
        assert!(planters.len() >= 6, "{}", planters.len());
        let area = square(plaza, 30.0);
        for p in &planters {
            assert!((edge_distance(&area, **p) - PLANTER_IN).abs() < 0.6);
        }
        assert!(extra.benches.iter().any(|b| near(b.origin, plaza, 30.0)));
        // 0,36 ha : un kiosque, au bord, comptoir vers le centre, loin des bacs.
        let kiosks: Vec<_> = extra
            .kiosks
            .iter()
            .filter(|k| near(k.origin, plaza, 30.0))
            .collect();
        assert_eq!(kiosks.len(), 1);
        let k = kiosks[0];
        assert!((edge_distance(&area, k.origin) - PLANTER_IN).abs() < 0.6);
        let to_center = [plaza[0] - k.origin[0], plaza[1] - k.origin[1]];
        assert!(to_center[0] * k.z[0] + to_center[1] * k.z[1] > 0.0);
        assert!(planters.iter().all(|p| dist(**p, k.origin) > 4.0));
        // Les bancs de la place regardent vers son centre.
        for b in extra.benches.iter().filter(|b| near(b.origin, plaza, 30.0)) {
            let to_center = [plaza[0] - b.origin[0], plaza[1] - b.origin[1]];
            assert!(to_center[0] * b.z[0] + to_center[1] * b.z[1] > 0.0);
        }
        // Rien près du point d'apparition.
        assert!(extra.trees.iter().all(|p| dist(*p, c) > SPOT_CLEAR));
    }

    /// Une pelouse déjà boisée, une petite pelouse ou un trottoir large restent tels quels.
    #[test]
    fn wooded_small_or_narrow_spaces_stay_as_they_are() {
        let mut map = empty_map();
        let c = [map.spawn[0] + 300.0, map.spawn[1]];
        let wood = square(c, 30.0);
        map.trees = (0..40)
            .map(|i| {
                [
                    c[0] - 25.0 + (i % 8) as f32 * 7.0,
                    c[1] - 20.0 + (i / 8) as f32 * 9.0,
                ]
            })
            .collect();
        map.green = vec![wood, square([c[0], c[1] + 100.0], 9.0)];
        map.plazas = vec![Area {
            outer: vec![
                [c[0] - 100.0, c[1] - 200.0],
                [c[0] + 100.0, c[1] - 200.0],
                [c[0] + 100.0, c[1] - 194.0],
                [c[0] - 100.0, c[1] - 194.0],
            ],
            holes: Vec::new(),
        }];
        let blocked = Blocked::new(&map);
        let extra = furnish(&map, &blocked);
        assert!(extra.trees.is_empty(), "{}", extra.trees.len());
        assert!(extra.planters.is_empty());
    }

    #[test]
    fn a_planter_stands_on_the_ground() {
        let mut d = MeshData::default();
        add_planter(&mut d, [3.0, 4.0]);
        assert!(d.positions.iter().all(|p| p[1] >= 0.0 && p[1] < 3.0));
        assert!(
            d.positions
                .iter()
                .all(|p| dist([p[0], p[2]], [3.0, 4.0]) < 1.2)
        );
        assert_eq!(d.colors.len(), d.positions.len());
    }

    /// Sur la vraie carte : des ajouts, mais raisonnables pour le budget.
    #[test]
    fn a_kiosk_stands_in_its_footprint() {
        let f = Frame {
            origin: [5.0, -3.0],
            x: [0.0, 1.0],
            z: [-1.0, 0.0],
        };
        let mut d = MeshData::default();
        add_kiosk(&mut d, f, [0.1, 0.2, 0.15, 1.0]);
        assert!(!d.is_empty());
        for p in &d.positions {
            assert!(p[1] >= 0.0 && p[1] <= 3.6, "hauteur {}", p[1]);
            assert!(dist([p[0], p[2]], f.origin) < 2.1, "{p:?}");
        }
        // Le comptoir (et l'auvent) dépassent du côté +z local, ici vers -x.
        let front = d
            .positions
            .iter()
            .map(|p| -(p[0] - 5.0))
            .fold(0.0f32, f32::max);
        let back = d
            .positions
            .iter()
            .map(|p| p[0] - 5.0)
            .fold(0.0f32, f32::max);
        assert!(front > back + 0.2, "avant {front}, arrière {back}");
    }

    #[test]
    fn real_map_gets_a_reasonable_amount() {
        let text = std::fs::read_to_string(crate::city::map_file()).expect("map générée");
        let map: MapFile = serde_json::from_str(&text).expect("map lisible");
        let blocked = Blocked::new(&map);
        let extra = furnish(&map, &blocked);
        println!(
            "ajouts : {} arbres, {} bancs, {} bacs, {} kiosques",
            extra.trees.len(),
            extra.benches.len(),
            extra.planters.len(),
            extra.kiosks.len()
        );
        assert!(!extra.kiosks.is_empty() && extra.kiosks.len() < 120);
        assert!(!extra.trees.is_empty() && !extra.benches.is_empty());
        assert!(
            extra.trees.len() < map.trees.len(),
            "pas plus que les arbres OSM"
        );
        assert!(extra.planters.len() < 1500);
    }
}
