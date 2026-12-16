//! Nom de la rue courante (segment de route OSM le plus proche, comme dans le SVG de P04 ; le
//! graphe routier n'a pas les impasses ni les rues hors zone jouable), en bas au centre, quand on
//! conduit. À chaque changement, l'ancien nom s'efface puis le nouveau apparaît.

use bevy::prelude::*;
use mapgen::types::Road;

use crate::core::{DrivenBy, MapData, Player, PlayerMode};

/// Durée de chaque moitié du fondu (s), taille du texte, marge au bas de l'écran.
const FADE_SECS: f32 = 0.3;
const STREET_PX: f32 = 26.0;
const BOTTOM_PX: f32 = 36.0;
/// On garde la rue affichée tant qu'elle est à moins de ce surplus (m) de la plus proche :
/// évite le clignotement aux carrefours.
const HYSTERESIS: f32 = 3.0;

#[derive(Component)]
pub(super) struct StreetText;

/// Nom affiché (brut, avant repli ASCII) et opacité courante.
#[derive(Default)]
pub(super) struct StreetState {
    name: Option<String>,
    alpha: f32,
}

pub(super) fn spawn_street(commands: &mut Commands) {
    commands.spawn((
        Name::new("Street name"),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            bottom: Val::Px(BOTTOM_PX),
            justify_content: JustifyContent::Center,
            ..default()
        },
        children![(
            StreetText,
            Text::new(""),
            TextFont {
                font_size: FontSize::Px(STREET_PX),
                ..default()
            },
            TextColor(Color::NONE),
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

fn road_dist(e: &Road, p: [f32; 2]) -> f32 {
    e.points
        .windows(2)
        .map(|w| segment_dist(w[0], w[1], p))
        .fold(f32::INFINITY, f32::min)
}

/// Nom de la route la plus proche de `p` (`None` si elle n'a pas de nom). Si `current` est à
/// moins de `HYSTERESIS` m de plus que la plus proche, on le garde.
pub fn street_name<'a>(roads: &'a [Road], p: [f32; 2], current: Option<&str>) -> Option<&'a str> {
    let dists = roads.iter().map(|e| (road_dist(e, p), e.name.as_deref()));
    let (best, name) = dists.clone().min_by(|a, b| a.0.total_cmp(&b.0))?;
    let kept = dists
        .filter(|(_, n)| n.is_some() && *n == current)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    match kept {
        Some((d, n)) if d <= best + HYSTERESIS => n,
        _ => name,
    }
}

/// Remplace les lettres accentuées par leur base : la police par défaut n'a que l'ASCII.
pub fn ascii_fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii() {
            out.push(c);
            continue;
        }
        out.push_str(match c {
            'à' | 'â' | 'ä' => "a",
            'é' | 'è' | 'ê' | 'ë' => "e",
            'î' | 'ï' => "i",
            'ô' | 'ö' => "o",
            'ù' | 'û' | 'ü' => "u",
            'ç' => "c",
            'œ' => "oe",
            'À' | 'Â' => "A",
            'É' | 'È' | 'Ê' => "E",
            'Î' => "I",
            'Ô' => "O",
            'Ç' => "C",
            '’' => "'",
            _ => "",
        });
    }
    out
}

/// Suit la voiture du joueur : nom de rue, fondu sortant puis entrant à chaque changement.
pub(super) fn update_street(
    time: Res<Time>,
    mode: Res<State<PlayerMode>>,
    map: Res<MapData>,
    player: Single<Entity, With<Player>>,
    cars: Query<(&DrivenBy, &Transform)>,
    mut state: Local<StreetState>,
    mut text: Single<(&mut Text, &mut TextColor), With<StreetText>>,
) {
    let car = cars.iter().find(|(d, _)| d.0 == *player);
    let want = match (mode.get(), car) {
        (PlayerMode::Driving, Some((_, t))) => {
            let p = [t.translation.x, t.translation.z];
            street_name(&map.roads, p, state.name.as_deref()).map(String::from)
        }
        _ => None,
    };
    let step = time.delta_secs() / FADE_SECS;
    if want != state.name {
        state.alpha = (state.alpha - step).max(0.0);
        if state.alpha == 0.0 {
            text.0.0 = want.as_deref().map(ascii_fold).unwrap_or_default();
            state.name = want;
        }
    } else if state.name.is_some() {
        state.alpha = (state.alpha + step).min(1.0);
    }
    text.1
        .set_if_neq(TextColor(Color::WHITE.with_alpha(state.alpha)));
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
    fn nearest_edge_with_hysteresis() {
        let edges = [
            edge(Some("Rue A"), vec![[0.0, 0.0], [100.0, 0.0]]),
            edge(Some("Rue B"), vec![[0.0, 10.0], [100.0, 10.0]]),
            edge(None, vec![[0.0, 30.0], [100.0, 30.0]]),
        ];
        assert_eq!(street_name(&edges, [50.0, 3.0], None), Some("Rue A"));
        assert_eq!(street_name(&edges, [50.0, 7.0], None), Some("Rue B"));
        // 7 m de A, 3 m de B : écart 4 m > 3 m, on passe à B.
        assert_eq!(
            street_name(&edges, [50.0, 7.0], Some("Rue A")),
            Some("Rue B")
        );
        // 6 m de A, 4 m de B : écart 2 m, A est gardée.
        assert_eq!(
            street_name(&edges, [50.0, 6.0], Some("Rue A")),
            Some("Rue A")
        );
        // Arête sans nom la plus proche : rien.
        assert_eq!(street_name(&edges, [50.0, 29.0], Some("Rue B")), None);
    }

    #[test]
    fn accents_are_folded_to_ascii() {
        assert_eq!(
            ascii_fold("Rue de l’Église Saint-Émilion à Côté, ça"),
            "Rue de l'Eglise Saint-Emilion a Cote, ca"
        );
    }

    /// Le milieu de chaque route nommée de la map (celles du SVG de P04) donne son propre nom.
    #[test]
    fn real_map_road_midpoints_name_their_street() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/map/libourne.json"
        );
        let text = std::fs::read_to_string(path).expect("map générée");
        let map: mapgen::types::MapFile = serde_json::from_str(&text).expect("map lisible");
        let (mut ok, mut total) = (0, 0);
        for r in map.roads.iter().filter(|r| r.name.is_some()) {
            let Some(w) = r.points.windows(2).max_by(|a, b| {
                let l = |w: &[[f32; 2]]| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                l(a).total_cmp(&l(b))
            }) else {
                continue;
            };
            let mid = [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0];
            total += 1;
            ok += usize::from(street_name(&map.roads, mid, None) == r.name.as_deref());
        }
        assert!(total > 300, "{total} routes nommées");
        // Aucune lettre perdue au repli ASCII (un caractère absent de la table disparaîtrait).
        for n in map.roads.iter().filter_map(|r| r.name.as_deref()) {
            let f = ascii_fold(n);
            assert!(f.is_ascii() && f.len() >= n.chars().count(), "{n} -> {f}");
        }
        assert!(ok * 100 >= total * 97, "{ok}/{total} noms retrouvés");
    }
}
