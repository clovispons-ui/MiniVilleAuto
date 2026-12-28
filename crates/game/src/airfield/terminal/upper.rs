//! L'étage de l'aérogare : dalle, vides, escaliers mécaniques, tapis roulants, salles
//! d'embarquement, boutiques et salons. Les hauteurs où l'on marche sont dans `levels` ; ici, ce
//! qu'on voit et ce qui arrête. Même repère que le rez-de-chaussée.

use std::f32::consts::{FRAC_PI_2, PI};

use mapgen::airfield::{self as plan, Block, Names};

use super::{
    AMBER, CENTER, EAVES, GREEN, HX, NAVY, PALE_GLOW, PLASTER, SIGN, SPLIT_Z, WAY_OUT, hanging,
    kiosk_frame, local, planter, railing, seats, suitcase, text,
};
use crate::airfield::levels::{self, FLOOR_Y, SLAB, Stair};
use crate::interior::furniture::{self as furn, BLACK, Goods, STEEL, WALNUT, WHITE};
use crate::interior::print::{self, Floor};
use crate::interior::set::{Rgb, Set, Skin};

/// Marche d'un escalier mécanique : profondeur (m) ; motif du tapis roulant : pas (m).
pub(super) const TREAD: f32 = 0.4;
pub(super) const RIB: f32 = 0.5;
/// Hauteur des rampes (m).
const RAIL_H: f32 = 0.95;
/// Boutiques de l'étage : profondeur et hauteur.
const SHOP_D: f32 = 4.5;
const SHOP_H: f32 = 3.0;
/// Fond des boutiques, contre le garde-corps qui domine le hall.
const BACK_Z: f32 = SPLIT_Z - 0.16;
const TREAD_DARK: Rgb = [0.16, 0.17, 0.18];
const YELLOW: Rgb = [0.90, 0.66, 0.10];

/// Doubles rangées de sièges d'une salle, par rapport à l'axe de la passerelle.
pub(super) const LOUNGE: [[f32; 2]; 6] = [
    [-13.0, -20.6],
    [-13.0, -16.6],
    [-6.8, -16.6],
    [11.0, -20.6],
    [11.0, -16.6],
    [17.2, -20.6],
];
pub(super) const ROW: usize = 9;

/// Axe (x) de la passerelle de la porte `i`.
pub(super) fn arm(i: usize) -> f32 {
    levels::arm(i) - CENTER[0]
}

/// Les boutiques : milieu, largeur, enseigne, couleur.
const SHOPS: [(f32, f32, &str, Rgb); 10] = [
    (-128.0, 20.0, "SALON VIP", [0.14, 0.12, 0.10]),
    (-104.0, 16.0, "SOUVENIRS", [0.62, 0.16, 0.16]),
    (-82.0, 20.0, "BURGER", [0.70, 0.36, 0.06]),
    (-56.0, 22.0, "LIBRAIRIE", [0.10, 0.30, 0.34]),
    (0.0, 18.0, "SUSHI", [0.10, 0.10, 0.11]),
    (22.0, 18.0, "PARFUMS", [0.42, 0.12, 0.30]),
    (44.0, 16.0, "GLACES", [0.16, 0.42, 0.52]),
    (64.0, 18.0, "JOUETS", [0.12, 0.28, 0.58]),
    (102.0, 18.0, "ELECTRONIQUE", [0.10, 0.12, 0.16]),
    (124.0, 20.0, "BAR", [0.30, 0.16, 0.08]),
];

/// Place (x, z) de la personne qui tient chaque boutique.
pub(super) fn keepers() -> Vec<([f32; 2], Rgb)> {
    SHOPS
        .iter()
        .map(|&(x, _, _, accent)| ([x + 3.0, BACK_Z - 1.0], accent))
        .collect()
}

/// Sols de l'étage : dallage partout, moquette dans les salles d'embarquement.
pub(super) fn floors() -> Vec<(Floor, Block, f32)> {
    let tiles = levels::slabs()
        .into_iter()
        .map(|b| (Floor::Tiles, b, FLOOR_Y + 0.003));
    let carpets = (0..plan::GATES.len()).map(|i| {
        let a = arm(i);
        (
            Floor::Carpet,
            [a - 16.4, -24.3, a + 20.6, -14.4],
            FLOOR_Y + 0.009,
        )
    });
    tiles.chain(carpets).collect()
}

/// Escaliers mécaniques : ils partent du rez-de-chaussée, leurs flancs arrêtent aussi les passants.
pub(super) fn escalators(s: &mut Set) {
    for k in 0..levels::CORES.len() {
        for stair in levels::escalators(k) {
            on_slope(s, &stair, |s, run| escalator(s, run, stair.drift > 0.0));
        }
        // Panneau au pied de celui qui monte.
        let up = levels::escalators(k)[0];
        hanging(
            s,
            up.foot[0] - 1.2,
            2.3,
            up.foot[1],
            "PORTES 1 A 4",
            FLOOR_Y - SLAB,
        );
    }
}

/// Dessine dans le repère d'un escalier : pied à l'origine, montée vers +X.
fn on_slope(s: &mut Set, stair: &Stair, draw: impl FnOnce(&mut Set, f32)) {
    let dx = stair.head[0] - stair.foot[0];
    let yaw = if dx > 0.0 { 0.0 } else { PI };
    s.at([stair.foot[0], 0.0, stair.foot[1]], yaw, |s| {
        draw(s, dx.abs())
    });
}

fn escalator(s: &mut Set, run: f32, up: bool) {
    let half = levels::TREAD_W / 2.0;
    let top = FLOOR_Y;
    for side in [-1.0_f32, 1.0] {
        let n = [0.0, 0.0, side];
        for (z, n) in [(half + 0.16, n), (half, [0.0, 0.0, -side])] {
            let z = side * z;
            // Flanc plein, du sol à la rampe.
            s.face(
                Skin::Satin,
                [
                    [-0.6, 0.0, z],
                    [run, 0.0, z],
                    [run, top + 0.16, z],
                    [0.0, 0.16, z],
                ],
                n,
                [0.62, 0.64, 0.67],
            );
        }
        let z = side * (half + 0.08);
        let glass = [
            [0.0, 0.1, z],
            [run, top + 0.1, z],
            [run, top + RAIL_H, z],
            [0.0, RAIL_H, z],
        ];
        s.face(Skin::Glass, glass, n, furn::GLASS);
        s.face(Skin::Glass, glass, [0.0, 0.0, -side], furn::GLASS);
        // Main courante noire : à plat aux deux bouts, en pente entre les deux.
        let rail = [
            [-0.7, RAIL_H - 0.3, z],
            [-0.55, RAIL_H, z],
            [0.0, RAIL_H, z],
            [run, top + RAIL_H, z],
            [run + 0.55, top + RAIL_H, z],
            [run + 0.7, top + RAIL_H - 0.3, z],
        ];
        for w in rail.windows(2) {
            s.bar(Skin::Matte, w[0], w[1], 0.045, BLACK);
        }
        // Plinthe métallique et liseré lumineux sous la rampe.
        s.bar(
            Skin::Metal,
            [0.0, 0.17, z],
            [run, top + 0.17, z],
            0.05,
            STEEL,
        );
        s.solid([0.0, 0.0, z - 0.07], [run, top + 1.2, z + 0.07]);
    }
    // Peignes d'entrée et de sortie, et flèche de sens : verte pour monter, ambre pour descendre.
    for (x0, x1, y) in [(-0.6, 0.05, 0.03), (run - 0.05, run + 0.6, top + 0.012)] {
        s.slab(
            Skin::Metal,
            [x0, y - 0.02, -half],
            [x1, y, half],
            [0.50, 0.52, 0.55],
        );
    }
    let light = if up { GREEN } else { AMBER };
    for (x, y) in [(-0.45, 0.62), (run + 0.45, top + 0.62)] {
        for side in [-1.0_f32, 1.0] {
            s.cube(
                Skin::Glow,
                [x, y, side * (half + 0.08)],
                [0.14, 0.14, 0.10],
                light,
            );
        }
    }
    // Dessous plein : on ne se glisse pas sous le haut des marches.
    s.solid([run - 0.6, 0.0, -half], [run, top - 0.45, half]);
    s.slab(
        Skin::Satin,
        [run - 0.02, 0.0, -half - 0.16],
        [run, top - 0.05, half + 0.16],
        PLASTER,
    );
}

/// Les marches d'un escalier de `run` m, dans son repère : on les fait glisser d'une marche en
/// boucle, sans raccord visible.
pub(super) fn treads(run: f32) -> Set {
    let mut s = Set::new(1);
    let half = levels::TREAD_W / 2.0 - 0.01;
    let n = (run / TREAD).round() as usize;
    let rise = FLOOR_Y / n as f32;
    for k in 0..n {
        let (x, y) = (k as f32 * TREAD, k as f32 * rise);
        s.slab(
            Skin::Metal,
            [x, y - 0.05, -half],
            [x + TREAD, y, half],
            TREAD_DARK,
        );
        for z in [-half, half - 0.03] {
            s.slab(
                Skin::Matte,
                [x, y - 0.04, z],
                [x + TREAD, y + 0.004, z + 0.03],
                YELLOW,
            );
        }
        // Contremarche, et nez jaune.
        s.slab(
            Skin::Metal,
            [x + TREAD - 0.02, y - 0.05, -half],
            [x + TREAD, y + rise, half],
            [0.12, 0.13, 0.14],
        );
        s.slab(
            Skin::Matte,
            [x, y - 0.04, -half],
            [x + 0.03, y + 0.003, half],
            YELLOW,
        );
    }
    s
}

/// La surface d'un tapis roulant de `len` m, à faire glisser d'un motif en boucle.
pub(super) fn belt(len: f32) -> Set {
    let mut s = Set::new(1);
    let half = levels::TREAD_W / 2.0 - 0.08;
    let n = ((len - 1.2) / RIB) as usize;
    for k in 0..n {
        let x = 0.6 + k as f32 * RIB;
        s.slab(
            Skin::Matte,
            [x, 0.0, -half],
            [x + RIB, 0.022, half],
            TREAD_DARK,
        );
        s.slab(
            Skin::Metal,
            [x, 0.0, -half],
            [x + 0.035, 0.026, half],
            [0.40, 0.42, 0.45],
        );
    }
    s
}

/// Tout l'étage. Rien ne touche le rez-de-chaussée : ces volumes n'arrêtent que ceux d'en haut.
pub(super) fn upper(names: &Names) -> Set {
    let mut s = Set::new(40_411);
    slab(&mut s);
    guard_rails(&mut s);
    walkways(&mut s);
    for i in 0..plan::GATES.len() {
        bridge(&mut s, i);
        lounge(&mut s, i, names);
    }
    shops(&mut s);
    corners(&mut s);
    signs(&mut s);
    s
}

/// La dalle, et dessous les plafonniers du rez-de-chaussée.
fn slab(s: &mut Set) {
    for [x0, z0, x1, z1] in levels::slabs() {
        s.slab(
            Skin::Satin,
            [x0, FLOOR_Y - SLAB, z0],
            [x1, FLOOR_Y, z1],
            PLASTER,
        );
        // Un peu sous le sol fini : un bord à hauteur des pieds accroche.
        s.solid([x0, FLOOR_Y - SLAB, z0], [x1, FLOOR_Y - SLAB + 0.12, z1]);
    }
    let open = |x: f32, z: f32| {
        let wells = (0..levels::CORES.len()).map(levels::well);
        wells
            .chain([levels::ATRIUM])
            .any(|b| (b[0] - 1.0..b[2] + 1.0).contains(&x) && (b[1] - 0.6..b[3] + 0.6).contains(&z))
    };
    let n = (2.0 * HX / 7.5) as usize;
    for i in 0..n {
        let x = -HX + 3.75 + 7.5 * i as f32;
        for z in [-21.6, -16.0, -8.6, -5.2] {
            if !open(x, z) {
                s.at([x, 0.0, z], 0.0, |s| {
                    furn::light_panel(s, FLOOR_Y - SLAB, 1.5, 0.45)
                });
            }
        }
    }
}

fn guard_rails(s: &mut Set) {
    let half = levels::TREAD_W / 2.0 + 0.1;
    for k in 0..levels::CORES.len() {
        let [x0, z0, x1, z1] = levels::well(k);
        let [up, down] = levels::escalators(k);
        railing(s, [x0, z0], [x1, z0], FLOOR_Y);
        railing(s, [x0, z1], [x1, z1], FLOOR_Y);
        railing(s, [x1, z0], [x1, up.head[1] - half], FLOOR_Y);
        railing(s, [x0, down.head[1] + half], [x0, z1], FLOOR_Y);
    }
    let [x0, z0, x1, _] = levels::ATRIUM;
    railing(s, [x0, z0], [x1, z0], FLOOR_Y);
    railing(s, [x0, z0], [x0, BACK_Z], FLOOR_Y);
    railing(s, [x1, z0], [x1, BACK_Z], FLOOR_Y);
    railing(s, [WAY_OUT[0], BACK_Z], [WAY_OUT[1], BACK_Z], FLOOR_Y);
}

fn walkways(s: &mut Set) {
    let half = levels::TREAD_W / 2.0;
    for k in 0..levels::WALKWAYS.len() {
        let [east, west] = levels::walkway(k);
        let [x0, _, x1, _] = east.area;
        for z in [
            east.area[3] + 0.05,
            (east.area[1] + west.area[3]) / 2.0,
            west.area[1] - 0.05,
        ] {
            s.slab(
                Skin::Glass,
                [x0, FLOOR_Y, z - 0.015],
                [x1, FLOOR_Y + 0.88, z + 0.015],
                furn::GLASS,
            );
            s.slab(
                Skin::Matte,
                [x0 - 0.3, FLOOR_Y + 0.88, z - 0.045],
                [x1 + 0.3, FLOOR_Y + 0.96, z + 0.045],
                BLACK,
            );
            s.slab(
                Skin::Metal,
                [x0 - 0.1, FLOOR_Y, z - 0.07],
                [x1 + 0.1, FLOOR_Y + 0.12, z + 0.07],
                STEEL,
            );
            s.solid([x0, FLOOR_Y, z - 0.06], [x1, FLOOR_Y + 1.1, z + 0.06]);
        }
        for z in [levels::EAST_Z, levels::WEST_Z] {
            for (a, b) in [(x0 - 0.25, x0 + 0.62), (x1 - 0.62, x1 + 0.25)] {
                s.slab(
                    Skin::Metal,
                    [a, FLOOR_Y, z - half + 0.06],
                    [b, FLOOR_Y + 0.03, z + half - 0.06],
                    [0.50, 0.52, 0.55],
                );
            }
        }
    }
}

/// Entrée de la passerelle `i`, passerelle et cabine.
fn bridge(s: &mut Set, i: usize) {
    let y = FLOOR_Y;
    let top = y + levels::BRIDGE_H;
    let front = -24.7;
    let [cx0, cz0, cx1, _] = local(levels::corridor(i));
    let mid = (cx0 + cx1) / 2.0;
    s.cube(
        Skin::Satin,
        [mid, top + 0.1, front + 0.25],
        [3.2, 0.6, 0.1],
        SIGN,
    );
    text(
        s,
        Skin::Glow,
        [mid, top + 0.22, front + 0.31],
        0.34,
        &format!("PORTE {}", i + 1),
        AMBER,
    );
    // Plancher, parois basses et hautes (le vitrage est au milieu), plafond, lumière.
    let [_, kz0, kx1, kz1] = local(levels::cab(i));
    let end = front + 0.1;
    let floor = |s: &mut Set, a: [f32; 2], b: [f32; 2]| {
        s.slab(
            Skin::Matte,
            [a[0], y - 0.06, a[1]],
            [b[0], y + 0.01, b[1]],
            [0.18, 0.2, 0.24],
        );
        s.slab(
            Skin::Satin,
            [a[0], top - 0.05, a[1]],
            [b[0], top, b[1]],
            PLASTER,
        );
    };
    floor(s, [cx0, cz0], [cx1, end]);
    floor(s, [cx1, kz0], [kx1, kz1]);
    // Le plafond arrête la caméra (elle reste dans le tube au lieu de filmer le toit) ; il est
    // au-dessus de la tête, personne ne s'y cogne.
    s.solid([cx0, top, cz0], [cx1, top + 0.3, end]);
    s.solid([cx1, top, kz0], [kx1, top + 0.3, kz1]);
    let wall = |s: &mut Set, x: f32, za: f32, zb: f32| {
        for (lo, hi) in [(y, 4.35), (5.55, top - 0.05)] {
            s.slab(Skin::Satin, [x - 0.05, lo, za], [x + 0.05, hi, zb], PLASTER);
        }
        s.solid([x - 0.12, y, za], [x + 0.12, top, zb]);
    };
    wall(s, cx0 + 0.08, cz0, end);
    wall(s, cx1 - 0.08, kz1, end);
    for (za, zb, xa, xb) in [
        (kz0 - 0.1, kz0 + 0.02, cx0, kx1),
        (kz1 - 0.02, kz1 + 0.1, cx1, kx1),
    ] {
        s.slab(Skin::Satin, [xa, y, za], [xb, top, zb], PLASTER);
        s.solid([xa, y, za], [xb, top, zb]);
    }
    s.cube(
        Skin::Glow,
        [mid, top - 0.08, (cz0 + end) / 2.0],
        [0.3, 0.03, end - cz0 - 1.0],
        PALE_GLOW,
    );
    // Soufflet noir au bout de la cabine, contre le fuselage.
    for (za, zb) in [(kz0, kz0 + 0.35), (kz1 - 0.35, kz1)] {
        s.slab(Skin::Matte, [kx1 - 0.3, y, za], [kx1, top, zb], BLACK);
    }
    s.slab(
        Skin::Matte,
        [kx1 - 0.3, top - 0.35, kz0],
        [kx1, top, kz1],
        BLACK,
    );
}

/// Salle d'embarquement : sièges, comptoir, lecteurs de cartes, écran de destination.
fn lounge(s: &mut Set, i: usize, names: &Names) {
    let a = arm(i);
    for [dx, z] in LOUNGE {
        for (dz, yaw) in [(super::BACK, 0.0), (-super::BACK, PI)] {
            s.at([a + dx, FLOOR_Y, z + dz], yaw, |s| seats(s, ROW));
        }
        if s.roll() < 0.6 {
            let at = [a + dx + s.between(-2.0, 2.0), FLOOR_Y, z + 0.95];
            s.at(at, 0.2, suitcase);
        }
    }
    let (airline, color) = &names.airlines[i % names.airlines.len()];
    s.at([a + 4.6, FLOOR_Y, -21.8], 0.0, |s| {
        furn::counter(s, 2.6, 0.7, NAVY, WHITE);
        s.cube(Skin::Satin, [0.0, 0.3, 0.73], [2.4, 0.5, 0.02], *color);
        s.at([0.5, furn::COUNTER_TOP, 0.35], 0.0, furn::till);
    });
    // Portillons : on passe entre deux bornes au voyant vert.
    for x in [a - 1.5, a, a + 1.5] {
        s.block(
            Skin::Satin,
            [x, FLOOR_Y, -21.9],
            [0.22, 1.02, 1.3],
            [0.32, 0.34, 0.38],
        );
        s.cube(
            Skin::Glow,
            [x, FLOOR_Y + 1.02, -21.5],
            [0.12, 0.015, 0.22],
            GREEN,
        );
    }
    s.at([a - 2.4, FLOOR_Y, -19.0], FRAC_PI_2, |s| {
        furn::rope_line(s, 2)
    });
    // Écran : porte, compagnie, destination.
    let city = names
        .flights
        .get(i * 2 % names.flights.len().max(1))
        .map_or("", String::as_str);
    s.at([a + 4.6, FLOOR_Y, -24.2], 0.0, |s| {
        for x in [-1.3_f32, 1.3] {
            s.tube(Skin::Metal, [x, 0.0, 0.0], 0.04, 2.3, STEEL);
        }
        s.cube(Skin::Satin, [0.0, 1.9, 0.0], [3.6, 1.35, 0.14], BLACK);
        text(s, Skin::Glow, [0.0, 2.78, 0.08], 0.3, city, PALE_GLOW);
        text(
            s,
            Skin::Glow,
            [0.0, 2.38, 0.08],
            0.24,
            airline,
            color.map(|c| 0.5 + c),
        );
        text(
            s,
            Skin::Glow,
            [0.0, 2.02, 0.08],
            0.22,
            "EMBARQUEMENT",
            GREEN,
        );
    });
}

fn shops(s: &mut Set) {
    for (n, (x, w, name, accent)) in SHOPS.into_iter().enumerate() {
        s.at([x, FLOOR_Y, BACK_Z], PI, |s| {
            kiosk_frame(s, [w, SHOP_H, SHOP_D], name, accent);
            // Le garde-corps du hall ne monte qu'à la taille : la boutique a son propre fond.
            s.slab(
                Skin::Matte,
                [-w / 2.0, 0.0, -0.1],
                [w / 2.0, SHOP_H, 0.02],
                [0.80, 0.80, 0.79],
            );
            s.solid([-w / 2.0, 0.0, -0.1], [w / 2.0, SHOP_H, 0.02]);
            // Comptoir de caisse : la personne se tient derrière (voir `keepers`).
            s.at([-3.0, 0.0, 1.7], 0.0, |s| {
                furn::counter(s, 3.2, 0.7, accent, WHITE);
                s.at([0.6, furn::COUNTER_TOP, 0.35], 0.0, furn::till);
            });
            let left = -w / 2.0 + 0.5;
            let right = w / 2.0 - 0.5;
            fill(s, n, left, right);
        });
    }
    // Toilettes, tout à l'est.
    s.at([142.5, FLOOR_Y, BACK_Z], PI, |s| {
        s.block(
            Skin::Matte,
            [0.0, 0.0, 2.0],
            [13.0, SHOP_H, 4.0],
            [0.74, 0.77, 0.79],
        );
        for (x, name) in [(-3.4_f32, "DAMES"), (3.4, "HOMMES")] {
            s.cube(Skin::Satin, [x, 0.0, 4.01], [1.1, 2.2, 0.04], NAVY);
            text(s, Skin::Glow, [x, 2.45, 4.02], 0.3, name, PALE_GLOW);
        }
    });
}

/// Ce que vend la boutique `n`, de part et d'autre de sa caisse (repère de la boutique).
fn fill(s: &mut Set, n: usize, left: f32, right: f32) {
    let shelves = |s: &mut Set, goods: &[&[Goods]]| {
        for (k, goods) in goods.iter().enumerate() {
            let x = 0.6 + 3.3 * k as f32;
            if x + 1.5 < right {
                s.at([x + 1.0, 0.0, 0.05], 0.0, |s| {
                    furn::shelf(s, [3.0, 2.3, 0.4], 5, WHITE, goods)
                });
            }
        }
        s.at([left + 1.6, 0.0, 0.05], 0.0, |s| {
            furn::shelf(s, [2.8, 2.3, 0.4], 5, WHITE, goods[0])
        });
    };
    match n {
        // Salon : canapés, bar.
        0 => {
            for x in [2.6_f32, 7.0] {
                s.at([x, 0.0, 2.3], 0.0, |s| {
                    furn::rug(s, 3.6, 3.2, [0.20, 0.17, 0.15]);
                    furn::coffee_table(s, 1.0, 0.6);
                    s.at([0.0, 0.0, -1.5], 0.0, |s| {
                        furn::sofa(s, 2.2, [0.36, 0.22, 0.13])
                    });
                });
            }
            s.at([-3.0, 0.0, 0.05], 0.0, |s| furn::back_bar(s, 3.0));
            s.at([left + 1.2, 0.0, 1.2], 0.0, |s| furn::plant(s, 1.7));
        }
        1 => shelves(
            s,
            &[&[Goods::Bags, Goods::Boxes], &[Goods::Gadgets, Goods::Bags]],
        ),
        3 => {
            shelves(s, &[&[Goods::Books], &[Goods::Books], &[Goods::Books]]);
            s.at([5.0, 0.0, 2.9], 0.0, |s| {
                furn::gondola(s, 3.0, 1.3, WALNUT, &[Goods::Books])
            });
        }
        // Restauration : cuisine au fond, tables devant.
        2 | 4 | 6 | 9 => {
            s.at([-3.0, 0.0, 0.05], 0.0, |s| {
                if n == 9 {
                    furn::back_bar(s, 3.0);
                } else {
                    furn::fridges(s, 3);
                }
            });
            for (k, cell) in [print::MENU, print::PRICES].into_iter().enumerate() {
                s.picture(
                    Skin::Screen,
                    [-4.0 + 1.9 * k as f32, 2.25, 0.5],
                    (1.5, 0.8),
                    cell,
                );
            }
            for x in [-4.0_f32, -2.6] {
                s.at([x, 0.0, 3.1], 0.0, |s| furn::stool(s, [0.5, 0.22, 0.14]));
            }
            let mut x = 1.6;
            while x < right - 0.8 {
                for z in [1.2_f32, 3.3] {
                    s.at([x + 0.3 * z, 0.0, z], x + z, |s| {
                        furn::bistro_table(s, 2, WHITE, [0.5, 0.22, 0.14])
                    });
                }
                x += 2.5;
            }
        }
        5 => {
            shelves(s, &[&[Goods::Bottles], &[Goods::Boxes, Goods::Bottles]]);
            for x in [2.4_f32, 6.0] {
                s.at([x, 0.0, 2.9], 0.0, |s| {
                    furn::perfume_island(s, [0.30, 0.10, 0.22])
                });
            }
        }
        7 => {
            shelves(s, &[&[Goods::Gadgets, Goods::Boxes], &[Goods::Boxes]]);
            s.at([4.4, 0.0, 2.9], 0.0, |s| {
                furn::gondola(s, 3.4, 1.2, [0.70, 0.55, 0.10], &[Goods::Gadgets])
            });
        }
        _ => {
            for x in [2.2_f32, 6.2] {
                s.at([x, 0.0, 2.6], 0.0, |s| furn::tech_table(s, 2.6));
                s.at([x, 0.0, 0.05], 0.0, |s| {
                    furn::wall_screen(s, 2.4, 1.3, print::WORLD)
                });
            }
            s.at([left + 1.8, 0.0, 0.05], 0.0, |s| {
                furn::shelf(s, [3.0, 2.3, 0.4], 5, BLACK, &[Goods::Gadgets])
            });
        }
    }
}

/// Entre deux salles d'embarquement : canapés face aux pistes, distributeurs, plantes.
fn corners(s: &mut Set) {
    for x in [-78.0_f32, -6.0, 66.0, 134.0] {
        s.at([x, FLOOR_Y, -19.4], 0.0, |s| {
            furn::rug(s, 7.0, 5.0, [0.24, 0.28, 0.35]);
            for dx in [-1.9_f32, 1.9] {
                s.at([dx, 0.0, 0.0], 0.0, |s| furn::coffee_table(s, 1.2, 0.7));
                s.at([dx, 0.0, 1.9], PI, |s| {
                    furn::sofa(s, 2.3, [0.24, 0.34, 0.36])
                });
            }
        });
        s.at([x + 5.4, FLOOR_Y, -24.1], 0.0, |s| furn::fridges(s, 2));
        s.at([x - 5.6, FLOOR_Y, -23.4], 0.0, planter);
        s.at([x + 5.4, FLOOR_Y, -14.6], 0.0, planter);
    }
    // Belvédère sur le hall, sous le tableau des départs.
    s.at([84.0, FLOOR_Y, -1.2], 0.0, |s| seats(s, 9));
    for x in [78.0_f32, 90.0] {
        s.at([x, FLOOR_Y, 0.6], 0.0, planter);
    }
    for x in [-44.0_f32, -10.5] {
        s.at([x, FLOOR_Y, 0.6], 0.0, planter);
    }
}

fn signs(s: &mut Set) {
    let y = FLOOR_Y + 2.7;
    let roof = EAVES + 0.6;
    for (x, line) in [
        (-90.0, "PORTE 1"),
        (-33.0, "PORTES 1 - 2"),
        (0.0, "PORTES 3 - 4"),
        (60.0, "PORTES 3 - 4"),
        (-57.0, "BOUTIQUES"),
        (112.0, "TOILETTES"),
    ] {
        hanging(s, x, y, -9.35, line, roof);
    }
    for k in 0..levels::CORES.len() {
        let down = levels::escalators(k)[1];
        hanging(
            s,
            down.head[0] - 1.0,
            y,
            down.head[1],
            "BAGAGES - SORTIE",
            roof,
        );
    }
}
