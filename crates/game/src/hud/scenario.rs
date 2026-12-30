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
//! | `airfield:N` | vues fixes de l'aéroport et de la base, à partir de la N-ième |
//! | `fly:N` | aux commandes de l'appareil de la place N, décollage plein gaz |
//! | `fly:20+N` | pareil, puis piqué jusqu'à l'écrasement |
//! | `fly:40+N` | pareil (hélicoptère), puis il se pose et le joueur descend |
//! | `tank` | au volant d'un char, qui avance et tire |
//! | `base` | à pied, le joueur entre dans la base et attend |
//! | `terminal:N` | l'aérogare : vues fixes ; `terminal:40`, le joueur le traverse à pied ; `terminal:41`, avec un coup de feu |
//! | `gate` | l'aérogare : escalier, passerelle de la porte 2, cabine, puis aux commandes de l'avion de ligne, qui recule et roule (62 s) ; `gate:1`, avec un pistolet sur soi ; `gate:2`, dans l'allée de la cabine, il vise et tire |
//! | `map` | la carte entière, ouverte |
//! | `boat:N` | sur le quai, monte dans le bateau de l'amarrage N, puis navigue plein gaz sur la route du profil (60 s) |
//! | `signal:N` | à pied sur le trottoir du N-ième carrefour à feux de la carte |
//! | `plaza:N` | au milieu de la N-ième plus grande place piétonne de la carte |
//! | `terrace:N` | à quelques pas de la N-ième terrasse, les plus fournies d'abord |
//! | `crash:N` | au volant, lancé plein gaz contre un tronc ou un mât (le N-ième essai) : la voiture doit s'arrêter dessus, puis la caméra en fait le tour |
//! | `cars` | les voitures importées sur la piste, chacune en trois couleurs |
//! | `ride:N` | à pied devant la voiture N du catalogue : le joueur monte avec E, roule, freine et descend |
//! | `race:N` | au volant, mené à N × 10 km/h le long des avenues, sans toucher à rien : mesure des saccades |
//! | `cruise:N` | aux commandes d'un avion au-dessus de la ville, à N × 10 m du sol : pareil |
//! | `aim:N` | à pied, l'arme N en main (0 à 7) : au repos, visée, tir en visée, tir au jugé, rechargement |
//! | `aim:10+N` | pareil, en vue par les yeux du joueur (V) |
//! | `aim:20+N` | pareil, par la vitre d'une voiture qui roule |
//! | `heist:N` | braquage d'une boutique jusqu'à l'alarme, puis fuite à pied : par la porte (0), par la sortie de service (1), ou en se laissant d'abord attraper (2) |
//! | `paint:N` | à pied : pose une voiture N devant la carrosserie, entre, la fait repeindre au comptoir et ressort |
//! | `witness:N` | sur une place, un coup de feu devant témoins (0), avec la cagoule (1), en tenant les témoins en joue (2), ou avec la cagoule mise après l'appel (3) (60 s) |
//! | `theft:N` | devant une voiture verrouillée : au crochet (0), vitre cassée (1), voiture à traceur (2), au crochet en ratant (3) |
//! | `scene:N` | sur une place : pigeons (0), chien en laisse à caresser (1), vol à l'arraché, sac rendu (2) ou gardé (3) |
//! | `bike:N` | près d'un deux-roues garé : vélo (0), scooter (1), scooter jusqu'au choc (2) |
//! | `talk:N` | aborde les passants : les salue (0), les provoque jusqu'à la bagarre (1), les salue en étant redouté (2) ou célèbre (3) |
//! | `beat:N` | deux agents en ronde : on les regarde (0), arme gardée en main (1), rangée à temps (2), voleur à l'arraché devant eux (3), coup de poing (4), poursuivi puis soudain à 60 m (5) |
//! | `dive:N` | saute d'un avion au-dessus de la ville et ouvre son parachute (0) ou non (2) ; ou du bord d'un toit (1) |
//! | `swim:N` | plonge d'un quai, nage et remonte à terre (0) ; se jette d'une vedette et y remonte (1) |
//! | `scuffle:N` | deux passants se battent : on regarde (0), on les sépare (1), des agents en ronde les séparent (2), l'un s'en prend à nous (3) |
//! | `breakdown:N` | un automobiliste en panne : on répare (0), on répare et on part avec (1), on essaie de la prendre en panne (2) |
//! | `busker:N` | un musicien de rue : deux pièces (0), ou un coup et la recette (1) |
//! | `range:N` | le stand de tir de l'armurerie : visé à l'œil (0), à l'épaule (1), sans tirer (2) |
//! | `trunk:N` | coffre : échange des armes (0) ; butin de banque sauvé (1) ou perdu (2) |
//! | `fish:N` | pêche la prise N depuis un quai (0 à 7) ; 9 : tire sans relâcher, la ligne casse |
//! | `knock:N` | pareil contre un objet arrachable (corbeille, panneau, horodateur, deux-roues) : il doit voler |

mod boot;
mod crime;
mod roadside;
mod sky;
mod street;

use avian3d::prelude::{
    AngularVelocity, Collider, LinearVelocity, Position, Rotation, Sensor, SpatialQuery,
    SpatialQueryFilter,
};
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

use crate::airfield::{Aircraft, Tank};
use crate::combat::GunShot;
use crate::core::{
    AppState, DrivenBy, EnterVehicleRequest, Health, MapData, Parked, Player, PlayerAction, Police,
    VehicleHealth, WantedLevel,
};
use crate::input::{Action, Axes};
use crate::map::StreetSolids;
use crate::map::pieces::Loose;
use crate::map::solids::Shape;
use crate::player::OrbitCamera;
use crate::vehicle::catalog::SPECS;
use crate::vehicle::civilian;
use crate::vehicle::fleet::Fleet;

/// Durée d'un scénario, temps entre deux captures, mise en place (s de jeu).
const LENGTH: f32 = 26.0;
/// Le scénario `gate` dure plus longtemps : la marche jusqu'à l'avion, puis le recul.
const GATE_LENGTH: f32 = 62.0;
/// `boat` aussi : un bateau-mouche met du temps à prendre son erre.
const BOAT_LENGTH: f32 = 60.0;
const SHOT_EVERY: f32 = 2.0;
/// Délai entre une capture et le changement de vue de `--cam` (s).
const VIEW_LAG: f32 = 0.4;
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
/// `crash` et `knock` : élan avant l'obstacle (m), largeur balayée de chaque côté (m).
const CRASH_RUN: f32 = 24.0;
/// `crash` : la voiture est lâchée et la caméra en fait le tour à partir de cet instant (s).
const CRASH_LOOK: f32 = 9.0;
const CRASH_HALF_WIDTH: f32 = 0.9;
const TOUR_STAY: f32 = 4.4;
const TOUR_STOPS: usize = 4;
const SHOTS_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/scenario");

/// Dossier des captures : `target/scenario/`, ou `--shots=<dossier>` (plusieurs essais à la fois).
fn shots_dir() -> String {
    std::env::args()
        .find_map(|a| a.strip_prefix("--shots=").map(str::to_owned))
        .unwrap_or_else(|| SHOTS_DIR.into())
}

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
    /// Durée réelle des images de la seconde en cours (s).
    frames: Vec<f32>,
}

pub struct ScenarioPlugin(pub String, pub u8);

impl Plugin for ScenarioPlugin {
    fn build(&self, app: &mut App) {
        // L'inspecteur couvrirait un quart des captures (F1 le rappelle).
        #[cfg(feature = "dev")]
        app.insert_resource(super::ShowInspector(false));
        app.insert_resource(Script {
            name: self.0.clone(),
            stars: self.1,
            t: 0.0,
            second: 0,
            shots: 0,
            ready: false,
            frames: Vec::new(),
        })
        .add_systems(
            OnEnter(AppState::MainMenu),
            |mut next: ResMut<NextState<AppState>>| next.set(AppState::Playing),
        )
        // Entre la lecture des vraies touches (`PreUpdate`) et la marche (`FixedUpdate`).
        .add_systems(
            RunFixedMainLoop,
            (
                play,
                tour,
                airfield,
                pack_a_gun,
                boat,
                cars,
                crash,
                cruise,
                aim,
                heist,
                paint,
                crime::witness,
                crime::theft,
                street::street,
                street::bike,
                street::talk,
                (
                    street::beat,
                    street::scuffle,
                    roadside::breakdown,
                    roadside::busker,
                    roadside::range,
                ),
                sky::dive,
                (sky::swim, sky::fish, boot::trunk),
                report,
            )
                .chain()
                .in_set(RunFixedMainLoopSystems::BeforeFixedMainLoop)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(FixedLast, race.run_if(in_state(AppState::Playing)))
        .add_systems(
            PostUpdate,
            hold_view
                .in_set(crate::map::CameraPlaced)
                .before(TransformSystems::Propagate)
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
    mut player: Single<(&Transform, &mut Position), With<Player>>,
    driven: Query<(), With<DrivenBy>>,
    cars: Query<(Entity, &Transform), (With<Parked>, Without<Player>)>,
    (map, haunts): (Option<Res<MapData>>, Option<Res<crate::map::Haunts>>),
) {
    let dt = time.delta_secs();
    script.t += dt;
    let driving = matches!(script.name.as_str(), "drive" | "sit" | "crash" | "knock")
        || (script.name == "aim" && (20..30).contains(&script.stars));
    if !script.ready && script.t > SETUP {
        script.ready = true;
        let spot = map.as_ref().and_then(|m| match script.name.as_str() {
            "signal" => signal_spot(m, script.stars as usize),
            "plaza" => plaza_spot(m, script.stars as usize),
            "terrace" => terrace_spot(haunts.as_deref()?, script.stars as usize),
            _ => None,
        });
        if let Some([x, z]) = spot {
            player.1.0.x = x;
            player.1.0.z = z;
        }
        if !matches!(
            script.name.as_str(),
            "tour" | "fronts" | "signal" | "plaza" | "terrace" | "crash" | "knock"
        ) && !solo(&script.name)
        {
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
            "arrest"
                | "run"
                | "drive"
                | "sit"
                | "street"
                | "scare"
                | "tour"
                | "fronts"
                | "signal"
                | "plaza"
                | "terrace"
                | "crash"
                | "knock"
        ) && !solo(&script.name)
        {
            visit.write(crate::interior::VisitRequest {
                place: script.name.clone(),
                outside: false,
            });
        }
    }
    // `terminal:41` : la même traversée, avec un coup de feu une fois dans le hall.
    let bang = match (script.name.as_str(), script.stars) {
        ("scare", _) => 6.0,
        ("terminal", 41) => 11.0,
        _ => f32::INFINITY,
    };
    if script.t > bang && script.t - dt <= bang {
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
    if script.name == "crash" && script.t > CRASH_LOOK {
        cam.yaw = (script.t - CRASH_LOOK) * 0.45;
        cam.pitch = 0.2;
        cam.hold_view();
    }
    // La caméra tourne doucement autour du joueur, pour voir la scène de partout.
    if !matches!(
        script.name.as_str(),
        "run" | "drive" | "tour" | "fronts" | "crash" | "knock"
    ) && !solo(&script.name)
    {
        if script.name == "sit" {
            // au volant, la caméra se recentre toute seule : on lui impose un tour, au ras du toit
            cam.yaw = script.t * 0.5;
            cam.pitch = -0.05;
        } else {
            cam.yaw += dt * 0.25;
        }
    }
}

/// `boat:N` : le joueur est posé sur le quai à côté du bateau de l'amarrage N, monte avec E, puis
/// suit plein gaz les points `route` du profil (milieu d'arche par milieu d'arche).
#[allow(clippy::type_complexity)] // système Bevy
fn boat(
    script: Res<Script>,
    time: Res<Time>,
    map: Res<crate::core::MapData>,
    mut axes: ResMut<Axes>,
    mut keys: ResMut<ButtonInput<Action>>,
    mut player: Single<(&mut Position, &mut Transform), With<Player>>,
    boats: Query<(&Transform, &crate::boat::Boat, Has<DrivenBy>), Without<Player>>,
    mut leg: Local<usize>,
) {
    if script.name != "boat" {
        return;
    }
    let profile = crate::city::profile();
    let Some(mooring) = profile.boats.get(script.stars as usize) else {
        return;
    };
    let t = script.t - SETUP;
    let now = |at: f32| t >= at && t - time.delta_secs() < at;
    let home = Vec2::from(mooring.at);
    // Le bateau piloté, sinon celui de l'amarrage.
    let near = boats.iter().find(|(.., aboard)| *aboard).or_else(|| {
        boats.iter().min_by(|a, b| {
            let d = |tf: &Transform| tf.translation.xz().distance(home);
            d(a.0).total_cmp(&d(b.0))
        })
    });
    let Some((tf, b, aboard)) = near else { return };
    if now(0.0) {
        // Sur le quai, face au bateau, du côté de la terre.
        let side = tf.rotation * Vec3::X;
        let spot = (1..14)
            .flat_map(|i| [1.0f32, -1.0].map(|k| k * (b.hull.half.x + 0.25 * i as f32)))
            .map(|off| tf.translation + side * off)
            .find(|p| crate::map::is_playable(&map, [p.x, p.z], 0.4));
        if let Some(p) = spot {
            player.0.0 = p.with_y(player.0.0.y);
            player.1.translation = player.0.0;
        }
        *leg = 0;
    }
    keys.release(Action::Interact);
    if now(1.0) {
        keys.press(Action::Interact);
    }
    if !aboard || t < 2.0 {
        return;
    }
    let route = &profile.boat_route;
    let Some(to) = route.get(*leg).map(|p| Vec2::from(*p)) else {
        axes.throttle = 0.0;
        axes.brake = 0.3;
        return;
    };
    let gap = to - tf.translation.xz();
    if gap.length() < 12.0 {
        *leg += 1;
        info!("SCENARIO point {} à {t:.1} s", *leg);
    }
    let want = (-gap.x).atan2(-gap.y);
    let yaw = tf.rotation.to_euler(EulerRot::YXZ).0;
    let error = (want - yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    axes.steer = (-error * 2.5).clamp(-1.0, 1.0);
    axes.throttle = 1.0;
}

/// `cars` et `ride` : premier emplacement sur la piste (plan du terrain), écarts (m) et teintes.
const CARS_AT: [f32; 2] = [600.0, 105.0];
const CARS_STEP: [f32; 2] = [3.6, 7.0];
const CARS_PAINTS: [usize; 3] = [0, 7, 13];
/// `ride` : le joueur part à cette distance du flanc gauche, freine puis descend à ces instants (s).
const RIDE_SIDE: f32 = 1.2;
const RIDE_BRAKE: f32 = 9.0;
const RIDE_OUT: f32 = 14.0;
const RIDE_LENGTH: f32 = 19.0;
/// En dessous de cette vitesse, la voiture de `ride` est considérée à l'arrêt (m/s).
const RIDE_ROLLING: f32 = 1.0;

/// `cars` : les modèles importés rangés sur la piste, une rangée par couleur. `ride:N` : la voiture
/// N du catalogue seule ; le joueur y monte avec E, roule, freine et redescend.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn cars(
    mut commands: Commands,
    script: Res<Script>,
    time: Res<Time>,
    fleet: Option<Res<Fleet>>,
    mut axes: ResMut<Axes>,
    mut keys: ResMut<ButtonInput<Action>>,
    mut player: Single<(&mut Position, &mut Transform), With<Player>>,
    driven: Query<(&Name, &LinearVelocity, &Transform), (With<DrivenBy>, Without<Player>)>,
    mut stopped: Local<bool>,
) {
    let ride = script.name == "ride";
    if !ride && script.name != "cars" {
        return;
    }
    let (Some(p), Some(fleet)) = (crate::airfield::profile(), fleet) else {
        return;
    };
    let t = script.t - SETUP;
    let now = |at: f32| t >= at && t - time.delta_secs() < at;
    let at = |u: f32, v: f32| Vec2::from(p.at([u, v]));
    // La voiture regarde vers les v croissants pour `cars`, le long de la piste pour `ride`.
    let origin = at(0.0, 0.0);
    let (along, across) = (at(1.0, 0.0) - origin, at(0.0, 1.0) - origin);
    if now(0.0) {
        let mut stand = at(CARS_AT[0], CARS_AT[1]);
        if ride {
            let n = script.stars as usize % SPECS.len();
            civilian::spawn(&mut commands, &fleet, n, CARS_PAINTS[1], stand, along);
            let left = Vec2::new(along.y, -along.x);
            stand += left * (fleet.size(SPECS[n].body()).x / 2.0 + RIDE_SIDE);
        } else {
            let imports = SPECS.iter().enumerate().filter(|(_, s)| s.import.is_some());
            for (i, (spec, _)) in imports.enumerate() {
                for (j, paint) in CARS_PAINTS.into_iter().enumerate() {
                    let spot = at(
                        CARS_AT[0] + CARS_STEP[0] * i as f32,
                        CARS_AT[1] + CARS_STEP[1] * j as f32,
                    );
                    civilian::spawn(&mut commands, &fleet, spec, paint + i, spot, -across);
                }
            }
            stand = at(CARS_AT[0] - 6.0, CARS_AT[1]);
        }
        player.0.0.x = stand.x;
        player.0.0.z = stand.y;
        player.1.translation = player.0.0;
    }
    if !ride {
        return;
    }
    keys.release(Action::Interact);
    if now(1.5) || now(RIDE_OUT) {
        keys.press(Action::Interact);
    }
    if let Ok((name, vel, tf)) = driven.single() {
        if now(5.0) || now(RIDE_BRAKE) {
            info!("SCENARIO au volant : {name}");
        }
        if t > RIDE_BRAKE {
            // Le frein tenu à l'arrêt ferait reculer : une fois arrêtée, on n'y touche plus.
            *stopped |= vel.dot(*tf.forward()) < RIDE_ROLLING;
            axes.brake = if *stopped { 0.0 } else { 1.0 };
        } else if t > 5.0 {
            axes.throttle = 0.6;
            axes.steer = (t * 0.8).sin() * 0.3;
        }
    }
}

/// `terminal:40` et plus : on traverse l'aérogare à pied au lieu d'en faire le tour en images.
const WALK_IN: usize = 40;

/// Vues de `terminal`, dans le plan du terrain.
const HALL_VIEWS: [([f32; 3], [f32; 3]); 26] = [
    ([884.0, 1.8, 478.0], [884.0, 3.2, 456.0]),
    ([878.0, 2.6, 474.0], [842.0, 1.2, 462.0]),
    ([792.0, 2.4, 479.0], [778.0, 0.8, 462.0]),
    ([886.2, 1.75, 466.0], [886.2, 1.5, 450.0]),
    ([900.0, 1.8, 448.5], [840.0, 1.8, 450.0]),
    ([915.0, 2.0, 448.0], [940.0, 1.4, 456.0]),
    ([874.0, 2.0, 446.0], [858.0, 1.0, 434.0]),
    ([880.0, 1.7, 443.0], [878.0, 2.4, 420.0]),
    ([985.0, 2.4, 478.0], [998.0, 1.4, 460.0]),
    ([1044.0, 2.2, 447.0], [1015.0, 1.4, 452.0]),
    ([858.6, 1.0, 444.6], [856.0, 0.6, 442.0]),
    ([884.0, 2.0, 500.0], [890.0, 5.0, 470.0]),
    // Étage (12 à 20) : escaliers, allée, vide sur le contrôle, salles, boutiques, passerelle.
    ([884.0, 1.7, 448.4], [899.0, 2.2, 445.0]),
    ([905.0, 5.3, 447.6], [860.0, 4.2, 447.0]),
    ([884.0, 5.6, 448.0], [884.0, 0.6, 459.0]),
    ([878.0, 5.4, 441.0], [860.0, 4.4, 433.0]),
    ([893.0, 5.4, 449.0], [912.0, 4.4, 457.0]),
    ([866.7, 5.1, 436.0], [866.0, 4.9, 420.0]),
    ([950.0, 5.6, 450.0], [990.0, 4.4, 444.0]),
    ([994.0, 6.0, 454.0], [985.0, 1.0, 470.0]),
    ([871.5, 1.7, 467.0], [864.0, 1.2, 459.0]),
    // Avion de la porte 2 (21 à 25) : cabine vers l'arrière, vers l'avant, poste de pilotage,
    // porte vue de la passerelle, porte vue du tarmac.
    ([872.0, 5.1, 398.4], [872.0, 4.5, 385.0]),
    ([872.0, 5.1, 381.0], [872.0, 4.7, 399.0]),
    ([872.0, 5.15, 399.7], [872.0, 4.35, 402.4]),
    ([867.4, 5.05, 399.4], [872.0, 4.6, 399.0]),
    ([858.0, 5.6, 392.0], [872.0, 4.3, 398.0]),
];

/// Vue affichée : elle change toutes les deux captures.
fn view_of(script: &Script, count: usize) -> usize {
    (script.stars as usize + (script.t / (SHOT_EVERY * 2.0)) as usize) % count
}

/// Scénarios joués par `airfield`.
const AIRFIELD: [&str; 7] = ["airfield", "fly", "tank", "base", "map", "terminal", "gate"];

/// Scénarios qui mènent seuls leur partie : ni étoiles, ni visite, ni caméra tournante ; leur
/// nombre choisit un lieu, pas un niveau de recherche.
/// `signal:N` : sur le trottoir, à droite de la première rue qui arrive au N-ième carrefour à feux,
/// une dizaine de mètres avant lui (le mât est entre le joueur et le carrefour).
fn signal_spot(map: &MapData, n: usize) -> Option<[f32; 2]> {
    let s = map
        .traffic_signals
        .get(n % map.traffic_signals.len().max(1))?;
    let e = map
        .graph
        .edges
        .iter()
        .find(|e| (e.a == s.node || e.b == s.node) && e.points.len() >= 2)?;
    let mut pts = e.points.clone();
    if e.b == s.node {
        pts.reverse();
    }
    let (o, q) = (pts[0], pts[1]);
    let len = (q[0] - o[0]).hypot(q[1] - o[1]).max(1e-3);
    let t = [(q[0] - o[0]) / len, (q[1] - o[1]) / len];
    let ahead = (e.width / 2.0 + 10.0).min(len);
    let side = e.width / 2.0 + 2.5;
    Some([
        o[0] + t[0] * ahead + t[1] * side,
        o[1] + t[1] * ahead - t[0] * side,
    ])
}

/// `plaza:N` : dans la N-ième plus grande place piétonne, à 8 m de son premier sommet vers son
/// centre (moyenne des sommets) : près du bord, là où vont les bacs et les bancs ajoutés.
fn plaza_spot(map: &MapData, n: usize) -> Option<[f32; 2]> {
    let area = |r: &[[f32; 2]]| {
        (0..r.len())
            .map(|i| {
                let (a, b) = (r[i], r[(i + 1) % r.len()]);
                a[0] * b[1] - b[0] * a[1]
            })
            .sum::<f32>()
            .abs()
    };
    let mut plazas: Vec<&[[f32; 2]]> = map.plazas.iter().map(|p| p.outer.as_slice()).collect();
    plazas.sort_by(|a, b| area(b).total_cmp(&area(a)));
    plazas.dedup_by(|a, b| a.first() == b.first());
    let ring = plazas.get(n)?;
    let k = ring.len().max(1) as f32;
    let c = [
        ring.iter().map(|p| p[0]).sum::<f32>() / k,
        ring.iter().map(|p| p[1]).sum::<f32>() / k,
    ];
    let v = *ring.first()?;
    let d = (c[0] - v[0]).hypot(c[1] - v[1]).max(1e-3);
    let step = d.min(8.0);
    Some([
        v[0] + (c[0] - v[0]) / d * step,
        v[1] + (c[1] - v[1]) / d * step,
    ])
}

/// À quelques pas de la terrasse n° `n`, les plus entourées d'autres tables d'abord.
fn terrace_spot(haunts: &crate::map::Haunts, n: usize) -> Option<[f32; 2]> {
    const AROUND: f32 = 25.0;
    let tables: Vec<[Vec2; 2]> = haunts.tables.iter().map(|t| t[0]).collect();
    let near = |at: Vec2| tables.iter().filter(move |t| t[0].distance(at) < AROUND);
    let mut order: Vec<(usize, [Vec2; 2])> =
        tables.iter().map(|t| (near(t[0]).count(), *t)).collect();
    order.sort_by_key(|(count, _)| std::cmp::Reverse(*count));
    let mut picked: Vec<[Vec2; 2]> = Vec::new();
    for (_, t) in order {
        if picked.iter().all(|p| p[0].distance(t[0]) > 2.0 * AROUND) {
            picked.push(t);
        }
    }
    let [seat, street] = *picked.get(n)?;
    Some((seat + street * 1.6 + street.perp() * 4.0).into())
}

fn solo(name: &str) -> bool {
    AIRFIELD.contains(&name)
        || matches!(
            name,
            "boat"
                | "cars"
                | "ride"
                | "cruise"
                | "race"
                | "aim"
                | "heist"
                | "paint"
                | "witness"
                | "theft"
                | "scene"
                | "bike"
                | "dive"
                | "swim"
                | "fish"
                | "trunk"
                | "talk"
                | "beat"
                | "scuffle"
                | "breakdown"
                | "busker"
                | "range"
        )
}

/// `aim:N` : l'arme N, à la hanche, puis dans l'optique, puis au jugé, puis rechargée.
fn aim(
    script: Res<Script>,
    mut keys: ResMut<ButtonInput<Action>>,
    mut gear: ResMut<crate::session::estate::Gear>,
    mut equipped: ResMut<crate::combat::guns::Equipped>,
    time: Res<Time>,
    mut axes: ResMut<Axes>,
    mut cam: ResMut<OrbitCamera>,
    mut cursor: Single<&mut bevy::window::CursorOptions>,
) {
    if script.name != "aim" || !script.ready {
        return;
    }
    let index = (script.stars as usize % 10).min(crate::combat::rules::WEAPONS.len() - 1);
    if equipped.0 != Some(index) {
        gear.arms |= 1 << index;
        gear.ammo[index] = 90;
        gear.loaded[index] = crate::combat::rules::WEAPONS[index].magazine_size;
        equipped.0 = Some(index);
        cam.pitch = 0.12;
        if (10..20).contains(&script.stars) {
            keys.press(Action::View);
        }
    }
    if (20..30).contains(&script.stars) {
        axes.throttle = 0.35;
        cam.yaw += time.delta_secs() * 0.15;
    }
    cursor.grab_mode = bevy::window::CursorGrabMode::Locked;
    let t = script.t;
    let mut hold = |action: Action, on: bool| {
        if on {
            keys.press(action);
        } else {
            keys.release(action);
        }
    };
    if script.stars >= 30 {
        // Accroupi : il avance, vise par-dessus son abri, puis se relève.
        hold(
            Action::Crouch,
            (1.5..1.8).contains(&t) || (12.0..12.3).contains(&t),
        );
        let on = (2.5..4.5).contains(&t);
        axes.movement = Vec2::Y * if on { 1.0 } else { 0.0 };
    }
    hold(Action::Aim, (4.5..11.5).contains(&t));
    // Par à-coups : les armes sans tir automatique tirent aussi.
    let burst = (8.5..11.0).contains(&t) || (13.0..15.5).contains(&t);
    hold(Action::Fire, burst && (t * 2.5).fract() < 0.7);
    hold(Action::Reload, (16.5..16.8).contains(&t));
}

/// `paint` : prix d'une peinture et de quoi la payer (€), voiture laissée de côté devant la porte (m).
const PAINT_MONEY: u32 = 500;
const PAINT_ASIDE: f32 = 9.0;

/// `paint:N` : la carrosserie, comme un client à pied. Les touches sont pressées à heure fixe.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn paint(
    mut commands: Commands,
    (script, time): (Res<Script>, Res<Time>),
    fleet: Option<Res<Fleet>>,
    inside: Res<crate::interior::Inside>,
    mut keys: ResMut<ButtonInput<Action>>,
    mut money: ResMut<crate::core::Money>,
    mut cam: ResMut<OrbitCamera>,
    mut visit: MessageWriter<crate::interior::VisitRequest>,
    mut player: Single<&mut Position, With<Player>>,
    mut start: Local<Option<f32>>,
) {
    if script.name != "paint" || !script.ready {
        return;
    }
    // Les modèles de voitures peuvent arriver après la mise en place : l'heure compte depuis eux.
    let Some(fleet) = fleet else { return };
    let t = script.t - *start.get_or_insert(script.t);
    let now = |at: f32| t >= at && t - time.delta_secs() < at;
    for k in [Action::Interact, Action::MoveDown, Action::Confirm] {
        keys.release(k);
    }
    if now(0.0) {
        money.0 = PAINT_MONEY;
        visit.write(crate::interior::VisitRequest {
            place: "bodyshop".to_owned(),
            outside: true,
        });
    }
    // `visit` a posé le joueur en face de la porte, le regard vers elle.
    if now(1.0) {
        let look = cam.yaw - crate::interior::FACADE_TURN;
        let out = Vec2::new(look.sin(), look.cos());
        let spot = player.0.xz() + out.perp() * PAINT_ASIDE;
        let n = script.stars as usize % SPECS.len();
        civilian::spawn(&mut commands, &fleet, n, 0, spot, out.perp());
    }
    if now(3.0) {
        let look = cam.yaw - crate::interior::FACADE_TURN;
        player.x -= look.sin() * 3.5;
        player.z -= look.cos() * 3.5;
    }
    if let Some(p) = inside.0 {
        let at = if t < 16.0 {
            crate::interior::counter_world() + Vec2::new(0.0, 1.0)
        } else {
            crate::interior::way_out(&p, false)
        };
        (player.x, player.z) = (at.x, at.y);
        cam.yaw = 0.0;
    }
    // Entrer, ouvrir le menu, choisir la troisième teinte, payer, refermer, sortir.
    if [4.0, 8.0, 14.0, 17.0].into_iter().any(now) {
        keys.press(Action::Interact);
    }
    if now(10.0) || now(10.5) {
        keys.press(Action::MoveDown);
    }
    if now(12.0) {
        keys.press(Action::Confirm);
    }
}

/// `heist` : durée (s), temps pour rejoindre la sortie après l'alarme, appuis par seconde pour se
/// débattre.
const HEIST_LENGTH: f32 = 100.0;
const TO_THE_DOOR: f32 = 3.0;
const MASH_RATE: f32 = 5.0;

/// Où en est le braquage joué par `heist`.
#[derive(Default)]
struct Robbery {
    asked: bool,
    /// Heure de l'alarme (s du scénario).
    alarm: Option<f32>,
    /// Devant quelle porte on est ressorti, et le trottoir suivi depuis.
    out: Option<Vec2>,
    path: Vec<Vec2>,
    seg: Option<usize>,
    caught: bool,
    /// Position à l'image d'avant, et temps (s) passé sans avancer : on contourne l'obstacle.
    last: Vec2,
    stuck: f32,
}

/// `heist:N` : tout le braquage d'une boutique, comme un joueur le ferait : arme au poing devant le
/// comptoir jusqu'à l'alarme, sortie, puis course sur les trottoirs loin de la boutique.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
fn heist(
    (script, time): (Res<Script>, Res<Time>),
    mut keys: ResMut<ButtonInput<Action>>,
    (mut gear, mut equipped): (
        ResMut<crate::session::estate::Gear>,
        ResMut<crate::combat::guns::Equipped>,
    ),
    (inside, dispatch, action): (
        Res<crate::interior::Inside>,
        Res<crate::police::Dispatch>,
        Res<PlayerAction>,
    ),
    walks: Option<Res<crate::npc::walk::WalkMap>>,
    mut axes: ResMut<Axes>,
    mut cam: ResMut<OrbitCamera>,
    mut cursor: Single<&mut bevy::window::CursorOptions>,
    mut visit: MessageWriter<crate::interior::VisitRequest>,
    mut player: Single<&mut Position, With<Player>>,
    mut rng: ResMut<crate::core::GameRng>,
    mut run: Local<Robbery>,
) {
    if script.name != "heist" || !script.ready {
        return;
    }
    cursor.grab_mode = bevy::window::CursorGrabMode::Locked;
    if !run.asked {
        run.asked = true;
        gear.arms |= 1;
        gear.ammo[0] = 60;
        equipped.0 = Some(0);
        visit.write(crate::interior::VisitRequest {
            place: "shop".to_owned(),
            outside: false,
        });
        return;
    }
    let mut hold = |action: Action, on: bool| {
        if on {
            keys.press(action);
        } else {
            keys.release(action);
        }
    };
    let pulse = |rate: f32| (script.t * rate).fract() < 0.5;
    if let Some(p) = inside.0 {
        if dispatch.eta > 0.0 && run.alarm.is_none() {
            run.alarm = Some(script.t);
        }
        let leaving = run.alarm.is_some_and(|t| script.t > t + TO_THE_DOOR);
        let at = if leaving {
            crate::interior::way_out(&p, script.stars == 1)
        } else {
            crate::interior::counter_world() + Vec2::new(0.0, 1.0)
        };
        (player.x, player.z) = (at.x, at.y);
        cam.yaw = 0.0;
        // `heist:4` : il ouvre le feu sur la caisse, puis balaie la pièce.
        let rampage = script.stars == 4 && script.t > 4.0 && !leaving;
        if rampage {
            cam.yaw = (script.t - 4.0) * 0.25 % 1.2;
        }
        hold(Action::Fire, rampage && pulse(2.0));
        hold(Action::Aim, run.alarm.is_none());
        hold(Action::Interact, leaving && pulse(2.0));
        return;
    }
    hold(Action::Aim, false);
    if run.alarm.is_none() {
        return;
    }
    hold(Action::Interact, false);
    let me = Vec2::new(player.x, player.z);
    let door = *run.out.get_or_insert(me);
    run.caught |= action.held > 0.0;
    hold(Action::Jump, action.held > 0.0 && pulse(MASH_RATE));
    let Some(walks) = walks.filter(|_| script.stars != 2 || run.caught) else {
        return;
    };
    while run.path.first().is_some_and(|p| p.distance(me) < 1.0) {
        run.path.remove(0);
    }
    if run.path.is_empty() {
        let danger = crate::npc::alert::Danger::at(door);
        let next = walks
            .next(me, run.seg, Some(danger), &[], &mut rng.0)
            .or_else(|| walks.join(me, danger));
        if let Some((seg, path)) = next {
            (run.seg, run.path) = (Some(seg), path);
        }
        return;
    }
    let to = run.path[0] - me;
    cam.yaw = (-to.x).atan2(-to.y);
    cam.pitch = 0.2;
    let dt = time.delta_secs();
    let slow = me.distance(run.last) < 1.5 * dt;
    run.last = me;
    run.stuck = (run.stuck + if slow { dt } else { -0.5 * dt }).clamp(0.0, 1.5);
    axes.movement = if run.stuck > 0.4 {
        // Quatre secondes d'un côté, puis de l'autre.
        let side = if (script.t / 8.0).fract() < 0.5 {
            1.0
        } else {
            -1.0
        };
        Vec2::new(side, -0.2)
    } else {
        Vec2::Y
    };
    hold(Action::Sprint, true);
}

/// La plus longue route à peu près droite depuis la rue la plus proche de `from` : à chaque
/// carrefour, la rue qui tourne le moins et qu'on n'a pas encore prise.
fn long_road(graph: &mapgen::types::RoadGraph, from: Vec2) -> Vec<Vec2> {
    let wide = |c: &str| matches!(c, "trunk" | "primary" | "secondary" | "tertiary");
    let points = |i: usize, forward: bool| -> Vec<Vec2> {
        let mut p: Vec<Vec2> = graph.edges[i]
            .points
            .iter()
            .map(|q| Vec2::from(*q))
            .collect();
        if !forward {
            p.reverse();
        }
        p
    };
    let first = (0..graph.edges.len())
        .filter(|&i| wide(&graph.edges[i].class))
        .min_by(|&a, &b| {
            let d = |i: usize| Vec2::from(graph.edges[i].points[0]).distance(from);
            d(a).total_cmp(&d(b))
        });
    let Some(first) = first else {
        return Vec::new();
    };
    let mut road = points(first, true);
    let mut used = vec![first];
    let mut node = graph.edges[first].b;
    while used.len() < 400 {
        let n = road.len();
        let heading = road[n - 1] - road[n - 2];
        let next = graph
            .edges
            .iter()
            .enumerate()
            .filter(|(i, e)| wide(&e.class) && !used.contains(i) && (e.a == node || e.b == node))
            .map(|(i, e)| (i, e.a == node, points(i, e.a == node)))
            .min_by(|a, b| {
                let turn = |p: &[Vec2]| heading.angle_to(p[1] - p[0]).abs();
                turn(&a.2).total_cmp(&turn(&b.2))
            });
        let Some((i, forward, p)) = next else { break };
        used.push(i);
        node = if forward {
            graph.edges[i].b
        } else {
            graph.edges[i].a
        };
        road.extend(p.into_iter().skip(1));
    }
    road
}

/// `race:N` : la voiture du joueur glisse le long de l'avenue, à vitesse constante. Elle traverse
/// les autres (`Sensor`) et ne s'abîme pas : seule la vitesse d'affichage compte.
#[allow(clippy::type_complexity, clippy::too_many_arguments)] // système Bevy
fn race(
    mut commands: Commands,
    mut wanted: ResMut<WantedLevel>,
    mut player: Single<&mut Health, With<Player>>,
    script: Res<Script>,
    time: Res<Time>,
    graph: Option<Res<crate::core::RoadGraph>>,
    mut enter: MessageWriter<EnterVehicleRequest>,
    parked: Query<(Entity, &Transform), With<Parked>>,
    mut car: Query<
        (
            Entity,
            &mut Position,
            &mut Rotation,
            &mut LinearVelocity,
            &mut VehicleHealth,
        ),
        With<DrivenBy>,
    >,
    mut run: Local<(Vec<Vec2>, f32, bool)>,
) {
    let (true, Some(graph)) = (script.name == "race" && script.ready, graph) else {
        return;
    };
    let (road, done, asked) = &mut *run;
    if !*asked {
        *asked = true;
        *road = long_road(&graph.0, Vec2::ZERO);
        let start = road.first().copied().unwrap_or_default();
        let near = parked.iter().min_by(|a, b| {
            let d = |tf: &Transform| tf.translation.xz().distance(start);
            d(a.1).total_cmp(&d(b.1))
        });
        if let Some((car, _)) = near {
            enter.write(EnterVehicleRequest { vehicle: car });
        }
    }
    let Ok((car, mut pos, mut rot, mut vel, mut hp)) = car.single_mut() else {
        return;
    };
    if *done == 0.0 {
        // Sans `VehicleInput`, la conduite l'ignore : ni frein, ni choc calculé au démarrage.
        commands
            .entity(car)
            .insert(Sensor)
            .remove::<crate::core::VehicleInput>();
    }
    (wanted.stars, wanted.heat) = (0, 0.0);
    (hp.hp, player.hp) = (100.0, 100.0);
    let speed = f32::from(script.stars) / 0.36;
    *done += speed * time.delta_secs();
    let Some((at, dir)) = crate::traffic::rules::point_along(road, *done) else {
        return;
    };
    // Le cap suit la route en douceur, comme le ferait un conducteur.
    let goal = Quat::from_rotation_y((-dir.x).atan2(-dir.y));
    rot.0 = rot.0.slerp(goal, (time.delta_secs() * 6.0).min(1.0));
    (pos.0.x, pos.0.z) = (at.x, at.y);
    vel.0 = Vec3::new(dir.x, 0.0, dir.y) * speed;
}

/// `cruise:N` : un avion est mis en vol à l'ouest de la ville et la traverse, plein gaz, droit
/// devant lui.
fn cruise(
    script: Res<Script>,
    time: Res<Time>,
    mut axes: ResMut<Axes>,
    mut enter: MessageWriter<EnterVehicleRequest>,
    mut planes: Query<(Entity, &mut Position, &mut Aircraft), Without<Player>>,
) {
    if script.name != "cruise" || !script.ready {
        return;
    }
    axes.throttle = 1.0;
    let t = script.t - SETUP;
    let now = |at: f32| t >= at && t - time.delta_secs() < at;
    // Toujours le même chasseur : l'ordre de la requête change quand le joueur monte dedans.
    let plane = planes
        .iter_mut()
        .filter(|p| !p.2.hovers() && p.2.armed())
        .min_by_key(|p| p.0);
    let Some((plane, mut pos, mut flight)) = plane else {
        return;
    };
    if now(0.2) {
        enter.write(EnterVehicleRequest { vehicle: plane });
    }
    if now(0.8) {
        pos.0 = Vec3::new(-900.0, f32::from(script.stars) * 10.0, 100.0);
        flight.in_flight(-std::f32::consts::FRAC_PI_2);
    }
}

/// Vues de `airfield`, dans le plan du terrain : œil puis cible, en `(u, hauteur, v)`.
const VIEWS: [([f32; 3], [f32; 3]); 16] = [
    ([1390.0, 170.0, 900.0], [700.0, 0.0, 350.0]),
    ([20.0, 150.0, 960.0], [380.0, 0.0, 450.0]),
    ([910.0, 14.0, 610.0], [910.0, 8.0, 470.0]),
    ([1150.0, 26.0, 250.0], [860.0, 4.0, 420.0]),
    ([700.0, 40.0, 60.0], [900.0, 4.0, 400.0]),
    ([600.0, 6.0, 702.0], [520.0, 4.0, 698.0]),
    ([330.0, 26.0, 250.0], [160.0, 3.0, 380.0]),
    ([480.0, 14.0, 250.0], [460.0, 1.0, 330.0]),
    ([100.0, 10.0, 620.0], [180.0, 1.0, 520.0]),
    ([330.0, 16.0, 640.0], [430.0, 3.0, 540.0]),
    ([1110.0, 6.0, 360.0], [1160.0, 2.0, 410.0]),
    ([560.0, 5.0, 112.0], [900.0, 3.0, 112.0]),
    ([860.0, 2.2, 520.0], [960.0, 6.0, 470.0]),
    ([240.0, 9.0, 860.0], [150.0, 2.0, 800.0]),
    ([1180.0, 20.0, 720.0], [1260.0, 6.0, 560.0]),
    ([1300.0, 60.0, 760.0], [1100.0, 0.0, 620.0]),
];

/// `gate:1` et `gate:2` : un pistolet, caché sous la veste ou à la main.
fn pack_a_gun(
    script: Res<Script>,
    mut gear: ResMut<crate::session::estate::Gear>,
    mut equipped: ResMut<crate::combat::guns::Equipped>,
    mut packed: Local<bool>,
) {
    if script.name != "gate" || script.stars == 0 || !script.ready || *packed {
        return;
    }
    *packed = true;
    gear.arms |= 1;
    gear.ammo[0] = 60;
    gear.loaded[0] = crate::combat::rules::WEAPONS[0].magazine_size;
    equipped.0 = (script.stars == 2).then_some(0);
}

/// Aéroport et base : vues fixes, vol, char, intrusion.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn airfield(
    script: Res<Script>,
    time: Res<Time>,
    mut axes: ResMut<Axes>,
    mut keys: ResMut<ButtonInput<Action>>,
    mut cam: ResMut<OrbitCamera>,
    mut enter: MessageWriter<EnterVehicleRequest>,
    mut player: Single<(&mut Position, &mut Transform), With<Player>>,
    mut planes: Query<(Entity, &mut Position, &mut Aircraft), Without<Player>>,
    tanks: Query<(Entity, &Transform), (With<Tank>, Without<Player>)>,
    mut grab: Single<&mut bevy::window::CursorOptions>,
    mut leg: Local<usize>,
    mut boarded_at: Local<f32>,
) {
    let (Some(p), true) = (
        crate::airfield::profile(),
        AIRFIELD.contains(&script.name.as_str()),
    ) else {
        return;
    };
    let t = script.t - SETUP;
    let now = |at: f32| t >= at && t - time.delta_secs() < at;
    let here = player.1.translation.xz();
    let mut put = |uv: [f32; 2]| {
        let [x, z] = p.at(uv);
        player.0.0.x = x;
        player.0.0.z = z;
        player.1.translation.x = x;
        player.1.translation.z = z;
    };
    let n = script.stars as usize;
    match script.name.as_str() {
        "airfield" => put([600.0, 660.0]),
        "terminal" if n < WALK_IN => {
            // Le joueur suit la caméra, un peu sur le côté : les gens apparaissent autour de lui.
            let (eye, _) = HALL_VIEWS[view_of(&script, HALL_VIEWS.len())];
            put([eye[0] + 1.5, eye[2]]);
            // Une vue de l'étage : il est à l'étage.
            let floor = if eye[1] > 5.0 { 3.4 } else { 0.0 };
            let y = floor + crate::player::HEIGHT / 2.0;
            player.0.0.y = y;
            player.1.translation.y = y;
        }
        "terminal" => {
            // De l'esplanade au tarmac, par la porte principale, le contrôle et la porte 2.
            const ROUTE: [[f32; 2]; 6] = [
                [884.0, 486.0],
                [884.0, 474.0],
                [884.8, 466.0],
                [884.8, 448.0],
                [878.0, 443.0],
                [878.0, 424.0],
            ];
            if now(0.0) {
                put([884.0, 494.0]);
                *leg = 0;
            }
            if t > 1.0
                && let Some(to) = ROUTE.get(*leg)
            {
                let to = Vec2::from(p.at(*to)) - here;
                cam.yaw = (-to.x).atan2(-to.y);
                axes.movement = Vec2::Y;
                keys.press(Action::Sprint);
                if to.length() < 0.8 {
                    *leg += 1;
                    info!("SCENARIO étape {} à {t:.1} s", *leg);
                }
            }
        }
        "map" => {
            if now(0.5) {
                keys.press(Action::Map);
            }
        }
        "gate" if n == 2 => {
            // Dans l'allée, face à la queue de l'avion : en joue, puis deux coups de feu.
            if now(0.0) {
                put([872.0, 396.0]);
                let y = 3.4 + crate::player::HEIGHT / 2.0;
                player.0.0.y = y;
                player.1.translation.y = y;
                let back = Vec2::from(p.at([872.0, 380.0])) - Vec2::from(p.at([872.0, 396.0]));
                cam.yaw = (-back.x).atan2(-back.y);
                cam.pitch = 0.12;
            }
            let mut hold = |action: Action, on: bool| {
                if on {
                    keys.press(action);
                } else {
                    keys.release(action);
                }
            };
            hold(Action::Aim, (3.0..8.0).contains(&t));
            hold(Action::Crouch, (14.0..14.3).contains(&t));
            hold(
                Action::Fire,
                (6.0..7.5).contains(&t) && (t * 2.0).fract() < 0.5,
            );
        }
        "gate" => {
            // De la sûreté à la porte 2 : escalier mécanique, étage, passerelle, cabine de
            // l'avion de ligne. Aux commandes, on recule (frein à l'arrêt), puis on roule.
            const ROUTE: [[f32; 2]; 15] = [
                [884.8, 448.4],
                [892.6, 446.05],
                [902.0, 446.05],
                [903.5, 447.6],
                [866.8, 447.6],
                [866.8, 440.0],
                [866.8, 434.0],
                [866.0, 432.3],
                [866.0, 405.0],
                [866.0, 399.5],
                [868.6, 399.4],
                // À bord : l'entrée, l'allée jusqu'au milieu, retour, le siège du commandant.
                [872.0, 398.8],
                [872.0, 388.0],
                [872.0, 399.0],
                [872.0, 401.2],
            ];
            if now(0.0) {
                // Armé, il part du hall : le portique doit sonner.
                put([884.8, if n == 1 { 467.0 } else { 454.0 }]);
                *leg = 0;
            }
            keys.release(Action::Interact);
            keys.press(Action::Sprint);
            if t > 1.0 {
                if let Some(to) = ROUTE.get(*leg) {
                    let to = Vec2::from(p.at(*to)) - here;
                    cam.yaw = (-to.x).atan2(-to.y);
                    // Ralentir près du point : à quelques images par seconde, on le dépasserait.
                    axes.movement = Vec2::Y * (to.length() / 3.0).clamp(0.15, 1.0);
                    if to.length() < 1.0 {
                        *leg += 1;
                        info!(
                            "SCENARIO étape {} à {t:.1} s, hauteur {:.2}",
                            *leg, player.1.translation.y
                        );
                    }
                } else if *leg == ROUTE.len() {
                    keys.press(Action::Interact);
                    *leg += 1;
                    *boarded_at = t;
                } else {
                    let since = t - *boarded_at;
                    axes.brake = if (1.0..10.0).contains(&since) {
                        1.0
                    } else {
                        0.0
                    };
                    axes.throttle = if since > 11.0 { 0.5 } else { 0.0 };
                    axes.steer = if since > 12.0 { 0.6 } else { 0.0 };
                    cam.yaw += time.delta_secs() * 0.2;
                }
            }
        }
        "fly" => {
            let Some(stand) = crate::airfield::stand(n % 20) else {
                return;
            };
            if now(0.0) {
                let near = |q: &Position| q.0.xz().distance(stand);
                let plane = planes
                    .iter_mut()
                    .min_by(|a, b| near(&a.1).total_cmp(&near(&b.1)));
                if let Some((e, mut pos, mut plane)) = plane {
                    // Les avions partent alignés au début de la piste, vers l'est.
                    if !plane.hovers() {
                        let [x, z] = p.at([110.0, 112.0]);
                        pos.0 = Vec3::new(x, 0.0, z);
                        plane.face(-std::f32::consts::FRAC_PI_2);
                    }
                    enter.write(EnterVehicleRequest { vehicle: e });
                }
            }
            if t > 1.0 {
                axes.throttle = 1.0;
                axes.steer = if t > 16.0 { 0.6 } else { 0.0 };
                let up = [14.0, 9.0, 4.0][(n / 20).min(2)];
                if t < up {
                    keys.press(Action::Handbrake);
                } else if n >= 20 {
                    keys.release(Action::Handbrake);
                    keys.press(Action::Sprint);
                    axes.steer = 0.0;
                }
                if n >= 40 {
                    axes.throttle = 0.0;
                    keys.release(Action::Interact);
                    if now(16.0) {
                        keys.press(Action::Interact);
                    }
                }
                if t > 18.0 && n < 20 {
                    grab.grab_mode = bevy::window::CursorGrabMode::Locked;
                    keys.press(Action::Fire);
                }
            }
        }
        "tank" => {
            if now(0.0)
                && let Some((e, _)) = tanks.iter().next()
            {
                enter.write(EnterVehicleRequest { vehicle: e });
            }
            if t > 1.0 {
                axes.throttle = if t < 9.0 { 0.0 } else { 0.6 };
                axes.steer = if t > 14.0 { 0.4 } else { 0.0 };
                cam.yaw += time.delta_secs() * 0.3;
                grab.grab_mode = bevy::window::CursorGrabMode::Locked;
                if t > 4.0 {
                    keys.press(Action::Fire);
                }
            }
        }
        _ => {
            if now(0.0) {
                put([566.0, 700.0]);
                cam.yaw = std::f32::consts::FRAC_PI_2;
            }
            if (1.0..8.0).contains(&t) {
                axes.movement = Vec2::Y;
            }
            if t > 9.0 {
                cam.yaw += time.delta_secs() * 0.25;
            }
        }
    }
}

/// `--cam=x,y,z,tx,ty,tz` : œil et cible fixes, pour comparer deux captures d'un même endroit.
/// Plusieurs vues séparées par `;` : une par capture, à tour de rôle.
fn fixed_views() -> &'static [(Vec3, Vec3)] {
    static VIEWS: std::sync::OnceLock<Vec<(Vec3, Vec3)>> = std::sync::OnceLock::new();
    VIEWS.get_or_init(|| {
        std::env::args()
            .find_map(|a| a.strip_prefix("--cam=").map(str::to_owned))
            .map(|arg| arg.split(';').filter_map(parse_view).collect())
            .unwrap_or_default()
    })
}

fn parse_view(arg: &str) -> Option<(Vec3, Vec3)> {
    let v: Vec<f32> = arg
        .split(',')
        .filter_map(|n| n.trim().parse().ok())
        .collect();
    let v: [f32; 6] = v.try_into().ok()?;
    Some((Vec3::new(v[0], v[1], v[2]), Vec3::new(v[3], v[4], v[5])))
}

/// Pose la caméra des vues fixes, après la caméra du jeu.
fn hold_view(script: Res<Script>, mut cam: Single<&mut Transform, crate::core::MainCamera>) {
    let fixed = fixed_views();
    if !fixed.is_empty() {
        // On change de vue juste après une capture : l'image a le temps de se poser avant la suivante.
        let turn = ((script.t - VIEW_LAG) / SHOT_EVERY).max(0.0) as usize;
        let (eye, to) = fixed[turn % fixed.len()];
        **cam = Transform::from_translation(eye).looking_at(to, Vec3::Y);
        return;
    }
    let views: &[([f32; 3], [f32; 3])] = match script.name.as_str() {
        "airfield" => &VIEWS,
        "terminal" if (script.stars as usize) < WALK_IN => &HALL_VIEWS,
        _ => return,
    };
    let Some(p) = crate::airfield::profile() else {
        return;
    };
    let (eye, to) = views[view_of(&script, views.len())];
    let world = |q: [f32; 3]| {
        let [x, z] = p.at([q[0], q[2]]);
        Vec3::new(x, q[1], z)
    };
    **cam = Transform::from_translation(world(eye)).looking_at(world(to), Vec3::Y);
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
        if std::fs::create_dir_all(shots_dir()).is_ok() {
            let file = format!("{}/{}_{name}_{k}.png", shots_dir(), script.name);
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
/// Cible de `crash` / `knock` : centre au sol, rayon, objet arrachable visé.
#[derive(Default)]
struct Run {
    target: Option<(Vec3, f32, Option<Entity>)>,
    second: u32,
}

/// `crash:N` et `knock:N` : une fois au volant, la voiture est posée à `CRASH_RUN` m d'un tronc
/// ou d'un mât (`crash`), ou d'un objet arrachable (`knock`), face à lui, sur un couloir vide de
/// tout obstacle ; puis elle roule plein gaz, droit devant. Une ligne `CRASH` par seconde.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn crash(
    mut commands: Commands,
    script: Res<Script>,
    mut run: Local<Run>,
    mut axes: ResMut<Axes>,
    solids: Option<Res<StreetSolids>>,
    loose: Query<(Entity, &Loose)>,
    car: Query<(Entity, &Transform, &LinearVelocity, &Collider), With<DrivenBy>>,
    names: Query<&Name>,
    spatial: SpatialQuery,
) {
    if !matches!(script.name.as_str(), "crash" | "knock") || script.t < SETUP + 0.5 {
        return;
    }
    let Ok((me, tf, vel, body)) = car.single() else {
        return;
    };
    let Some((c, r, piece)) = run.target else {
        let found: Vec<(Vec3, f32, Option<Entity>)> = if script.name == "crash" {
            solids
                .iter()
                .flat_map(|s| s.0.iter())
                .filter(|s| s.h > 3.0 && matches!(s.shape, Shape::Round(_)))
                .map(|s| (Vec3::new(s.at[0], 0.0, s.at[1]), s.reach(), None))
                .collect()
        } else {
            loose
                .iter()
                .map(|(e, l)| (l.home().with_y(0.0), l.radius(), Some(e)))
                .collect()
        };
        if found.is_empty() {
            return;
        }
        // `knock` : l'objet ne retient pas la voiture, le couloir continue 4 m derrière lui.
        let beyond = if script.name == "knock" { 4.0 } else { 0.0 };
        let first = (script.stars as usize * 997) % found.len();
        let pick = (0..found.len().min(400))
            .map(|i| found[(first + i * 7) % found.len()])
            .find_map(|(c, r, e)| {
                let filter = SpatialQueryFilter::default()
                    .with_excluded_entities([Some(me), e].into_iter().flatten());
                (0..16).find_map(|k| {
                    let a = k as f32 * std::f32::consts::TAU / 16.0;
                    let back = Vec3::new(a.cos(), 0.0, a.sin());
                    let side = Vec3::new(-back.z, 0.0, back.x);
                    let from = c + back * (CRASH_RUN + 2.6) + Vec3::Y * 0.5;
                    let length = CRASH_RUN + 2.6 - r - 0.2 + beyond;
                    let Ok(dir) = Dir3::new(-back) else {
                        return None;
                    };
                    let clear = [-CRASH_HALF_WIDTH, 0.0, CRASH_HALF_WIDTH].iter().all(|w| {
                        spatial
                            .cast_ray(from + side * *w, dir, length, true, &filter)
                            .is_none()
                    });
                    clear.then_some((c, r, e, back))
                })
            });
        let Some((c, r, e, back)) = pick else {
            info!("CRASH : aucune cible avec un élan libre");
            return;
        };
        let start = c + back * CRASH_RUN + Vec3::Y * tf.translation.y;
        let yaw = back.x.atan2(back.z);
        let look = Transform::from_translation(start).with_rotation(Quat::from_rotation_y(yaw));
        info!(
            "CRASH : cible en ({:.1}, {:.1}), rayon {:.2} m, départ à {CRASH_RUN} m",
            c.x, c.z, r
        );
        commands.entity(me).insert((
            look,
            Position(look.translation),
            Rotation(look.rotation),
            LinearVelocity::ZERO,
            AngularVelocity::ZERO,
        ));
        run.target = Some((c, r, e));
        return;
    };
    // `crash` : après le choc, la voiture recule de quelques mètres pour montrer sa tôle.
    axes.throttle = match script.t - CRASH_LOOK {
        t if script.name == "knock" || t < 0.0 => 1.0,
        t if t < 1.6 => -0.6,
        _ => 0.0,
    };
    axes.steer = 0.0;
    let second = script.t as u32;
    if second != run.second {
        run.second = second;
        let standing = piece
            .and_then(|e| loose.get(e).ok())
            .map(|(_, l)| if l.standing() { "debout" } else { "arraché" });
        // Ce que touche la voiture (gonflée de 10 cm), pour savoir ce qui l'arrête.
        let filter = SpatialQueryFilter::default().with_excluded_entities([me]);
        let mut probe = body.clone();
        probe.set_scale(Vec3::splat(1.05), 4);
        let mut touching: Vec<String> = spatial
            .shape_intersections(&probe, tf.translation, tf.rotation, &filter)
            .into_iter()
            .map(|e| names.get(e).map_or(format!("{e}"), |n| n.to_string()))
            .collect();
        touching.sort();
        info!(
            "CRASH {second:2} s : centre à {:.2} m (rayon {r:.2}), {:.1} m/s{}, touche {touching:?}",
            tf.translation.xz().distance(c.xz()),
            vel.0.xz().length(),
            standing.map_or(String::new(), |s| format!(", objet {s}")),
        );
    }
}

fn report(
    mut commands: Commands,
    mut script: ResMut<Script>,
    real: Res<Time<Real>>,
    wanted: Res<WantedLevel>,
    zone: Res<crate::police::SearchZone>,
    action: Res<PlayerAction>,
    player: Single<(&Transform, &LinearVelocity, Option<&Health>), With<Player>>,
    people: Query<(&Name, &Transform)>,
    cops: Query<(&Transform, &LinearVelocity), With<Police>>,
    driven: Query<(&Transform, &LinearVelocity), With<DrivenBy>>,
    mut exit: MessageWriter<AppExit>,
) {
    script.frames.push(real.delta_secs());
    let second = script.t as u32;
    if second != script.second {
        script.second = second;
        let car = driven.iter().next();
        let me = car.map_or(player.0.translation, |c| c.0.translation);
        let speed = car.map_or(player.1.0, |c| c.1.0).xz().length();
        let frame = |ms: f32| ms * 1000.0;
        let (mean, worst) = (
            script.frames.iter().sum::<f32>() / script.frames.len().max(1) as f32,
            script.frames.iter().copied().fold(0.0, f32::max),
        );
        info!(
            "SCENARIO images : {:.0} ms en moyenne, {:.0} ms au pire",
            frame(mean),
            frame(worst)
        );
        script.frames.clear();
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
            "SCENARIO {second:2} s : {}★ {:.0} pts, police {}, {:?} tenu {:.2}, pv {:.0}, \
             {speed:.1} m/s, haut {:.1} m, au volant {}, \
             agents {officers:?} m, voitures (m, m/s) {cars:?}",
            wanted.stars,
            wanted.heat,
            match (wanted.stars, zone.known, zone.outside) {
                (0, ..) => "absente".to_string(),
                (_, true, _) => "le voit".to_string(),
                (_, false, out) => format!(
                    "cherche ({:.0} %{})",
                    zone.progress * 100.0,
                    if out { ", hors zone" } else { "" }
                ),
            },
            action.pose,
            action.held,
            player.2.map_or(0.0, |h| h.hp),
            me.y,
            car.is_some(),
        );
    }
    if matches!(script.name.as_str(), "tour" | "fronts") {
        return;
    }
    if script.t > SHOT_EVERY * (script.shots + 1) as f32 {
        script.shots += 1;
        if std::fs::create_dir_all(shots_dir()).is_ok() {
            let n = if solo(&script.name)
                || matches!(
                    script.name.as_str(),
                    "signal" | "plaza" | "terrace" | "crash" | "knock"
                ) {
                format!("{}", script.stars)
            } else {
                String::new()
            };
            let file = format!("{}/{}{n}_{:02}.png", shots_dir(), script.name, script.shots);
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(file));
        }
    }
    let length = match script.name.as_str() {
        "gate" => GATE_LENGTH,
        "boat" => BOAT_LENGTH,
        "ride" => RIDE_LENGTH,
        "heist" => HEIST_LENGTH,
        "witness" => crime::WITNESS_LENGTH,
        "theft" => crime::THEFT_LENGTH,
        "scene" => street::STREET_LENGTH,
        "bike" => street::BIKE_LENGTH,
        "talk" => street::TALK_LENGTH,
        "beat" | "scuffle" => street::BEAT_LENGTH,
        "breakdown" | "busker" => roadside::LENGTH,
        "range" => roadside::RANGE_LENGTH,
        "dive" => sky::DIVE_LENGTH,
        "swim" => sky::SWIM_LENGTH,
        "fish" => sky::FISH_LENGTH,
        "trunk" => boot::TRUNK_LENGTH,
        _ => LENGTH,
    };
    if script.t > length {
        exit.write(AppExit::Success);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_fixed_view() {
        let v = parse_view("1,2.5,-3, 4,5,6");
        assert_eq!(
            v,
            Some((Vec3::new(1.0, 2.5, -3.0), Vec3::new(4.0, 5.0, 6.0)))
        );
        assert_eq!(parse_view("1,2,3"), None);
        assert_eq!(parse_view("a,b,c,d,e,f"), None);
    }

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
