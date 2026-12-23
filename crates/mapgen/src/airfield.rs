//! Terrain d'aviation hors de la ville : un aéroport civil et une base militaire qui partagent la
//! même piste. Le profil de ville dit **où** (`airfield` : la zone, la route qui y mène, les noms) ;
//! ce module dit **comment** c'est rangé. `mapgen` en tire les routes et le bord de la zone
//! jouable, le jeu en tire le décor : les deux lisent le même plan.
//!
//! Plan en mètres depuis le coin nord-ouest de la zone : `u` vers l'est, `v` vers le sud.
//! La base occupe l'ouest, l'aéroport l'est, la piste longe le nord. Sans Bevy, testé.

use geo::{BooleanOps, Coord, Intersects, Line, LineString, Polygon, Simplify};
use serde::Deserialize;

use crate::buildings::{open_ring, orient};
use crate::types::{Rect, Road};

/// Dimensions du plan (m) : la zone du profil doit être au moins aussi grande.
pub const WIDTH: f32 = 1400.0;
pub const DEPTH: f32 = 950.0;
/// Demi-largeur (m) du couloir jouable autour de la route qui relie la ville à la zone.
pub const LINK_HALF: f32 = 17.0;
/// La route du profil doit partir à moins de cette distance (m) d'un bout de rue existant.
const LINK_SNAP: f32 = 5.0;
/// Détails du contour effacés sous cette taille (m).
const OUTLINE_SLACK: f64 = 1.5;
/// Premier identifiant des nœuds et des routes inventés : loin au-dessus de ceux d'OSM.
const FIRST_ID: u64 = 1 << 60;

/// Rectangle du plan : `[u0, v0, u1, v1]`.
pub type Block = [f32; 4];

pub const RUNWAY: Block = [80.0, 90.0, 1320.0, 135.0];
pub const TAXIWAY: Block = [80.0, 205.0, 1320.0, 225.0];
/// Bretelles entre la piste et la voie de circulation.
pub const CONNECTORS: [Block; 5] = [
    [80.0, 135.0, 104.0, 205.0],
    [380.0, 135.0, 404.0, 205.0],
    [688.0, 135.0, 712.0, 205.0],
    [1000.0, 135.0, 1024.0, 205.0],
    [1296.0, 135.0, 1320.0, 205.0],
];

// --- Aéroport -------------------------------------------------------------------------------
pub const APRON: Block = [620.0, 225.0, 1330.0, 412.0];
pub const TERMINAL: Block = [760.0, 432.0, 1060.0, 482.0];
pub const TERMINAL_H: f32 = 17.0;
/// Tour de contrôle : centre et hauteur.
pub const TOWER: [f32; 2] = [708.0, 452.0];
pub const TOWER_H: f32 = 52.0;
/// Hangars de l'aviation légère : ouverts au nord, sur le tarmac.
pub const CIVIL_HANGARS: [Block; 3] = [
    [1100.0, 412.0, 1144.0, 452.0],
    [1152.0, 412.0, 1196.0, 452.0],
    [1256.0, 412.0, 1300.0, 452.0],
];
/// Portes d'embarquement : abscisse de l'axe de l'avion, nez vers l'aérogare.
pub const GATES: [f32; 4] = [800.0, 872.0, 944.0, 1016.0];
/// Où s'arrête le nez d'un avion à la porte.
pub const GATE_NOSE_V: f32 = 404.0;
pub const CAR_PARK: Block = [770.0, 530.0, 1050.0, 676.0];
pub const LONG_STAY: Block = [630.0, 724.0, 800.0, 856.0];
pub const WAREHOUSES: [Block; 3] = [
    [830.0, 730.0, 900.0, 846.0],
    [920.0, 730.0, 990.0, 846.0],
    [1010.0, 730.0, 1080.0, 846.0],
];
pub const WAREHOUSE_H: f32 = 11.0;
pub const FUEL_FARM: Block = [1120.0, 730.0, 1230.0, 846.0];
/// Hôtel de l'aéroport, au bord de l'avenue.
pub const HOTEL: Block = [1130.0, 610.0, 1200.0, 632.0];
pub const HOTEL_H: f32 = 28.0;
/// Voie de service : de l'avenue au tarmac, entre deux hangars. C'est par là qu'on entre en voiture.
pub const SERVICE_ROAD: Block = [1204.0, 412.0, 1216.0, 700.0];

// --- Base militaire -------------------------------------------------------------------------
/// Le terrain militaire : y entrer sans autorisation déclenche l'alerte.
pub const BASE: Block = [20.0, 240.0, 560.0, 930.0];
/// Entrée principale (à l'est, au bout de l'avenue) et passage des avions (au nord).
pub const GATE_V: f32 = 700.0;
pub const GATE_HALF: f32 = 8.0;
pub const TAXI_GATE: [f32; 2] = [200.0, 420.0];
pub const BASE_APRON: Block = [50.0, 225.0, 540.0, 352.0];
/// Abris des avions de chasse, ouverts au nord.
pub const JET_SHELTERS: [Block; 4] = [
    [60.0, 356.0, 86.0, 382.0],
    [96.0, 356.0, 122.0, 382.0],
    [132.0, 356.0, 158.0, 382.0],
    [168.0, 356.0, 194.0, 382.0],
];
pub const BASE_HANGARS: [Block; 2] = [[222.0, 356.0, 278.0, 404.0], [290.0, 356.0, 346.0, 404.0]];
pub const HELIPADS: [[f32; 2]; 3] = [[410.0, 318.0], [460.0, 318.0], [510.0, 318.0]];
/// Chaussées de la base : grande rue, rue des hangars, deux rues transversales.
pub const BASE_STREETS: [Block; 5] = [
    [60.0, 694.0, 600.0, 706.0],
    [40.0, 424.0, 540.0, 434.0],
    [300.0, 404.0, 310.0, 900.0],
    [40.0, 404.0, 50.0, 700.0],
    [530.0, 340.0, 540.0, 700.0],
];
/// Casernes.
pub const BARRACKS: [Block; 8] = [
    [330.0, 464.0, 402.0, 480.0],
    [330.0, 512.0, 402.0, 528.0],
    [330.0, 560.0, 402.0, 576.0],
    [330.0, 608.0, 402.0, 624.0],
    [430.0, 464.0, 502.0, 480.0],
    [430.0, 512.0, 502.0, 528.0],
    [430.0, 560.0, 502.0, 576.0],
    [430.0, 608.0, 502.0, 624.0],
];
pub const BARRACKS_H: f32 = 7.0;
/// État-major, avec son mât au milieu de la place d'armes.
pub const HEADQUARTERS: Block = [360.0, 770.0, 440.0, 794.0];
pub const HEADQUARTERS_H: f32 = 12.0;
pub const PARADE_GROUND: Block = [340.0, 718.0, 460.0, 762.0];
/// Parc des blindés et ses garages (ouverts au nord).
pub const MOTOR_POOL: Block = [66.0, 460.0, 284.0, 610.0];
pub const MOTOR_GARAGES: [Block; 2] = [[70.0, 612.0, 166.0, 632.0], [184.0, 612.0, 280.0, 632.0]];
/// Dépôts de munitions : le butin est dedans.
pub const BUNKERS: [Block; 3] = [
    [70.0, 740.0, 90.0, 756.0],
    [110.0, 740.0, 130.0, 756.0],
    [150.0, 740.0, 170.0, 756.0],
];
pub const BUNKER_H: f32 = 5.0;
pub const FIRING_RANGE: Block = [60.0, 800.0, 280.0, 910.0];
pub const RADAR: [f32; 2] = [500.0, 850.0];
pub const WATER_TOWER: [f32; 2] = [500.0, 740.0];
/// Miradors : aux coins, au milieu des longs côtés et de part et d'autre de l'entrée.
pub const WATCHTOWERS: [[f32; 2]; 7] = [
    [32.0, 258.0],
    [32.0, 590.0],
    [32.0, 918.0],
    [300.0, 918.0],
    [548.0, 918.0],
    [548.0, 676.0],
    [548.0, 400.0],
];

/// Hauteur des hangars (m).
pub const HANGAR_H: f32 = 13.0;
pub const SHELTER_H: f32 = 8.0;

/// Les noms à afficher : inventés, écrits dans le profil.
#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct Names {
    pub airport: String,
    pub base: String,
    /// La route qui y mène.
    pub avenue: String,
    /// Compagnies aériennes fictives, et la couleur de leur dérive (sRGB, de 0 à 1).
    pub airlines: Vec<(String, [f32; 3])>,
    /// Destinations affichées dans l'aérogare, en majuscules sans accent. Facultatif.
    #[serde(default)]
    pub flights: Vec<String>,
}

/// Le terrain d'aviation d'une ville (`airfield` dans le profil, facultatif).
#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct AirfieldProfile {
    /// Coins nord-ouest et sud-est `[x, z]` de la zone (m, repère du jeu).
    pub min: [f32; 2],
    pub max: [f32; 2],
    /// Route d'accès : part d'un bout de rue de la ville, finit au bord est de la zone, en face
    /// de l'avenue du plan (`v = AVENUE_V`).
    pub link: Vec<[f32; 2]>,
    pub names: Names,
}

/// Ordonnée de l'avenue, face à l'entrée de la base.
pub const AVENUE_V: f32 = 700.0;
/// Carrefours de l'avenue, d'est en ouest.
const AVENUE_U: [f32; 4] = [1290.0, 1080.0, 740.0, 600.0];
const DROP_OFF_V: f32 = 505.0;
const SOUTH_V: f32 = 880.0;
/// Rayon des virages (m).
const BEND: f32 = 18.0;

impl AirfieldProfile {
    pub fn validate(&self) -> Result<(), String> {
        let size = [self.max[0] - self.min[0], self.max[1] - self.min[1]];
        if size[0] < WIDTH || size[1] < DEPTH {
            return Err(format!(
                "airfield : la zone doit faire au moins {WIDTH} × {DEPTH} m (reçu {} × {})",
                size[0], size[1]
            ));
        }
        let entry = self.at([WIDTH, AVENUE_V]);
        let end = self.link.last().copied().unwrap_or([f32::MAX; 2]);
        if self.link.len() < 2 || (end[0] - entry[0]).hypot(end[1] - entry[1]) > 1.0 {
            return Err(format!(
                "airfield.link : au moins 2 points, le dernier en {entry:?}"
            ));
        }
        if self.names.airlines.is_empty() {
            return Err("airfield.names.airlines : au moins une compagnie".into());
        }
        Ok(())
    }

    /// Point du plan → point du monde.
    pub fn at(&self, p: [f32; 2]) -> [f32; 2] {
        [self.min[0] + p[0], self.min[1] + p[1]]
    }

    /// Rectangle du plan → rectangle du monde.
    pub fn rect(&self, b: Block) -> Rect {
        Rect {
            min: self.at([b[0], b[1]]),
            max: self.at([b[2], b[3]]),
        }
    }

    pub fn zone(&self) -> Rect {
        Rect {
            min: self.min,
            max: self.max,
        }
    }

    /// Le terrain militaire contient-il ce point du monde ?
    pub fn in_base(&self, p: [f32; 2]) -> bool {
        self.rect(BASE).contains(p)
    }

    /// Emprises construites (murs pleins ou hangars) : carte, et places où rien ne doit apparaître.
    pub fn buildings(&self) -> Vec<Rect> {
        let mut all = vec![TERMINAL, HOTEL, HEADQUARTERS];
        all.extend(CIVIL_HANGARS);
        all.extend(WAREHOUSES);
        all.extend(JET_SHELTERS);
        all.extend(BASE_HANGARS);
        all.extend(BARRACKS);
        all.extend(MOTOR_GARAGES);
        all.extend(BUNKERS);
        let [u, v] = TOWER;
        all.push([u - 8.0, v - 8.0, u + 8.0, v + 8.0]);
        all.into_iter().map(|b| self.rect(b)).collect()
    }

    /// Surfaces revêtues : tarmacs, parkings et rues de la base (les routes publiques à part).
    pub fn pavements(&self) -> Vec<Rect> {
        let mut all = vec![RUNWAY, TAXIWAY, APRON, BASE_APRON, CAR_PARK, LONG_STAY];
        all.extend([FUEL_FARM, SERVICE_ROAD, MOTOR_POOL, PARADE_GROUND]);
        all.extend(CONNECTORS);
        all.extend(BASE_STREETS);
        all.into_iter().map(|b| self.rect(b)).collect()
    }

    /// Les routes publiques : accès, avenue, boucle de l'aérogare, boucle sud. `roads` : celles de
    /// la ville, pour s'y raccorder.
    pub fn roads(&self, roads: &[Road]) -> Result<Vec<Road>, String> {
        let start = self.link[0];
        let gap = |p: &[f32; 2]| (p[0] - start[0]).hypot(p[1] - start[1]);
        let (node, point) = roads
            .iter()
            .flat_map(|r| r.nodes.iter().zip(&r.points))
            .min_by(|a, b| gap(a.1).total_cmp(&gap(b.1)))
            .filter(|(_, p)| gap(p) < LINK_SNAP)
            .ok_or("airfield.link : ne part d'aucune rue de la ville")?;

        let mut ids = FIRST_ID..;
        let mut id = || ids.next().unwrap_or(FIRST_ID);
        // Un nœud partagé par deux routes devient un carrefour du graphe : ils sont créés d'abord.
        let junctions = AVENUE_U.map(|u| (id(), self.at([u, AVENUE_V])));
        let mut out = Vec::new();
        let mut push = |class: &str, width: f32, points: Vec<(Option<u64>, [f32; 2])>| {
            let nodes = points.iter().map(|(n, _)| n.unwrap_or_else(&mut id));
            out.push(Road {
                nodes: nodes.collect(),
                points: points.iter().map(|(_, p)| *p).collect(),
                id: FIRST_ID + 1000 + out.len() as u64,
                class: class.into(),
                name: Some(self.names.avenue.clone()),
                oneway: false,
                width,
            });
        };
        let free = |p: [f32; 2]| (None, p);
        let knot = |i: usize| (Some(junctions[i].0), junctions[i].1);

        let mut avenue = vec![(Some(*node), *point)];
        avenue.extend(self.link[1..].iter().copied().map(free));
        avenue.extend((0..AVENUE_U.len()).map(knot));
        push("primary", 14.0, avenue);

        let bend = |corner: [f32; 2], from: [f32; 2], to: [f32; 2]| {
            bend(self.at(corner), self.at(from), self.at(to))
                .into_iter()
                .map(free)
        };
        // Devant l'aérogare.
        let (east, west) = (AVENUE_U[1], AVENUE_U[2]);
        let mut loop_road = vec![knot(1)];
        loop_road.extend(bend(
            [east, DROP_OFF_V],
            [east, AVENUE_V],
            [west, DROP_OFF_V],
        ));
        loop_road.extend(bend(
            [west, DROP_OFF_V],
            [east, DROP_OFF_V],
            [west, AVENUE_V],
        ));
        loop_road.push(knot(2));
        push("tertiary", 10.0, loop_road);
        // Zone de fret, au sud.
        let (east, west) = (AVENUE_U[0], AVENUE_U[3]);
        let mut south = vec![knot(3)];
        south.extend(bend([west, SOUTH_V], [west, AVENUE_V], [east, SOUTH_V]));
        south.extend(bend([east, SOUTH_V], [west, SOUTH_V], [east, AVENUE_V]));
        south.push(knot(0));
        push("tertiary", 9.0, south);
        Ok(out)
    }

    /// Bord de la zone jouable : la ville, le couloir de la route d'accès et la zone, réunis,
    /// avec les zones `extra` (anneaux, quartiers ajoutés). `roads` : celles de la ville ; celle
    /// qui mène au couloir est élargie elle aussi.
    pub fn outline(
        &self,
        play: &Rect,
        roads: &[Road],
        extra: &[Vec<[f32; 2]>],
    ) -> Result<Vec<[f32; 2]>, String> {
        let start = self.link[0];
        let reaches = |r: &&Road| {
            let near = |p: &[f32; 2]| (p[0] - start[0]).hypot(p[1] - start[1]) < LINK_SNAP;
            r.id < FIRST_ID && r.points.iter().any(near)
        };
        let city = roads.iter().filter(reaches).map(|r| r.points.as_slice());
        let parts = city
            .chain([self.link.as_slice()])
            .flat_map(|line| line.windows(2))
            .map(|w| corridor(w[0], w[1], LINK_HALF))
            .chain([rect_polygon(&self.zone())])
            .chain(extra.iter().map(|r| polygon(r)));
        merge_outline(play, parts).map_err(|e| format!("airfield : {e}"))
    }

    /// Vrai si `p` est dans la zone ou le couloir, à `margin` m près : la ville lointaine n'y est
    /// pas dessinée.
    pub fn covers(&self, p: [f32; 2], margin: f32) -> bool {
        let z = self.zone();
        let near_zone = p[0] >= z.min[0] - margin
            && p[0] <= z.max[0] + margin
            && p[1] >= z.min[1] - margin
            && p[1] <= z.max[1] + margin;
        near_zone
            || self
                .link
                .windows(2)
                .any(|w| segment_distance(p, w[0], w[1]) < LINK_HALF + margin)
    }
}

/// Contour d'un seul tenant : `play` réuni aux zones `parts`, crans gommés, anti-horaire vu de
/// dessus. Erreur si une zone ne touche pas les autres.
pub fn merge_outline(
    play: &Rect,
    parts: impl IntoIterator<Item = Polygon>,
) -> Result<Vec<[f32; 2]>, String> {
    let shape = parts.into_iter().fold(
        geo::MultiPolygon::new(vec![rect_polygon(play)]),
        |all, part| all.union(&part),
    );
    let [one] = shape.0.as_slice() else {
        return Err(format!(
            "la zone jouable est en {} morceaux (une zone ne touche pas la ville)",
            shape.0.len()
        ));
    };
    // Les raccords des bandes laissent des crans de quelques centimètres : on les gomme.
    open_ring(&one.exterior().simplify(OUTLINE_SLACK))
        .map(|r| orient(r, true))
        .ok_or("contour vide".into())
}

/// Anneau `[x, z]` → polygone `geo`.
pub fn ring_polygon(ring: &[[f32; 2]]) -> Polygon {
    polygon(ring)
}

/// Distance d'un point à un segment.
pub fn segment_distance(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let len2 = (dx * dx + dz * dz).max(1e-9);
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dz) / len2).clamp(0.0, 1.0);
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dz)
}

/// Virage arrondi : cinq points sur une courbe de Bézier autour de `corner`.
fn bend(corner: [f32; 2], from: [f32; 2], to: [f32; 2]) -> Vec<[f32; 2]> {
    let toward = |p: [f32; 2]| {
        let d = [p[0] - corner[0], p[1] - corner[1]];
        let len = d[0].hypot(d[1]).max(1e-6);
        [corner[0] + d[0] / len * BEND, corner[1] + d[1] / len * BEND]
    };
    let (a, b) = (toward(from), toward(to));
    (0..5)
        .map(|i| {
            let t = i as f32 / 4.0;
            let (p, q, r) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
            [
                p * a[0] + q * corner[0] + r * b[0],
                p * a[1] + q * corner[1] + r * b[1],
            ]
        })
        .collect()
}

fn coord(p: [f32; 2]) -> Coord {
    Coord {
        x: f64::from(p[0]),
        y: f64::from(p[1]),
    }
}

fn polygon(ring: &[[f32; 2]]) -> Polygon {
    Polygon::new(
        LineString::from(ring.iter().map(|&p| coord(p)).collect::<Vec<_>>()),
        vec![],
    )
}

fn rect_polygon(r: &Rect) -> Polygon {
    polygon(&[r.min, [r.max[0], r.min[1]], r.max, [r.min[0], r.max[1]]])
}

/// Bande de `2 × half` m de large autour d'un segment, prolongée de `half` aux deux bouts.
fn corridor(a: [f32; 2], b: [f32; 2], half: f32) -> Polygon {
    let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-6);
    let d = [(b[0] - a[0]) / len * half, (b[1] - a[1]) / len * half];
    let n = [-d[1], d[0]];
    let p = |o: [f32; 2], s: f32, t: f32| [o[0] + d[0] * s + n[0] * t, o[1] + d[1] * s + n[1] * t];
    polygon(&[
        p(a, -1.0, 1.0),
        p(b, 1.0, 1.0),
        p(b, 1.0, -1.0),
        p(a, -1.0, -1.0),
    ])
}

/// Test « ce segment reste dans le contour » : ses deux bouts dedans, et il ne coupe pas le bord.
pub fn inside_outline(outline: &[[f32; 2]]) -> impl Fn([f32; 2], [f32; 2]) -> bool + use<> {
    let shape = polygon(outline);
    move |a, b| {
        let line = Line::new(coord(a), coord(b));
        shape.intersects(&coord(a)) && !shape.exterior().intersects(&line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> AirfieldProfile {
        AirfieldProfile {
            min: [-2300.0, -680.0],
            max: [-900.0, 270.0],
            link: vec![[-712.0, 102.0], [-800.0, 60.0], [-900.0, 20.0]],
            names: Names {
                airport: "A".into(),
                base: "B".into(),
                avenue: "C".into(),
                airlines: vec![("D".into(), [0.0; 3])],
                flights: Vec::new(),
            },
        }
    }

    fn city_road() -> Road {
        Road {
            id: 7,
            nodes: vec![70, 71],
            points: vec![[-532.0, 189.0], [-712.0, 102.0]],
            class: "primary".into(),
            name: None,
            oneway: false,
            width: 18.0,
        }
    }

    const PLAY: Rect = Rect {
        min: [-607.0, -611.0],
        max: [600.0, 611.0],
    };

    #[test]
    fn a_zone_too_small_or_a_link_that_misses_the_avenue_is_refused() {
        assert!(profile().validate().is_ok());
        let mut p = profile();
        p.max[0] -= 10.0;
        assert!(p.validate().unwrap_err().contains("1400"));
        let mut p = profile();
        p.link[2][1] = 90.0;
        assert!(p.validate().unwrap_err().contains("link"));
    }

    #[test]
    fn roads_join_the_city_and_form_loops() {
        let mut roads = vec![city_road()];
        let mine = profile().roads(&roads).expect("raccord");
        assert_eq!(mine[0].nodes[0], 71, "part du bout de la rue");
        roads.extend(mine);
        let outline = profile()
            .outline(&PLAY, &[city_road()], &[])
            .expect("contour");
        let mut g = crate::graph::build(&roads, inside_outline(&outline));
        assert_eq!(g.keep_largest_component(), 0, "tout est relié");
        // Aucun cul-de-sac dans la zone : le trafic peut toujours continuer.
        for (i, n) in g.nodes.iter().enumerate() {
            let degree = g
                .edges
                .iter()
                .map(|e| usize::from(e.a == i as u32) + usize::from(e.b == i as u32))
                .sum::<usize>();
            assert!(degree >= 2 || n[0] > -720.0, "cul-de-sac en {n:?}");
        }
        assert!(profile().roads(&[]).is_err() && profile().outline(&PLAY, &[], &[]).is_err());
    }

    #[test]
    fn the_outline_is_one_ring_around_city_corridor_and_zone() {
        let ring = profile()
            .outline(&PLAY, &[city_road()], &[])
            .expect("contour");
        assert!(crate::buildings::is_ccw_from_above(&ring));
        let inside = inside_outline(&ring);
        let dot = |p: [f32; 2]| inside(p, p);
        assert!(dot([0.0, 0.0]) && dot([-2000.0, -300.0]) && dot([-800.0, 60.0]));
        assert!(!dot([-800.0, 200.0]) && !dot([-800.0, -200.0]) && !dot([-2310.0, 0.0]));
        assert!(
            !inside([-600.0, -500.0], [-910.0, -500.0]),
            "à travers le vide"
        );
        assert!(
            inside([-532.0, 189.0], [-685.0, 115.0]),
            "l'ancien bord est ouvert"
        );
    }

    /// Rien ne se chevauche : ni deux bâtiments, ni un bâtiment et une route, ni un bâtiment et
    /// une piste.
    #[test]
    fn the_plan_has_no_overlap() {
        let p = profile();
        let hit = |a: &Rect, b: &Rect| {
            a.min[0] < b.max[0] && b.min[0] < a.max[0] && a.min[1] < b.max[1] && b.min[1] < a.max[1]
        };
        let buildings = p.buildings();
        for (i, a) in buildings.iter().enumerate() {
            assert!(p.zone().contains(a.min) && p.zone().contains(a.max));
            for b in &buildings[i + 1..] {
                assert!(!hit(a, b), "{a:?} touche {b:?}");
            }
            for s in p.pavements() {
                assert!(!hit(a, &s), "bâtiment {a:?} sur la chaussée {s:?}");
            }
            for r in p.roads(&[city_road()]).expect("routes") {
                for w in r.points.windows(2) {
                    let line = Line::new(coord(w[0]), coord(w[1]));
                    let grown = Rect {
                        min: a.min.map(|c| c - r.width / 2.0 - 3.0),
                        max: a.max.map(|c| c + r.width / 2.0 + 3.0),
                    };
                    assert!(
                        !rect_polygon(&grown).intersects(&line),
                        "{a:?} sur la route"
                    );
                }
            }
        }
        for [u, v] in WATCHTOWERS {
            assert!(p.in_base(p.at([u, v])));
        }
    }
}
