//! Règles pures de la session (sans Bevy ECS) : argent, évasion, garage, commandes du receleur.

use bevy::math::Vec2;

use crate::core::VehicleKind;
use crate::vehicle::catalog::SPECS;

/// Rayon de la zone du garage (m) et vitesse maximale pour y livrer (m/s).
pub const GARAGE_RADIUS: f32 = 6.0;
pub const DELIVERY_MAX_SPEED: f32 = 4.0;
/// Part de l'argent perdue à chaque arrestation (%).
pub const BUST_FINE_PERCENT: u32 = 20;

/// Montant avec une espace tous les 3 chiffres : 1500 → `1 500`.
pub fn format_money(value: u32) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// Le joueur a semé la police : le niveau tombe à 0 sans arrestation (ni en cours, ni à l'instant).
pub fn escaped(prev_stars: u8, stars: u8, arresting: bool, busted: bool) -> bool {
    prev_stars > 0 && stars == 0 && !arresting && !busted
}

/// Argent restant après une arrestation : `BUST_FINE_PERCENT` % de moins (arrondi à l'euro près
/// en faveur du joueur).
pub fn after_fine(money: u32) -> u32 {
    money - (u64::from(money) * u64::from(BUST_FINE_PERCENT) / 100) as u32
}

/// Voiture dans le cercle du garage et assez lente pour être livrée.
pub fn in_garage(car: Vec2, garage: Vec2, speed: f32) -> bool {
    car.distance(garage) < GARAGE_RADIUS && speed < DELIVERY_MAX_SPEED
}

/// Commande du receleur : il veut ce modèle précis et paie une prime en plus du prix de recel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Order {
    pub kind: VehicleKind,
    pub bonus: u32,
}

/// Modèles qu'on peut commander (pas la police : on n'en vole pas).
pub const ORDERABLE: [VehicleKind; 9] = [
    VehicleKind::City,
    VehicleKind::Sedan,
    VehicleKind::Suv,
    VehicleKind::Sports,
    VehicleKind::LuxurySuv,
    VehicleKind::Race,
    VehicleKind::Taxi,
    VehicleKind::Van,
    VehicleKind::Truck,
];

/// Prix de recel de base d'un type (celui de son modèle le moins cher du catalogue).
pub fn base_value(kind: VehicleKind) -> u32 {
    SPECS
        .iter()
        .filter(|s| s.kind == kind)
        .map(|s| s.value)
        .min()
        .unwrap_or(0)
}

/// Nom de modèle affiché pour un type (le premier du catalogue).
pub fn model_name(kind: VehicleKind) -> String {
    SPECS.iter().find(|s| s.kind == kind).map_or_else(
        || format!("{kind:?}"),
        crate::vehicle::catalog::Spec::full_name,
    )
}

/// Prime : la moitié du prix de recel, arrondie à 50 € (au moins 100).
pub fn bonus_for(kind: VehicleKind) -> u32 {
    ((base_value(kind) / 2 + 25) / 50 * 50).max(100)
}

/// Tire une commande (`roll` dans [0, 1[) autre que `avoid`, le type qu'on vient de livrer.
pub fn pick_order(roll: f32, avoid: Option<VehicleKind>) -> Order {
    let pool: Vec<VehicleKind> = ORDERABLE
        .iter()
        .copied()
        .filter(|k| Some(*k) != avoid)
        .collect();
    let kind = pool[(roll.clamp(0.0, 0.999_9) * pool.len() as f32) as usize];
    Order {
        kind,
        bonus: bonus_for(kind),
    }
}

/// Somme touchée pour une voiture de type `kind` valant `value`, et si la prime est incluse.
pub fn payout(value: u32, order: Option<Order>, kind: VehicleKind) -> (u32, bool) {
    match order {
        Some(o) if o.kind == kind => (value + o.bonus, true),
        _ => (value, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_format() {
        assert_eq!(format_money(0), "0");
        assert_eq!(format_money(800), "800");
        assert_eq!(format_money(1500), "1 500");
        assert_eq!(format_money(1_234_567), "1 234 567");
    }

    #[test]
    fn escape_edge() {
        assert!(escaped(2, 0, false, false));
        assert!(!escaped(0, 0, false, false));
        assert!(!escaped(2, 1, false, false));
        assert!(!escaped(2, 0, true, false), "arrestation en cours");
        assert!(!escaped(2, 0, false, true), "arrêté à l'instant");
    }

    #[test]
    fn fine_takes_a_fifth_and_never_underflows() {
        assert_eq!(after_fine(1000), 800);
        assert_eq!(after_fine(0), 0);
        assert_eq!(after_fine(7), 6, "arrondi en faveur du joueur");
        assert!(after_fine(u32::MAX) < u32::MAX);
    }

    #[test]
    fn garage_zone() {
        let g = Vec2::new(10.0, -5.0);
        assert!(in_garage(g + Vec2::new(5.0, 0.0), g, 3.0));
        assert!(
            !in_garage(g + Vec2::new(6.5, 0.0), g, 0.0),
            "hors du cercle"
        );
        assert!(!in_garage(g, g, 4.5), "trop rapide");
    }

    #[test]
    fn orders_never_repeat_the_last_kind_and_always_pay_a_bonus() {
        for i in 0..100 {
            let roll = i as f32 / 100.0;
            let o = pick_order(roll, Some(VehicleKind::Race));
            assert_ne!(o.kind, VehicleKind::Race);
            assert!(o.bonus >= 100 && o.bonus.is_multiple_of(50), "{o:?}");
        }
        assert_eq!(pick_order(0.0, None).kind, ORDERABLE[0]);
        assert_eq!(pick_order(1.0, None).kind, ORDERABLE[ORDERABLE.len() - 1]);
        assert!(bonus_for(VehicleKind::Race) > bonus_for(VehicleKind::City));
    }

    #[test]
    fn bonus_only_for_the_ordered_kind() {
        let o = Order {
            kind: VehicleKind::Sports,
            bonus: 600,
        };
        assert_eq!(payout(1200, Some(o), VehicleKind::Sports), (1800, true));
        assert_eq!(payout(1200, Some(o), VehicleKind::Sedan), (1200, false));
        assert_eq!(payout(1200, None, VehicleKind::Sports), (1200, false));
        assert!(model_name(VehicleKind::Race).contains("R1"));
    }
}
