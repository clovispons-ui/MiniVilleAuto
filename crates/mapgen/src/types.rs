//! Structures du fichier `assets/map/<ville>.json`, partagées avec le jeu.
//!
//! Coordonnées en mètres `[x, z]` : X vers l'est, Z vers le sud (voir `projection`).

use serde::{Deserialize, Serialize};

/// Version du format. À incrémenter à chaque changement de structure.
pub const MAP_VERSION: u32 = 6;
/// Ancienne carte acceptée tant que les nouveaux profils n'ont pas été régénérés.
pub const LEGACY_MAP_VERSION: u32 = 5;

/// Contenu complet du fichier de map.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct MapFile {
    pub version: u32,
    /// Origine de la projection `[lon, lat]` en degrés : le point (0, 0) en mètres.
    pub origin: [f64; 2],
    /// Zone jouable, en mètres.
    pub play_bbox: Rect,
    /// Zone des données (zone jouable + marge d'environ 150 m), en mètres.
    pub data_bbox: Rect,
    pub buildings: Vec<Building>,
    /// Routes carrossables, coupées sur `data_bbox`.
    pub roads: Vec<Road>,
    /// Eau (Dordogne, Isle, bassins), découpée sur `data_bbox`.
    pub water: Vec<Area>,
    /// Sol : `data_bbox` moins l'eau.
    pub ground: Vec<Area>,
    /// Graphe routier de la zone jouable (voir `graph`).
    pub graph: RoadGraph,
    /// Repères OSM situés dans `data_bbox`.
    pub landmarks: Vec<Landmark>,
    /// Point d'apparition du joueur `[x, z]`.
    pub spawn: [f32; 2],
    /// Commissariat `[x, z]`.
    pub police_station: [f32; 2],
    /// Garage de recel `[x, z]`.
    pub garage: [f32; 2],
    /// Point « hôpital » `[x, z]` placé à la main (aucun hôpital dans la zone OSM).
    pub hospital: [f32; 2],
    /// Magasins, banques, distributeurs, restaurants et bars de `data_bbox` (sans leur nom).
    pub pois: Vec<Poi>,
    /// Arbres isolés (`natural=tree`) `[x, z]`.
    pub trees: Vec<[f32; 2]>,
    /// Alignements d'arbres (`natural=tree_row`), polylignes coupées sur `data_bbox`.
    pub tree_rows: Vec<Vec<[f32; 2]>>,
    /// Bancs `[x, z]`.
    pub benches: Vec<[f32; 2]>,
    /// Arrêts de bus `[x, z]`.
    pub bus_stops: Vec<[f32; 2]>,
    /// Passages piétons, rattachés au nœud du graphe le plus proche.
    pub crossings: Vec<GraphPoint>,
    /// Feux tricolores, rattachés au nœud du graphe le plus proche.
    pub traffic_signals: Vec<GraphPoint>,
    /// Chemins piétons (`footway`, `pedestrian`), polylignes coupées sur `data_bbox`.
    pub footways: Vec<Vec<[f32; 2]>>,
    /// Espaces verts (pelouses, parcs, jardins…), anneaux ouverts comme `Building`.
    pub green: Vec<Area>,
    /// Bâtiments lointains (anneau `horizon_bbox` hors `data_bbox`) en boîtes orientées
    /// simplifiées (P66). Ajouté en fin de structure pour préserver le reste de la carte.
    #[serde(default)]
    pub horizon_buildings: Vec<HorizonBox>,
    /// Quartiers OSM (`place=neighbourhood` ou `place=quarter`), ajoutés en P75.
    #[serde(default)]
    pub neighborhoods: Vec<Neighborhood>,
    /// Bord de la zone jouable quand elle dépasse `play_bbox` (terrain d'aviation), anneau ouvert
    /// anti-horaire vu de dessus. Vide : c'est `play_bbox`.
    #[serde(default)]
    pub outline: Vec<[f32; 2]>,
    /// Places et trottoirs larges des quartiers ajoutés (hors plan), dessinés comme les
    /// trottoirs. Anneaux ouverts comme `Building`.
    #[serde(default)]
    pub plazas: Vec<Area>,
    /// Eau navigable : `water` avant la découpe des tabliers de pont (les bateaux passent
    /// dessous). Vide quand aucun pont ne coupe l'eau : c'est alors `water`.
    #[serde(default)]
    pub river: Vec<Area>,
}

impl MapFile {
    /// Bord de la zone jouable, anneau ouvert anti-horaire vu de dessus.
    pub fn play_ring(&self) -> Vec<[f32; 2]> {
        if !self.outline.is_empty() {
            return self.outline.clone();
        }
        let Rect { min, max } = self.play_bbox;
        vec![[min[0], max[1]], max, [max[0], min[1]], min]
    }

    /// L'eau où naviguent les bateaux (voir `river`).
    pub fn navigable(&self) -> &[Area] {
        if self.river.is_empty() {
            &self.water
        } else {
            &self.river
        }
    }

    /// Le plus petit rectangle qui contient toute la zone jouable.
    pub fn play_extent(&self) -> Rect {
        self.outline.iter().fold(self.play_bbox, |r, p| Rect {
            min: [r.min[0].min(p[0]), r.min[1].min(p[1])],
            max: [r.max[0].max(p[0]), r.max[1].max(p[1])],
        })
    }
}

/// Boîte orientée simplifiée d'un bâtiment lointain (P66).
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct HorizonBox {
    /// Centre au sol `[x, z]` (m).
    pub center: [f32; 2],
    /// Dimensions `[largeur, longueur]` (m), dans le repère tourné de `yaw`.
    pub size: [f32; 2],
    /// Orientation autour de Y (rad).
    pub yaw: f32,
    /// Hauteur totale (m).
    pub height: f32,
}

/// Un point d'intérêt OSM. Le nom n'est jamais exporté (enseignes réelles).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Poi {
    /// `shop`, `bank`, `atm`, `food` ou `bar`.
    pub kind: String,
    /// Valeur du tag OSM d'origine : `bakery`, `pharmacy`, `cafe`, `bank`…
    pub category: String,
    /// Position `[x, z]` : le nœud, ou le centroïde des nœuds d'un way.
    pub pos: [f32; 2],
}

/// Un point OSM rattaché au graphe routier.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct GraphPoint {
    /// Position `[x, z]` du nœud OSM.
    pub pos: [f32; 2],
    /// Nœud le plus proche dans `RoadGraph::nodes`.
    pub node: u32,
}

/// Rectangle aligné sur les axes, en mètres.
/// `min` est le coin nord-ouest `[x, z]`, `max` le coin sud-est.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub min: [f32; 2],
    pub max: [f32; 2],
}

impl Rect {
    /// Vrai si le point `[x, z]` est dans le rectangle (bords compris).
    pub fn contains(&self, p: [f32; 2]) -> bool {
        (self.min[0]..=self.max[0]).contains(&p[0]) && (self.min[1]..=self.max[1]).contains(&p[1])
    }
}

/// Un bâtiment : une emprise au sol extrudée.
///
/// Les anneaux sont **ouverts** : le dernier sommet n'est pas une copie du premier.
/// Sens des sommets, vu de dessus : voir `buildings::is_ccw_from_above`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Building {
    /// `cleabs` BD TOPO. Suffixe `#n` pour le n-ième polygone (n ≥ 1) d'un même MultiPolygon.
    pub id: String,
    /// Contour extérieur, sens anti-horaire vu de dessus.
    pub outer: Vec<[f32; 2]>,
    /// Cours intérieures, sens horaire vu de dessus.
    pub holes: Vec<Vec<[f32; 2]>>,
    /// Hauteur sol → gouttière (m).
    pub wall_h: f32,
    /// Hauteur gouttière → sommet du toit (m).
    pub roof_h: f32,
}

/// Une route carrossable : un way OSM, ou le morceau d'un way situé dans `data_bbox`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Road {
    /// Id du way OSM. Un way qui sort puis rentre dans la zone donne plusieurs routes de même id.
    pub id: u64,
    /// Nœuds OSM, un par point. Deux routes qui partagent un nœud se croisent.
    pub nodes: Vec<u64>,
    /// Polyligne `[x, z]`, dans le sens de circulation si `oneway`.
    pub points: Vec<[f32; 2]>,
    /// Valeur du tag `highway` (`primary`, `residential`…).
    pub class: String,
    pub name: Option<String>,
    /// Sens unique dans l'ordre de `points` (les `oneway=-1` d'OSM sont déjà retournés).
    pub oneway: bool,
    /// Largeur de la chaussée (m).
    pub width: f32,
}

/// Polygone avec trous (eau, sol). Anneaux ouverts, même sens que `Building`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Area {
    pub outer: Vec<[f32; 2]>,
    pub holes: Vec<Vec<[f32; 2]>>,
}

/// Un repère OSM.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Landmark {
    /// `police`, `townhall`, `place_of_worship`, `station` ou `square`.
    pub kind: String,
    pub name: Option<String>,
    /// Position `[x, z]` : le nœud, ou le centroïde des nœuds d'un way.
    pub pos: [f32; 2],
}

/// Quartier nommé dans OSM. `boundary` est renseigné pour les ways fermés.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Neighborhood {
    pub name: String,
    /// Position du nœud ou centroïde du way `[x, z]`.
    pub pos: [f32; 2],
    /// Contour fermé en mètres, vide pour un quartier marqué par un nœud.
    #[serde(default)]
    pub boundary: Vec<[f32; 2]>,
}

/// Graphe routier : carrefours et bouts de rue, reliés par des morceaux de route.
///
/// Seulement la partie atteignable : coupé sur `play_bbox` et à l'eau (ponts fermés).
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct RoadGraph {
    /// Position `[x, z]` de chaque nœud. L'indice dans ce tableau est l'id du nœud.
    pub nodes: Vec<[f32; 2]>,
    pub edges: Vec<RoadEdge>,
}

/// Un morceau de route entre deux nœuds du graphe, sans carrefour au milieu.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct RoadEdge {
    /// Nœud de départ (indice dans `RoadGraph::nodes`) : premier point de `points`.
    pub a: u32,
    /// Nœud d'arrivée : dernier point de `points`.
    pub b: u32,
    /// Polyligne de `a` vers `b`, extrémités comprises.
    pub points: Vec<[f32; 2]>,
    /// Longueur de la polyligne (m).
    pub length: f32,
    pub name: Option<String>,
    /// Sens unique de `a` vers `b`.
    pub oneway: bool,
    pub width: f32,
    /// Valeur du tag `highway`.
    pub class: String,
}
