//! F2 (feature `dev`) : dessine le graphe routier et le chemin A* du joueur vers le commissariat.

use bevy::prelude::*;

use crate::core::{DrivenBy, MapData, Player, RoadGraph};
use crate::input::Action;

/// Hauteur des dessins : au-dessus des routes (y = 0,02) pour ne pas clignoter avec elles.
const GRAPH_Y: f32 = 0.15;
const PATH_Y: f32 = 0.4;
const NODE_RADIUS: f32 = 0.6;
const STATION_RADIUS: f32 = 3.0;
const EDGE_COLOR: Color = Color::srgb(1.0, 0.85, 0.1);
const ONEWAY_COLOR: Color = Color::srgb(0.95, 0.1, 0.1);
const NODE_COLOR: Color = Color::WHITE;
const PATH_COLOR: Color = Color::srgb(0.1, 0.95, 0.3);
const STATION_COLOR: Color = Color::srgb(0.2, 0.4, 1.0);

/// Graphe affiché ou non (basculé par F2).
#[derive(Resource, Default)]
pub struct ShowGraph(bool);

/// F2 : affiche ou cache le graphe.
pub fn toggle_graph(keys: Res<ButtonInput<Action>>, mut show: ResMut<ShowGraph>) {
    if keys.just_pressed(Action::DebugGraph) {
        show.0 = !show.0;
    }
}

fn v3(p: [f32; 2], y: f32) -> Vec3 {
    Vec3::new(p[0], y, p[1])
}

/// Dessine arêtes (sens unique en rouge), nœuds, commissariat et chemin A* du joueur.
/// Le chemin n'est recalculé que si le nœud de départ change (`Local` garde le dernier).
pub fn draw_graph(
    show: Res<ShowGraph>,
    graph: Res<RoadGraph>,
    map: Res<MapData>,
    player: Single<(Entity, &Transform), With<Player>>,
    driven: Query<(&Transform, &DrivenBy)>,
    mut path: Local<(Option<u32>, Vec<Vec3>)>,
    mut gizmos: Gizmos,
) {
    if !show.0 {
        return;
    }
    for e in &graph.edges {
        let color = if e.oneway { ONEWAY_COLOR } else { EDGE_COLOR };
        gizmos.linestrip(e.points.iter().map(|&p| v3(p, GRAPH_Y)), color);
    }
    for &n in &graph.nodes {
        gizmos.sphere(v3(n, GRAPH_Y), NODE_RADIUS, NODE_COLOR);
    }
    gizmos.sphere(
        v3(map.police_station, PATH_Y),
        STATION_RADIUS,
        STATION_COLOR,
    );

    // En voiture, le Transform du joueur (caché) ne bouge plus : on part de sa voiture.
    let (me, on_foot) = *player;
    let pos = driven
        .iter()
        .find(|(_, d)| d.0 == me)
        .map_or(on_foot.translation, |(t, _)| t.translation);
    let start = graph.nearest_node([pos.x, pos.z]);
    if start != path.0 {
        let goal = graph.nearest_node(map.police_station);
        let nodes = start.zip(goal).and_then(|(a, b)| graph.astar(a, b));
        path.1 = nodes.map_or_else(Vec::new, |n| {
            graph
                .path_polyline(&n)
                .into_iter()
                .map(|p| v3(p, PATH_Y))
                .collect()
        });
        path.0 = start;
    }
    gizmos.linestrip(path.1.iter().copied(), PATH_COLOR);
}
