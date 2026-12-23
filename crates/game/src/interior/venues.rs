//! Lieux placés à la main (P40) : concession, carrosserie et armurerie. Chacun a sa porte sur la
//! façade la plus proche d'un point choisi (même recherche que les planques, voir `props`).
//! Ce sont des lieux fictifs : pas d'enseigne réelle.

use std::sync::LazyLock;

use super::shop::Stock;

pub struct Venue {
    pub name: &'static str,
    pub stock: Stock,
    /// Point `[x, z]` autour duquel on cherche la façade.
    pub target: [f32; 2],
    /// Couleur d'accent de la pièce.
    pub accent: [f32; 3],
}

/// Les lieux du profil de ville (`venues`), construits une fois au premier accès.
pub static VENUES: LazyLock<Vec<Venue>> = LazyLock::new(|| {
    crate::city::profile()
        .venues
        .iter()
        .map(|v| Venue {
            name: crate::city::leak(&v.name),
            stock: match v.stock.as_str() {
                "dealer" => Stock::Dealer,
                "paint" => Stock::Paint,
                _ => Stock::Arms,
            },
            target: v.target,
            accent: v.accent,
        })
        .collect()
});

#[cfg(test)]
mod tests {
    use super::super::props::{PROPERTIES, place};
    use super::*;

    #[test]
    fn venues_find_distinct_free_facades_on_the_real_map() {
        let text = std::fs::read_to_string(crate::city::map_file()).expect("map présente");
        let map: mapgen::types::MapFile = serde_json::from_str(&text).expect("map lisible");
        // Les devantures des commerces d'abord, comme en jeu.
        let shops = crate::map::shops::doors(&crate::map::shops::place(&map));
        let mut taken: Vec<[f32; 2]> = shops.iter().map(|d| d.pos).collect();
        let count = taken.len();
        let props = place(&map, PROPERTIES.iter().map(|p| p.target), &mut taken);
        assert!(props.iter().all(Option::is_some));
        let found = place(&map, VENUES.iter().map(|v| v.target), &mut taken);
        for (v, s) in VENUES.iter().zip(&found) {
            let s = s.unwrap_or_else(|| panic!("pas de façade pour {}", v.name));
            let d = (s.pos[0] - v.target[0]).hypot(s.pos[1] - v.target[1]);
            assert!(d < 90.0, "{} à {d:.0} m de sa cible", v.name);
        }
        for i in count..taken.len() {
            for j in 0..i {
                let d = (taken[i][0] - taken[j][0]).hypot(taken[i][1] - taken[j][1]);
                assert!(d >= 8.0, "portes {i} et {j} trop proches");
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
