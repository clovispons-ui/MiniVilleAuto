//! Lieux placés à la main (P40) : concession, carrosserie et armurerie. Chacun a sa porte sur la
//! façade la plus proche d'un point choisi (même recherche que les planques, voir `props`).
//! Ce sont des lieux fictifs : pas d'enseigne réelle.

use super::shop::Stock;

pub struct Venue {
    pub name: &'static str,
    pub stock: Stock,
    /// Point `[x, z]` autour duquel on cherche la façade.
    pub target: [f32; 2],
    /// Couleur d'accent de la pièce.
    pub accent: [f32; 3],
}

pub const VENUES: [Venue; 3] = [
    Venue {
        name: "CONCESSION ORVIK",
        stock: Stock::Dealer,
        target: [200.0, -178.0],
        accent: [0.10, 0.30, 0.55],
    },
    Venue {
        name: "CARROSSERIE DU PORT",
        stock: Stock::Paint,
        target: [-313.0, -164.0],
        accent: [0.80, 0.45, 0.10],
    },
    Venue {
        name: "ARMURERIE DE LA BASTIDE",
        stock: Stock::Arms,
        target: [-4.0, 304.0],
        accent: [0.45, 0.12, 0.12],
    },
];

#[cfg(test)]
mod tests {
    use super::super::props::{PROPERTIES, place};
    use super::*;

    #[test]
    fn venues_find_distinct_free_facades_on_the_real_map() {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/map/libourne.json"
        ))
        .expect("map présente");
        let map: mapgen::types::MapFile = serde_json::from_str(&text).expect("map lisible");
        let mut taken: Vec<[f32; 2]> = Vec::new();
        let props = place(&map, PROPERTIES.iter().map(|p| p.target), &mut taken);
        assert!(props.iter().all(Option::is_some));
        let found = place(&map, VENUES.iter().map(|v| v.target), &mut taken);
        for (v, s) in VENUES.iter().zip(&found) {
            let s = s.unwrap_or_else(|| panic!("pas de façade pour {}", v.name));
            let d = (s.pos[0] - v.target[0]).hypot(s.pos[1] - v.target[1]);
            assert!(d < 90.0, "{} à {d:.0} m de sa cible", v.name);
        }
        for i in 0..taken.len() {
            for j in 0..i {
                let d = (taken[i][0] - taken[j][0]).hypot(taken[i][1] - taken[j][1]);
                assert!(d >= 6.0, "portes {i} et {j} trop proches");
            }
        }
    }

    #[test]
    fn each_kind_of_place_is_served() {
        for want in [Stock::Dealer, Stock::Paint, Stock::Arms] {
            assert!(VENUES.iter().any(|v| v.stock == want), "{want:?}");
        }
    }
}
