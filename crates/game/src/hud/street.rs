//! Rue et quartier près du bas à droite, visibles cinq secondes après un changement.

use bevy::prelude::*;
use mapgen::types::{Neighborhood, Road};

use crate::core::{DrivenBy, MapData, Player, PlayerMode};

const DISPLAY_SECS: f32 = 5.0;
const FADE_SECS: f32 = 0.4;
const HYSTERESIS: f32 = 3.0;
const NODE_RADIUS: f32 = 350.0;

#[derive(Component)]
pub(super) struct StreetText;

#[derive(Default)]
pub(super) struct StreetState {
    street: Option<String>,
    neighborhood: Option<String>,
    label: Option<String>,
    remaining: f32,
}

pub(super) fn spawn_street(commands: &mut Commands) {
    commands.spawn((
        Name::new("Rue et quartier"),
        super::HudRoot::Panel,
        Node {
            position_type: PositionType::Absolute,
            right: Val::Vh(1.8),
            bottom: Val::Vh(2.0),
            width: Val::Vh(38.0),
            justify_content: JustifyContent::FlexEnd,
            ..default()
        },
        children![(
            StreetText,
            Text::new(""),
            TextFont {
                font_size: FontSize::Vh(2.2),
                ..default()
            },
            TextColor(Color::NONE),
            TextLayout::justify(Justify::Right),
        )],
    ));
}

/// Distance de `p` au segment `[a, b]`.
fn segment_dist(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> f32 {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dz * dz;
    let s = if len2 < 1e-6 {
        0.0
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dz) / len2).clamp(0.0, 1.0)
    };
    (a[0] + s * dx - p[0]).hypot(a[1] + s * dz - p[1])
}

fn road_dist(road: &Road, p: [f32; 2]) -> f32 {
    road.points
        .windows(2)
        .map(|w| segment_dist(w[0], w[1], p))
        .fold(f32::INFINITY, f32::min)
}

/// Nom de la route la plus proche, avec hystérésis pour éviter de clignoter aux carrefours.
pub fn street_name<'a>(roads: &'a [Road], p: [f32; 2], current: Option<&str>) -> Option<&'a str> {
    // Une allée de service porte souvent un nom d'usage (« Accès parking… »), pas une rue.
    let dists = roads
        .iter()
        .filter(|road| road.class != "service")
        .map(|road| (road_dist(road, p), road.name.as_deref()));
    let (best, name) = dists.clone().min_by(|a, b| a.0.total_cmp(&b.0))?;
    let kept = dists
        .filter(|(_, n)| n.is_some() && *n == current)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    match kept {
        Some((d, n)) if d <= best + HYSTERESIS => n,
        _ => name,
    }
}

fn point_in_polygon(point: [f32; 2], ring: &[[f32; 2]]) -> bool {
    let mut inside = false;
    for (a, b) in ring
        .iter()
        .zip(ring.iter().cycle().skip(1))
        .take(ring.len())
    {
        if (a[1] > point[1]) != (b[1] > point[1])
            && point[0] < (b[0] - a[0]) * (point[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            inside = !inside;
        }
    }
    inside
}

fn polygon_area(ring: &[[f32; 2]]) -> f32 {
    ring.iter()
        .zip(ring.iter().cycle().skip(1))
        .take(ring.len())
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum::<f32>()
        .abs()
        * 0.5
}

/// Choisit le quartier contenant le joueur, puis le plus proche point OSM ; sinon le nom du profil.
pub fn neighborhood_name(
    neighborhoods: &[Neighborhood],
    point: [f32; 2],
    fallback: &str,
) -> String {
    let containing = neighborhoods
        .iter()
        .filter(|place| place.boundary.len() >= 3 && point_in_polygon(point, &place.boundary))
        .min_by(|a, b| polygon_area(&a.boundary).total_cmp(&polygon_area(&b.boundary)));
    if let Some(place) = containing {
        return place.name.clone();
    }
    neighborhoods
        .iter()
        .map(|place| {
            let distance = (place.pos[0] - point[0]).hypot(place.pos[1] - point[1]);
            (distance, place)
        })
        .filter(|(distance, _)| *distance <= NODE_RADIUS)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or_else(|| fallback.to_owned(), |(_, place)| place.name.clone())
}

/// Police du jeu : la fonte contient les accents, mais pas les ligatures « œ » et « Œ ».
pub fn fix_glyphs(s: &str) -> String {
    s.replace('œ', "oe").replace('Œ', "OE")
}

/// Rue, puis quartier. Un quartier ajouté porte parfois le nom de son avenue : dit une seule fois.
fn place_label(street: Option<&str>, neighborhood: &str) -> String {
    match street {
        Some(street) if street != neighborhood => {
            format!("{}\n{}", fix_glyphs(street), fix_glyphs(neighborhood))
        }
        _ => fix_glyphs(neighborhood),
    }
}

/// Suit le joueur à pied ou en voiture et relance l'affichage à chaque changement de lieu.
pub(super) fn update_street(
    time: Res<Time>,
    mode: Res<State<PlayerMode>>,
    map: Res<MapData>,
    inside: Res<crate::interior::Inside>,
    player: Single<(Entity, &Transform), With<Player>>,
    cars: Query<(&DrivenBy, &Transform)>,
    mut state: Local<StreetState>,
    mut text: Single<(&mut Text, &mut TextColor), With<StreetText>>,
) {
    let (player_entity, on_foot) = player.into_inner();
    let driven = cars.iter().find(|(driver, _)| driver.0 == player_entity);
    let transform = if *mode.get() == PlayerMode::Driving {
        driven.map_or(on_foot, |(_, transform)| transform)
    } else {
        on_foot
    };
    // Les pièces sont bâties hors de la carte : la rue est celle de la porte.
    let point = inside
        .0
        .map_or(transform.translation.xz(), |p| p.return_pos);
    let point = point.to_array();
    let street = street_name(&map.roads, point, state.street.as_deref()).map(str::to_owned);
    let neighborhood = neighborhood_name(&map.neighborhoods, point, &crate::city::profile().name);
    let neighborhood_changed = state.neighborhood.as_deref() != Some(neighborhood.as_str());
    if street != state.street || neighborhood_changed {
        state.street = street;
        let label = place_label(state.street.as_deref(), &neighborhood);
        state.neighborhood = Some(neighborhood);
        state.label = Some(label);
        state.remaining = DISPLAY_SECS;
    } else {
        state.remaining = (state.remaining - time.delta_secs()).max(0.0);
    }
    let alpha = if state.remaining >= FADE_SECS {
        1.0
    } else {
        state.remaining / FADE_SECS
    };
    text.0.0 = state.label.clone().unwrap_or_default();
    text.1.set_if_neq(TextColor(Color::WHITE.with_alpha(alpha)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edge(name: Option<&str>, points: Vec<[f32; 2]>) -> Road {
        Road {
            id: 0,
            nodes: vec![],
            points,
            class: String::new(),
            name: name.map(String::from),
            oneway: false,
            width: 6.0,
        }
    }

    #[test]
    fn a_place_is_named_once() {
        assert_eq!(place_label(Some("Rue A"), "Centre"), "Rue A\nCentre");
        assert_eq!(place_label(Some("Avenue B"), "Avenue B"), "Avenue B");
        assert_eq!(place_label(None, "Centre"), "Centre");
    }

    #[test]
    fn nearest_edge_with_hysteresis() {
        let roads = [
            edge(Some("Rue A"), vec![[0.0, 0.0], [100.0, 0.0]]),
            edge(Some("Rue B"), vec![[0.0, 10.0], [100.0, 10.0]]),
            edge(None, vec![[0.0, 30.0], [100.0, 30.0]]),
        ];
        assert_eq!(street_name(&roads, [50.0, 3.0], None), Some("Rue A"));
        assert_eq!(
            street_name(&roads, [50.0, 7.0], Some("Rue A")),
            Some("Rue B")
        );
        assert_eq!(
            street_name(&roads, [50.0, 6.0], Some("Rue A")),
            Some("Rue A")
        );
        assert_eq!(street_name(&roads, [50.0, 29.0], Some("Rue B")), None);
    }

    #[test]
    fn neighborhood_uses_boundaries_and_profile_fallback() {
        let places = [
            Neighborhood {
                name: "Centre".into(),
                pos: [0.0, 0.0],
                boundary: vec![[-10.0, -10.0], [10.0, -10.0], [10.0, 10.0], [-10.0, 10.0]],
            },
            Neighborhood {
                name: "Les Quais".into(),
                pos: [80.0, 0.0],
                boundary: vec![],
            },
        ];
        assert_eq!(neighborhood_name(&places, [5.0, 5.0], "Ville"), "Centre");
        assert_eq!(
            neighborhood_name(&places, [90.0, 0.0], "Ville"),
            "Les Quais"
        );
        assert_eq!(neighborhood_name(&[], [900.0, 0.0], "Ville"), "Ville");
    }

    #[test]
    fn missing_ligatures_are_spelled_out() {
        assert_eq!(
            fix_glyphs("Rue de l’Église, bœuf, Œuvre"),
            "Rue de l’Église, boeuf, OEuvre"
        );
    }
}
