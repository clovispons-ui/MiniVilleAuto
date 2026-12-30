//! Le fil (GTA VI) : la ville filme le joueur et en parle. Chaque scène vue par des passants
//! devient un message, avec un pseudo et des vues qui montent. Le dernier s'affiche quelques
//! secondes à droite ; le téléphone (P) montre les précédents et la notoriété du joueur.
//!
//! Qui a filmé quoi vient de `npc::film` (`Filmed`). Les textes, les vues et la notoriété sont des
//! fonctions pures, testées en bas.

use std::collections::VecDeque;

use bevy::prelude::*;

use super::phone::Phone;
use super::street::{fix_glyphs, street_name};
use crate::core::{
    AppState, CrimeKind, GameRng, GameSet, Health, MapData, Player, PlayerBusted, WantedLevel,
};
use crate::session::estate::Gear;

// --- Réglages -------------------------------------------------------------------------------

/// Messages gardés, et montrés dans le téléphone.
const KEPT: usize = 12;
pub(super) const SHOWN: usize = 3;
/// Affichage du dernier message (s), avec son fondu.
const TOAST_SECS: f32 = 6.5;
const TOAST_FADE: f32 = 0.6;
/// Jamais deux messages en moins de `GAP` s, ni deux fois le même sujet en `SAME_GAP` s.
const GAP: f32 = 4.0;
const SAME_GAP: f32 = 40.0;
/// Les vues atteignent 63 % de leur total après ce temps (s).
const SPREAD: f32 = 28.0;
/// Chaque personne qui a vu la scène ajoute cette part de vues, jusqu'à `CROWD` personnes.
const PER_WATCHER: f32 = 0.35;
const CROWD: usize = 10;
/// Poursuite qui mérite un message, à partir de tant d'étoiles.
const CHASE_STARS: u8 = 3;
/// Notoriété : vues cumulées à partir desquelles on change de rang.
const RANKS: [(u32, &str); 5] = [
    (0, "Inconnu"),
    (5_000, "Déjà vu quelque part"),
    (40_000, "Visage familier"),
    (200_000, "Vedette des réseaux"),
    (1_000_000, "Légende de la ville"),
];
/// Rang à partir duquel les passants le reconnaissent à visage découvert.
const KNOWN_RANK: usize = 2;

const PANEL_COLOR: Color = Color::srgba(0.05, 0.07, 0.12, 0.82);
const NAME_COLOR: Color = Color::srgb(0.55, 0.80, 1.0);
const TEXT_COLOR: Color = Color::srgb(0.94, 0.96, 1.0);

// --- Règles, sans ECS -----------------------------------------------------------------------

/// Ce que quelqu'un a filmé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Story {
    Crime(CrimeKind),
    /// Une poursuite à tant d'étoiles.
    Chase(u8),
    Escaped,
    Busted,
    /// Il a arrêté un voleur de sac.
    Hero,
    /// Un passant l'a reconnu.
    Spotted,
    /// Il est arrivé du ciel.
    Parachute,
    /// Deux passants se battent : le joueur n'y est pour rien.
    Scuffle,
    /// Il a réparé la voiture d'un inconnu.
    Repair,
}

/// Une scène vue par `watchers` passants, à cet endroit.
#[derive(Message, Debug, Clone, Copy)]
pub(crate) struct Filmed {
    pub story: Story,
    pub at: Vec2,
    pub watchers: usize,
}

const AUTHORS: [&str; 16] = [
    "lea_dlv",
    "momo.k",
    "tintin_b",
    "jade.roule",
    "karim_b",
    "le_vrai_hugo",
    "ines.ptt",
    "papy_michel",
    "sarah.w",
    "nono_photo",
    "clem_au_cafe",
    "yanis.mp4",
    "mme_lebrun",
    "rosa_la_brocante",
    "tom.trottoir",
    "elo_en_retard",
];

impl Story {
    /// Même sujet : on n'en parle pas deux fois de suite.
    fn topic(self) -> u8 {
        match self {
            Story::Crime(kind) => kind as u8,
            Story::Chase(_) => 100,
            Story::Escaped => 101,
            Story::Busted => 102,
            Story::Hero => 103,
            Story::Spotted => 104,
            Story::Parachute => 105,
            Story::Scuffle => 106,
            Story::Repair => 107,
        }
    }

    /// Vues d'une scène ordinaire, vue par une seule personne.
    fn appeal(self) -> f32 {
        match self {
            Story::Crime(kind) => match kind {
                CrimeKind::CarTheft => 420.0,
                CrimeKind::PoliceCollision => 900.0,
                CrimeKind::CarJack => 1_300.0,
                CrimeKind::RunOver => 1_600.0,
                CrimeKind::Assault => 800.0,
                CrimeKind::Shooting => 2_100.0,
                CrimeKind::Murder => 3_200.0,
                CrimeKind::OfficerHit => 3_000.0,
                CrimeKind::OfficerDown => 5_500.0,
            },
            Story::Chase(stars) => 2_500.0 * f32::from(stars),
            Story::Escaped => 4_200.0,
            Story::Busted => 6_000.0,
            Story::Hero => 5_200.0,
            Story::Spotted => 650.0,
            Story::Parachute => 7_500.0,
            Story::Scuffle => 900.0,
            Story::Repair => 1_400.0,
        }
    }

    fn lines(self) -> &'static [&'static str] {
        match self {
            Story::Crime(kind) => match kind {
                CrimeKind::CarTheft => &[
                    "il force la portière, il monte, il démarre. Normal.",
                    "la voiture de mon voisin vient de partir sans lui.",
                    "si c'est votre voiture, courez. En fait non, trop tard.",
                ],
                CrimeKind::PoliceCollision => &[
                    "il vient de rentrer dans une voiture de police. EXPRÈS.",
                    "constat à l'amiable avec la police, bon courage.",
                ],
                CrimeKind::CarJack => &[
                    "il a sorti le conducteur de sa voiture comme un sac de courses.",
                    "feu rouge, portière ouverte, plus de voiture. Voilà.",
                ],
                CrimeKind::RunOver => &[
                    "ne traversez pas ici. Sérieusement.",
                    "il ne s'est même pas arrêté !",
                ],
                CrimeKind::Assault => &[
                    "ça se bat devant moi, je filme de loin.",
                    "deux coups et l'autre était par terre.",
                    "quelqu'un peut appeler les secours ?",
                ],
                CrimeKind::Shooting => &[
                    "des coups de feu !! On est tous couchés dans le magasin.",
                    "ce n'était pas des pétards.",
                    "restez chez vous, ça tire.",
                ],
                CrimeKind::Murder => &[
                    "j'ai vu quelqu'un tomber. Je tremble encore.",
                    "il y a un corps sur le trottoir, évitez le coin.",
                ],
                CrimeKind::OfficerHit | CrimeKind::OfficerDown => &[
                    "il s'en est pris à la police. Ça va mal finir.",
                    "un policier à terre, je n'avais jamais vu ça.",
                ],
            },
            Story::Chase(_) => &[
                "toutes ces sirènes pour UN type ?",
                "on dirait un film, sauf que je dois aller travailler.",
                "poursuite sous mes fenêtres, je mets le son.",
            ],
            Story::Escaped => &[
                "la police tourne en rond, il est déjà loin.",
                "ils l'ont perdu. Incroyable.",
            ],
            Story::Busted => &[
                "ils l'ont eu ! Menottes et au revoir.",
                "fin de la cavale, j'ai tout filmé.",
            ],
            Story::Hero => &[
                "un inconnu vient de plaquer un voleur de sac. Respect.",
                "il a rattrapé le voleur à la course, la victime a récupéré son sac.",
            ],
            Story::Spotted => &[
                "je viens de croiser LE type des vidéos. Il fait ses courses.",
                "c'est lui, c'est vraiment lui, je ne bouge plus.",
            ],
            Story::Parachute => &[
                "un type vient d'atterrir en parachute au milieu de la rue. Tranquille.",
                "il pleut des gens maintenant ?",
                "je levais les yeux par hasard : un parachute, là, entre les immeubles !",
            ],
            Story::Repair => &[
                "un type sorti de nulle part a réparé ma voiture en cinq secondes.",
                "il ouvre le capot, il touche un truc, elle redémarre. Magie.",
            ],
            Story::Scuffle => &[
                "deux types se battent pour une place sur le trottoir. La ville, quoi.",
                "ça chauffe en bas de chez moi, et personne ne les sépare.",
            ],
        }
    }
}

/// Le texte d'un message : le lieu, puis une phrase tirée au sort.
fn compose(story: Story, street: Option<&str>, masked: bool, roll: f32) -> String {
    let lines = story.lines();
    let line = lines[((roll * lines.len() as f32) as usize).min(lines.len() - 1)];
    let place = fix_glyphs(street.unwrap_or("Dans le quartier"));
    let hood = if masked && matches!(story, Story::Crime(_)) {
        " Et avec une cagoule."
    } else {
        ""
    };
    format!("{place} : {line}{hood}")
}

/// Vues que ce message finira par faire.
fn reach(story: Story, watchers: usize, roll: f32) -> u32 {
    let crowd = 1.0 + PER_WATCHER * watchers.saturating_sub(1).min(CROWD) as f32;
    (story.appeal() * crowd * (0.6 + 0.8 * roll)) as u32
}

/// Vues `age` secondes après la mise en ligne.
fn views(total: u32, age: f32) -> u32 {
    (total as f32 * (1.0 - (-age.max(0.0) / SPREAD).exp())) as u32
}

/// 950, 12,4 k, 1,2 M.
fn short(n: u32) -> String {
    let tenths = |unit: u32| {
        let t = n / (unit / 10);
        format!("{},{}", t / 10, t % 10)
    };
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{} k", tenths(1_000)),
        _ => format!("{} M", tenths(1_000_000)),
    }
}

/// Rang de notoriété pour ce total de vues.
fn rank(total: u32) -> usize {
    RANKS.iter().rposition(|(n, _)| total >= *n).unwrap_or(0)
}

/// Les passants reconnaissent-ils un joueur qui a fait tant de vues ?
pub(crate) fn famous(total: u32) -> bool {
    rank(total) >= KNOWN_RANK
}

#[derive(Debug, Clone, PartialEq)]
struct Post {
    author: &'static str,
    text: String,
    total: u32,
    topic: u8,
    age: f32,
}

/// Les messages, le plus récent en premier.
#[derive(Resource, Default)]
pub(crate) struct Feed {
    posts: VecDeque<Post>,
    /// Étoiles à l'image d'avant, et maximum de cette poursuite.
    chase: (u8, u8),
}

impl Feed {
    /// Trop tôt pour reparler de ce sujet ?
    fn repeats(&self, topic: u8) -> bool {
        self.posts
            .iter()
            .any(|p| p.age < GAP || p.topic == topic && p.age < SAME_GAP)
    }

    fn add(&mut self, post: Post) {
        self.posts.push_front(post);
        self.posts.truncate(KEPT);
    }

    /// Les derniers messages, pour le téléphone.
    pub(super) fn lines(&self, total: u32) -> Vec<String> {
        let mut out = vec![
            String::new(),
            format!("LE FIL   {} · {} vues", RANKS[rank(total)].1, short(total)),
        ];
        if self.posts.is_empty() {
            out.push("Personne ne parle de toi.".into());
        }
        for p in self.posts.iter().take(SHOWN) {
            out.push(format!(
                "@{}  {} vues",
                p.author,
                short(views(p.total, p.age))
            ));
            out.push(p.text.clone());
        }
        out
    }

    /// Le dernier message, pour le journal des scénarios.
    pub(super) fn latest(&self) -> Option<&str> {
        self.posts.front().map(|p| p.text.as_str())
    }
}

// --- Systèmes -------------------------------------------------------------------------------

#[derive(Component)]
struct Toast;
#[derive(Component)]
struct ToastName;
#[derive(Component)]
struct ToastText;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Feed>()
        .add_message::<Filmed>()
        .add_systems(OnEnter(AppState::Playing), setup)
        .add_systems(OnEnter(AppState::MainMenu), |mut feed: ResMut<Feed>| {
            *feed = Feed::default();
        })
        .add_systems(
            Update,
            (post, show_toast)
                .chain()
                .in_set(GameSet::Ui)
                .run_if(in_state(AppState::Playing)),
        );
}

fn setup(mut commands: Commands) {
    let line = |vh: f32| TextFont {
        font_size: FontSize::Vh(vh),
        ..default()
    };
    commands.spawn((
        Name::new("Message du fil"),
        Toast,
        DespawnOnExit(AppState::Playing),
        Node {
            position_type: PositionType::Absolute,
            right: percent(1.5),
            top: percent(24),
            width: Val::Vw(27.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Vh(0.4),
            padding: UiRect::all(Val::Vh(1.0)),
            border: UiRect::left(Val::Vh(0.4)),
            display: Display::None,
            ..default()
        },
        BackgroundColor(PANEL_COLOR),
        BorderColor::all(NAME_COLOR),
        children![
            (ToastName, Text::new(""), line(1.5), TextColor(NAME_COLOR)),
            (ToastText, Text::new(""), line(1.7), TextColor(TEXT_COLOR)),
        ],
    ));
}

/// Une scène filmée devient un message, et les vues s'ajoutent à la notoriété.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn post(
    time: Res<Time>,
    mut filmed: MessageReader<Filmed>,
    mut busted: MessageReader<PlayerBusted>,
    wanted: Res<WantedLevel>,
    town: crate::interior::InTown,
    map: Res<MapData>,
    mut gear: ResMut<Gear>,
    mut feed: ResMut<Feed>,
    mut rng: ResMut<GameRng>,
    player: Query<&Health, With<Player>>,
) {
    let dt = time.delta_secs();
    let mut gained = 0;
    for p in &mut feed.posts {
        let before = views(p.total, p.age);
        p.age += dt;
        if p.topic != Story::Scuffle.topic() {
            gained += views(p.total, p.age) - before; // celle-là ne parle pas de lui
        }
    }
    if gained > 0 {
        gear.views = gear.views.saturating_add(gained);
    }
    // (étoiles à l'image d'avant, maximum de cette poursuite).
    let (last, top) = feed.chase;
    let dead = player.iter().any(|h| h.hp <= 0.0);
    let caught = busted.read().count() > 0;
    let me = town.pos().unwrap_or_default();
    let mut news: Vec<Filmed> = Vec::new();
    let mut tell = |story, watchers| {
        news.push(Filmed {
            story,
            at: me,
            watchers,
        });
    };
    if dead {
        // L'hôpital efface les étoiles : il n'a semé personne.
    } else if caught {
        tell(Story::Busted, 4);
    } else if wanted.stars == 0 && last > 0 && top >= CHASE_STARS {
        tell(Story::Escaped, 3);
    } else if wanted.stars > last && wanted.stars >= CHASE_STARS {
        tell(Story::Chase(wanted.stars), 3);
    }
    feed.chase = match wanted.stars {
        _ if dead => (0, 0),
        0 => (0, 0),
        n => (n, top.max(n)),
    };
    news.extend(filmed.read().copied());
    for scene in news {
        let topic = scene.story.topic();
        if feed.repeats(topic) {
            continue;
        }
        let street = street_name(&map.roads, scene.at.into(), None);
        let text = compose(scene.story, street, gear.masked, rng.0.next_f32());
        let total = reach(scene.story, scene.watchers, rng.0.next_f32());
        info!("FIL : {text} ({total} vues)");
        feed.add(Post {
            author: AUTHORS[rng.0.below(AUTHORS.len())],
            text,
            total,
            topic,
            age: 0.0,
        });
    }
}

#[allow(clippy::type_complexity)] // système Bevy
fn show_toast(
    feed: Res<Feed>,
    phone: Res<Phone>,
    mut toast: Single<(&mut Node, &mut BackgroundColor, &mut BorderColor), With<Toast>>,
    mut name: Single<(&mut Text, &mut TextColor), (With<ToastName>, Without<ToastText>)>,
    mut text: Single<(&mut Text, &mut TextColor), (With<ToastText>, Without<ToastName>)>,
) {
    let latest = feed.posts.front().filter(|p| p.age < TOAST_SECS);
    super::set_shown(&mut toast.0.reborrow(), latest.is_some() && !phone.open);
    let Some(p) = latest else { return };
    let alpha = (p.age / 0.25)
        .min((TOAST_SECS - p.age) / TOAST_FADE)
        .clamp(0.0, 1.0);
    let title = format!("@{}  ·  {} vues", p.author, short(views(p.total, p.age)));
    if name.0.0 != title {
        name.0.0 = title;
    }
    if text.0.0 != p.text {
        text.0.0.clone_from(&p.text);
    }
    toast.1.0 = PANEL_COLOR.with_alpha(PANEL_COLOR.alpha() * alpha);
    *toast.2 = BorderColor::all(NAME_COLOR.with_alpha(alpha));
    name.1.0 = NAME_COLOR.with_alpha(alpha);
    text.1.0 = TEXT_COLOR.with_alpha(alpha);
}

#[cfg(test)]
mod tests {
    use super::*;

    const STORIES: [Story; 14] = [
        Story::Crime(CrimeKind::CarTheft),
        Story::Crime(CrimeKind::PoliceCollision),
        Story::Crime(CrimeKind::CarJack),
        Story::Crime(CrimeKind::RunOver),
        Story::Crime(CrimeKind::Assault),
        Story::Crime(CrimeKind::Shooting),
        Story::Crime(CrimeKind::Murder),
        Story::Crime(CrimeKind::OfficerHit),
        Story::Crime(CrimeKind::OfficerDown),
        Story::Chase(3),
        Story::Escaped,
        Story::Busted,
        Story::Hero,
        Story::Spotted,
    ];

    #[test]
    fn every_story_is_told_and_fits_on_three_lines() {
        for story in STORIES {
            for i in 0..=10 {
                let text = compose(story, Some("Rue A"), true, i as f32 / 10.0);
                assert!(text.starts_with("Rue A : "), "{text}");
                assert!(text.chars().count() < 110, "trop long : {text}");
            }
        }
        assert!(compose(Story::Hero, None, true, 0.0).starts_with("Dans le quartier"));
        assert!(!compose(Story::Hero, None, true, 0.0).contains("cagoule"));
    }

    #[test]
    fn views_climb_to_their_total_and_a_crowd_brings_more() {
        assert_eq!(views(1000, 0.0), 0);
        assert!(views(1000, 10.0) < views(1000, 60.0));
        assert!(views(1000, 600.0) >= 999);
        let shot = Story::Crime(CrimeKind::Shooting);
        assert!(reach(shot, 6, 0.5) > 2 * reach(shot, 1, 0.5));
        assert_eq!(reach(shot, 40, 0.5), reach(shot, CROWD + 1, 0.5));
    }

    #[test]
    fn counts_are_written_short() {
        assert_eq!(short(950), "950");
        assert_eq!(short(12_449), "12,4 k");
        assert_eq!(short(1_230_000), "1,2 M");
        assert_eq!(short(u32::MAX), "4294,9 M");
    }

    #[test]
    fn fame_only_grows_with_views() {
        assert_eq!(rank(0), 0);
        assert_eq!(rank(u32::MAX), RANKS.len() - 1);
        assert!(!famous(39_999) && famous(40_000));
        assert!(RANKS.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn the_same_topic_is_not_posted_twice_in_a_row() {
        let mut feed = Feed::default();
        let post = |topic, age| Post {
            author: AUTHORS[0],
            text: "x".into(),
            total: 10,
            topic,
            age,
        };
        feed.add(post(1, 1.0));
        assert!(feed.repeats(2), "trop rapproché");
        feed.posts[0].age = 10.0;
        assert!(!feed.repeats(2) && feed.repeats(1));
        for i in 0..40 {
            feed.add(post(i, 100.0));
        }
        assert_eq!(feed.posts.len(), KEPT);
        assert_eq!(feed.lines(0).len(), 2 + 2 * SHOWN);
    }
}
