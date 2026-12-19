//! Règles pures des activités annexes (P49) : course de rue, livraison, taxi. Distances en
//! mètres, temps en secondes, argent en euros. Sans Bevy, testées.

/// Rayon (m) d'un point de passage de la course.
pub const CHECKPOINT_RADIUS: f32 = 14.0;
/// Rayon (m) d'un point de livraison ou de ramassage.
pub const STOP_RADIUS: f32 = 8.0;
/// Vitesse (m/s) du taxi pour embarquer ou déposer le client.
pub const STOP_SPEED: f32 = 3.0;
/// Le circuit de la course, à caler sur les routes : départ et arrivée en premier (place
/// Abel-Surchamp), puis un tour de la bastide dans le sens des aiguilles d'une montre.
pub const RACE_ROUGH: [[f32; 2]; 6] = [
    [-138.0, 12.0],
    [-60.0, -200.0],
    [230.0, -250.0],
    [270.0, -60.0],
    [250.0, 120.0],
    [-60.0, 170.0],
];
/// Vitesse moyenne (m/s) qui donne le temps de référence d'une course (54 km/h).
const PAR_SPEED: f32 = 15.0;
/// Temps limite d'une course (s) : au-delà, elle est abandonnée.
pub const RACE_LIMIT_SECS: f32 = 360.0;
/// Hors de la voiture plus longtemps que cela (s), une course ou une course de taxi s'arrête.
pub const ON_FOOT_GRACE: f32 = 8.0;
/// Vitesse (m/s) sur laquelle on calcule le temps imparti d'une livraison.
const DELIVERY_SPEED: f32 = 7.0;
const DELIVERY_MIN_LIMIT: f32 = 60.0;
const DELIVERY_SLACK: f32 = 30.0;
/// Plage de distance (m) du ramassage au point de dépôt d'une livraison ou d'une course de taxi.
pub const TRIP_RANGE: (f32, f32) = (250.0, 700.0);
/// Plage de distance (m) entre le joueur et le point de ramassage.
pub const PICKUP_RANGE: (f32, f32) = (60.0, 220.0);

/// La médaille d'une course, de la meilleure à la plus modeste.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Medal {
    Gold,
    Silver,
    Bronze,
    Finisher,
}

impl Medal {
    pub fn label(self) -> &'static str {
        match self {
            Self::Gold => "OR",
            Self::Silver => "ARGENT",
            Self::Bronze => "BRONZE",
            Self::Finisher => "ARRIVÉE",
        }
    }
}

/// Longueur (m) d'un parcours ; `closed` ajoute le retour du dernier point au premier.
pub fn route_length(points: &[[f32; 2]], closed: bool) -> f32 {
    let leg = |a: [f32; 2], b: [f32; 2]| (b[0] - a[0]).hypot(b[1] - a[1]);
    let open: f32 = points.windows(2).map(|w| leg(w[0], w[1])).sum();
    match (closed, points.first(), points.last()) {
        (true, Some(&first), Some(&last)) if points.len() > 1 => open + leg(last, first),
        _ => open,
    }
}

/// Temps de référence (s) d'une course de `length` mètres.
pub fn par_secs(length: f32) -> f32 {
    length / PAR_SPEED
}

pub fn medal(secs: f32, par: f32) -> Medal {
    if secs <= par {
        Medal::Gold
    } else if secs <= par * 1.25 {
        Medal::Silver
    } else if secs <= par * 1.6 {
        Medal::Bronze
    } else {
        Medal::Finisher
    }
}

pub fn race_payout(medal: Medal) -> u32 {
    match medal {
        Medal::Gold => 1500,
        Medal::Silver => 900,
        Medal::Bronze => 450,
        Medal::Finisher => 150,
    }
}

/// Ce temps bat-il le record (ou n'y en a-t-il pas encore) ?
pub fn is_record(best: Option<f32>, secs: f32) -> bool {
    best.is_none_or(|b| secs < b)
}

/// Temps imparti (s) pour une livraison de `dist` mètres.
pub fn delivery_limit(dist: f32) -> f32 {
    (dist / DELIVERY_SPEED).max(DELIVERY_MIN_LIMIT) + DELIVERY_SLACK
}

fn round_to_ten(v: f32) -> u32 {
    ((v / 10.0).round() as u32) * 10
}

/// Paiement d'une livraison : proportionnel à la distance, plus jusqu'à 50 % si elle arrive tôt.
pub fn delivery_payout(dist: f32, left: f32, limit: f32) -> u32 {
    let base = dist * 0.9;
    let early = (left / limit).clamp(0.0, 1.0);
    round_to_ten(base * (1.0 + 0.5 * early)).max(60)
}

/// Course de taxi : prise en charge, prix au mètre, pourboire de 20 % si la course est vive
/// (plus de 8 m/s de moyenne) et retiré par la casse (2 % par point de vie perdu par la voiture,
/// au plus 100 % du pourboire).
pub fn taxi_fare(dist: f32, secs: f32, damage_hp: f32) -> u32 {
    let meter = 40.0 + dist * 0.35;
    let quick = if secs > 0.0 && dist / secs > 8.0 {
        0.2
    } else {
        0.0
    };
    let tip = meter * quick;
    let kept = (1.0 - damage_hp.max(0.0) * 0.02).clamp(0.0, 1.0);
    round_to_ten(meter + tip * kept).max(40)
}

/// Un point de `candidates` à une distance de `from` dans `range`, choisi par `roll` ∈ [0, 1).
pub fn pick_between(
    candidates: &[[f32; 2]],
    from: [f32; 2],
    range: (f32, f32),
    roll: f32,
) -> Option<[f32; 2]> {
    let ok: Vec<[f32; 2]> = candidates
        .iter()
        .copied()
        .filter(|p| {
            let d = (p[0] - from[0]).hypot(p[1] - from[1]);
            (range.0..=range.1).contains(&d)
        })
        .collect();
    if ok.is_empty() {
        return None;
    }
    let i = ((roll.clamp(0.0, 0.999_999) * ok.len() as f32) as usize).min(ok.len() - 1);
    Some(ok[i])
}

/// Temps `m:ss,d` d'une course.
pub fn format_time(secs: f32) -> String {
    let tenths = (secs.max(0.0) * 10.0).round() as u32;
    format!("{}:{:02},{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_length_adds_the_closing_leg_only_for_a_loop() {
        let square = [[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]];
        assert_eq!(route_length(&square, false), 300.0);
        assert_eq!(route_length(&square, true), 400.0);
        assert_eq!(route_length(&[[5.0, 5.0]], true), 0.0);
        assert_eq!(route_length(&[], true), 0.0);
    }

    #[test]
    fn the_circuit_is_a_real_loop_of_a_sensible_length() {
        let len = route_length(&RACE_ROUGH, true);
        assert!((1200.0..3500.0).contains(&len), "{len}");
        let par = par_secs(len);
        assert!((60.0..240.0).contains(&par), "{par}");
        assert!(
            par * 1.6 < RACE_LIMIT_SECS,
            "même le bronze tient dans la limite"
        );
    }

    #[test]
    fn medals_follow_the_par_time_and_pay_more_when_faster() {
        let par = 100.0;
        assert_eq!(medal(80.0, par), Medal::Gold);
        assert_eq!(medal(100.0, par), Medal::Gold);
        assert_eq!(medal(120.0, par), Medal::Silver);
        assert_eq!(medal(150.0, par), Medal::Bronze);
        assert_eq!(medal(300.0, par), Medal::Finisher);
        let pays: Vec<u32> = [Medal::Gold, Medal::Silver, Medal::Bronze, Medal::Finisher]
            .map(race_payout)
            .to_vec();
        assert!(pays.windows(2).all(|w| w[0] > w[1]), "{pays:?}");
    }

    #[test]
    fn a_record_is_any_first_time_or_a_faster_one() {
        assert!(is_record(None, 200.0));
        assert!(is_record(Some(150.0), 149.9));
        assert!(!is_record(Some(150.0), 150.0));
        assert!(!is_record(Some(150.0), 151.0));
    }

    #[test]
    fn a_delivery_pays_more_when_far_and_when_early() {
        let limit = delivery_limit(500.0);
        assert!(limit > 500.0 / DELIVERY_SPEED);
        assert!(delivery_limit(10.0) >= DELIVERY_MIN_LIMIT + DELIVERY_SLACK);
        let late = delivery_payout(500.0, 0.0, limit);
        let early = delivery_payout(500.0, limit, limit);
        assert_eq!(late, 450);
        assert_eq!(
            early, 680,
            "+50 % pour une arrivée immédiate (arrondi à 10)"
        );
        assert!(delivery_payout(700.0, 0.0, limit) > late);
        assert_eq!(delivery_payout(10.0, 0.0, 60.0), 60, "plancher");
        assert_eq!(
            delivery_payout(500.0, -20.0, limit),
            late,
            "en retard : pas de prime"
        );
    }

    #[test]
    fn a_taxi_fare_has_a_tip_that_damage_eats() {
        let calm = taxi_fare(400.0, 100.0, 0.0); // 4 m/s : pas de pourboire
        assert_eq!(calm, 180);
        let quick = taxi_fare(400.0, 40.0, 0.0); // 10 m/s : +20 %
        assert_eq!(quick, 220);
        assert_eq!(
            taxi_fare(400.0, 40.0, 25.0),
            180 + 20,
            "casse moyenne : pourboire réduit"
        );
        assert_eq!(
            taxi_fare(400.0, 40.0, 80.0),
            calm,
            "grosse casse : plus de pourboire"
        );
        assert_eq!(taxi_fare(0.0, 0.0, 0.0), 40, "prise en charge");
    }

    #[test]
    fn endpoints_are_picked_in_range_and_none_when_nothing_fits() {
        let pts = [[10.0, 0.0], [100.0, 0.0], [300.0, 0.0], [900.0, 0.0]];
        assert_eq!(
            pick_between(&pts, [0.0, 0.0], (50.0, 400.0), 0.0),
            Some([100.0, 0.0])
        );
        assert_eq!(
            pick_between(&pts, [0.0, 0.0], (50.0, 400.0), 0.99),
            Some([300.0, 0.0])
        );
        assert_eq!(pick_between(&pts, [0.0, 0.0], (2000.0, 3000.0), 0.5), None);
        assert_eq!(pick_between(&[], [0.0, 0.0], (0.0, 10.0), 0.5), None);
        assert!(
            pick_between(&pts, [0.0, 0.0], (0.0, 1000.0), 1.0).is_some(),
            "roll = 1 reste valide"
        );
    }

    #[test]
    fn times_are_shown_as_minutes_seconds_tenths() {
        assert_eq!(format_time(0.0), "0:00,0");
        assert_eq!(format_time(75.34), "1:15,3");
        assert_eq!(format_time(600.0), "10:00,0");
    }
}
