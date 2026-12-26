//! Catalogue des voitures (P31) : marques inventées, modèles, rareté par quartier, peinture.
//! Données et tirages purs (sans ECS), testés ; `parked` et `paint` les appliquent.

use super::control::Handling;
use super::imported;
use crate::core::VehicleKind;

/// Une marque inventée (aucun rapport avec un constructeur réel) et sa couleur signature (sRGB).
pub struct Brand {
    pub name: &'static str,
    pub color: [u8; 3],
}

pub const BRANDS: [Brand; 6] = [
    Brand {
        name: "Aurelle",
        color: [200, 40, 60],
    },
    Brand {
        name: "Corvane",
        color: [45, 95, 200],
    },
    Brand {
        name: "Sylvane",
        color: [40, 140, 90],
    },
    Brand {
        name: "Orvik",
        color: [235, 150, 30],
    },
    Brand {
        name: "Brézan",
        color: [235, 210, 40],
    },
    Brand {
        name: "Tavel",
        color: [185, 190, 200],
    },
];

/// Une teinte courante que n'importe quelle voiture peut avoir, et sa part dans la rue.
pub struct Shade {
    pub name: &'static str,
    pub color: [u8; 3],
    /// Poids de tirage (les poids sont relatifs, leur somme n'a pas besoin de faire 1).
    pub weight: f32,
}

const fn shade(name: &'static str, color: [u8; 3], weight: f32) -> Shade {
    Shade {
        name,
        color,
        weight,
    }
}

/// Teintes de la rue, à peu près dans les proportions du parc européen (gris, blanc et noir en
/// tête, puis bleu, argent, rouge, quelques verts et bruns). Les trois premières gardent leur
/// indice d'avant (6, 7, 8) : les voitures sauvegardées au garage ne changent pas de couleur.
pub const SHADES: [Shade; 15] = [
    shade("Blanc", [236, 236, 238], 15.0),
    shade("Noir", [36, 37, 42], 16.0),
    shade("Gris", [120, 124, 132], 12.0),
    shade("Argent", [178, 182, 188], 9.0),
    shade("Gris anthracite", [62, 65, 71], 12.0),
    shade("Blanc nacré", [242, 238, 226], 5.0),
    shade("Bleu nuit", [24, 36, 72], 5.0),
    shade("Bleu", [40, 84, 160], 4.0),
    shade("Bleu ciel", [120, 160, 200], 1.5),
    shade("Rouge", [170, 26, 28], 4.0),
    shade("Bordeaux", [96, 20, 32], 2.0),
    shade("Vert sapin", [30, 70, 50], 1.5),
    shade("Beige", [196, 180, 150], 1.5),
    shade("Marron", [92, 64, 44], 1.5),
    shade("Orange", [214, 104, 32], 0.6),
];

/// Palette des peintures : d'abord la couleur signature de chaque marque (même indice que
/// `BRANDS`), puis les teintes courantes (`SHADES`). Une peinture = un indice dans ce tableau.
pub fn palette() -> Vec<[u8; 3]> {
    BRANDS
        .iter()
        .map(|b| b.color)
        .chain(SHADES.iter().map(|s| s.color))
        .collect::<Vec<_>>()
}

/// Part des voitures peintes dans la couleur de leur marque (les autres : une teinte courante).
/// Elle valait 0,6 avant : un même modèle sortait alors 6 fois sur 10 dans la même couleur, et
/// seulement en 4 couleurs en tout.
pub const SIGNATURE_SHARE: f32 = 0.12;

/// Un modèle du catalogue.
pub struct Spec {
    /// Indice dans `BRANDS`.
    pub brand: usize,
    pub name: &'static str,
    pub kind: VehicleKind,
    /// Modèle importé (indice dans `imported::catalog`) ; `None` : voiture générée par le code.
    pub import: Option<usize>,
    /// Faux pour le taxi : il garde sa peinture jaune d'origine.
    pub paintable: bool,
    /// Prix de recel (€) : plus la voiture est rare, plus elle rapporte.
    pub value: u32,
    pub handling: Handling,
    /// Poids de tirage dans un quartier ordinaire et dans un quartier chic (quais, place).
    pub common: f32,
    pub luxe: f32,
}

const fn handling(speed: f32, accel: f32, brake: f32, grip: f32, steer: f32) -> Handling {
    Handling {
        speed,
        accel,
        brake,
        grip,
        steer,
    }
}

pub const SPECS: [Spec; 20] = [
    Spec {
        brand: 0,
        name: "Pia",
        kind: VehicleKind::City,
        import: None,
        paintable: true,
        value: 800,
        handling: handling(1.0, 1.0, 1.0, 1.0, 1.0),
        common: 0.30,
        luxe: 0.05,
    },
    Spec {
        brand: 5,
        name: "Cité",
        kind: VehicleKind::City,
        import: None,
        paintable: true,
        value: 900,
        handling: handling(1.0, 1.0, 1.0, 1.0, 1.0),
        common: 0.20,
        luxe: 0.05,
    },
    Spec {
        brand: 1,
        name: "Altis",
        kind: VehicleKind::Sedan,
        import: None,
        paintable: true,
        value: 1500,
        handling: handling(1.05, 0.95, 1.0, 1.0, 1.0),
        common: 0.20,
        luxe: 0.12,
    },
    Spec {
        brand: 2,
        name: "Terra",
        kind: VehicleKind::Suv,
        import: None,
        paintable: true,
        value: 2500,
        handling: handling(0.95, 0.9, 1.0, 0.9, 0.9),
        common: 0.12,
        luxe: 0.12,
    },
    Spec {
        brand: 5,
        name: "Cité Taxi",
        kind: VehicleKind::Taxi,
        import: None,
        paintable: false,
        value: 1200,
        handling: handling(1.0, 1.0, 1.0, 1.0, 1.0),
        common: 0.05,
        luxe: 0.08,
    },
    Spec {
        brand: 1,
        name: "Fret",
        kind: VehicleKind::Van,
        import: None,
        paintable: true,
        value: 2000,
        handling: handling(0.85, 0.7, 0.9, 0.85, 0.8),
        common: 0.06,
        luxe: 0.0,
    },
    Spec {
        brand: 2,
        name: "Cargo",
        kind: VehicleKind::Truck,
        import: None,
        paintable: true,
        value: 3000,
        handling: handling(0.75, 0.55, 0.8, 0.75, 0.7),
        common: 0.02,
        luxe: 0.0,
    },
    Spec {
        brand: 0,
        name: "Vela",
        kind: VehicleKind::Sports,
        import: None,
        paintable: true,
        value: 6000,
        handling: handling(1.35, 1.5, 1.1, 1.2, 1.05),
        common: 0.03,
        luxe: 0.20,
    },
    Spec {
        brand: 3,
        name: "Royal",
        kind: VehicleKind::LuxurySuv,
        import: None,
        paintable: true,
        value: 8000,
        handling: handling(1.15, 1.2, 1.0, 1.0, 0.95),
        common: 0.02,
        luxe: 0.25,
    },
    Spec {
        brand: 4,
        name: "R1",
        kind: VehicleKind::Race,
        import: None,
        paintable: true,
        value: 15000,
        handling: handling(1.6, 1.9, 1.2, 1.3, 1.1),
        common: 0.004,
        luxe: 0.10,
    },
    // Voitures importées. À la suite : les garages sauvegardés gardent leurs indices.
    Spec {
        brand: 0,
        name: "Mina",
        kind: VehicleKind::City,
        import: Some(imported::COMPACT),
        paintable: true,
        value: 700,
        handling: handling(0.92, 0.92, 1.0, 1.0, 1.1),
        common: 0.16,
        luxe: 0.03,
    },
    Spec {
        brand: 5,
        name: "Orée",
        kind: VehicleKind::City,
        import: Some(imported::HATCHBACK),
        paintable: true,
        value: 1100,
        handling: handling(1.03, 1.02, 1.0, 1.0, 1.0),
        common: 0.2,
        luxe: 0.06,
    },
    Spec {
        brand: 1,
        name: "Séane",
        kind: VehicleKind::Sedan,
        import: Some(imported::SEDAN),
        paintable: true,
        value: 1700,
        handling: handling(1.08, 1.0, 1.0, 1.0, 0.98),
        common: 0.15,
        luxe: 0.08,
    },
    Spec {
        brand: 5,
        name: "Vallon",
        kind: VehicleKind::Sedan,
        import: Some(imported::WAGON),
        paintable: true,
        value: 1800,
        handling: handling(1.04, 0.95, 1.0, 1.0, 0.95),
        common: 0.1,
        luxe: 0.06,
    },
    Spec {
        brand: 4,
        name: "Rive",
        kind: VehicleKind::Sports,
        import: Some(imported::COUPE),
        paintable: true,
        value: 6200,
        handling: handling(1.22, 1.3, 1.02, 1.05, 1.0),
        common: 0.05,
        luxe: 0.06,
    },
    Spec {
        brand: 4,
        name: "Furia",
        kind: VehicleKind::Race,
        import: Some(imported::SPORT),
        paintable: true,
        value: 16000,
        handling: handling(1.6, 1.85, 1.2, 1.3, 1.1),
        common: 0.003,
        luxe: 0.08,
    },
    Spec {
        brand: 3,
        name: "Baron",
        kind: VehicleKind::LuxurySuv,
        import: Some(imported::SUV),
        paintable: true,
        value: 8500,
        handling: handling(1.1, 1.1, 1.0, 0.95, 0.9),
        common: 0.04,
        luxe: 0.18,
    },
    Spec {
        brand: 2,
        name: "Rocaille",
        kind: VehicleKind::Suv,
        import: Some(imported::OFFROAD),
        paintable: true,
        value: 2800,
        handling: handling(0.95, 1.0, 1.0, 1.0, 0.95),
        common: 0.06,
        luxe: 0.05,
    },
    Spec {
        brand: 0,
        name: "Tribu",
        kind: VehicleKind::Van,
        import: Some(imported::MINIVAN),
        paintable: true,
        value: 2200,
        handling: handling(0.95, 0.8, 0.95, 0.9, 0.85),
        common: 0.07,
        luxe: 0.04,
    },
    Spec {
        brand: 2,
        name: "Ranch",
        kind: VehicleKind::Truck,
        import: Some(imported::PICKUP),
        paintable: true,
        value: 3200,
        handling: handling(1.0, 0.95, 0.95, 0.88, 0.82),
        common: 0.03,
        luxe: 0.01,
    },
];

impl Spec {
    /// Fiche de proportions (indice dans `fleet`) de ce modèle.
    pub const fn body(&self) -> usize {
        match self.import {
            Some(i) => super::fleet::IMPORTED + i,
            None => super::fleet::body_of(self.kind),
        }
    }

    /// « Aurelle Pia ».
    pub fn full_name(&self) -> String {
        format!("{} {}", BRANDS[self.brand].name, self.name)
    }
}

/// Indice dans `specs` pour un tirage `roll` ∈ [0, 1) dans un quartier de chic `luxury` ∈ [0, 1] :
/// les poids passent de `common` à `luxe` avec le chic.
pub fn pick_spec(specs: &[Spec], luxury: f32, roll: f32) -> usize {
    let l = luxury.clamp(0.0, 1.0);
    let weight = |s: &Spec| s.common * (1.0 - l) + s.luxe * l;
    let total: f32 = specs.iter().map(weight).sum();
    let mut acc = 0.0;
    for (i, s) in specs.iter().enumerate() {
        acc += weight(s) / total;
        if roll < acc {
            return i;
        }
    }
    specs.len() - 1
}

/// Indice de peinture (voir `palette`) : la couleur de la marque, ou une teinte courante tirée
/// selon son poids (`roll2` dans [0, 1[).
pub fn pick_paint(brand: usize, roll: f32, roll2: f32) -> usize {
    if roll < SIGNATURE_SHARE {
        return brand;
    }
    let total: f32 = SHADES.iter().map(|s| s.weight).sum();
    let mut left = roll2.clamp(0.0, 1.0) * total;
    for (i, s) in SHADES.iter().enumerate() {
        left -= s.weight;
        if left < 0.0 {
            return BRANDS.len() + i;
        }
    }
    BRANDS.len() + SHADES.len() - 1
}

/// Points et segments qui rendent un quartier chic : place, mairie, banques, quais.
#[derive(Default)]
pub struct Chic {
    pub points: Vec<[f32; 2]>,
    pub edges: Vec<([f32; 2], [f32; 2])>,
}

/// Distance où le chic est maximal, puis nul (m).
const CHIC_FULL: f32 = 40.0;
const CHIC_NONE: f32 = 150.0;

fn dist_to_segment(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dz * dz;
    let t = if len2 < 1e-9 {
        0.0
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dz) / len2).clamp(0.0, 1.0)
    };
    ((p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dz)).max(0.0)
}

impl Chic {
    /// Chic en `p` : 1 près d'un repère, 0 à plus de `CHIC_NONE`, linéaire entre les deux.
    pub fn at(&self, p: [f32; 2]) -> f32 {
        let near_points = self.points.iter().map(|q| (p[0] - q[0]).hypot(p[1] - q[1]));
        let near_edges = self.edges.iter().map(|&(a, b)| dist_to_segment(p, a, b));
        let d = near_points.chain(near_edges).fold(f32::INFINITY, f32::min);
        ((CHIC_NONE - d) / (CHIC_NONE - CHIC_FULL)).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(luxury: f32, kind: VehicleKind) -> usize {
        (0..10_000)
            .filter(|i| SPECS[pick_spec(&SPECS, luxury, *i as f32 / 10_000.0)].kind == kind)
            .count()
    }

    #[test]
    fn luxury_districts_have_more_expensive_cars() {
        for kind in [
            VehicleKind::Race,
            VehicleKind::LuxurySuv,
            VehicleKind::Sports,
        ] {
            assert!(
                count(1.0, kind) > 3 * count(0.0, kind),
                "{kind:?} : {} vs {}",
                count(1.0, kind),
                count(0.0, kind)
            );
        }
        // Dans un quartier ordinaire, la voiture de course est rarissime, la citadine courante.
        assert!(count(0.0, VehicleKind::Race) < 100);
        assert!(count(0.0, VehicleKind::City) > 4000);
    }

    #[test]
    fn pick_spec_covers_the_whole_roll_range() {
        for l in [0.0, 0.5, 1.0] {
            assert!(pick_spec(&SPECS, l, 0.0) < SPECS.len());
            assert!(pick_spec(&SPECS, l, 0.999_999) < SPECS.len());
        }
    }

    #[test]
    fn rarer_cars_are_worth_more() {
        let value = |k| SPECS.iter().find(|s| s.kind == k).unwrap().value;
        assert!(value(VehicleKind::Race) > value(VehicleKind::LuxurySuv));
        assert!(value(VehicleKind::LuxurySuv) > value(VehicleKind::Sports));
        assert!(value(VehicleKind::Sports) > value(VehicleKind::Suv));
        assert!(value(VehicleKind::Suv) > value(VehicleKind::City));
    }

    /// Le supercar est vraiment plus vif que la camionnette et le camion.
    #[test]
    fn handling_orders_race_over_truck() {
        let h = |k| SPECS.iter().find(|s| s.kind == k).unwrap().handling;
        let (race, van, truck) = (
            h(VehicleKind::Race),
            h(VehicleKind::Van),
            h(VehicleKind::Truck),
        );
        assert!(race.speed > 1.4 && race.accel > 1.7);
        assert!(van.speed < 0.9 && truck.speed < van.speed);
        assert!(truck.accel < van.accel && van.accel < 1.0);
    }

    #[test]
    fn paint_is_signature_or_shade() {
        let n = palette().len();
        assert_eq!(n, BRANDS.len() + SHADES.len());
        assert_eq!(pick_paint(2, 0.05, 0.9), 2);
        for r in [0.2, 0.6, 0.9, 0.999] {
            for r2 in [0.0, 0.5, 0.999_999, 1.0] {
                let p = pick_paint(2, r, r2);
                assert!((BRANDS.len()..n).contains(&p), "{p}");
            }
        }
        // Les anciennes peintures gardent leur indice (sauvegardes du garage).
        assert_eq!(palette()[BRANDS.len()], [236, 236, 238]);
        assert_eq!(palette()[BRANDS.len() + 2], [120, 124, 132]);
    }

    /// Lot 6 : un même modèle sort dans beaucoup de couleurs, aucune ne domine, et les teintes
    /// sobres (blanc, noir, gris, argent) restent majoritaires, comme dans une vraie rue.
    #[test]
    fn one_model_comes_in_many_colors() {
        let mut rng = crate::core::XorShift64::new(7);
        for spec in SPECS.iter().filter(|s| s.paintable) {
            let mut seen = vec![0usize; palette().len()];
            const N: usize = 2000;
            for _ in 0..N {
                seen[pick_paint(spec.brand, rng.next_f32(), rng.next_f32())] += 1;
            }
            let colors = seen.iter().filter(|&&c| c > 0).count();
            let top = *seen.iter().max().unwrap() as f32 / N as f32;
            let sober: usize = (0..6).map(|i| seen[BRANDS.len() + i]).sum();
            assert!(colors >= 12, "{} : {colors} couleurs", spec.name);
            assert!(top < 0.22, "{} : une couleur fait {top:.2}", spec.name);
            assert!(sober as f32 / N as f32 > 0.55, "{} : {sober}", spec.name);
        }
    }

    /// Les dix modèles importés roulent à côté des dix voitures d'origine, et près d'une voiture
    /// sur deux dans la rue est importée.
    #[test]
    fn imported_cars_join_the_original_ones() {
        assert!(SPECS[..10].iter().all(|s| s.import.is_none()));
        let models: Vec<_> = SPECS[10..].iter().filter_map(|s| s.import).collect();
        assert_eq!(models, (0..10).collect::<Vec<_>>());
        for luxury in [0.0, 1.0] {
            let n = (0..10_000)
                .filter(|i| pick_spec(&SPECS, luxury, *i as f32 / 10_000.0) >= 10)
                .count();
            assert!((3_500..6_000).contains(&n), "{n} importées sur 10 000");
        }
        // Garage du joueur, prix, missions : un nom désigne un seul modèle.
        let names: std::collections::HashSet<_> = SPECS.iter().map(Spec::full_name).collect();
        assert_eq!(names.len(), SPECS.len());
    }

    #[test]
    fn chic_falls_off_with_distance() {
        let chic = Chic {
            points: vec![[0.0, 0.0]],
            edges: vec![([100.0, 500.0], [300.0, 500.0])],
        };
        assert_eq!(chic.at([10.0, 0.0]), 1.0);
        assert_eq!(chic.at([300.0, 0.0]), 0.0);
        let mid = chic.at([130.0, 0.0]);
        assert!(mid > 0.0 && mid < 1.0);
        // Un quai : proche d'un segment, loin de ses extrémités.
        assert_eq!(chic.at([200.0, 520.0]), 1.0);
        assert!(chic.at([200.0, 800.0]) == 0.0);
    }

    #[test]
    fn brands_are_invented_and_distinct() {
        let names: std::collections::HashSet<_> = BRANDS.iter().map(|b| b.name).collect();
        assert_eq!(names.len(), BRANDS.len());
        assert!(SPECS.iter().all(|s| s.brand < BRANDS.len()));
    }
}
