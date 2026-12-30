//! La ville qui vit sur place (hors plan, 28/12/2026) : clients assis aux terrasses, gens sur les
//! bancs, petits groupes qui discutent sur les places.
//!
//! La carte dit où sont les chaises, les bancs et les points de rencontre (`map::Haunts`).
//! `spots` en tire une fois pour toutes qui peut venir où. Ensuite `fill_haunts` remplit les
//! places proches du joueur, hors de sa vue ou assez loin, selon l'heure et le temps qu'il fait.
//!
//! Ces gens sont des piétons comme les autres : ils fuient, lèvent les mains, se font renverser.
//! Ils comptent dans le maximum de la foule (`PEDS_MAX`) : il n'y a jamais plus de corps à
//! animer qu'avant.

use std::collections::HashMap;

use bevy::prelude::*;

use super::{Act, CrowdAssets, InTown, Look, Ped, RigFactory, SpawnTimer, State, WalkMap};
use super::{LOOKS, SPAWN_TICK, UMBRELLA_SHARE, ped_center, spawn_ped, yaw_of};
use crate::core::{GameRng, TimeOfDay};
use crate::map::Haunts;
use crate::traffic::density::Motion;
use crate::world::Weather;

// --- Réglages -------------------------------------------------------------------------------

/// Jamais plus de monde installé que ça à la fois.
pub(super) const HAUNT_MAX: usize = 18;
/// Une place se remplit à moins de cette distance (m) du centre de la foule, et seulement hors
/// de vue ou à plus de `POP_DIST` m du joueur (une personne assise y fait 16 pixels en 1080p).
const HAUNT_DIST: f32 = 95.0;
const POP_DIST: f32 = 75.0;
/// Nouveaux venus par passage (un passage toutes les `SPAWN_TICK` secondes).
const PER_TICK: usize = 2;
/// Le joueur a sauté d'un endroit à l'autre (m par passage) : tout se remplit d'un coup.
const JUMP: f32 = 40.0;
/// Au-delà de cette pluie, plus personne ne reste dehors sans marcher ; chances par passage de se
/// lever.
const RAIN_LEAVE: f32 = 0.15;
const LEAVE_CHANCE: f32 = 0.12;
/// Une personne assise est un peu en avant du milieu de son siège (m) : son bassin est au milieu.
const SIT_AHEAD: f32 = 0.11;
/// Deux personnes sur un banc : écart de chacune au milieu (m).
const BENCH_SIDE: f32 = 0.42;
/// Part des tables où l'on est deux, et des bancs partagés.
const TABLE_PAIR: f32 = 0.62;
const BENCH_PAIR: f32 = 0.4;
/// Sur une place : part des gens seuls au téléphone, puis des groupes de trois ; le reste va par
/// deux.
const ALONE: f32 = 0.25;
const TRIO: f32 = 0.3;
/// Distance de chacun au milieu de son groupe (m), à deux et à trois.
const CIRCLE: (f32, f32) = (0.48, 0.62);

// --- Règles, sans ECS -----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Terrace,
    Bench,
    Square,
}

/// Une place que quelqu'un peut prendre.
#[derive(Debug, Clone, Copy)]
struct Spot {
    kind: Kind,
    at: Vec2,
    /// Direction du regard.
    face: Vec2,
    act: Act,
    /// Occupée quand l'affluence (`busy`) dépasse ce nombre. Le même pour tout un groupe.
    keen: f32,
}

/// Nombre pseudo-aléatoire stable dans [0, 1) pour une position et un sel.
fn dice(at: Vec2, salt: u32) -> f32 {
    let mut h = at.x.to_bits() ^ at.y.to_bits().rotate_left(16) ^ salt.wrapping_mul(0x9E37_79B9);
    h = (h ^ (h >> 16)).wrapping_mul(0x85EB_CA6B);
    h = (h ^ (h >> 13)).wrapping_mul(0xC2B2_AE35);
    ((h ^ (h >> 16)) % 10_000) as f32 / 10_000.0
}

/// Affluence de 0 à 1 selon l'heure et la pluie.
fn busy(kind: Kind, hours: f32, rain: f32) -> f32 {
    if rain > RAIN_LEAVE {
        return 0.0;
    }
    let day: [(f32, f32); 6] = match kind {
        Kind::Terrace => [
            (0.0, 0.25),
            (1.0, 0.0),
            (8.0, 0.35),
            (11.5, 0.8),
            (15.0, 0.55),
            (18.0, 0.9),
        ],
        Kind::Bench => [
            (0.0, 0.05),
            (1.0, 0.0),
            (7.0, 0.2),
            (10.0, 0.55),
            (20.0, 0.3),
            (23.0, 0.1),
        ],
        Kind::Square => [
            (0.0, 0.2),
            (2.0, 0.04),
            (7.0, 0.25),
            (10.0, 0.6),
            (20.0, 0.5),
            (23.0, 0.3),
        ],
    };
    day.iter()
        .rev()
        .find(|(from, _)| hours >= *from)
        .map_or(0.0, |(_, share)| *share)
}

/// Toutes les places de la ville.
fn spots(haunts: &Haunts) -> Vec<Spot> {
    let mut out = Vec::new();
    let mut sit = |kind: Kind, seat: Vec2, face: Vec2, keen: f32| {
        out.push(Spot {
            kind,
            at: seat + face * SIT_AHEAD,
            face,
            act: Act::Sit,
            keen,
        });
    };
    for table in &haunts.tables {
        let at = table[0][0];
        let keen = dice(at, 1);
        let pair = dice(at, 2) < TABLE_PAIR;
        let first = usize::from(dice(at, 3) < 0.5);
        for (k, [seat, face]) in table.iter().enumerate() {
            if pair || k == first {
                sit(Kind::Terrace, *seat, *face, keen);
            }
        }
    }
    for &[at, face] in &haunts.benches {
        let keen = dice(at, 1);
        let side = face.perp() * BENCH_SIDE;
        if dice(at, 2) < BENCH_PAIR {
            sit(Kind::Bench, at + side, face, keen);
            sit(Kind::Bench, at - side, face, keen);
        } else {
            let s = [-1.0, 0.0, 1.0][(dice(at, 3) * 3.0) as usize];
            sit(Kind::Bench, at + side * s, face, keen);
        }
    }
    for &[at, center] in &haunts.squares {
        let keen = dice(at, 1);
        let size = dice(at, 2);
        let mut stand = |at: Vec2, face: Vec2, act: Act| {
            out.push(Spot {
                kind: Kind::Square,
                at,
                face,
                act,
                keen,
            });
        };
        if size < ALONE {
            stand(at, center, Act::Phone);
            continue;
        }
        let (n, r) = if size < ALONE + TRIO {
            (3, CIRCLE.1)
        } else {
            (2, CIRCLE.0)
        };
        let turn = std::f32::consts::TAU * dice(at, 3);
        for k in 0..n {
            let out = Vec2::from_angle(turn + std::f32::consts::TAU * k as f32 / n as f32);
            // Un seul écoute quand ils sont trois.
            let act = if k == 2 { Act::Free } else { Act::Talk };
            stand(at + out * r, -out, act);
        }
    }
    out
}

// --- Systèmes -------------------------------------------------------------------------------

/// Installé quelque part (terrasse, banc, place). Retiré dès qu'il s'en va.
#[derive(Component)]
pub(super) struct Settled;

/// Qui tient quelle place, et ce qu'il faut savoir du joueur d'un passage à l'autre.
#[derive(Resource, Default)]
pub(super) struct Hosts {
    spots: Vec<Spot>,
    held: HashMap<usize, Entity>,
    motion: Motion,
    last: Option<Vec2>,
}

impl Hosts {
    /// Retour au menu : les gens s'en vont, et le quartier se remplit d'un coup à la reprise.
    pub(super) fn forget(&mut self) {
        self.held.clear();
        self.last = None;
        self.motion = Motion::default();
    }
}

/// Remplit et vide les places autour du joueur. Une place quittée n'est reprise que hors de vue.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
pub(super) fn fill_haunts(
    mut commands: Commands,
    timer: Res<SpawnTimer>,
    haunts: Option<Res<Haunts>>,
    mut people: RigFactory,
    crowd: Option<Res<CrowdAssets>>,
    town: InTown,
    walks: Option<Res<WalkMap>>,
    cam: Query<&Transform, crate::core::MainCamera>,
    (tod, weather): (Res<TimeOfDay>, Res<Weather>),
    (mut rng, alerts, busker): (
        ResMut<GameRng>,
        Res<super::Alerts>,
        Res<super::busker::Busker>,
    ),
    mut peds: Query<(&mut Ped, Has<super::witness::Caller>), With<Settled>>,
    mut state: ResMut<Hosts>,
) {
    let (Some(haunts), Some(crowd), Some(me), Some(walks)) = (haunts, crowd, town.pos(), walks)
    else {
        return;
    };
    if haunts.is_changed() {
        state.spots = spots(&haunts);
        info!("places où s'installer : {}", state.spots.len());
    }
    if !timer.0.just_finished() || town.indoors() {
        return;
    }
    let state = &mut *state;
    state.motion.update(me, SPAWN_TICK);
    let center = ped_center(me, state.motion.vel);
    let jumped = state.last.is_none_or(|p| p.distance(me) > JUMP);
    state.last = Some(me);
    let view = crate::traffic::camera_view(&cam, me, false);
    let unseen = |at: Vec2| !view.sees_ped(walks.walls(), at);
    let share = |s: &Spot| busy(s.kind, tod.hours, weather.rain);

    // Ceux qui sont partis libèrent leur place, la pluie fait lever les autres.
    let mut sitting = 0;
    state.held.retain(|&i, &mut e| {
        let Some(spot) = state.spots.get(i) else {
            return false;
        };
        let Ok((mut ped, caller)) = peds.get_mut(e) else {
            return !unseen(spot.at) && spot.at.distance(center) < HAUNT_DIST;
        };
        if !ped.posted() {
            commands.entity(e).remove::<Settled>();
            return true;
        }
        if spot.keen >= share(spot) {
            if unseen(spot.at) && !caller {
                commands.entity(e).despawn();
                return false;
            }
            if weather.rain > RAIN_LEAVE && rng.0.chance(LEAVE_CHANCE) {
                ped.state = State::Walk;
            }
        }
        // Après un saut, ceux de l'ancien quartier vont disparaître : ils ne comptent plus.
        sitting += usize::from(spot.at.distance(center) < super::DESPAWN_DIST);
        true
    });

    if cam.iter().any(|c| c.translation.y > super::CROWD_CEILING) {
        return;
    }
    // Le musicien et son public gardent leur coin de place.
    let stage = busker.place().map(|(at, _)| at);
    let mut free: Vec<(f32, usize)> = state
        .spots
        .iter()
        .enumerate()
        .filter(|(i, s)| {
            s.at.distance(center) < HAUNT_DIST
                && s.keen < share(s)
                && !state.held.contains_key(i)
                && stage.is_none_or(|p| p.distance(s.at) > super::busker::ROOM)
                && (jumped || s.at.distance(me) > POP_DIST || unseen(s.at))
                && alerts.around(s.at, super::SAFE_MARGIN).is_none()
        })
        .map(|(i, s)| (s.at.distance(me), i))
        .collect();
    free.sort_by(|a, b| a.0.total_cmp(&b.0));
    let room = HAUNT_MAX.saturating_sub(sitting);
    let count = if jumped { room } else { room.min(PER_TICK) };
    for &(_, i) in free.iter().take(count) {
        let spot = state.spots[i];
        let idle = State::Idle {
            left: f32::INFINITY,
            act: spot.act,
            face: None,
        };
        let mut ped = Ped::new(idle, spot.at, yaw_of(spot.face));
        ped.umbrella = dice(spot.at, 5) < UMBRELLA_SHARE;
        let look = (dice(spot.at, 6) * LOOKS as f32) as u64;
        let look = (Look::civilian(look), look);
        let name = "Installé dans la rue";
        let e = spawn_ped(&mut commands, &mut people, &crowd, look, name, ped);
        commands.entity(e).insert(Settled);
        state.held.insert(i, e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn town() -> Haunts {
        let at = |k: i32| Vec2::new(k as f32 * 13.7, (k * k % 101) as f32);
        Haunts {
            tables: (0..200)
                .map(|k| [[at(k), Vec2::Y], [at(k) + Vec2::new(0.0, 1.1), Vec2::NEG_Y]])
                .collect(),
            benches: (0..200).map(|k| [at(k), Vec2::X]).collect(),
            squares: (0..200).map(|k| [at(k), Vec2::X]).collect(),
        }
    }

    #[test]
    fn a_table_seats_one_or_two_facing_it() {
        let all = spots(&town());
        let seated: Vec<&Spot> = all.iter().filter(|s| s.kind == Kind::Terrace).collect();
        assert!((250..=400).contains(&seated.len()), "{}", seated.len());
        assert!(seated.iter().all(|s| s.act == Act::Sit));
        // Vers la table : celui du bas regarde vers +y, l'autre vers -y.
        assert!(seated.iter().any(|s| s.face == Vec2::Y));
        assert!(seated.iter().any(|s| s.face == Vec2::NEG_Y));
    }

    #[test]
    fn people_on_a_square_look_at_each_other() {
        let all = spots(&town());
        let people: Vec<Spot> = all.into_iter().filter(|s| s.kind == Kind::Square).collect();
        let mut sizes = [0; 4];
        for g in people.chunk_by(|a, b| a.keen == b.keen) {
            sizes[g.len()] += 1;
            if g.len() == 1 {
                continue;
            }
            let middle = g.iter().map(|s| s.at).sum::<Vec2>() / g.len() as f32;
            for s in g {
                let to = (middle - s.at).normalize_or_zero();
                assert!(to.dot(s.face) > 0.99, "{to} {}", s.face);
                assert!((0.4..0.7).contains(&s.at.distance(middle)));
            }
        }
        assert!(sizes[1] > 20 && sizes[2] > 40 && sizes[3] > 20, "{sizes:?}");
    }

    #[test]
    fn the_street_empties_at_night_and_in_the_rain() {
        for kind in [Kind::Terrace, Kind::Bench, Kind::Square] {
            assert!(busy(kind, 13.0, 0.0) > 0.5);
            assert!(busy(kind, 4.0, 0.0) < 0.1);
            assert_eq!(busy(kind, 13.0, 0.6), 0.0);
        }
        // Le soir, c'est en terrasse que ça se passe.
        assert!(busy(Kind::Terrace, 21.0, 0.0) > 2.0 * busy(Kind::Bench, 21.0, 0.0));
    }

    /// Sur la vraie carte : assez de places près d'une terrasse, personne dans un mur ni sur la
    /// chaussée.
    #[test]
    fn the_real_city_has_somewhere_to_sit() {
        let haunts = crate::map::haunts_of_the_real_map();
        let all = spots(&haunts);
        let of = |k: Kind| all.iter().filter(|s| s.kind == k).count();
        println!(
            "{} terrasse, {} banc, {} place",
            of(Kind::Terrace),
            of(Kind::Bench),
            of(Kind::Square)
        );
        assert!(of(Kind::Terrace) > 20);
        assert!(of(Kind::Bench) > 20);
        assert!(
            all.iter()
                .all(|s| s.at.is_finite() && s.face.is_normalized())
        );
    }

    /// Un coup de feu au milieu d'une terrasse : tout le monde se lève et s'en va, personne ne
    /// reste accroupi derrière sa table.
    #[test]
    fn a_shot_empties_the_terrace() {
        use super::super::*;
        let map = crate::map::test_map();
        let all = spots(&crate::map::haunts_of_the_real_map());
        let seats: Vec<&Spot> = all.iter().filter(|s| s.kind == Kind::Terrace).collect();
        let near = |at: Vec2| seats.iter().filter(move |s| s.at.distance(at) < 20.0);
        // La terrasse la plus entourée.
        let shot = seats
            .iter()
            .max_by_key(|s| near(s.at).count())
            .map(|s| s.at + Vec2::splat(0.5))
            .expect("une terrasse");
        let mut app = App::new();
        app.add_message::<GunShot>()
            .insert_resource(Time::<()>::default())
            .insert_resource(GameRng(mapgen::rng::XorShift64::new(3)))
            .insert_resource(TrafficLights::default())
            .insert_resource(sidewalk_map(&map.graph, &map))
            .init_resource::<Alerts>()
            .add_systems(Update, (hear_gunshots, feel_alerts, move_peds).chain());
        let peds: Vec<Entity> = near(shot)
            .map(|s| {
                let idle = State::Idle {
                    left: f32::INFINITY,
                    act: s.act,
                    face: None,
                };
                let tf = Transform::from_xyz(s.at.x, 0.0, s.at.y);
                let ped = Ped::new(idle, s.at, yaw_of(s.face));
                app.world_mut().spawn((tf, Health::full(PED_HP), ped)).id()
            })
            .collect();
        assert!(peds.len() > 8, "{} clients", peds.len());
        app.world_mut().write_message(GunShot {
            pos: Vec3::new(shot.x, 1.0, shot.y),
        });
        let mut crouched = 0;
        for _ in 0..60 * 9 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs_f32(1.0 / 60.0));
            app.update();
            crouched += peds
                .iter()
                .filter(|p| {
                    let ped = app.world().get::<Ped>(**p).expect("client");
                    matches!(ped.state, State::Cower { .. })
                })
                .count();
        }
        let left = peds
            .iter()
            .filter(|p| {
                let tf = app.world().get::<Transform>(**p).expect("client");
                tf.translation.xz().distance(shot) < 22.0
            })
            .count();
        println!(
            "{} clients, {left} encore là, {crouched} images accroupi",
            peds.len()
        );
        assert!(
            left <= peds.len() / 8,
            "{left} encore là sur {}",
            peds.len()
        );
    }
}
