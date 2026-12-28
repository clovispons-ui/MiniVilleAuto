//! Rues où une voiture passe vraiment, et chemin le plus court de l'une à l'autre.
//!
//! Le graphe de la carte vient des tracés d'OSM : quelques passages privés y traversent un
//! immeuble, et le carrefour « le plus proche » d'une boutique est parfois de l'autre côté du pâté
//! de maisons. Ici, un trajet part du point de rue le plus proche et finit de même, sans prendre
//! ces passages. La police et le GPS s'en servent.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use bevy::prelude::*;
use mapgen::types::{MapFile, RoadGraph};

use crate::traffic::rules::{WallGrid, closest, path_clearance};

/// Marge (m) entre l'axe d'une rue et les murs pour qu'une voiture de 1,85 m y passe.
const CAR_CLEAR: f32 = 1.2;
/// Pas (m) de la mesure le long d'une rue.
const CLEAR_STEP: f32 = 1.5;
/// Un mètre à contresens d'une rue à sens unique en compte autant : la police (et le GPS) ne la
/// remonte que si le détour est vraiment long. En face, le trafic lui bouche la voie.
const WRONG_WAY: f32 = 3.0;
/// Deux points de chemin plus proches que ça (m) n'en font qu'un.
const SAME_POINT: f32 = 0.05;

/// Un morceau de rue entre deux carrefours.
#[derive(Debug, Clone)]
struct Street {
    ends: [u32; 2],
    line: Vec<Vec2>,
    length: f32,
    oneway: bool,
}

/// Un point sur une rue : la rue, et la distance (m) depuis son début.
#[derive(Debug, Clone, Copy)]
struct Spot {
    street: usize,
    along: f32,
    at: Vec2,
}

/// Un trajet : le chemin, et son coût (m), où le contresens compte `WRONG_WAY` fois.
#[derive(Debug, Clone, PartialEq)]
pub struct Trip {
    pub path: Vec<Vec2>,
    pub cost: f32,
}

/// Les rues ouvertes aux voitures, toutes reliées entre elles.
#[derive(Resource, Debug, Default)]
pub struct Streets {
    streets: Vec<Street>,
    /// Rues qui partent de chaque carrefour du graphe (vide : aucune voiture n'y arrive).
    arms: Vec<Vec<usize>>,
    /// Carrefours atteignables.
    corners: Vec<Vec2>,
}

/// Longueur (m) d'une ligne brisée.
pub fn line_length(line: &[Vec2]) -> f32 {
    line.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// Morceau de `line` entre deux distances depuis son début, dans le sens de `from` vers `to`.
fn cut(line: &[Vec2], from: f32, to: f32) -> Vec<Vec2> {
    let (lo, hi) = (from.min(to), from.max(to));
    let mut out = Vec::new();
    let mut done = 0.0;
    for w in line.windows(2) {
        let len = w[0].distance(w[1]);
        let (a, b) = (lo.max(done), hi.min(done + len));
        if a <= b && len > 0.0 {
            out.push(w[0].lerp(w[1], (a - done) / len));
            out.push(w[0].lerp(w[1], (b - done) / len));
        }
        done += len;
    }
    if from > to {
        out.reverse();
    }
    out
}

impl Streets {
    pub fn of_map(map: &MapFile) -> Self {
        Self::new(&map.graph, &crate::traffic::building_walls(map))
    }

    pub fn new(graph: &RoadGraph, walls: &WallGrid) -> Self {
        let mut streets: Vec<Street> = graph
            .edges
            .iter()
            .map(|e| {
                let line: Vec<Vec2> = e.points.iter().map(|&p| Vec2::from(p)).collect();
                Street {
                    ends: [e.a, e.b],
                    length: line_length(&line),
                    line,
                    oneway: e.oneway,
                }
            })
            .filter(|s| {
                s.length > 0.0
                    && path_clearance(walls, &s.line, CLEAR_STEP, 2.0 * CAR_CLEAR) >= CAR_CLEAR
            })
            .collect();
        // Sans ses passages bouchés, le graphe peut tomber en morceaux : on garde le plus grand.
        let group = groups(&streets, graph.nodes.len());
        let mut sizes = vec![0_usize; graph.nodes.len()];
        for s in &streets {
            sizes[group[s.ends[0] as usize]] += 1;
        }
        let main = (0..sizes.len()).max_by_key(|&g| (sizes[g], Reverse(g)));
        streets.retain(|s| Some(group[s.ends[0] as usize]) == main);
        let mut arms = vec![Vec::new(); graph.nodes.len()];
        for (i, s) in streets.iter().enumerate() {
            for end in s.ends {
                arms[end as usize].push(i);
            }
        }
        let corners = graph
            .nodes
            .iter()
            .zip(&arms)
            .filter(|(_, a)| !a.is_empty())
            .map(|(&p, _)| Vec2::from(p))
            .collect();
        Self {
            streets,
            arms,
            corners,
        }
    }

    /// Une voiture peut-elle arriver au carrefour `node` du graphe ?
    pub fn reaches(&self, node: usize) -> bool {
        self.arms.get(node).is_some_and(|a| !a.is_empty())
    }

    /// Tous les carrefours atteignables.
    pub fn corners(&self) -> &[Vec2] {
        &self.corners
    }

    /// Point de rue le plus proche de `p` (`p` lui-même s'il n'y a aucune rue).
    pub fn nearest(&self, p: Vec2) -> Vec2 {
        self.locate(p).map_or(p, |s| s.at)
    }

    fn locate(&self, p: Vec2) -> Option<Spot> {
        let mut best: Option<(f32, Spot)> = None;
        for (street, s) in self.streets.iter().enumerate() {
            let mut along = 0.0;
            for w in s.line.windows(2) {
                let at = closest(w[0], w[1], p);
                let d = at.distance_squared(p);
                if best.is_none_or(|(b, _)| d < b) {
                    let along = along + w[0].distance(at);
                    best = Some((d, Spot { street, along, at }));
                }
                along += w[0].distance(w[1]);
            }
        }
        best.map(|(_, s)| s)
    }

    /// Chemin le plus court par les rues, du point de rue le plus proche de `from` à celui de
    /// `to`. `None` si la carte n'a aucune rue.
    pub fn route(&self, from: Vec2, to: Vec2) -> Option<Trip> {
        let (s, t) = (self.locate(from)?, self.locate(to)?);
        let direct = (s.street == t.street).then(|| {
            let street = &self.streets[s.street];
            Trip {
                path: cut(&street.line, s.along, t.along),
                cost: street.cost(s.along, t.along),
            }
        });
        let mut trip = direct
            .into_iter()
            .chain(self.around(s, t))
            .min_by(|a, b| a.cost.total_cmp(&b.cost))?;
        trip.path.dedup_by(|b, a| a.distance(*b) < SAME_POINT);
        Some(trip)
    }

    /// `route` par les carrefours : Dijkstra, qui part des deux bouts de la première rue.
    fn around(&self, s: Spot, t: Spot) -> Option<Trip> {
        let mut cost = vec![f32::INFINITY; self.arms.len()];
        let mut via: Vec<Option<usize>> = vec![None; self.arms.len()];
        // Les coûts sont positifs : leurs bits se rangent dans le même ordre qu'eux.
        let mut queue = BinaryHeap::new();
        let first = &self.streets[s.street];
        for (end, c) in [
            (first.ends[0], first.cost(s.along, 0.0)),
            (first.ends[1], first.cost(s.along, first.length)),
        ] {
            if c < cost[end as usize] {
                cost[end as usize] = c;
                queue.push(Reverse((c.to_bits(), end)));
            }
        }
        while let Some(Reverse((bits, node))) = queue.pop() {
            let c = f32::from_bits(bits);
            if c > cost[node as usize] {
                continue;
            }
            for &i in &self.arms[node as usize] {
                let street = &self.streets[i];
                let next = street.other(node);
                let from = street.start_of(node);
                let total = c + street.cost(from, street.length - from);
                if total < cost[next as usize] {
                    cost[next as usize] = total;
                    via[next as usize] = Some(i);
                    queue.push(Reverse((total.to_bits(), next)));
                }
            }
        }
        let last = &self.streets[t.street];
        let arrive = |end: usize| {
            let node = last.ends[end];
            cost[node as usize] + last.cost(last.start_of(node), t.along)
        };
        let end = usize::from(arrive(1) < arrive(0));
        if !arrive(end).is_finite() {
            return None;
        }
        // On remonte de la fin au début, puis on retourne le tout.
        let mut node = last.ends[end];
        let mut back = cut(&last.line, t.along, last.start_of(node));
        while let Some(i) = via[node as usize] {
            let street = &self.streets[i];
            let from = street.start_of(node);
            back.extend(cut(&street.line, from, street.length - from));
            node = street.other(node);
        }
        back.extend(cut(&first.line, first.start_of(node), s.along));
        back.reverse();
        Some(Trip {
            path: back,
            cost: arrive(end),
        })
    }
}

impl Street {
    fn other(&self, node: u32) -> u32 {
        self.ends[usize::from(self.ends[0] == node)]
    }

    /// Distance depuis le début de la rue où se trouve son carrefour `node`.
    fn start_of(&self, node: u32) -> f32 {
        if self.ends[0] == node {
            0.0
        } else {
            self.length
        }
    }

    /// Coût pour aller de `from` à `to`, deux distances depuis le début de la rue.
    fn cost(&self, from: f32, to: f32) -> f32 {
        let wrong = self.oneway && to < from;
        (to - from).abs() * if wrong { WRONG_WAY } else { 1.0 }
    }
}

/// Numéro du groupe de rues reliées auquel appartient chaque carrefour.
fn groups(streets: &[Street], nodes: usize) -> Vec<usize> {
    let mut group: Vec<usize> = (0..nodes).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    for s in streets {
        let (a, b) = (
            root(&mut group, s.ends[0] as usize),
            root(&mut group, s.ends[1] as usize),
        );
        group[a.max(b)] = a.min(b);
    }
    (0..nodes).map(|i| root(&mut group, i)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mapgen::types::RoadEdge;

    const fn v(x: f32, z: f32) -> Vec2 {
        Vec2::new(x, z)
    }

    /// Un carré de 100 m (0, 1, 2, 3) et un passage (4) au milieu du bloc, relié à 0.
    fn square() -> RoadGraph {
        let nodes = vec![
            [0.0, 0.0],
            [100.0, 0.0],
            [100.0, 100.0],
            [0.0, 100.0],
            [50.0, 40.0],
        ];
        let edge = |a: usize, b: usize| RoadEdge {
            a: a as u32,
            b: b as u32,
            points: vec![nodes[a], nodes[b]],
            length: 0.0,
            name: None,
            oneway: false,
            width: 6.0,
            class: "residential".into(),
        };
        RoadGraph {
            edges: vec![edge(0, 1), edge(1, 2), edge(2, 3), edge(3, 0), edge(0, 4)],
            nodes,
        }
    }

    /// Mêmes points, au centimètre près.
    fn same(a: &[Vec2], b: &[Vec2]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.distance(*b) < 0.01)
    }

    #[test]
    fn a_route_starts_and_ends_on_the_nearest_street() {
        let streets = Streets::new(&square(), &WallGrid::new([], 20.0));
        let route = |from, to| streets.route(from, to).unwrap().path;
        let path = route(v(90.0, -4.0), v(104.0, 30.0));
        assert!(same(&path, &[v(90.0, 0.0), v(100.0, 0.0), v(100.0, 30.0)]));
        // Même rue, à rebours : pas de détour par un carrefour.
        let path = route(v(80.0, 3.0), v(30.0, -3.0));
        assert!(same(&path, &[v(80.0, 0.0), v(30.0, 0.0)]));
        // Le plus court des deux tours du pâté de maisons.
        let path = route(v(100.0, 90.0), v(-2.0, 60.0));
        assert!((line_length(&path) - (10.0 + 100.0 + 40.0)).abs() < 0.01);
        assert!(Streets::default().route(Vec2::ZERO, Vec2::X).is_none());
    }

    /// Sens unique de 0 vers 1, sur 200 m : on le remonte sur 30 m, mais pas en entier.
    #[test]
    fn a_long_one_way_street_is_not_taken_backwards() {
        let mut graph = square();
        for n in [1, 2] {
            graph.nodes[n][0] = 200.0;
        }
        for e in &mut graph.edges {
            e.points = vec![graph.nodes[e.a as usize], graph.nodes[e.b as usize]];
        }
        graph.edges[0].oneway = true;
        let streets = Streets::new(&graph, &WallGrid::new([], 20.0));
        let route = |from, to| streets.route(v(from, 0.0), v(to, 0.0)).unwrap();
        let short = route(60.0, 30.0);
        assert!((line_length(&short.path) - 30.0).abs() < 0.01);
        assert!((short.cost - 90.0).abs() < 0.01, "{}", short.cost);
        // 198 m à contresens en coûtent 594 : le tour, 402 m, vaut mieux.
        let long = route(199.0, 1.0);
        assert!((line_length(&long.path) - 402.0).abs() < 0.01);
        assert!(route(1.0, 199.0).cost < 199.0);
    }

    /// Le passage traverse un mur : aucune voiture n'y va, même si c'est la rue la plus proche.
    #[test]
    fn a_walled_passage_is_closed() {
        let wall = WallGrid::new([(v(10.0, 30.0), v(40.0, 10.0))], 20.0);
        let streets = Streets::new(&square(), &wall);
        assert!(!streets.reaches(4) && streets.reaches(0));
        assert_eq!(streets.corners().len(), 4);
        assert!(same(&[streets.nearest(v(50.0, 38.0))], &[v(50.0, 0.0)]));
    }

    /// Sur la vraie carte : presque tout reste ouvert, et de n'importe quelle boutique à une autre
    /// la police a un chemin où elle passe.
    #[test]
    fn every_shop_of_the_real_map_can_be_reached() {
        let map = crate::map::test_map();
        let walls = crate::traffic::building_walls(&map);
        let streets = Streets::new(&map.graph, &walls);
        let share = streets.streets.len() as f32 / map.graph.edges.len() as f32;
        assert!(share > 0.9, "{share}");
        let shops: Vec<Vec2> = map.pois.iter().map(|p| Vec2::from(p.pos)).collect();
        assert!(!shops.is_empty());
        for pair in shops.windows(2).step_by(7) {
            let path = streets.route(pair[0], pair[1]).expect("un chemin").path;
            assert!(path.iter().all(|p| p.is_finite()));
            let clear = path_clearance(&walls, &path, 1.0, 3.0);
            assert!(clear > 1.0, "{} à {} : {clear}", pair[0], pair[1]);
        }
    }
}
