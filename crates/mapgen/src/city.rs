//! Profil de ville (P55) : tout ce qui change quand on change de ville. Un fichier
//! `assets/cities/<id>.json`, lu par `mapgen` et par le jeu. Aucune valeur propre à une ville
//! ne doit rester dans le code Rust : voir `docs/CHANGER_DE_VILLE.md`.
//!
//! Ce module n'utilise pas Bevy : il est pur et testé.

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// La ville choisie quand on ne passe pas `--city=<id>`. Seul endroit du code qui la nomme.
pub const DEFAULT_CITY: &str = "libourne";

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
        if self.shutter_share > 0.0 && self.shutter_colors.is_empty() {
            return Err("facade_style.shutter_colors : au moins une couleur de volet".into());
        }
        if self.interior_windows && self.room_colors.is_empty() {
            return Err("facade_style.room_colors : au moins une couleur de pièce".into());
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
    pub garage: LonLat,
    pub hospital: LonLat,
    /// Source des bâtiments : `bdtopo` (France). Les autres sources viendront avec la ville.
    pub buildings_source: String,
    pub raw_dir: String,
    pub missions_dir: String,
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
    // Champs réservés, vides pour l'instant : relief de l'horizon et sa zone de données (P66),
    // plans de l'écran titre (P77).
    #[serde(default)]
    pub horizon: Option<serde_json::Value>,
    #[serde(default)]
    pub horizon_bbox: Option<BBox>,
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
            ("play_bbox", &self.play_bbox),
            ("data_bbox", &self.data_bbox),
        ] {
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
        for (name, p) in [
            ("origin", &self.origin),
            ("garage", &self.garage),
            ("hospital", &self.hospital),
        ] {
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
        if !matches!(self.buildings_source.as_str(), "bdtopo") {
            return Err(format!(
                "buildings_source « {} » inconnue (seule « bdtopo » est codée)",
                self.buildings_source
            ));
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
        assert_eq!(p.bench_spots.len(), 15, "le banc a quinze endroits");
        assert_eq!(p.estates.len(), 3);
        assert_eq!(p.venues.len(), 3);
        assert!(p.race_circuit.len() >= 3);
        assert_eq!(p.map_path(), format!("assets/map/{}.json", p.id));
        assert_eq!(p.horizon, None, "champs réservés vides");
        assert_eq!(p.facade_style.recess_depth, 0.3);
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
    }
}
