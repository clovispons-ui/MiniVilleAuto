//! Plans des intérieurs (P38), purs : une pièce rectangulaire par type de lieu, meublée de
//! pavés (étagères, comptoirs, lit…). La porte est au milieu du mur sud (z = +profondeur/2),
//! le joueur arrive juste devant. Repère local : X vers l'est, Z vers le sud, Y vers le haut,
//! origine au centre de la pièce, sol à y = 0.

/// Les quatre types d'intérieur. Maison et garage servent à P39 ; P38 ne marque que des commerces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Shop,
    Bank,
    Home,
    Garage,
}

impl Kind {
    #[cfg(test)]
    pub const ALL: [Kind; 4] = [Kind::Shop, Kind::Bank, Kind::Home, Kind::Garage];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Shop => "Boutique",
            Kind::Bank => "Banque",
            Kind::Home => "Planque",
            Kind::Garage => "Garage",
        }
    }
}

/// Un pavé de mobilier : coins min et max `[x, y, z]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Item {
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub color: [f32; 3],
    /// Bloque le joueur (collider). Les tapis et le décor mural ne bloquent pas.
    pub solid: bool,
    /// Prend la couleur d'enseigne du lieu (bandeaux, comptoir) au lieu de `color`.
    pub accent: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Room {
    /// Largeur (X) et profondeur (Z), hauteur sous plafond.
    pub width: f32,
    pub depth: f32,
    pub height: f32,
    pub floor: [f32; 3],
    pub wall: [f32; 3],
    pub ceiling: [f32; 3],
    pub items: Vec<Item>,
    /// Lumières : positions `[x, z]` au plafond.
    pub lights: Vec<[f32; 2]>,
}

/// Distance de la porte (mur sud) à laquelle on apparaît, et à laquelle on peut ressortir.
pub const ARRIVE_FROM_DOOR: f32 = 1.5;
pub const EXIT_RANGE: f32 = 2.2;
/// Le lit de la maison : son centre, et la distance à laquelle on peut y dormir (P39).
pub const BED: [f32; 2] = [-2.8, -2.4];
pub const SLEEP_RANGE: f32 = 2.6;
/// Le comptoir d'une boutique : le point où se tient le client, devant le comptoir (P40).
pub const COUNTER: [f32; 2] = [-0.6, -0.3];
pub const COUNTER_RANGE: f32 = 2.8;
/// Devant la porte du coffre de la banque, et la distance à laquelle on le perce (P46).
pub const VAULT: [f32; 2] = [0.0, -3.3];
pub const VAULT_RANGE: f32 = 1.9;

impl Room {
    /// Où le joueur apparaît : devant la porte, dans l'axe.
    pub fn spawn(&self) -> [f32; 2] {
        [0.0, self.depth / 2.0 - ARRIVE_FROM_DOOR]
    }

    /// Le point de la porte, sur le mur sud.
    pub fn door(&self) -> [f32; 2] {
        [0.0, self.depth / 2.0]
    }
}

const fn solid(min: [f32; 3], max: [f32; 3], color: [f32; 3]) -> Item {
    Item {
        min,
        max,
        color,
        solid: true,
        accent: false,
    }
}

const fn accent(min: [f32; 3], max: [f32; 3]) -> Item {
    Item {
        min,
        max,
        color: [0.5, 0.5, 0.5],
        solid: true,
        accent: true,
    }
}

const fn deco(min: [f32; 3], max: [f32; 3], color: [f32; 3]) -> Item {
    Item {
        min,
        max,
        color,
        solid: false,
        accent: false,
    }
}

const WOOD: [f32; 3] = [0.45, 0.30, 0.18];
const DARK_WOOD: [f32; 3] = [0.28, 0.18, 0.11];
const METAL: [f32; 3] = [0.55, 0.57, 0.60];
const GLASS: [f32; 3] = [0.55, 0.75, 0.85];

pub fn room(kind: Kind) -> Room {
    match kind {
        Kind::Shop => Room {
            width: 9.0,
            depth: 7.0,
            height: 3.2,
            floor: [0.62, 0.58, 0.50],
            wall: [0.90, 0.87, 0.80],
            ceiling: [0.95, 0.95, 0.92],
            lights: vec![[-2.2, -0.5], [2.2, -0.5]],
            items: vec![
                // Étagères au fond, comptoir et caisse, deux îlots de rayons.
                solid([-4.2, 0.0, -3.4], [4.2, 2.3, -2.9], WOOD),
                accent([-3.0, 0.0, -1.7], [1.8, 1.05, -0.9]),
                solid([0.6, 1.05, -1.5], [1.2, 1.35, -1.1], METAL),
                solid([-3.6, 0.0, 0.7], [-0.6, 1.6, 1.2], WOOD),
                solid([1.4, 0.0, 0.7], [3.6, 1.6, 1.2], WOOD),
                deco([-1.5, 0.0, 1.8], [1.5, 0.02, 3.0], [0.55, 0.20, 0.20]),
            ],
        },
        Kind::Bank => Room {
            width: 12.0,
            depth: 8.0,
            height: 3.8,
            floor: [0.72, 0.70, 0.66],
            wall: [0.88, 0.86, 0.80],
            ceiling: [0.96, 0.96, 0.94],
            lights: vec![[-3.5, 0.0], [3.5, 0.0]],
            items: vec![
                // Guichets : comptoir surmonté de vitres (un passage de 1,6 m à chaque bout, vers le coffre), coffre au fond, bancs d'attente.
                accent([-4.4, 0.0, -2.0], [4.4, 1.1, -1.4]),
                solid([-4.4, 1.1, -2.0], [-3.2, 2.2, -1.95], GLASS),
                solid([-1.0, 1.1, -2.0], [1.0, 2.2, -1.95], GLASS),
                solid([3.2, 1.1, -2.0], [4.4, 2.2, -1.95], GLASS),
                deco([-1.6, 0.0, -3.95], [1.6, 2.6, -3.85], [0.35, 0.37, 0.40]),
                solid([-4.5, 0.0, 1.6], [-2.5, 0.5, 2.2], DARK_WOOD),
                solid([2.5, 0.0, 1.6], [4.5, 0.5, 2.2], DARK_WOOD),
                deco([-2.0, 0.0, 1.2], [2.0, 0.02, 3.2], [0.20, 0.25, 0.45]),
            ],
        },
        Kind::Home => Room {
            width: 8.0,
            depth: 7.0,
            height: 2.9,
            floor: [0.55, 0.42, 0.30],
            wall: [0.86, 0.82, 0.74],
            ceiling: [0.94, 0.93, 0.90],
            lights: vec![[0.0, -0.5]],
            items: vec![
                // Lit et oreiller, canapé, table basse, cuisine le long du mur est.
                solid([-3.8, 0.0, -3.4], [-1.8, 0.6, -1.4], [0.70, 0.25, 0.25]),
                solid([-3.6, 0.6, -3.3], [-2.8, 0.75, -2.7], [0.95, 0.95, 0.92]),
                solid([1.2, 0.0, -3.4], [3.8, 0.85, -2.5], [0.25, 0.35, 0.55]),
                solid([1.4, 0.0, -1.2], [2.8, 0.45, 0.0], WOOD),
                solid([3.55, 0.0, 0.8], [3.95, 0.95, 3.2], METAL),
                deco([-2.5, 0.0, 0.0], [2.5, 0.02, 2.5], [0.35, 0.50, 0.40]),
            ],
        },
        Kind::Garage => Room {
            width: 12.0,
            depth: 9.0,
            height: 4.0,
            floor: [0.42, 0.42, 0.44],
            wall: [0.78, 0.78, 0.76],
            ceiling: [0.88, 0.88, 0.88],
            lights: vec![[-3.5, -0.5], [3.5, -0.5]],
            items: vec![
                // Établi et rangements au fond ; le centre reste libre pour les voitures (P39).
                solid([-5.6, 0.0, -4.3], [-1.4, 0.95, -3.7], METAL),
                solid([1.4, 0.0, -4.4], [5.6, 2.2, -3.8], [0.55, 0.15, 0.12]),
                solid([5.0, 0.0, 0.5], [5.8, 0.9, 1.3], [0.12, 0.12, 0.12]),
                solid([5.0, 0.0, 1.5], [5.8, 0.9, 2.3], [0.12, 0.12, 0.12]),
                deco([-4.0, 0.0, -2.5], [-1.0, 0.02, 1.0], [0.30, 0.30, 0.33]),
                deco([1.0, 0.0, -2.5], [4.0, 0.02, 1.0], [0.30, 0.30, 0.33]),
            ],
        },
    }
}

/// Un cercle de rayon `r` centré en `p` touche-t-il un pavé solide ?
#[allow(dead_code)] // utilisé par les tests (et par P39 pour placer les voitures)
pub fn blocked(room: &Room, p: [f32; 2], r: f32) -> bool {
    room.items.iter().filter(|i| i.solid).any(|i| {
        p[0] > i.min[0] - r && p[0] < i.max[0] + r && p[1] > i.min[2] - r && p[1] < i.max[2] + r
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_counter_spot_is_free_and_faces_the_counter() {
        let shop = room(Kind::Shop);
        assert!(!blocked(&shop, COUNTER, 0.3), "{COUNTER:?}");
        let counter = shop.items.iter().find(|i| i.accent).expect("comptoir");
        assert!(COUNTER[0] > counter.min[0] && COUNTER[0] < counter.max[0]);
        assert!(COUNTER[1] > counter.max[2] && COUNTER[1] - counter.max[2] < COUNTER_RANGE);
    }

    #[test]
    fn the_bed_is_where_the_home_has_its_bed() {
        let home = room(Kind::Home);
        let bed = &home.items[0];
        assert!(BED[0] > bed.min[0] && BED[0] < bed.max[0]);
        assert!(BED[1] > bed.min[2] && BED[1] < bed.max[2]);
        // On peut s'en approcher à pied sans être dans un meuble.
        let near = [BED[0] + SLEEP_RANGE * 0.5, BED[1] + 1.8];
        assert!(!blocked(&home, near, 0.3), "{near:?}");
        assert!(((near[0] - BED[0]).powi(2) + (near[1] - BED[1]).powi(2)).sqrt() <= SLEEP_RANGE);
    }

    #[test]
    fn every_item_stays_inside_its_room() {
        for k in Kind::ALL {
            let r = room(k);
            for i in &r.items {
                assert!(i.min[0] < i.max[0] && i.min[1] < i.max[1] && i.min[2] < i.max[2]);
                assert!(
                    i.min[0] >= -r.width / 2.0
                        && i.max[0] <= r.width / 2.0
                        && i.min[2] >= -r.depth / 2.0
                        && i.max[2] <= r.depth / 2.0
                        && i.max[1] <= r.height,
                    "{k:?} : {i:?}"
                );
            }
            for l in &r.lights {
                assert!(
                    l[0].abs() < r.width / 2.0 && l[1].abs() < r.depth / 2.0,
                    "{k:?}"
                );
            }
        }
    }

    /// On doit pouvoir marcher de l'arrivée à la porte, puis jusqu'à un point libre au fond de
    /// la pièce : rien ne bloque l'axe d'entrée (rayon du joueur : 0,45 m).
    #[test]
    fn spawn_and_door_are_reachable_and_the_middle_is_walkable() {
        for k in Kind::ALL {
            let r = room(k);
            let [sx, sz] = r.spawn();
            let [dx, dz] = r.door();
            assert!(!blocked(&r, [sx, sz], 0.45), "{k:?} : arrivée bloquée");
            for t in 0..=10 {
                let t = t as f32 / 10.0;
                let p = [sx + (dx - sx) * t, sz + (dz - sz) * t];
                assert!(
                    !blocked(&r, p, 0.45),
                    "{k:?} : couloir de la porte bloqué en {p:?}"
                );
            }
            assert!(
                (r.spawn()[1] - r.door()[1]).abs() <= EXIT_RANGE,
                "on peut ressortir dès l'arrivée"
            );
            // Une zone libre assez large existe (au moins un point de la grille 1 m ouvert).
            let free = (-4..=4)
                .flat_map(|x| (-3..=3).map(move |z| [x as f32, z as f32]))
                .filter(|p| p[0].abs() < r.width / 2.0 - 0.6 && p[1].abs() < r.depth / 2.0 - 0.6)
                .filter(|p| !blocked(&r, *p, 0.45))
                .count();
            assert!(free >= 8, "{k:?} : {free} points libres");
        }
    }

    #[test]
    fn rooms_have_distinct_footprints_and_lights() {
        let sizes: Vec<_> = Kind::ALL
            .iter()
            .map(|k| {
                let r = room(*k);
                (r.width as u32, r.depth as u32)
            })
            .collect();
        assert!(sizes.iter().all(|s| s.0 >= 8 && s.1 >= 7));
        assert!(Kind::ALL.iter().all(|k| !room(*k).lights.is_empty()));
        assert_eq!(Kind::Bank.label(), "Banque");
    }
}
