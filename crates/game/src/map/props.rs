//! Végétation et mobilier urbain (P28), géométrie pure sans Bevy.
//!
//! Aucun modèle téléchargé : tout est généré (boîtes, troncs, cônes) en couleurs de sommet,
//! fusionné par chunk de route (un seul mesh et un seul matériau pour tout le décor).
//! Arbres : points et alignements OSM. Lampadaires : tous les `LAMP_STEP` m le long des rues.
//! Feux tricolores : aux nœuds OSM rattachés au graphe. Bancs et abribus : points OSM.
//!
//! Repère : Y vers le haut, X vers l'est, Z vers le sud. Les points 2D sont `[x, z]`.

use std::collections::HashMap;

use mapgen::types::{MapFile, Road};

use super::geometry::{MeshData, chunk_of, ring_centroid};
use super::roads::{CURB_H, dist, junctions, point_at, project, road_chunk_of};
use super::shopfront::has_awning;
use super::shops::{CAFE, Placed, RESTAURANT};

/// Distance entre deux lampadaires d'une même rue, et décalage du pied depuis le bord (m).
pub(super) const LAMP_STEP: f32 = 25.0;
pub(super) const LAMP_SETBACK: f32 = 1.0;
const LAMP_H: f32 = 6.0;
/// Pas des arbres d'un alignement (m).
const TREE_ROW_STEP: f32 = 8.0;
/// Classes de rue sans lampadaire.
pub(super) const NO_LAMPS: [&str; 1] = ["service"];
/// Marge autour d'un carrefour sans lampadaire, en plus de sa demi-largeur (m).
const LAMP_JUNCTION_MARGIN: f32 = 3.0;
/// Un banc ou un abribus s'oriente sur la rue la plus proche si elle est à moins de (m).
const FACE_ROAD_MAX: f32 = 15.0;
/// Feu : hauteur du mât, recul avant le carrefour au-delà de la ligne d'arrêt, décalage latéral (m).
const SIGNAL_POLE_H: f32 = 3.4;
const SIGNAL_BACK: f32 = 0.5;
const SIGNAL_SIDE: f32 = 0.9;

const TRUNK: [f32; 4] = [0.30, 0.20, 0.12, 1.0];
const LEAVES: [[f32; 4]; 3] = [
    [0.16, 0.34, 0.12, 1.0],
    [0.20, 0.40, 0.14, 1.0],
    [0.26, 0.42, 0.16, 1.0],
];
const METAL: [f32; 4] = [0.16, 0.17, 0.18, 1.0];
const LAMP_HEAD: [f32; 4] = [0.85, 0.82, 0.70, 1.0];
const WOOD: [f32; 4] = [0.45, 0.30, 0.16, 1.0];
const SHELTER: [f32; 4] = [0.22, 0.30, 0.36, 1.0];

/// Un feu : position de la lentille (qui change de couleur) et orientation.
#[derive(Debug, Clone, PartialEq)]
pub struct Lens {
    pub pos: [f32; 3],
    /// Angle autour de Y : le +Z local de la lentille regarde les voitures qui arrivent.
    pub yaw: f32,
    pub node: u32,
    /// Groupe d'approches (0 ou 1) : deux groupes qui se croisent ne sont jamais verts ensemble.
    pub group: u8,
}

/// Tout le décor : un mesh par chunk de route, plus les lentilles à animer.
#[derive(Default)]
pub struct Props {
    pub chunks: HashMap<(i32, i32), MeshData>,
    /// Têtes des lampadaires, à part : leur matériau est émissif la nuit.
    pub heads: HashMap<(i32, i32), MeshData>,
    /// Centre de chaque tête de lampadaire (m) : la source de lumière de la nuit (P61).
    pub lamps: Vec<[f32; 3]>,
    pub lenses: Vec<Lens>,
    /// Panneaux d'affichage des abribus (P62).
    pub ads: Vec<super::neon::AdSpot>,
}

/// Repère local d'un objet : `x` le long de la rue, `z` vers l'avant (vers la rue).
#[derive(Clone, Copy)]
pub(super) struct Frame {
    pub(super) origin: [f32; 2],
    pub(super) x: [f32; 2],
    pub(super) z: [f32; 2],
}

impl Frame {
    pub(super) fn at(&self, lx: f32, lz: f32) -> [f32; 2] {
        [
            self.origin[0] + self.x[0] * lx + self.z[0] * lz,
            self.origin[1] + self.x[1] * lx + self.z[1] * lz,
        ]
    }
}

/// Donne `color` aux sommets ajoutés depuis `from` (le mesh du décor est tout en couleurs).
fn paint(d: &mut MeshData, from: usize, color: [f32; 4]) {
    d.colors.resize(d.positions.len(), color);
    debug_assert!(from <= d.positions.len());
}

/// Boîte dans un repère : centre `(cx, cz)` local, base à `y0`, taille `(w, h, l)`.
pub(super) fn add_box(
    d: &mut MeshData,
    f: Frame,
    (cx, cz): (f32, f32),
    y0: f32,
    (w, h, l): (f32, f32, f32),
    color: [f32; 4],
) {
    let from = d.positions.len();
    let c = |sx: f32, sy: f32, sz: f32| {
        let p = f.at(cx + sx * w / 2.0, cz + sz * l / 2.0);
        [p[0], y0 + sy * h, p[1]]
    };
    let nx = [f.x[0], 0.0, f.x[1]];
    let nz = [f.z[0], 0.0, f.z[1]];
    let neg = |n: [f32; 3]| [-n[0], -n[1], -n[2]];
    let faces: [([[f32; 3]; 4], [f32; 3]); 6] = [
        (
            [c(1., 0., -1.), c(1., 0., 1.), c(1., 1., 1.), c(1., 1., -1.)],
            nx,
        ),
        (
            [
                c(-1., 0., -1.),
                c(-1., 0., 1.),
                c(-1., 1., 1.),
                c(-1., 1., -1.),
            ],
            neg(nx),
        ),
        (
            [c(-1., 0., 1.), c(1., 0., 1.), c(1., 1., 1.), c(-1., 1., 1.)],
            nz,
        ),
        (
            [
                c(-1., 0., -1.),
                c(1., 0., -1.),
                c(1., 1., -1.),
                c(-1., 1., -1.),
            ],
            neg(nz),
        ),
        (
            [
                c(-1., 1., -1.),
                c(1., 1., -1.),
                c(1., 1., 1.),
                c(-1., 1., 1.),
            ],
            [0., 1., 0.],
        ),
        (
            [
                c(-1., 0., -1.),
                c(1., 0., -1.),
                c(1., 0., 1.),
                c(-1., 0., 1.),
            ],
            [0., -1., 0.],
        ),
    ];
    for (q, n) in faces {
        d.push_triangle([q[0], q[1], q[2]], n);
        d.push_triangle([q[0], q[2], q[3]], n);
    }
    paint(d, from, color);
}

/// Tronc de cône vertical (cône si `r_top` ≈ 0), `sides` côtés, avec un couvercle plat dessus.
pub(super) fn add_frustum(
    d: &mut MeshData,
    base: [f32; 2],
    y0: f32,
    (r_bot, r_top, h): (f32, f32, f32),
    sides: u32,
    color: [f32; 4],
) {
    let from = d.positions.len();
    let ring = |r: f32, y: f32, i: u32| {
        let t = std::f32::consts::TAU * i as f32 / sides as f32;
        [base[0] + r * t.cos(), y, base[1] + r * t.sin()]
    };
    let slope = (r_bot - r_top) / h;
    for i in 0..sides {
        let (a0, a1) = (ring(r_bot, y0, i), ring(r_bot, y0, i + 1));
        let (b0, b1) = (ring(r_top, y0 + h, i), ring(r_top, y0 + h, i + 1));
        let t = std::f32::consts::TAU * (i as f32 + 0.5) / sides as f32;
        let n = [t.cos(), slope, t.sin()];
        d.push_triangle([a0, a1, b1], n);
        if r_top > 1e-3 {
            d.push_triangle([a0, b1, b0], n);
            d.push_triangle([[base[0], y0 + h, base[1]], b0, b1], [0., 1., 0.]);
        }
    }
    paint(d, from, color);
}

/// Arbre : tronc et deux étages de feuillage (conifère, ou couronne `round`), taille et teinte tirées de `h` (hash stable).
fn add_tree(d: &mut MeshData, p: [f32; 2], h: u64, round: bool) {
    let s = 0.8 + (h % 50) as f32 / 100.0;
    let leaves = LEAVES[((h >> 8) % LEAVES.len() as u64) as usize];
    add_frustum(d, p, 0.0, (0.18 * s, 0.12 * s, 2.6 * s), 6, TRUNK);
    if round {
        add_frustum(d, p, 2.0 * s, (0.7 * s, 1.9 * s, 1.5 * s), 8, leaves);
        add_frustum(d, p, 3.5 * s, (1.9 * s, 0.8 * s, 1.9 * s), 8, leaves);
        return;
    }
    add_frustum(d, p, 1.7 * s, (1.7 * s, 0.0, 2.6 * s), 8, leaves);
    add_frustum(d, p, 3.2 * s, (1.2 * s, 0.0, 2.0 * s), 8, leaves);
}

/// Repère d'un lampadaire : `z` vers la rue (`toward` : direction unitaire).
fn lamp_frame(p: [f32; 2], toward: [f32; 2]) -> Frame {
    Frame {
        origin: p,
        x: [-toward[1], toward[0]],
        z: toward,
    }
}

/// Lampadaire : mât et bras vers la rue.
fn add_lamp_pole(d: &mut MeshData, p: [f32; 2], toward: [f32; 2]) {
    add_frustum(d, p, 0.0, (0.08, 0.05, LAMP_H), 6, METAL);
    let f = lamp_frame(p, toward);
    add_box(d, f, (0.0, 0.7), LAMP_H - 0.1, (0.08, 0.08, 1.5), METAL);
}

/// Tête du lampadaire (la partie qui brille la nuit).
fn add_lamp_head(d: &mut MeshData, p: [f32; 2], toward: [f32; 2]) {
    let f = lamp_frame(p, toward);
    add_box(
        d,
        f,
        (0.0, 1.35),
        LAMP_H - 0.15,
        (0.3, 0.12, 0.6),
        LAMP_HEAD,
    );
}

/// Banc : assise, dossier et deux pieds. Le dossier est du côté opposé à la rue.
fn add_bench(d: &mut MeshData, f: Frame) {
    add_box(d, f, (0.0, 0.0), 0.42, (1.6, 0.06, 0.45), WOOD);
    add_box(d, f, (0.0, -0.2), 0.48, (1.6, 0.4, 0.05), WOOD);
    for sx in [-0.7, 0.7] {
        add_box(d, f, (sx, 0.0), 0.0, (0.06, 0.42, 0.4), METAL);
    }
}

/// Position du fond de l'abribus le long de `z` local (m) : le panneau d'affichage s'y colle.
const SHELTER_BACK: f32 = -0.75;

/// Abribus : toit, fond et deux côtés vitrés, deux poteaux.
fn add_shelter(d: &mut MeshData, f: Frame) {
    add_box(d, f, (0.0, 0.0), 2.4, (3.2, 0.1, 1.6), SHELTER);
    add_box(d, f, (0.0, SHELTER_BACK), 0.0, (3.0, 2.4, 0.06), SHELTER);
    for sx in [-1.5, 1.5] {
        add_box(d, f, (sx, 0.0), 0.0, (0.06, 2.4, 1.5), SHELTER);
    }
    add_box(d, f, (0.0, 0.0), 0.45, (1.8, 0.06, 0.4), WOOD);
}

/// Vrai si `p` est dans l'anneau (nombre de croisements d'un rayon vers +x).
pub fn point_in_ring(p: [f32; 2], ring: &[[f32; 2]]) -> bool {
    let mut inside = false;
    let mut j = ring.len().wrapping_sub(1);
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[j]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Bâtiments rangés par chunk (centroïde), pour savoir vite si un point est dans l'un d'eux.
pub(super) struct Blocked<'a> {
    buildings: HashMap<(i32, i32), Vec<&'a [[f32; 2]]>>,
    roads: &'a [Road],
}

impl<'a> Blocked<'a> {
    pub(super) fn new(map: &'a MapFile) -> Self {
        let mut buildings: HashMap<(i32, i32), Vec<&[[f32; 2]]>> = HashMap::new();
        for b in &map.buildings {
            buildings
                .entry(chunk_of(ring_centroid(&b.outer)))
                .or_default()
                .push(&b.outer);
        }
        Self {
            buildings,
            roads: &map.roads,
        }
    }

    /// Dans un bâtiment (chunk voisin compris : un grand bâtiment déborde de son chunk).
    pub(super) fn in_building(&self, p: [f32; 2]) -> bool {
        let (cx, cz) = chunk_of(p);
        (cx - 1..=cx + 1).any(|x| {
            (cz - 1..=cz + 1).any(|z| {
                self.buildings
                    .get(&(x, z))
                    .is_some_and(|v| v.iter().any(|r| point_in_ring(p, r)))
            })
        })
    }

    /// Sur la chaussée d'une route.
    pub(super) fn on_road(&self, p: [f32; 2]) -> bool {
        self.roads.iter().any(|r| {
            r.points
                .windows(2)
                .any(|w| project(p, w[0], w[1]).1 < r.width / 2.0)
        })
    }
}

/// Points régulièrement espacés le long d'une polyligne, avec la tangente unitaire.
pub fn along(points: &[[f32; 2]], step: f32) -> Vec<([f32; 2], [f32; 2])> {
    let mut out = Vec::new();
    let mut s = step / 2.0;
    while let Some(pt) = point_at(points, s) {
        out.push(pt);
        s += step;
    }
    out
}

/// Pieds des lampadaires : (position, direction vers la rue). Une rue sur deux côtés, en
/// alternance ; pas de lampadaire dans un carrefour.
pub fn lamp_spots(roads: &[Road], junctions: &[([f32; 2], f32)]) -> Vec<([f32; 2], [f32; 2])> {
    let mut out = Vec::new();
    for r in roads
        .iter()
        .filter(|r| !NO_LAMPS.contains(&r.class.as_str()))
    {
        for (i, (q, t)) in along(&r.points, LAMP_STEP).into_iter().enumerate() {
            if junctions
                .iter()
                .any(|&(j, rad)| dist(q, j) < rad + LAMP_JUNCTION_MARGIN)
            {
                continue;
            }
            // Côté droit (+1) ou gauche (-1) de la rue ; `toward` regarde le centre de la rue.
            let side = if i % 2 == 0 { 1.0 } else { -1.0 };
            let right = [t[1], -t[0]];
            let off = r.width / 2.0 + LAMP_SETBACK;
            let p = [q[0] + right[0] * off * side, q[1] + right[1] * off * side];
            out.push((p, [-right[0] * side, -right[1] * side]));
        }
    }
    out
}

/// Repère d'un banc ou d'un abribus en `p` : `x` le long de la rue la plus proche, `z` vers
/// elle. Sans rue à moins de `FACE_ROAD_MAX`, repère aligné sur les axes.
fn frame_facing_road(roads: &[Road], p: [f32; 2]) -> Frame {
    let best = roads
        .iter()
        .flat_map(|r| r.points.windows(2).map(|w| (w[0], w[1])))
        .map(|(a, b)| (project(p, a, b), a, b))
        .min_by(|x, y| x.0.1.total_cmp(&y.0.1));
    if let Some(((c, d), a, b)) = best
        && d < FACE_ROAD_MAX
        && d > 1e-3
    {
        let len = dist(a, b).max(1e-6);
        let t = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
        let z = [(c[0] - p[0]) / d, (c[1] - p[1]) / d];
        // Repère direct : x = z tourné d'un quart de tour, quel que soit le sens de la route.
        let x = if t[0] * -z[1] + t[1] * z[0] >= 0.0 {
            [-z[1], z[0]]
        } else {
            [z[1], -z[0]]
        };
        return Frame { origin: p, x, z };
    }
    Frame {
        origin: p,
        x: [1.0, 0.0],
        z: [0.0, 1.0],
    }
}

/// Hash stable d'une position (teinte et taille d'un arbre).
pub(super) fn spot_hash(p: [f32; 2]) -> u64 {
    let (x, z) = (p[0].to_bits() as u64, p[1].to_bits() as u64);
    (x.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ z.wrapping_mul(0xC2B2_AE3D_27D4_EB4F)) >> 7
}

/// Terrasses (P64) : une table (1 à 3 selon la largeur de l'enseigne) à `TERRACE_OUT` m du mur, deux
/// chaises par table, un parasol sur la première. Tout est de la géométrie à couleurs de sommet.
const TERRACE_OUT: f32 = 1.5;
const TABLE_SPACING: f32 = 1.5;
const TABLE_H: f32 = 0.72;
const TABLE_R: f32 = 0.36;
const CHAIR_GAP: f32 = 0.55;
const CHAIR_SEAT: f32 = 0.46;
const PARASOL_R: f32 = 1.25;
const TABLE_TOP: [f32; 4] = [0.60, 0.56, 0.48, 1.0];
const CHAIR_COLOR: [f32; 4] = [0.14, 0.15, 0.16, 1.0];
const PARASOLS: [[f32; 4]; 4] = [
    [0.70, 0.12, 0.10, 1.0],
    [0.10, 0.38, 0.22, 1.0],
    [0.88, 0.80, 0.62, 1.0],
    [0.12, 0.22, 0.48, 1.0],
];
/// Sacs-poubelles : un commerce sur `BAG_ONE_IN` en a, posés à côté de l'enseigne.
const BAG_ONE_IN: u64 = 3;
const BAG_COLORS: [[f32; 4]; 3] = [
    [0.07, 0.07, 0.08, 1.0],
    [0.08, 0.18, 0.10, 1.0],
    [0.12, 0.15, 0.32, 1.0],
];

/// Nombre de tables d'une terrasse pour une enseigne de largeur `width` (m).
pub fn tables_for(width: f32) -> usize {
    ((width / TABLE_SPACING).floor() as usize).clamp(1, 3)
}

/// Repère d'un commerce : origine au milieu de l'enseigne sur le mur, `x` le long du mur, `z` vers la rue.
fn shop_frame(p: &Placed) -> Frame {
    let (bl, br) = (p.sign[0], p.sign[1]);
    let len = (br[0] - bl[0]).hypot(br[2] - bl[2]).max(1e-6);
    Frame {
        origin: [(bl[0] + br[0]) / 2.0, (bl[2] + br[2]) / 2.0],
        x: [(br[0] - bl[0]) / len, (br[2] - bl[2]) / len],
        z: [p.normal[0], p.normal[2]],
    }
}

fn add_chair(d: &mut MeshData, f: Frame, x: f32, z: f32, facing: f32) {
    // `facing` = +1 : le dossier est du côté +z de l'assise.
    add_box(
        d,
        f,
        (x, z),
        CURB_H + CHAIR_SEAT - 0.04,
        (0.4, 0.04, 0.4),
        CHAIR_COLOR,
    );
    add_box(
        d,
        f,
        (x, z + facing * 0.19),
        CURB_H + CHAIR_SEAT,
        (0.4, 0.42, 0.04),
        CHAIR_COLOR,
    );
    for (dx, dz) in [(-0.17, -0.17), (0.17, -0.17), (-0.17, 0.17), (0.17, 0.17)] {
        add_box(
            d,
            f,
            (x + dx, z + dz),
            CURB_H,
            (0.03, CHAIR_SEAT - 0.04, 0.03),
            CHAIR_COLOR,
        );
    }
}

/// Terrasses des cafés et restaurants, et sacs-poubelles à côté des commerces, par chunk de route.
pub fn street_furniture(placed: &[Placed]) -> HashMap<(i32, i32), MeshData> {
    let mut out: HashMap<(i32, i32), MeshData> = HashMap::new();
    for p in placed {
        let f = shop_frame(p);
        let h = spot_hash(f.origin);
        let d = out.entry(road_chunk_of(f.origin)).or_default();
        if p.slot == CAFE || p.slot == RESTAURANT {
            let count =
                tables_for((p.sign[1][0] - p.sign[0][0]).hypot(p.sign[1][2] - p.sign[0][2]));
            for i in 0..count {
                let x = p.clear_side() + (i as f32 - (count as f32 - 1.0) / 2.0) * TABLE_SPACING;
                let at = f.at(x, TERRACE_OUT);
                add_frustum(d, at, CURB_H, (0.04, 0.04, TABLE_H), 6, METAL);
                add_frustum(
                    d,
                    at,
                    CURB_H + TABLE_H,
                    (TABLE_R, TABLE_R, 0.035),
                    10,
                    TABLE_TOP,
                );
                add_chair(d, f, x, TERRACE_OUT - CHAIR_GAP, -1.0);
                add_chair(d, f, x, TERRACE_OUT + CHAIR_GAP, 1.0);
                if i == 0 && !has_awning(p.slot) {
                    let color = PARASOLS[(h >> 3) as usize % PARASOLS.len()];
                    add_frustum(d, at, CURB_H, (0.03, 0.03, 2.3), 5, METAL);
                    add_frustum(d, at, CURB_H + 1.95, (PARASOL_R, 0.04, 0.4), 8, color);
                }
            }
        }
        if h.is_multiple_of(BAG_ONE_IN) {
            let side = if (h >> 9) & 1 == 0 { -1.0 } else { 1.0 };
            let base = side * (p.width / 2.0 + 0.7);
            for k in 0..3u64 {
                let jitter = ((h >> (12 + 4 * k)) & 7) as f32 / 7.0;
                let at = f.at(base + (k as f32 - 1.0) * 0.32, 0.3 + 0.12 * jitter);
                let color = BAG_COLORS[((h >> (20 + 3 * k)) % 3) as usize];
                add_frustum(
                    d,
                    at,
                    CURB_H,
                    (0.2 + 0.05 * jitter, 0.09, 0.42 + 0.12 * jitter),
                    7,
                    color,
                );
            }
        }
    }
    out
}

/// Pieds des arbres : points OSM et alignements, hors des bâtiments et des chaussées.
pub(super) fn tree_spots(map: &MapFile, blocked: &Blocked) -> Vec<[f32; 2]> {
    let mut trees: Vec<[f32; 2]> = map.trees.clone();
    for row in &map.tree_rows {
        trees.extend(along(row, TREE_ROW_STEP).into_iter().map(|(p, _)| p));
    }
    trees.retain(|&p| !blocked.in_building(p) && !blocked.on_road(p));
    trees
}

/// Construit tout le décor de la map. `trees` : faux si les arbres viennent d'ailleurs (Cinéma :
/// vrais feuillages de `clutter.rs`).
pub fn build(map: &MapFile, trees: bool) -> Props {
    let blocked = Blocked::new(map);
    let mut props = Props::default();
    let mut put = |p: [f32; 2], f: &dyn Fn(&mut MeshData)| {
        f(props.chunks.entry(road_chunk_of(p)).or_default());
    };

    let round = crate::city::profile().round_trees;
    if trees {
        for p in tree_spots(map, &blocked) {
            put(p, &|d| add_tree(d, p, spot_hash(p), round));
        }
    }
    for (p, toward) in lamp_spots(&map.roads, &junctions(&map.graph)) {
        if !blocked.in_building(p) {
            put(p, &|d| add_lamp_pole(d, p, toward));
            add_lamp_head(props.heads.entry(road_chunk_of(p)).or_default(), p, toward);
            let at = lamp_frame(p, toward).at(0.0, 1.35);
            props.lamps.push([at[0], LAMP_H - 0.05, at[1]]);
        }
    }
    for &p in &map.benches {
        if !blocked.in_building(p) {
            let f = frame_facing_road(&map.roads, p);
            put(p, &|d| add_bench(d, f));
        }
    }
    for &p in &map.bus_stops {
        if !blocked.in_building(p) {
            let f = frame_facing_road(&map.roads, p);
            put(p, &|d| add_shelter(d, f));
            // Le panneau est collé sur la face avant (côté rue) du fond de l'abribus.
            let c = f.at(0.0, SHELTER_BACK + 0.04);
            props.ads.push(super::neon::AdSpot {
                center: c,
                normal: f.z,
            });
        }
    }

    // Feux : un mât par rue qui arrive au nœud, à droite de la voie entrante.
    let lens_dir = |t: [f32; 2]| t[0].atan2(t[1]);
    for s in &map.traffic_signals {
        let mut edges: Vec<_> = map
            .graph
            .edges
            .iter()
            .filter(|e| e.a == s.node || e.b == s.node)
            .map(|e| {
                let mut pts = e.points.clone();
                if e.b == s.node {
                    pts.reverse();
                }
                (e, pts)
            })
            .collect();
        let angle = |pts: &[[f32; 2]]| (pts[1][1] - pts[0][1]).atan2(pts[1][0] - pts[0][0]);
        edges.retain(|(_, pts)| pts.len() >= 2);
        let angles: Vec<f32> = edges.iter().map(|(_, pts)| angle(pts)).collect();
        let widest = edges.iter().map(|(e, _)| e.width).fold(0.0, f32::max);
        for (e, pts) in &edges {
            if e.oneway && e.a == s.node {
                continue; // personne n'arrive au nœud par ce bras
            }
            let Some((q, t)) = point_at(pts, widest / 2.0 + 1.0 + SIGNAL_BACK) else {
                continue;
            };
            let right = [t[1], -t[0]];
            let off = e.width / 2.0 + SIGNAL_SIDE;
            let p = [q[0] + right[0] * off, q[1] + right[1] * off];
            let f = Frame {
                origin: p,
                x: right,
                z: t,
            };
            put(p, &|d| {
                add_frustum(d, p, 0.0, (0.07, 0.06, SIGNAL_POLE_H), 6, METAL);
                add_box(
                    d,
                    f,
                    (0.0, 0.0),
                    SIGNAL_POLE_H - 0.9,
                    (0.34, 0.9, 0.3),
                    METAL,
                );
            });
            let front = f.at(0.0, 0.16);
            props.lenses.push(Lens {
                pos: [front[0], SIGNAL_POLE_H - 0.45, front[1]],
                yaw: lens_dir(t),
                node: s.node,
                group: crate::traffic::rules::signal_group(&angles, angle(pts)),
            });
        }
    }
    props
}

#[cfg(test)]
mod street_tests {
    use super::*;

    fn shop(slot: usize) -> Placed {
        Placed::sample(slot, 6.2, 2.2)
    }

    #[test]
    fn terrace_tables_depend_on_width() {
        assert_eq!(tables_for(0.5), 1);
        assert_eq!(tables_for(3.2), 2);
        assert_eq!(tables_for(4.0), 2);
        assert_eq!(tables_for(10.0), 3);
    }

    #[test]
    fn only_cafes_and_restaurants_get_a_terrace_in_front_of_the_wall() {
        let cafe = street_furniture(&[shop(CAFE)]);
        let d = cafe.values().next().expect("chunk");
        assert!(!d.is_empty());
        // La rue est du côté +z : tout est entre le mur (z = 0) et 3 m de profondeur, au-dessus du trottoir.
        assert!(
            d.positions
                .iter()
                .all(|p| p[2] > 0.0 && p[2] < 3.2 && p[1] >= CURB_H - 1e-4)
        );
        // Le parasol dépasse 2 m.
        assert!(d.positions.iter().any(|p| p[1] > CURB_H + 2.2));
        // Une pharmacie n'a pas de terrasse (et sans sacs, rien du tout si le hash l'écarte).
        let pharmacy = street_furniture(&[shop(0)]);
        assert!(
            pharmacy
                .values()
                .all(|d| d.positions.iter().all(|p| p[1] < CURB_H + 1.0))
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mapgen::types::{GraphPoint, RoadEdge, RoadGraph};

    fn road(points: Vec<[f32; 2]>, width: f32, class: &str) -> Road {
        Road {
            id: 1,
            nodes: Vec::new(),
            points,
            class: class.to_string(),
            name: None,
            oneway: false,
            width,
        }
    }

    #[test]
    fn point_in_ring_handles_concave_shapes() {
        let l = [[0., 0.], [4., 0.], [4., 2.], [2., 2.], [2., 4.], [0., 4.]];
        assert!(point_in_ring([1., 1.], &l) && point_in_ring([1., 3.], &l));
        assert!(!point_in_ring([3., 3.], &l) && !point_in_ring([-1., 1.], &l));
    }

    #[test]
    fn lamps_alternate_sides_and_skip_junctions() {
        let r = road(vec![[0., 0.], [200., 0.]], 6.0, "residential");
        let free = lamp_spots(std::slice::from_ref(&r), &[]);
        assert_eq!(free.len(), 8); // un tous les 25 m
        for (i, (p, toward)) in free.iter().enumerate() {
            assert!((p[1].abs() - (3.0 + LAMP_SETBACK)).abs() < 1e-4, "{p:?}");
            assert!(p[1] * toward[1] < 0.0, "le bras doit viser la rue");
            assert_eq!(p[1] > 0.0, i % 2 == 1, "côtés alternés");
        }
        let cut = lamp_spots(&[r], &[([112.5, 0.0], 5.0)]);
        assert!(cut.len() < free.len());
        assert!(cut.iter().all(|(p, _)| (p[0] - 112.5).abs() > 8.0));
        let service = road(vec![[0., 0.], [200., 0.]], 4.0, "service");
        assert!(lamp_spots(&[service], &[]).is_empty());
    }

    #[test]
    fn box_faces_point_outward_in_any_frame() {
        let f = Frame {
            origin: [5.0, 5.0],
            x: [0.6, 0.8],
            z: [-0.8, 0.6],
        };
        let mut d = MeshData::default();
        add_box(&mut d, f, (0.5, 0.2), 0.0, (2.0, 1.0, 1.0), [1.0; 4]);
        assert_eq!(d.colors.len(), d.positions.len());
        let c = [
            5.0 + 0.6 * 0.5 - 0.8 * 0.2,
            0.5,
            5.0 + 0.8 * 0.5 + 0.6 * 0.2,
        ];
        for (t, n) in d.indices.chunks(3).zip(d.normals.chunks(3)) {
            let p = d.positions[t[0] as usize];
            let out = (p[0] - c[0]) * n[0][0] + (p[1] - c[1]) * n[0][1] + (p[2] - c[2]) * n[0][2];
            assert!(out > 0.0, "normale vers l'intérieur : {n:?}");
        }
    }

    #[test]
    fn bench_faces_the_road() {
        // Rue est-ouest en z = 0 ; banc au sud (z = 6) : l'avant (z local) regarde le nord.
        let r = road(vec![[-50., 0.], [50., 0.]], 6.0, "residential");
        let f = frame_facing_road(&[r], [0.0, 6.0]);
        assert!(f.z[1] < -0.99 && f.x[0].abs() > 0.99);
        // Loin de toute rue : repère par défaut.
        let far = frame_facing_road(&[], [0.0, 0.0]);
        assert_eq!(far.z, [0.0, 1.0]);
    }

    #[test]
    fn tree_is_green_on_a_brown_trunk() {
        let mut d = MeshData::default();
        add_tree(&mut d, [0.0, 0.0], 12345, false);
        assert_eq!(d.colors.len(), d.positions.len());
        assert!(d.colors.contains(&TRUNK) && d.colors.iter().any(|c| LEAVES.contains(c)));
        assert!(d.positions.iter().all(|p| p[1] >= 0.0 && p[1] < 9.0));
    }

    #[test]
    fn signals_get_a_lens_per_incoming_arm_in_two_groups() {
        // Croisement en + : 4 bras, groupes 0 1 0 1 par angle.
        let mut nodes = vec![[0.0, 0.0]];
        let mut edges = Vec::new();
        for (i, d) in [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]]
            .iter()
            .enumerate()
        {
            nodes.push([d[0] * 50.0, d[1] * 50.0]);
            edges.push(RoadEdge {
                a: 0,
                b: i as u32 + 1,
                points: vec![[0.0, 0.0], [d[0] * 50.0, d[1] * 50.0]],
                length: 50.0,
                name: None,
                oneway: false,
                width: 6.0,
                class: "residential".into(),
            });
        }
        let map_graph = RoadGraph { nodes, edges };
        let map = MapFile {
            traffic_signals: vec![GraphPoint {
                pos: [0.0; 2],
                node: 0,
            }],
            graph: map_graph,
            ..test_map()
        };
        let p = build(&map, true);
        assert_eq!(p.lenses.len(), 4);
        let groups: Vec<u8> = {
            let mut v: Vec<_> = p.lenses.iter().map(|l| (l.group, l.yaw)).collect();
            v.sort_by(|a, b| a.1.total_cmp(&b.1));
            v.into_iter().map(|x| x.0).collect()
        };
        assert_eq!(groups.iter().filter(|&&g| g == 0).count(), 2);
        // Une lentille vue de face : côté droit des voitures qui arrivent (+x → on roule vers -x,
        // la droite est z > 0... on vérifie seulement qu'elle est hors de la chaussée).
        assert!(
            p.lenses
                .iter()
                .all(|l| l.pos[0].abs().max(l.pos[2].abs()) > 3.0)
        );
    }

    fn test_map() -> MapFile {
        let text = std::fs::read_to_string(crate::city::map_file()).expect("map générée");
        let mut m: MapFile = serde_json::from_str(&text).expect("map lisible");
        for v in [&mut m.trees, &mut m.benches, &mut m.bus_stops] {
            v.clear();
        }
        m.tree_rows.clear();
        m.roads.clear();
        m.buildings.clear();
        m.traffic_signals.clear();
        m
    }

    #[test]
    fn real_map_is_dressed() {
        let text = std::fs::read_to_string(crate::city::map_file()).expect("map générée");
        let map: MapFile = serde_json::from_str(&text).expect("map lisible");
        let p = build(&map, true);
        let tris: usize = p.chunks.values().map(|d| d.indices.len() / 3).sum();
        // Avec les avenues ajoutées (Champs-Élysées, Kléber…) : environ 540 000.
        assert!(tris > 20_000 && tris < 800_000, "{tris} triangles");
        assert!(!p.lenses.is_empty() && !p.heads.is_empty());
        assert!(p.chunks.len() < 200, "{} chunks", p.chunks.len());
    }
}
