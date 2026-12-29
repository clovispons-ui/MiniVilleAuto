//! Radio de voiture (P36) : trois stations de musique CC0. La touche Q change de station en
//! voiture (station 1, 2, 3, puis radio coupée). Quand un morceau finit, le suivant de la même
//! station démarre. La radio se tait quand on descend de voiture.

use bevy::audio::Volume;
use bevy::prelude::*;

use super::AudioSettings;
use crate::combat::LifeCinematic;
use crate::core::{AppState, GameRng, GameSet, Pause, PlayerMode, WantedLevel};
use crate::input::Action;

const RADIO_VOLUME: f32 = 0.4;
/// Durée d'affichage du nom de la station (s).
const BANNER_SECONDS: f32 = 4.0;
const TUNE_KEY: Action = Action::Radio;

pub struct Track {
    pub title: &'static str,
    pub file: &'static str,
    /// Gain d'égalisation : les morceaux n'ont pas le même niveau d'origine (mesuré : de -25 à -10 dB).
    pub gain: f32,
}

pub struct Station {
    pub name: &'static str,
    pub tracks: &'static [Track],
}

/// Musiques CC0 d'OpenGameArt, converties en OGG (voir `assets/CREDITS.md`).
pub const STATIONS: [Station; 3] = [
    Station {
        name: "Radio Bossa",
        tracks: &[
            Track {
                title: "8bit Bossa",
                file: "music/bossa.ogg",
                gain: 1.0,
            },
            Track {
                title: "Next to You",
                file: "music/nexttoyou.ogg",
                gain: 2.5,
            },
            Track {
                title: "Jazzy Blues",
                file: "music/blues.ogg",
                gain: 1.0,
            },
        ],
    },
    Station {
        name: "Radio Funk",
        tracks: &[
            Track {
                title: "Wednesday Night",
                file: "music/wednesday.ogg",
                gain: 1.0,
            },
            Track {
                title: "Midnight Cruiser",
                file: "music/cruiser.ogg",
                gain: 1.0,
            },
            Track {
                title: "Funked Up",
                file: "music/funkedup.ogg",
                gain: 0.9,
            },
        ],
    },
    Station {
        name: "Radio Néon",
        tracks: &[
            Track {
                title: "Cyberpunk Moonlight Sonata",
                file: "music/moonlight.ogg",
                gain: 1.0,
            },
            Track {
                title: "Drive",
                file: "music/drive.ogg",
                gain: 1.0,
            },
            Track {
                title: "Signal Pursuit",
                file: "music/signal.ogg",
                gain: 1.0,
            },
            Track {
                title: "Night Prowler",
                file: "music/prowler.ogg",
                gain: 0.6,
            },
        ],
    },
];

/// Station suivante : 1, 2, 3, puis coupée (`None`), puis de nouveau la 1.
pub fn next_station(current: Option<usize>, count: usize) -> Option<usize> {
    match current {
        None => Some(0),
        Some(i) if i + 1 < count => Some(i + 1),
        Some(_) => None,
    }
}

/// Morceau qui suit `track` dans une station de `count` morceaux (boucle).
pub fn next_track(track: usize, count: usize) -> usize {
    (track + 1) % count
}

#[derive(Resource, Default)]
struct Radio {
    station: Option<usize>,
    /// Prochain morceau à jouer, par station (`None` : pas encore tiré au sort).
    cursor: [Option<usize>; STATIONS.len()],
}

/// Le morceau en cours : disparaît seul à la fin (`PlaybackSettings::DESPAWN`).
#[derive(Component)]
struct RadioPlayer {
    gain: f32,
}

/// Texte affiché quelques secondes après un changement de station.
#[derive(Component)]
struct Banner(Timer);

pub struct RadioPlugin;

impl Plugin for RadioPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Radio>()
            .add_systems(OnEnter(AppState::Playing), switch_off)
            .add_systems(
                Update,
                (tune.run_if(in_state(Pause::Running)), play, banner_fade)
                    .chain()
                    .in_set(GameSet::Ui),
            );
    }
}

/// Nouvelle partie : radio coupée, comme dans une voiture qu'on vient d'ouvrir.
fn switch_off(mut radio: ResMut<Radio>) {
    *radio = Radio::default();
}

fn show_banner(commands: &mut Commands, banners: &Query<Entity, With<Banner>>, text: String) {
    for old in banners {
        commands.entity(old).despawn();
    }
    commands
        .spawn((
            Name::new("Bandeau radio"),
            DespawnOnExit(AppState::Playing),
            Banner(Timer::from_seconds(BANNER_SECONDS, TimerMode::Once)),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                bottom: px(64),
                justify_content: JustifyContent::Center,
                ..default()
            },
            GlobalZIndex(20),
        ))
        .with_child((
            Text::new(text),
            TextFont {
                font_size: FontSize::Px(22.0),
                ..default()
            },
            TextColor(Color::WHITE),
        ));
}

/// Q en voiture : change de station et l'affiche.
fn tune(
    mut commands: Commands,
    keys: Res<ButtonInput<Action>>,
    mode: Res<State<PlayerMode>>,
    state: Res<State<AppState>>,
    mut radio: ResMut<Radio>,
    players: Query<Entity, With<RadioPlayer>>,
    banners: Query<Entity, With<Banner>>,
) {
    if *state.get() != AppState::Playing
        || *mode.get() != PlayerMode::Driving
        || !keys.just_pressed(TUNE_KEY)
    {
        return;
    }
    radio.station = next_station(radio.station, STATIONS.len());
    for p in &players {
        commands.entity(p).despawn();
    }
    let text = match radio.station {
        Some(i) => STATIONS[i].name.to_uppercase(),
        None => "RADIO COUPÉE".to_string(),
    };
    show_banner(&mut commands, &banners, text);
}

/// Lance le morceau suivant de la station choisie ; règle le volume ; coupe hors voiture.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn play(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mode: Res<State<PlayerMode>>,
    state: Res<State<AppState>>,
    settings: Res<AudioSettings>,
    cinematic: Res<LifeCinematic>,
    wanted: Res<WantedLevel>,
    mut rng: ResMut<GameRng>,
    mut radio: ResMut<Radio>,
    mut players: Query<(Entity, &RadioPlayer, Option<&mut AudioSink>)>,
    banners: Query<Entity, With<Banner>>,
) {
    let on = *mode.get() == PlayerMode::Driving && *state.get() == AppState::Playing;
    let Some(station) = radio.station.filter(|_| on) else {
        for (e, ..) in &players {
            commands.entity(e).despawn();
        }
        return;
    };
    let duck = if wanted.stars > 0 { 0.32 } else { 1.0 };
    let level = RADIO_VOLUME * settings.master.clamp(0.0, 1.0) * cinematic.0.audio_gain() * duck;
    if let Ok((_, player, sink)) = players.single_mut() {
        if let Some(mut sink) = sink {
            sink.set_volume(Volume::Linear(level * player.gain));
        }
        return;
    }
    let tracks = STATIONS[station].tracks;
    let i = radio.cursor[station]
        .unwrap_or((rng.next_f32() * tracks.len() as f32) as usize % tracks.len());
    radio.cursor[station] = Some(next_track(i, tracks.len()));
    commands.spawn((
        Name::new("Radio"),
        RadioPlayer {
            gain: tracks[i].gain,
        },
        AudioPlayer::new(assets.load(tracks[i].file)),
        PlaybackSettings::DESPAWN.with_volume(Volume::Linear(level * tracks[i].gain)),
    ));
    show_banner(
        &mut commands,
        &banners,
        format!(
            "{} · {}",
            STATIONS[station].name.to_uppercase(),
            tracks[i].title
        ),
    );
}

fn banner_fade(mut commands: Commands, time: Res<Time>, mut banners: Query<(Entity, &mut Banner)>) {
    for (e, mut b) in &mut banners {
        if b.0.tick(time.delta()).is_finished() {
            commands.entity(e).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stations_cycle_through_every_one_then_off() {
        let n = STATIONS.len();
        let mut s = None;
        let mut seen = Vec::new();
        for _ in 0..n {
            s = next_station(s, n);
            seen.push(s);
        }
        assert_eq!(seen, vec![Some(0), Some(1), Some(2)]);
        assert_eq!(next_station(s, n), None, "après la dernière : coupée");
        assert_eq!(next_station(None, n), Some(0));
    }

    #[test]
    fn tracks_loop_within_a_station() {
        assert_eq!(next_track(0, 3), 1);
        assert_eq!(next_track(2, 3), 0);
    }

    #[test]
    fn every_station_has_tracks_and_every_file_exists() {
        for s in &STATIONS {
            assert!(s.tracks.len() >= 2, "{}", s.name);
            for t in s.tracks {
                let path = format!("{}/../../assets/{}", env!("CARGO_MANIFEST_DIR"), t.file);
                let len = std::fs::metadata(&path)
                    .unwrap_or_else(|_| panic!("manque {path}"))
                    .len();
                assert!(len > 100_000, "{path} trop petit");
                // Le début se décode (Bevy fait `unwrap()` au `play` : un fichier illisible planterait).
                use bevy::audio::Decodable;
                let source = AudioSource {
                    bytes: std::fs::read(&path).expect("lisible").into(),
                };
                let (n, peak) = source
                    .decoder()
                    .take(200_000)
                    .fold((0usize, 0f32), |(n, p), x| (n + 1, p.max(x.abs())));
                assert!(
                    n == 200_000 && peak > 0.05,
                    "{path} : {n} échantillons, pic {peak}"
                );
            }
        }
        let total: usize = STATIONS.iter().map(|s| s.tracks.len()).sum();
        assert!((6..=12).contains(&total));
    }

    /// En voiture, Q allume la radio (un morceau + un bandeau), puis les stations défilent jusqu'à
    /// la coupure ; à pied, la radio se tait.
    #[test]
    fn q_tunes_the_radio_and_getting_out_silences_it() {
        use bevy::asset::AssetPlugin;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<AudioSource>()
            .insert_resource(State::new(AppState::Playing))
            .insert_resource(State::new(PlayerMode::Driving))
            .insert_resource(GameRng(mapgen::rng::XorShift64::new(7)))
            .init_resource::<ButtonInput<Action>>()
            .init_resource::<AudioSettings>()
            .init_resource::<Radio>()
            .init_resource::<WantedLevel>()
            .init_resource::<crate::combat::LifeCinematic>()
            .add_systems(Update, (tune, play, banner_fade).chain());
        let count = |app: &mut App| {
            let w = app.world_mut();
            (
                w.query::<&RadioPlayer>().iter(w).count(),
                w.query::<&Banner>().iter(w).count(),
            )
        };
        let press = |app: &mut App| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<Action>>();
            keys.release(TUNE_KEY);
            keys.clear();
            keys.press(TUNE_KEY);
            app.update();
        };
        app.update();
        assert_eq!(count(&mut app), (0, 0), "éteinte au départ");
        press(&mut app);
        assert_eq!(count(&mut app), (1, 1));
        assert_eq!(app.world().resource::<Radio>().station, Some(0));
        press(&mut app);
        assert_eq!(app.world().resource::<Radio>().station, Some(1));
        assert_eq!(count(&mut app).0, 1, "un seul morceau à la fois");
        press(&mut app);
        press(&mut app);
        assert_eq!(app.world().resource::<Radio>().station, None);
        assert_eq!(count(&mut app).0, 0, "coupée");
        press(&mut app);
        *app.world_mut().resource_mut::<State<PlayerMode>>() = State::new(PlayerMode::OnFoot);
        app.update();
        assert_eq!(count(&mut app).0, 0, "descendu de voiture : silence");
    }
}
