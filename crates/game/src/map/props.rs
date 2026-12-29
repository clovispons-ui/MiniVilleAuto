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

use super::fine::FLAG;
use super::geometry::{MeshData, chunk_of, ring_centroid};
use super::kerb::Kerb;
use super::pieces::{Piece, PieceKind};
use super::roads::{CURB_H, dist, junctions, point_at, project, road_chunk_of};
use super::shopfront::has_awning;
use super::shops::{CAFE, Placed, RESTAURANT};
use super::solids::Solid;
use crate::core::SignalPhase;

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
/// Feu : recul avant le carrefour au-delà de la ligne d'arrêt, décalage latéral (m).
const SIGNAL_BACK: f32 = 0.5;
const SIGNAL_SIDE: f32 = 0.9;
/// Feu tricolore à la française (R11v, IISR 6e partie, art. 109-4 et 110) : hauteur du mât, bas
/// de la tête (au moins 2 m ; le feu du haut reste sous 4,20 m), diamètre des feux (Ø 200 mm en
/// ville). Répétiteur Ø 100 mm à hauteur des yeux du premier conducteur arrêté, tourné vers lui.
/// Feu piéton R12 (Ø 160 mm au moins, bonhomme rouge en haut), bas du boîtier vers 2,30 m.
const SIGNAL_POLE_H: f32 = 3.7;
const HEAD_LOW: f32 = 2.45;
const LENS_BIG: f32 = 0.20;
const LENS_SMALL: f32 = 0.10;
const LENS_WALK: f32 = 0.17;
const REPEATER_LOW: f32 = 1.45;
/// Le répétiteur est tourné vers la chaussée de cet angle (rad).
const REPEATER_TURN: f32 = 0.6;
const WALK_LOW: f32 = 2.30;
/// Mât piéton seul, de l'autre côté de la rue (m).
const WALK_POLE_H: f32 = 3.0;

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
/// Mât des feux (anthracite), boîtiers, bord blanc de la plaque de contraste, boîtier d'appel.
const SIGNAL_PAINT: [f32; 4] = [0.11, 0.115, 0.12, 1.0];
const HOUSING: [f32; 4] = [0.03, 0.03, 0.035, 1.0];
const PLATE_EDGE: [f32; 4] = [0.85, 0.85, 0.82, 1.0];
const CALL_BOX: [f32; 4] = [0.30, 0.31, 0.32, 1.0];

/// Ce que montre une lentille de feu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Bulb {
    Red,
    Amber,
    Green,
    /// Bonhomme rouge (piétons, arrêtez-vous).
    WalkStop,
    /// Bonhomme vert (piétons, traversez).
    WalkGo,
}

impl Bulb {
    pub const ALL: [Bulb; 5] = [
        Bulb::Red,
        Bulb::Amber,
        Bulb::Green,
        Bulb::WalkStop,
        Bulb::WalkGo,
    ];

    /// La lentille est-elle allumée ? `now` : feu des voitures de ce bras ; `later` : le même
    /// dans `npc::rules::CROSSING_SECS`. Le bonhomme vert suit la règle des piétons du jeu : il ne
    /// s'allume que si les voitures ont le rouge et l'auront encore le temps de traverser.
    pub fn lit(self, now: SignalPhase, later: SignalPhase) -> bool {
        let walk = !crate::npc::rules::must_wait(now, later);
        match self {
            Bulb::Red => now == SignalPhase::Red,
            Bulb::Amber => now == SignalPhase::Orange,
            Bulb::Green => now == SignalPhase::Green,
            Bulb::WalkStop => !walk,
            Bulb::WalkGo => walk,
        }
    }
}

/// Une lentille de feu : centre, orientation, carrefour, sorte et diamètre.
#[derive(Debug, Clone, PartialEq)]
pub struct Lens {
    pub pos: [f32; 3],
    /// Angle autour de Y : le +Z local de la lentille regarde ceux qui doivent la voir.
    pub yaw: f32,
    pub node: u32,
    /// Groupe d'approches (0 ou 1) : deux groupes qui se croisent ne sont jamais verts ensemble.
    pub group: u8,
    pub bulb: Bulb,
    /// Diamètre (m) : 0,20 pour la tête, 0,10 pour le répétiteur, 0,17 pour le piéton.
    pub size: f32,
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
    /// Emprise de ce qui arrête voitures et piétons : troncs, mâts, bancs, abribus, bacs.
    pub solids: Vec<Solid>,
    /// Bancs (on regarde vers +z) et points de rencontre des places : les passants s'y arrêtent.
    pub(super) benches: Vec<Frame>,
    pub(super) meets: Vec<Frame>,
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

    /// Le repère posé en `(lx, lz)` et tourné de `a` autour de Y : `a > 0` amène l'avant (+z)
    /// vers −x (π/2 : l'avant regarde vers −x).
    fn turned(&self, (lx, lz): (f32, f32), a: f32) -> Frame {
        let (s, c) = a.sin_cos();
        Frame {
            origin: self.at(lx, lz),
            x: [self.x[0] * c + self.z[0] * s, self.x[1] * c + self.z[1] * s],
            z: [self.z[0] * c - self.x[0] * s, self.z[1] * c - self.x[1] * s],
        }
    }

    /// Angle autour de Y qui tourne le +Z d'une entité vers l'avant du repère.
    fn yaw(&self) -> f32 {
        self.z[0].atan2(self.z[1])
    }
}

/// Une lentille posée par la géométrie d'un feu, avant d'être rattachée à son carrefour.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LensSpot {
    bulb: Bulb,
    pos: [f32; 3],
    yaw: f32,
    size: f32,
}

/// Boîtier de feux : `bulbs` du bas vers le haut, visière au-dessus de chacun, et plaque de
/// contraste noire bordée de blanc derrière si `plate`. Repère `f` : l'avant (+z) regarde ceux qui
/// doivent voir le feu ; bas du boîtier à `y0`. Rend la place de chaque lentille.
fn add_head(
    d: &mut MeshData,
    f: Frame,
    y0: f32,
    bulbs: &[Bulb],
    lens: f32,
    plate: bool,
) -> Vec<LensSpot> {
    let step = lens * 1.5;
    let (w, h, depth) = (step, step * bulbs.len() as f32 + lens * 0.3, lens);
    add_box(d, f, (0.0, 0.0), y0, (w, h, depth), HOUSING);
    let front = depth / 2.0;
    let mut spots = Vec::new();
    for (k, &bulb) in bulbs.iter().enumerate() {
        let y = y0 + lens * 0.15 + step * (k as f32 + 0.5);
        add_box(
            d,
            f,
            (0.0, front + lens * 0.35),
            y + lens * 0.55,
            (w * 0.85, 0.012, lens * 0.7),
            HOUSING,
        );
        let p = f.at(0.0, front + 0.004);
        spots.push(LensSpot {
            bulb,
            pos: [p[0], y, p[1]],
            yaw: f.yaw(),
            size: lens,
        });
    }
    if plate {
        let back = -depth / 2.0;
        add_box(
            d,
            f,
            (0.0, back - 0.01),
            y0 - 0.08,
            (w + 0.22, h + 0.16, 0.015),
            HOUSING,
        );
        add_box(
            d,
            f,
            (0.0, back - 0.025),
            y0 - 0.11,
            (w + 0.28, h + 0.22, 0.012),
            PLATE_EDGE,
        );
        // Dos de la plaque : tôle sombre, le liseré blanc ne se voit que de face.
        add_box(
            d,
            f,
            (0.0, back - 0.036),
            y0 - 0.115,
            (w + 0.29, h + 0.23, 0.01),
            SIGNAL_PAINT,
        );
    }
    spots
}

/// Feu piéton tourné vers −x du repère (vers la chaussée), et boîtier d'appel en dessous.
fn add_walk_head(d: &mut MeshData, f: Frame) -> Vec<LensSpot> {
    let half = std::f32::consts::FRAC_PI_2;
    let spots = add_head(
        d,
        f.turned((-0.17, -0.17), half),
        WALK_LOW,
        &[Bulb::WalkGo, Bulb::WalkStop],
        LENS_WALK,
        false,
    );
    let call = f.turned((-0.11, 0.0), half);
    add_box(d, call, (0.0, 0.0), 0.95, (0.10, 0.16, 0.07), CALL_BOX);
    add_box(d, call, (0.0, 0.04), 1.05, (0.035, 0.035, 0.01), PLATE_EDGE);
    spots
}

/// Mât de feux à droite d'une voie entrante. Repère `f` : origine au pied du mât, +z vers les
/// voitures qui arrivent, +x à l'opposé de la chaussée. Tête R11v avec plaque, répétiteur,
/// feu piéton tourné vers le passage.
fn add_signal(d: &mut MeshData, f: Frame) -> Vec<LensSpot> {
    use Bulb::{Amber, Green, Red};
    add_frustum(
        d,
        f.origin,
        0.0,
        (0.075, 0.065, SIGNAL_POLE_H),
        8,
        SIGNAL_PAINT,
    );
    add_frustum(
        d,
        f.origin,
        SIGNAL_POLE_H,
        (0.075, 0.0, 0.06),
        8,
        SIGNAL_PAINT,
    );
    for y in [HEAD_LOW + 0.2, HEAD_LOW + 0.72] {
        add_box(d, f, (0.0, 0.09), y, (0.05, 0.05, 0.12), SIGNAL_PAINT);
    }
    let mut spots = add_head(
        d,
        f.turned((0.0, 0.20), 0.0),
        HEAD_LOW,
        &[Green, Amber, Red],
        LENS_BIG,
        true,
    );
    spots.extend(add_head(
        d,
        f.turned((-0.12, 0.07), REPEATER_TURN),
        REPEATER_LOW,
        &[Green, Amber, Red],
        LENS_SMALL,
        false,
    ));
    spots.extend(add_walk_head(d, f));
    spots
}

/// Mât piéton seul, sur le trottoir d'en face : feu tourné vers −x du repère (la chaussée).
fn add_walk_pole(d: &mut MeshData, f: Frame) -> Vec<LensSpot> {
    add_frustum(
        d,
        f.origin,
        0.0,
        (0.06, 0.055, WALK_POLE_H),
        8,
        SIGNAL_PAINT,
    );
    add_frustum(d, f.origin, WALK_POLE_H, (0.06, 0.0, 0.05), 8, SIGNAL_PAINT);
    add_walk_head(d, f)
}

/// Les figurines des feux piétons, dans le plan XY, tournées vers +Z, hautes de 1 et centrées :
/// bonhomme arrêté (bras le long du corps) ou en marche (jambes et bras écartés).
pub fn walk_figure(walking: bool) -> MeshData {
    let mut d = MeshData::default();
    let n = [0.0, 0.0, 1.0];
    let mut quad = |a: [f32; 2], b: [f32; 2], c: [f32; 2], e: [f32; 2]| {
        // Un peu de marge : les pieds et les mains écartés restent dans la lentille.
        let p = |q: [f32; 2]| [q[0] * 0.92, (q[1] - 0.5) * 0.92, 0.0];
        d.push_triangle([p(a), p(b), p(c)], n);
        d.push_triangle([p(a), p(c), p(e)], n);
    };
    // Tête et buste.
    quad([-0.09, 0.82], [0.09, 0.82], [0.09, 1.0], [-0.09, 1.0]);
    quad([-0.13, 0.44], [0.13, 0.44], [0.13, 0.78], [-0.13, 0.78]);
    // Un membre : un quadrilatère de largeur `w` du point `top` au point `foot`.
    let mut limb = |top: [f32; 2], foot: [f32; 2], w: f32| {
        let (dx, dy) = (foot[0] - top[0], foot[1] - top[1]);
        let l = dx.hypot(dy).max(1e-4);
        let (nx, ny) = (-dy / l * w / 2.0, dx / l * w / 2.0);
        quad(
            [top[0] - nx, top[1] - ny],
            [top[0] + nx, top[1] + ny],
            [foot[0] + nx, foot[1] + ny],
            [foot[0] - nx, foot[1] - ny],
        );
    };
    if walking {
        limb([-0.04, 0.46], [-0.24, 0.0], 0.10);
        limb([0.04, 0.46], [0.22, 0.02], 0.10);
        limb([-0.11, 0.76], [-0.27, 0.48], 0.07);
        limb([0.11, 0.76], [0.25, 0.52], 0.07);
    } else {
        limb([-0.06, 0.46], [-0.06, 0.0], 0.10);
        limb([0.06, 0.46], [0.06, 0.0], 0.10);
        limb([-0.16, 0.77], [-0.17, 0.42], 0.07);
        limb([0.16, 0.77], [0.17, 0.42], 0.07);
    }
    d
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

/// Lanterne : à `LAMP_REACH` m du mât, côté rue ; vitre de `LAMP_GLASS_LOW` à `LAMP_GLASS_TOP` m.
const LAMP_REACH: f32 = 1.35;
const LAMP_GLASS_LOW: f32 = LAMP_H - 0.95;
const LAMP_GLASS_TOP: f32 = LAMP_H - 0.45;

/// Peinture du mobilier en fonte : celle du profil de ville, sinon gris anthracite.
fn iron() -> [f32; 4] {
    crate::city::profile()
        .street_paint
        .map_or(METAL, super::monuments::linear)
}

/// Lampadaire à lanterne (P85) : socle, fût annelé, crosse vers la rue avec sa console, chapeau et
/// fond de la lanterne. La vitre, qui brille la nuit, est dans `add_lamp_head`.
fn add_lamp_pole(d: &mut MeshData, p: [f32; 2], toward: [f32; 2], iron: [f32; 4]) {
    add_frustum(d, p, 0.0, (0.17, 0.12, 0.9), 6, iron);
    add_frustum(d, p, 0.9, (0.14, 0.13, 0.08), 6, iron);
    add_frustum(d, p, 0.98, (0.075, 0.055, LAMP_H - 1.2), 6, iron);
    add_frustum(d, p, LAMP_H - 0.22, (0.07, 0.0, 0.4), 6, iron);
    let f = lamp_frame(p, toward);
    // Crosse : bras horizontal et console en biais (trois tronçons) qui le soutient.
    add_box(
        d,
        f,
        (0.0, LAMP_REACH / 2.0),
        LAMP_H - 0.2,
        (0.05, 0.05, LAMP_REACH + 0.05),
        iron,
    );
    for (z, y) in [(0.15, LAMP_H - 0.66), (0.45, LAMP_H - 0.4)] {
        add_box(d, f, (0.0, z), y, (0.035, 0.26, 0.3), iron);
    }
    // Lanterne : chapeau en pointe (jusqu'au bras) et fond.
    let l = f.at(0.0, LAMP_REACH);
    add_frustum(d, l, LAMP_GLASS_TOP, (0.27, 0.03, 0.26), 6, iron);
    add_frustum(d, l, LAMP_GLASS_LOW - 0.08, (0.05, 0.12, 0.08), 6, iron);
}

/// Vitre de la lanterne (la partie qui brille la nuit), plus large en haut.
fn add_lamp_head(d: &mut MeshData, p: [f32; 2], toward: [f32; 2]) {
    let l = lamp_frame(p, toward).at(0.0, LAMP_REACH);
    add_frustum(
        d,
        l,
        LAMP_GLASS_LOW,
        (0.12, 0.22, LAMP_GLASS_TOP - LAMP_GLASS_LOW),
        6,
        LAMP_HEAD,
    );
}

/// Banc à lattes (P85) : trois lattes d'assise, deux de dossier incliné, et deux flasques de
/// fonte (pied avant, montant arrière, accoudoir). Le dossier est du côté opposé à la rue (`-z`).
fn add_bench(d: &mut MeshData, f: Frame, iron: [f32; 4]) {
    for k in 0..3 {
        let z = -0.14 + 0.14 * k as f32;
        add_box(d, f, (0.0, z), 0.42, (1.7, 0.035, 0.11), WOOD);
    }
    for (z, y) in [(-0.225, 0.54), (-0.26, 0.7)] {
        add_box(d, f, (0.0, z), y, (1.7, 0.11, 0.03), WOOD);
    }
    for sx in [-0.78, 0.78] {
        add_box(d, f, (sx, 0.15), 0.0, (0.055, 0.62, 0.06), iron);
        add_box(d, f, (sx, -0.25), 0.0, (0.055, 0.84, 0.06), iron);
        add_box(d, f, (sx, -0.04), 0.62, (0.06, 0.04, 0.44), iron);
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

/// Emprise d'un banc (`add_bench`) : assise et dossier.
pub(super) fn bench_solid(f: Frame) -> Solid {
    Solid::boxed(f, (0.0, -0.05), (1.6, 0.5), 0.9)
}

/// Emprise d'un abribus (`add_shelter`) : le fond et les deux côtés vitrés (on peut y entrer).
fn shelter_solids(f: Frame) -> [Solid; 3] {
    [
        Solid::boxed(f, (0.0, SHELTER_BACK), (3.0, 0.06), 2.4),
        Solid::boxed(f, (-1.5, 0.0), (0.06, 1.5), 2.4),
        Solid::boxed(f, (1.5, 0.0), (0.06, 1.5), 2.4),
    ]
}

/// Emprise du tronc d'un arbre du décor de base (`add_tree`), même tirage de taille.
fn tree_solid(p: [f32; 2], h: u64) -> Solid {
    let s = 0.8 + (h % 50) as f32 / 100.0;
    Solid::round(p, 0.18 * s, 2.6 * s)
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
/// Et l'eau et les chaussées (segments et demi-largeur, dans chaque chunk qu'ils touchent).
pub(super) struct Blocked<'a> {
    buildings: HashMap<(i32, i32), Vec<&'a [[f32; 2]]>>,
    lanes: HashMap<(i32, i32), Vec<Lane>>,
    water: &'a [mapgen::types::Area],
}

/// Un segment de chaussée et sa demi-largeur.
type Lane = ([f32; 2], [f32; 2], f32);

impl<'a> Blocked<'a> {
    pub(super) fn new(map: &'a MapFile) -> Self {
        let mut buildings: HashMap<(i32, i32), Vec<&[[f32; 2]]>> = HashMap::new();
        for b in &map.buildings {
            buildings
                .entry(chunk_of(ring_centroid(&b.outer)))
                .or_default()
                .push(&b.outer);
        }
        let mut lanes: HashMap<(i32, i32), Vec<Lane>> = HashMap::new();
        for r in &map.roads {
            let half = r.width / 2.0;
            for w in r.points.windows(2) {
                let side = |k: usize| {
                    let (lo, hi) = (w[0][k].min(w[1][k]), w[0][k].max(w[1][k]));
                    (lo - half, hi + half)
                };
                let ((x0, x1), (z0, z1)) = (side(0), side(1));
                let (lo, hi) = (chunk_of([x0, z0]), chunk_of([x1, z1]));
                for cx in lo.0..=hi.0 {
                    for cz in lo.1..=hi.1 {
                        lanes.entry((cx, cz)).or_default().push((w[0], w[1], half));
                    }
                }
            }
        }
        Self {
            buildings,
            lanes,
            water: &map.water,
        }
    }

    /// Un terrain vide, pour les tests.
    #[cfg(test)]
    fn nothing() -> Self {
        Self {
            buildings: HashMap::new(),
            lanes: HashMap::new(),
            water: &[],
        }
    }

    /// Au-dessus de l'eau (rivière, bassin), à côté d'un pont compris.
    pub(super) fn on_water(&self, p: [f32; 2]) -> bool {
        self.water
            .iter()
            .any(|w| point_in_ring(p, &w.outer) && !w.holes.iter().any(|h| point_in_ring(p, h)))
    }

    /// Rien ne s'y dresse : ni bâtiment, ni chaussée, ni eau.
    pub(super) fn free(&self, p: [f32; 2]) -> bool {
        !self.in_building(p) && !self.on_road(p) && !self.on_water(p)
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
        self.lanes
            .get(&chunk_of(p))
            .is_some_and(|l| l.iter().any(|&(a, b, half)| project(p, a, b).1 < half))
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

/// Pousse `p` à au moins `gap` m du bord de la chaussée la plus proche, sans changer de côté : les
/// données placent parfois un arrêt sur la rue elle-même.
fn off_the_road(roads: &[Road], p: [f32; 2], gap: f32) -> [f32; 2] {
    let nearest = roads
        .iter()
        .flat_map(|r| r.points.windows(2).map(move |w| (r, w)))
        .map(|(r, w)| (project(p, w[0], w[1]), r.width / 2.0 + gap))
        .min_by(|a, b| (a.0.1 - a.1).total_cmp(&(b.0.1 - b.1)));
    match nearest {
        Some(((c, d), clear)) if d > 1e-3 && d < clear => {
            [0, 1].map(|k| c[k] + (p[k] - c[k]) / d * clear)
        }
        _ => p,
    }
}

/// Place d'un abribus près de l'arrêt `p` : au bord de la chaussée, ou sur le trottoir d'en face si
/// un immeuble touche la rue de ce côté-ci.
fn shelter_spot(roads: &[Road], p: [f32; 2], blocked: &Blocked) -> Option<[f32; 2]> {
    let here = off_the_road(roads, p, 1.0);
    let across = roads
        .iter()
        .flat_map(|r| r.points.windows(2).map(|w| project(p, w[0], w[1])))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        // Symétrique de `here` par rapport à l'axe de la rue.
        .map(|(c, _)| [0, 1].map(|k| 2.0 * c[k] - here[k]));
    [Some(here), across]
        .into_iter()
        .flatten()
        .find(|q| !blocked.in_building(*q) && !blocked.on_road(*q))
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
/// L'alpha marque la toile : en Cinéma, le soleil la traverse (`fine.wesl`).
const PARASOLS: [[f32; 4]; 4] = [
    [0.70, 0.12, 0.10, FLAG],
    [0.10, 0.38, 0.22, FLAG],
    [0.88, 0.80, 0.62, FLAG],
    [0.12, 0.22, 0.48, FLAG],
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

/// Le long du mur, milieu de chaque table de la terrasse (repère de `shop_frame`) ; aucune
/// devant les autres commerces, ni là où une chaise serait sur la chaussée ou dans un mur.
fn tables(p: &Placed, blocked: &Blocked) -> Vec<f32> {
    let f = shop_frame(p);
    let edge = TERRACE_OUT + CHAIR_GAP + 0.3;
    table_spots(p)
        .filter(|&x| {
            [-0.35, 0.35]
                .iter()
                .all(|side| blocked.free(f.at(x + side, edge)))
        })
        .collect()
}

/// Les places de table que la largeur de la devanture permet.
fn table_spots(p: &Placed) -> impl Iterator<Item = f32> {
    // Devanture étroite, porte au milieu : la table serait devant la porte.
    let served = (p.slot == CAFE || p.slot == RESTAURANT) && p.door_at != 0.0;
    let count = if served {
        tables_for((p.sign[1][0] - p.sign[0][0]).hypot(p.sign[1][2] - p.sign[0][2]))
    } else {
        0
    };
    let middle = p.clear_side();
    (0..count).map(move |i| middle + (i as f32 - (count as f32 - 1.0) / 2.0) * TABLE_SPACING)
}

/// Les deux chaises d'une table : distance au mur, et côté du dossier.
const CHAIRS: [(f32, f32); 2] = [
    (TERRACE_OUT - CHAIR_GAP, -1.0),
    (TERRACE_OUT + CHAIR_GAP, 1.0),
];

/// Les deux chaises de chaque table des terrasses : milieu de l'assise et direction du regard
/// (vers la table).
pub(super) fn terrace_seats(placed: &[Placed], blocked: &Blocked) -> Vec<[[[f32; 2]; 2]; 2]> {
    placed
        .iter()
        .flat_map(|p| {
            let f = shop_frame(p);
            tables(p, blocked).into_iter().map(move |x| {
                CHAIRS.map(|(z, back)| [f.at(x, z), [-back * f.z[0], -back * f.z[1]]])
            })
        })
        .collect()
}

/// Terrasses des cafés et restaurants, et sacs-poubelles à côté des commerces : un objet
/// arrachable par table (avec son parasol), par chaise et par sac.
pub(super) fn street_furniture(placed: &[Placed], blocked: &Blocked, kerb: &Kerb) -> Vec<Piece> {
    let mut out = Vec::new();
    // Dessiné sur un trottoir, puis descendu là où il n'y en a pas.
    let mut add = |kind, at: [f32; 2], size, draw: &dyn Fn(&mut MeshData)| {
        let base = kerb.height(at);
        out.push(Piece::new(kind, at, base, size, true, |d| {
            lifted(d, base - CURB_H, draw)
        }));
    };
    for p in placed {
        let f = shop_frame(p);
        let h = spot_hash(f.origin);
        for (i, x) in tables(p, blocked).into_iter().enumerate() {
            let at = f.at(x, TERRACE_OUT);
            let parasol = i == 0 && !has_awning(p.slot);
            let height = if parasol { 2.35 } else { TABLE_H + 0.035 };
            add(PieceKind::Table, at, (TABLE_R, height), &|d| {
                add_frustum(d, at, CURB_H, (0.04, 0.04, TABLE_H), 6, METAL);
                let top = (TABLE_R, TABLE_R, 0.035);
                add_frustum(d, at, CURB_H + TABLE_H, top, 10, TABLE_TOP);
                if parasol {
                    let color = PARASOLS[(h >> 3) as usize % PARASOLS.len()];
                    add_frustum(d, at, CURB_H, (0.03, 0.03, 2.3), 5, METAL);
                    add_frustum(d, at, CURB_H + 1.95, (PARASOL_R, 0.04, 0.4), 8, color);
                }
            });
            for (z, facing) in CHAIRS {
                let size = (0.28, CHAIR_SEAT + 0.42);
                add(PieceKind::Chair, f.at(x, z), size, &|d| {
                    add_chair(d, f, x, z, facing)
                });
            }
        }
        if h.is_multiple_of(BAG_ONE_IN) {
            let side = if (h >> 9) & 1 == 0 { -1.0 } else { 1.0 };
            let base = side * (p.width / 2.0 + 0.7);
            for k in 0..3u64 {
                let jitter = ((h >> (12 + 4 * k)) & 7) as f32 / 7.0;
                let at = f.at(base + (k as f32 - 1.0) * 0.32, 0.3 + 0.12 * jitter);
                let color = BAG_COLORS[((h >> (20 + 3 * k)) % 3) as usize];
                let size = (0.2 + 0.05 * jitter, 0.42 + 0.12 * jitter);
                add(PieceKind::Bag, at, size, &|d| {
                    add_frustum(d, at, CURB_H, (size.0, 0.09, size.1), 7, color)
                });
            }
        }
    }
    out
}

/// Pieds des arbres : points OSM et alignements, hors des bâtiments et des chaussées.
pub(super) fn tree_spots(map: &MapFile, blocked: &Blocked, extra: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut trees: Vec<[f32; 2]> = map.trees.clone();
    trees.extend_from_slice(extra);
    for row in &map.tree_rows {
        trees.extend(along(row, TREE_ROW_STEP).into_iter().map(|(p, _)| p));
    }
    trees.retain(|&p| !blocked.in_building(p) && !blocked.on_road(p));
    trees
}

/// Dessine un objet posé sur un sol à `h` m : les trottoirs et les places sont surélevés.
fn lifted(d: &mut MeshData, h: f32, draw: impl FnOnce(&mut MeshData)) {
    let from = d.positions.len();
    draw(d);
    for p in &mut d.positions[from..] {
        p[1] += h;
    }
}

/// Construit tout le décor de la map. `trees` : faux si les arbres viennent d'ailleurs (Cinéma :
/// vrais feuillages de `clutter.rs`).
pub fn build(map: &MapFile, kerb: &Kerb, trees: bool) -> Props {
    let blocked = Blocked::new(map);
    let mut props = Props::default();
    let mut put = |p: [f32; 2], f: &dyn Fn(&mut MeshData)| {
        f(props.chunks.entry(road_chunk_of(p)).or_default());
    };

    let round = crate::city::profile().round_trees;
    // Jardins et places vides : arbres, bancs et bacs plantés en plus (`squares`).
    let extra = super::squares::furnish(map, &blocked);
    let mut solids = Vec::new();
    if trees {
        for p in tree_spots(map, &blocked, &extra.trees) {
            put(p, &|d| add_tree(d, p, spot_hash(p), round));
            solids.push(tree_solid(p, spot_hash(p)));
        }
    }
    let iron = iron();
    let ground = |p: [f32; 2]| kerb.height(p);
    for &f in &extra.benches {
        put(f.origin, &|d| {
            lifted(d, ground(f.origin), |d| add_bench(d, f, iron))
        });
        solids.push(bench_solid(f));
        props.benches.push(f);
    }
    props.meets = extra.meets;
    for &f in &extra.kiosks {
        put(f.origin, &|d| {
            lifted(d, ground(f.origin), |d| {
                super::squares::add_kiosk(d, f, iron)
            })
        });
        solids.push(super::squares::kiosk_solid(f));
    }
    for &p in &extra.planters {
        put(p, &|d| {
            lifted(d, ground(p), |d| super::squares::add_planter(d, p))
        });
        solids.push(super::squares::planter_solid(p));
    }
    for (p, toward) in lamp_spots(&map.roads, &junctions(&map.graph)) {
        // Sur deux chaussées qui se longent, ou sur un pont, le pied tomberait dans l'autre rue ou
        // dans l'eau.
        if blocked.free(p) {
            put(p, &|d| add_lamp_pole(d, p, toward, iron));
            solids.push(Solid::round(p, 0.08, LAMP_H));
            add_lamp_head(props.heads.entry(road_chunk_of(p)).or_default(), p, toward);
            let at = lamp_frame(p, toward).at(0.0, LAMP_REACH);
            props
                .lamps
                .push([at[0], (LAMP_GLASS_LOW + LAMP_GLASS_TOP) / 2.0, at[1]]);
        }
    }
    for &p in &map.benches {
        let p = off_the_road(&map.roads, p, 0.5);
        if !blocked.in_building(p) && !blocked.on_road(p) {
            let f = frame_facing_road(&map.roads, p);
            put(p, &|d| lifted(d, ground(p), |d| add_bench(d, f, iron)));
            solids.push(bench_solid(f));
            props.benches.push(f);
        }
    }
    for &p in &map.bus_stops {
        if let Some(p) = shelter_spot(&map.roads, p, &blocked) {
            let f = frame_facing_road(&map.roads, p);
            put(p, &|d| lifted(d, ground(p), |d| add_shelter(d, f)));
            solids.extend(shelter_solids(f));
            // Le panneau est collé sur la face avant (côté rue) du fond de l'abribus.
            let c = f.at(0.0, SHELTER_BACK + 0.04);
            props.ads.push(super::neon::AdSpot {
                center: c,
                normal: f.z,
                base: ground(p),
            });
        }
    }

    // Feux : un mât par rue qui arrive au nœud, à droite de la voie entrante, et un mât piéton
    // en face.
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
            // Là où une autre chaussée passe au ras de celle-ci, le mât recule ; sans place, il n'y
            // en a pas.
            let foot = |side: f32| {
                (0..=6)
                    .map(|k| side * (off + 0.5 * k as f32))
                    .map(|o| [q[0] + right[0] * o, q[1] + right[1] * o])
                    .find(|&p| blocked.free(p))
            };
            let mut spots = Vec::new();
            if let Some(p) = foot(1.0) {
                let f = Frame {
                    origin: p,
                    x: right,
                    z: t,
                };
                let chunk = props.chunks.entry(road_chunk_of(p)).or_default();
                spots.extend(add_signal(chunk, f));
                solids.push(Solid::round(p, 0.075, SIGNAL_POLE_H));
            }
            // En face, de l'autre côté de la rue : un mât piéton seul, tourné vers la chaussée.
            if let Some(p) = foot(-1.0) {
                let f = Frame {
                    origin: p,
                    x: [-right[0], -right[1]],
                    z: [-t[0], -t[1]],
                };
                let chunk = props.chunks.entry(road_chunk_of(p)).or_default();
                spots.extend(add_walk_pole(chunk, f));
                solids.push(Solid::round(p, 0.06, WALK_POLE_H));
            }
            let group = crate::traffic::rules::signal_group(&angles, angle(pts));
            props.lenses.extend(spots.into_iter().map(|l| Lens {
                pos: l.pos,
                yaw: l.yaw,
                node: s.node,
                group,
                bulb: l.bulb,
                size: l.size,
            }));
        }
    }
    props.solids = solids;
    props
}

#[cfg(test)]
mod street_tests {
    use super::*;

    fn shop(slot: usize) -> Placed {
        Placed::sample(slot, 6.2, 2.2)
    }

    /// Un trottoir de 40 m de côté autour de l'origine.
    fn pavement() -> Kerb {
        use geo::{MultiPolygon, polygon};
        let mut kerb = Kerb::default();
        for (key, x, z) in [((0, 0), 0.0, 0.0), ((-1, 0), -20.0, 0.0)] {
            let side: MultiPolygon<f64> = polygon![
                (x: x, y: z), (x: x + 20.0, y: z), (x: x + 20.0, y: z + 20.0), (x: x, y: z + 20.0)
            ]
            .into();
            kerb.add_chunk(key, &side);
        }
        kerb
    }

    /// Une chaise sur la chaussée ou dans un mur : la table n'est pas posée.
    #[test]
    fn a_terrace_stays_off_the_street() {
        let mut blocked = Blocked::nothing();
        let all = tables(&shop(CAFE), &blocked);
        assert!(!all.is_empty());
        // Une rue de 6 m passe à 3 m du mur.
        let lane = ([-20.0, 5.0], [20.0, 5.0], 3.0);
        for key in [(0, 0), (-1, 0)] {
            blocked.lanes.entry(key).or_default().push(lane);
        }
        assert!(tables(&shop(CAFE), &blocked).is_empty());
    }

    #[test]
    fn a_narrow_cafe_keeps_its_door_clear() {
        assert_eq!(table_spots(&Placed::sample(CAFE, 3.0, 0.0)).count(), 0);
        assert!(table_spots(&shop(CAFE)).count() > 0);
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
        let (nothing, kerb) = (Blocked::nothing(), pavement());
        let cafe = street_furniture(&[shop(CAFE)], &nothing, &kerb);
        assert!(cafe.iter().any(|p| p.kind == PieceKind::Table));
        assert!(cafe.iter().any(|p| p.kind == PieceKind::Chair));
        for piece in &cafe {
            assert!(!piece.mesh.is_empty());
            // La rue est du côté +z : tout est entre le mur (z = 0) et 3 m de profondeur, au-dessus du trottoir.
            assert!(
                piece
                    .mesh
                    .positions
                    .iter()
                    .all(|p| p[2] > 0.0 && p[2] < 3.2 && p[1] >= CURB_H - 1e-4)
            );
            // Le pivot est au milieu de l'objet, et son emprise contient tout son maillage.
            let c = piece.pivot();
            for q in &piece.mesh.positions {
                let flat = (q[0] - c[0]).hypot(q[2] - c[2]);
                assert!(
                    flat <= piece.r.max(PARASOL_R) + 0.05,
                    "{:?} : {flat}",
                    piece.kind
                );
                assert!(
                    (q[1] - c[1]).abs() <= piece.h / 2.0 + 0.05,
                    "{:?}",
                    piece.kind
                );
            }
        }
        // Le parasol dépasse 2 m.
        assert!(
            cafe.iter()
                .flat_map(|p| &p.mesh.positions)
                .any(|p| p[1] > CURB_H + 2.2)
        );
        // Une pharmacie n'a pas de terrasse (au plus des sacs-poubelles bas).
        let pharmacy = street_furniture(&[shop(0)], &nothing, &kerb);
        assert!(pharmacy.iter().all(|p| p.kind == PieceKind::Bag));
        assert!(
            pharmacy
                .iter()
                .flat_map(|p| &p.mesh.positions)
                .all(|p| p[1] < CURB_H + 1.0)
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
        let p = build(&map, &Kerb::default(), true);
        // Par bras : tête (3), répétiteur (3), piéton (2) et mât piéton d'en face (2).
        assert_eq!(p.lenses.len(), 4 * 10);
        let heads: Vec<&Lens> = p
            .lenses
            .iter()
            .filter(|l| l.bulb == Bulb::Red && l.size == LENS_BIG)
            .collect();
        assert_eq!(heads.len(), 4);
        assert_eq!(heads.iter().filter(|l| l.group == 0).count(), 2);
        // Hors de la chaussée (demi-largeur 3 m), aux hauteurs de l'IISR.
        assert!(
            p.lenses
                .iter()
                .all(|l| l.pos[0].abs().max(l.pos[2].abs()) > 3.0)
        );
        for l in &p.lenses {
            let y = l.pos[1];
            match (l.bulb, l.size) {
                (Bulb::WalkGo | Bulb::WalkStop, _) => assert!(y > 2.3 && y < 3.0, "{l:?}"),
                (_, s) if s == LENS_SMALL => assert!(y > 1.4 && y < 2.0, "{l:?}"),
                _ => assert!(y > 2.0 && y < 4.2, "{l:?}"),
            }
        }
        // Rouge en haut, vert en bas, sur chaque tête.
        for h in &heads {
            let green = p
                .lenses
                .iter()
                .find(|l| {
                    l.bulb == Bulb::Green
                        && l.size == LENS_BIG
                        && (l.pos[0] - h.pos[0]).abs() < 0.01
                        && (l.pos[2] - h.pos[2]).abs() < 0.01
                })
                .expect("vert sous le rouge");
            assert!(green.pos[1] < h.pos[1] - 0.5);
        }
    }

    /// Une seule couleur à la fois pour les voitures ; le bonhomme vert seulement quand les
    /// voitures ont le rouge pour un bon moment ; jamais vert piéton et vert voiture ensemble.
    #[test]
    fn one_bulb_at_a_time() {
        use SignalPhase::*;
        for now in [Green, Orange, Red] {
            for later in [Green, Orange, Red] {
                let cars = [Bulb::Red, Bulb::Amber, Bulb::Green]
                    .iter()
                    .filter(|b| b.lit(now, later))
                    .count();
                assert_eq!(cars, 1);
                assert_ne!(Bulb::WalkGo.lit(now, later), Bulb::WalkStop.lit(now, later));
                assert!(!(Bulb::WalkGo.lit(now, later) && Bulb::Green.lit(now, later)));
            }
        }
        assert!(Bulb::WalkGo.lit(Red, Red));
        assert!(!Bulb::WalkGo.lit(Red, Green));
    }

    /// Les bonshommes tiennent dans leur lentille ; celui qui marche écarte les jambes.
    #[test]
    fn walk_figures_fit_their_lens() {
        let width = |d: &MeshData| {
            let xs = d.positions.iter().map(|p| p[0]);
            xs.clone().fold(f32::MIN, f32::max) - xs.fold(f32::MAX, f32::min)
        };
        let (stand, walk) = (walk_figure(false), walk_figure(true));
        for d in [&stand, &walk] {
            assert!(d.triangle_count() > 10);
            assert!(
                d.positions
                    .iter()
                    .all(|p| p[0].abs() <= 0.5 && p[1].abs() <= 0.5 && p[2] == 0.0)
            );
            assert!(d.normals.iter().all(|n| *n == [0.0, 0.0, 1.0]));
        }
        assert!(width(&walk) > width(&stand) + 0.1);
    }

    /// Un arrêt collé à un immeuble trouve sa place en face.
    #[test]
    fn every_bus_stop_of_the_city_has_a_shelter() {
        let map = crate::map::test_map();
        let blocked = Blocked::new(&map);
        for &p in &map.bus_stops {
            assert!(
                shelter_spot(&map.roads, p, &blocked).is_some(),
                "arrêt sans abri en {p:?}"
            );
        }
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
        let p = build(&map, &Kerb::default(), true);
        let tris: usize = p.chunks.values().map(|d| d.indices.len() / 3).sum();
        // Avec les avenues ajoutées et le mobilier de P85 (lanternes, bancs à lattes, kiosques) :
        // environ 960 000 avec les arbres simples (qui disparaissent en Haute, Ultra et Cinéma).
        println!("décor : {tris} triangles");
        assert!(tris > 20_000 && tris < 1_100_000, "{tris} triangles");
        assert!(!p.lenses.is_empty() && !p.heads.is_empty());
        assert!(p.chunks.len() < 200, "{} chunks", p.chunks.len());
    }
}
