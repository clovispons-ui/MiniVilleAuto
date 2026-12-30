//! Plans des intérieurs, purs : une pièce rectangulaire par type de lieu, meublée selon le
//! commerce. La porte est au milieu du mur sud (z = +profondeur/2), le joueur arrive juste
//! devant. Repère local : X vers l'est, Z vers le sud, Y vers le haut, origine au centre de la
//! pièce, sol à y = 0.
//!
//! Les points utiles au jeu (caisse, lit, coffre) sont au même endroit dans toutes les pièces
//! d'un même type : les autres modules n'ont pas à connaître le détail du plan.

use std::collections::{HashSet, VecDeque};
use std::f32::consts::{FRAC_PI_2, PI};

use super::furniture::{self as f, Goods};
use super::print::{self, Floor};
use super::set::{Rgb, Set, Skin, mix, shade};
use super::shop::Stock;

/// Les types d'intérieur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Shop,
    Bank,
    Home,
    Garage,
    /// Le stand de tir, derrière l'armurerie.
    Range,
}

/// Le métier d'une boutique : il choisit le plan, les meubles et les marchandises.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Trade {
    Bakery,
    Cafe,
    Restaurant,
    Bar,
    Butcher,
    Pharmacy,
    Hair,
    Beauty,
    Fashion,
    Shoes,
    Grocery,
    Optician,
    Jewelry,
    Florist,
    Press,
    Electronics,
    Books,
    Cinema,
    General,
    Dealer,
    Bodyshop,
    Armory,
}

impl Trade {
    #[cfg(test)]
    pub const ALL: [Trade; 22] = [
        Trade::Bakery,
        Trade::Cafe,
        Trade::Restaurant,
        Trade::Bar,
        Trade::Butcher,
        Trade::Pharmacy,
        Trade::Hair,
        Trade::Beauty,
        Trade::Fashion,
        Trade::Shoes,
        Trade::Grocery,
        Trade::Optician,
        Trade::Jewelry,
        Trade::Florist,
        Trade::Press,
        Trade::Electronics,
        Trade::Books,
        Trade::Cinema,
        Trade::General,
        Trade::Dealer,
        Trade::Bodyshop,
        Trade::Armory,
    ];

    /// Le métier d'après l'enseigne ; les lieux spéciaux se reconnaissent à ce qu'ils vendent.
    pub fn of(label: &str, stock: Option<Stock>) -> Trade {
        match stock {
            Some(Stock::Dealer) => return Trade::Dealer,
            Some(Stock::Paint) => return Trade::Bodyshop,
            Some(Stock::Arms) => return Trade::Armory,
            _ => {}
        }
        match label {
            "BOULANGERIE" => Trade::Bakery,
            "CAFE" => Trade::Cafe,
            "RESTAURANT" => Trade::Restaurant,
            "BAR" => Trade::Bar,
            "BOUCHERIE" => Trade::Butcher,
            "PHARMACIE" => Trade::Pharmacy,
            "COIFFURE" => Trade::Hair,
            "BEAUTE" => Trade::Beauty,
            "BOUTIQUE" => Trade::Fashion,
            "CHAUSSURES" => Trade::Shoes,
            "EPICERIE" => Trade::Grocery,
            "OPTICIEN" => Trade::Optician,
            "BIJOUTERIE" => Trade::Jewelry,
            "FLEURISTE" => Trade::Florist,
            "PRESSE" => Trade::Press,
            "ELECTRONIQUE" => Trade::Electronics,
            "LIBRAIRIE" => Trade::Books,
            "CINEMA" => Trade::Cinema,
            _ => Trade::General,
        }
    }
}

/// Largeur (X), profondeur (Z) et hauteur sous plafond (m).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub width: f32,
    pub depth: f32,
    pub height: f32,
}

impl Size {
    /// Où le joueur apparaît : devant la porte, dans l'axe.
    pub fn spawn(&self) -> [f32; 2] {
        [0.0, self.depth / 2.0 - ARRIVE_FROM_DOOR]
    }

    /// Le point de la porte, sur le mur sud.
    pub fn door(&self) -> [f32; 2] {
        [0.0, self.depth / 2.0]
    }
}

/// Ce que fait une personne présente quand personne ne la menace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Doing {
    /// Debout, elle regarde autour d'elle.
    #[default]
    Stand,
    /// Assise sur une chaise : `at` est le siège.
    Sit,
    /// Parle avec les mains (à un voisin, au vendeur).
    Talk,
    /// Téléphone à l'oreille.
    Phone,
}

/// Une personne présente : place, lacet (0 : regarde vers le nord, −Z) et occupation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Person {
    pub at: [f32; 2],
    pub yaw: f32,
    pub doing: Doing,
}

impl Person {
    /// Où elle se tient debout quand elle se lève, les mains en l'air : à côté de sa chaise si
    /// elle est assise, sinon là où elle est.
    pub fn standing(&self) -> [f32; 2] {
        if self.doing != Doing::Sit {
            return self.at;
        }
        // Un pas de côté, sur sa droite : la table est devant, le dossier derrière.
        let (s, c) = self.yaw.sin_cos();
        [self.at[0] + c * STAND_ASIDE, self.at[1] - s * STAND_ASIDE]
    }
}

/// Le pas de côté d'une personne assise qui se lève (m).
pub const STAND_ASIDE: f32 = 0.55;

const fn person(x: f32, z: f32, yaw: f32) -> Person {
    Person {
        at: [x, z],
        yaw,
        doing: Doing::Stand,
    }
}

const fn busy(x: f32, z: f32, yaw: f32, doing: Doing) -> Person {
    Person {
        at: [x, z],
        yaw,
        doing,
    }
}

/// Les chaises d'une table de bistrot posée en `at` et tournée de `yaw` (même calcul que
/// `furniture::bistro_table`) : pour chacune, la place d'une personne assise, qui regarde la table.
fn seats(at: [f32; 2], yaw: f32, chairs: usize) -> Vec<Person> {
    let (s, c) = yaw.sin_cos();
    (0..chairs)
        .map(|k| {
            let a = std::f32::consts::TAU * k as f32 / chairs as f32 + 0.5;
            // Un peu en avant du centre de la chaise, vers la table : le bassin tombe sur l'assise.
            let r = f::CHAIR_RING - SIT_INTO;
            let (x, z) = (a.sin() * r, a.cos() * r);
            busy(
                at[0] + x * c + z * s,
                at[1] - x * s + z * c,
                a + yaw,
                Doing::Sit,
            )
        })
        .collect()
}

/// De combien une personne assise est posée en avant du centre de sa chaise (m).
const SIT_INTO: f32 = 0.06;

/// Institut de beauté : les tables de manucure, le long du mur ouest (z), et leur distance au mur.
const MANICURE: [f32; 2] = [-1.1, 1.5];
const MANICURE_OUT: f32 = 0.95;

/// Une voiture exposée ou rangée : place, lacet, hauteur du support.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CarSpot {
    pub at: [f32; 2],
    pub yaw: f32,
    pub lift: f32,
}

#[derive(Debug)]
pub struct Room {
    pub size: Size,
    pub floor: Floor,
    pub set: Set,
    /// Lumières : positions `[x, y, z]`.
    pub lights: Vec<[f32; 3]>,
    /// Couleur des lumières.
    pub glow: Rgb,
    pub people: Vec<Person>,
    pub cars: Vec<CarSpot>,
    /// Râteliers d'armes : places `[x, y, z]` et lacet du mur.
    pub racks: Vec<([f32; 3], f32)>,
    /// Devant la sortie de service (boutiques et banque), si un pan de mur est libre.
    pub back: Option<[f32; 2]>,
}

/// Distance de la porte (mur sud) à laquelle on apparaît, et à laquelle on peut ressortir.
pub const ARRIVE_FROM_DOOR: f32 = 1.5;
pub const EXIT_RANGE: f32 = 2.2;
/// Distance (m) à laquelle on pousse la sortie de service.
pub const BACK_RANGE: f32 = 1.3;
/// Le lit de la maison : son centre, et la distance à laquelle on peut y dormir (P39).
pub const BED: [f32; 2] = [-3.4, -3.45];
pub const SLEEP_RANGE: f32 = 2.6;
/// Le comptoir d'une boutique : le point où se tient le client, devant le comptoir (P40).
pub const COUNTER: [f32; 2] = [0.0, -1.9];
pub const COUNTER_RANGE: f32 = 2.8;
/// Derrière le comptoir : la personne à la caisse, qui regarde la porte.
pub const CASHIER: [f32; 2] = [0.0, -3.95];
/// Devant la porte du coffre de la banque, et la distance à laquelle on le perce (P46).
pub const VAULT: [f32; 2] = [0.0, -5.0];
pub const VAULT_RANGE: f32 = 1.9;
/// Clients, guichet et vigile de la banque : place et lacet. Le vigile est en dernier.
pub const HOSTAGES: [([f32; 2], f32); 5] = [
    ([-5.2, 1.4], 2.4),
    ([4.6, 0.8], 0.6),
    ([0.0, -3.6], PI),
    ([-2.6, -0.9], 0.2),
    ([2.6, 5.0], 2.9),
];

/// Dans l'armurerie, devant la porte du stand de tir ; et sa place le long du mur est (z).
const RANGE_Z: f32 = 2.2;
pub const RANGE_DOOR: [f32; 2] = [7.0 - SERVICE_STAND, RANGE_Z];
/// Au stand : là où l'on tire, et la profondeur (z) du rail de chaque silhouette.
pub const FIRING: [f32; 2] = [0.0, 8.6];
pub const SLOTS: usize = 5;
pub const SLOT_Z: [f32; SLOTS] = [1.0, -2.0, -5.0, -8.0, -11.0];
/// La tablette du pas de tir (z).
const BENCH_Z: f32 = 7.6;

/// Arrière du comptoir d'une boutique (z), et sa profondeur.
const DESK_Z: f32 = -3.4;
const DESK_D: f32 = 0.62;

/// Dimensions d'une pièce.
pub fn size_of(kind: Kind, trade: Trade) -> Size {
    let (width, depth, height) = match (kind, trade) {
        (Kind::Bank, _) => (18.0, 13.0, 5.2),
        (Kind::Home, _) => (12.0, 9.4, 3.0),
        (Kind::Garage, _) => (17.0, 13.0, 4.4),
        (Kind::Range, _) => (9.0, 28.0, 3.2),
        (Kind::Shop, Trade::Dealer) => (24.0, 17.0, 5.4),
        (Kind::Shop, Trade::Bodyshop) => (17.0, 13.0, 4.8),
        (Kind::Shop, Trade::Restaurant | Trade::Cinema | Trade::Grocery) => (16.0, 12.0, 3.9),
        (Kind::Shop, _) => (14.0, 11.0, 3.8),
    };
    Size {
        width,
        depth,
        height,
    }
}

// --- La coquille ----------------------------------------------------------------------------

/// Couleurs et façon des murs.
struct Shell {
    wall: Rgb,
    /// Soubassement de 1 m, ou `None` pour un mur uni.
    low: Option<Rgb>,
    trim: Rgb,
    ceiling: Rgb,
    floor: Floor,
    /// Vitrines de part et d'autre de la porte.
    windows: bool,
    /// Panneau « ouvert » sur la porte.
    sign: bool,
}

/// Lumière du jour (0 la nuit, 1 en plein jour) d'après l'heure.
pub fn daylight(hours: f32) -> f32 {
    let up = ((hours - 6.5) / 2.0).clamp(0.0, 1.0);
    let down = ((21.0 - hours) / 2.0).clamp(0.0, 1.0);
    up.min(down)
}

/// Murs (bloquants, comme le plafond qui arrête la caméra), soubassements, plinthes, corniche,
/// porte vitrée et vitrines.
fn shell(s: &mut Set, size: Size, look: &Shell, day: f32) {
    let (w, d, h) = (size.width / 2.0, size.depth / 2.0, size.height);
    const T: f32 = 0.3;
    let walls = [
        ([-w - T, 0.0, -d - T], [w + T, h, -d]),
        ([-w - T, 0.0, d], [w + T, h, d + T]),
        ([-w - T, 0.0, -d], [-w, h, d]),
        ([w, 0.0, -d], [w + T, h, d]),
    ];
    for (min, max) in walls {
        s.slab(Skin::Matte, min, max, look.wall);
        s.solid(min, max);
    }
    s.slab(
        Skin::Matte,
        [-w - T, h, -d - T],
        [w + T, h + T, d + T],
        look.ceiling,
    );
    s.solid([-w - T, h, -d - T], [w + T, h + T, d + T]);
    // Habillage : une bande par mur, dessinée le long du mur nord puis tournée.
    let sides = [
        ([0.0, 0.0, -d], 0.0, w, false),
        ([0.0, 0.0, d], PI, w, true),
        ([-w, 0.0, 0.0], FRAC_PI_2, d, false),
        ([w, 0.0, 0.0], -FRAC_PI_2, d, false),
    ];
    for (at, yaw, half, south) in sides {
        s.at(at, yaw, |s| {
            // Le mur sud s'interrompt à la porte.
            let runs: &[(f32, f32)] = if south {
                &[(-half, -0.78), (0.78, half)]
            } else {
                &[(-half, half)]
            };
            for &(a, b) in runs {
                if let Some(low) = look.low {
                    s.slab(Skin::Satin, [a, 0.0, 0.0], [b, 1.0, 0.012], low);
                    s.slab(Skin::Satin, [a, 0.99, 0.0], [b, 1.05, 0.035], look.trim);
                    let n = ((b - a) / 1.1).round().max(1.0) as usize;
                    let step = (b - a) / n as f32;
                    for k in 0..n {
                        let x = a + step * k as f32;
                        s.slab(
                            Skin::Satin,
                            [x + 0.10, 0.22, 0.0],
                            [x + step - 0.10, 0.90, 0.022],
                            shade(low, 1.09),
                        );
                    }
                }
                s.slab(Skin::Satin, [a, 0.0, 0.0], [b, 0.13, 0.026], look.trim);
            }
            s.slab(
                Skin::Matte,
                [-half, h - 0.14, 0.0],
                [half, h, 0.05],
                look.trim,
            );
            s.slab(
                Skin::Matte,
                [-half, h - 0.06, 0.0],
                [half, h, 0.11],
                look.trim,
            );
        });
    }
    s.at([0.0, 0.0, d], PI, |s| {
        glass_door(s, look.trim, day, look.sign);
        if look.windows {
            let span = w - 1.5;
            let ww = (span - 0.5).min(4.6);
            for side in [-1.0_f32, 1.0] {
                s.at([side * (1.25 + ww / 2.0), 0.0, 0.0], 0.0, |s| {
                    window(s, ww, 0.55, 2.55, look.trim, day)
                });
            }
        }
    });
}

/// Couleurs du dehors vu à travers une vitre : ciel, façades d'en face, trottoir.
fn outside(day: f32) -> [Rgb; 3] {
    let night = [[0.03, 0.04, 0.08], [0.05, 0.05, 0.07], [0.04, 0.04, 0.05]];
    let noon = [[0.78, 0.94, 1.20], [0.92, 0.86, 0.74], [0.62, 0.60, 0.57]];
    [0, 1, 2].map(|i| mix(night[i], noon[i], day))
}

/// Porte d'entrée vitrée, vue de l'intérieur : cadre, battant, poignée, panneau « ouvert ».
fn glass_door(s: &mut Set, trim: Rgb, day: f32, sign: bool) {
    let [sky, stone, _] = outside(day);
    s.slab(Skin::Satin, [-0.75, 0.0, 0.0], [-0.60, 2.45, 0.09], trim);
    s.slab(Skin::Satin, [0.60, 0.0, 0.0], [0.75, 2.45, 0.09], trim);
    s.slab(Skin::Satin, [-0.75, 2.30, 0.0], [0.75, 2.45, 0.09], trim);
    s.slab(Skin::Glow, [-0.60, 0.0, 0.0], [0.60, 1.30, 0.010], stone);
    s.slab(
        Skin::Glow,
        [-0.60, 1.30, 0.0],
        [0.60, 2.30, 0.010],
        mix(stone, sky, 0.5),
    );
    let leaf = shade(trim, 0.55);
    for (a, b) in [(-0.58, -0.46), (0.46, 0.58)] {
        s.slab(Skin::Satin, [a, 0.02, 0.012], [b, 2.27, 0.055], leaf);
    }
    for (a, b) in [(0.02, 0.34), (2.12, 2.27)] {
        s.slab(Skin::Satin, [-0.46, a, 0.012], [0.46, b, 0.055], leaf);
    }
    s.slab(
        Skin::Glass,
        [-0.46, 0.34, 0.025],
        [0.46, 2.12, 0.035],
        f::GLASS,
    );
    s.bar(
        Skin::Metal,
        [0.40, 0.95, 0.10],
        [0.40, 1.35, 0.10],
        0.014,
        f::BRASS,
    );
    if sign {
        s.picture(Skin::Print, [-0.08, 1.62, 0.040], (0.34, 0.34), print::OPEN);
    }
    // Tapis-brosse.
    s.cube(
        Skin::Matte,
        [0.0, 0.0, 0.72],
        [1.30, 0.014, 0.80],
        [0.16, 0.14, 0.13],
    );
}

/// Vitrine vue de l'intérieur : la rue derrière, les montants, la tablette.
fn window(s: &mut Set, w: f32, y0: f32, y1: f32, trim: Rgb, day: f32) {
    let [sky, stone, _] = outside(day);
    let hw = w / 2.0;
    let mid = y0 + (y1 - y0) * 0.62;
    s.slab(Skin::Glow, [-hw, y0, 0.0], [hw, mid, 0.008], stone);
    s.slab(Skin::Glow, [-hw, mid, 0.0], [hw, y1, 0.008], sky);
    // Fenêtres de l'immeuble d'en face.
    let n = (w / 0.62) as usize;
    for k in 0..n {
        let x = -hw + w * (k as f32 + 0.5) / n as f32;
        let lit = s.roll() < 0.4;
        let c = if day > 0.4 || !lit {
            shade(stone, 0.55)
        } else {
            [0.9, 0.68, 0.36]
        };
        for y in [y0 + 0.24, y0 + 0.82] {
            s.slab(
                Skin::Glow,
                [x - 0.12, y, 0.008],
                [x + 0.12, y + 0.36, 0.010],
                c,
            );
        }
    }
    s.slab(Skin::Glass, [-hw, y0, 0.030], [hw, y1, 0.036], f::GLASS);
    for k in 0..=3 {
        let x = -hw + w * k as f32 / 3.0;
        s.slab(
            Skin::Satin,
            [x - 0.035, y0, 0.0],
            [x + 0.035, y1, 0.07],
            trim,
        );
    }
    for y in [y0, y1 - 0.42, y1] {
        s.slab(
            Skin::Satin,
            [-hw - 0.035, y - 0.035, 0.0],
            [hw + 0.035, y + 0.035, 0.07],
            trim,
        );
    }
    s.slab(
        Skin::Satin,
        [-hw - 0.08, y0 - 0.07, 0.0],
        [hw + 0.08, y0 - 0.02, 0.30],
        trim,
    );
}

// --- Les plans ------------------------------------------------------------------------------

/// Contre le mur nord, ouest ou est : pose un meuble à `t` mètres le long du mur.
fn north(s: &mut Set, z: Size, x: f32, build: impl FnOnce(&mut Set)) {
    s.at([x, 0.0, -z.depth / 2.0 + 0.03], 0.0, build);
}
fn west(s: &mut Set, z: Size, t: f32, build: impl FnOnce(&mut Set)) {
    s.at([-z.width / 2.0 + 0.03, 0.0, t], FRAC_PI_2, build);
}
fn east(s: &mut Set, z: Size, t: f32, build: impl FnOnce(&mut Set)) {
    s.at([z.width / 2.0 - 0.03, 0.0, t], -FRAC_PI_2, build);
}
/// Contre le mur sud (vitrine), à `x` mètres de la porte.
fn south(s: &mut Set, z: Size, x: f32, build: impl FnOnce(&mut Set)) {
    s.at([x, 0.0, z.depth / 2.0 - 0.10], PI, build);
}

/// Comptoir de vente et sa caisse, au même endroit dans toutes les boutiques.
fn desk(s: &mut Set, w: f32, body: Rgb, top: Rgb) {
    s.at([0.0, 0.0, DESK_Z], 0.0, |s| {
        f::counter(s, w, DESK_D, body, top)
    });
    s.at([w * 0.28, f::COUNTER_TOP, DESK_Z + 0.26], 0.0, f::till);
}

fn on_desk(s: &mut Set, x: f32, build: impl FnOnce(&mut Set)) {
    s.at([x, f::COUNTER_TOP, DESK_Z + 0.26], 0.0, build);
}

/// Dalles lumineuses en quinconce et lumières associées.
fn panels(s: &mut Set, z: Size, nx: usize, nz: usize) -> Vec<[f32; 3]> {
    for i in 0..nx {
        for k in 0..nz {
            let x = z.width * ((i as f32 + 0.5) / nx as f32 - 0.5);
            let zz = z.depth * ((k as f32 + 0.5) / nz as f32 - 0.5);
            s.at([x, 0.0, zz], 0.0, |s| {
                f::light_panel(s, z.height, 1.25, 0.42)
            });
        }
    }
    spots(z)
}

/// Suspensions aux places données.
fn pendants(s: &mut Set, z: Size, at: &[[f32; 2]], drop: f32, shade_color: Rgb) -> Vec<[f32; 3]> {
    for p in at {
        s.at([p[0], 0.0, p[1]], 0.0, |s| {
            f::pendant(s, z.height, drop, shade_color)
        });
    }
    spots(z)
}

/// Deux lumières réelles, quel que soit le nombre de lampes dessinées.
fn spots(z: Size) -> Vec<[f32; 3]> {
    let y = z.height - 0.7;
    vec![
        [-z.width * 0.24, y, z.depth * 0.06],
        [z.width * 0.24, y, z.depth * 0.06],
    ]
}

const WARM_LIGHT: Rgb = [1.0, 0.90, 0.74];
const DAY_LIGHT: Rgb = [1.0, 0.97, 0.92];

/// La pièce complète. `accent` : couleur de l'enseigne ; `day` : lumière du jour de 0 à 1.
pub fn room(kind: Kind, trade: Trade, accent: Rgb, day: f32) -> Room {
    let size = size_of(kind, trade);
    let mut room = match kind {
        Kind::Shop => shop(size, trade, accent, day),
        Kind::Bank => bank(size, accent, day),
        Kind::Home => home(size, day),
        Kind::Garage => workshop(size, None, day),
        Kind::Range => range(size, day),
    };
    if matches!(kind, Kind::Shop | Kind::Bank)
        && let Some((at, yaw)) = service_spot(&room)
    {
        room.set.at([at[0], 0.0, at[1]], yaw, service_door);
        room.back = Some([
            at[0] + yaw.sin() * SERVICE_STAND,
            at[1] + yaw.cos() * SERVICE_STAND,
        ]);
    }
    room
}

// --- La sortie de service -------------------------------------------------------------------

/// Demi-largeur et hauteur du bloc-porte (m), et distance au mur où l'on se tient pour l'ouvrir.
const SERVICE_HALF: f32 = 0.56;
const SERVICE_TOP: f32 = 2.45;
const SERVICE_STAND: f32 = 0.75;
/// Elle est au moins à cette distance (m) de l'entrée.
const SERVICE_AWAY: f32 = 5.0;
/// Pas (m) de la recherche d'une place et du parcours à pied, et rayon du joueur (m).
const WALK_STEP: f32 = 0.2;
const WALK_RADIUS: f32 = 0.40;

/// Le premier pan de mur libre, du fond vers l'entrée, qu'on peut atteindre à pied : pied de
/// porte et lacet (l'avant de la porte regarde la pièce). Rien devant, ni meuble ni cadre.
fn service_spot(room: &Room) -> Option<([f32; 2], f32)> {
    let (w, d) = (room.size.width / 2.0, room.size.depth / 2.0);
    let walk = walkable(room);
    let door = room.size.door();
    let along = |half: f32| {
        let n = ((half - 0.8) / WALK_STEP) as i32;
        // Des coins vers le milieu : la porte se fait discrète.
        (0..=n).flat_map(move |k| {
            let t = half - 0.8 - k as f32 * WALK_STEP;
            [-t, t]
        })
    };
    let north = along(w).map(|x| ([x, -d], 0.0));
    let sides = along(d)
        .filter(|t| *t < 1.0)
        .flat_map(|t| [([-w, t], FRAC_PI_2), ([w, t], -FRAC_PI_2)]);
    let mut sides: Vec<_> = sides.collect();
    sides.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]));
    north.chain(sides).find(|(at, yaw)| {
        let stand = [
            at[0] + yaw.sin() * SERVICE_STAND,
            at[1] + yaw.cos() * SERVICE_STAND,
        ];
        (stand[0] - door[0]).hypot(stand[1] - door[1]) > SERVICE_AWAY
            && wall_is_bare(room, *at, *yaw)
            && walk.contains(&cell(stand))
    })
}

/// Rien d'accroché ni de posé contre le mur à l'emplacement de la porte ?
fn wall_is_bare(room: &Room, at: [f32; 2], yaw: f32) -> bool {
    let (s, c) = yaw.sin_cos();
    // Repère de la porte : x le long du mur, z vers la pièce.
    let local = |p: [f32; 2]| {
        let (dx, dz) = (p[0] - at[0], p[1] - at[1]);
        (dx * c - dz * s, dx * s + dz * c)
    };
    let inside = |x: f32, z: f32| x.abs() < SERVICE_HALF + 0.05 && (0.13..0.95).contains(&z);
    let furniture = room.set.solids.iter().any(|i| {
        let (a, b) = (local([i.min[0], i.min[2]]), local([i.max[0], i.max[2]]));
        let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
        let (z0, z1) = (a.1.min(b.1), a.1.max(b.1));
        i.min[1] < SERVICE_TOP
            && x1 > -SERVICE_HALF - 0.05
            && x0 < SERVICE_HALF + 0.05
            && z1 > 0.05
            && z0 < 0.95
    });
    let decor = room.set.parts.iter().flat_map(|p| &p.positions).any(|p| {
        let (x, z) = local([p[0], p[2]]);
        (0.05..SERVICE_TOP).contains(&p[1])
            && (inside(x, z) || (x.abs() < SERVICE_HALF + 0.05 && (0.04..0.13).contains(&z)))
    });
    !furniture && !decor
}

/// Case de la grille de marche où tombe `p`.
fn cell(p: [f32; 2]) -> (i32, i32) {
    (
        (p[0] / WALK_STEP).round() as i32,
        (p[1] / WALK_STEP).round() as i32,
    )
}

/// Toutes les cases qu'on peut atteindre à pied depuis l'arrivée.
fn walkable(room: &Room) -> HashSet<(i32, i32)> {
    let start = cell(room.size.spawn());
    let mut seen = HashSet::from([start]);
    let mut queue = VecDeque::from([start]);
    while let Some((i, k)) = queue.pop_front() {
        for (di, dk) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let n = (i + di, k + dk);
            let q = [n.0 as f32 * WALK_STEP, n.1 as f32 * WALK_STEP];
            if !blocked(room, q, WALK_RADIUS) && seen.insert(n) {
                queue.push_back(n);
            }
        }
    }
    seen
}

/// Porte métallique grise, barre anti-panique et bloc lumineux vert.
fn service_door(s: &mut Set) {
    let (w, top) = (SERVICE_HALF, SERVICE_TOP - 0.35);
    let frame: Rgb = [0.30, 0.32, 0.34];
    s.slab(Skin::Satin, [-w, 0.0, 0.0], [-w + 0.08, top, 0.07], frame);
    s.slab(Skin::Satin, [w - 0.08, 0.0, 0.0], [w, top, 0.07], frame);
    s.slab(Skin::Satin, [-w, top - 0.08, 0.0], [w, top, 0.07], frame);
    let leaf: Rgb = [0.50, 0.53, 0.55];
    s.slab(
        Skin::Satin,
        [-w + 0.08, 0.02, 0.0],
        [w - 0.08, top - 0.08, 0.045],
        leaf,
    );
    s.slab(
        Skin::Metal,
        [-w + 0.08, 0.02, 0.045],
        [w - 0.08, 0.30, 0.050],
        shade(leaf, 1.2),
    );
    s.bar(
        Skin::Metal,
        [-0.36, 1.02, 0.10],
        [0.36, 1.02, 0.10],
        0.022,
        [0.75, 0.16, 0.13],
    );
    s.slab(
        Skin::Glow,
        [-0.24, top + 0.08, 0.0],
        [0.24, top + 0.26, 0.05],
        [0.15, 1.10, 0.45],
    );
    s.slab(
        Skin::Glow,
        [-0.12, top + 0.15, 0.05],
        [0.12, top + 0.19, 0.055],
        [1.4, 1.5, 1.4],
    );
}

fn shop(size: Size, trade: Trade, accent: Rgb, day: f32) -> Room {
    use Goods::*;
    let mut set = Set::new(0x51ed ^ ((trade as u32 + 1) * 7919));
    let s = &mut set;
    let soft = mix(accent, f::WHITE, 0.55);
    let cream: Rgb = [0.93, 0.89, 0.80];
    let white = f::WHITE;
    let mut plan = Shell {
        wall: cream,
        low: Some(accent),
        trim: white,
        ceiling: [0.95, 0.94, 0.91],
        floor: Floor::Tiles,
        windows: true,
        sign: true,
    };
    let z = size;
    let mut glow = DAY_LIGHT;
    let mut people = vec![person(-2.6, 0.4, 0.5), person(3.0, 1.2, 2.2)];
    let mut cars = Vec::new();
    let mut racks = Vec::new();
    let lights;
    match trade {
        Trade::Bakery => {
            plan.floor = Floor::Checker;
            plan.low = Some(mix(accent, white, 0.15));
            glow = WARM_LIGHT;
            desk(s, 2.6, f::OAK, white);
            for x in [-2.75_f32, 2.75] {
                s.at([x, 0.0, DESK_Z], 0.0, |s| {
                    f::display_case(s, 2.6, f::OAK, &[Bread])
                });
            }
            for x in [-4.4_f32, -1.5, 1.5, 4.4] {
                north(s, z, x, |s| {
                    f::shelf(s, [2.6, 2.1, 0.42], 5, f::OAK, &[Bread, Bread, Jars])
                });
            }
            north(s, z, 0.0, |s| {
                f::framed(s, 1.5, 0.9, 2.45, print::MENU, f::WALNUT)
            });
            for t in [-0.6_f32, 1.6, 3.8] {
                s.at([-5.4, 0.0, t], 0.4 * t, |s| {
                    f::bistro_table(s, 2, white, f::PINE)
                });
            }
            west(s, z, 0.6, |s| {
                f::framed(s, 1.0, 1.0, 1.45, print::LANDSCAPE, f::WALNUT)
            });
            east(s, z, 0.2, |s| f::fridges(s, 2));
            east(s, z, 2.8, |s| {
                f::shelf(s, [2.2, 2.0, 0.40], 4, f::OAK, &[Jars, Boxes])
            });
            lights = pendants(
                s,
                z,
                &[
                    [-2.8, -2.6],
                    [0.0, -2.6],
                    [2.8, -2.6],
                    [-5.4, 0.5],
                    [-5.4, 3.0],
                ],
                1.15,
                accent,
            );
            people = vec![person(-1.6, -1.2, 0.2), person(4.6, 1.2, -1.2)];
        }
        Trade::Cafe | Trade::Bar => {
            let bar = trade == Trade::Bar;
            plan.floor = if bar { Floor::Parquet } else { Floor::Checker };
            plan.wall = if bar {
                [0.26, 0.17, 0.24]
            } else {
                [0.88, 0.80, 0.66]
            };
            plan.low = Some(if bar {
                shade(f::WALNUT, 0.9)
            } else {
                f::WALNUT
            });
            plan.trim = f::WALNUT;
            plan.ceiling = if bar { [0.20, 0.17, 0.20] } else { cream };
            glow = WARM_LIGHT;
            desk(
                s,
                if bar { 6.4 } else { 4.0 },
                f::WALNUT,
                if bar { f::BLACK } else { [0.80, 0.78, 0.74] },
            );
            if bar {
                on_desk(s, -1.0, f::beer_taps);
                on_desk(s, -2.3, f::coffee_machine);
            } else {
                // Le café : percolateur, gâteau sous cloche et vitrine de viennoiseries au bout
                // du zinc, pas de pompe à bière.
                on_desk(s, -0.9, f::coffee_machine);
                on_desk(s, -1.72, |s| f::cake_stand(s, [0.42, 0.24, 0.14]));
                s.at([3.0, 0.0, DESK_Z], 0.0, |s| {
                    f::display_case(s, 1.8, f::WALNUT, &[Bread])
                });
            }
            let stools: &[f32] = if bar {
                &[-2.8, -1.9, 1.9, 2.8]
            } else {
                &[-1.9, 1.5]
            };
            for &x in stools {
                s.at([x, 0.0, -2.25], 0.0, |s| f::stool(s, accent));
            }
            north(s, z, 0.0, |s| f::back_bar(s, 6.4));
            for (x, t) in [(-5.3, -1.6), (5.3, -1.6)] {
                s.at([x, 0.0, t], x, |s| f::bistro_table(s, 3, f::OAK, accent));
            }
            for (x, t) in [(-3.0, 1.2), (3.0, 1.2), (-3.4, 3.6), (3.4, 3.6)] {
                s.at([x, 0.0, t], x + t, |s| {
                    f::bistro_table(s, 3, f::OAK, accent)
                });
            }
            west(s, z, 2.2, |s| f::sofa(s, 3.4, accent));
            east(s, z, 2.2, |s| f::sofa(s, 3.4, accent));
            west(s, z, 2.2, |s| {
                f::framed(s, 1.2, 1.2, 1.4, print::FILM, f::BRASS)
            });
            east(s, z, 2.2, |s| {
                f::framed(s, 1.2, 1.2, 1.4, print::ABSTRACT, f::BRASS)
            });
            if bar {
                west(s, z, -1.6, |s| {
                    f::framed(s, 0.9, 0.9, 1.5, print::MENU, f::WALNUT)
                });
                east(s, z, -1.6, |s| f::wall_screen(s, 1.5, 1.75, print::NEWS));
            } else {
                west(s, z, -1.6, |s| f::chalkboard(s, 1.1, 0.85, 1.3));
                east(s, z, -1.6, |s| f::newspaper_poles(s, 3));
            }
            if bar {
                let tube = [1.8, 0.35, 1.2];
                north(s, z, 0.0, |s| {
                    s.slab(Skin::Glow, [-3.2, 2.62, 0.02], [3.2, 2.66, 0.06], tube)
                });
                s.slab(
                    Skin::Glow,
                    [-3.15, 0.10, DESK_Z + DESK_D + 0.02],
                    [3.15, 0.13, DESK_Z + DESK_D + 0.04],
                    tube,
                );
            }
            lights = pendants(
                s,
                z,
                &[
                    [-2.4, -2.9],
                    [0.0, -2.9],
                    [2.4, -2.9],
                    [-3.2, 2.4],
                    [3.2, 2.4],
                ],
                1.3,
                if bar { f::BLACK } else { accent },
            );
            people = if bar {
                vec![
                    person(-1.2, -2.1, 0.0),
                    person(1.5, 2.6, 1.0),
                    person(-4.6, 0.2, 2.6),
                ]
            } else {
                // Des habitués attablés, un client accoudé au zinc qui parle au patron, et le
                // serveur debout entre les tables.
                let mut all = vec![busy(-1.1, -2.2, 0.2, Doing::Talk), person(0.4, 2.7, 2.4)];
                // Les tables du fond sont tournées de x, celles de la salle de x + z ; on ne
                // garnit que les chaises d'où l'on peut se lever sans heurter un meuble.
                let wall = seats([-5.3, -1.6], -5.3, 3);
                let left = seats([-3.0, 1.2], -1.8, 3);
                let window = seats([-3.4, 3.6], 0.2, 3);
                all.extend([wall[0], left[0], window[1], window[2]]);
                all
            };
        }
        Trade::Restaurant => {
            plan.floor = Floor::Chevron;
            plan.wall = [0.90, 0.84, 0.72];
            plan.trim = mix(f::WALNUT, white, 0.1);
            glow = WARM_LIGHT;
            desk(s, 4.4, f::WALNUT, white);
            on_desk(s, -1.4, f::coffee_machine);
            north(s, z, 0.0, |s| f::back_bar(s, 4.4));
            for (x, t) in [
                (-5.6, -2.6),
                (5.6, -2.6),
                (-5.8, 0.2),
                (5.8, 0.2),
                (-3.0, 0.8),
                (3.0, 0.8),
                (-5.8, 3.2),
                (5.8, 3.2),
                (-3.0, 3.9),
                (3.0, 3.9),
            ] {
                s.at([x, 0.0, t], x * 0.7 + t, |s| {
                    f::dinner_table(s, 3, white, [0.52, 0.16, 0.14])
                });
            }
            for t in [-1.2_f32, 1.8] {
                west(s, z, t, |s| {
                    f::framed(s, 1.2, 1.0, 1.45, print::LANDSCAPE, f::BRASS)
                });
                east(s, z, t, |s| {
                    f::framed(s, 1.0, 1.0, 1.45, print::ABSTRACT, f::BRASS)
                });
            }
            north(s, z, -5.6, |s| f::chalkboard(s, 1.5, 1.05, 1.3));
            north(s, z, 5.6, |s| f::mirror(s, 1.6, 1.4, 1.3, f::BRASS));
            for x in [-7.4_f32, 7.4] {
                s.at([x, 0.0, 5.3], 0.0, |s| f::plant(s, 1.6));
            }
            lights = pendants(
                s,
                z,
                &[
                    [-5.8, -1.0],
                    [5.8, -1.0],
                    [-3.0, 2.4],
                    [3.0, 2.4],
                    [-1.2, -2.9],
                    [1.2, -2.9],
                ],
                1.35,
                [0.80, 0.62, 0.32],
            );
            // Des convives attablés (les tables sont tournées de x × 0,7 + z) et le serveur
            // qui prend une commande.
            let table = |x: f32, t: f32| seats([x, t], x * 0.7 + t, 3);
            let mut all = vec![busy(-1.55, 1.55, 1.08, Doing::Talk)];
            let (a, b, c, d) = (
                table(-3.0, 0.8),
                table(3.0, 0.8),
                table(-5.8, 0.2),
                table(5.6, -2.6),
            );
            all.extend([a[1], a[2], b[0], b[2], c[0], c[1], d[2]]);
            people = all;
        }
        Trade::Butcher => {
            plan.floor = Floor::Checker;
            plan.wall = white;
            desk(s, 2.4, white, [0.82, 0.80, 0.78]);
            for x in [-2.95_f32, 2.95] {
                s.at([x, 0.0, DESK_Z], 0.0, |s| {
                    f::display_case(s, 3.2, accent, &[Meat])
                });
            }
            north(s, z, 0.0, |s| f::hooks(s, 9.0));
            for x in [-4.6_f32, 4.6] {
                north(s, z, x, |s| {
                    f::shelf(s, [3.0, 1.0, 0.42], 2, white, &[Boxes, Jars])
                });
            }
            east(s, z, 0.4, |s| f::fridges(s, 4));
            west(s, z, -0.6, |s| {
                f::shelf(s, [2.6, 2.0, 0.40], 4, f::OAK, &[Jars, Bottles, Cans])
            });
            west(s, z, 2.8, |s| {
                f::framed(s, 1.3, 1.3, 1.35, print::PRICES, accent)
            });
            s.at([-5.9, 0.0, 4.6], 0.0, |s| f::plant(s, 1.3));
            lights = panels(s, z, 3, 2);
            people = vec![person(-2.2, -1.5, 0.1), person(2.0, 0.6, 0.4)];
        }
        Trade::Pharmacy => {
            plan.wall = [0.95, 0.97, 0.96];
            plan.low = Some(soft);
            desk(s, 5.2, white, accent);
            on_desk(s, -1.5, |s| f::stock_shelf(s, Medicine, 1.1, 0.24, 0.2));
            for x in [-5.0_f32, -2.5, 0.0, 2.5, 5.0] {
                north(s, z, x, |s| {
                    f::shelf(
                        s,
                        [2.4, 2.4, 0.38],
                        6,
                        white,
                        &[Medicine, Medicine, Bottles],
                    )
                });
            }
            // Croix lumineuse au-dessus de la caisse.
            north(s, z, 0.0, |s| {
                let green = [0.25, 1.7, 0.65];
                s.slab(Skin::Glow, [-0.42, 2.92, 0.02], [0.42, 3.18, 0.10], green);
                s.slab(Skin::Glow, [-0.13, 2.62, 0.02], [0.13, 3.48, 0.105], green);
            });
            for t in [-1.0_f32, 1.6] {
                west(s, z, t, |s| {
                    f::shelf(s, [2.4, 2.1, 0.36], 5, white, &[Medicine, Jars])
                });
                east(s, z, t, |s| {
                    f::shelf(s, [2.4, 2.1, 0.36], 5, white, &[Medicine, Bottles])
                });
            }
            for x in [-3.2_f32, 3.2] {
                s.at([x, 0.0, 1.4], 0.0, |s| {
                    f::gondola(s, 2.4, 1.35, white, &[Medicine, Bottles])
                });
            }
            west(s, z, 4.0, |s| {
                f::framed(s, 1.1, 1.1, 1.35, print::HEALTH, accent)
            });
            east(s, z, 4.0, |s| {
                f::framed(s, 1.1, 1.1, 1.35, print::HEALTH, accent)
            });
            lights = panels(s, z, 3, 2);
            people = vec![person(-1.6, -1.6, 0.1), person(4.7, 2.6, 0.0)];
        }
        Trade::Hair | Trade::Beauty => {
            let hair = trade == Trade::Hair;
            plan.floor = if hair { Floor::Checker } else { Floor::Marble };
            plan.wall = if hair {
                [0.90, 0.88, 0.86]
            } else {
                [0.96, 0.89, 0.90]
            };
            plan.low = hair.then_some([0.18, 0.18, 0.20]);
            desk(s, 3.2, if hair { f::BLACK } else { white }, accent);
            for x in [-4.7_f32, -1.6, 1.6, 4.7] {
                north(s, z, x, |s| {
                    f::shelf(s, [2.4, 2.1, 0.34], 5, white, &[Bottles, Jars, Medicine])
                });
            }
            let chair = if hair { f::BLACK } else { [0.86, 0.62, 0.68] };
            if hair {
                for t in [-1.2_f32, 1.0, 3.2] {
                    west(s, z, t, |s| f::salon_station(s, chair));
                    east(s, z, t, |s| f::salon_station(s, chair));
                }
            } else {
                // Institut de beauté : tables de manucure, mur de vernis, îlot de parfums et un
                // lit de soin près de la vitrine.
                for t in MANICURE {
                    west(s, z, t, |s| {
                        s.at([0.0, 0.0, MANICURE_OUT], 0.0, |s| {
                            f::manicure_table(s, white, chair)
                        })
                    });
                }
                west(s, z, 3.6, |s| {
                    f::shelf(s, [1.6, 2.1, 0.34], 5, white, &[Bottles, Jars])
                });
                east(s, z, -1.3, |s| f::polish_wall(s, 2.4, soft));
                east(s, z, 1.6, |s| {
                    f::shelf(s, [2.4, 2.1, 0.34], 5, white, &[Bottles, Jars])
                });
                s.at([3.0, 0.0, 0.4], 0.0, |s| f::perfume_island(s, white));
                s.at([5.3, 0.0, 3.4], 0.0, |s| f::treatment_bed(s, chair));
            }
            south(s, z, 3.6, |s| {
                s.at([0.0, 0.0, 0.35], 0.0, |s| f::sofa(s, 2.0, soft))
            });
            north(s, z, 0.0, |s| {
                f::framed(s, 0.95, 0.95, 2.35, print::PORTRAIT, f::BRASS)
            });
            s.at([-6.3, 0.0, 4.8], 0.0, |s| f::plant(s, 1.5));
            lights = pendants(
                s,
                z,
                &[
                    [-1.0, -2.9],
                    [1.0, -2.9],
                    [-4.6, 0.0],
                    [-4.6, 2.4],
                    [4.6, 0.0],
                    [4.6, 2.4],
                ],
                0.95,
                if hair { f::BLACK } else { [0.92, 0.72, 0.70] },
            );
            people = if hair {
                vec![person(-4.2, 2.1, 1.2), person(1.2, 0.6, 0.4)]
            } else {
                // Deux clientes à la manucure (une praticienne en face de la première), une
                // autre qui hume les parfums.
                let wall = -z.width / 2.0 + 0.03;
                let client = wall + MANICURE_OUT + f::MANICURE_CLIENT - SIT_INTO;
                let staff = wall + MANICURE_OUT - f::MANICURE_STAFF + SIT_INTO;
                vec![
                    busy(client, MANICURE[0], FRAC_PI_2, Doing::Sit),
                    busy(staff, MANICURE[0], -FRAC_PI_2, Doing::Sit),
                    busy(client, MANICURE[1], FRAC_PI_2, Doing::Sit),
                    person(2.0, 1.5, -2.4),
                ]
            };
        }
        Trade::Fashion => {
            plan.floor = Floor::Chevron;
            plan.wall = [0.92, 0.90, 0.86];
            plan.low = None;
            desk(s, 3.0, white, f::OAK);
            for x in [-4.8_f32, 4.8] {
                north(s, z, x, |s| {
                    f::shelf(s, [3.2, 2.2, 0.42], 5, f::OAK, &[Folded, Folded, Bags])
                });
            }
            north(s, z, 0.0, |s| {
                s.slab(Skin::Matte, [-2.0, 0.0, 0.0], [2.0, 3.0, 0.03], accent);
                f::framed(s, 1.3, 1.3, 1.35, print::SALE, white);
            });
            for (x, t) in [(-5.9, -1.0), (-5.9, 1.4), (5.9, -1.0)] {
                s.at([x, 0.0, t], FRAC_PI_2, |s| f::clothes_rail(s, 2.0));
            }
            for x in [-3.1_f32, 3.1] {
                s.at([x, 0.0, -0.2], 0.0, |s| f::clothes_rail(s, 2.0));
                s.at([x, 0.0, 1.9], 0.0, |s| {
                    f::low_table(s, 1.7, 0.9);
                    s.at([0.0, 0.41, -0.32], 0.0, |s| {
                        f::stock_shelf(s, Folded, 1.5, 0.36, 0.30)
                    });
                });
            }
            for x in [-5.4_f32, -4.2, -2.6, 2.6, 4.2, 5.4] {
                s.at(
                    [x, 0.0, 4.75],
                    if x < 0.0 { 2.9 } else { 3.4 },
                    f::mannequin,
                );
            }
            east(s, z, 2.2, |s| f::fitting_rooms(s, 2, accent));
            west(s, z, 3.4, |s| f::mirror(s, 0.8, 1.9, 0.12, f::OAK));
            s.at([0.0, 0.0, 1.0], 0.0, |s| f::rug(s, 2.6, 3.2, soft));
            lights = panels(s, z, 3, 2);
            people = vec![person(-3.6, 0.7, 0.1), person(4.6, 0.6, 1.5)];
        }
        Trade::Shoes => {
            plan.floor = Floor::Parquet;
            plan.low = None;
            desk(s, 3.0, f::WALNUT, white);
            for x in [-5.0_f32, -2.1, 2.1, 5.0] {
                north(s, z, x, |s| {
                    f::shelf(s, [2.7, 2.2, 0.36], 6, white, &[Shoes])
                });
            }
            for t in [-1.0_f32, 1.9] {
                west(s, z, t, |s| {
                    f::shelf(s, [2.7, 2.2, 0.36], 6, white, &[Shoes])
                });
                east(s, z, t, |s| {
                    f::shelf(s, [2.7, 2.2, 0.36], 6, white, &[Shoes, Bags])
                });
            }
            for x in [-3.0_f32, 3.0] {
                s.at([x, 0.0, 0.0], 0.0, |s| f::bench(s, 1.8, accent));
                s.at([x, 0.0, 2.2], 0.0, |s| {
                    f::low_table(s, 1.7, 0.8);
                    s.at([0.0, 0.41, -0.2], 0.0, |s| {
                        f::stock_shelf(s, Shoes, 1.5, 0.36, 0.3)
                    });
                });
            }
            north(s, z, 0.0, |s| f::mirror(s, 1.0, 2.0, 0.14, f::WALNUT));
            s.at([0.0, 0.0, 1.2], 0.0, |s| f::rug(s, 2.6, 3.4, soft));
            lights = panels(s, z, 3, 2);
            people = vec![person(-3.0, 0.9, PI), person(5.0, 0.6, -FRAC_PI_2)];
        }
        Trade::Grocery | Trade::General => {
            let big = trade == Trade::Grocery;
            let edge = z.width / 2.0;
            desk(s, 3.4, accent, f::OAK);
            on_desk(s, -1.0, |s| f::stock_shelf(s, Boxes, 0.9, 0.22, 0.2));
            let mut x = -edge + 1.5;
            while x < edge - 1.0 {
                north(s, z, x, |s| {
                    f::shelf(s, [2.6, 2.3, 0.42], 5, white, &[Bottles, Boxes, Jars])
                });
                x += 2.62;
            }
            let rows: &[f32] = if big {
                &[-5.0, -2.6, 2.6, 5.0]
            } else {
                &[-3.4, 3.4]
            };
            for &x in rows {
                s.at([x, 0.0, 1.2], FRAC_PI_2, |s| {
                    f::gondola(s, 3.4, 1.55, white, &[Cans, Boxes, Jars, Bottles])
                });
            }
            west(s, z, -0.4, |s| f::fruit_stand(s, if big { 6 } else { 4 }));
            west(s, z, 3.4, |s| {
                f::framed(s, 1.3, 1.3, 1.35, print::PRICES, accent)
            });
            east(s, z, 0.4, |s| f::fridges(s, if big { 6 } else { 4 }));
            lights = panels(s, z, if big { 4 } else { 3 }, 2);
            people = vec![
                person(-rows[1].abs() + 1.1, 2.2, 1.4),
                person(1.4, 3.2, 0.4),
                person(edge - 1.5, 1.2, -1.4),
            ];
        }
        Trade::Optician => {
            plan.wall = white;
            plan.low = Some(soft);
            desk(s, 3.0, white, accent);
            for x in [-5.0_f32, -2.4, 2.4, 5.0] {
                north(s, z, x, |s| {
                    f::shelf(s, [2.4, 2.2, 0.26], 8, white, &[Glasses])
                });
            }
            north(s, z, 0.0, |s| {
                f::framed(s, 1.4, 1.4, 1.35, print::PORTRAIT, accent)
            });
            for t in [-1.0_f32, 1.6] {
                west(s, z, t, |s| {
                    f::shelf(s, [2.4, 2.2, 0.26], 8, white, &[Glasses])
                });
                east(s, z, t, |s| {
                    f::shelf(s, [2.4, 2.2, 0.26], 8, white, &[Glasses])
                });
            }
            for x in [-3.0_f32, 3.0] {
                s.at([x, 0.0, 1.4], 0.0, |s| {
                    f::jewel_case(s, 1.8);
                    s.at([0.0, 0.0, 0.85], PI, |s| f::chair(s, f::OAK, accent));
                });
            }
            west(s, z, 3.9, |s| f::mirror(s, 0.7, 1.2, 0.9, accent));
            s.at([6.2, 0.0, 4.7], 0.0, |s| f::plant(s, 1.4));
            lights = panels(s, z, 3, 2);
            people = vec![person(-4.6, 0.4, 1.5), person(1.4, 0.4, 0.2)];
        }
        Trade::Jewelry => {
            plan.floor = Floor::Carpet;
            plan.wall = [0.90, 0.86, 0.78];
            plan.low = Some([0.14, 0.12, 0.13]);
            plan.trim = f::BRASS;
            glow = WARM_LIGHT;
            desk(s, 3.0, [0.16, 0.13, 0.12], [0.84, 0.80, 0.74]);
            for x in [-3.2_f32, 3.2] {
                s.at([x, 0.0, DESK_Z + 0.31], 0.0, |s| f::jewel_case(s, 2.4));
                s.at([x, 0.0, 0.2], 0.0, |s| f::jewel_case(s, 2.2));
                s.at([x, 0.0, 2.6], 0.0, |s| f::jewel_case(s, 2.2));
                north(s, z, x * 1.4, |s| f::mirror(s, 1.3, 1.5, 1.2, f::BRASS));
            }
            north(s, z, 0.0, |s| {
                f::framed(s, 1.3, 1.3, 1.45, print::PORTRAIT, f::BRASS)
            });
            for t in [-1.4_f32, 1.2] {
                west(s, z, t, |s| {
                    f::shelf(s, [2.2, 2.1, 0.30], 6, f::WALNUT, &[Glasses, Bags])
                });
                east(s, z, t, |s| {
                    f::shelf(s, [2.2, 2.1, 0.30], 6, f::WALNUT, &[Bags, Glasses])
                });
            }
            for x in [-6.2_f32, 6.2] {
                s.at([x, 0.0, 4.7], 0.0, |s| f::plant(s, 1.6));
            }
            lights = pendants(
                s,
                z,
                &[
                    [-3.2, -2.9],
                    [3.2, -2.9],
                    [-3.2, 0.2],
                    [3.2, 0.2],
                    [-3.2, 2.6],
                    [3.2, 2.6],
                ],
                1.35,
                f::BRASS,
            );
            people = vec![person(-3.0, 1.4, PI), person(3.4, -1.0, PI)];
        }
        Trade::Florist => {
            plan.floor = Floor::Concrete;
            plan.wall = [0.86, 0.90, 0.82];
            plan.low = Some(f::PINE);
            desk(s, 3.2, f::PINE, f::OAK);
            for x in [-4.6_f32, 4.6] {
                north(s, z, x, |s| f::flower_stand(s, 8));
            }
            north(s, z, 0.0, |s| {
                f::shelf(s, [3.4, 2.2, 0.40], 4, f::PINE, &[Jars, Paint])
            });
            for t in [-0.8_f32, 2.4] {
                west(s, z, t, |s| f::flower_stand(s, 7));
                east(s, z, t, |s| f::flower_stand(s, 7));
            }
            for x in [-2.9_f32, 2.9] {
                s.at([x, 0.0, 0.8], 0.0, |s| f::flower_stand(s, 5));
                s.at([x, 0.0, 0.8], PI, |s| f::flower_stand(s, 5));
            }
            for (k, x) in [-5.8_f32, -4.6, -3.2, 3.2, 4.6, 5.8]
                .into_iter()
                .enumerate()
            {
                s.at([x, 0.0, 4.7], 0.0, |s| {
                    f::plant(s, 1.1 + 0.25 * (k % 3) as f32)
                });
            }
            lights = pendants(
                s,
                z,
                &[[-1.0, -2.9], [1.0, -2.9], [-3.0, 0.8], [3.0, 0.8]],
                1.1,
                [0.26, 0.42, 0.34],
            );
            people = vec![person(-4.6, 0.8, 1.4), person(1.5, 1.6, -1.4)];
        }
        Trade::Press => {
            // Maison de la presse : murs de magazines en gradins, présentoir de quotidiens,
            // tourniquet de cartes postales ; derrière le comptoir, le tabac et les bonbons.
            let wood = mix(f::WALNUT, f::OAK, 0.5);
            desk(s, 3.4, accent, f::OAK);
            on_desk(s, -1.0, |s| f::stock_shelf(s, Boxes, 0.9, 0.22, 0.16));
            on_desk(s, 0.1, |s| f::stock_shelf(s, Jars, 0.6, 0.22, 0.16));
            for x in [-2.0_f32, 2.0] {
                north(s, z, x, |s| {
                    f::shelf(s, [2.7, 2.2, 0.32], 6, white, &[Boxes])
                });
            }
            for x in [-4.8_f32, 4.8] {
                north(s, z, x, |s| f::magazine_rack(s, 2.7, wood));
            }
            for t in [-1.0_f32, 1.8] {
                west(s, z, t, |s| f::magazine_rack(s, 2.7, wood));
            }
            east(s, z, 2.6, |s| f::magazine_rack(s, 2.6, wood));
            s.at([-2.4, 0.0, 0.7], 0.0, |s| f::newspaper_stand(s, 1.6));
            s.at([3.4, 0.0, 0.3], 0.4, f::card_spinner);
            east(s, z, -1.0, |s| f::fridges(s, 2));
            east(s, z, -1.0, |s| {
                f::framed(s, 1.1, 0.5, 2.3, print::NEWS, f::BLACK)
            });
            lights = panels(s, z, 3, 2);
            people = vec![
                person(-4.6, 0.6, 1.5),
                person(4.4, 2.4, -1.5),
                busy(-2.4, 1.75, 0.1, Doing::Phone),
            ];
        }
        Trade::Electronics => {
            plan.floor = Floor::Concrete;
            plan.wall = [0.88, 0.90, 0.93];
            plan.low = None;
            desk(s, 3.0, white, f::PINE);
            north(s, z, 0.0, |s| f::wall_screen(s, 2.6, 1.55, print::TRAVEL));
            for x in [-4.4_f32, 4.4] {
                north(s, z, x, |s| f::wall_screen(s, 2.2, 1.65, print::NEWS));
                north(s, z, x, |s| {
                    f::shelf(s, [3.2, 1.3, 0.38], 2, white, &[Boxes, Gadgets])
                });
            }
            for t in [-1.2_f32, 1.4] {
                west(s, z, t, |s| {
                    f::shelf(s, [2.4, 2.1, 0.36], 5, white, &[Gadgets, Boxes])
                });
                east(s, z, t, |s| f::wall_screen(s, 1.9, 1.35, print::DESKTOP));
                east(s, z, t, |s| {
                    f::shelf(s, [2.4, 1.1, 0.36], 2, white, &[Boxes, Gadgets])
                });
            }
            for x in [-3.0_f32, 3.0] {
                for t in [0.2_f32, 2.6] {
                    s.at([x, 0.0, t], 0.0, |s| f::tech_table(s, 2.6));
                }
            }
            lights = panels(s, z, 4, 3);
            people = vec![
                person(-3.0, 1.4, 0.1),
                person(3.2, -0.9, PI),
                person(5.2, 1.4, 1.5),
            ];
        }
        Trade::Books => {
            plan.floor = Floor::Parquet;
            plan.wall = [0.84, 0.78, 0.66];
            plan.low = Some(f::WALNUT);
            plan.trim = f::WALNUT;
            glow = WARM_LIGHT;
            desk(s, 3.0, f::WALNUT, f::OAK);
            for x in [-5.2_f32, -2.6, 0.0, 2.6, 5.2] {
                north(s, z, x, |s| {
                    f::shelf(s, [2.55, 2.9, 0.34], 8, f::WALNUT, &[Books])
                });
            }
            for t in [-1.4_f32, 1.2] {
                west(s, z, t, |s| {
                    f::shelf(s, [2.55, 2.9, 0.34], 8, f::WALNUT, &[Books])
                });
                east(s, z, t, |s| {
                    f::shelf(s, [2.55, 2.9, 0.34], 8, f::WALNUT, &[Books])
                });
            }
            for x in [-3.2_f32, 3.2] {
                s.at([x, 0.0, 0.0], FRAC_PI_2, |s| {
                    f::gondola(s, 2.4, 1.30, f::OAK, &[Books])
                });
            }
            s.at([-4.6, 0.0, 3.7], 0.6, |s| {
                f::sofa(s, 1.05, [0.42, 0.20, 0.16])
            });
            s.at([4.4, 0.0, 3.6], -0.6, |s| {
                f::sofa(s, 1.05, [0.24, 0.34, 0.28])
            });
            s.at([-5.9, 0.0, 3.4], 0.0, f::floor_lamp);
            s.at([5.9, 0.0, 3.4], 0.0, f::floor_lamp);
            s.at([0.0, 0.0, 1.2], 0.0, |s| {
                f::rug(s, 2.8, 3.4, [0.50, 0.20, 0.18])
            });
            lights = pendants(
                s,
                z,
                &[[-1.0, -2.9], [1.0, -2.9], [-3.2, 1.8], [3.2, 1.8]],
                1.2,
                [0.20, 0.32, 0.26],
            );
            people = vec![person(-4.8, 0.2, 1.5), person(1.7, 0.6, -1.4)];
        }
        Trade::Cinema => {
            plan.floor = Floor::Carpet;
            plan.wall = [0.34, 0.12, 0.16];
            plan.low = Some([0.16, 0.10, 0.12]);
            plan.trim = f::BRASS;
            plan.ceiling = [0.16, 0.12, 0.16];
            glow = WARM_LIGHT;
            desk(s, 4.6, accent, f::BLACK);
            s.at([-3.6, 0.0, DESK_Z + 0.3], 0.0, f::popcorn);
            s.at([4.0, 0.0, DESK_Z], 0.0, |s| {
                f::display_case(s, 2.2, accent, &[Boxes, Cans])
            });
            for (k, x) in [-5.2_f32, -1.8, 1.8, 5.2].into_iter().enumerate() {
                let cell = [print::MENU, print::PRICES, print::FILM, print::TRAVEL][k];
                north(s, z, x, |s| f::wall_screen(s, 2.4, 2.0, cell));
            }
            for t in [-3.0_f32, -0.6, 1.8, 4.2] {
                for left in [true, false] {
                    let cell = s.pick(&[print::FILM, print::PORTRAIT, print::CAR, print::TRAVEL]);
                    let poster = |s: &mut Set| {
                        s.slab(
                            Skin::Glow,
                            [-0.72, 1.05, 0.0],
                            [0.72, 2.75, 0.02],
                            [1.5, 1.05, 0.5],
                        );
                        f::framed(s, 1.2, 1.5, 1.15, cell, f::BLACK);
                    };
                    if left {
                        west(s, z, t, poster);
                    } else {
                        east(s, z, t, poster);
                    }
                }
            }
            for x in [-2.0_f32, 2.0] {
                s.at([x, 0.0, 0.6], FRAC_PI_2, |s| f::rope_line(s, 3));
            }
            for x in [-5.0_f32, 5.0] {
                s.at([x, 0.0, 1.4], 0.0, |s| f::bench(s, 2.0, accent));
            }
            for x in [-7.3_f32, 7.3] {
                s.at([x, 0.0, 5.2], 0.0, |s| f::plant(s, 1.7));
            }
            lights = pendants(
                s,
                z,
                &[
                    [-4.4, 1.2],
                    [4.4, 1.2],
                    [0.0, 3.0],
                    [-1.5, -2.9],
                    [1.5, -2.9],
                ],
                0.8,
                f::BRASS,
            );
            people = vec![
                person(-3.6, 0.8, 0.4),
                person(0.6, 0.6, 0.0),
                person(5.2, 2.6, 2.4),
            ];
        }
        Trade::Dealer => {
            plan.floor = Floor::Marble;
            plan.wall = [0.93, 0.93, 0.94];
            plan.low = None;
            plan.trim = [0.30, 0.31, 0.34];
            desk(s, 3.6, white, accent);
            on_desk(s, -1.1, |s| f::stock_shelf(s, Books, 0.5, 0.24, 0.3));
            north(s, z, 0.0, |s| {
                s.slab(Skin::Satin, [-4.0, 0.0, 0.0], [4.0, 4.4, 0.06], accent);
                s.slab(
                    Skin::Glow,
                    [-4.0, 4.4, 0.0],
                    [4.0, 4.46, 0.09],
                    [1.0, 1.3, 1.7],
                );
                s.at([0.0, 0.0, 0.06], 0.0, |s| {
                    f::wall_screen(s, 3.4, 1.6, print::CAR)
                });
            });
            for x in [-7.6_f32, 7.6] {
                north(s, z, x, |s| {
                    f::framed(s, 2.4, 2.4, 1.3, print::CAR, f::BLACK)
                });
            }
            for (x, t, yaw) in [(-7.6, 1.4, 0.6), (7.6, 1.4, -0.6), (-7.6, -4.6, 1.9)] {
                s.at([x, 0.0, t], 0.0, |s| f::podium(s, 2.9));
                cars.push(CarSpot {
                    at: [x, t],
                    yaw,
                    lift: 0.07,
                });
            }
            s.at([6.2, 0.0, -5.2], 0.4, |s| f::sofa(s, 2.2, accent));
            s.at([6.7, 0.0, -3.4], 0.4, |s| f::coffee_table(s, 1.2, 0.7));
            s.at([9.2, 0.0, -4.2], -1.2, |s| f::sofa(s, 1.05, accent));
            for (x, t) in [
                (-11.3, 7.7),
                (11.3, 7.7),
                (11.3, -7.8),
                (-3.4, 7.7),
                (3.4, 7.7),
            ] {
                s.at([x, 0.0, t], 0.0, |s| f::plant(s, 1.8));
            }
            lights = panels(s, z, 5, 3);
            people = vec![person(-4.0, 1.0, 1.4), person(4.0, 3.2, -1.0)];
        }
        Trade::Bodyshop => return workshop(size, Some(accent), day),
        Trade::Armory => {
            plan.floor = Floor::Concrete;
            plan.wall = [0.46, 0.47, 0.44];
            plan.low = Some([0.20, 0.22, 0.20]);
            plan.trim = [0.16, 0.16, 0.17];
            plan.ceiling = [0.62, 0.62, 0.60];
            desk(s, 4.8, [0.20, 0.21, 0.20], [0.10, 0.10, 0.11]);
            north(s, z, 0.0, |s| f::gun_wall(s, 8.4, accent));
            for k in 0..8 {
                let x = -3.3 + 2.2 * (k % 4) as f32;
                let y = 1.72 + 0.66 * (k / 4) as f32;
                racks.push(([x, y, -z.depth / 2.0 + 0.16], 0.0));
            }
            for x in [-5.6_f32, 5.6] {
                north(s, z, x, |s| {
                    f::shelf(s, [2.4, 2.1, 0.40], 5, f::BLACK, &[Boxes])
                });
            }
            for t in [-0.8_f32, 1.9] {
                west(s, z, t, |s| {
                    f::shelf(s, [2.5, 2.0, 0.40], 4, f::BLACK, &[Boxes, Cans])
                });
            }
            east(s, z, -0.4, |s| {
                f::framed(s, 1.5, 1.5, 1.2, print::TARGET, f::BLACK)
            });
            s.at([z.width / 2.0, 0.0, RANGE_Z], -FRAC_PI_2, service_door);
            for x in [-3.0_f32, 3.0] {
                s.at([x, 0.0, 0.9], 0.0, |s| {
                    s.block(Skin::Matte, [0.0; 3], [2.2, 0.62, 0.9], [0.30, 0.33, 0.24]);
                    s.cube(
                        Skin::Matte,
                        [-0.4, 0.62, 0.0],
                        [1.1, 0.34, 0.6],
                        [0.36, 0.38, 0.28],
                    );
                    for k in [-0.7_f32, 0.0, 0.7] {
                        s.cube(Skin::Metal, [k, 0.40, 0.45], [0.12, 0.08, 0.02], f::STEEL);
                    }
                    s.at([0.62, 0.62, -0.1], 0.0, |s| {
                        f::stock_shelf(s, Boxes, 0.7, 0.30, 0.18)
                    });
                });
            }
            s.at([5.9, 0.0, 4.3], 0.0, |s| f::oil_drum(s, [0.24, 0.30, 0.20]));
            lights = panels(s, z, 3, 2);
            people = vec![person(1.6, 0.2, 0.4)];
        }
    }
    shell(s, size, &plan, day);
    Room {
        size,
        floor: plan.floor,
        set,
        lights,
        glow,
        people,
        cars,
        racks,
        back: None,
    }
}

fn bank(size: Size, accent: Rgb, day: f32) -> Room {
    let mut set = Set::new(0xba27);
    let s = &mut set;
    let z = size;
    let stone: Rgb = [0.84, 0.80, 0.72];
    let plan = Shell {
        wall: [0.90, 0.87, 0.79],
        low: Some(mix(accent, f::WALNUT, 0.35)),
        trim: [0.80, 0.76, 0.67],
        ceiling: [0.95, 0.93, 0.88],
        floor: Floor::Marble,
        windows: true,
        sign: true,
    };
    // Cinq guichets, un passage libre à chaque bout vers la salle du coffre.
    for k in 0..5 {
        let x = -5.2 + 2.6 * k as f32;
        s.at([x, 0.0, -2.9], 0.0, |s| f::teller(s, 2.55, accent, k));
    }
    north(s, z, 0.0, f::vault_door);
    for x in [-5.4_f32, 5.4] {
        north(s, z, x, |s| f::deposit_boxes(s, 5.4));
    }
    for x in [-7.4_f32, 7.4] {
        for t in [-0.6_f32, 4.2] {
            s.at([x, 0.0, t], 0.0, |s| f::column(s, size.height, stone));
        }
    }
    for x in [-1.9_f32, 1.9] {
        s.at([x, 0.0, 0.6], FRAC_PI_2, |s| f::rope_line(s, 2));
    }
    for x in [-5.0_f32, 5.0] {
        s.at([x, 0.0, 3.2], 0.0, |s| f::bench(s, 2.2, accent));
    }
    for t in [1.2_f32, 2.4] {
        west(s, z, t, |s| f::cash_machine(s, accent));
    }
    // Bureau du conseiller et ses deux chaises, à l'est.
    s.at([7.9, 0.0, 1.8], -FRAC_PI_2, |s| {
        s.block(Skin::Satin, [0.0, 0.0, 0.0], [1.7, 0.76, 0.75], f::WALNUT);
        s.cube(Skin::Satin, [0.3, 0.76, -0.1], [0.48, 0.33, 0.03], f::BLACK);
        s.cube(
            Skin::Matte,
            [-0.45, 0.76, 0.1],
            [0.24, 0.02, 0.32],
            f::WHITE,
        );
        s.at([-0.42, 0.0, 0.85], PI, |s| f::chair(s, f::WALNUT, accent));
        s.at([0.42, 0.0, 0.85], PI, |s| f::chair(s, f::WALNUT, accent));
    });
    west(s, z, -1.9, |s| {
        f::framed(s, 1.5, 1.5, 2.0, print::WORLD, f::BRASS)
    });
    east(s, z, -1.9, |s| {
        f::framed(s, 1.5, 1.5, 2.0, print::LANDSCAPE, f::BRASS)
    });
    south(s, z, 0.0, |s| {
        f::framed(s, 1.0, 1.0, 3.1, print::CLOCK, f::BRASS)
    });
    s.at([0.0, 0.0, 2.6], 0.0, |s| f::rug(s, 3.0, 5.6, accent));
    for x in [-8.4_f32, 8.4] {
        s.at([x, 0.0, 5.8], 0.0, |s| f::plant(s, 1.9));
    }
    let lights = pendants(
        s,
        z,
        &[
            [-4.6, 1.2],
            [4.6, 1.2],
            [0.0, 2.8],
            [-4.6, -4.6],
            [4.6, -4.6],
        ],
        1.5,
        f::BRASS,
    );
    shell(s, size, &plan, day);
    Room {
        size,
        floor: plan.floor,
        set,
        lights,
        glow: WARM_LIGHT,
        people: Vec::new(),
        cars: Vec::new(),
        racks: Vec::new(),
        back: None,
    }
}

fn home(size: Size, day: f32) -> Room {
    let mut set = Set::new(0x40e);
    let s = &mut set;
    let z = size;
    let plan = Shell {
        wall: [0.88, 0.86, 0.80],
        low: None,
        trim: f::WHITE,
        ceiling: [0.95, 0.94, 0.92],
        floor: Floor::Chevron,
        windows: true,
        sign: false,
    };
    let blue: Rgb = [0.22, 0.34, 0.46];
    north(s, z, BED[0], |s| f::bed(s, blue));
    north(s, z, BED[0], |s| {
        f::framed(s, 1.5, 0.95, 1.55, print::LANDSCAPE, f::OAK)
    });
    west(s, z, -0.7, |s| f::wardrobe(s, 1.9, f::OAK));
    west(s, z, 1.6, |s| {
        f::shelf(
            s,
            [1.8, 2.1, 0.34],
            5,
            f::OAK,
            &[Goods::Books, Goods::Books, Goods::Jars],
        )
    });
    // Cuisine sur le mur nord à droite, table à manger devant.
    north(s, z, 3.0, |s| f::kitchen(s, 5.4, [0.36, 0.46, 0.42]));
    s.at([3.2, 0.0, -1.7], 0.3, |s| {
        f::bistro_table(s, 3, f::OAK, f::PINE)
    });
    // Coin salon : canapé dos à la pièce, télévision sur le mur est.
    east(s, z, 2.0, |s| f::tv_unit(s, 2.2));
    s.at([2.2, 0.0, 2.0], FRAC_PI_2, |s| {
        f::sofa(s, 2.2, [0.52, 0.42, 0.34])
    });
    s.at([4.2, 0.0, 2.0], FRAC_PI_2, |s| f::coffee_table(s, 1.1, 0.6));
    s.at([3.9, 0.0, 2.0], 0.0, |s| {
        f::rug(s, 3.0, 2.6, [0.66, 0.60, 0.50])
    });
    s.at([BED[0], 0.0, -1.8], 0.0, |s| f::rug(s, 2.8, 1.5, blue));
    s.at([2.4, 0.0, 3.7], 0.0, f::floor_lamp);
    s.at([5.5, 0.0, 4.2], 0.0, |s| f::plant(s, 1.6));
    s.at([-5.5, 0.0, 4.2], 0.0, |s| f::plant(s, 1.3));
    west(s, z, 3.2, |s| {
        f::framed(s, 0.8, 0.8, 1.45, print::ABSTRACT, f::BLACK)
    });
    east(s, z, -1.4, |s| {
        f::framed(s, 1.1, 1.1, 1.35, print::TRAVEL, f::OAK)
    });
    let lights = pendants(
        s,
        z,
        &[[3.2, -1.7], [BED[0], -1.2]],
        0.95,
        [0.86, 0.80, 0.68],
    );
    shell(s, size, &plan, day);
    Room {
        size,
        floor: plan.floor,
        set,
        lights,
        glow: WARM_LIGHT,
        people: Vec::new(),
        cars: Vec::new(),
        racks: Vec::new(),
        back: None,
    }
}

/// Garage de planque (`accent` absent, quatre places) ou carrosserie (deux) : places peintes au
/// sol, établi, outils, pneus. La carrosserie a en plus son comptoir et ses pots de peinture.
/// Le stand de tir : une tablette au pas de tir, des rails au plafond, des chicanes, et au fond un
/// piège à balles.
fn range(size: Size, day: f32) -> Room {
    let mut set = Set::new(0x5712);
    let s = &mut set;
    let (w, d, h) = (size.width / 2.0, size.depth / 2.0, size.height);
    let plan = Shell {
        wall: [0.40, 0.41, 0.42],
        low: Some([0.16, 0.18, 0.20]),
        trim: [0.12, 0.12, 0.13],
        ceiling: [0.30, 0.30, 0.31],
        floor: Floor::Concrete,
        windows: false,
        sign: false,
    };
    let yellow: Rgb = [0.92, 0.70, 0.08];
    // La tablette, d'un mur à l'autre, et ce qui traîne dessus.
    let top = 0.98;
    s.block(
        Skin::Matte,
        [0.0, 0.0, BENCH_Z],
        [size.width, top, 0.34],
        [0.13, 0.14, 0.15],
    );
    s.slab(
        Skin::Satin,
        [-w, top, BENCH_Z - 0.26],
        [w, top + 0.04, BENCH_Z + 0.26],
        f::WALNUT,
    );
    s.slab(
        Skin::Satin,
        [-w, 0.001, BENCH_Z + 0.55],
        [w, 0.006, BENCH_Z + 0.63],
        yellow,
    );
    for x in [-3.5_f32, -0.9, 1.7, 3.7] {
        s.at([x, top + 0.04, BENCH_Z], 0.0, |s| {
            f::stock_shelf(s, Goods::Boxes, 0.5, 0.20, 0.16)
        });
    }
    // Chicanes : elles arrêtent les balles perdues avant le plafond, et portent l'éclairage.
    for k in 0..6 {
        let z = 5.6 - 3.0 * k as f32;
        s.slab(
            Skin::Matte,
            [-w, h - 0.42, z],
            [w, h - 0.14, z + 0.06],
            [0.20, 0.21, 0.22],
        );
        s.slab(
            Skin::Glow,
            [-w + 0.6, h - 0.16, z - 0.24],
            [w - 0.6, h - 0.145, z - 0.10],
            [1.9, 1.85, 1.7],
        );
    }
    // Le rail de chaque silhouette, et sa distance peinte au sol.
    for z in SLOT_Z {
        s.slab(
            Skin::Metal,
            [-w, h - 0.20, z - 0.03],
            [w, h - 0.14, z + 0.03],
            f::STEEL,
        );
        s.slab(
            Skin::Satin,
            [-w, 0.001, z - 0.03],
            [w, 0.005, z + 0.03],
            [0.72, 0.72, 0.70],
        );
    }
    // Panneaux absorbants le long des murs.
    for side in [-1.0_f32, 1.0] {
        for k in 0..12 {
            let z = 5.8 - 1.55 * k as f32;
            let (a, b) = (side * w, side * (w - 0.05));
            s.slab(
                Skin::Matte,
                [a.min(b), 1.15, z - 1.40],
                [a.max(b), 2.55, z],
                if k % 2 == 0 {
                    [0.24, 0.25, 0.27]
                } else {
                    [0.30, 0.31, 0.33]
                },
            );
            // Mousse nervurée.
            let (a, b) = (side * (w - 0.05), side * (w - 0.09));
            for rib in 0..5 {
                let z = z - 1.33 + 0.27 * rib as f32;
                s.slab(
                    Skin::Matte,
                    [a.min(b), 1.20, z],
                    [a.max(b), 2.50, z + 0.13],
                    [0.17, 0.18, 0.20],
                );
            }
        }
    }
    // Le piège à balles : des lames de caoutchouc en travers.
    for k in 0..14 {
        let y = 0.10 + 0.21 * k as f32;
        s.slab(
            Skin::Matte,
            [-w, y, -d],
            [w, y + 0.19, -d + 0.10 + 0.05 * (k % 2) as f32],
            [0.15, 0.14, 0.13],
        );
    }
    // Des casques antibruit, au mur derrière le tireur.
    s.at([-w, 0.0, 11.0], FRAC_PI_2, |s| {
        s.slab(Skin::Satin, [-0.9, 1.62, 0.0], [0.9, 1.74, 0.03], f::WALNUT);
        for k in 0..4 {
            let x = -0.66 + 0.44 * k as f32;
            s.bar(
                Skin::Metal,
                [x, 1.68, 0.03],
                [x, 1.68, 0.12],
                0.012,
                f::STEEL,
            );
            for side in [-1.0_f32, 1.0] {
                s.bar(
                    Skin::Satin,
                    [x, 1.70, 0.09],
                    [x + side * 0.09, 1.52, 0.09],
                    0.010,
                    f::BLACK,
                );
                s.ball(Skin::Satin, [x + side * 0.09, 1.49, 0.09], 0.045, yellow);
            }
        }
    });
    for x in [-2.6_f32, 2.6] {
        south(s, size, x, |s| {
            f::framed(s, 1.2, 1.2, 1.3, print::TARGET, f::BLACK)
        });
    }
    let lights = [10.6, 3.0, -4.5, -11.0].map(|z| [0.0, h - 0.6, z]);
    shell(s, size, &plan, day);
    Room {
        size,
        floor: plan.floor,
        set,
        lights: lights.to_vec(),
        glow: DAY_LIGHT,
        people: vec![person(3.4, 11.6, 0.5)],
        cars: Vec::new(),
        racks: Vec::new(),
        back: None,
    }
}

fn workshop(size: Size, accent: Option<Rgb>, day: f32) -> Room {
    let mut set = Set::new(0x6a4a ^ u32::from(accent.is_some()));
    let s = &mut set;
    let z = size;
    let red: Rgb = accent.unwrap_or([0.66, 0.14, 0.12]);
    let plan = Shell {
        wall: [0.80, 0.80, 0.78],
        low: Some(accent.map_or([0.34, 0.40, 0.46], |a| shade(a, 0.75))),
        trim: [0.22, 0.23, 0.25],
        ceiling: [0.70, 0.70, 0.70],
        floor: Floor::Concrete,
        windows: false,
        sign: accent.is_some(),
    };
    let mut people = Vec::new();
    let bays = if accent.is_some() {
        desk(s, 3.0, shade(red, 0.8), f::BLACK);
        north(s, z, 0.0, |s| {
            f::shelf(s, [3.6, 2.2, 0.42], 4, f::STEEL, &[Goods::Paint])
        });
        for x in [-4.6_f32, 4.6] {
            north(s, z, x, |s| {
                f::shelf(
                    s,
                    [3.4, 2.2, 0.42],
                    4,
                    f::STEEL,
                    &[Goods::Paint, Goods::Boxes],
                )
            });
        }
        // Un client qui attend et un peintre devant la portière en apprêt.
        people.push(person(-2.6, 0.6, 0.9));
        people.push(person(-2.3, 3.6, 0.0));
        s.at([5.2, 0.0, 1.0], 0.0, |s| f::paint_booth(s, 3.9, 6.4, 3.0));
        s.at([2.6, 0.0, 3.6], -0.5, |s| f::compressor(s, red));
        s.at([-2.3, 0.0, 2.8], 0.0, |s| {
            f::panel_stand(s, [0.62, 0.63, 0.64])
        });
        north(s, z, 0.0, |s| f::color_chart(s, 1.8, 0.9, 2.55));
        vec![[-5.2, 1.4], [5.2, 1.4]]
    } else {
        for x in [-4.4_f32, 4.4] {
            north(s, z, x, |s| f::workbench(s, 3.2));
            north(s, z, x, |s| f::tool_wall(s, 3.2));
        }
        north(s, z, 0.0, |s| {
            f::shelf(
                s,
                [2.8, 2.3, 0.45],
                4,
                f::STEEL,
                &[Goods::Boxes, Goods::Paint],
            )
        });
        // Autant de places que la plus grande planque ; on voit toutes les voitures rangées.
        vec![[-2.0, 0.6], [2.0, 0.6], [-5.8, 0.6], [5.8, 0.6]]
    };
    let mut cars = Vec::new();
    for at in bays {
        s.at([at[0], 0.0, at[1]], 0.0, |s| f::car_bay(s, 3.3, 5.8));
        cars.push(CarSpot {
            at,
            yaw: PI,
            lift: 0.0,
        });
    }
    if accent.is_some() {
        west(s, z, 1.4, |s| f::tool_wall(s, 3.2));
        west(s, z, -2.6, |s| f::tool_chest(s, red));
        east(s, z, -2.6, |s| f::tool_chest(s, red));
        east(s, z, 1.4, |s| {
            f::framed(s, 1.6, 1.6, 1.3, print::CAR, f::BLACK)
        });
    } else {
        west(s, z, -1.6, |s| f::tool_chest(s, red));
        west(s, z, 1.6, |s| {
            f::framed(s, 1.6, 1.6, 1.3, print::CAR, f::BLACK)
        });
        east(s, z, 1.6, |s| {
            f::framed(s, 1.3, 1.3, 1.4, print::WORLD, f::BLACK)
        });
    }
    for (x, t, n) in [(-8.0, 5.6, 4), (-7.25, 5.7, 3), (8.0, 5.6, 4)] {
        s.at([x, 0.0, t], 0.0, |s| f::tyre_stack(s, n));
    }
    for (x, t, c) in [
        (7.2, 5.8, [0.16, 0.34, 0.56]),
        (6.5, 5.9, red),
        (-6.4, 5.9, [0.24, 0.40, 0.26]),
    ] {
        s.at([x, 0.0, t], 0.0, |s| f::oil_drum(s, c));
    }
    // Rideau métallique relevé au-dessus de l'entrée, et gaine d'extraction au plafond.
    south(s, z, 0.0, |s| {
        for k in 0..9 {
            let y = 2.55 + 0.12 * k as f32;
            s.slab(
                Skin::Metal,
                [-2.6, y, 0.0],
                [2.6, y + 0.10, 0.05],
                shade(f::STEEL, 0.8),
            );
        }
        s.slab(
            Skin::Metal,
            [-2.8, 3.65, 0.0],
            [2.8, 4.05, 0.38],
            shade(f::STEEL, 0.6),
        );
    });
    let y = size.height - 0.45;
    s.bar(Skin::Metal, [-7.8, y, -1.4], [7.8, y, -1.4], 0.20, f::STEEL);
    for x in [-5.0_f32, 0.0, 5.0] {
        s.bar(
            Skin::Metal,
            [x, y, -1.4],
            [x, size.height, -1.4],
            0.03,
            f::BLACK,
        );
    }
    let lights = panels(s, z, 4, 3);
    shell(s, size, &plan, day);
    Room {
        size,
        floor: plan.floor,
        set,
        lights,
        glow: DAY_LIGHT,
        people,
        cars,
        racks: Vec::new(),
        back: None,
    }
}

/// Étal posé sur le trottoir devant une vitrine de largeur `w`, dos à la vitrine.
pub fn stand(s: &mut Set, trade: Trade, w: f32) {
    match trade {
        Trade::Florist => f::flower_stand(s, ((w / 0.36) as usize).clamp(3, 5)),
        Trade::Grocery => f::fruit_stand(s, 2),
        Trade::Books | Trade::Press => {
            s.at([-w * 0.2, 0.0, 0.0], 0.0, |s| {
                f::shelf(s, [1.2, 1.0, 0.36], 2, f::WALNUT, &[Goods::Books])
            });
        }
        _ => {}
    }
}

/// Un cercle de rayon `r` centré en `p` touche-t-il un volume bloquant à hauteur d'homme ?
fn blocked(room: &Room, p: [f32; 2], r: f32) -> bool {
    let car = |c: &CarSpot| {
        // Boîte englobante d'une voiture de 4,8 × 2,0 m tournée de `yaw`.
        let (s, k) = c.yaw.sin_cos();
        let (dx, dz) = (p[0] - c.at[0], p[1] - c.at[1]);
        let (x, z) = (dx * k - dz * s, dx * s + dz * k);
        x.abs() < 1.0 + r && z.abs() < 2.4 + r
    };
    room.cars.iter().any(car)
        || room.set.solids.iter().filter(|i| i.min[1] < 1.7).any(|i| {
            p[0] > i.min[0] - r && p[0] < i.max[0] + r && p[1] > i.min[2] - r && p[1] < i.max[2] + r
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Toutes les pièces du jeu, avec leur nom.
    fn all() -> Vec<(String, Kind, Room)> {
        let shops = Trade::ALL.map(|t| (format!("{t:?}"), Kind::Shop, t));
        let others = [Kind::Bank, Kind::Home, Kind::Garage, Kind::Range]
            .map(|k| (format!("{k:?}"), k, Trade::General));
        shops
            .into_iter()
            .chain(others)
            .map(|(n, k, t)| (n, k, room(k, t, [0.2, 0.4, 0.6], 1.0)))
            .collect()
    }

    /// Peut-on marcher de l'arrivée jusqu'à `range` mètres de `goal` ?
    fn reachable(r: &Room, goal: [f32; 2], range: f32) -> bool {
        walkable(r).iter().any(|&(i, k)| {
            let p = [i as f32 * WALK_STEP, k as f32 * WALK_STEP];
            (p[0] - goal[0]).hypot(p[1] - goal[1]) <= range
        })
    }

    /// Chaque boutique où l'on entre à pied et la banque ont une sortie de service, loin de
    /// l'entrée, qu'on peut atteindre ; les planques n'en ont pas.
    #[test]
    fn shops_and_banks_have_a_way_out_the_back() {
        for (name, kind, r) in all() {
            if !matches!(kind, Kind::Shop | Kind::Bank) {
                assert!(r.back.is_none(), "{name}");
                continue;
            }
            if name == format!("{:?}", Trade::Bodyshop) {
                continue; // on y entre en voiture
            }
            let back = r
                .back
                .unwrap_or_else(|| panic!("{name} : pas de sortie de service"));
            assert!(reachable(&r, back, BACK_RANGE - 0.3), "{name}");
            let [dx, dz] = r.size.door();
            assert!((back[0] - dx).hypot(back[1] - dz) > EXIT_RANGE + BACK_RANGE);
        }
    }

    #[test]
    fn furniture_stays_inside_its_room_and_the_mesh_budget() {
        for (name, _, r) in all() {
            let (w, d, h) = (r.size.width / 2.0, r.size.depth / 2.0, r.size.height);
            for i in &r.set.solids {
                assert!(
                    i.min[0] >= -w - 0.31 && i.max[0] <= w + 0.31,
                    "{name} : {i:?}"
                );
                assert!(
                    i.min[2] >= -d - 0.31 && i.max[2] <= d + 0.31,
                    "{name} : {i:?}"
                );
            }
            for part in &r.set.parts {
                for p in &part.positions {
                    assert!(
                        p[0].abs() <= w + 0.31
                            && p[2].abs() <= d + 0.31
                            && (-0.001..=h + 0.31).contains(&p[1]),
                        "{name} : sommet hors de la pièce {p:?}"
                    );
                }
            }
            let n = r.set.triangles();
            assert!((3_000..170_000).contains(&n), "{name} : {n} triangles");
            assert!(r.set.solids.len() < 120, "{name} : trop de colliders");
        }
    }

    /// On arrive dans un espace libre, on peut ressortir, et marcher jusqu'à ce qui compte.
    #[test]
    fn the_player_can_walk_to_everything_that_matters() {
        for (name, kind, r) in all() {
            let [sx, sz] = r.size.spawn();
            let [dx, dz] = r.size.door();
            assert!(!blocked(&r, [sx, sz], 0.45), "{name} : arrivée bloquée");
            assert!((sx - dx).hypot(sz - dz) <= EXIT_RANGE, "{name}");
            assert!(
                reachable(&r, [0.0, r.size.depth / 2.0 - 0.8], 0.2),
                "{name} : porte inaccessible"
            );
            let goals: &[([f32; 2], f32)] = match kind {
                Kind::Shop => &[(COUNTER, 0.25)],
                Kind::Bank => &[(VAULT, 1.0), ([0.0, -1.6], 0.5)],
                Kind::Home => &[(BED, 1.6), ([1.0, -2.0], 0.8)],
                Kind::Garage => &[([0.0, -3.0], 0.5)],
                Kind::Range => &[(FIRING, 0.2)],
            };
            for (goal, range) in goals {
                assert!(
                    reachable(&r, *goal, *range),
                    "{name} : {goal:?} inaccessible"
                );
            }
        }
    }

    /// La porte du stand est atteignable dans l'armurerie ; au stand, on ne passe pas la tablette, et
    /// rien n'arrête une balle entre elle et les silhouettes.
    #[test]
    fn the_range_opens_from_the_armoury_and_nobody_walks_downrange() {
        let shop = room(Kind::Shop, Trade::Armory, [0.2, 0.4, 0.6], 1.0);
        assert!(reachable(&shop, RANGE_DOOR, 0.3));
        assert!((RANGE_DOOR[0] - COUNTER[0]).hypot(RANGE_DOOR[1] - COUNTER[1]) > COUNTER_RANGE);
        assert_eq!(shop.size.width / 2.0 - SERVICE_STAND, RANGE_DOOR[0]);
        let back = shop.back.expect("sortie de service");
        assert!((back[0] - RANGE_DOOR[0]).hypot(back[1] - RANGE_DOOR[1]) > 2.0 * BACK_RANGE);
        let r = room(Kind::Range, Trade::Armory, [0.2, 0.4, 0.6], 1.0);
        assert!(!reachable(&r, [0.0, SLOT_Z[0]], 3.0));
        for z in SLOT_Z {
            assert!(z < BENCH_Z - 4.0 && z > -r.size.depth / 2.0 + 1.0);
        }
        let crossing = r.set.solids.iter().filter(|i| {
            i.min[1] < 2.2
                && i.max[1] > 1.1
                && i.min[0] < 3.4
                && i.max[0] > -3.4
                && i.max[2] < BENCH_Z
        });
        for wall in crossing {
            assert!(wall.max[2] <= -r.size.depth / 2.0 + 0.01, "{wall:?}");
        }
    }

    /// Personne n'est planté dans un meuble, ni dans une voiture, ni sur l'arrivée du joueur.
    #[test]
    fn people_and_cars_have_their_own_place() {
        for (name, kind, r) in all() {
            // Une personne assise est dans sa chaise : on vérifie la place où elle se lève.
            let mut spots: Vec<[f32; 2]> = r.people.iter().map(Person::standing).collect();
            match kind {
                Kind::Shop => spots.push(CASHIER),
                Kind::Bank => spots.extend(HOSTAGES.map(|h| h.0)),
                _ => {}
            }
            for p in &spots {
                assert!(!blocked(&r, *p, 0.22), "{name} : {p:?} dans un meuble");
                let s = r.size.spawn();
                assert!((p[0] - s[0]).hypot(p[1] - s[1]) > 1.0, "{name} : {p:?}");
            }
            for c in &r.cars {
                assert!(c.at[0].abs() < r.size.width / 2.0 - 1.4, "{name}");
            }
        }
    }

    /// Chaque personne assise l'est sur une chaise (assise vers 0,45 m, dossier vers 0,9 m), et
    /// les métiers retravaillés ont des clients assis ou occupés.
    #[test]
    fn seated_people_sit_on_a_chair() {
        for (name, _, r) in all() {
            for p in r.people.iter().filter(|p| p.doing == Doing::Sit) {
                let chair = r.set.solids.iter().any(|i| {
                    (0.85..0.95).contains(&i.max[1])
                        && (i.max[0] - i.min[0]) < 0.7
                        && p.at[0] > i.min[0]
                        && p.at[0] < i.max[0]
                        && p.at[1] > i.min[2]
                        && p.at[1] < i.max[2]
                });
                assert!(chair, "{name} : {p:?} assis dans le vide");
            }
        }
        for trade in [Trade::Cafe, Trade::Restaurant, Trade::Beauty] {
            let r = room(Kind::Shop, trade, [0.2, 0.4, 0.6], 1.0);
            let seated = r.people.iter().filter(|p| p.doing == Doing::Sit).count();
            assert!(seated >= 3, "{trade:?} : {seated} assis");
        }
    }

    /// Une personne assise se lève sur sa droite, à un pas de sa chaise.
    #[test]
    fn standing_up_steps_aside() {
        let p = busy(1.0, 2.0, FRAC_PI_2, Doing::Sit);
        let [x, z] = p.standing();
        assert!((x - 1.0).abs() < 1e-5 && (z - (2.0 - STAND_ASIDE)).abs() < 1e-5);
        assert_eq!(person(1.0, 2.0, 0.3).standing(), [1.0, 2.0]);
    }

    #[test]
    fn every_sign_has_its_trade_and_venues_follow_their_stock() {
        for (label, want) in [
            ("PHARMACIE", Trade::Pharmacy),
            ("CINEMA", Trade::Cinema),
            ("COMMERCE", Trade::General),
        ] {
            assert_eq!(Trade::of(label, Some(Stock::General)), want);
        }
        assert_eq!(Trade::of("X", Some(Stock::Dealer)), Trade::Dealer);
        assert_eq!(Trade::of("X", Some(Stock::Paint)), Trade::Bodyshop);
        assert_eq!(Trade::of("X", Some(Stock::Arms)), Trade::Armory);
        // Toutes les enseignes sauf les banques et « COMMERCE » ont un métier à elles.
        let trades: HashSet<_> = crate::map::shops::SIGNS
            .iter()
            .map(|s| Trade::of(s.label, None))
            .collect();
        assert_eq!(trades.len(), 19);
    }

    #[test]
    fn daylight_follows_the_clock() {
        assert_eq!(daylight(3.0), 0.0);
        assert_eq!(daylight(13.0), 1.0);
        assert!(daylight(7.5) > 0.2 && daylight(7.5) < 0.8);
        assert_eq!(daylight(23.0), 0.0);
    }
}
