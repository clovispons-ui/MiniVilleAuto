//! Fiche de proportions d'une voiture (P58) : une trentaine de nombres en mètres, lus dans
//! `assets/vehicles/<type>.json` et validés au chargement.
//!
//! Repère du générateur : l'avant est vers +Z, l'origine est au sol, au centre de l'empreinte.
//! Les noms des champs suivent `specs.js` du dépôt `pattssun/GTA-Times-Square` (MIT, voir
//! `assets/CREDITS.md`) : `L` → `length`, `wb` → `wheelbase`, `fo` → `front_overhang`, etc.

use std::path::Path;

use serde::Deserialize;

/// Les dix types, dans l'ordre du showroom. Le nom est celui du fichier JSON.
pub const KINDS: [&str; 10] = [
    "citadine",
    "berline",
    "sportive",
    "suv",
    "suv_luxe",
    "course",
    "taxi",
    "police",
    "camionnette",
    "camion",
];

/// Silhouette : change quelques règles de forme (arrière, caisse).
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    Sedan,
    Hatch,
    Suv,
    Van,
    /// Cabine sur la même surface, plus une caisse en boîte (`cargo`).
    Truck,
}

/// Dessin de la face avant et des feux.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Face {
    /// Calandre chromée à barres entre deux phares étirés.
    #[default]
    Classic,
    /// Petite voiture : grands phares, fente en haut, large prise d'air en bas.
    Small,
    /// Calandre haute à barres verticales, bandeau de feux arrière.
    Luxe,
    /// Phares effilés, prise d'air large, aileron et diffuseur.
    Sport,
    /// Utilitaire : pare-chocs en plastique noir, phares hauts.
    Work,
}

/// Équipement propre à un usage : livrée et gyrophare de la police, enseigne du taxi.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Equipment {
    #[default]
    None,
    Police,
    Taxi,
}

/// Caisse en boîte d'un camion, derrière la cabine.
#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub struct Cargo {
    /// Longueur de la caisse, de l'arrière de la cabine à l'arrière du camion.
    pub length: f32,
    /// Hauteur du dessus de la caisse, depuis le sol.
    pub top: f32,
    /// Hauteur du plancher de la caisse, depuis le sol.
    pub floor: f32,
    pub width: f32,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct BodySpec {
    pub style: Style,
    // --- dimensions hors tout ---
    pub length: f32,
    pub width: f32,
    /// Hauteur du toit de la voiture (de la cabine pour un camion).
    pub height: f32,
    pub wheelbase: f32,
    /// Distance entre le nez et l'axe de la roue avant.
    pub front_overhang: f32,
    pub wheel_radius: f32,
    pub tyre_width: f32,
    /// Garde au sol du dessous de caisse.
    pub ground_clearance: f32,
    // --- profil vu de côté (z mesuré depuis le centre, vers l'avant) ---
    pub nose_height: f32,
    pub cowl_z: f32,
    pub cowl_height: f32,
    pub belt_rear: f32,
    pub windscreen_top_z: f32,
    pub roof_peak_z: f32,
    pub roof_end_z: f32,
    pub rear_window_base_z: f32,
    pub tail_height: f32,
    // --- bombé des panneaux ---
    pub crown_hood: f32,
    pub crown_deck: f32,
    pub crown_roof: f32,
    pub tumble: f32,
    pub barrel: f32,
    // --- bouts avant et arrière ---
    pub tip_front: f32,
    pub tip_rear: f32,
    pub nose_radius: f32,
    pub tail_radius: f32,
    pub nose_roll: f32,
    pub nose_drop: f32,
    pub nose_bulge: f32,
    pub tail_bulge: f32,
    // --- vitrage ---
    pub b_pillar_z: f32,
    pub side_glass_rear_z: f32,
    #[serde(default = "yes")]
    pub rear_glass: bool,
    // --- détails ---
    #[serde(default = "default_arch_gap")]
    pub arch_gap: f32,
    /// Bas de caisse et passages de roue en plastique noir (SUV, camionnette).
    #[serde(default)]
    pub cladding: bool,
    /// Angle (degrés) au-delà duquel une arête reste vive.
    #[serde(default = "default_crease")]
    pub crease_deg: f32,
    #[serde(default)]
    pub cargo: Option<Cargo>,
    /// Peinture métallisée (reflets plus marqués) ; sinon peinture unie.
    #[serde(default)]
    pub metallic: bool,
    /// Branches des jantes : 5, 6 ou 10 (alliage) ; 0 pour une roue en tôle (taxi, camions).
    #[serde(default = "default_spokes")]
    pub spokes: u8,
    #[serde(default)]
    pub equipment: Equipment,
    #[serde(default)]
    pub face: Face,
}

fn default_spokes() -> u8 {
    5
}

fn yes() -> bool {
    true
}
fn default_arch_gap() -> f32 {
    0.06
}
fn default_crease() -> f32 {
    25.0
}

/// Une règle de borne : nom, valeur, intervalle autorisé.
fn bounds(errors: &mut Vec<String>, name: &str, v: f32, lo: f32, hi: f32) {
    if !v.is_finite() || v < lo || v > hi {
        errors.push(format!("`{name}` = {v} est hors de [{lo}, {hi}]"));
    }
}

impl BodySpec {
    pub fn police(&self) -> bool {
        self.equipment == Equipment::Police
    }
    pub fn z_front(&self) -> f32 {
        self.length / 2.0
    }
    pub fn z_rear(&self) -> f32 {
        -self.length / 2.0
    }
    /// Axe de la roue avant, de la roue arrière.
    pub fn axles(&self) -> (f32, f32) {
        let front = self.z_front() - self.front_overhang;
        (front, front - self.wheelbase)
    }
    /// Hauteur totale : le toit, ou le dessus de la caisse d'un camion.
    pub fn top(&self) -> f32 {
        self.cargo.map_or(self.height, |c| self.height.max(c.top))
    }

    /// Vérifie bornes et cohérence. Renvoie tous les problèmes d'un coup, en français.
    pub fn validate(&self) -> Result<(), String> {
        let mut e = Vec::new();
        let l = self.length;
        bounds(&mut e, "length", l, 3.0, 9.0);
        bounds(&mut e, "width", self.width, 1.5, 2.6);
        bounds(&mut e, "height", self.height, 1.0, 3.4);
        bounds(&mut e, "wheelbase", self.wheelbase, 2.0, 5.5);
        bounds(&mut e, "front_overhang", self.front_overhang, 0.5, 1.4);
        bounds(&mut e, "wheel_radius", self.wheel_radius, 0.25, 0.55);
        bounds(&mut e, "tyre_width", self.tyre_width, 0.15, 0.4);
        bounds(&mut e, "ground_clearance", self.ground_clearance, 0.08, 0.6);
        bounds(&mut e, "nose_height", self.nose_height, 0.3, 1.8);
        bounds(&mut e, "cowl_height", self.cowl_height, 0.5, 2.0);
        bounds(&mut e, "belt_rear", self.belt_rear, 0.6, 2.0);
        bounds(&mut e, "tail_height", self.tail_height, 0.6, 2.0);
        for (n, v) in [
            ("crown_hood", self.crown_hood),
            ("crown_deck", self.crown_deck),
            ("crown_roof", self.crown_roof),
            ("barrel", self.barrel),
            ("nose_bulge", self.nose_bulge),
            ("tail_bulge", self.tail_bulge),
        ] {
            bounds(&mut e, n, v, 0.0, 0.2);
        }
        bounds(&mut e, "tumble", self.tumble, 0.0, 1.0);
        for (n, v) in [
            ("tip_front", self.tip_front),
            ("tip_rear", self.tip_rear),
            ("nose_drop", self.nose_drop),
        ] {
            bounds(&mut e, n, v, 0.2, 1.0);
        }
        bounds(&mut e, "nose_radius", self.nose_radius, 0.1, 1.2);
        bounds(&mut e, "tail_radius", self.tail_radius, 0.05, 1.2);
        bounds(&mut e, "nose_roll", self.nose_roll, 0.1, 1.0);
        bounds(&mut e, "arch_gap", self.arch_gap, 0.02, 0.15);
        bounds(&mut e, "crease_deg", self.crease_deg, 5.0, 80.0);
        if !matches!(self.spokes, 0 | 5 | 6 | 10) {
            e.push(format!(
                "`spokes` = {} : seuls 0, 5, 6 et 10 sont possibles",
                self.spokes
            ));
        }
        let half = l / 2.0;
        for (n, v) in [
            ("cowl_z", self.cowl_z),
            ("windscreen_top_z", self.windscreen_top_z),
            ("roof_peak_z", self.roof_peak_z),
            ("roof_end_z", self.roof_end_z),
            ("rear_window_base_z", self.rear_window_base_z),
            ("b_pillar_z", self.b_pillar_z),
            ("side_glass_rear_z", self.side_glass_rear_z),
        ] {
            bounds(&mut e, n, v, -half, half);
        }
        // Le profil doit se lire de l'avant vers l'arrière : capot, pare-brise, toit, lunette.
        let chain = [
            ("cowl_z", self.cowl_z),
            ("windscreen_top_z", self.windscreen_top_z),
            ("roof_peak_z", self.roof_peak_z),
            ("roof_end_z", self.roof_end_z),
            ("rear_window_base_z", self.rear_window_base_z),
        ];
        for w in chain.windows(2) {
            if w[0].1 < w[1].1 {
                e.push(format!(
                    "`{}` ({}) doit être devant `{}` ({})",
                    w[0].0, w[0].1, w[1].0, w[1].1
                ));
            }
        }
        if self.cowl_z > half - 0.3 {
            e.push(format!(
                "`cowl_z` ({}) laisse moins de 30 cm de capot",
                self.cowl_z
            ));
        }
        if self.rear_window_base_z < -half + 0.1 {
            e.push("`rear_window_base_z` est collé à l'arrière".into());
        }
        // Les roues doivent tenir dans la longueur, et sous la caisse.
        let (zf, zr) = self.axles();
        let r = self.wheel_radius + self.arch_gap;
        if zr - r < -half + 0.05 {
            e.push(format!(
                "la roue arrière (axe z = {zr:.2}) sort de la carrosserie : réduis `wheelbase`"
            ));
        }
        if zf + r > half {
            e.push("la roue avant sort de la carrosserie".into());
        }
        if self.width - 2.0 * self.tyre_width < 0.6 {
            e.push("`tyre_width` est trop grand pour `width`".into());
        }
        if self.height < 2.0 * self.wheel_radius + 0.3 {
            e.push("`height` est trop petit pour la taille des roues".into());
        }
        if self.cowl_height < 2.0 * self.wheel_radius + 0.12 {
            e.push(format!(
                "`cowl_height` ({}) : la caisse passerait sous le haut des roues",
                self.cowl_height
            ));
        }
        if (self.style == Style::Truck) != self.cargo.is_some() {
            e.push("`cargo` est obligatoire pour un camion, et interdit sinon".into());
        }
        if let Some(c) = self.cargo {
            bounds(&mut e, "cargo.length", c.length, 1.0, l - 1.5);
            bounds(&mut e, "cargo.width", c.width, 1.2, self.width);
            bounds(&mut e, "cargo.floor", c.floor, 2.0 * self.wheel_radius, 2.5);
            bounds(&mut e, "cargo.top", c.top, c.floor + 0.8, 4.2);
        }
        if e.is_empty() {
            Ok(())
        } else {
            Err(e.join(" ; "))
        }
    }

    /// Lit et valide `<racine>/vehicles/<id>.json`.
    pub fn load(root: &Path, id: &str) -> Result<BodySpec, String> {
        let path = root.join("vehicles").join(format!("{id}.json"));
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("{} illisible : {e}", path.display()))?;
        Self::parse(&text).map_err(|m| format!("{id}.json : {m}"))
    }

    pub fn parse(text: &str) -> Result<BodySpec, String> {
        let spec: BodySpec = serde_json::from_str(text).map_err(|e| e.to_string())?;
        spec.validate()?;
        Ok(spec)
    }
}
