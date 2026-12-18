//! Itinéraire (GPS) : plus court chemin sur le graphe routier entre deux points du monde.

use mapgen::types::RoadGraph;

/// Un itinéraire : polyligne du monde et longueur (m).
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub points: Vec<[f32; 2]>,
    pub length: f32,
}

/// Nœud du graphe le plus proche de `p`, `None` si le graphe est vide.
pub fn nearest(graph: &RoadGraph, p: [f32; 2]) -> Option<u32> {
    graph.nearest_node(p)
}

/// Itinéraire de `from` à `to` : tronçon droit jusqu'au carrefour le plus proche, A* sur les rues,
/// tronçon droit jusqu'à la destination. `None` si les deux nœuds ne sont pas reliés.
pub fn plan(graph: &RoadGraph, from: [f32; 2], to: [f32; 2]) -> Option<Route> {
    let (a, b) = (nearest(graph, from)?, nearest(graph, to)?);
    let nodes = graph.astar(a, b)?;
    let mut points = vec![from];
    points.extend(graph.path_polyline(&nodes));
    points.push(to);
    let length = points
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    Some(Route { points, length })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mapgen::types::RoadEdge;

    fn edge(a: u32, b: u32, pa: [f32; 2], pb: [f32; 2]) -> RoadEdge {
        RoadEdge {
            a,
            b,
            points: vec![pa, pb],
            length: (pb[0] - pa[0]).hypot(pb[1] - pa[1]),
            name: None,
            oneway: false,
            width: 6.0,
            class: "residential".into(),
        }
    }

    /// Deux routes de 0 à 2 : le détour par 1 (L) ou la route directe (longue de 100 m).
    fn graph() -> RoadGraph {
        let nodes = vec![[0.0, 0.0], [0.0, 60.0], [80.0, 60.0], [500.0, 500.0]];
        RoadGraph {
            edges: vec![
                edge(0, 1, nodes[0], nodes[1]),
                edge(1, 2, nodes[1], nodes[2]),
            ],
            nodes,
        }
    }

    #[test]
    fn route_follows_streets_and_adds_end_legs() {
        let r = plan(&graph(), [-5.0, 2.0], [85.0, 62.0]).unwrap();
        assert_eq!(r.points.first(), Some(&[-5.0, 2.0]));
        assert_eq!(r.points.last(), Some(&[85.0, 62.0]));
        assert!(r.points.contains(&[0.0, 60.0]), "passe par le carrefour 1");
        // 60 + 80 m de rues, plus les deux petits tronçons de raccord.
        assert!(r.length > 140.0 && r.length < 155.0, "{}", r.length);
    }

    #[test]
    fn unreachable_or_empty_graph_gives_none() {
        // Le nœud 3 n'est relié à rien.
        assert!(plan(&graph(), [0.0, 0.0], [500.0, 500.0]).is_none());
        assert!(plan(&RoadGraph::default(), [0.0, 0.0], [1.0, 1.0]).is_none());
    }
}
