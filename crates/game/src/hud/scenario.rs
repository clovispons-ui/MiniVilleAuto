//! Scénarios de mise au point (`--scenario=<nom>[:<nombre>]`) : la partie démarre seule, une
//! situation se met en place, et chaque seconde une ligne `SCENARIO` décrit ce qui se passe. Une
//! capture est prise toutes les `SHOT_EVERY` s dans `target/scenario/`. Non utilisé en jeu normal,
//! et rien n'est sauvegardé.
//!
//! | Nom | Situation |
//! |---|---|
//! | `arrest:N` | N étoiles, le joueur reste immobile à pied |
//! | `run:N` | N étoiles, le joueur court droit devant lui |
//! | `drive:N` | N étoiles, le joueur roule dans une voiture volée |
//! | `sit:N` | N étoiles, le joueur reste au volant, à l'arrêt |
//! | `street` | rien : on regarde passer les gens |
//! | `scare` | un coup de feu au bout de 6 s |
//! | `shop`, `bank`, `house`, `garage`, `dealer`, `bodyshop`, `armory` | entre dans ce lieu |
//! | `tour:N` | visite tous les intérieurs à partir du N-ième, quatre par lancement |
//! | `fronts:N` | pareil, vus de la rue |

use avian3d::prelude::{LinearVelocity, Position};
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

use crate::combat::GunShot;
use crate::core::{
    AppState, DrivenBy, EnterVehicleRequest, Health, Parked, Player, PlayerAction, Police,
    WantedLevel,
};
use crate::input::Axes;
use crate::player::OrbitCamera;

/// Durée d'un scénario, temps entre deux captures, mise en place (s de jeu).
const LENGTH: f32 = 26.0;
const SHOT_EVERY: f32 = 2.0;
const SETUP: f32 = 1.5;
/// Les lieux de `tour`, le temps passé dans chacun, et leur nombre par lancement.
const TOUR: [&str; 25] = [
    "BOULANGERIE",
    "CAFE",
    "BAR",
    "RESTAURANT",
    "BOUCHERIE",
    "PHARMACIE",
    "COIFFURE",
    "BEAUTE",
    "BOUTIQUE",
    "CHAUSSURES",
    "EPICERIE",
    "OPTICIEN",
    "BIJOUTERIE",
    "FLEURISTE",
    "PRESSE",
    "ELECTRONIQUE",
    "LIBRAIRIE",
    "CINEMA",
    "COMMERCE",
    "dealer",
    "bodyshop",
    "armory",
    "bank",
    "house",
    "garage",
];
const TOUR_STAY: f32 = 4.4;
const TOUR_STOPS: usize = 4;
const SHOTS_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/scenario");

/// La partie est mise en scène (banc de mesure ou scénario) : ni sauvegarde ni télémétrie.
pub(crate) fn staged() -> bool {
    std::env::args().any(|a| a == "--bench" || a.starts_with("--scenario="))
}

/// Le scénario demandé et son nombre.
pub(crate) fn requested(args: &[String]) -> Option<(String, u8)> {
    let text = args.iter().find_map(|a| a.strip_prefix("--scenario="))?;
    let (name, n) = text.split_once(':').unwrap_or((text, "0"));
    Some((name.to_owned(), n.parse().unwrap_or(0)))
}

#[derive(Resource)]
struct Script {
    name: String,
    stars: u8,
    t: f32,
    second: u32,
    shots: u32,
    ready: bool,
}

pub struct ScenarioPlugin(pub String, pub u8);

impl Plugin for ScenarioPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Script {
            name: self.0.clone(),
            stars: self.1,
            t: 0.0,
            second: 0,
            shots: 0,
            ready: false,
        })
        .add_systems(
            OnEnter(AppState::MainMenu),
            |mut next: ResMut<NextState<AppState>>| next.set(AppState::Playing),
        )
        // Entre la lecture des vraies touches (`PreUpdate`) et la marche (`FixedUpdate`).
        .add_systems(
            RunFixedMainLoop,
            (play, tour, report)
                .chain()
                .in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop)
                .run_if(in_state(AppState::Playing)),
        );
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn play(
    time: Res<Time>,
    mut script: ResMut<Script>,
    mut axes: ResMut<Axes>,
    mut cam: ResMut<OrbitCamera>,
    mut wanted: ResMut<WantedLevel>,
    mut enter: MessageWriter<EnterVehicleRequest>,
    mut shots: MessageWriter<GunShot>,
    mut visit: MessageWriter<crate::interior::VisitRequest>,
    player: Single<(&Transform, &mut Position), With<Player>>,
    driven: Query<(), With<DrivenBy>>,
    cars: Query<(Entity, &Transform), (With<Parked>, Without<Player>)>,
) {
    let dt = time.delta_secs();
    script.t += dt;
    let driving = matches!(script.name.as_str(), "drive" | "sit");
    if !script.ready && script.t > SETUP {
        script.ready = true;
        if !matches!(script.name.as_str(), "tour" | "fronts") {
            wanted.stars = script.stars;
        }
        if driving {
            let me = player.0.translation;
            let near = cars.iter().min_by(|a, b| {
                a.1.translation
                    .distance(me)
                    .total_cmp(&b.1.translation.distance(me))
            });
            if let Some((car, _)) = near {
                enter.write(EnterVehicleRequest { vehicle: car });
            }
        }
        if !matches!(
            script.name.as_str(),
            "arrest" | "run" | "drive" | "sit" | "street" | "scare" | "tour" | "fronts"
        ) {
            visit.write(crate::interior::VisitRequest {
                place: script.name.clone(),
                outside: false,
            });
        }
    }
    if script.name == "scare" && script.t > 6.0 && script.t - dt <= 6.0 {
        shots.write(GunShot {
            pos: player.0.translation,
        });
    }
    if script.t > SETUP + 1.0 {
        match script.name.as_str() {
            "run" => axes.movement = Vec2::Y,
            "drive" if !driven.is_empty() => {
                axes.throttle = 0.7;
                axes.steer = (script.t * 0.7).sin() * 0.25;
            }
            _ => {}
        }
    }
    // La caméra tourne doucement autour du joueur, pour voir la scène de partout.
    if !matches!(script.name.as_str(), "run" | "drive" | "tour" | "fronts") {
        if script.name == "sit" {
            // au volant, la caméra se recentre toute seule : on lui impose un tour, au ras du toit
            cam.yaw = script.t * 0.5;
            cam.pitch = -0.05;
        } else {
            cam.yaw += dt * 0.25;
        }
    }
}

/// Visite guidée : une vue depuis l'entrée, puis une vue de l'entrée depuis le comptoir.
fn tour(
    mut commands: Commands,
    script: Res<Script>,
    time: Res<Time>,
    mut cam: ResMut<OrbitCamera>,
    mut visit: MessageWriter<crate::interior::VisitRequest>,
    mut player: Single<&mut Position, With<Player>>,
    mut exit: MessageWriter<AppExit>,
) {
    let t = script.t - SETUP;
    let outside = script.name == "fronts";
    if !(outside || script.name == "tour") || t < 0.0 {
        return;
    }
    let before = t - time.delta_secs();
    let stop = (t / TOUR_STAY) as usize;
    let Some(name) = TOUR
        .get(script.stars as usize + stop)
        .filter(|_| stop < TOUR_STOPS)
    else {
        exit.write(AppExit::Success);
        return;
    };
    let now = |at: f32| {
        let at = stop as f32 * TOUR_STAY + at;
        before < at && t >= at
    };
    if now(0.0) || stop == 0 && before < 0.0 {
        visit.write(crate::interior::VisitRequest {
            place: (*name).to_owned(),
            outside,
        });
    }
    if now(2.4) && outside {
        cam.yaw -= 0.9;
    } else if now(2.4) {
        let at = crate::interior::counter_world();
        player.0.x = at.x + 1.2;
        player.0.z = at.y + 0.3;
        cam.yaw = std::f32::consts::PI + 0.5;
    }
    let mut shoot = |k: u32| {
        if std::fs::create_dir_all(SHOTS_DIR).is_ok() {
            let file = format!("{SHOTS_DIR}/{}_{name}_{k}.png", script.name);
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(file));
        }
    };
    if now(1.4) {
        shoot(1);
    }
    if now(3.6) {
        shoot(2);
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn report(
    mut commands: Commands,
    mut script: ResMut<Script>,
    wanted: Res<WantedLevel>,
    action: Res<PlayerAction>,
    player: Single<(&Transform, &LinearVelocity, Option<&Health>), With<Player>>,
    people: Query<(&Name, &Transform)>,
    cops: Query<(&Transform, &LinearVelocity), With<Police>>,
    driven: Query<(&Transform, &LinearVelocity), With<DrivenBy>>,
    mut exit: MessageWriter<AppExit>,
) {
    let second = script.t as u32;
    if second != script.second {
        script.second = second;
        let car = driven.iter().next();
        let me = car.map_or(player.0.translation, |c| c.0.translation);
        let speed = car.map_or(player.1.0, |c| c.1.0).xz().length();
        let mut officers: Vec<i32> = people
            .iter()
            .filter(|(n, _)| n.as_str() == "Agent de police")
            .map(|(_, t)| t.translation.xz().distance(me.xz()) as i32)
            .collect();
        officers.sort_unstable();
        let mut cars: Vec<(i32, i32)> = cops
            .iter()
            .map(|(t, v)| {
                (
                    t.translation.xz().distance(me.xz()) as i32,
                    v.0.xz().length() as i32,
                )
            })
            .collect();
        cars.sort_unstable();
        info!(
            "SCENARIO {second:2} s : {}★ {:.0} pts, {:?} tenu {:.2}, pv {:.0}, {speed:.1} m/s, \
             agents {officers:?} m, voitures (m, m/s) {cars:?}",
            wanted.stars,
            wanted.heat,
            action.pose,
            action.held,
            player.2.map_or(0.0, |h| h.hp),
        );
    }
    if matches!(script.name.as_str(), "tour" | "fronts") {
        return;
    }
    if script.t > SHOT_EVERY * (script.shots + 1) as f32 {
        script.shots += 1;
        if std::fs::create_dir_all(SHOTS_DIR).is_ok() {
            let file = format!("{SHOTS_DIR}/{}_{:02}.png", script.name, script.shots);
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(file));
        }
    }
    if script.t > LENGTH {
        exit.write(AppExit::Success);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_name_and_the_number() {
        let args = |a: &str| vec!["game".to_owned(), a.to_owned()];
        assert_eq!(
            requested(&args("--scenario=run:3")),
            Some(("run".into(), 3))
        );
        assert_eq!(
            requested(&args("--scenario=street")),
            Some(("street".into(), 0))
        );
        assert_eq!(requested(&args("--bench")), None);
    }
}
