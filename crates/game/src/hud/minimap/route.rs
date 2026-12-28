//! Itinéraire (GPS) : plus court chemin par les rues entre deux points du monde.

use bevy::math::Vec2;

use crate::map::streets::{Streets, line_length};

/// Un itinéraire : polyligne du monde et longueur (m).
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub points: Vec<[f32; 2]>,
    pub length: f32,
}

/// Itinéraire de `from` à `to` : tronçon droit jusqu'à la rue la plus proche, le long des rues,
/// tronçon droit jusqu'à la destination. `None` si la carte n'a aucune rue.
pub fn plan(streets: &Streets, from: [f32; 2], to: [f32; 2]) -> Option<Route> {
    let (from, to) = (Vec2::from(from), Vec2::from(to));
    let mut points = vec![from];
    points.extend(streets.route(from, to)?.path);
    points.push(to);
    Some(Route {
        length: line_length(&points),
        points: points.into_iter().map(Into::into).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mapgen::types::{RoadEdge, RoadGraph};

    use crate::traffic::rules::WallGrid;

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

    /// Deux rues en L, de 0 à 2 par 1.
    fn streets() -> Streets {
        let nodes = vec![[0.0, 0.0], [0.0, 60.0], [80.0, 60.0]];
        let graph = RoadGraph {
            edges: vec![
                edge(0, 1, nodes[0], nodes[1]),
                edge(1, 2, nodes[1], nodes[2]),
            ],
            nodes,
        };
        Streets::new(&graph, &WallGrid::new([], 20.0))
    }

    #[test]
    fn route_follows_streets_and_adds_end_legs() {
        let r = plan(&streets(), [-5.0, 2.0], [85.0, 62.0]).unwrap();
        assert_eq!(r.points.first(), Some(&[-5.0, 2.0]));
        assert_eq!(r.points.last(), Some(&[85.0, 62.0]));
        assert!(r.points.contains(&[0.0, 60.0]), "passe par le carrefour 1");
        // 58 + 80 m de rues, plus les deux petits tronçons de raccord.
        assert!(r.length > 138.0 && r.length < 152.0, "{}", r.length);
    }

    #[test]
    fn no_street_gives_no_route() {
        assert!(plan(&Streets::default(), [0.0, 0.0], [1.0, 1.0]).is_none());
    }
}
