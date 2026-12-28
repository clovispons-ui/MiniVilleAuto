//! Lot 2 : simulation, sans Bevy, de la vie autour du joueur sur la vraie carte, avec les mêmes
//! règles d'apparition et de disparition que le jeu (`Net::spawn_spot`, `Net::retire`,
//! `npc::ped_spawn_ok`, `npc::ped_leaves`…). Deux trajets :
//! - à pied, 6 minutes sur les trottoirs autour du point de départ ;
//! - au volant, à 50 km/h, sur la plus longue avenue ouverte au trafic.
//!
//! Le mouvement est simplifié : les voitures suivent leur voie (croisière, carrefours, feux,
//! voiture de devant) sans physique ; les passants suivent les trottoirs (pauses, discussions),
//! sans attendre aux feux ni fuir. Objectifs vérifiés :
//! - jamais plus de 6 piétons dans un rayon de 8 m (hors aérogare) ;
//! - au moins 3 voitures devant le joueur, à moins de 230 m, pendant 90 % du trajet en voiture ;
//! - aucune apparition ni disparition à l'écran.

use std::collections::HashSet;

use bevy::math::Vec2;
use mapgen::rng::XorShift64;

use super::density::{CROWD_RADIUS, Motion, Pieces, View, quiet_spot, spawn_center};
use super::rules::{JUNCTION_SPEED, follow_speed, must_stop, point_along, stop_speed};
use super::{
    JUNCTION_APPROACH, LEAD_MAX, LEAD_SECS, LOOK_AHEAD, Leg, Net, SPAWN_TICK, SPAWN_TRIES,
    TARGET_CARS, leg, pick_next,
};
use crate::core::{MapData, TrafficLights};
use crate::npc::rules::{length, path_from};
use crate::npc::walk::{WalkMap, turn_back};
use crate::npc::{self, CHAT_RANGE, CHAT_SHARE, PAIR_SHARE, PAUSE_RANGE, PAUSE_RATE, WALK_RANGE};

/// Pas de la simulation (s).
const DT: f32 = 0.1;
/// Vitesse du joueur au volant (m/s) : 50 km/h.
const DRIVE_SPEED: f32 = 50.0 / 3.6;
const WALK_SPEED: f32 = 1.4;
/// La caméra suit le joueur à cette distance (m), à pied et au volant.
const CAM_BACK_FOOT: f32 = 3.5;
const CAM_BACK_CAR: f32 = 6.0;
/// « Devant le joueur » : à moins de 230 m et de 52° de son cap (la moitié de l'écran).
const AHEAD_DIST: f32 = 230.0;
const AHEAD_ANGLE: f32 = 0.9;
/// Objectifs du lot 2.
const CROWD_MAX: usize = 6;
/// Le temps (s) que mettent des passants à se croiser à un carrefour.
const CROSSING_SECS: f32 = 3.0;
const AHEAD_MIN: usize = 3;
const AHEAD_SHARE: f32 = 0.9;
/// Longueur d'une voiture (m) et écart latéral où une voiture en gêne une autre.
const CAR_LEN: f32 = 4.6;
const CAR_SIDE: f32 = 1.6;
const ACCEL: f32 = 2.5;
const BRAKE: f32 = 7.0;

fn load() -> MapData {
    let text = std::fs::read_to_string(crate::city::map_file()).expect("map générée");
    MapData(serde_json::from_str(&text).expect("map lisible"))
}

fn path_len(p: &[Vec2]) -> f32 {
    p.windows(2).map(|w| w[0].distance(w[1])).sum()
}

// --- Voitures -------------------------------------------------------------------------------

struct Car {
    cur: Leg,
    next: Option<Leg>,
    /// Distance parcourue sur `cur.path` (m).
    s: f32,
    speed: f32,
    blocked: f32,
    pos: Vec2,
    dir: Vec2,
}

struct Traffic<'a> {
    map: &'a MapData,
    net: Net,
    cars: Vec<Car>,
    lights: TrafficLights,
    clock: f32,
    motion: Motion,
}

/// Ce que la simulation a vu : apparitions et disparitions à l'écran, voitures devant.
#[derive(Default, Debug)]
struct Report {
    spawned_cars: usize,
    retired_cars: usize,
    spawned_peds: usize,
    retired_peds: usize,
    seen_events: Vec<String>,
    ahead_ok: usize,
    ahead_steps: usize,
    crowd_max: usize,
    /// La plus longue durée (s) passée au-dessus de `CROWD_MAX`.
    crowd_secs: f32,
    goals: (usize, usize),
}

impl<'a> Traffic<'a> {
    fn new(map: &'a MapData) -> Self {
        Self {
            map,
            net: Net::new(&map.graph, map),
            cars: Vec::new(),
            lights: TrafficLights::default(),
            clock: 0.0,
            motion: Motion::default(),
        }
    }

    /// Même décision que `manage_traffic`, toutes les `SPAWN_TICK` secondes.
    fn manage(&mut self, me: Vec2, view: &View, rng: &mut XorShift64, report: &mut Report) {
        let vel = self.motion.update(me, SPAWN_TICK);
        let center = spawn_center(me, vel, LEAD_SECS, LEAD_MAX);
        let before = self.cars.len();
        let net = &self.net;
        let mut kept = Vec::with_capacity(before);
        for car in self.cars.drain(..) {
            if net.retire(view, center, car.pos, car.dir, car.blocked) {
                if view.sees_car(&net.walls, car.pos, car.dir) {
                    report
                        .seen_events
                        .push(format!("voiture retirée à l'écran en {}", car.pos));
                }
                report.retired_cars += 1;
            } else {
                kept.push(car);
            }
        }
        self.cars = kept;
        if self.cars.len() >= TARGET_CARS {
            return;
        }
        let graph = &self.map.graph;
        let pieces = net.pieces(graph, center);
        let mut taken: Vec<Vec2> = self.cars.iter().map(|c| c.pos).collect();
        taken.push(me);
        for _ in 0..SPAWN_TRIES {
            let rolls = [rng.next_f32(), rng.next_f32()];
            let Some((first, pos, dir)) = net.spawn_spot(graph, &pieces, me, view, rolls, &taken)
            else {
                continue;
            };
            if !crate::map::is_playable(self.map, pos.into(), 4.0) {
                continue;
            }
            if view.sees_car(&net.walls, pos, dir) {
                report
                    .seen_events
                    .push(format!("voiture apparue à l'écran en {pos}"));
            }
            let next = pick_next(graph, net, &first, rng.next_f32(), false);
            let s = closest_along(&first.path, pos);
            self.cars.push(Car {
                cur: first,
                next,
                s,
                speed: 0.0,
                blocked: 0.0,
                pos,
                dir,
            });
            report.spawned_cars += 1;
            return;
        }
    }

    /// Un pas de conduite pour toutes les voitures (mêmes plafonds que `drive_traffic`).
    fn drive(&mut self, rng: &mut XorShift64) {
        self.clock += DT;
        self.lights.time = self.clock;
        let snapshot: Vec<(Vec2, Vec2)> = self.cars.iter().map(|c| (c.pos, c.dir)).collect();
        let graph = &self.map.graph;
        for (i, car) in self.cars.iter_mut().enumerate() {
            let mut total = path_len(&car.cur.path);
            if total - car.s < 1.0
                && let Some(next) = car.next.take()
            {
                car.cur = next;
                car.next = pick_next(graph, &self.net, &car.cur, rng.next_f32(), false);
                car.s = 0.0;
                total = path_len(&car.cur.path);
            }
            let left = (total - car.s).max(0.0);
            let mut cap = car.cur.cruise;
            let arrive = car.cur.arrive;
            let gate = car.next.as_ref().and_then(|n| n.gate);
            let signaled = gate.is_some();
            if left < JUNCTION_APPROACH && self.net.arms[arrive as usize].len() >= 3 && !signaled {
                cap = cap.min(JUNCTION_SPEED);
            }
            if let Some((node, group)) = gate {
                let phase = self.lights.phase(node, group);
                let to_line = left - self.net.stops[arrive as usize];
                if must_stop(phase, to_line, car.speed) {
                    cap = cap.min(stop_speed(to_line));
                }
            }
            if car.next.is_none() {
                cap = cap.min(stop_speed(left - 2.0));
            }
            let ahead = snapshot
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .filter_map(|(_, (p, _))| {
                    let to = *p - car.pos;
                    let along = to.dot(car.dir);
                    let side = to.perp_dot(car.dir).abs();
                    (along > 0.0 && along < LOOK_AHEAD + CAR_LEN && side < CAR_SIDE)
                        .then_some(along)
                })
                .fold(f32::INFINITY, f32::min);
            if ahead.is_finite() {
                cap = cap.min(follow_speed(ahead - CAR_LEN + 1.0));
            }
            car.speed = if cap > car.speed {
                (car.speed + ACCEL * DT).min(cap)
            } else {
                (car.speed - BRAKE * DT).max(cap.max(0.0))
            };
            car.blocked = if car.speed < 0.3 {
                car.blocked + DT
            } else {
                0.0
            };
            car.s = (car.s + car.speed * DT).min(total);
            if let Some((p, d)) = point_along(&car.cur.path, car.s) {
                car.pos = p;
                car.dir = d;
            }
        }
    }

    fn ahead_of(&self, me: Vec2, heading: Vec2) -> usize {
        self.cars
            .iter()
            .filter(|c| {
                let to = c.pos - me;
                to.length() < AHEAD_DIST && heading.angle_to(to).abs() < AHEAD_ANGLE
            })
            .count()
    }
}

/// Distance, le long de `path`, du point le plus proche de `pos`.
fn closest_along(path: &[Vec2], pos: Vec2) -> f32 {
    let mut total = 0.0;
    let mut best = (f32::INFINITY, 0.0);
    for w in path.windows(2) {
        let p = super::rules::closest(w[0], w[1], pos);
        if p.distance(pos) < best.0 {
            best = (p.distance(pos), total + w[0].distance(p));
        }
        total += w[0].distance(w[1]);
    }
    best.1
}

// --- Piétons --------------------------------------------------------------------------------

struct Walker {
    at: Vec2,
    path: Vec<Vec2>,
    idx: usize,
    seg: usize,
    speed: f32,
    idle: f32,
}

impl Walker {
    /// Avance de `dist` mètres ; au bout du trajet, prend un trottoir voisin ou fait demi-tour.
    fn step(&mut self, walks: &WalkMap, dist: f32, people: &[Vec2], rng: &mut XorShift64) -> Vec2 {
        let mut left = dist;
        let mut dir = Vec2::ZERO;
        for _ in 0..8 {
            while let Some(&target) = self.path.get(self.idx) {
                let to = target - self.at;
                let d = to.length();
                if d > left {
                    dir = to / d;
                    self.at += dir * left;
                    return dir;
                }
                dir = to.normalize_or(dir);
                self.at = target;
                self.idx += 1;
                left -= d;
            }
            let from = (self.seg != usize::MAX).then_some(self.seg);
            if let Some((seg, path)) = walks.next(self.at, from, None, people, rng) {
                (self.seg, self.path, self.idx) = (seg, path, 1);
            } else if self.path.len() >= 2 {
                self.path = turn_back(&self.path, self.path.len() - 1, self.at);
                self.idx = 1;
            } else {
                break;
            }
        }
        dir
    }
}

struct Crowd {
    walks: WalkMap,
    peds: Vec<Walker>,
    motion: Motion,
    goal: usize,
}

impl Crowd {
    fn new(map: &MapData) -> Self {
        Self {
            walks: npc::sidewalk_map(&map.graph, map),
            peds: Vec::new(),
            motion: Motion::default(),
            goal: 0,
        }
    }

    /// Même décision que `npc::manage_peds`, toutes les `npc::SPAWN_TICK` secondes.
    fn manage(&mut self, me: Vec2, view: &View, rng: &mut XorShift64, report: &mut Report) {
        let vel = self.motion.update(me, npc::SPAWN_TICK);
        self.goal = npc::ped_goal(&self.walks, me);
        report.goals.0 = report.goals.0.min(self.goal);
        report.goals.1 = report.goals.1.max(self.goal);
        let center = npc::ped_center(me, vel);
        let walls = self.walks.walls();
        let mut excess = self
            .peds
            .len()
            .saturating_sub(self.goal + npc::EXCESS_SLACK);
        let everyone: Vec<Vec2> = self.peds.iter().map(|p| p.at).collect();
        let mut thinned = false;
        let mut kept = Vec::with_capacity(self.peds.len());
        for p in self.peds.drain(..) {
            let unseen = !view.sees_ped(walls, p.at);
            let far = npc::ped_leaves(center, p.at, unseen);
            let extra = excess > 0 && unseen && p.at.distance(me) > npc::SPAWN_MIN;
            let thin = !thinned && npc::ped_thins_out(me, p.at, unseen, &everyone);
            if far || extra || thin {
                excess = excess.saturating_sub(usize::from(extra && !far));
                thinned |= thin && !far && !extra;
                if !unseen {
                    report
                        .seen_events
                        .push(format!("piéton retiré à l'écran en {}", p.at));
                }
                report.retired_peds += 1;
            } else {
                kept.push(p);
            }
        }
        self.peds = kept;
        if self.peds.len() + 2 > self.goal {
            return;
        }
        let spots: Vec<Vec2> = self.peds.iter().map(|p| p.at).collect();
        let pieces: Pieces = npc::ped_pieces(&self.walks, center);
        for _ in 0..10 {
            let Some((seg, along)) = pieces.pick(rng.next_f32()) else {
                return;
            };
            let Some((pos, _)) = point_along(&self.walks.segs[seg], along) else {
                continue;
            };
            if !npc::ped_spawn_ok(view, &self.walks, me, &spots, pos) {
                continue;
            }
            if view.sees_ped(walls, pos) {
                report
                    .seen_events
                    .push(format!("piéton apparu à l'écran en {pos}"));
            }
            report.spawned_peds += self.spawn_group(seg, along, rng);
            return;
        }
    }

    /// Comme `npc::spawn_group` : une personne seule, deux qui marchent ou deux qui discutent.
    fn spawn_group(&mut self, seg: usize, along: f32, rng: &mut XorShift64) -> usize {
        let path = path_from(&self.walks.segs[seg], along, rng.chance(0.5));
        let Some((&start, &second)) = path.first().zip(path.get(1)) else {
            return 0;
        };
        let dir = (second - start).normalize_or(Vec2::NEG_Y);
        let range = |rng: &mut XorShift64, (lo, hi): (f32, f32)| lo + rng.next_f32() * (hi - lo);
        let kind = rng.next_f32();
        let walker = |at: Vec2, speed: f32, idle: f32| Walker {
            at,
            path: path.clone(),
            idx: 1,
            seg,
            speed,
            idle,
        };
        let group: Vec<Walker> = if kind < CHAT_SHARE {
            let idle = range(rng, CHAT_RANGE);
            vec![
                walker(start - dir * 0.48, 1.3, idle),
                walker(start + dir * 0.48, 1.3, idle),
            ]
        } else if kind < CHAT_SHARE + PAIR_SHARE {
            let speed = range(rng, WALK_RANGE) * 0.92;
            vec![walker(start, speed, 0.0), walker(start, speed, 0.0)]
        } else {
            vec![walker(start, range(rng, WALK_RANGE), 0.0)]
        };
        let n = group.len();
        self.peds.extend(group);
        n
    }

    fn walk(&mut self, rng: &mut XorShift64) {
        let people: Vec<Vec2> = self.peds.iter().map(|p| p.at).collect();
        for p in &mut self.peds {
            if p.idle > 0.0 {
                // Comme dans `npc` : la place se remplit, celui qui était arrêté seul repart.
                p.idle = if p.idle < PAUSE_RANGE.1 && !quiet_spot(p.at, &people) {
                    0.0
                } else {
                    p.idle - DT
                };
                continue;
            }
            if rng.chance(PAUSE_RATE * DT) && quiet_spot(p.at, &people) {
                p.idle = PAUSE_RANGE.0 + rng.next_f32() * (PAUSE_RANGE.1 - PAUSE_RANGE.0);
                continue;
            }
            p.step(&self.walks, p.speed * DT, &people, rng);
        }
    }

    /// Le plus grand nombre de passants à moins de 8 m de l'un d'eux, hors aérogare.
    fn densest(&self) -> usize {
        self.peds
            .iter()
            .filter(|p| !crate::airfield::under_roof(p.at))
            .map(|p| {
                self.peds
                    .iter()
                    .filter(|q| q.at.distance(p.at) < CROWD_RADIUS)
                    .count()
            })
            .max()
            .unwrap_or(0)
    }
}

// --- Trajets --------------------------------------------------------------------------------

/// La plus longue suite de tronçons d'avenue (primaire, secondaire) ouverts au trafic, à peu
/// près en ligne droite.
fn avenue(map: &MapData, net: &Net) -> Vec<Leg> {
    let graph = &map.graph;
    let major = |e: usize| {
        matches!(
            graph.edges[e].class.as_str(),
            "trunk" | "primary" | "secondary"
        )
    };
    let mut best: (f32, Vec<Leg>) = (0.0, Vec::new());
    for arms in &net.arms {
        for arm in arms.iter().filter(|a| major(a.edge)) {
            let mut legs = vec![leg(graph, &net.lanes, arm.edge, arm.forward, 0)];
            let mut used = HashSet::from([arm.edge]);
            loop {
                let last = legs.last().expect("au moins un tronçon");
                let heading = super::last_heading(&last.path);
                let next = net.arms[last.arrive as usize]
                    .iter()
                    .filter(|a| major(a.edge) && !used.contains(&a.edge))
                    .map(|a| (a, heading.angle_to(a.dir).abs()))
                    .filter(|(_, turn)| *turn < 0.45)
                    .min_by(|x, y| x.1.total_cmp(&y.1));
                let Some((a, _)) = next else { break };
                used.insert(a.edge);
                legs.push(leg(graph, &net.lanes, a.edge, a.forward, 0));
            }
            let len: f32 = legs.iter().map(|l| path_len(&l.path)).sum();
            if len > best.0 {
                best = (len, legs);
            }
        }
    }
    best.1
}

/// Le trajet au volant : la caméra suit la voiture à 50 km/h. Échauffement de 40 s à l'arrêt.
fn drive_trip(map: &MapData, seed: u64) -> (Report, f32) {
    // Deux hasards : un réglage du trafic ne déplace pas les piétons du test.
    let mut rng = XorShift64::new(seed);
    let mut road = XorShift64::new(seed ^ 0x0CA2);
    let mut traffic = Traffic::new(map);
    let mut crowd = Crowd::new(map);
    let route: Vec<Vec2> = {
        let legs = avenue(map, &traffic.net);
        let mut pts: Vec<Vec2> = Vec::new();
        for l in legs {
            pts.extend(l.path);
        }
        pts
    };
    let total = path_len(&route);
    let mut report = Report {
        goals: (usize::MAX, 0),
        ..Default::default()
    };
    let warmup = 40.0;
    let duration = warmup + total / DRIVE_SPEED;
    let (mut car_tick, mut ped_tick) = (0.0, 0.0);
    let mut t = 0.0;
    let mut last = route[0];
    let mut heading = (route[1] - route[0]).normalize_or(Vec2::X);
    while t < duration {
        let s = ((t - warmup).max(0.0) * DRIVE_SPEED).min(total - 0.1);
        let (me, dir) = point_along(&route, s).expect("trajet");
        if me.distance(last) > 0.01 {
            heading = heading.lerp(dir, 0.3).normalize_or(dir);
        }
        last = me;
        let view = View::new(me - heading * CAM_BACK_CAR, heading);
        car_tick += DT;
        ped_tick += DT;
        if car_tick >= SPAWN_TICK {
            car_tick -= SPAWN_TICK;
            traffic.manage(me, &view, &mut road, &mut report);
        }
        if ped_tick >= npc::SPAWN_TICK {
            ped_tick -= npc::SPAWN_TICK;
            crowd.manage(me, &view, &mut rng, &mut report);
        }
        traffic.drive(&mut road);
        crowd.walk(&mut rng);
        if t >= warmup {
            report.ahead_steps += 1;
            report.ahead_ok += usize::from(traffic.ahead_of(me, heading) >= AHEAD_MIN);
            report.crowd_max = report.crowd_max.max(crowd.densest());
        }
        t += DT;
    }
    (report, total)
}

/// Le trajet à pied : 6 minutes sur les trottoirs, depuis le point de départ de la partie.
fn walk_trip(map: &MapData, seed: u64) -> Report {
    // Deux hasards : un réglage du trafic ne déplace pas les piétons du test.
    let mut rng = XorShift64::new(seed);
    let mut road = XorShift64::new(seed ^ 0x0CA2);
    let mut traffic = Traffic::new(map);
    let mut crowd = Crowd::new(map);
    let start = Vec2::from(map.spawn);
    let (seg, along) = Pieces::in_ring(crowd.walks.lines(), start, 0.0, 40.0)
        .pick(0.5)
        .expect("un trottoir près du départ");
    let mut me = Walker {
        at: point_along(&crowd.walks.segs[seg], along).expect("point").0,
        path: path_from(&crowd.walks.segs[seg], along, true),
        idx: 1,
        seg,
        speed: WALK_SPEED,
        idle: 0.0,
    };
    let mut report = Report {
        goals: (usize::MAX, 0),
        ..Default::default()
    };
    let (mut car_tick, mut ped_tick) = (0.0, 0.0);
    let mut heading = Vec2::X;
    let mut t = 0.0;
    let mut packed = 0.0;
    while t < 360.0 {
        let dir = me.step(&crowd.walks, WALK_SPEED * DT, &[], &mut rng);
        if dir != Vec2::ZERO {
            heading = heading.lerp(dir, 0.15).normalize_or(dir);
        }
        let view = View::new(me.at - heading * CAM_BACK_FOOT, heading);
        car_tick += DT;
        ped_tick += DT;
        if car_tick >= SPAWN_TICK {
            car_tick -= SPAWN_TICK;
            traffic.manage(me.at, &view, &mut road, &mut report);
        }
        if ped_tick >= npc::SPAWN_TICK {
            ped_tick -= npc::SPAWN_TICK;
            crowd.manage(me.at, &view, &mut rng, &mut report);
        }
        traffic.drive(&mut road);
        crowd.walk(&mut rng);
        if t > 20.0 {
            let d = crowd.densest();
            report.crowd_max = report.crowd_max.max(d);
            packed = if d > CROWD_MAX { packed + DT } else { 0.0 };
            report.crowd_secs = report.crowd_secs.max(packed);
        }
        t += DT;
    }
    report
}

// --- Tests ----------------------------------------------------------------------------------

/// Cause n° 1, mesurée : l'ancien tirage (une rue au hasard, puis un point au hasard dessus)
/// remplit bien plus les rues courtes, par mètre de rue à portée, que le tirage au prorata de
/// la longueur.
#[test]
fn short_streets_were_overfilled() {
    let map = load();
    let net = Net::new(&map.graph, &map);
    let graph = &map.graph;
    let mut rng = XorShift64::new(11);
    let lines: Vec<(usize, Vec<Vec2>)> = net
        .spawnable
        .iter()
        .map(|&i| {
            (
                i,
                graph.edges[i]
                    .points
                    .iter()
                    .map(|p| Vec2::from(*p))
                    .collect(),
            )
        })
        .collect();
    // Voitures apparues par mètre de rue passé dans l'anneau (`seen`), rues de moins de 40 m
    // rapportées aux rues de plus de 120 m.
    let ratio = |hits: &[f32], seen: &[f32]| {
        let (mut short, mut long) = ((0.0, 0.0), (0.0, 0.0));
        for &i in &net.spawnable {
            let len = graph.edges[i].length;
            let bucket = if len < 40.0 {
                &mut short
            } else if len > 120.0 {
                &mut long
            } else {
                continue;
            };
            bucket.0 += hits[i];
            bucket.1 += seen[i];
        }
        (short.0 / short.1) / (long.0 / long.1)
    };
    let n = graph.edges.len();
    let (mut old, mut new) = (vec![0.0; n], vec![0.0; n]);
    let (mut seen_old, mut seen_new) = (vec![0.0; n], vec![0.0; n]);
    for _ in 0..300 {
        // Joueur sur un point de route tiré au hasard.
        let e = &graph.edges[net.spawnable[rng.below(net.spawnable.len())]];
        let me = Vec2::from(e.points[0]);
        let ring_old = Pieces::in_ring(lines.iter().map(|(i, p)| (*i, &p[..])), me, 110.0, 230.0);
        for p in &ring_old.list {
            seen_old[p.key] += p.len;
        }
        let ring_new = net.pieces(graph, me);
        for p in &ring_new.list {
            seen_new[p.key] += p.len;
        }
        for _ in 0..400 {
            let (i, pts) = &lines[rng.below(lines.len())];
            let (p, _) = point_along(pts, rng.next_f32() * length(pts)).expect("point");
            if (110.0..=230.0).contains(&p.distance(me)) {
                old[*i] += 1.0;
            }
        }
        // Pondéré par la longueur de l'anneau : un quartier dense a plus de mètres à remplir.
        for _ in 0..60 {
            if let Some((i, _)) = ring_new.pick(rng.next_f32()) {
                new[i] += ring_new.total() / 60.0;
            }
        }
    }
    let (before, after) = (ratio(&old, &seen_old), ratio(&new, &seen_new));
    println!(
        "voitures par mètre, rues < 40 m / rues > 120 m : avant {before:.1}, après {after:.2}"
    );
    assert!(before > 3.0, "avant : {before}");
    assert!((0.8..1.25).contains(&after), "après : {after}");
}

/// Cause n° 3, mesurée : la longueur de trottoir à moins de 85 m varie beaucoup d'un endroit à
/// l'autre ; le nombre de piétons visé la suit maintenant.
#[test]
fn sidewalk_length_varies_and_ped_goal_follows() {
    let map = load();
    let walks = npc::sidewalk_map(&map.graph, &map);
    let (mut lo, mut hi) = (f32::INFINITY, 0.0_f32);
    let mut goals = (usize::MAX, 0);
    for e in map.graph.edges.iter().step_by(3) {
        let at = Vec2::from(e.points[0]);
        let len = Pieces::in_ring(walks.lines(), at, 0.0, 85.0).total();
        (lo, hi) = (lo.min(len), hi.max(len));
        let goal = npc::ped_goal(&walks, at);
        goals = (goals.0.min(goal), goals.1.max(goal));
    }
    println!(
        "trottoir à moins de 85 m : {lo:.0} à {hi:.0} m ; piétons visés : {} à {}",
        goals.0, goals.1
    );
    assert!(hi > 4.0 * lo.max(1.0), "{lo} — {hi}");
    assert!(goals.1 > 2 * goals.0, "{goals:?}");
}

/// Objectifs du lot 2 au volant, à 50 km/h sur une avenue.
#[test]
fn drive_at_50_keeps_cars_ahead_and_never_pops() {
    let map = load();
    for seed in [3, 9, 17] {
        let (r, len) = drive_trip(&map, seed);
        let share = r.ahead_ok as f32 / r.ahead_steps.max(1) as f32;
        println!(
            "volant (graine {seed}, avenue de {len:.0} m) : {:.0} % du temps avec ≥ {AHEAD_MIN} \
             voitures devant ; {} voitures apparues, {} retirées ; {} piétons apparus, {} \
             retirés ; foule max {} ; piétons visés {:?}",
            share * 100.0,
            r.spawned_cars,
            r.retired_cars,
            r.spawned_peds,
            r.retired_peds,
            r.crowd_max,
            r.goals
        );
        assert!(len > 500.0, "avenue trop courte : {len}");
        assert!(share >= AHEAD_SHARE, "voitures devant : {share}");
        assert!(r.crowd_max <= CROWD_MAX, "foule : {}", r.crowd_max);
        assert!(r.seen_events.is_empty(), "{:?}", r.seen_events);
    }
}

/// Objectifs du lot 2 à pied.
#[test]
fn walking_never_meets_a_crowd_or_a_pop() {
    let map = load();
    for seed in [5, 12, 20, 23, 41, 77, 101, 133] {
        let r = walk_trip(&map, seed);
        println!(
            "à pied (graine {seed}) : foule max {} ({:.1} s) ; {} piétons apparus, {} retirés ; {} \
             voitures apparues, {} retirées ; piétons visés {:?}",
            r.crowd_max,
            r.crowd_secs,
            r.spawned_peds,
            r.retired_peds,
            r.spawned_cars,
            r.retired_cars,
            r.goals
        );
        // Des passants qui se croisent à un carrefour ne font pas une foule ; un groupe qui reste
        // là, si.
        assert!(
            r.crowd_secs <= CROSSING_SECS && r.crowd_max <= CROWD_MAX + 2,
            "graine {seed}, foule : {} pendant {:.1} s",
            r.crowd_max,
            r.crowd_secs
        );
        assert!(r.spawned_peds > 10, "personne n'apparaît");
        assert!(r.seen_events.is_empty(), "{:?}", r.seen_events);
    }
}

/// Cause n° 2, mesurée : à 50 km/h, l'ancienne règle ne faisait jamais apparaître de voiture
/// devant la caméra ; la nouvelle le permet derrière les immeubles.
#[test]
fn cars_now_appear_ahead_behind_buildings() {
    let map = load();
    let net = Net::new(&map.graph, &map);
    let graph = &map.graph;
    let legs = avenue(&map, &net);
    let mut rng = XorShift64::new(9);
    let (mut ahead, mut all) = (0, 0);
    for l in &legs {
        let Some((me, dir)) = point_along(&l.path, 0.0) else {
            continue;
        };
        let view = View::new(me - dir * CAM_BACK_CAR, dir);
        let center = spawn_center(me, dir * DRIVE_SPEED, LEAD_SECS, LEAD_MAX);
        let pieces = net.pieces(graph, center);
        for _ in 0..200 {
            let rolls = [rng.next_f32(), rng.next_f32()];
            if let Some((_, pos, _)) = net.spawn_spot(graph, &pieces, me, &view, rolls, &[]) {
                all += 1;
                ahead += usize::from(dir.angle_to(pos - me).abs() < AHEAD_ANGLE);
            }
        }
    }
    println!("apparitions devant le joueur : {ahead} sur {all}");
    assert!(all > 0 && ahead * 10 > all, "{ahead} sur {all}");
}
