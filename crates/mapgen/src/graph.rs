//! Graphe routier : construction à partir des routes, nœud le plus proche, A*.
//!
//! Nœuds = extrémités des routes et nœuds OSM partagés (carrefours). Arêtes = morceaux de
//! polyligne entre deux nœuds. A* ignore les sens uniques : la police roule sirène allumée.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};

use geo::{Intersects, Line, LineString, Polygon, coord};
use petgraph::graph::{NodeIndex, UnGraph};
use petgraph::unionfind::UnionFind;

use crate::types::{Area, GraphPoint, Rect, Road, RoadEdge, RoadGraph};

/// Morceau praticable d'une route : la route et ses `(id OSM, point)`.
type Run<'a> = (&'a Road, Vec<(u64, [f32; 2])>);

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Construit le graphe. `keep(a, b)` dit si le segment `a → b` d'une route est praticable :
/// un segment refusé coupe la route, et ses deux bouts deviennent des nœuds.
pub fn build(roads: &[Road], keep: impl Fn([f32; 2], [f32; 2]) -> bool) -> RoadGraph {
    // 1. Morceaux de route dont tous les segments sont praticables.
    let mut runs: Vec<Run> = Vec::new();
    for r in roads {
        let mut run = Vec::new();
        for (i, (&id, &p)) in r.nodes.iter().zip(&r.points).enumerate() {
            if i > 0 && !keep(r.points[i - 1], p) {
                if run.len() >= 2 {
                    runs.push((r, std::mem::take(&mut run)));
                }
                run.clear();
            }
            run.push((id, p));
        }
        if run.len() >= 2 {
            runs.push((r, run));
        }
    }

    // 2. Nombre d'apparitions de chaque nœud OSM : ≥ 2 = carrefour.
    let mut count: HashMap<u64, u32> = HashMap::new();
    for (_, run) in &runs {
        for (id, _) in run {
            *count.entry(*id).or_default() += 1;
        }
    }

    // 3. Coupe chaque morceau aux carrefours.
    let mut graph = RoadGraph::default();
    let mut index: HashMap<u64, u32> = HashMap::new();
    let mut node = |(id, p): (u64, [f32; 2]), nodes: &mut Vec<[f32; 2]>| {
        *index.entry(id).or_insert_with(|| {
            nodes.push(p);
            (nodes.len() - 1) as u32
        })
    };
    for (road, run) in &runs {
        let mut start = 0;
        for i in 1..run.len() {
            if i < run.len() - 1 && count[&run[i].0] < 2 {
                continue;
            }
            let points: Vec<_> = run[start..=i].iter().map(|(_, p)| *p).collect();
            let a = node(run[start], &mut graph.nodes);
            let b = node(run[i], &mut graph.nodes);
            graph.edges.push(RoadEdge {
                a,
                b,
                length: points.windows(2).map(|w| dist(w[0], w[1])).sum(),
                points,
                name: road.name.clone(),
                oneway: road.oneway,
                width: road.width,
                class: road.class.clone(),
            });
            start = i;
        }
    }
    graph
}

/// Test « segment praticable » : les deux bouts dans `play` et aucun contact avec l'eau
/// (les ponts sont fermés depuis P09).
pub fn playable_segment(play: Rect, water: &[Area]) -> impl Fn([f32; 2], [f32; 2]) -> bool + use<> {
    let dry = dry_segment(water);
    move |a, b| play.contains(a) && play.contains(b) && dry(a, b)
}

/// Test « segment au sec » : aucun contact avec l'eau.
pub fn dry_segment(water: &[Area]) -> impl Fn([f32; 2], [f32; 2]) -> bool + use<> {
    let ring = |r: &[[f32; 2]]| {
        LineString::from(
            r.iter()
                .map(|p| (f64::from(p[0]), f64::from(p[1])))
                .collect::<Vec<_>>(),
        )
    };
    let polygons: Vec<Polygon> = water
        .iter()
        .map(|a| Polygon::new(ring(&a.outer), a.holes.iter().map(|h| ring(h)).collect()))
        .collect();
    move |a, b| {
        let c = |p: [f32; 2]| coord! { x: f64::from(p[0]), y: f64::from(p[1]) };
        let line = Line::new(c(a), c(b));
        !polygons.iter().any(|w| w.intersects(&line))
    }
}

impl RoadGraph {
    /// Le nœud le plus proche de `pos` (`None` si le graphe est vide).
    pub fn nearest_node(&self, pos: [f32; 2]) -> Option<u32> {
        (0..self.nodes.len() as u32).min_by(|&i, &j| {
            dist(self.nodes[i as usize], pos).total_cmp(&dist(self.nodes[j as usize], pos))
        })
    }

    /// Rattache chaque point à son nœud le plus proche. Les points à plus de `max_dist` mètres
    /// de tout nœud (hors de la zone jouable, de l'autre côté de l'eau…) sont jetés.
    pub fn attach(&self, points: &[[f32; 2]], max_dist: f32) -> Vec<GraphPoint> {
        points
            .iter()
            .filter_map(|&pos| {
                let node = self.nearest_node(pos)?;
                (dist(self.nodes[node as usize], pos) <= max_dist)
                    .then_some(GraphPoint { pos, node })
            })
            .collect()
    }

    /// Plus court chemin de `from` à `to` (liste de nœuds, extrémités comprises), sens uniques
    /// ignorés. `None` si les nœuds n'existent pas ou ne sont pas reliés.
    pub fn astar(&self, from: u32, to: u32) -> Option<Vec<u32>> {
        let goal = *self.nodes.get(to as usize)?;
        self.nodes.get(from as usize)?;
        // shortcut: graphe petgraph reconstruit à chaque appel (≈ coût de la recherche elle-même) ;
        // à mettre en cache si le profilage de la police (P13) le montre.
        let mut g = UnGraph::<(), f32>::with_capacity(self.nodes.len(), self.edges.len());
        for _ in &self.nodes {
            g.add_node(());
        }
        for e in &self.edges {
            g.add_edge(
                NodeIndex::new(e.a as usize),
                NodeIndex::new(e.b as usize),
                e.length,
            );
        }
        let (_, path) = petgraph::algo::astar(
            &g,
            NodeIndex::new(from as usize),
            |n| n.index() == to as usize,
            |e| *e.weight(),
            // Distance à vol d'oiseau : jamais plus longue que la route, donc A* reste exact.
            |n| dist(self.nodes[n.index()], goal),
        )?;
        Some(path.into_iter().map(|n| n.index() as u32).collect())
    }

    /// Polyligne qui suit les rues d'un chemin de nœuds. Entre deux nœuds reliés par plusieurs
    /// arêtes, prend la plus courte ; sans arête, relie les deux nœuds en ligne droite.
    pub fn path_polyline(&self, path: &[u32]) -> Vec<[f32; 2]> {
        let mut out: Vec<[f32; 2]> = path
            .first()
            .and_then(|&n| self.nodes.get(n as usize))
            .into_iter()
            .copied()
            .collect();
        for w in path.windows(2) {
            let (u, v) = (w[0], w[1]);
            let edge = self
                .edges
                .iter()
                .filter(|e| (e.a, e.b) == (u, v) || (e.a, e.b) == (v, u))
                .min_by(|x, y| x.length.total_cmp(&y.length));
            match edge {
                Some(e) if e.a == u => out.extend(&e.points[1..]),
                Some(e) => out.extend(e.points.iter().rev().skip(1)),
                None => out.extend(self.nodes.get(v as usize)),
            }
        }
        out
    }

    /// Garde la plus grande composante connexe (les nœuds sont renumérotés) et rend le nombre de
    /// nœuds retirés. Une rue sans lien avec le reste piège ce qui y apparaît : ni la police ni le
    /// GPS n'y trouvent de chemin.
    pub fn keep_largest_component(&mut self) -> usize {
        let mut sets = UnionFind::<usize>::new(self.nodes.len());
        for e in &self.edges {
            sets.union(e.a as usize, e.b as usize);
        }
        // (taille, premier nœud) par composante : à taille égale, la première gagne, pour que la
        // carte soit la même à chaque génération.
        let mut sizes: BTreeMap<usize, (usize, Reverse<usize>)> = BTreeMap::new();
        for i in 0..self.nodes.len() {
            let entry = sizes.entry(sets.find(i)).or_insert((0, Reverse(i)));
            entry.0 += 1;
        }
        let Some((&root, _)) = sizes.iter().max_by_key(|(_, size)| **size) else {
            return 0;
        };
        let before = self.nodes.len();
        let mut remap = vec![None; before];
        let mut nodes = Vec::new();
        for (i, &p) in self.nodes.iter().enumerate() {
            if sets.find(i) == root {
                remap[i] = Some(nodes.len() as u32);
                nodes.push(p);
            }
        }
        self.nodes = nodes;
        self.edges.retain_mut(|e| {
            let (Some(a), Some(b)) = (remap[e.a as usize], remap[e.b as usize]) else {
                return false;
            };
            (e.a, e.b) = (a, b);
            true
        });
        before - self.nodes.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Route de nœuds OSM `ids` aux points `pts`.
    fn road(ids: &[u64], pts: &[[f32; 2]]) -> Road {
        Road {
            id: 0,
            nodes: ids.to_vec(),
            points: pts.to_vec(),
            class: "residential".into(),
            name: None,
            oneway: false,
            width: 6.0,
        }
    }

    const ALL: fn([f32; 2], [f32; 2]) -> bool = |_, _| true;

    #[test]
    fn middle_points_are_not_nodes() {
        let g = build(
            &[road(&[1, 2, 3], &[[0.0, 0.0], [3.0, 4.0], [3.0, 10.0]])],
            ALL,
        );
        assert_eq!(g.nodes, [[0.0, 0.0], [3.0, 10.0]]);
        assert_eq!(g.edges.len(), 1);
        assert_eq!(g.edges[0].points.len(), 3);
        assert_eq!(g.edges[0].length, 11.0);
    }

    #[test]
    fn crossing_splits_both_roads() {
        let mut ns = road(&[4, 2, 5], &[[0.0, -10.0], [0.0, 0.0], [0.0, 10.0]]);
        ns.oneway = true;
        let ew = road(&[1, 2, 3], &[[-10.0, 0.0], [0.0, 0.0], [10.0, 0.0]]);
        let g = build(&[ew, ns], ALL);
        assert_eq!((g.nodes.len(), g.edges.len()), (5, 4));
        assert!(g.edges.iter().all(|e| e.length == 10.0));
        // Le sens unique est gardé sur ses deux morceaux, dans le bon ordre.
        let one: Vec<_> = g.edges.iter().filter(|e| e.oneway).collect();
        assert_eq!(one.len(), 2);
        assert_eq!(one[0].points, [[0.0, -10.0], [0.0, 0.0]]);
    }

    #[test]
    fn closed_way_gives_a_loop() {
        let pts = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 0.0]];
        let g = build(&[road(&[1, 2, 3, 1], &pts)], ALL);
        assert_eq!(g.nodes.len(), 1);
        assert_eq!((g.edges[0].a, g.edges[0].b), (0, 0));
    }

    #[test]
    fn refused_segment_cuts_the_road() {
        let pts = [
            [0.0, 0.0],
            [10.0, 0.0],
            [20.0, 0.0],
            [30.0, 0.0],
            [40.0, 0.0],
        ];
        // Refuse le segment 10 → 20 : reste [0, 10] et [20, 30, 40].
        let g = build(&[road(&[1, 2, 3, 4, 5], &pts)], |a, _| a[0] != 10.0);
        assert_eq!(g.nodes.len(), 4);
        let lengths: Vec<_> = g.edges.iter().map(|e| e.length).collect();
        assert_eq!(lengths, [10.0, 20.0]);
    }

    #[test]
    fn playable_segment_rejects_water_and_outside() {
        let play = Rect {
            min: [-100.0, -100.0],
            max: [100.0, 100.0],
        };
        let river = Area {
            outer: vec![[-100.0, 10.0], [100.0, 10.0], [100.0, 20.0], [-100.0, 20.0]],
            holes: vec![],
        };
        let ok = playable_segment(play, &[river]);
        assert!(ok([0.0, 0.0], [0.0, 5.0]));
        assert!(!ok([0.0, 0.0], [0.0, 30.0])); // pont
        assert!(!ok([0.0, 0.0], [150.0, 0.0])); // sort de la zone
    }

    /// A(0,0) B(10,0) C(10,10) D(0,30) en boucle (C → A plus court par B), plus une route
    /// courbe et longue A → B parallèle à l'arête droite.
    fn square() -> RoadGraph {
        let (a, b, c, d) = ([0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 30.0]);
        build(
            &[
                road(&[1, 9, 2], &[a, [5.0, -20.0], b]),
                road(&[2, 1], &[b, a]),
                road(&[2, 3], &[b, c]),
                road(&[3, 4], &[c, d]),
                road(&[4, 1], &[d, a]),
            ],
            ALL,
        )
    }

    #[test]
    fn astar_and_polyline() {
        let g = square();
        let (a, c) = (g.nearest_node([-1.0, 1.0]), g.nearest_node([9.0, 12.0]));
        let (a, c) = (a.expect("graphe vide"), c.expect("graphe vide"));
        let path = g.astar(c, a).expect("chemin");
        assert_eq!(path.len(), 3);
        let line = g.path_polyline(&path);
        // Pas de point en double aux nœuds, et jamais la route courbe (point z = -20).
        assert_eq!(line.len(), 3);
        assert!(line.iter().all(|p| p[1] >= 0.0), "{line:?}");
        assert_eq!((line[0], line[2]), ([10.0, 10.0], [0.0, 0.0]));
        assert_eq!(g.astar(a, 99), None);
    }

    /// Une rue isolée disparaît, et les arêtes restantes visent toujours les bons nœuds.
    #[test]
    fn isolated_streets_are_dropped() {
        let far = road(&[90, 91], &[[500.0, 0.0], [510.0, 0.0]]);
        let main = road(&[1, 2], &[[0.0, 0.0], [10.0, 0.0]]);
        let side = road(&[2, 3], &[[10.0, 0.0], [10.0, 20.0]]);
        let mut g = build(&[far, main, side], ALL);
        assert_eq!(g.keep_largest_component(), 2, "nœuds retirés");
        assert_eq!(g.nodes, [[0.0, 0.0], [10.0, 0.0], [10.0, 20.0]]);
        assert_eq!(g.edges.len(), 2);
        for e in &g.edges {
            assert_eq!(e.points[0], g.nodes[e.a as usize]);
            assert_eq!(e.points[e.points.len() - 1], g.nodes[e.b as usize]);
        }
        assert_eq!(g.keep_largest_component(), 0, "déjà fait");
    }

    #[test]
    fn polyline_reverses_edges() {
        let g = build(
            &[road(&[1, 2, 3], &[[0.0, 0.0], [5.0, 5.0], [10.0, 0.0]])],
            ALL,
        );
        assert_eq!(
            g.path_polyline(&[1, 0]),
            [[10.0, 0.0], [5.0, 5.0], [0.0, 0.0]]
        );
    }

    /// Sur la vraie map (`assets/map/<ville>.json`, à régénérer avant) : tous les nœuds sont
    /// reliés entre eux.
    #[test]
    fn real_map_is_connected() {
        let path = crate::city::default_map_file();
        let text = std::fs::read_to_string(&path).expect("carte de la ville par défaut absente");
        let map: crate::types::MapFile =
            serde_json::from_str(&text).expect("map illisible : relance mapgen");
        let mut whole = map.graph.clone();
        assert!(whole.nodes.len() > 100, "graphe presque vide");
        assert_eq!(whole.keep_largest_component(), 0, "nœuds isolés");

        // Le chemin de F2 (apparition → commissariat) existe et suit à peu près la ligne droite.
        let g = &map.graph;
        let (from, to) = (
            g.nearest_node(map.spawn),
            g.nearest_node(map.police_station),
        );
        let path = g.astar(from.expect("graphe vide"), to.expect("graphe vide"));
        let line = g.path_polyline(&path.expect("commissariat injoignable"));
        let length: f32 = line.windows(2).map(|w| dist(w[0], w[1])).sum();
        let ratio = length / dist(map.spawn, map.police_station);
        println!("Apparition → commissariat : {length:.0} m, {ratio:.2} × la ligne droite");
        assert!(ratio < 2.5, "chemin trop long : {ratio:.2}");
    }

    #[test]
    fn attach_to_nearest_node_within_range() {
        let g = build(&[road(&[1, 2], &[[0.0, 0.0], [100.0, 0.0]])], ALL);
        let near_b = g.nearest_node([100.0, 0.0]);
        let got = g.attach(&[[90.0, 5.0], [10.0, -3.0], [50.0, 200.0]], 40.0);
        assert_eq!(got.len(), 2, "le point à 200 m est jeté");
        assert_eq!(Some(got[0].node), near_b);
        assert_eq!(got[1].pos, [10.0, -3.0]);
    }
}
