//! Caméra scriptée et sous-titres (P48). `mission` demande une scène (`Cutscene::play`) : des
//! lignes de sous-titres qui défilent à leur rythme de lecture et, si besoin, un plan de caméra
//! qui tourne lentement autour d'un point. Pendant un plan, le joueur ne marche plus ; E ou
//! Espace passe la scène. Les maths du plan et du rythme sont pures et testées.

use bevy::prelude::*;

use crate::core::{AppState, GameSet};
use crate::input::Action;

/// Hauteur (m) du point regardé au-dessus du sol : le visage d'un personnage.
const LOOK_HEIGHT: f32 = 1.5;
/// Durée des sous-titres : base, supplément par mot et bornes (s).
const LINE_BASE_SECS: f32 = 1.2;
const SECS_PER_WORD: f32 = 0.34;
const LINE_MIN_SECS: f32 = 2.2;
const LINE_MAX_SECS: f32 = 8.0;
/// Le premier instant de la scène ne peut pas être passé (la touche E qui l'a lancée).
const SKIP_DELAY: f32 = 0.5;
/// Hauteur (part de l'écran) des bandes noires du plan cinéma.
const BAR_HEIGHT: f32 = 11.0;

/// Un plan : la caméra tourne de `sweep` radians autour de `target` en passant de `offset` à
/// `offset × push`, en regardant le point `target` (à hauteur de visage).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shot {
    pub target: Vec3,
    pub offset: Vec3,
    pub sweep: f32,
    pub push: f32,
}

impl Shot {
    /// Plan d'une rencontre : léger tour de caméra avec approche.
    pub fn around(target: Vec3, sweep: f32) -> Self {
        Self {
            target,
            offset: Vec3::new(3.4, 1.9, 4.8),
            sweep,
            push: 0.8,
        }
    }
}

/// Progression adoucie : lente au début et à la fin.
fn smooth(s: f32) -> f32 {
    let s = s.clamp(0.0, 1.0);
    s * s * (3.0 - 2.0 * s)
}

/// Position de la caméra et point regardé à l'instant `s` ∈ [0, 1] du plan.
pub fn shot_pose(shot: &Shot, s: f32) -> (Vec3, Vec3) {
    let e = smooth(s);
    let scale = 1.0 + (shot.push - 1.0) * e;
    let pos = shot.target + Quat::from_rotation_y(shot.sweep * e) * (shot.offset * scale);
    (pos, shot.target + Vec3::Y * LOOK_HEIGHT)
}

/// Temps de lecture (s) d'une ligne de sous-titre.
pub fn line_secs(line: &str) -> f32 {
    (LINE_BASE_SECS + line.split_whitespace().count() as f32 * SECS_PER_WORD)
        .clamp(LINE_MIN_SECS, LINE_MAX_SECS)
}

/// Indice de la ligne affichée à l'instant `t`, ou `None` après la dernière.
pub fn line_at(durations: &[f32], t: f32) -> Option<usize> {
    let mut end = 0.0;
    durations.iter().position(|d| {
        end += d;
        t < end
    })
}

/// La scène en cours (rien à l'écran quand `total` est nul ou dépassé).
#[derive(Resource, Default)]
pub struct Cutscene {
    lines: Vec<(String, f32)>,
    shot: Option<Shot>,
    t: f32,
    total: f32,
}

impl Cutscene {
    /// Lance une scène : une ligne de sous-titre par élément de `lines`.
    pub fn play(&mut self, lines: &[String], shot: Option<Shot>) {
        self.lines = lines
            .iter()
            .filter(|l| !l.trim().is_empty())
            .map(|l| (l.clone(), line_secs(l)))
            .collect();
        self.total = self.lines.iter().map(|(_, d)| d).sum();
        self.shot = shot;
        self.t = 0.0;
    }

    /// Fait avancer la scène de `dt` secondes.
    pub fn advance(&mut self, dt: f32) {
        self.t += dt;
    }

    pub fn playing(&self) -> bool {
        self.t < self.total
    }

    /// Le joueur est figé et la caméra est tenue par le plan.
    pub fn freezes(&self) -> bool {
        self.playing() && self.shot.is_some()
    }

    /// Nombre de lignes de sous-titres de la scène.
    #[cfg(test)]
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    fn line(&self) -> Option<&str> {
        let durations: Vec<f32> = self.lines.iter().map(|(_, d)| *d).collect();
        line_at(&durations, self.t).map(|i| self.lines[i].0.as_str())
    }
}

#[derive(Component)]
struct Subtitle;

#[derive(Component)]
struct Bar;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Cutscene>()
        .add_systems(OnEnter(AppState::Playing), setup)
        .add_systems(
            Update,
            update_ui
                .in_set(GameSet::Ui)
                .run_if(in_state(AppState::Playing)),
        );
}

fn setup(mut commands: Commands, mut scene: ResMut<Cutscene>) {
    *scene = Cutscene::default();
    for top in [true, false] {
        commands.spawn((
            Name::new("Bande de cinéma"),
            Bar,
            DespawnOnExit(AppState::Playing),
            GlobalZIndex(30),
            Node {
                position_type: PositionType::Absolute,
                top: if top { px(0) } else { auto() },
                bottom: if top { auto() } else { px(0) },
                width: percent(100),
                height: percent(BAR_HEIGHT),
                display: Display::None,
                ..default()
            },
            BackgroundColor(Color::BLACK),
        ));
    }
    commands.spawn((
        Name::new("Sous-titre"),
        Subtitle,
        DespawnOnExit(AppState::Playing),
        GlobalZIndex(31),
        Node {
            position_type: PositionType::Absolute,
            bottom: percent(BAR_HEIGHT + 2.0),
            // Au milieu, à droite de la minimap, qui occupe le coin bas gauche.
            left: percent(19),
            width: percent(62),
            justify_content: JustifyContent::Center,
            ..default()
        },
        Text::new(""),
        TextFont {
            font_size: FontSize::Vh(2.3),
            ..default()
        },
        TextColor(Color::WHITE),
        TextLayout::justify(Justify::Center),
    ));
}

/// Avance la scène, lit la touche « passer » et tient la caméra. Appelé dans la chaîne de la
/// caméra du joueur, après `orbit_camera` et `camera_feel`.
pub(super) fn drive(
    time: Res<Time>,
    mut keys: ResMut<ButtonInput<Action>>,
    mut scene: ResMut<Cutscene>,
    mut cam: Single<&mut Transform, crate::core::MainCamera>,
) {
    if !scene.playing() {
        return;
    }
    scene.advance(time.delta_secs());
    // Simples sous-titres, en jouant : E sert à descendre, Espace et A à sauter ou à freiner ; seule
    // Entrée, qui ne sert à rien d'autre, les passe.
    let held = scene.freezes();
    let playing_key = keys.any_just_pressed([Action::Handbrake, Action::Jump]);
    let skip = (held && keys.just_pressed(Action::Interact))
        || (keys.just_pressed(Action::Confirm) && (held || !playing_key));
    if skip && scene.t > SKIP_DELAY {
        scene.t = scene.total;
        // La même touche ne fait pas aussi sauter ou agir le personnage.
        keys.clear_just_pressed(Action::Jump);
        keys.clear_just_pressed(Action::Interact);
    }
    if !scene.freezes() {
        return;
    }
    if let Some(shot) = scene.shot {
        let (pos, look) = shot_pose(&shot, scene.t / scene.total);
        **cam = Transform::from_translation(pos).looking_at(look, Vec3::Y);
    }
}

fn update_ui(
    scene: Res<Cutscene>,
    mut text: Single<&mut Text, With<Subtitle>>,
    mut bars: Query<&mut Node, With<Bar>>,
) {
    let line = if scene.playing() {
        scene.line().unwrap_or_default()
    } else {
        ""
    };
    if text.0 != line {
        text.0 = line.to_owned();
    }
    let display = if scene.freezes() {
        Display::Flex
    } else {
        Display::None
    };
    for mut node in &mut bars {
        node.display = display;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shot_starts_at_the_offset_and_ends_turned_and_closer() {
        let shot = Shot {
            target: Vec3::new(10.0, 0.0, -5.0),
            offset: Vec3::new(4.0, 2.0, 0.0),
            sweep: std::f32::consts::FRAC_PI_2,
            push: 0.5,
        };
        let (start, look) = shot_pose(&shot, 0.0);
        assert!((start - Vec3::new(14.0, 2.0, -5.0)).length() < 1e-4);
        assert!((look - Vec3::new(10.0, LOOK_HEIGHT, -5.0)).length() < 1e-4);
        let (end, _) = shot_pose(&shot, 1.0);
        // Un quart de tour autour de Y, deux fois plus près : l'axe X passe sur l'axe -Z.
        assert!((end - Vec3::new(10.0, 1.0, -7.0)).length() < 1e-3, "{end}");
        // Hors de [0, 1] : même chose qu'aux bornes.
        assert_eq!(shot_pose(&shot, 7.0).0, end);
        assert_eq!(shot_pose(&shot, -1.0).0, start);
    }

    #[test]
    fn the_motion_is_eased_at_both_ends() {
        assert_eq!(smooth(0.0), 0.0);
        assert_eq!(smooth(1.0), 1.0);
        assert!(smooth(0.1) < 0.1);
        assert!(smooth(0.9) > 0.9);
        assert!((smooth(0.5) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn reading_time_scales_with_words_and_stays_bounded() {
        assert_eq!(line_secs("Oui."), LINE_MIN_SECS);
        assert!((line_secs("un deux trois") - 2.22).abs() < 1e-5);
        assert_eq!(line_secs(&"mot ".repeat(30)), LINE_MAX_SECS);
    }

    #[test]
    fn the_right_line_shows_at_the_right_time() {
        let d = [3.0, 2.0, 4.0];
        assert_eq!(line_at(&d, 0.0), Some(0));
        assert_eq!(line_at(&d, 2.99), Some(0));
        assert_eq!(line_at(&d, 3.0), Some(1));
        assert_eq!(line_at(&d, 8.99), Some(2));
        assert_eq!(line_at(&d, 9.0), None);
        assert_eq!(line_at(&[], 0.0), None);
    }

    #[test]
    fn a_scene_plays_then_stops_and_a_shot_freezes_the_player() {
        let mut scene = Cutscene::default();
        assert!(!scene.playing() && !scene.freezes());
        let lines = vec![
            "Bonjour.".to_owned(),
            "  ".to_owned(),
            "Au revoir.".to_owned(),
        ];
        scene.play(&lines, None);
        assert!(scene.playing(), "sous-titres seuls");
        assert!(!scene.freezes(), "sans plan, le joueur reste libre");
        assert_eq!(scene.lines.len(), 2, "les lignes vides sont retirées");
        scene.play(&lines, Some(Shot::around(Vec3::ZERO, 0.4)));
        assert!(scene.freezes());
        assert_eq!(scene.line(), Some("Bonjour."));
        scene.t = scene.total;
        assert!(!scene.playing() && !scene.freezes());
        assert_eq!(scene.line(), None);
    }
}
