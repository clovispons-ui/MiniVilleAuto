//! Planques à acheter (P39), pures : définitions (prix, capacité du garage) et recherche de la
//! façade où poser la porte de chacune, au plus près d'un point choisi à la main.

use std::sync::LazyLock;

use mapgen::types::MapFile;

use super::layout::Kind;
use crate::map::shops;

/// Une propriété à vendre.
#[derive(Debug, Clone, Copy)]
pub struct Property {
    /// Identifiant stable, écrit dans la sauvegarde.
    pub id: &'static str,
    pub name: &'static str,
    /// `Home` (avec un lit) ou `Garage`.
    pub kind: Kind,
    /// Prix d'achat (€).
    pub price: u32,
    /// Nombre de véhicules que le garage peut ranger.
    pub capacity: usize,
    /// Point `[x, z]` autour duquel on cherche la façade.
    pub target: [f32; 2],
}

/// Les planques du profil de ville (`estates`), construites une fois au premier accès. Les
/// identifiants sont écrits dans les sauvegardes : ne pas les renommer dans un profil en service.
pub static PROPERTIES: LazyLock<Vec<Property>> = LazyLock::new(|| {
    crate::city::profile()
        .estates
        .iter()
        .map(|e| Property {
            id: crate::city::leak(&e.id),
            name: crate::city::leak(&e.name),
            kind: if e.kind == "garage" {
                Kind::Garage
            } else {
                Kind::Home
            },
            price: e.price,
            capacity: e.capacity,
            target: e.target,
        })
        .collect()
});

/// L'indice d'une propriété d'après son identifiant.
pub fn index_of(id: &str) -> Option<usize> {
    PROPERTIES.iter().position(|p| p.id == id)
}

/// Une porte de propriété : pied de porte sur la façade et normale sortante (vers la rue).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DoorSite {
    pub pos: [f32; 2],
    pub normal: [f32; 2],
}

/// Une façade doit faire au moins cette longueur (m), et le bâtiment cette hauteur de mur (m).
const MIN_EDGE: f32 = 5.8;
const MIN_WALL_H: f32 = 3.4;
/// Distance minimale à une autre porte déjà posée (m) : une devanture de commerce déborde de 5,4 m
/// au plus d'un côté de sa porte, celle d'un lieu spécial de 2,7 m.
const MIN_DOOR_GAP: f32 = 8.4;
/// On cherche les bâtiments dont un sommet est à moins de cette distance de la cible (m).
const SEARCH_RADIUS: f32 = 70.0;
/// Le trottoir devant la porte doit être libre jusqu'à cette distance (m).
const FRONT_CLEAR: f32 = 3.0;

fn inside(ring: &[[f32; 2]], p: [f32; 2]) -> bool {
    let mut odd = false;
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            odd = !odd;
        }
    }
    odd
}

/// La façade la plus proche de `target` : milieu d'une arête assez longue d'un bâtiment assez
/// haut, devant laquelle il n'y a pas d'autre bâtiment, qui donne sur la rue, à l'écart de `taken` (portes déjà posées).
pub fn find_site(map: &MapFile, target: [f32; 2], taken: &[[f32; 2]]) -> Option<DoorSite> {
    let near: Vec<usize> = map
        .buildings
        .iter()
        .enumerate()
        .filter(|(_, b)| {
            b.outer
                .iter()
                .any(|v| (v[0] - target[0]).hypot(v[1] - target[1]) < SEARCH_RADIUS)
        })
        .map(|(i, _)| i)
        .collect();
    let mut best: Option<(f32, DoorSite)> = None;
    for &bi in &near {
        let b = &map.buildings[bi];
        if b.wall_h < MIN_WALL_H {
            continue;
        }
        for ei in 0..b.outer.len() {
            let (a, e) = (b.outer[ei], b.outer[(ei + 1) % b.outer.len()]);
            let len = (e[0] - a[0]).hypot(e[1] - a[1]);
            if len < MIN_EDGE {
                continue;
            }
            let dir = [(e[0] - a[0]) / len, (e[1] - a[1]) / len];
            let normal = [-dir[1], dir[0]];
            let pos = [(a[0] + e[0]) / 2.0, (a[1] + e[1]) / 2.0];
            let d = (pos[0] - target[0]).hypot(pos[1] - target[1]);
            if best.as_ref().is_some_and(|(bd, _)| d >= *bd) {
                continue;
            }
            let front = |k: f32| [pos[0] + normal[0] * k, pos[1] + normal[1] * k];
            let blocked = near.iter().any(|&j| {
                [1.0, FRONT_CLEAR]
                    .iter()
                    .any(|&k| inside(&map.buildings[j].outer, front(k)))
            });
            let crowded = taken
                .iter()
                .any(|t| (t[0] - pos[0]).hypot(t[1] - pos[1]) < MIN_DOOR_GAP);
            if !blocked && !crowded && shops::on_street(map, &near, front(1.5)) {
                best = Some((d, DoorSite { pos, normal }));
            }
        }
    }
    best.map(|(_, s)| s)
}

/// Une porte par cible, dans l'ordre ; `taken` contient les portes déjà posées (commerces,
/// planques) et reçoit chaque porte trouvée, pour que deux portes ne se chevauchent jamais.
/// `None` pour une cible sans façade convenable.
pub fn place(
    map: &MapFile,
    targets: impl IntoIterator<Item = [f32; 2]>,
    taken: &mut Vec<[f32; 2]>,
) -> Vec<Option<DoorSite>> {
    targets
        .into_iter()
        .map(|t| {
            let s = find_site(map, t, taken);
            if let Some(s) = s {
                taken.push(s.pos);
            }
            s
        })
        .collect()
}

/// Une porte par propriété, dans l'ordre de `PROPERTIES`.
#[cfg(test)]
pub fn sites(map: &MapFile, shop_doors: &[[f32; 2]]) -> Vec<Option<DoorSite>> {
    place(
        map,
        PROPERTIES.iter().map(|p| p.target),
        &mut shop_doors.to_vec(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map() -> MapFile {
        let text = std::fs::read_to_string(crate::city::map_file()).expect("map présente");
        serde_json::from_str(&text).expect("map lisible")
    }

    #[test]
    fn ids_are_unique_and_prices_positive() {
        for (i, p) in PROPERTIES.iter().enumerate() {
            assert_eq!(index_of(p.id), Some(i), "{}", p.id);
            assert!(p.price > 0);
            assert!(matches!(p.kind, Kind::Home | Kind::Garage));
        }
        assert_eq!(index_of("inconnu"), None);
    }

    #[test]
    fn point_in_ring() {
        let sq = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        assert!(inside(&sq, [5.0, 5.0]));
        assert!(!inside(&sq, [15.0, 5.0]));
        assert!(!inside(&sq, [5.0, -0.1]));
    }

    #[test]
    fn real_map_gives_distinct_sites_near_their_targets() {
        let map = map();
        let sites = sites(&map, &[]);
        for (p, s) in PROPERTIES.iter().zip(&sites) {
            let s = s.unwrap_or_else(|| panic!("pas de façade pour {}", p.id));
            let d = (s.pos[0] - p.target[0]).hypot(s.pos[1] - p.target[1]);
            assert!(d < 90.0, "{} : façade à {d:.0} m de la cible", p.id);
            // Le pied de porte est sur un mur, la rue devant est libre.
            let front = [s.pos[0] + s.normal[0] * 1.0, s.pos[1] + s.normal[1] * 1.0];
            assert!(
                !map.buildings.iter().any(|b| inside(&b.outer, front)),
                "{} : un bâtiment devant la porte",
                p.id
            );
        }
        for i in 0..sites.len() {
            for j in 0..i {
                let (a, b) = (sites[i].expect("site"), sites[j].expect("site"));
                let d = (a.pos[0] - b.pos[0]).hypot(a.pos[1] - b.pos[1]);
                assert!(d >= MIN_DOOR_GAP, "portes {i} et {j} trop proches : {d}");
            }
        }
    }

    #[test]
    fn taken_doors_are_avoided() {
        let map = map();
        let first = find_site(&map, PROPERTIES[0].target, &[]).expect("site");
        let second = find_site(&map, PROPERTIES[0].target, &[first.pos]).expect("site");
        assert_ne!(first.pos, second.pos);
    }
}
