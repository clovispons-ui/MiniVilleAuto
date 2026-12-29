//! Profil de ville (P55) : tout ce qui change quand on change de ville. Un fichier
//! `assets/cities/<id>.json`, lu par `mapgen` et par le jeu. Aucune valeur propre à une ville
//! ne doit rester dans le code Rust : voir `docs/CHANGER_DE_VILLE.md`.
//!
//! Ce module n'utilise pas Bevy : il est pur et testé.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::airfield::AirfieldProfile;

/// La ville choisie quand on ne passe pas `--city=<id>`. Seul endroit du code qui la nomme.
pub const DEFAULT_CITY: &str = "paris";

/// Le banc de performance a des rôles liés aux indices (intérieur, fusillade, course…) : il faut
/// au moins ces 15 endroits, et au plus 32.
pub const MIN_BENCH_SPOTS: usize = 15;
pub const MAX_BENCH_SPOTS: usize = 32;

/// Rectangle en degrés WGS84.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct BBox {
    pub west: f64,
    pub south: f64,
    pub east: f64,
    pub north: f64,
}

impl BBox {
    /// `[ouest, sud, est, nord]`.
    pub fn array(&self) -> [f64; 4] {
        [self.west, self.south, self.east, self.north]
    }

    fn contains_box(&self, o: &BBox) -> bool {
        self.west <= o.west && self.south <= o.south && self.east >= o.east && self.north >= o.north
    }

    fn contains(&self, lon: f64, lat: f64) -> bool {
        (self.west..=self.east).contains(&lon) && (self.south..=self.north).contains(&lat)
    }
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct LonLat {
    pub lon: f64,
    pub lat: f64,
}

/// Un endroit du banc de performance : nom, position de l'œil et point visé (mètres, repère du jeu).
#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct BenchSpot {
    pub name: String,
    pub eye: [f32; 3],
    pub target: [f32; 3],
}

/// Une planque à acheter. `kind` : `home` ou `garage`.
#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct Estate {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub price: u32,
    pub capacity: usize,
    /// Point `[x, z]` autour duquel on cherche la façade.
    pub target: [f32; 2],
}

/// Un lieu placé à la main. `stock` : `dealer`, `paint` ou `arms`.
#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct Venue {
    pub name: String,
    pub stock: String,
    pub target: [f32; 2],
    pub accent: [f32; 3],
}

/// Noms d'enseignes inventés, à saveur locale.
#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct Signs {
    /// Les trois enseignes de banque (noms distincts, majuscules sans accent).
    pub banks: [String; 3],
}

/// Rendu réaliste d'une ville (qualité Cinéma) : ce que la ville gagne en plus d'Ultra. Chaque
/// option se coupe à part, pour comparer ou alléger.
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct CinemaStyle {
    /// Façades en relief : fenêtres creusées dans le mur, chambranles, appuis, corniches de
    /// fenêtre, bandeaux d'étage et garde-corps en vraie géométrie.
    pub facade_relief: bool,
    /// Rue dense : potelets, corbeilles, deux-roues garés, panneaux, horodateurs, plaques
    /// d'égout, feuilles mortes, arbres à vrai feuillage, terrasses plus garnies.
    pub street_clutter: bool,
    /// Enseignes fines : atlas 4 fois plus net et noms en capitales à empattements.
    pub fine_signs: bool,
    /// Matières scannées (textures 2K) des sols et de la pierre. Absent : les textures normales.
    pub materials: Option<CinemaMaterials>,
}

impl Default for CinemaStyle {
    fn default() -> Self {
        Self {
            facade_relief: true,
            street_clutter: true,
            fine_signs: true,
            materials: None,
        }
    }
}

/// Jeu de textures de la qualité Cinéma : un dossier sous `assets/`, avec les mêmes noms que
/// `assets/textures/` (`asphalt`, `sidewalk`, `ground`, `grass`, `stone`, chacun en `.png` et
/// `_nrm.png`). Un fichier absent garde la texture normale. Chaque `*_tile` est le côté réel
/// d'une répétition de la texture, en mètres (0 : celui de la texture normale).
#[derive(Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct CinemaMaterials {
    pub dir: String,
    pub asphalt_tile: f32,
    pub sidewalk_tile: f32,
    pub ground_tile: f32,
    pub grass_tile: f32,
    pub stone_tile: f32,
}

/// Nombre maximal de couleurs de volets et de pièces : le shader des façades les reçoit dans
/// des tableaux de taille fixe.
pub const MAX_SHUTTER_COLORS: usize = 4;
pub const MAX_ROOM_COLORS: usize = 6;

/// Style des façades (P65) : les options du matériau de façade, réglées par ville. Chaque part
/// (`*_share`) est une probabilité de 0 à 1 tirée bâtiment par bâtiment d'après son identifiant.
/// Les couleurs sont en sRGB, de 0 à 1.
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct FacadeStyle {
    /// Les fenêtres montrent une pièce en profondeur (sinon : vitre plate de la texture).
    pub interior_windows: bool,
    /// Part des bâtiments dont les fenêtres ont des volets (les autres : fenêtres nues).
    pub shutter_share: f32,
    /// Couleurs de volets (1 à 4 si `shutter_share` > 0) ; une par bâtiment.
    pub shutter_colors: Vec<[f32; 3]>,
    /// Part des bâtiments qui ont des balcons en fer forgé à l'étage.
    pub balcony_share: f32,
    /// Part des commerces dont la vitrine est en retrait du mur.
    pub recessed_shop_share: f32,
    /// Profondeur du retrait des vitrines (m).
    pub recess_depth: f32,
    /// Couleurs des murs des pièces (1 à 6) : papiers peints et peintures.
    pub room_colors: Vec<[f32; 3]>,
    /// Part maximale des pièces allumées en pleine nuit.
    pub lit_share: f32,
    /// Part des pièces allumées où la télé clignote.
    pub tv_share: f32,
    /// Part des pièces aux rideaux tirés.
    pub curtain_share: f32,
    /// Couleurs des toits, en pente comme plats. Vide : tuiles.
    pub roof_colors: Vec<[f32; 3]>,
    /// Teintes des murs (une par bâtiment). Vide : les teintes par défaut du jeu.
    pub wall_colors: Vec<[f32; 3]>,
    /// Façades haussmanniennes (P84) : hautes fenêtres serrées, garde-corps en fonte, corniche
    /// saillante, balcons filants.
    pub haussmann: bool,
    /// Hauteur des combles à la Mansart (m), avec lucarnes et cheminées. 0 : toits plats.
    pub mansard_height: f32,
}

impl Default for FacadeStyle {
    fn default() -> Self {
        Self {
            interior_windows: true,
            shutter_share: 0.0,
            shutter_colors: Vec::new(),
            balcony_share: 0.0,
            recessed_shop_share: 0.0,
            recess_depth: 0.3,
            room_colors: vec![[0.85, 0.80, 0.70], [0.70, 0.74, 0.76], [0.80, 0.72, 0.62]],
            lit_share: 0.45,
            tv_share: 0.12,
            curtain_share: 0.4,
            roof_colors: Vec::new(),
            wall_colors: Vec::new(),
            haussmann: false,
            mansard_height: 0.0,
        }
    }
}

impl FacadeStyle {
    fn validate(&self) -> Result<(), String> {
        let shares = [
            ("shutter_share", self.shutter_share),
            ("balcony_share", self.balcony_share),
            ("recessed_shop_share", self.recessed_shop_share),
            ("lit_share", self.lit_share),
            ("tv_share", self.tv_share),
            ("curtain_share", self.curtain_share),
        ];
        if let Some((name, v)) = shares.iter().find(|(_, v)| !(0.0..=1.0).contains(v)) {
            return Err(format!(
                "facade_style.{name} : une part va de 0 à 1 (reçu {v})"
            ));
        }
        if !(0.0..=0.6).contains(&self.recess_depth) {
            return Err("facade_style.recess_depth : entre 0 et 0,6 m".into());
        }
        let lists = [
            ("shutter_colors", &self.shutter_colors, MAX_SHUTTER_COLORS),
            ("room_colors", &self.room_colors, MAX_ROOM_COLORS),
        ];
        for (name, list, max) in lists {
            if list.len() > max || list.iter().flatten().any(|c| !(0.0..=1.0).contains(c)) {
                return Err(format!(
                    "facade_style.{name} : au plus {max} couleurs, composantes de 0 à 1"
                ));
            }
        }
        if !(0.0..=6.0).contains(&self.mansard_height) {
            return Err("facade_style.mansard_height : entre 0 et 6 m".into());
        }
        if self
            .roof_colors
            .iter()
            .chain(&self.wall_colors)
            .flatten()
            .any(|c| !(0.0..=1.0).contains(c))
        {
            return Err("facade_style.roof_colors et wall_colors : composantes de 0 à 1".into());
        }
        if self.shutter_share > 0.0 && self.shutter_colors.is_empty() {
            return Err("facade_style.shutter_colors : au moins une couleur de volet".into());
        }
        if self.interior_windows && self.room_colors.is_empty() {
            return Err("facade_style.room_colors : au moins une couleur de pièce".into());
        }
        Ok(())
    }
}

/// Relief en silhouette à l'horizon (une colline ou un coteau, P66).
#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct HorizonRidge {
    /// Azimut du centre (degrés : 0 nord, 90 est, 180 sud, 270 ouest).
    pub azimuth_deg: f32,
    /// Demi-largeur angulaire (degrés, dans ]0, 180]).
    pub span_deg: f32,
    /// Hauteur maximale au-dessus du sol (m, ≥ 0).
    pub height: f32,
}

/// Configuration du relief à l'horizon (P66).
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct HorizonConfig {
    /// Rayon du ruban de relief autour du centre de la ville (m).
    pub distance: f32,
    /// Hauteur minimale tout autour (m).
    pub base_height: f32,
    /// Couleur sRGB du relief de jour (mêlée au ciel/brouillard).
    pub color: [f32; 3],
    /// Collines ou coteaux en silhouette.
    pub ridges: Vec<HorizonRidge>,
}

impl Default for HorizonConfig {
    fn default() -> Self {
        Self {
            distance: 1800.0,
            base_height: 8.0,
            color: [0.30, 0.35, 0.42],
            ridges: Vec::new(),
        }
    }
}

impl HorizonConfig {
    fn validate(&self) -> Result<(), String> {
        if !(200.0..=20_000.0).contains(&self.distance) {
            return Err("horizon.distance : doit être entre 200 et 20 000 m".into());
        }
        if self.base_height < 0.0 || self.base_height > 500.0 {
            return Err("horizon.base_height : entre 0 et 500 m".into());
        }
        if self.color.iter().any(|c| !(0.0..=1.0).contains(c)) {
            return Err("horizon.color : composantes de 0 à 1".into());
        }
        for r in &self.ridges {
            if !(0.0..360.0).contains(&r.azimuth_deg) {
                return Err("horizon.ridges[].azimuth_deg : dans [0, 360[".into());
            }
            if !(0.0..=180.0).contains(&r.span_deg) || r.span_deg <= 0.0 {
                return Err("horizon.ridges[].span_deg : dans ]0, 180]".into());
            }
            if r.height < 0.0 || r.height > 1000.0 {
                return Err("horizon.ridges[].height : entre 0 et 1000 m".into());
            }
        }
        Ok(())
    }
}

/// Section carrée ou ronde d'un monument : `[dx, y, dz, demi-côté]` (m, depuis son pied).
pub type Section = [f32; 4];

/// Un monument absent de la BD TOPO (obélisque, colonne, tour), dressé d'après son profil.
///
/// Sans `style`, il est dessiné par ses morceaux `parts` (troncs empilés). Avec un `style`, le jeu
/// génère sa forme (arc, tour en treillis, fontaine) ; `parts` ne sert plus qu'aux obstacles des
/// avions. `also_at` répète le monument (lampadaires, statues) en un seul maillage.
#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct Monument {
    pub name: String,
    /// Pied `[x, z]` (m, repère du jeu). Peut être hors de la zone : silhouette au loin.
    pub at: [f32; 2],
    /// Rotation autour de la verticale (degrés).
    #[serde(default)]
    pub yaw_deg: f32,
    /// Couleur sRGB, de 0 à 1.
    pub color: [f32; 3],
    /// Nombre de côtés : 4 pour un pilier carré, 16 pour une colonne.
    pub sides: u32,
    /// Morceaux ; chacun relie ses sections de bas en haut (deux au moins).
    #[serde(default)]
    pub parts: Vec<Vec<Section>>,
    /// Couleur de chaque morceau (sinon `color` partout).
    #[serde(default)]
    pub part_colors: Vec<[f32; 3]>,
    /// Autres pieds `[x, z]` du même monument.
    #[serde(default)]
    pub also_at: Vec<[f32; 2]>,
    /// Métal (0 à 1) et rugosité (0 à 1) de la matière ; défaut : pierre mate.
    #[serde(default)]
    pub metallic: f32,
    #[serde(default = "default_roughness")]
    pub roughness: f32,
    #[serde(default)]
    pub style: Option<MonumentStyle>,
}

fn default_quay_height() -> f32 {
    1.5
}

/// Les modèles de bateau pilotables.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BoatKind {
    /// Canot à moteur vernis, rapide et bas sur l'eau.
    Speedboat,
    /// Bateau-promenade vitré, long et lent.
    RiverCruiser,
}

/// Une place d'amarrage : un bateau y attend, nez vers `yaw` (degrés, 0 = vers −Z, sens
/// trigonométrique vu de dessus).
#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct Mooring {
    pub kind: BoatKind,
    /// Centre du bateau `[x, z]` (m).
    pub at: [f32; 2],
    pub yaw: f32,
}

fn default_roughness() -> f32 {
    0.9
}

/// Forme générée par le jeu.
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MonumentStyle {
    /// Tour métallique en treillis : quatre piles courbes, arcs, plateformes, flèche.
    Lattice(LatticeSpec),
    /// Arc de triomphe : un bloc percé d'une grande arche et d'une arche transversale.
    Arch(ArchSpec),
    /// Fontaine à vasques dans un bassin rond.
    Fountain(FountainSpec),
    /// Colonne commémorative : socle à bas-reliefs, fût à bande en spirale, chapiteau, lanterne
    /// et statue.
    Column(ColumnSpec),
}

/// Colonne commémorative (m). La couleur du monument est celle du bronze ; `stone` celle des
/// marches.
#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct ColumnSpec {
    /// Marches : demi-côté et hauteur totale.
    pub steps: [f32; 2],
    /// Socle carré : demi-côté et hauteur au-dessus des marches.
    pub pedestal: [f32; 2],
    /// Fût : rayon en bas, rayon en haut, hauteur de son sommet (depuis le sol).
    pub shaft: [f32; 3],
    /// Tours de la bande sculptée en spirale.
    pub turns: f32,
    /// Chapiteau : demi-côté du tailloir et hauteur.
    pub capital: [f32; 2],
    /// Lanterne au-dessus du chapiteau : rayon et hauteur (dôme compris).
    pub lantern: [f32; 2],
    /// Hauteur de la statue au sommet.
    pub statue: f32,
    pub stone: [f32; 3],
}

/// Tour en treillis. Les profils sont des points `[hauteur, valeur]` (m), interpolés.
#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct LatticeSpec {
    /// Demi-largeur extérieure de la tour selon la hauteur.
    pub outline: Vec<[f32; 2]>,
    /// Côté d'une pile selon la hauteur, jusqu'à `merge`.
    pub pier: Vec<[f32; 2]>,
    /// Hauteur où les quatre piles se rejoignent en un seul fût.
    pub merge: f32,
    /// Plateformes : `[hauteur, épaisseur]` (m) ; leur demi-côté suit `outline`.
    pub floors: Vec<[f32; 2]>,
    /// Haut du fût et haut de l'antenne (m).
    pub top: f32,
    pub antenna: f32,
    /// Hauteur des panneaux du treillis (m) ; membrures et croisillons : section (m).
    pub panel: f32,
    pub chord: f32,
    pub brace: f32,
    /// Clé des grands arcs entre les piles (m), sous le premier étage.
    pub arch_crown: f32,
    /// Socles de pierre au pied des piles : hauteur (m) et couleur.
    pub plinth: f32,
    pub stone: [f32; 3],
}

/// Arc de triomphe. Les grandes arches percent les faces de `width` m, les petites celles de
/// `depth` m.
#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct ArchSpec {
    pub width: f32,
    pub depth: f32,
    pub height: f32,
    /// Grande arche : largeur et hauteur sous clé (m).
    pub big: [f32; 2],
    /// Petite arche : largeur et hauteur sous clé (m).
    pub small: [f32; 2],
    /// Corniche : bas et haut (m) ; l'attique va du haut de la corniche au sommet.
    pub cornice: [f32; 2],
}

/// Fontaine : un bassin rond, une colonne et des vasques `[hauteur, rayon]` (m).
#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct FountainSpec {
    pub basin: f32,
    pub rim: f32,
    pub column: f32,
    pub bowls: Vec<[f32; 2]>,
    /// Couleur du bronze (vasques, colonne) ; `color` du monument : la pierre du bassin.
    pub bronze: [f32; 3],
}

impl Monument {
    /// Tous les pieds du monument.
    pub fn feet(&self) -> impl Iterator<Item = [f32; 2]> + '_ {
        std::iter::once(self.at).chain(self.also_at.iter().copied())
    }

    /// Rayon au sol (m) autour d'un pied où rien d'autre ne doit pousser (arbres, socles BD TOPO).
    pub fn clear_radius(&self) -> f32 {
        let parts = self.parts.iter().flatten();
        let base = parts.map(|s| s[0].hypot(s[2]) + s[3]).fold(0.0, f32::max);
        match &self.style {
            Some(MonumentStyle::Lattice(l)) => l.outline.first().map_or(base, |p| p[1] * 1.45),
            Some(MonumentStyle::Arch(a)) => a.width.hypot(a.depth) / 2.0 + 3.0,
            Some(MonumentStyle::Fountain(f)) => f.basin + 2.0,
            Some(MonumentStyle::Column(c)) => c.steps[0] * std::f32::consts::SQRT_2 + 1.0,
            None => base + 1.0,
        }
    }

    fn validate(&self) -> Result<(), String> {
        let unit = |c: &[f32; 3]| c.iter().all(|v| (0.0..=1.0).contains(v));
        let ok = (3..=32).contains(&self.sides)
            && (self.style.is_some() || !self.parts.is_empty())
            && self.parts.iter().all(|p| p.len() >= 2)
            && self.parts.iter().flatten().all(|s| s[3] >= 0.0)
            && unit(&self.color)
            && self.part_colors.iter().all(unit)
            && (0.0..=1.0).contains(&self.metallic)
            && (0.0..=1.0).contains(&self.roughness);
        if !ok {
            return Err(format!(
                "monuments : « {} » a besoin de 3 à 32 côtés, de 2 sections par morceau (ou d'un style) et de couleurs de 0 à 1",
                self.name
            ));
        }
        let fail = |what: &str| Err(format!("monuments : « {} » : {what}", self.name));
        match &self.style {
            Some(MonumentStyle::Lattice(l)) => {
                let rising =
                    |v: &[[f32; 2]]| v.len() >= 2 && v.windows(2).all(|w| w[1][0] > w[0][0]);
                if !rising(&l.outline)
                    || !rising(&l.pier)
                    || l.merge <= 0.0
                    || l.top <= l.merge
                    || l.antenna < l.top
                    || l.panel <= 0.0
                    || l.chord <= 0.0
                    || l.brace <= 0.0
                    || !unit(&l.stone)
                {
                    return fail(
                        "treillis : profils croissants, fût au-dessus des piles, tailles > 0",
                    );
                }
            }
            Some(MonumentStyle::Arch(a)) => {
                let fits = a.big[0] < a.width
                    && a.small[0] < a.depth
                    && a.big[1] < a.cornice[0]
                    && a.small[1] < a.big[1] - a.big[0] / 2.0
                    && a.cornice[0] < a.cornice[1]
                    && a.cornice[1] < a.height
                    && a.small[1] > a.small[0] / 2.0
                    && a.big[1] > a.big[0] / 2.0;
                if !fits {
                    return fail("arc : les arches doivent tenir sous la corniche, dans le bloc");
                }
            }
            Some(MonumentStyle::Fountain(f))
                if f.basin <= 0.0
                    || f.rim <= 0.0
                    || f.column <= 0.0
                    || f.bowls.is_empty()
                    || !unit(&f.bronze) =>
            {
                return fail("fontaine : bassin, margelle, colonne et vasques > 0");
            }
            Some(MonumentStyle::Column(c)) => {
                let base = c.steps[1] + c.pedestal[1];
                let fits = c.steps.iter().chain(&c.pedestal).all(|v| *v > 0.0)
                    && c.pedestal[0] < c.steps[0]
                    && c.shaft[0] < c.pedestal[0]
                    && c.shaft[1] > 0.0
                    && c.shaft[1] <= c.shaft[0]
                    && c.shaft[2] > base
                    && c.turns > 0.0
                    && c.capital[0] > c.shaft[1]
                    && c.capital[1] > 0.0
                    && c.lantern.iter().all(|v| *v > 0.0)
                    && c.lantern[0] < c.capital[0]
                    && c.statue > 0.0
                    && unit(&c.stone);
                if !fits {
                    return fail(
                        "colonne : marches > socle > fût, chapiteau plus large que le fût, tailles > 0",
                    );
                }
            }
            Some(MonumentStyle::Fountain(_)) | None => {}
        }
        Ok(())
    }
}

#[derive(Deserialize, Debug, Clone)]
pub struct CityProfile {
    pub id: String,
    /// Nom affiché.
    pub name: String,
    /// Code pays ISO 3166-1 alpha-2.
    pub country: String,
    pub play_bbox: BBox,
    pub data_bbox: BBox,
    pub origin: LonLat,
    /// Nom (sans casse, tiret = espace) de la place où le joueur apparaît ; repli : la mairie.
    pub spawn_square: String,
    /// Point d'apparition exact, si le centre de la place est occupé (statue, colonne).
    #[serde(default)]
    pub spawn: Option<LonLat>,
    /// Nom OSM de l'église qui reçoit un clocher à flèche.
    #[serde(default)]
    pub church_spire: Option<String>,
    #[serde(default)]
    pub monuments: Vec<Monument>,
    /// Arbres à couronne ronde (platanes) au lieu de conifères.
    #[serde(default)]
    pub round_trees: bool,
    /// Peinture du mobilier en fonte (bancs, lampadaires, kiosques), sRGB de 0 à 1. Absent :
    /// gris anthracite.
    #[serde(default)]
    pub street_paint: Option<[f32; 3]>,
    pub garage: LonLat,
    pub hospital: LonLat,
    /// Source des bâtiments : `bdtopo` (France). Les autres sources viendront avec la ville.
    pub buildings_source: String,
    pub raw_dir: String,
    /// Dossier des missions (`*.json`, jouées dans l'ordre des noms de fichiers).
    pub missions_dir: String,
    /// Vrai pour la ville jouée avant les sauvegardes par ville : elle garde `save.json`.
    #[serde(default)]
    pub legacy_save: bool,
    pub attribution: String,
    pub bench_spots: Vec<BenchSpot>,
    /// Destination posée par le banc dès le début `[x, z]`.
    pub bench_waypoint: [f32; 2],
    /// Circuit de la course de rue, départ en premier (mètres).
    pub race_circuit: Vec<[f32; 2]>,
    pub estates: Vec<Estate>,
    pub venues: Vec<Venue>,
    pub signs: Signs,
    /// Style des façades (P65).
    #[serde(default)]
    pub facade_style: FacadeStyle,
    /// Relief en silhouette à l'horizon (P66).
    #[serde(default)]
    pub horizon: Option<HorizonConfig>,
    /// Zone élargie (≈ +1 km autour de `data_bbox`) pour les bâtiments lointains (P66).
    #[serde(default)]
    pub horizon_bbox: Option<BBox>,
    /// Aéroport et base militaire hors de la ville (facultatif, voir `airfield`).
    #[serde(default)]
    pub airfield: Option<AirfieldProfile>,
    /// Rendu réaliste (qualité Cinéma, `./start.sh --realiste`). Absent : Cinéma retombe sur Ultra.
    #[serde(default)]
    pub cinema: Option<CinemaStyle>,
    /// Quartiers ajoutés hors des données : avenues, places, ponts (facultatif, voir `district`).
    #[serde(default)]
    pub districts: Option<crate::district::DistrictsProfile>,
    /// Hauteur des quais au-dessus de l'eau (m) : tirant d'air sous les ponts. Défaut 1,5 m.
    #[serde(default = "default_quay_height")]
    pub quay_height: f32,
    /// Bateaux amarrés le long des quais, que le joueur peut piloter (facultatif).
    #[serde(default)]
    pub boats: Vec<Mooring>,
    /// Parcours sur l'eau `[x, z]` (m), suivi par le scénario `boat` : du milieu d'une arche au
    /// milieu de la suivante (facultatif).
    #[serde(default)]
    pub boat_route: Vec<[f32; 2]>,
    // Champ réservé, vide pour l'instant : plans de l'écran titre (P77).
    #[serde(default)]
    pub title_shots: Vec<serde_json::Value>,
}

/// Lit un profil et refuse une zone invalide avec un message clair.
pub fn parse(json: &str) -> Result<CityProfile, String> {
    let p: CityProfile =
        serde_json::from_str(json).map_err(|e| format!("profil illisible : {e}"))?;
    p.validate()?;
    Ok(p)
}

impl CityProfile {
    pub fn validate(&self) -> Result<(), String> {
        let id_ok = !self.id.is_empty()
            && self
                .id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        if !id_ok {
            return Err(format!(
                "id « {} » invalide : minuscules, chiffres et _ seulement",
                self.id
            ));
        }
        for (name, b) in [
            ("play_bbox", Some(&self.play_bbox)),
            ("data_bbox", Some(&self.data_bbox)),
            ("horizon_bbox", self.horizon_bbox.as_ref()),
        ] {
            let Some(b) = b else { continue };
            let in_range = (-180.0..=180.0).contains(&b.west)
                && (-180.0..=180.0).contains(&b.east)
                && (-90.0..=90.0).contains(&b.south)
                && (-90.0..=90.0).contains(&b.north);
            if !in_range {
                return Err(format!(
                    "{name} : longitude ou latitude hors des bornes du globe"
                ));
            }
            if b.west >= b.east || b.south >= b.north {
                return Err(format!(
                    "{name} : il faut ouest < est et sud < nord (reçu {:?})",
                    b.array()
                ));
            }
        }
        if !self.data_bbox.contains_box(&self.play_bbox) {
            return Err(
                "data_bbox doit contenir play_bbox (zone des données = zone jouable + marge)"
                    .into(),
            );
        }
        if let Some(hb) = &self.horizon_bbox
            && !hb.contains_box(&self.data_bbox)
        {
            return Err(
                "horizon_bbox doit contenir data_bbox (anneau extérieur pour l'horizon)".into(),
            );
        }
        for (name, p) in [
            ("origin", Some(&self.origin)),
            ("garage", Some(&self.garage)),
            ("hospital", Some(&self.hospital)),
            ("spawn", self.spawn.as_ref()),
        ] {
            let Some(p) = p else { continue };
            if !self.play_bbox.contains(p.lon, p.lat) {
                return Err(format!("{name} : hors de la zone jouable (play_bbox)"));
            }
        }
        if !(MIN_BENCH_SPOTS..=MAX_BENCH_SPOTS).contains(&self.bench_spots.len()) {
            return Err(format!(
                "bench_spots : entre {MIN_BENCH_SPOTS} et {MAX_BENCH_SPOTS} endroits (les rôles du banc sont liés aux indices)"
            ));
        }
        if self.race_circuit.len() < 3 {
            return Err("race_circuit : au moins 3 points".into());
        }
        let banks = &self.signs.banks;
        let name_ok =
            |n: &String| !n.is_empty() && n.chars().all(|c| c.is_ascii_uppercase() || c == ' ');
        let distinct = banks[0] != banks[1] && banks[0] != banks[2] && banks[1] != banks[2];
        if !banks.iter().all(name_ok) || !distinct {
            return Err(
                "signs.banks : trois noms distincts, en majuscules sans accent (A à Z et espaces)"
                    .into(),
            );
        }
        if self.estates.is_empty() || self.venues.is_empty() {
            return Err("estates et venues ne peuvent pas être vides".into());
        }
        if let Some(e) = self
            .estates
            .iter()
            .find(|e| !matches!(e.kind.as_str(), "home" | "garage"))
        {
            return Err(format!(
                "estates : « {} » a un kind inconnu « {} » (home ou garage)",
                e.id, e.kind
            ));
        }
        if let Some(v) = self
            .venues
            .iter()
            .find(|v| !matches!(v.stock.as_str(), "dealer" | "paint" | "arms"))
        {
            return Err(format!(
                "venues : « {} » a un stock inconnu « {} » (dealer, paint ou arms)",
                v.name, v.stock
            ));
        }
        self.facade_style.validate()?;
        self.monuments.iter().try_for_each(Monument::validate)?;
        if self
            .street_paint
            .is_some_and(|c| !c.iter().all(|v| (0.0..=1.0).contains(v)))
        {
            return Err("street_paint : trois composantes de 0 à 1".into());
        }
        if let Some(h) = &self.horizon {
            h.validate()?;
        }
        if let Some(a) = &self.airfield {
            a.validate()?;
        }
        if !(0.5..=12.0).contains(&self.quay_height) {
            return Err("quay_height : entre 0,5 et 12 m au-dessus de l'eau".into());
        }
        if self
            .boats
            .iter()
            .any(|b| !b.at.iter().chain([&b.yaw]).all(|v| v.is_finite()))
        {
            return Err("boats : positions et caps finis".into());
        }
        if self.boat_route.iter().flatten().any(|v| !v.is_finite()) {
            return Err("boat_route : points finis".into());
        }
        if let Some(d) = &self.districts {
            d.validate()?;
        }
        if !matches!(self.buildings_source.as_str(), "bdtopo") {
            return Err(format!(
                "buildings_source « {} » inconnue (seule « bdtopo » est codée)",
                self.buildings_source
            ));
        }
        if let Some(m) = self.cinema.as_ref().and_then(|c| c.materials.as_ref()) {
            let tiles = [
                m.asphalt_tile,
                m.sidewalk_tile,
                m.ground_tile,
                m.grass_tile,
                m.stone_tile,
            ];
            if m.dir.is_empty() || tiles.iter().any(|t| !t.is_finite() || *t < 0.0) {
                return Err(
                    "cinema.materials : dossier non vide et côtés de texture positifs (m)".into(),
                );
            }
        }
        Ok(())
    }

    /// Chemin relatif (depuis la racine du dépôt) de la carte générée.
    pub fn map_path(&self) -> String {
        map_path(&self.id)
    }

    /// `[ouest, sud, est, nord]` de la zone de données, pour `tools/fetch_data.sh`.
    pub fn print_bbox(&self) -> String {
        let [w, s, e, n] = self.data_bbox.array();
        format!("{w} {s} {e} {n}")
    }

    /// `horizon_bbox` suivie de `data_bbox` (`hw hs he hn dw ds de dn`), pour `fetch_data.sh --horizon`.
    pub fn print_horizon_bbox(&self) -> Option<String> {
        let h = self.horizon_bbox?;
        let [hw, hs, he, hn] = h.array();
        let [dw, ds, de, dn] = self.data_bbox.array();
        Some(format!("{hw} {hs} {he} {hn} {dw} {ds} {de} {dn}"))
    }
}

/// Chemin relatif de la carte d'une ville : `assets/map/<id>.json`. Une seule fonction pour le
/// code et pour les tests.
pub fn map_path(id: &str) -> String {
    format!("assets/map/{id}.json")
}

/// Chemin relatif du profil d'une ville.
pub fn profile_path(id: &str) -> String {
    format!("assets/cities/{id}.json")
}

/// Racine du dépôt, telle que ce crate la voit à la compilation (outils et tests).
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Profil lu depuis le dépôt (outils et tests).
pub fn load_from_repo(id: &str) -> Result<CityProfile, String> {
    let path = repo_root().join(profile_path(id));
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("profil {} introuvable : {e}", path.display()))?;
    parse(&text)
}

/// La carte de la ville par défaut, pour les tests des deux crates (noms neutres).
pub fn default_map_file() -> PathBuf {
    repo_root().join(map_path(DEFAULT_CITY))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default() -> CityProfile {
        load_from_repo(DEFAULT_CITY).expect("profil par défaut")
    }

    /// Le profil du dépôt sous forme de JSON modifiable.
    fn json() -> serde_json::Value {
        let text = std::fs::read_to_string(repo_root().join(profile_path(DEFAULT_CITY)))
            .expect("profil présent");
        serde_json::from_str(&text).expect("json")
    }

    #[test]
    fn default_profile_is_read_and_valid() {
        let p = default();
        assert_eq!(p.id, DEFAULT_CITY);
        assert_eq!(p.bench_spots.len(), 20, "le banc a vingt endroits");
        assert_eq!(p.estates.len(), 3);
        assert_eq!(p.venues.len(), 3);
        assert!(p.race_circuit.len() >= 3);
        assert_eq!(p.map_path(), format!("assets/map/{}.json", p.id));
        assert!(p.horizon.is_some() && p.horizon_bbox.is_some());
        assert_eq!(
            p.title_shots.len(),
            3,
            "trois travellings pour le titre (P77)"
        );
        assert_eq!(p.facade_style.recess_depth, 0.3);
    }

    #[test]
    fn horizon_config_and_bbox_are_checked() {
        let mut j = json();
        j["horizon_bbox"]["west"] =
            serde_json::json!(j["data_bbox"]["west"].as_f64().unwrap() + 0.001);
        let err = parse(&j.to_string()).expect_err("horizon_bbox plus petite que data_bbox");
        assert!(err.contains("horizon_bbox"), "{err}");

        let mut j = json();
        j["horizon"]["ridges"][0]["span_deg"] = serde_json::json!(0.0);
        assert!(
            parse(&j.to_string())
                .expect_err("span nul")
                .contains("span_deg")
        );

        let mut j = json();
        j["horizon"]["ridges"][0]["azimuth_deg"] = serde_json::json!(-1.0);
        assert!(
            parse(&j.to_string())
                .expect_err("azimut hors intervalle")
                .contains("azimuth_deg")
        );

        let mut j = json();
        j.as_object_mut().expect("objet").remove("horizon");
        j.as_object_mut().expect("objet").remove("horizon_bbox");
        assert!(parse(&j.to_string()).is_ok());
    }

    #[test]
    fn invalid_zone_is_refused_with_a_clear_message() {
        let mut j = json();
        j["play_bbox"]["west"] = j["play_bbox"]["east"].clone();
        let err = parse(&j.to_string()).expect_err("ouest = est");
        assert!(
            err.contains("play_bbox") && err.contains("ouest < est"),
            "{err}"
        );

        let mut j = json();
        j["data_bbox"]["west"] =
            serde_json::json!(j["play_bbox"]["west"].as_f64().unwrap() + 0.001);
        let err = parse(&j.to_string()).expect_err("données plus petites que la zone jouable");
        assert!(err.contains("data_bbox"), "{err}");

        let mut j = json();
        j["play_bbox"]["north"] = serde_json::json!(95.0);
        assert!(
            parse(&j.to_string())
                .expect_err("latitude")
                .contains("bornes du globe")
        );

        let mut j = json();
        j["garage"]["lat"] = serde_json::json!(0.0);
        assert!(
            parse(&j.to_string())
                .expect_err("garage")
                .contains("garage")
        );

        let mut j = json();
        j["id"] = serde_json::json!("Ville Test ../");
        assert!(parse(&j.to_string()).expect_err("id").contains("id"));
        assert!(parse("{}").expect_err("vide").contains("illisible"));

        let mut j = json();
        j["signs"]["banks"][1] = j["signs"]["banks"][0].clone();
        assert!(
            parse(&j.to_string())
                .expect_err("banques")
                .contains("signs.banks")
        );

        let mut j = json();
        j["signs"]["banks"][0] = serde_json::json!("Banque é");
        assert!(
            parse(&j.to_string())
                .expect_err("banques")
                .contains("signs.banks")
        );

        let mut j = json();
        j["estates"][0]["kind"] = serde_json::json!("palace");
        assert!(parse(&j.to_string()).expect_err("kind").contains("kind"));

        let mut j = json();
        j["venues"][0]["stock"] = serde_json::json!("zoo");
        assert!(parse(&j.to_string()).expect_err("stock").contains("stock"));

        let mut j = json();
        j["bench_spots"]
            .as_array_mut()
            .expect("tableau")
            .truncate(3);
        assert!(
            parse(&j.to_string())
                .expect_err("banc")
                .contains("bench_spots")
        );
    }

    #[test]
    fn print_bbox_gives_west_south_east_north() {
        let p = default();
        let parts: Vec<f64> = p
            .print_bbox()
            .split(' ')
            .map(|v| v.parse().expect("nombre"))
            .collect();
        assert_eq!(parts, p.data_bbox.array());
    }

    #[test]
    fn facade_style_is_read_and_checked() {
        let p = default();
        assert!(p.facade_style.shutter_share > 0.0 && !p.facade_style.shutter_colors.is_empty());
        // Un profil sans le champ reste valide : toutes les options sont éteintes.
        let mut j = json();
        j.as_object_mut().expect("objet").remove("facade_style");
        let q = parse(&j.to_string()).expect("profil sans facade_style");
        assert_eq!(q.facade_style.shutter_share, 0.0);
        assert_eq!(q.facade_style.balcony_share, 0.0);

        let mut j = json();
        j["facade_style"]["balcony_share"] = serde_json::json!(1.5);
        let err = parse(&j.to_string()).expect_err("part > 1");
        assert!(err.contains("balcony_share"), "{err}");

        let mut j = json();
        j["facade_style"]["shutter_colors"] = serde_json::json!([]);
        let err = parse(&j.to_string()).expect_err("volets sans couleur");
        assert!(err.contains("shutter_colors"), "{err}");

        let mut j = json();
        j["facade_style"]["room_colors"] = serde_json::json!([[2.0, 0.0, 0.0]]);
        assert!(parse(&j.to_string()).is_err());

        let mut j = json();
        j["monuments"] = serde_json::json!([
            {"name": "Tour", "at": [0, 0], "color": [1, 1, 1], "sides": 4, "parts": [[[0, 0, 0, 1]]]}
        ]);
        let err = parse(&j.to_string()).expect_err("une seule section");
        assert!(err.contains("monuments"), "{err}");

        let mut j = json();
        j["facade_style"]["roof_colors"] = serde_json::json!([[0.5, 0.5, 2.0]]);
        let err = parse(&j.to_string()).expect_err("couleur de toit");
        assert!(err.contains("roof_colors"), "{err}");
    }

    #[test]
    fn cinema_materials_are_checked_and_shipped() {
        let mut j = json();
        j["cinema"] = serde_json::json!({"materials": {"dir": "", "asphalt_tile": 3.0}});
        let err = parse(&j.to_string()).expect_err("dossier vide");
        assert!(err.contains("cinema.materials"), "{err}");
        j["cinema"] = serde_json::json!({"materials": {"dir": "x", "stone_tile": -1.0}});
        assert!(parse(&j.to_string()).is_err());
        // Chaque ville livrée qui demande des matières a au moins une texture dans le dossier.
        for file in std::fs::read_dir(repo_root().join("assets/cities")).expect("assets/cities") {
            let path = file.expect("fichier").path();
            let id = path.file_stem().and_then(|s| s.to_str()).expect("nom");
            let p = load_from_repo(id).unwrap_or_else(|e| panic!("{id} : {e}"));
            let Some(m) = p.cinema.and_then(|c| c.materials) else {
                continue;
            };
            let dir = repo_root().join("assets").join(&m.dir);
            let found = ["asphalt", "sidewalk", "ground", "grass", "stone"]
                .iter()
                .any(|n| dir.join(format!("{n}_nrm.png")).is_file());
            assert!(found, "{id} : aucune texture dans {}", dir.display());
        }
    }

    #[test]
    fn every_shipped_city_has_a_valid_profile_and_a_map() {
        let dir = repo_root().join("assets/cities");
        for file in std::fs::read_dir(dir).expect("assets/cities") {
            let path = file.expect("fichier").path();
            let id = path.file_stem().and_then(|s| s.to_str()).expect("nom");
            let p = load_from_repo(id).unwrap_or_else(|e| panic!("{id} : {e}"));
            assert_eq!(p.id, id);
            // Le relief est un décor plat : on ne doit jamais pouvoir le rejoindre.
            if let (Some(h), Some(a)) = (&p.horizon, &p.airfield) {
                for corner in [a.min, a.max, [a.min[0], a.max[1]], [a.max[0], a.min[1]]] {
                    let far = corner[0].hypot(corner[1]);
                    assert!(far < h.distance, "{id} : terrain jusqu'à {far} m");
                }
            }
            let text = std::fs::read_to_string(repo_root().join(p.map_path())).expect("carte");
            let map: crate::types::MapFile = serde_json::from_str(&text).expect("carte lisible");
            // Le jeu fait un mur de chaque arête du contour jouable : un pli serait un mur
            // invisible en pleine rue.
            let ring = &map.outline;
            for i in 0..ring.len() {
                let [a, b, c] = [0, 1, 2].map(|k| ring[(i + k) % ring.len()]);
                let dir = |p: [f32; 2], q: [f32; 2]| {
                    let len = (q[0] - p[0]).hypot(q[1] - p[1]).max(1e-6);
                    [(q[0] - p[0]) / len, (q[1] - p[1]) / len]
                };
                let (u, v) = (dir(a, b), dir(b, c));
                assert!(u[0] * v[0] + u[1] * v[1] > -0.999, "{id} : pli en {b:?}");
            }
            // Aucune boîte d'horizon, sans collider, dans la zone jouable.
            let play = map.play_ring();
            for b in &map.horizon_buildings {
                let seen = crate::buildings::footprint_points(b)
                    .any(|q| crate::district::inside(&play, q));
                assert!(!seen, "{id} : boîte d'horizon en {:?}", b.center);
            }
        }
    }
}
