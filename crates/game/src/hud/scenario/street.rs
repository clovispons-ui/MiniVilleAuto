//! Scénarios des scènes de rue, des deux-roues et des passants : `scene:N`, `bike:N`, `talk:N`.

use avian3d::prelude::Position;
use bevy::prelude::*;

use super::{SETUP, Script};
use crate::combat::guns::Equipped;
use crate::core::{Health, MapData, Player, PlayerAction, WantedLevel};
use crate::hud::feed::Feed;
use crate::input::{Action, Axes};
use crate::map::Haunts;
use crate::map::pieces::{Loose, PieceKind};
use crate::npc::chat::{Brawler, Speech};
use crate::npc::{Ped, beat::Beats, dogs, pigeons, scuffle::Scuffle, snatch::Snatch};
use crate::player::OrbitCamera;
use crate::player::bike::Riding;
use crate::player::logic::ease_angle;
use crate::police::beat::OnBeat;
use crate::session::estate::Gear;

pub(super) const STREET_LENGTH: f32 = 46.0;
/// Il court vers ce qu'il doit rejoindre à partir de là (s).
const GO: f32 = 9.0;

/// À 13 m des deux passants les plus proches l'un de l'autre : où se mettre, et où regarder.
fn near_a_pair(at: &[Vec2], map: &MapData) -> Option<(Vec2, Vec2)> {
    let (a, b) = at
        .iter()
        .flat_map(|a| at.iter().map(move |b| (*a, *b)))
        .filter(|(a, b)| (4.0..20.0).contains(&a.distance(*b)))
        .min_by(|x, y| x.0.distance(x.1).total_cmp(&y.0.distance(y.1)))?;
    let side = (b - a).normalize_or(Vec2::X);
    [-side, side, side.perp(), -side.perp()]
        .map(|d| a + d * 13.0)
        .into_iter()
        .find(|p| crate::map::is_playable(map, (*p).into(), 0.6))
        .map(|p| (p, a))
}

/// `scene:N` : sur une place. N = 0 : on marche sur les pigeons ; 1 : on caresse un chien ; 2 : un
/// vol à l'arraché, le voleur est plaqué et le sac rendu ; 3 : pareil, le sac est gardé.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
pub(super) fn street(
    (script, time): (Res<Script>, Res<Time>),
    (haunts, feed, action): (Option<Res<Haunts>>, Res<Feed>, Res<PlayerAction>),
    mut keys: ResMut<ButtonInput<Action>>,
    mut axes: ResMut<Axes>,
    mut cam: ResMut<OrbitCamera>,
    mut snatch: ResMut<Snatch>,
    mut share: ResMut<dogs::DogShare>,
    mut player: Single<(&Transform, &mut Position), With<Player>>,
    birds: Query<&Transform, (With<pigeons::Pigeon>, Without<Player>)>,
    dogs: Query<&Transform, (With<dogs::Dog>, Without<Player>)>,
    (people, crowd, map): (
        Query<&Transform, Without<Player>>,
        Query<&Transform, (With<Ped>, Without<Player>)>,
        Res<MapData>,
    ),
    mut last: Local<Option<f32>>,
) {
    if script.name != "scene" || !script.ready {
        return;
    }
    let t = script.t - SETUP;
    let before = last.replace(t);
    let now = |at: f32| t >= at && before.is_none_or(|b| b < at);
    keys.release(Action::Interact);
    keys.release(Action::Sprint);
    let me = player.0.translation.xz();
    if now(0.0) {
        share.0 = if script.stars == 1 { 1.0 } else { share.0 };
        if script.stars >= 2 {
            snatch.next = 6.0;
        }
        // Une place où l'on peut s'arrêter, la plus proche ; le voleur, lui, a besoin d'une rue
        // passante : celle du départ.
        let square = haunts.as_ref().filter(|_| script.stars < 2).and_then(|h| {
            let near = |s: &&[Vec2; 2]| s[0].distance(me);
            h.squares.iter().min_by(|a, b| near(a).total_cmp(&near(b)))
        });
        if let Some([at, _]) = square {
            (player.1.0.x, player.1.0.z) = (at.x, at.y);
        }
    }
    // Personne ne convenait là où il était : il change d'endroit.
    let idle = script.stars >= 2 && snatch.next > 0.0 && snatch.errand().is_none();
    let moves = now(4.0) || idle && snatch.thief().is_none() && (now(14.0) || now(22.0));
    if moves && script.stars >= 2 {
        let at: Vec<Vec2> = crowd.iter().map(|tf| tf.translation.xz()).collect();
        let spot = near_a_pair(&at, &map);
        if let Some((p, a)) = spot {
            (player.1.0.x, player.1.0.z) = (p.x, p.y);
            let look = a - p;
            cam.yaw = (-look.x).atan2(-look.y);
        }
    }
    let closest = |list: &mut dyn Iterator<Item = Vec2>| {
        list.min_by(|a, b| a.distance(me).total_cmp(&b.distance(me)))
    };
    // Où aller, à quelle distance on s'arrête, et faut-il courir ?
    let place = |e: Entity| people.get(e).ok().map(|tf| tf.translation.xz());
    let goal = match script.stars {
        0 => closest(
            &mut birds
                .iter()
                .filter(|b| b.translation.y < 0.5)
                .map(|b| b.translation.xz()),
        )
        .map(|p| (p, 0.3, false)),
        1 => closest(&mut dogs.iter().map(|d| d.translation.xz())).map(|p| (p, 1.3, true)),
        n => snatch
            .thief()
            .and_then(place)
            .map(|p| (p, 0.8, true))
            .or_else(|| match snatch.errand()? {
                (Some(bag), _) => Some((bag, 0.4, true)),
                (None, victim) if n == 2 => place(victim).map(|p| (p, 1.4, true)),
                _ => None,
            }),
    };
    if let Some((at, stop, run)) = goal {
        let to = at - me;
        // Trop loin pour y aller à pied sans se prendre un arbre : on l'en approche.
        if now(GO - 2.0) && script.stars < 2 && to.length() > 9.0 {
            let near = at - to.normalize_or(Vec2::X) * 8.0;
            (player.1.0.x, player.1.0.z) = (near.x, near.y);
        }
        let turn = (-to.x).atan2(-to.y);
        // Arrivé, on regarde de côté : il cacherait le chien.
        let aside = if script.stars == 1 && to.length() < stop + 0.4 {
            1.4
        } else {
            0.0
        };
        cam.yaw = ease_angle(cam.yaw, turn + aside, 6.0, time.delta_secs());
        cam.pitch = 0.12;
        if t > GO && to.length() > stop && !action.pose.incapacitated() {
            axes.movement = Vec2::Y;
            if run {
                keys.press(Action::Sprint);
            }
        }
        if to.length() < 2.4 && t > GO && (t * 1.5).fract() < 0.4 {
            keys.press(Action::Interact);
        }
    }
    if t as u32 != before.unwrap_or(-1.0) as u32 {
        info!(
            "RUE {:2} s : {} pigeons (haut max {:.1} m), {} chiens, arraché : {}, but à {:.1} m, fil : {:?}",
            t as u32,
            birds.iter().count(),
            birds.iter().map(|b| b.translation.y).fold(0.0, f32::max),
            dogs.iter().count(),
            snatch.status(),
            goal.map_or(-1.0, |g| g.0.distance(me)),
            feed.latest(),
        );
    }
}

pub(super) const BIKE_LENGTH: f32 = 30.0;

/// `bike:N` : près d'un deux-roues garé, le joueur monte, suit la rue, puis descend. N = 0 : un
/// vélo ; 1 : un scooter ; 2 : un scooter lancé droit devant, jusqu'au choc.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
pub(super) fn bike(
    (script, map): (Res<Script>, Res<MapData>),
    mut keys: ResMut<ButtonInput<Action>>,
    mut axes: ResMut<Axes>,
    mut cam: ResMut<OrbitCamera>,
    riding: Res<Riding>,
    mut player: Single<(&Transform, &mut Position, &Health), With<Player>>,
    pieces: Query<&Loose, Without<Player>>,
    mut last: Local<Option<f32>>,
) {
    if script.name != "bike" || !script.ready {
        return;
    }
    let t = script.t - SETUP;
    let before = last.replace(t);
    let now = |at: f32| t >= at && before.is_none_or(|b| b < at);
    keys.release(Action::Interact);
    let me = player.0.translation.xz();
    let kind = if script.stars == 0 {
        PieceKind::Bicycle
    } else {
        PieceKind::Scooter
    };
    if now(0.0) {
        let parked = pieces
            .iter()
            .filter(|p| p.kind() == kind && p.standing())
            .min_by(|a, b| {
                let d = |p: &Loose| p.home().xz().distance(me);
                d(a).total_cmp(&d(b))
            });
        if let Some(p) = parked {
            let at = p.home().xz() - p.heading() * 1.6;
            (player.1.0.x, player.1.0.z) = (at.x, at.y);
            cam.yaw = (-p.heading().x).atan2(-p.heading().y) + 0.7;
            cam.pitch = 0.15;
        }
    }
    if now(2.5) || now(26.0) {
        keys.press(Action::Interact);
    }
    if let Some(ride) = riding.0
        && t < 24.0
    {
        let ahead = ride.motion.forward();
        let aim = me + ahead * (5.0 + ride.motion.speed * 0.7);
        let road = crate::vehicle::nearest_road_point(&map.roads, aim.into(), &|_| true);
        let to = road.map_or(ahead, |(p, _)| Vec2::from(p) - me);
        // Positif : à droite.
        let off = ahead.perp().dot(to.normalize_or(ahead));
        let steer = if script.stars == 2 {
            0.0
        } else {
            (off * 2.5).clamp(-1.0, 1.0)
        };
        axes.movement = Vec2::new(steer, if script.stars == 1 { 0.6 } else { 0.9 });
    }
    if t as u32 != before.unwrap_or(-1.0) as u32 {
        info!(
            "BIKE {:2} s : {:?}, {:.1} m/s, penche {:.2}, pv {:.0}",
            t as u32,
            riding.0.map(|r| r.kind),
            riding.0.map_or(0.0, |r| r.motion.speed),
            riding.0.map_or(0.0, |r| r.motion.lean),
            player.2.hp,
        );
    }
}

pub(super) const TALK_LENGTH: f32 = 46.0;

/// `talk:N` : aborde un passant après l'autre. N = 0 : il les salue ; 1 : il les provoque jusqu'à
/// la bagarre, et se défend ; 2 : il les salue, déjà redouté ; 3 : déjà célèbre.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
pub(super) fn talk(
    (script, speech): (Res<Script>, Res<Speech>),
    mut keys: ResMut<ButtonInput<Action>>,
    mut cam: ResMut<OrbitCamera>,
    mut gear: ResMut<Gear>,
    mut player: Single<(&Transform, &mut Position, &Health), With<Player>>,
    walkers: Query<(Entity, &Transform, &Health, Has<Brawler>), Without<Player>>,
    mut met: Local<Vec<Entity>>,
    mut last: Local<Option<f32>>,
) {
    if script.name != "talk" || !script.ready {
        return;
    }
    let t = script.t - SETUP;
    let before = last.replace(t);
    let every = |secs: f32| (t / secs) as u32 != (before.unwrap_or(-1.0) / secs) as u32;
    for key in [Action::Greet, Action::Taunt, Action::Melee] {
        keys.release(key);
    }
    if before.is_none() {
        gear.manners = if script.stars == 2 { -80 } else { 0 };
        gear.views = if script.stars == 3 { 90_000 } else { 0 };
    }
    let me = player.0.translation.xz();
    let foe = walkers.iter().find(|w| w.3);
    if let Some((_, tf, ..)) = foe {
        let to = tf.translation.xz() - me;
        cam.yaw = (-to.x).atan2(-to.y);
        if to.length() < 1.6 && every(0.8) {
            keys.press(Action::Melee);
        }
    } else if t > 6.0 && every(5.0) {
        // Le passant suivant.
        let next = walkers
            .iter()
            .filter(|(e, _, hp, _)| hp.hp > 0.0 && !met.contains(e))
            .min_by(|a, b| {
                let d = |tf: &Transform| tf.translation.xz().distance(me);
                d(a.1).total_cmp(&d(b.1))
            });
        met.extend(next.map(|n| n.0));
    } else if t > 6.0
        && let Some((_, tf, ..)) = met.last().and_then(|e| walkers.get(*e).ok())
    {
        if t % 5.0 < 0.8 {
            // Abordé de face, un peu de côté pour qu'on voie son visage.
            let ahead = (tf.rotation * Vec3::NEG_Z).xz().normalize_or(Vec2::X);
            let at = tf.translation.xz() + ahead * 2.2 + ahead.perp() * 0.5;
            (player.1.0.x, player.1.0.z) = (at.x, at.y);
        } else if before.is_some_and(|b| b % 5.0 < 0.8) {
            keys.press(if script.stars == 1 {
                Action::Taunt
            } else {
                Action::Greet
            });
        }
        let to = tf.translation.xz() - me;
        if to.length() > 0.5 {
            (cam.yaw, cam.pitch) = ((-to.x).atan2(-to.y), 0.1);
        }
    }
    if every(1.0) {
        info!(
            "PAROLE {:2} s : {:?}, bagarre {}, pv {:.0}, conduite {}",
            t as u32,
            speech.shown().map(|l| l.text).collect::<Vec<_>>(),
            foe.is_some(),
            player.2.hp,
            gear.manners,
        );
    }
}

pub(super) const BEAT_LENGTH: f32 = 46.0;

/// `beat:N` : deux agents en ronde passent devant le joueur. N = 0 : il les regarde faire ; 1 : il
/// sort une arme et la garde ; 2 : il la sort puis la range ; 3 : un voleur à l'arraché passe devant
/// eux ; 4 : il frappe l'un d'eux ; 5 : comme 1, puis il se retrouve à 60 m de ses poursuivants.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
pub(super) fn beat(
    (script, wanted, speech, map): (Res<Script>, Res<WantedLevel>, Res<Speech>, Res<MapData>),
    mut keys: ResMut<ButtonInput<Action>>,
    mut cam: ResMut<OrbitCamera>,
    (mut gear, mut equipped): (ResMut<Gear>, ResMut<Equipped>),
    (mut beats, mut snatch): (ResMut<Beats>, ResMut<Snatch>),
    mut player: Single<(&Transform, &mut Position), With<Player>>,
    officers: Query<&Transform, (With<OnBeat>, Without<Player>)>,
    people: Query<&Transform, (With<Ped>, Without<Player>)>,
    named: Query<(&Name, &Transform), Without<Player>>,
    (mut last, mut hunted): (Local<Option<f32>>, Local<f32>),
) {
    if script.name != "beat" || !script.ready {
        return;
    }
    let t = script.t - SETUP;
    let before = last.replace(t);
    let now = |at: f32| t >= at && before.is_none_or(|b| b < at);
    let every = |secs: f32| (t / secs) as u32 != (before.unwrap_or(-1.0) / secs) as u32;
    keys.release(Action::Melee);
    let me = player.0.translation.xz();
    let theft = script.stars == 3;
    if now(0.0) && !theft {
        (beats.next, beats.near) = (0.0, Some(me + Vec2::new(6.0, 6.0)));
    }
    let thief = snatch.thief().and_then(|e| people.get(e).ok());
    if theft && t > 4.0 && every(8.0) && thief.is_none() && officers.is_empty() {
        let at: Vec<Vec2> = people.iter().map(|tf| tf.translation.xz()).collect();
        if let Some((p, a)) = near_a_pair(&at, &map) {
            (player.1.0.x, player.1.0.z) = (p.x, p.y);
            cam.yaw = (p.x - a.x).atan2(p.y - a.y);
        }
        snatch.next = 2.0;
    }
    if let Some(tf) = thief
        && officers.is_empty()
    {
        let ahead = (tf.rotation * Vec3::NEG_Z).xz().normalize_or(Vec2::X);
        (beats.next, beats.near) = (0.0, Some(tf.translation.xz() + ahead * 7.0));
    }
    let nearest = officers.iter().min_by(|a, b| {
        let d = |tf: &Transform| tf.translation.xz().distance(me);
        d(a).total_cmp(&d(b))
    });
    if let Some(tf) = nearest {
        let at = tf.translation.xz();
        let ahead = (tf.rotation * Vec3::NEG_Z).xz().normalize_or(Vec2::X);
        let gap = if script.stars == 4 && t > 10.0 {
            0.9
        } else {
            7.0
        };
        // Devant eux, un peu de côté : ils viennent vers lui. Une poursuite se regarde de loin.
        let follow = if theft {
            every(4.0) && me.distance(at) > 25.0
        } else {
            every(6.0) && me.distance(at) > gap + 5.0 || now(4.0) || gap < 1.0 && now(10.5)
        };
        if follow {
            let p = at + ahead * gap + ahead.perp() * (gap * 0.3);
            (player.1.0.x, player.1.0.z) = (p.x, p.y);
        }
        let to = at - me;
        if to.length() > 0.3 {
            (cam.yaw, cam.pitch) = ((-to.x).atan2(-to.y), 0.12);
        }
        if script.stars == 4 && t > 11.0 && wanted.stars == 0 && every(1.0) {
            keys.press(Action::Melee);
        }
    }
    if matches!(script.stars, 1 | 2 | 5) && now(10.0) {
        (gear.arms, gear.ammo[0]) = (gear.arms | 1, 60);
        equipped.0 = Some(0);
    }
    if script.stars == 2 && now(12.5) {
        equipped.0 = None;
    }
    // Il s'éloigne d'un coup de ceux qui le poursuivent : ils doivent venir le chercher.
    let chaser = named
        .iter()
        .filter(|(n, _)| n.as_str() == "Agent de police")
        .map(|(_, tf)| tf.translation.xz().distance(me))
        .min_by(f32::total_cmp);
    if script.stars == 5 && wanted.stars > 0 {
        let was = *hunted;
        *hunted += t - before.unwrap_or(t);
        if was < 4.0 && *hunted >= 4.0 {
            let far = (0..16)
                .map(|i| me + Vec2::from_angle(std::f32::consts::TAU * i as f32 / 16.0) * 60.0)
                .find(|p| crate::map::is_playable(&map, (*p).into(), 1.0));
            if let Some(p) = far {
                (player.1.0.x, player.1.0.z) = (p.x, p.y);
            }
        }
    }
    if every(1.0) {
        info!(
            "RONDE {:2} s : {} agents ({}), le plus proche à {:.1} m, poursuivant à {:.1} m, recherche {}, arraché : {}, {:?}",
            t as u32,
            officers.iter().count(),
            beats.last,
            nearest.map_or(-1.0, |tf| tf.translation.xz().distance(me)),
            chaser.unwrap_or(-1.0),
            wanted.stars,
            snatch.status(),
            speech.shown().map(|l| l.text).collect::<Vec<_>>(),
        );
    }
}

/// `scuffle:N` : deux passants en viennent aux mains. N = 0 : il regarde jusqu'au bout ; 1 : il les
/// sépare ; 2 : deux agents en ronde les séparent ; 3 : il les sépare et l'un s'en prend à lui.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
pub(super) fn scuffle(
    (script, wanted, speech, map): (Res<Script>, Res<WantedLevel>, Res<Speech>, Res<MapData>),
    mut keys: ResMut<ButtonInput<Action>>,
    mut cam: ResMut<OrbitCamera>,
    (mut scuffle, mut beats, gear, feed): (ResMut<Scuffle>, ResMut<Beats>, Res<Gear>, Res<Feed>),
    mut player: Single<(&Transform, &mut Position), With<Player>>,
    officers: Query<(), With<OnBeat>>,
    people: Query<&Transform, (With<Ped>, Without<Player>)>,
    mut last: Local<Option<f32>>,
) {
    if script.name != "scuffle" || !script.ready {
        return;
    }
    let t = script.t - SETUP;
    let before = last.replace(t);
    let now = |at: f32| t >= at && before.is_none_or(|b| b < at);
    let every = |secs: f32| (t / secs) as u32 != (before.unwrap_or(-1.0) / secs) as u32;
    keys.release(Action::Interact);
    let me = player.0.translation.xz();
    let idle = !scuffle.running();
    let parts = matches!(script.stars, 1 | 3);
    // Pas encore de scène : il se rapproche d'un groupe de passants.
    let settled = script.stars == 3 && gear.manners != 0; // il attend l'autre de pied ferme
    if idle && !settled && t > 3.0 && t < 25.0 && every(6.0) {
        let at: Vec<Vec2> = people.iter().map(|tf| tf.translation.xz()).collect();
        if let Some((p, a)) = near_a_pair(&at, &map) {
            (player.1.0.x, player.1.0.z) = (p.x, p.y);
            cam.yaw = (p.x - a.x).atan2(p.y - a.y);
        }
        scuffle.next = 2.0;
    }
    let place = |e: Entity| people.get(e).ok().map(|tf| tf.translation.xz());
    if let Some((a, b)) = scuffle
        .cast()
        .and_then(|[a, b]| Some((place(a)?, place(b)?)))
    {
        let middle = (a + b) / 2.0;
        let away = (me - middle).normalize_or(Vec2::X);
        let gap = if parts && scuffle.fighters().is_some() {
            1.3
        } else {
            4.5
        };
        let p = middle + away * gap;
        if (me.distance(p) > 1.0 || gap < 2.0)
            && every(1.0)
            && crate::map::is_playable(&map, p.into(), 0.4)
        {
            (player.1.0.x, player.1.0.z) = (p.x, p.y);
        }
        let to = middle - me;
        (cam.yaw, cam.pitch) = ((-to.x).atan2(-to.y), 0.12);
        if parts && scuffle.fighters().is_some() && every(2.5) && !now(0.0) {
            keys.press(Action::Interact);
            if script.stars == 3 {
                scuffle.provoke();
            }
        }
        if script.stars == 2 && scuffle.fighters().is_some() && officers.is_empty() {
            (beats.next, beats.near) = (0.0, Some(middle + away.perp() * 14.0));
        }
    }
    if every(1.0) {
        info!(
            "BAGARRE {:2} s : {}, {} agents, recherche {}, conduite {}, {:?}, fil : {:?}",
            t as u32,
            scuffle.status(),
            officers.iter().count(),
            wanted.stars,
            gear.manners,
            speech.shown().map(|l| l.text).collect::<Vec<_>>(),
            feed.latest().unwrap_or(""),
        );
    }
}
