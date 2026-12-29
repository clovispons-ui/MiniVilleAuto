//! Quartiers ajoutés hors des données (hors plan) : de grandes avenues bordées d'immeubles ou de
//! jardins, des places rondes, des ponts et quelques grands bâtiments, décrits dans le profil de
//! ville (`districts`). Les données (OSM, BD TOPO) s'arrêtent au bord de `data_bbox` : au-delà,
//! on dessine ici une ville plausible le long d'un trajet choisi.
//!
//! Le profil dit **où** (tracé, largeurs, hauteurs). Ce module construit les routes, les
//! immeubles de rive, les places pavées, les arbres, les jardins, des bâtiments d'horizon derrière
//! les rives et les zones jouables à réunir au contour. Sans Bevy, testé.
//!
//! Repère : X vers l'est, Z vers le sud, en mètres. Les angles d'une place se comptent en degrés
//! depuis l'est, vers le sud (0 = est, 90 = sud). Une avenue a une gauche et une droite vues dans
//! le sens de son tracé.

use std::f32::consts::{PI, TAU};

use serde::Deserialize;

use crate::buildings::{is_ccw_from_above, signed_area_xz};
use crate::rng::XorShift64;
use crate::types::{Area, Building, HorizonBox, Neighborhood, Rect, Road};

/// Premier identifiant des nœuds et des routes inventés ici : loin d'OSM et de l'aéroport.
const FIRST_ID: u64 = 1 << 61;
/// Un bout d'avenue à moins de cette distance (m) d'un point de rue existant s'y raccorde.
const SNAP: f32 = 5.0;
/// Marge (m) de la zone jouable de part et d'autre d'une rue de la ville raccordée à un quartier.
const LINK_SIDE: f32 = 8.0;
/// Pas des points d'une avenue (m) : les longues lignes droites sont recoupées.
const STEP: f32 = 25.0;
/// Largeur d'une façade sur rue (m) : entre ces deux valeurs, tirée au hasard.
const LOT_W: [f32; 2] = [14.0, 30.0];
/// Façade d'un lot autour d'une place (m).
const SQUARE_LOT: f32 = 22.0;
/// Largeur d'une rue transversale (m) et profondeur de la percée visible avant l'immeuble qui la
/// ferme (part de la profondeur des immeubles).
const CROSS_W: f32 = 15.0;
const CROSS_OPEN: f32 = 0.55;
/// Profondeur de l'immeuble qui ferme une percée (part de la profondeur des immeubles).
const CLOSE_DEPTH: f32 = 0.6;
/// L'immeuble au fond d'une percée de place déborde de cet angle (rad) derrière ses voisins.
const VISTA_LAP: f32 = 0.02;
/// Un immeuble de rive rogné par une place garde au moins cette emprise (m²).
const MIN_LOT_AREA: f64 = 12.0;
/// Hauteur du toit (m) des immeubles de rive : mansarde parisienne.
const ROOF_H: [f32; 2] = [4.5, 6.5];
/// Arbres d'alignement : pas le long du trottoir (m), recul depuis la bordure (m).
const TREE_STEP: f32 = 9.0;
const TREE_SETBACK: f32 = 3.0;
/// Jardins : maille des arbres (m), part des mailles plantées.
const GARDEN_TREE_STEP: f32 = 13.0;
const GARDEN_TREE_SHARE: f32 = 0.7;
/// Bâtiments d'horizon derrière les rives : profondeur de la bande (m), maille, rue entre deux.
const HORIZON_BAND: f32 = 260.0;
const HORIZON_CELL: f32 = 34.0;
const HORIZON_STREET: f32 = 10.0;
const HORIZON_H: [f32; 2] = [16.0, 25.0];
/// Marge (m) de l'emprise d'un quartier au-delà de ses derniers immeubles.
const FOOTPRINT_MARGIN: f32 = 10.0;
/// Pas angulaire des arcs des places (radians).
const ARC_STEP: f32 = PI / 36.0;

#[derive(Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct DistrictsProfile {
    /// Graine des tirages (largeurs, hauteurs, arbres).
    pub seed: u64,
    pub squares: Vec<Square>,
    pub avenues: Vec<Avenue>,
    pub blocks: Vec<Block>,
    pub bridges: Vec<Bridge>,
}

/// Place ronde : un îlot central, un anneau à sens unique, un trottoir, puis des immeubles en
/// couronne, ouverts là où arrivent les avenues.
#[derive(Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Square {
    pub name: String,
    pub center: [f32; 2],
    /// Rayon de l'îlot central (m).
    pub island: f32,
    /// Largeur de la chaussée de l'anneau (m).
    pub ring: f32,
    /// Trottoir entre l'anneau et les immeubles (m).
    pub sidewalk: f32,
    /// Profondeur des immeubles de la couronne (m).
    pub depth: f32,
    /// Hauteur sol → gouttière des immeubles (m), au plus bas et au plus haut.
    pub height: [f32; 2],
    /// Avenues dessinées sans être praticables (vue fermée par un immeuble) : direction en degrés
    /// et largeur de la percée (m).
    pub vistas: Vec<[f32; 2]>,
    /// Secteurs sans immeubles (esplanade) : de, à (degrés, dans le sens des angles croissants).
    pub open: Vec<[f32; 2]>,
}

/// Avenue : un tracé, une chaussée, des trottoirs larges, des rives.
#[derive(Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Avenue {
    pub name: String,
    /// Tracé. Un bout qui tombe sur le centre d'une place s'arrête à son anneau ; un bout à
    /// moins de 5 m d'une rue existante s'y raccorde.
    pub points: Vec<[f32; 2]>,
    /// Largeur de la chaussée (m).
    pub roadway: f32,
    /// Largeur de chaque trottoir (m).
    pub sidewalk: f32,
    /// Rangées d'arbres sur chaque trottoir.
    pub tree_rows: u32,
    /// Profondeur des immeubles de rive (m).
    pub depth: f32,
    /// Hauteur sol → gouttière des immeubles (m), au plus bas et au plus haut.
    pub height: [f32; 2],
    /// Pas des rues transversales (m) ; 0 : aucune.
    pub cross_every: f32,
    /// Tronçons de rive particuliers ; ailleurs, des immeubles.
    pub sides: Vec<Side>,
}

/// Tronçon de rive : de `from` à `to` (m depuis le début du tracé), `kind` = `garden` (jardin
/// planté), `open` (esplanade pavée, ni arbre ni immeuble) ou `buildings`, du côté `side` =
/// `left`, `right` ou `both` (vide = les deux), sur `depth` m (0 : la profondeur de l'avenue).
#[derive(Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Side {
    pub from: f32,
    pub to: f32,
    pub kind: String,
    pub side: String,
    pub depth: f32,
}

/// Grand bâtiment posé à la main : une bande de `width` m le long de `points`.
#[derive(Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Block {
    pub name: String,
    pub points: Vec<[f32; 2]>,
    pub width: f32,
    /// Hauteur sol → gouttière (m) et hauteur du toit (m).
    pub height: f32,
    pub roof: f32,
}

/// Pont : un tablier de `width` m de `from` à `to`, posé sur l'eau. La carte coupe l'eau sous le
/// tablier ; le jeu dessine les arches et les parapets.
#[derive(Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct Bridge {
    pub name: String,
    pub from: [f32; 2],
    pub to: [f32; 2],
    pub width: f32,
    /// Nombre d'arches de chaque côté.
    pub arches: u32,
}

impl Bridge {
    /// Contour du tablier, anti-horaire vu de dessus.
    pub fn deck(&self) -> Vec<[f32; 2]> {
        let len = dist(self.from, self.to);
        band(
            self.from,
            self.to,
            0.0,
            len,
            -self.width / 2.0,
            self.width / 2.0,
        )
    }
}

/// Ce que les quartiers ajoutent à la carte.
#[derive(Debug, Clone, Default)]
pub struct District {
    pub roads: Vec<Road>,
    pub buildings: Vec<Building>,
    /// Sol pavé : trottoirs larges, places, percées. Dessiné comme les trottoirs.
    pub plazas: Vec<Area>,
    pub green: Vec<Area>,
    pub trees: Vec<[f32; 2]>,
    pub horizon: Vec<HorizonBox>,
    /// Zones jouables (anneaux) à réunir au contour de la zone jouable.
    pub shapes: Vec<Vec<[f32; 2]>>,
    /// Emprise construite (anneaux) : sol de la carte, et pas de bâtiment d'horizon dedans.
    pub footprint: Vec<Vec<[f32; 2]>>,
    /// Tabliers des ponts (anneaux) : l'eau est coupée dessous.
    pub decks: Vec<Vec<[f32; 2]>>,
    pub neighborhoods: Vec<Neighborhood>,
}

impl District {
    /// Vrai si `p` est dans l'emprise d'un quartier.
    pub fn covers(&self, p: [f32; 2]) -> bool {
        self.footprint.iter().any(|r| inside(r, p))
    }
}

impl DistrictsProfile {
    pub fn validate(&self) -> Result<(), String> {
        for s in &self.squares {
            let ok = s.island > 0.0
                && s.ring > 0.0
                && s.sidewalk >= 0.0
                && s.depth > 0.0
                && s.height[0] > 0.0
                && s.height[1] >= s.height[0];
            if !ok {
                return Err(format!(
                    "districts.squares « {} » : tailles invalides",
                    s.name
                ));
            }
        }
        for a in &self.avenues {
            let ok = a.points.len() >= 2
                && a.roadway > 0.0
                && a.sidewalk >= 0.0
                && a.depth > 0.0
                && a.height[0] > 0.0
                && a.height[1] >= a.height[0]
                && a.cross_every >= 0.0;
            if !ok {
                return Err(format!(
                    "districts.avenues « {} » : au moins 2 points et tailles positives",
                    a.name
                ));
            }
            for s in &a.sides {
                let kinds = ["garden", "open", "buildings"];
                let sides = ["left", "right", "both", ""];
                if !kinds.contains(&s.kind.as_str())
                    || !sides.contains(&s.side.as_str())
                    || s.depth < 0.0
                {
                    return Err(format!(
                        "districts.avenues « {} » : tronçon {}–{} inconnu ({} / {})",
                        a.name, s.from, s.to, s.kind, s.side
                    ));
                }
            }
        }
        for b in &self.blocks {
            if b.points.len() < 2 || b.width <= 0.0 || b.height <= 0.0 || b.roof < 0.0 {
                return Err(format!(
                    "districts.blocks « {} » : tailles invalides",
                    b.name
                ));
            }
        }
        for b in &self.bridges {
            if b.width <= 0.0 || dist(b.from, b.to) < 1.0 || b.arches == 0 {
                return Err(format!(
                    "districts.bridges « {} » : tailles invalides",
                    b.name
                ));
            }
        }
        Ok(())
    }

    fn square_at(&self, p: [f32; 2]) -> Option<(usize, &Square)> {
        self.squares
            .iter()
            .enumerate()
            .find(|(_, s)| dist(s.center, p) < 1.0)
    }
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn lerp(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn add(a: [f32; 2], d: [f32; 2], k: f32) -> [f32; 2] {
    [a[0] + d[0] * k, a[1] + d[1] * k]
}

/// Direction unitaire de `a` vers `b`.
fn unit(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    let l = dist(a, b).max(1e-6);
    [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
}

/// Normale « à gauche » d'une direction, vue de dessus (X est, Z sud) : tourner de −90°.
fn left_of(d: [f32; 2]) -> [f32; 2] {
    [d[1], -d[0]]
}

fn polar(c: [f32; 2], r: f32, a: f32) -> [f32; 2] {
    [c[0] + r * a.cos(), c[1] + r * a.sin()]
}

fn ccw(mut ring: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    if !is_ccw_from_above(&ring) {
        ring.reverse();
    }
    ring
}

/// Quadrilatère d'une bande le long de `a → b`, entre les décalages `o0` et `o1` à gauche
/// (négatifs : à droite), de `s0` à `s1` m depuis `a`.
fn band(a: [f32; 2], b: [f32; 2], s0: f32, s1: f32, o0: f32, o1: f32) -> Vec<[f32; 2]> {
    let d = unit(a, b);
    let n = left_of(d);
    let p = |s: f32, o: f32| add(add(a, d, s), n, o);
    ccw(vec![p(s0, o0), p(s1, o0), p(s1, o1), p(s0, o1)])
}

/// Bande de `2 × half` m autour d'une polyligne, joints en onglet : un seul anneau.
fn strip(points: &[[f32; 2]], half: f32) -> Vec<[f32; 2]> {
    let n = points.len();
    let offset = |i: usize, side: f32| {
        let d_in = if i > 0 {
            unit(points[i - 1], points[i])
        } else {
            unit(points[0], points[1])
        };
        let d_out = if i + 1 < n {
            unit(points[i], points[i + 1])
        } else {
            d_in
        };
        let (a, b) = (left_of(d_in), left_of(d_out));
        let m = [a[0] + b[0], a[1] + b[1]];
        let len = m[0].hypot(m[1]).max(1e-6);
        let m = [m[0] / len, m[1] / len];
        // Onglet : la demi-largeur divisée par le cosinus du demi-angle (borné).
        let k = half / (m[0] * a[0] + m[1] * a[1]).max(0.5);
        add(points[i], m, side * k)
    };
    let mut ring: Vec<_> = (0..n).map(|i| offset(i, 1.0)).collect();
    ring.extend((0..n).rev().map(|i| offset(i, -1.0)));
    ccw(ring)
}

/// Couronne de `r0` à `r1` autour de `c`, entre les angles `a0` et `a1` (radians, `a1 > a0`).
fn sector(c: [f32; 2], r0: f32, r1: f32, a0: f32, a1: f32) -> Vec<[f32; 2]> {
    let n = ((a1 - a0) / ARC_STEP).ceil().max(1.0) as usize;
    let at = |i: usize| a0 + (a1 - a0) * i as f32 / n as f32;
    let mut ring: Vec<_> = (0..=n).map(|i| polar(c, r1, at(i))).collect();
    ring.extend((0..=n).rev().map(|i| polar(c, r0, at(i))));
    ccw(ring)
}

fn disc(c: [f32; 2], r: f32) -> Vec<[f32; 2]> {
    let n = (TAU / ARC_STEP).ceil() as usize;
    ccw((0..n)
        .map(|i| polar(c, r, TAU * i as f32 / n as f32))
        .collect())
}

/// Angle ramené dans `[0, 2π)`.
fn wrap(a: f32) -> f32 {
    a.rem_euclid(TAU)
}

/// Arcs libres d'un cercle, entre des arcs bloqués `(début, fin)` (radians, `fin > début`, qui
/// peuvent se chevaucher ou passer par 0). Sans arc bloqué : tout le cercle.
pub fn free_arcs(blocked: &[(f32, f32)]) -> Vec<(f32, f32)> {
    if blocked.is_empty() {
        return vec![(0.0, TAU)];
    }
    let mut arcs: Vec<(f32, f32)> = blocked
        .iter()
        .map(|&(a, b)| {
            let a0 = wrap(a);
            (a0, a0 + (b - a).clamp(0.0, TAU))
        })
        .collect();
    arcs.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut merged: Vec<(f32, f32)> = Vec::new();
    for (a, b) in arcs {
        match merged.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => merged.push((a, b)),
        }
    }
    // Le dernier arc peut déborder au-delà de 2π sur les premiers.
    while merged.len() > 1 && merged[merged.len() - 1].1 >= merged[0].0 + TAU {
        let first = merged.remove(0);
        let last = merged.last_mut().expect("arc");
        last.1 = last.1.max(first.1 + TAU);
    }
    let m = merged.len();
    (0..m)
        .filter_map(|i| {
            let start = merged[i].1;
            let end = if i + 1 < m {
                merged[i + 1].0
            } else {
                merged[0].0 + TAU
            };
            (end - start > 1e-3).then_some((start, end))
        })
        .collect()
}

fn bbox(ring: &[[f32; 2]]) -> ([f32; 2], [f32; 2]) {
    ring.iter()
        .fold(([f32::MAX; 2], [f32::MIN; 2]), |(lo, hi), p| {
            (
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            )
        })
}

/// Point dans un anneau (parité des croisements).
pub fn inside(ring: &[[f32; 2]], p: [f32; 2]) -> bool {
    let mut c = false;
    let n = ring.len();
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + n - 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            c = !c;
        }
    }
    c
}

/// Fabrique d'identifiants : nœuds et routes inventés.
struct Ids(u64);

impl Ids {
    fn next(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }
}

/// Raccord d'une place : le nœud de l'anneau où arrive une avenue.
struct Junction {
    angle: f32,
    node: u64,
    half_open: f32,
}

/// Rive bâtie ou plantée, pour placer l'horizon derrière : point de départ, direction le long
/// de la rive, direction vers l'extérieur, longueur.
#[derive(Debug, Clone, Copy)]
struct Front {
    at: [f32; 2],
    along: [f32; 2],
    out: [f32; 2],
    len: f32,
}

/// Tout ce qu'on accumule en construisant.
struct Builder<'a> {
    p: &'a DistrictsProfile,
    ids: Ids,
    rng: XorShift64,
    junctions: Vec<Vec<Junction>>,
    fronts: Vec<Front>,
    out: District,
}

impl Builder<'_> {
    fn building(&mut self, outer: Vec<[f32; 2]>, h: [f32; 2]) {
        let wall = h[0] + (h[1] - h[0]) * self.rng.next_f32();
        let roof = ROOF_H[0] + (ROOF_H[1] - ROOF_H[0]) * self.rng.next_f32();
        self.push_building(outer, wall, roof);
    }

    fn push_building(&mut self, outer: Vec<[f32; 2]>, wall_h: f32, roof_h: f32) {
        let id = format!("district-{}", self.out.buildings.len());
        self.out.buildings.push(Building {
            id,
            outer,
            holes: vec![],
            wall_h,
            roof_h,
        });
    }

    fn plaza(&mut self, outer: Vec<[f32; 2]>) {
        self.out.plazas.push(Area {
            outer,
            holes: vec![],
        });
    }
}

/// Construit les quartiers, avenues dans l'ordre du profil. `roads` : les routes existantes, pour
/// s'y raccorder ; `keep_out` :
/// rectangle où les données ont déjà des bâtiments d'horizon (on n'en ajoute pas dedans).
pub fn build(
    p: &DistrictsProfile,
    roads: &[Road],
    keep_out: Option<&Rect>,
) -> Result<District, String> {
    p.validate()?;
    let mut b = Builder {
        p,
        ids: Ids(FIRST_ID),
        rng: XorShift64::new(p.seed.wrapping_add(0x51ED)),
        junctions: p.squares.iter().map(|_| Vec::new()).collect(),
        fronts: Vec::new(),
        out: District::default(),
    };
    for a in &p.avenues {
        avenue(&mut b, a, roads);
    }
    for (i, s) in p.squares.iter().enumerate() {
        square(&mut b, i, s);
    }
    for k in &p.blocks {
        let ring = strip(&k.points, k.width / 2.0);
        b.out
            .footprint
            .push(strip(&k.points, k.width / 2.0 + FOOTPRINT_MARGIN));
        b.push_building(ring, k.height, k.roof);
    }
    for g in &p.bridges {
        b.out.decks.push(g.deck());
    }
    // Pas d'arbre dans un bâtiment (les grands bâtiments sont posés dans les jardins).
    let boxes: Vec<_> = b.out.buildings.iter().map(|x| bbox(&x.outer)).collect();
    let buildings = &b.out.buildings;
    b.out.trees.retain(|t| {
        !buildings.iter().zip(&boxes).any(|(x, (lo, hi))| {
            t[0] >= lo[0] - 3.0
                && t[0] <= hi[0] + 3.0
                && t[1] >= lo[1] - 3.0
                && t[1] <= hi[1] + 3.0
                && (inside(&x.outer, *t) || x.outer.iter().any(|q| dist(*q, *t) < 3.0))
        })
    });
    let mut horizon = Vec::new();
    horizon_boxes(&b.fronts, &b.out, keep_out, &mut b.rng, &mut horizon);
    b.out.horizon = horizon;
    Ok(b.out)
}

/// Distance du centre d'une place à l'avant de ses immeubles.
fn square_front(s: &Square) -> f32 {
    s.island + s.ring + s.sidewalk
}

/// Nœud d'un bout d'avenue : sur une place (coupé à l'anneau, nœud partagé), sur une rue
/// existante (nœud partagé), ou libre.
fn end_node(
    b: &mut Builder,
    a: &Avenue,
    at_start: bool,
    roads: &[Road],
) -> (Option<u64>, [f32; 2]) {
    let n = a.points.len();
    let (i, j) = if at_start { (0, 1) } else { (n - 1, n - 2) };
    let tip = a.points[i];
    if let Some((k, s)) = b.p.square_at(tip) {
        let d = unit(tip, a.points[j]);
        let point = add(tip, d, s.island + s.ring / 2.0);
        let node = b.ids.next();
        let half = ((a.roadway / 2.0 + a.sidewalk) / square_front(s))
            .clamp(0.0, 0.99)
            .asin();
        b.junctions[k].push(Junction {
            angle: wrap(d[1].atan2(d[0])),
            node,
            half_open: half,
        });
        return (Some(node), point);
    }
    // Rues de la ville, puis avenues déjà tracées (une avenue en prolonge une autre).
    let near = roads
        .iter()
        .chain(&b.out.roads)
        .flat_map(|r| r.nodes.iter().zip(&r.points))
        .map(|(id, q)| (*id, *q, dist(*q, tip)))
        .filter(|x| x.2 < SNAP)
        .min_by(|x, y| x.2.total_cmp(&y.2));
    let Some((id, q, _)) = near else {
        return (None, tip);
    };
    // Rue de la ville raccordée : elle mène au quartier, la zone jouable la suit aussi.
    if let Some(r) = roads.iter().find(|r| r.nodes.contains(&id)) {
        let half = r.width / 2.0 + LINK_SIDE;
        for w in r.points.windows(2) {
            let len = dist(w[0], w[1]);
            b.out
                .shapes
                .push(band(w[0], w[1], -half, len + half, -half, half));
        }
    }
    (Some(id), q)
}

fn avenue(b: &mut Builder, a: &Avenue, roads: &[Road]) {
    let n = a.points.len();
    let (first, start) = end_node(b, a, true, roads);
    let (last, end) = end_node(b, a, false, roads);
    let mut pts = a.points.clone();
    pts[0] = start;
    pts[n - 1] = end;

    // Route : le tracé recoupé tous les `STEP` m, nœuds de bout partagés.
    let mut points = vec![pts[0]];
    for w in pts.windows(2) {
        let k = (dist(w[0], w[1]) / STEP).ceil().max(1.0) as usize;
        points.extend((1..=k).map(|i| lerp(w[0], w[1], i as f32 / k as f32)));
    }
    let mut nodes: Vec<u64> = points.iter().map(|_| b.ids.next()).collect();
    if let Some(f) = first {
        nodes[0] = f;
    }
    if let Some(l) = last {
        nodes[points.len() - 1] = l;
    }
    let id = b.ids.next();
    b.out.roads.push(Road {
        id,
        nodes,
        points,
        class: "primary".into(),
        name: Some(a.name.clone()),
        oneway: false,
        width: a.roadway,
    });

    // Rives, segment par segment ; `walked` : longueur parcourue depuis le début du tracé.
    let front = a.roadway / 2.0 + a.sidewalk;
    let clear = |tip: [f32; 2]| {
        b.p.square_at(tip)
            .map_or(0.0, |(_, s)| square_front(s) + 2.0)
    };
    let (start_clear, end_clear) = (clear(a.points[0]), clear(a.points[n - 1]));
    let total: f32 = a.points.windows(2).map(|w| dist(w[0], w[1])).sum();
    let reach = a
        .sides
        .iter()
        .map(|s| s.depth)
        .fold(a.depth * (1.0 + CLOSE_DEPTH), f32::max);
    // Les places des deux bouts, vues depuis chaque rive.
    let corners = |side: f32| -> Vec<Corner> {
        let ends = [
            (a.points[0], a.points[1], 0.0, side),
            (a.points[n - 1], a.points[n - 2], total, -side),
        ];
        ends.into_iter()
            .filter_map(|(tip, next, from, left)| {
                let (_, s) = b.p.square_at(tip)?;
                let dir = if from > 0.0 { -1.0 } else { 1.0 };
                let slope = corner_angle(s, unit(tip, next), left, front).tan();
                Some(Corner { from, dir, slope })
            })
            .collect()
    };
    let corners = [corners(1.0), corners(-1.0)];
    let mut walked = 0.0;
    for w in a.points.windows(2) {
        let (sa, sb) = (w[0], w[1]);
        let len = dist(sa, sb);
        let s0 = (start_clear - walked).max(0.0);
        let s1 = len.min(total - end_clear - walked);
        if s1 > s0 {
            // Sol pavé d'une façade à l'autre (la chaussée est dessinée par-dessus).
            b.plaza(band(sa, sb, s0, s1, -front, front));
            for (side, corners) in [1.0f32, -1.0].into_iter().zip(&corners) {
                let seg = Segment {
                    a: sa,
                    b: sb,
                    walked,
                    side,
                };
                rive(b, a, &seg, (s0, s1), corners);
                trees(b, a, &seg, s0, s1);
            }
        }
        // La zone jouable couvre toute l'avenue, jusqu'aux places.
        b.out
            .shapes
            .push(band(sa, sb, -front, len + front, -front - 2.0, front + 2.0));
        let r = front + reach + FOOTPRINT_MARGIN;
        b.out.footprint.push(band(sa, sb, -2.0, len + 2.0, -r, r));
        walked += len;
    }
    b.out.neighborhoods.push(Neighborhood {
        name: a.name.clone(),
        pos: lerp(a.points[0], a.points[n - 1], 0.5),
        boundary: strip(&a.points, front),
    });
}

/// Une place au bout d'une avenue : le bord de sa couronne d'immeubles (ou d'une de ses percées) part
/// de son centre et s'écarte de l'avenue. Les immeubles de rive s'arrêtent à cette ligne : ils se
/// touchent sans se recouvrir, et sans laisser de trou entre les façades.
struct Corner {
    /// Centre de la place (m depuis le début du tracé), et sens où part l'avenue (±1).
    from: f32,
    dir: f32,
    /// Écart à l'axe par mètre parcouru.
    slope: f32,
}

impl Corner {
    /// De combien (m) le point `[parcouru, écart à l'axe]` est du côté de l'avenue.
    fn room(&self, p: [f32; 2]) -> f32 {
        (p[0] - self.from) * self.dir * self.slope - p[1]
    }

    /// La part du polygone convexe `ring` qui est du côté de l'avenue.
    fn cut(&self, ring: &[[f32; 2]]) -> Vec<[f32; 2]> {
        let mut kept = Vec::with_capacity(ring.len() + 1);
        for i in 0..ring.len() {
            let (p, q) = (ring[i], ring[(i + 1) % ring.len()]);
            let (dp, dq) = (self.room(p), self.room(q));
            if dp >= 0.0 {
                kept.push(p);
            }
            if (dp > 0.0 && dq < 0.0) || (dp < 0.0 && dq > 0.0) {
                kept.push(lerp(p, q, dp / (dp - dq)));
            }
        }
        kept
    }
}

/// Angle (rad) entre l'avenue partie de la place `s` dans la direction `along` et le premier
/// immeuble de la place du côté `side` (1 : à gauche) : la couronne, ouverte de `front` m, ou une
/// percée plus proche.
fn corner_angle(s: &Square, along: [f32; 2], side: f32, front: f32) -> f32 {
    let axis = along[1].atan2(along[0]);
    let crown = (front / square_front(s)).clamp(0.0, 0.99).asin();
    s.vistas
        .iter()
        .filter_map(|v| {
            // À gauche, les angles décroissent (X est, Z sud).
            let off = wrap((axis - v[0].to_radians()) * side);
            (off < PI).then_some(off - vista_half(s, v) - VISTA_LAP)
        })
        .fold(crown, f32::min)
}

/// Demi-angle (rad) d'une percée de place.
fn vista_half(s: &Square, v: &[f32; 2]) -> f32 {
    ((v[1] / 2.0) / square_front(s)).clamp(0.0, 0.99).asin()
}

/// Un côté d'un segment d'avenue.
struct Segment {
    a: [f32; 2],
    b: [f32; 2],
    /// Longueur du tracé avant `a`.
    walked: f32,
    /// 1 = gauche, −1 = droite.
    side: f32,
}

impl Segment {
    fn band(&self, s0: f32, s1: f32, o0: f32, o1: f32) -> Vec<[f32; 2]> {
        band(self.a, self.b, s0, s1, self.side * o0, self.side * o1)
    }

    /// Emprise d'un immeuble de `s.0` à `s.1` le long de la rive et de `o.0` à `o.1` en profondeur,
    /// sans ce qui est déjà bâti par une place. `None` s'il n'en reste presque rien.
    fn lot(&self, s: (f32, f32), o: (f32, f32), corners: &[Corner]) -> Option<Vec<[f32; 2]>> {
        let (s0, s1) = (self.walked + s.0, self.walked + s.1);
        let whole = vec![[s0, o.0], [s1, o.0], [s1, o.1], [s0, o.1]];
        let ring: Vec<[f32; 2]> = corners
            .iter()
            .fold(whole, |lot, c| c.cut(&lot))
            .into_iter()
            .map(|p| self.at(p[0] - self.walked, p[1]))
            .collect();
        (signed_area_xz(&ring).abs() > MIN_LOT_AREA).then(|| ccw(ring))
    }

    fn at(&self, s: f32, o: f32) -> [f32; 2] {
        let d = unit(self.a, self.b);
        add(add(self.a, d, s), left_of(d), self.side * o)
    }

    fn out(&self) -> [f32; 2] {
        let n = left_of(unit(self.a, self.b));
        [n[0] * self.side, n[1] * self.side]
    }
}

/// Nature et profondeur de la rive à `s` m du début du segment.
fn side_kind(a: &Avenue, seg: &Segment, s: f32) -> (&'static str, f32) {
    let wanted = if seg.side > 0.0 { "left" } else { "right" };
    let at = seg.walked + s;
    let here = |t: &&Side| {
        (t.from..t.to).contains(&at) && (matches!(t.side.as_str(), "both" | "") || t.side == wanted)
    };
    a.sides
        .iter()
        .rev()
        .find(here)
        .map_or(("buildings", a.depth), |t| {
            let depth = if t.depth > 0.0 { t.depth } else { a.depth };
            match t.kind.as_str() {
                "garden" => ("garden", depth),
                "open" => ("open", depth),
                _ => ("buildings", a.depth),
            }
        })
}

/// Immeubles, percées, jardins et esplanades d'un côté d'un segment d'avenue, de `s0` à `s1` ; les
/// immeubles s'arrêtent à ceux des places (`corners`).
fn rive(b: &mut Builder, a: &Avenue, seg: &Segment, (s0, s1): (f32, f32), corners: &[Corner]) {
    let front = a.roadway / 2.0 + a.sidewalk;
    let back = front + a.depth;
    let open = front + a.depth * CROSS_OPEN;
    let mut s = s0;
    let mut next_cross = if a.cross_every > 0.0 {
        s0 + a.cross_every * (0.5 + 0.5 * b.rng.next_f32())
    } else {
        f32::MAX
    };
    while s < s1 - 1.0 {
        let (kind, depth) = side_kind(a, seg, s);
        if kind != "buildings" {
            // Jusqu'au prochain changement de nature ou de profondeur (pas de 1 m).
            let mut e = s;
            while e < s1 && side_kind(a, seg, e) == (kind, depth) {
                e += 1.0;
            }
            let e = e.min(s1);
            let ring = seg.band(s, e, front, front + depth);
            if kind == "garden" {
                garden(&ring, &mut b.rng, &mut b.out.trees);
                b.out.green.push(Area {
                    outer: ring,
                    holes: vec![],
                });
                b.fronts.push(Front {
                    at: seg.at(s, front + depth),
                    along: unit(seg.a, seg.b),
                    out: seg.out(),
                    len: e - s,
                });
            } else {
                b.plaza(ring);
            }
            // Avec un recouvrement : deux bandes bord à bord laisseraient dans le contour une fente
            // sans épaisseur, donc un mur invisible.
            b.out
                .shapes
                .push(seg.band(s - 0.5, e + 0.5, 0.0, front + depth));
            s = e;
            continue;
        }
        if s + CROSS_W / 2.0 >= next_cross {
            // Rue transversale : sol pavé, puis un immeuble qui ferme la vue.
            let (c0, c1) = (s, (s + CROSS_W).min(s1));
            b.plaza(seg.band(c0, c1, front, open + 1.0));
            let deep = (open, back + a.depth * CLOSE_DEPTH);
            if let Some(ring) = seg.lot((c0 - 1.0, c1 + 1.0), deep, corners) {
                b.building(ring, a.height);
            }
            b.out.shapes.push(seg.band(c0 - 0.5, c1 + 0.5, 0.0, open));
            s = c1;
            next_cross = s + a.cross_every * (0.8 + 0.4 * b.rng.next_f32());
            continue;
        }
        let w = LOT_W[0] + (LOT_W[1] - LOT_W[0]) * b.rng.next_f32();
        let mut e = (s + w).min(s1).min(next_cross - CROSS_W / 2.0);
        // Pas de lot trop étroit en bout de rive : on l'agrandit jusqu'au bout.
        if s1 - e < LOT_W[0] * 0.6 {
            e = s1;
        }
        // Le lot s'arrête au prochain jardin ou à la prochaine esplanade.
        let mut f = s + 1.0;
        while f < e && side_kind(a, seg, f).0 == "buildings" {
            f += 1.0;
        }
        let e = f.min(e).max(s + 1.0);
        if e - s >= 4.0 {
            if let Some(ring) = seg.lot((s, e), (front, back), corners) {
                b.building(ring, a.height);
            }
            b.fronts.push(Front {
                at: seg.at(s, back + a.depth * CLOSE_DEPTH),
                along: unit(seg.a, seg.b),
                out: seg.out(),
                len: e - s,
            });
        }
        s = e;
    }
}

/// Arbres d'alignement sur le trottoir, hors des esplanades.
fn trees(b: &mut Builder, a: &Avenue, seg: &Segment, s0: f32, s1: f32) {
    if a.tree_rows == 0 || a.sidewalk < TREE_SETBACK * 2.0 {
        return;
    }
    let usable = a.sidewalk - 2.0 * TREE_SETBACK;
    for row in 0..a.tree_rows {
        let share = if a.tree_rows > 1 {
            row as f32 / (a.tree_rows - 1) as f32
        } else {
            0.0
        };
        let off = a.roadway / 2.0 + TREE_SETBACK + usable * share;
        let mut s = s0 + TREE_STEP / 2.0;
        while s < s1 {
            if side_kind(a, seg, s).0 != "open" {
                b.out.trees.push(seg.at(s, off));
            }
            s += TREE_STEP;
        }
    }
}

/// Arbres d'un jardin : une maille jitterée dans le quadrilatère.
fn garden(ring: &[[f32; 2]], rng: &mut XorShift64, trees: &mut Vec<[f32; 2]>) {
    let (lo, hi) = bbox(ring);
    let mut z = lo[1] + GARDEN_TREE_STEP / 2.0;
    while z < hi[1] {
        let mut x = lo[0] + GARDEN_TREE_STEP / 2.0;
        while x < hi[0] {
            let j = GARDEN_TREE_STEP * 0.35;
            let p = [
                x + (rng.next_f32() - 0.5) * j,
                z + (rng.next_f32() - 0.5) * j,
            ];
            if inside(ring, p) && rng.chance(GARDEN_TREE_SHARE) {
                trees.push(p);
            }
            x += GARDEN_TREE_STEP;
        }
        z += GARDEN_TREE_STEP;
    }
}

/// Place ronde : anneau à sens unique (arcs entre les raccords), îlot, couronne d'immeubles.
fn square(b: &mut Builder, index: usize, s: &Square) {
    let c = s.center;
    let rc = s.island + s.ring / 2.0;
    let front = square_front(s);
    let back = front + s.depth;
    let mut junctions = std::mem::take(&mut b.junctions[index]);
    // Anneau : sans avenue, un seul nœud fermant la boucle.
    if junctions.is_empty() {
        junctions.push(Junction {
            angle: 0.0,
            node: b.ids.next(),
            half_open: 0.0,
        });
    }
    junctions.sort_by(|x, y| x.angle.total_cmp(&y.angle));
    let k = junctions.len();
    for i in 0..k {
        // Sens giratoire vu de dessus (anti-horaire) : angles décroissants en `[x, z]`.
        let (from, to) = (&junctions[(i + 1) % k], &junctions[i]);
        let mut a1 = from.angle;
        let a0 = to.angle;
        if a1 <= a0 {
            a1 += TAU;
        }
        let steps = ((a1 - a0) / ARC_STEP).ceil().max(2.0) as usize;
        let points: Vec<[f32; 2]> = (0..=steps)
            .map(|j| polar(c, rc, a1 - (a1 - a0) * j as f32 / steps as f32))
            .collect();
        let mut nodes: Vec<u64> = points.iter().map(|_| b.ids.next()).collect();
        nodes[0] = from.node;
        nodes[steps] = to.node;
        let id = b.ids.next();
        b.out.roads.push(Road {
            id,
            nodes,
            points,
            class: "primary".into(),
            name: Some(s.name.clone()),
            oneway: true,
            width: s.ring,
        });
    }
    b.plaza(disc(c, front + 1.0));

    // Couronne : ouverte aux avenues, aux vues fermées et aux esplanades.
    let mut blocked: Vec<(f32, f32)> = junctions
        .iter()
        .filter(|j| j.half_open > 0.0)
        .map(|j| (j.angle - j.half_open, j.angle + j.half_open))
        .collect();
    let open = front + s.depth * CROSS_OPEN;
    for v in &s.vistas {
        let half = vista_half(s, v);
        let dir = v[0].to_radians();
        blocked.push((dir - half, dir + half));
        // Vue fermée : sol pavé, puis un immeuble au fond de la percée.
        b.plaza(sector(c, front - 1.0, open + 1.0, dir - half, dir + half));
        let ring = sector(
            c,
            open,
            back + s.depth * CLOSE_DEPTH,
            dir - half - VISTA_LAP,
            dir + half + VISTA_LAP,
        );
        b.building(ring, s.height);
    }
    for o in &s.open {
        let (a0, a1) = (o[0].to_radians(), o[1].to_radians());
        let a1 = if a1 <= a0 { a1 + TAU } else { a1 };
        blocked.push((a0, a1));
        b.plaza(sector(c, front - 1.0, back, a0, a1));
    }
    for (start, end) in free_arcs(&blocked) {
        let lots = (((end - start) * front) / SQUARE_LOT).round().max(1.0) as usize;
        for l in 0..lots {
            let a0 = start + (end - start) * l as f32 / lots as f32;
            let a1 = start + (end - start) * (l + 1) as f32 / lots as f32;
            b.building(sector(c, front, back, a0, a1), s.height);
            // L'horizon derrière la couronne : un front droit par lot.
            let (p0, p1) = (polar(c, back, a0), polar(c, back, a1));
            let mid = (a0 + a1) / 2.0;
            b.fronts.push(Front {
                at: p0,
                along: unit(p0, p1),
                out: [mid.cos(), mid.sin()],
                len: dist(p0, p1),
            });
        }
    }
    b.out.shapes.push(disc(c, open + 2.0));
    b.out
        .footprint
        .push(disc(c, back + s.depth * CLOSE_DEPTH + FOOTPRINT_MARGIN));
    b.out.neighborhoods.push(Neighborhood {
        name: s.name.clone(),
        pos: c,
        boundary: disc(c, front),
    });
}

/// Bâtiments d'horizon derrière les rives : une ville basse, à distance, qui comble le vide.
fn horizon_boxes(
    fronts: &[Front],
    d: &District,
    keep_out: Option<&Rect>,
    rng: &mut XorShift64,
    boxes: &mut Vec<HorizonBox>,
) {
    let size = HORIZON_CELL - HORIZON_STREET;
    let corners = [[1.0, 1.0], [-1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]];
    for f in fronts {
        let yaw = f.along[0].atan2(f.along[1]);
        let mut u = HORIZON_CELL / 2.0;
        while u < f.len + HORIZON_CELL / 2.0 {
            let mut v = 6.0 + HORIZON_CELL / 2.0;
            while v < HORIZON_BAND {
                let c = add(add(f.at, f.along, u.min(f.len)), f.out, v);
                let near = |r: &Vec<[f32; 2]>| {
                    inside(r, c) || corners.iter().any(|k| inside(r, add(c, *k, size * 0.6)))
                };
                let blocked = d.shapes.iter().any(near)
                    || d.buildings.iter().any(|x| near(&x.outer))
                    || keep_out.is_some_and(|k| k.contains(c))
                    || boxes.iter().any(|x| dist(x.center, c) < HORIZON_CELL * 0.8);
                if !blocked && rng.chance(0.85) {
                    boxes.push(HorizonBox {
                        center: c,
                        size: [size * (0.8 + 0.2 * rng.next_f32()), size],
                        yaw,
                        height: HORIZON_H[0] + (HORIZON_H[1] - HORIZON_H[0]) * rng.next_f32(),
                    });
                }
                v += HORIZON_CELL;
            }
            u += HORIZON_CELL;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn city_road() -> Road {
        Road {
            id: 1,
            nodes: vec![10, 11],
            points: vec![[0.0, 0.0], [100.0, 0.0]],
            class: "primary".into(),
            name: None,
            oneway: false,
            width: 12.0,
        }
    }

    fn profile() -> DistrictsProfile {
        DistrictsProfile {
            seed: 3,
            squares: vec![Square {
                name: "Place".into(),
                center: [-900.0, 0.0],
                island: 40.0,
                ring: 30.0,
                sidewalk: 10.0,
                depth: 30.0,
                height: [18.0, 22.0],
                vistas: vec![[90.0, 20.0]],
                open: vec![[300.0, 330.0]],
            }],
            avenues: vec![
                Avenue {
                    name: "Grande avenue".into(),
                    points: vec![[0.0, 0.0], [-900.0, 0.0]],
                    roadway: 24.0,
                    sidewalk: 20.0,
                    tree_rows: 2,
                    depth: 30.0,
                    height: [18.0, 24.0],
                    cross_every: 120.0,
                    sides: vec![
                        Side {
                            from: 0.0,
                            to: 250.0,
                            kind: "garden".into(),
                            side: "both".into(),
                            depth: 60.0,
                        },
                        Side {
                            from: 400.0,
                            to: 460.0,
                            kind: "open".into(),
                            side: "left".into(),
                            depth: 0.0,
                        },
                    ],
                },
                Avenue {
                    name: "Avenue ouest".into(),
                    points: vec![[-900.0, 0.0], [-1300.0, -100.0]],
                    roadway: 20.0,
                    sidewalk: 8.0,
                    tree_rows: 1,
                    depth: 25.0,
                    height: [16.0, 20.0],
                    cross_every: 0.0,
                    sides: vec![],
                },
            ],
            blocks: vec![Block {
                name: "Palais".into(),
                points: vec![[-100.0, 60.0], [-150.0, 70.0], [-200.0, 60.0]],
                width: 16.0,
                height: 20.0,
                roof: 0.0,
            }],
            bridges: vec![Bridge {
                name: "Pont".into(),
                from: [-1100.0, -50.0],
                to: [-1200.0, -75.0],
                width: 30.0,
                arches: 5,
            }],
        }
    }

    fn built() -> District {
        build(&profile(), &[city_road()], None).expect("quartiers")
    }

    fn center(ring: &[[f32; 2]]) -> [f32; 2] {
        let n = ring.len() as f32;
        let s = ring
            .iter()
            .fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
        [s[0] / n, s[1] / n]
    }

    fn is_palais(b: &Building) -> bool {
        b.wall_h == 20.0 && b.roof_h == 0.0
    }

    #[test]
    fn avenues_join_the_city_and_the_square_ring() {
        let d = built();
        let main = d
            .roads
            .iter()
            .find(|r| r.name.as_deref() == Some("Grande avenue"))
            .expect("avenue");
        assert_eq!(main.nodes[0], 10, "raccord au nœud de la rue existante");
        let ring: Vec<&Road> = d
            .roads
            .iter()
            .filter(|r| r.name.as_deref() == Some("Place"))
            .collect();
        assert_eq!(ring.len(), 2, "deux arcs entre les deux raccords");
        assert!(ring.iter().all(|r| r.oneway));
        let end = *main.nodes.last().expect("nœud");
        let touches = |r: &&&Road| r.nodes[0] == end || r.nodes.last() == Some(&end);
        assert_eq!(ring.iter().filter(touches).count(), 2);
        // Le bout de l'avenue est sur l'anneau (rayon îlot + demi-chaussée).
        let tip = *main.points.last().expect("point");
        assert!((dist(tip, [-900.0, 0.0]) - 55.0).abs() < 0.01);
        // Points recoupés : pas plus de 25 m entre deux.
        assert!(
            main.points
                .windows(2)
                .all(|w| dist(w[0], w[1]) <= STEP + 0.01)
        );
    }

    #[test]
    fn ring_turns_anticlockwise_seen_from_above() {
        let d = built();
        for r in d
            .roads
            .iter()
            .filter(|r| r.name.as_deref() == Some("Place"))
        {
            let c = [-900.0, 0.0];
            let a = |p: [f32; 2]| (p[1] - c[1]).atan2(p[0] - c[0]);
            let step = wrap(a(r.points[1]) - a(r.points[0]) + PI) - PI;
            assert!(
                step < 0.0,
                "angles décroissants en [x, z] : anti-horaire vu de dessus"
            );
        }
    }

    #[test]
    fn frontage_has_buildings_gardens_and_clear_roadway() {
        let d = built();
        assert!(d.buildings.len() > 40, "{}", d.buildings.len());
        for b in &d.buildings {
            assert!(
                is_ccw_from_above(&b.outer),
                "{} : anti-horaire vu de dessus",
                b.id
            );
            // Aucun immeuble sur la chaussée ni sur le trottoir de la grande avenue.
            let c = center(&b.outer);
            if c[0] > -840.0 && c[0] < -10.0 {
                assert!(
                    c[1].abs() > 12.0 + 20.0,
                    "{} trop près de l'axe : {c:?}",
                    b.id
                );
            }
        }
        // Jardins de 60 m sur les 250 premiers mètres, des deux côtés, avec des arbres.
        assert!(d.green.len() >= 2);
        let in_garden = d
            .trees
            .iter()
            .filter(|t| t[0] > -250.0 && t[1].abs() > 32.0)
            .count();
        assert!(in_garden > 60, "{in_garden}");
        assert!(d.trees.iter().any(|t| t[1].abs() > 80.0 && t[0] > -250.0));
        // Aucun immeuble de rive dans les jardins (hors grand bâtiment posé à la main).
        let rives = d.buildings.iter().filter(|b| !is_palais(b));
        assert!(
            rives
                .flat_map(|b| &b.outer)
                .all(|p| p[0] < -245.0 || p[0] > 0.5)
        );
        // Rangées d'arbres sur les trottoirs.
        let rows = d
            .trees
            .iter()
            .filter(|t| (t[1].abs() - 15.0).abs() < 0.1)
            .count();
        assert!(rows > 100, "{rows}");
        // Esplanade à gauche (vers l'ouest, la gauche est au sud : z > 0) de 400 à 460 m.
        let left_open = |p: &[f32; 2]| p[0] < -405.0 && p[0] > -455.0 && p[1] > 15.0;
        assert!(!d.trees.iter().any(left_open));
        assert!(!d.buildings.iter().any(|b| left_open(&center(&b.outer))));
        // Les rives ne reprennent pas la place de la couronne d'une place : aucun immeuble n'a son
        // milieu dans un autre.
        for (i, a) in d.buildings.iter().enumerate() {
            for b in d.buildings.iter().skip(i + 1) {
                let (ca, cb) = (center(&a.outer), center(&b.outer));
                assert!(
                    !inside(&b.outer, ca) && !inside(&a.outer, cb),
                    "{} et {} : {ca:?} {cb:?}",
                    a.id,
                    b.id
                );
            }
        }
        // Et ils ne laissent pas de trou : juste derrière la ligne des façades de l'avenue ouest,
        // tout est bâti dès la place.
        let (c, along) = ([-900.0, 0.0], unit([-900.0, 0.0], [-1300.0, -100.0]));
        for side in [1.0, -1.0] {
            for i in 1..200 {
                let at = add(c, along, 82.0 + 0.5 * i as f32);
                let p = add(at, left_of(along), side * (10.0 + 8.0 + 1.0));
                assert!(
                    d.buildings.iter().any(|b| inside(&b.outer, p)),
                    "trou en {p:?}"
                );
            }
        }
        // Mais des immeubles en face.
        assert!(d.buildings.iter().any(|b| {
            let c = center(&b.outer);
            c[0] < -405.0 && c[0] > -455.0 && c[1] < -30.0
        }));
    }

    #[test]
    fn square_ring_of_buildings_leaves_openings() {
        let d = built();
        let c = [-900.0, 0.0];
        let front = 40.0 + 30.0 + 10.0;
        let around = d
            .buildings
            .iter()
            .filter(|b| {
                b.outer
                    .iter()
                    .all(|p| dist(*p, c) > front - 0.5 && dist(*p, c) < front + 50.0)
            })
            .count();
        assert!(around > 10, "{around}");
        let at = |deg: f32, r: f32| polar(c, r, deg.to_radians());
        let built_at = |p: [f32; 2]| d.buildings.iter().any(|b| inside(&b.outer, p));
        // Ouverture vers l'est (la grande avenue arrive de l'est).
        assert!(!built_at(at(0.0, front + 5.0)));
        // Vue fermée au sud : percée pavée, puis un immeuble plus loin.
        assert!(!built_at(at(90.0, front + 3.0)));
        assert!(built_at(at(90.0, front + 30.0)));
        // Esplanade de 300° à 330° : rien.
        assert!(!built_at(at(315.0, front + 5.0)));
        // Ailleurs, la couronne.
        assert!(built_at(at(45.0, front + 5.0)));
    }

    #[test]
    fn shapes_cover_the_roads_and_horizon_stays_outside() {
        let d = built();
        for r in &d.roads {
            for p in &r.points {
                assert!(
                    d.shapes.iter().any(|s| inside(s, *p)),
                    "{p:?} hors des zones jouables"
                );
                assert!(d.covers(*p));
            }
        }
        assert!(!d.horizon.is_empty());
        for b in &d.horizon {
            assert!(
                !d.shapes.iter().any(|s| inside(s, b.center)),
                "{:?}",
                b.center
            );
            assert!(!d.buildings.iter().any(|x| inside(&x.outer, b.center)));
        }
        // `keep_out` : aucun bâtiment d'horizon dedans.
        let keep = Rect {
            min: [-500.0, -500.0],
            max: [500.0, 500.0],
        };
        let d2 = build(&profile(), &[city_road()], Some(&keep)).expect("quartiers");
        assert!(d2.horizon.iter().all(|b| !keep.contains(b.center)));
    }

    #[test]
    fn open_sides_of_different_depths_stay_apart() {
        // Deux esplanades qui se suivent : chacune garde sa profondeur dans le contour jouable.
        let mut p = profile();
        p.avenues[0].sides.push(Side {
            from: 460.0,
            to: 520.0,
            kind: "open".into(),
            side: "left".into(),
            depth: 70.0,
        });
        let d = build(&p, &[city_road()], None).expect("quartiers");
        let covered = |q: [f32; 2]| d.shapes.iter().any(|s| inside(s, q));
        // Avant : 32 m de chaussée et trottoir + 30 m ; après : 32 + 70 m.
        assert!(covered([-430.0, 55.0]));
        assert!(!covered([-430.0, 95.0]));
        assert!(covered([-490.0, 95.0]));
    }

    #[test]
    fn blocks_and_bridges_are_laid_out() {
        let d = built();
        let palais = d
            .buildings
            .iter()
            .find(|b| is_palais(b))
            .expect("grand bâtiment");
        assert_eq!(palais.outer.len(), 6, "une seule bande, joints en onglet");
        assert!(inside(&palais.outer, [-150.0, 70.0]));
        assert!(!inside(&palais.outer, [-150.0, 85.0]));
        assert!(!d.trees.iter().any(|t| inside(&palais.outer, *t)));
        assert_eq!(d.decks.len(), 1);
        assert!(inside(&d.decks[0], [-1150.0, -62.5]));
        assert!(!inside(&d.decks[0], [-1150.0, -40.0]));
    }

    #[test]
    fn free_arcs_merge_overlaps_and_wrap_around() {
        let deg = |a: f32| a.to_radians();
        assert_eq!(free_arcs(&[]), vec![(0.0, TAU)]);
        // Deux arcs qui se chevauchent et un qui passe par 0 : il reste 60° → 350°.
        let free = free_arcs(&[
            (deg(10.0), deg(30.0)),
            (deg(20.0), deg(60.0)),
            (deg(350.0), deg(370.0)),
        ]);
        assert_eq!(free.len(), 1, "{free:?}");
        assert!((wrap(free[0].0) - deg(60.0)).abs() < 1e-3);
        assert!((free[0].1 - free[0].0 - deg(290.0)).abs() < 1e-3);
        // Un arc qui en contient un autre.
        let free = free_arcs(&[(deg(0.0), deg(90.0)), (deg(30.0), deg(40.0))]);
        assert_eq!(free.len(), 1);
        assert!((free[0].0 - deg(90.0)).abs() < 1e-4 && (free[0].1 - deg(360.0)).abs() < 1e-4);
    }

    #[test]
    fn bad_profile_is_refused() {
        let mut p = profile();
        p.avenues[0].points.truncate(1);
        assert!(build(&p, &[], None).is_err());
        let mut p = profile();
        p.avenues[0].sides[0].kind = "lac".into();
        assert!(p.validate().unwrap_err().contains("inconnu"));
        let mut p = profile();
        p.bridges[0].arches = 0;
        assert!(p.validate().is_err());
    }
}
