//! Catalogue des voitures (P31) : marques inventées, modèles, rareté par quartier, peinture.
//! Données et tirages purs (sans ECS), testés ; `parked` et `paint` les appliquent.

use super::control::Handling;
use super::model::{self, CarModel};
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

/// Couleurs neutres (blanc, noir, gris) que n'importe quelle voiture peut avoir.
const NEUTRALS: [[u8; 3]; 3] = [[236, 236, 238], [36, 37, 42], [120, 124, 132]];

/// Palette des peintures : d'abord la couleur signature de chaque marque (même indice que
/// `BRANDS`), puis les neutres. Une peinture = un indice dans ce tableau.
pub fn palette() -> Vec<[u8; 3]> {
    BRANDS
        .iter()
        .map(|b| b.color)
        .chain(NEUTRALS)
        .collect::<Vec<_>>()
}

/// Part des voitures peintes dans la couleur de leur marque (les autres : un neutre).
pub const SIGNATURE_SHARE: f32 = 0.6;

/// Un modèle du catalogue.
pub struct Spec {
    /// Indice dans `BRANDS`.
    pub brand: usize,
    pub name: &'static str,
    pub kind: VehicleKind,
    pub model: CarModel,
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

pub const SPECS: [Spec; 10] = [
    Spec {
        brand: 0,
        name: "Pia",
        kind: VehicleKind::City,
        model: model::HATCHBACK,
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
        model: model::HATCHBACK,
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
        model: model::SEDAN,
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
        model: model::SUV,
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
        model: model::TAXI,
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
        model: model::VAN,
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
        model: model::TRUCK,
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
        model: model::SPORTS,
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
        model: model::LUXURY_SUV,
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
        model: model::RACE,
        paintable: true,
        value: 15000,
        handling: handling(1.6, 1.9, 1.2, 1.3, 1.1),
        common: 0.004,
        luxe: 0.10,
    },
];

impl Spec {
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

/// Indice de peinture (voir `palette`) : la couleur de la marque, ou un neutre.
pub fn pick_paint(brand: usize, roll: f32, roll2: f32) -> usize {
    if roll < SIGNATURE_SHARE {
        brand
    } else {
        BRANDS.len() + ((roll2 * NEUTRALS.len() as f32) as usize).min(NEUTRALS.len() - 1)
    }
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
    fn paint_is_signature_or_neutral() {
        let n = palette().len();
        assert_eq!(n, BRANDS.len() + NEUTRALS.len());
        assert_eq!(pick_paint(2, 0.1, 0.9), 2);
        for r in [0.6, 0.9, 0.999] {
            for r2 in [0.0, 0.5, 0.999_999] {
                let p = pick_paint(2, r, r2);
                assert!((BRANDS.len()..n).contains(&p), "{p}");
            }
        }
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
