//! Places de stationnement le long des rues du graphe, et test « la voiture touche un bâtiment ».

use geo::{Intersects, LineString, Polygon};

use crate::lanes::parks;
use crate::rng::XorShift64;
use crate::types::{Building, RoadGraph};

/// Classes de rue où l'on se gare.
pub const PARKING_CLASSES: [&str; 3] = ["residential", "unclassified", "tertiary"];
/// Pas entre deux places candidates, le long de la rue (m).
pub const STEP: f32 = 11.0;
/// Distance minimale d'une place à tout nœud du graphe (carrefours, bouts de rue) (m).
pub const NODE_CLEARANCE: f32 = 12.0;
/// Écart entre le centre de la voiture et le bord de la chaussée (m).
pub const CURB_INSET: f32 = 1.1;
/// Rue plus étroite que ça : pas de stationnement (la voiture boucherait la chaussée) (m).
pub const MIN_WIDTH: f32 = 5.0;
/// Distance minimale entre deux places gardées (rues parallèles ou qui se rejoignent) (m).
pub const MIN_GAP: f32 = 5.0;
/// Part des places candidates occupées, et nombre maximal de voitures.
pub const FILL: f32 = 0.25;
pub const MAX_SPOTS: usize = 80;
/// Graine du stationnement utilisée par le jeu : la même ville à chaque partie.
pub const SEED: u64 = 0x11B0_42E5;

/// Une place : centre `[x, z]` et direction de la rue `[dx, dz]` (unitaire).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParkingSpot {
    pub pos: [f32; 2],
    pub dir: [f32; 2],
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Places garées, déterministes pour une graine donnée. Le long des rues où l'on se gare
/// (`lanes::parks`), une place tous les `STEP` m, à `largeur/2 − CURB_INSET` du centre : à droite
/// dans une rue à sens unique (la gauche reste libre pour rouler), des deux côtés en alternance
/// sinon, rien à moins de `NODE_CLEARANCE` d'un nœud. On en garde `FILL`, au plus `MAX_SPOTS`,
/// tirées au hasard parmi toutes les candidates (pas seulement les premières rues du fichier).
pub fn parking_spots(graph: &RoadGraph, seed: u64) -> Vec<ParkingSpot> {
    let mut candidates = Vec::new();
    for e in graph
        .edges
        .iter()
        .filter(|e| parks(&e.class, e.width, e.oneway))
    {
        let offset = e.width / 2.0 - CURB_INSET;
        let mut side = 1.0; // 1 = droite, -1 = gauche
        let mut s = 0.0; // abscisse curviligne de la prochaine place
        let mut start = 0.0; // abscisse du début du segment courant
        for w in e.points.windows(2) {
            let len = dist(w[0], w[1]);
            if len < 1e-3 {
                continue;
            }
            let dir = [(w[1][0] - w[0][0]) / len, (w[1][1] - w[0][1]) / len];
            // Droite de la direction (X est, Z sud) : (-dz, dx).
            let right = [-dir[1], dir[0]];
            while s <= start + len {
                let t = s - start;
                let pos = [
                    w[0][0] + dir[0] * t + right[0] * offset * side,
                    w[0][1] + dir[1] * t + right[1] * offset * side,
                ];
                if graph.nodes.iter().all(|&n| dist(n, pos) >= NODE_CLEARANCE) {
                    candidates.push(ParkingSpot { pos, dir });
                }
                if !e.oneway {
                    side = -side;
                }
                s += STEP;
            }
            start += len;
        }
    }

    // Mélange (Fisher-Yates) : tirage sans remise. On saute une place trop proche d'une
    // place déjà gardée (deux arêtes voisines), jusqu'à en avoir `take`.
    let take = ((candidates.len() as f32 * FILL).round() as usize).min(MAX_SPOTS);
    let mut rng = XorShift64::new(seed);
    for i in 0..candidates.len() {
        let j = i + rng.below(candidates.len() - i);
        candidates.swap(i, j);
    }
    let mut kept: Vec<ParkingSpot> = Vec::with_capacity(take);
    for c in candidates {
        if kept.len() == take {
            break;
        }
        if kept.iter().all(|k| dist(k.pos, c.pos) >= MIN_GAP) {
            kept.push(c);
        }
    }
    kept
}

/// Vrai si une voiture de demi-dimensions `half = [demi-largeur, demi-longueur]` posée sur
/// `spot` chevauche l'emprise d'un bâtiment (bord ou intérieur : les murs du jeu sont creux).
pub fn overlaps_building(spot: &ParkingSpot, half: [f32; 2], buildings: &[Building]) -> bool {
    let [dx, dz] = spot.dir;
    let [x, z] = spot.pos;
    let corners: Vec<(f64, f64)> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .iter()
        .map(|&(sr, sf)| {
            // sr : côté (droite = (-dz, dx)), sf : avant/arrière.
            let px = x + (-dz) * half[0] * sr + dx * half[1] * sf;
            let pz = z + dx * half[0] * sr + dz * half[1] * sf;
            (f64::from(px), f64::from(pz))
        })
        .collect();
    let car = Polygon::new(LineString::from(corners), vec![]);
    let reach = half[0].hypot(half[1]);
    let ring = |r: &[[f32; 2]]| {
        LineString::from(
            r.iter()
                .map(|p| (f64::from(p[0]), f64::from(p[1])))
                .collect::<Vec<_>>(),
        )
    };
    buildings.iter().any(|b| {
        // Tri rapide : boîte englobante de l'emprise contre le cercle qui contient la voiture.
        let (lo, hi) = b
            .outer
            .iter()
            .fold(([f32::MAX; 2], [f32::MIN; 2]), |(lo, hi), p| {
                (
                    [lo[0].min(p[0]), lo[1].min(p[1])],
                    [hi[0].max(p[0]), hi[1].max(p[1])],
                )
            });
        if x + reach < lo[0] || x - reach > hi[0] || z + reach < lo[1] || z - reach > hi[1] {
            return false;
        }
        Polygon::new(ring(&b.outer), b.holes.iter().map(|h| ring(h)).collect()).intersects(&car)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::RoadEdge;

    /// Rue droite de `a` à `b`, à double sens, large de 10 m, nœuds aux deux bouts.
    fn street(a: [f32; 2], b: [f32; 2], class: &str) -> RoadGraph {
        RoadGraph {
            nodes: vec![a, b],
            edges: vec![RoadEdge {
                a: 0,
                b: 1,
                points: vec![a, b],
                length: dist(a, b),
                name: None,
                oneway: false,
                width: 10.0,
                class: class.into(),
            }],
        }
    }

    /// Toutes les candidates d'un graphe (remplissage forcé à 100 % via beaucoup de tirages).
    fn all_candidates(g: &RoadGraph) -> usize {
        // FILL = 25 % : 4 × le nombre gardé ≈ nombre de candidates.
        (parking_spots(g, 1).len() as f32 / FILL).round() as usize
    }

    #[test]
    fn spots_keep_away_from_nodes_and_sit_at_curb() {
        let g = street([0.0, 0.0], [0.0, -200.0], "residential");
        let spots = parking_spots(&g, 3);
        assert!(!spots.is_empty());
        for s in &spots {
            assert!(g.nodes.iter().all(|&n| dist(n, s.pos) >= NODE_CLEARANCE));
            // Rue vers -Z : décalage en X de ±(10/2 − 1,1) = ±3,9 m.
            assert!((s.pos[0].abs() - 3.9).abs() < 1e-4, "{:?}", s.pos);
            assert_eq!(s.dir, [0.0, -1.0]);
        }
        // Les deux côtés sont utilisés.
        assert!(spots.iter().any(|s| s.pos[0] > 0.0) && spots.iter().any(|s| s.pos[0] < 0.0));
    }

    /// Rue à sens unique : on se gare à droite, les voitures passent à gauche.
    #[test]
    fn one_way_streets_park_on_the_right() {
        let mut g = street([0.0, 0.0], [0.0, -400.0], "residential");
        g.edges[0].oneway = true;
        g.edges[0].width = 6.0;
        let spots = parking_spots(&g, 3);
        assert!(spots.len() > 3);
        assert!(spots.iter().all(|s| (s.pos[0] - 1.9).abs() < 1e-4));
    }

    #[test]
    fn alternates_sides_every_step() {
        // 200 m : candidates à s = 22, 33, … 187 → 16 places (s = 0, 11, 189+ trop près).
        let g = street([0.0, 0.0], [0.0, -200.0], "residential");
        assert_eq!(all_candidates(&g), 16);
        // Avec 25 %, 4 places : chacune est du côté imposé par son abscisse.
        for s in parking_spots(&g, 9) {
            let k = (-s.pos[1] / STEP).round() as i32;
            let right = s.pos[0] > 0.0; // droite de -Z = +X
            assert_eq!(right, k % 2 == 0, "{:?}", s.pos);
        }
    }

    #[test]
    fn deterministic_capped_and_class_filtered() {
        let g = street([0.0, 0.0], [0.0, -200.0], "residential");
        assert_eq!(parking_spots(&g, 5), parking_spots(&g, 5));
        assert!(parking_spots(&street([0.0, 0.0], [0.0, -200.0], "primary"), 5).is_empty());
        let long = street([0.0, 0.0], [0.0, -20_000.0], "tertiary");
        assert_eq!(parking_spots(&long, 5).len(), MAX_SPOTS);
    }

    #[test]
    fn narrow_streets_and_close_spots_are_skipped() {
        let mut g = street([0.0, 0.0], [0.0, -200.0], "residential");
        g.edges[0].width = 3.0;
        assert!(parking_spots(&g, 5).is_empty());
        // Deux rues confondues : jamais deux voitures à moins de MIN_GAP.
        let mut g = street([0.0, 0.0], [0.0, -2000.0], "residential");
        g.edges.push(g.edges[0].clone());
        let spots = parking_spots(&g, 5);
        for (i, a) in spots.iter().enumerate() {
            assert!(spots[i + 1..].iter().all(|b| dist(a.pos, b.pos) >= MIN_GAP));
        }
    }

    #[test]
    fn building_overlap() {
        let house = Building {
            id: "b".into(),
            outer: vec![[3.0, -10.0], [10.0, -10.0], [10.0, 10.0], [3.0, 10.0]],
            holes: vec![],
            wall_h: 6.0,
            roof_h: 2.0,
        };
        let car = |x| ParkingSpot {
            pos: [x, 0.0],
            dir: [0.0, -1.0],
        };
        let half = [1.0, 2.4];
        let b = std::slice::from_ref(&house);
        assert!(!overlaps_building(&car(1.9), half, b)); // bord droit à 2,9 m
        assert!(overlaps_building(&car(2.5), half, b)); // mord le mur
        assert!(overlaps_building(&car(6.0), half, b)); // entièrement dedans
    }

    /// Sur la vraie map : nombre de places, et combien mordent sur un bâtiment
    /// (demi-dimensions du plus gros modèle, le SUV).
    #[test]
    fn real_map_spots() {
        let path = crate::city::default_map_file();
        let text = std::fs::read_to_string(&path).expect("carte de la ville par défaut absente");
        let map: crate::types::MapFile =
            serde_json::from_str(&text).expect("map illisible : relance mapgen");
        let spots = parking_spots(&map.graph, SEED);
        let blocked = spots
            .iter()
            .filter(|s| overlaps_building(s, [1.0, 2.4], &map.buildings))
            .count();
        println!("Places : {} ; sur un bâtiment : {blocked}", spots.len());
        for (i, a) in spots.iter().enumerate() {
            assert!(spots[i + 1..].iter().all(|b| dist(a.pos, b.pos) >= MIN_GAP));
        }
        assert!(spots.len() - blocked >= 60, "trop peu de places libres");
    }
}
