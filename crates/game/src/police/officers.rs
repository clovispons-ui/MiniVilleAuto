//! Agents à pied. Une voiture de police qui s'arrête près du joueur dépose son équipage. Selon le
//! niveau (`rules::force`), les agents courent après lui pour le menotter, sortent le pistolet
//! électrique et le plaquent au sol, ou tirent depuis une distance de combat. S'il est au volant
//! d'une voiture arrêtée, ils l'en sortent. S'il repart, ils remontent dans la leur.
//!
//! Un agent qui perd le joueur de vue suit ses traces (`Trail`) : il contourne donc les
//! immeubles par où le joueur est passé, sans jamais traverser un mur. Les traces ne sont notées
//! que tant que la police le voit : caché, les agents vont à sa dernière position connue et
//! regardent autour d'eux, puis regagnent leur voiture.

use avian3d::prelude::*;
use bevy::prelude::*;

use super::custody::Custody;
use super::fire::{Gunfire, Shot};
use super::rules::{
    self, AIM_DELAY, BATON_DAMAGE, BATON_EVERY, FIRE_RANGE, Force, GRAB_CAR_DIST, GRAB_DIST,
    STANDOFF, TACKLE_DIST, TACKLE_SPEED, TACKLE_STUN, TASER_CHANCE, TASER_EVERY, TASER_RANGE,
    TASER_STUN, force, hit_chance, officer_hp, response, run_factor, should_dismount,
};
use super::{PoliceAi, Situation, line_clear, xz};
use crate::airfield::OUT_OF_REACH;
use crate::combat::model::{WeaponKind, render::spawn_weapon_model};
use crate::combat::rules::after_hit;
use crate::core::{
    AppState, CrimeCommitted, CrimeKind, Damage, DrivenBy, GameLayer, GameSet, Health, Player,
    PlayerAction, VehicleHealth,
};
use crate::npc::rules::{impact_damage, struck};
use crate::npc::walk::WalkMap;
use crate::player::logic::ease_angle;
use crate::player::rig::{Humanoid, RigFactory, look::Look, pose::Act};

/// Course pour rattraper le joueur (m/s) : un peu moins vite que son sprint (6,4).
const RUN_SPEED: f32 = 5.9;
/// Pas de côté pendant un échange de tirs, et retour tranquille à la voiture (m/s).
const STRAFE_SPEED: f32 = 1.1;
const STROLL_SPEED: f32 = 1.6;
/// Un agent repart vers sa voiture quand le joueur roule à plus de cette distance (m), et la
/// rejoint si elle n'est pas plus loin que `HOME_REACH` (m).
const LEFT_BEHIND: f32 = 30.0;
const HOME_REACH: f32 = 90.0;
/// Sans ligne de vue pendant ce temps (s), ou au-delà de cette distance (m), il abandonne.
const LOST_SECS: f32 = 15.0;
const DESPAWN_DIST: f32 = 150.0;
/// Un agent à terre disparaît au bout de ce temps (s), une fois hors de vue.
const CORPSE_SECS: f32 = 15.0;
const CORPSE_MAX_SECS: f32 = 60.0;
/// Un agent de barrage tient sa position tant que le joueur est plus loin (m), jusqu'à la distance
/// où le barrage lui-même est retiré (m).
const GUARD_DIST: f32 = 45.0;
const GUARD_KEEP: f32 = 300.0;
/// Un agent qui cherche sa voiture depuis ce temps de plus (s), hors de vue, y est remonté.
const HOME_LATE: f32 = 20.0;
/// Distance (m) minimale entre un agent et le joueur : ils ne se superposent jamais.
const BODY_GAP: f32 = 0.62;
/// Temps (s) pendant lequel un coup reçu l'arrête, et temps au sol quand une voiture le renverse.
const STAGGER_SECS: f32 = 0.7;
const KNOCKED_SECS: f32 = 2.6;
const DIVE_SECS: f32 = 0.9;
/// Bouche de l'arme : hauteur et avancée (m).
const MUZZLE_UP: f32 = 1.42;
const MUZZLE_FWD: f32 = 0.65;
/// Écart (m) gardé entre deux agents, et recalcul de l'itinéraire (s).
const PERSONAL_SPACE: f32 = 1.0;
const GOAL_EVERY: f32 = 0.25;
const TURN_RATE: f32 = 10.0;
/// Arrivé à la dernière position connue, l'agent tourne sur lui-même pour regarder (rad/s).
const LOOK_AROUND_RATE: f32 = 1.2;
/// Demi-dimensions (m) d'une voiture, pour la contourner ou se tenir à sa portière.
pub(super) const CAR_HALF: [f32; 2] = [0.95, 2.3];
/// Longueur (m) testée devant l'agent pour contourner une voiture.
const CAR_PROBE: f32 = 0.9;

#[derive(Component)]
pub(super) struct Officer {
    /// Sa voiture, s'il en a une.
    home: Option<Entity>,
    /// Il tient un barrage : il attend le joueur sur place.
    post: bool,
    elite: bool,
    cooldown: f32,
    aim: f32,
    lost: f32,
    sees: bool,
    taser_in: f32,
    baton_in: f32,
    /// Geste de matraque en cours (s).
    strike: f32,
    stagger: f32,
    /// Temps restant au sol (renversé ou plaquage), et glissade (m/s).
    knocked: f32,
    slide: Vec2,
    face_down: bool,
    /// Temps écoulé depuis sa mort.
    down: Option<f32>,
    yaw: f32,
    /// Plancher sous ses pieds (m) : 0, sauf à l'étage de l'aérogare (`feet_on_floor`).
    floor: f32,
    /// Vitesse relative et côté préféré : les agents ne bougent pas tous pareil.
    pace: f32,
    /// Temps passé à courir (s) : il s'essouffle (`rules::run_factor`).
    run_for: f32,
    side: f32,
    goal: Vec2,
    goal_in: f32,
}

impl Officer {
    pub fn active(&self) -> bool {
        self.down.is_none() && self.knocked <= 0.0
    }
}

/// Les traces du joueur : ses positions tous les `STEP` mètres, la plus récente à la fin.
#[derive(Resource, Debug, Default)]
pub(super) struct Trail(Vec<Vec2>);

impl Trail {
    const STEP: f32 = 1.5;
    const MAX: usize = 90;

    fn push(&mut self, p: Vec2) {
        match self.0.last() {
            Some(last) if last.distance(p) < Self::STEP => return,
            // Téléporté (hôpital, intérieur) : les anciennes traces ne mènent plus à lui.
            Some(last) if last.distance(p) > 25.0 => self.0.clear(),
            _ => {}
        }
        if self.0.len() >= Self::MAX {
            self.0.remove(0);
        }
        self.0.push(p);
    }

    /// Trace la plus récente qu'on peut rejoindre en ligne droite.
    fn reachable(&self, clear: impl Fn(Vec2) -> bool) -> Option<Vec2> {
        self.0.iter().rev().copied().find(|p| clear(*p))
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Trail>();
}

/// D'où vient un agent.
#[derive(Debug, Clone, Copy)]
pub(super) enum Origin {
    /// Descendu de cette voiture.
    Car(Entity),
    /// Posté à un barrage.
    Post,
    /// En ronde dans la rue.
    Street,
}

/// Un agent à `pos` (pieds au sol).
pub(super) fn spawn_officer(
    commands: &mut Commands,
    people: &mut RigFactory,
    pos: Vec2,
    yaw: f32,
    stars: u8,
    origin: Origin,
    seed: u64,
) {
    let elite = response(stars).elite;
    let roll = (seed % 1000) as f32 / 1000.0;
    let entity = people.spawn(
        commands,
        Look::officer(elite, seed % 6),
        roll,
        Transform::from_xyz(pos.x, 0.0, pos.y).with_rotation(facing(yaw)),
    );
    commands.entity(entity).insert((
        Name::new("Agent de police"),
        Officer {
            home: match origin {
                Origin::Car(car) => Some(car),
                Origin::Post | Origin::Street => None,
            },
            post: matches!(origin, Origin::Post),
            elite,
            cooldown: 0.4 + roll * 0.8,
            aim: 0.0,
            lost: 0.0,
            sees: false,
            taser_in: 0.6 + roll,
            baton_in: 0.5,
            strike: 0.0,
            stagger: 0.0,
            knocked: 0.0,
            slide: Vec2::ZERO,
            floor: 0.0,
            face_down: false,
            down: None,
            yaw,
            pace: 0.94 + 0.12 * roll,
            run_for: 0.0,
            side: if seed.is_multiple_of(2) { 1.0 } else { -1.0 },
            goal: pos,
            goal_in: 0.0,
        },
        Health::full(officer_hp(stars)),
        DespawnOnExit(AppState::Playing),
    ));
    let kind = if elite {
        WeaponKind::AssaultRifle
    } else {
        WeaponKind::Pistol
    };
    // Bénéficie du personnage tout juste créé : l'arme se fixe à sa main à l'image suivante.
    commands.entity(entity).insert(NeedsWeapon(kind));
}

/// Personnage qui vient d'apparaître et attend son arme.
#[derive(Component)]
pub(crate) struct NeedsWeapon(pub WeaponKind);

/// Fixe l'arme demandée dans la main droite (la main n'existe qu'une fois les commandes passées).
pub(super) fn hand_out_weapons(
    mut commands: Commands,
    waiting: Query<(Entity, &NeedsWeapon, &Humanoid)>,
    mut people: RigFactory,
) {
    for (e, need, person) in &waiting {
        let RigFactory {
            meshes, materials, ..
        } = &mut people;
        let gun = spawn_weapon_model(
            &mut commands,
            meshes,
            materials,
            need.0,
            Transform::from_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
            Visibility::Inherited,
        );
        commands.entity(gun).insert(ChildOf(person.hand()));
        commands.entity(e).remove::<NeedsWeapon>();
    }
}

/// Rotation d'un personnage de cap `yaw` (0 : vers -Z) ; le modèle regarde vers +Z.
pub(crate) fn facing(yaw: f32) -> Quat {
    Quat::from_rotation_y(yaw) * crate::player::character::MODEL_FACING
}

/// Cap pour regarder dans la direction `d` (plan XZ).
pub(crate) fn yaw_to(d: Vec2) -> f32 {
    (-d.x).atan2(-d.y)
}

/// Trois agents côte à côte à `at` (mise en scène du banc de mesure).
pub(crate) fn bench_squad(commands: &mut Commands, people: &mut RigFactory, at: Vec3, stars: u8) {
    for k in 0..3_u8 {
        let k_m = f32::from(k);
        spawn_officer(
            commands,
            people,
            xz(at) + Vec2::new(k_m * 2.0, -k_m),
            0.0,
            stars,
            Origin::Post,
            u64::from(k),
        );
    }
}

/// Note les traces du joueur tant que la police sait où il est.
pub(super) fn follow_tracks(here: Situation, mut trail: ResMut<Trail>) {
    let target = here.target();
    if here.inside.0.is_none() && here.zone.known {
        trail.push(xz(target.pos));
    }
}

/// Une voiture de police arrêtée près du joueur dépose son équipage, un agent par portière.
#[allow(clippy::type_complexity)] // requête filtrée de Bevy
pub(super) fn dismount(
    mut commands: Commands,
    here: Situation,
    walks: Option<Res<WalkMap>>,
    mut people: RigFactory,
    mut cars: Query<
        (
            Entity,
            &Transform,
            &LinearVelocity,
            &VehicleHealth,
            &mut PoliceAi,
        ),
        (Without<Player>, Without<DrivenBy>),
    >,
    officers: Query<&Officer>,
) {
    let stars = here.wanted.stars;
    if stars == 0 || here.over() || here.inside.0.is_some() || !here.zone.known {
        return;
    }
    let target = here.target();
    let stopped = !target.in_car || target.velocity.length() < rules::CAR_STOPPED;
    let mut count = officers.iter().filter(|o| o.down.is_none()).count();
    for (car, tf, vel, hp, mut brain) in &mut cars {
        let center = xz(tf.translation);
        let dist = center.distance(xz(target.pos));
        if hp.hp <= 0.0
            || brain.aboard == 0
            || !should_dismount(stars, dist, vel.length(), stopped, count)
        {
            continue;
        }
        let right = xz(*tf.right());
        let back = -xz(*tf.forward());
        for k in 0..brain.aboard {
            let side = if k % 2 == 0 { -1.0 } else { 1.0 };
            // À la portière ; sinon de l'autre côté ou derrière la voiture, si un mur gêne.
            let door = |s: f32| center + right * s * (CAR_HALF[0] + 0.65) - back * 0.3;
            let spots = [
                door(side),
                door(-side) + back * 1.2,
                center + back * (CAR_HALF[1] + 0.7),
            ];
            let at = spots
                .into_iter()
                .find(|p| walks.as_ref().is_none_or(|w| w.clear(center, *p)))
                .unwrap_or(spots[2]);
            let yaw = yaw_to((xz(target.pos) - at).normalize_or(Vec2::NEG_Y));
            let seed = car.index_u32().wrapping_mul(7).wrapping_add(u32::from(k));
            spawn_officer(
                &mut commands,
                &mut people,
                at,
                yaw,
                stars,
                Origin::Car(car),
                u64::from(seed),
            );
            count += 1;
        }
        brain.out += brain.aboard;
        brain.aboard = 0;
    }
}

/// Coups et balles reçus, voitures du joueur qui le renversent. Blesser ou tuer un agent est un
/// crime grave.
#[allow(clippy::type_complexity)] // requête filtrée de Bevy
pub(super) fn officer_damage(
    mut hits: MessageReader<Damage>,
    mut officers: Query<(Entity, &Transform, &mut Officer, &mut Health, &mut Humanoid)>,
    cars: Query<(&Transform, &LinearVelocity), (With<DrivenBy>, Without<Officer>)>,
    mut homes: Query<&mut PoliceAi>,
    mut crimes: MessageWriter<CrimeCommitted>,
) {
    // (agent, dégâts, poussée unitaire, vitesse de projection)
    let mut blows: Vec<(Entity, f32, Vec2, Vec2)> = hits
        .read()
        .filter(|h| officers.contains(h.target))
        .map(|h| (h.target, h.amount, h.dir.normalize_or(Vec2::Y), Vec2::ZERO))
        .collect();
    for (car, vel) in &cars {
        let v = xz(vel.0);
        // Un appareil qui passe au-dessus ne renverse personne.
        if v.length() < 3.0 || car.translation.y > OUT_OF_REACH {
            continue;
        }
        let fwd = xz(*car.forward()).normalize_or(Vec2::X);
        for (e, tf, officer, ..) in &officers {
            if officer.active()
                && struck(
                    xz(car.translation),
                    fwd,
                    CAR_HALF[1],
                    CAR_HALF[0],
                    xz(tf.translation),
                    0.3,
                )
            {
                blows.push((e, impact_damage(v.length()), v.normalize(), v * 0.8));
            }
        }
    }
    for (e, amount, push, thrown) in blows {
        let Ok((_, tf, mut officer, mut health, mut person)) = officers.get_mut(e) else {
            continue;
        };
        if officer.down.is_some() {
            continue;
        }
        health.hp = after_hit(health.hp, amount);
        person.hit(push);
        officer.stagger = STAGGER_SECS;
        let front = Vec2::new(-officer.yaw.sin(), -officer.yaw.cos());
        if thrown != Vec2::ZERO {
            officer.slide = thrown;
            officer.knocked = KNOCKED_SECS;
            officer.face_down = front.dot(push) > 0.0;
        }
        let dead = health.hp <= 0.0;
        if dead {
            officer.down = Some(0.0);
            officer.face_down = front.dot(push) > 0.0;
            if let Some(mut home) = officer.home.and_then(|h| homes.get_mut(h).ok()) {
                home.out = home.out.saturating_sub(1);
            }
        }
        crimes.write(CrimeCommitted {
            kind: if dead {
                CrimeKind::OfficerDown
            } else {
                CrimeKind::OfficerHit
            },
            pos: tf.translation,
            alarm: false,
        });
    }
}

/// Un pas de `step` mètres depuis `pos` vers `dir`, en contournant murs et voitures par le côté
/// préféré `side`. Renvoie la nouvelle position et la direction prise ; `None` : bloqué.
pub(crate) fn steer(
    walks: Option<&WalkMap>,
    spatial: &SpatialQuery,
    pos: Vec2,
    dir: Vec2,
    step: f32,
    side: f32,
) -> Option<(Vec2, Vec2)> {
    steer_at(walks, spatial, pos, 0.0, dir, step, side)
}

/// `steer` pour quelqu'un dont les pieds sont à `floor` m : à l'étage de l'aérogare, les murs sont
/// ceux de l'étage.
fn steer_at(
    walks: Option<&WalkMap>,
    spatial: &SpatialQuery,
    pos: Vec2,
    floor: f32,
    dir: Vec2,
    step: f32,
    side: f32,
) -> Option<(Vec2, Vec2)> {
    let cars = SpatialQueryFilter::from_mask([GameLayer::Vehicle, GameLayer::Police]);
    let walls = SpatialQueryFilter::from_mask(GameLayer::Building);
    [0.0_f32, 35.0, -35.0, 70.0, -70.0, 105.0, -105.0]
        .into_iter()
        .find_map(|deg| {
            let d = Vec2::from_angle(deg.to_radians() * side).rotate(dir);
            let next = pos + d * step;
            let ray = Dir3::new(Vec3::new(d.x, 0.0, d.y)).ok()?;
            let from = Vec3::new(pos.x, floor + 0.7, pos.y);
            let free = match walks {
                Some(w) => w.clear_step(pos, next),
                None => spatial
                    .cast_ray(from, ray, step + 0.4, true, &walls)
                    .is_none(),
            };
            // À l'étage, la seule « voiture » est l'avion à quai, dont la porte est ouverte.
            let car = floor < 0.05
                && spatial
                    .cast_ray(from, ray, CAR_PROBE, false, &cars)
                    .is_some();
            (free && !car).then_some((next, d))
        })
}

/// Peut-on faire disparaître ce qui est en `at` sans que le joueur le voie ?
pub(super) fn unseen(cam: &Transform, spatial: &SpatialQuery, at: Vec3) -> bool {
    let to = xz(at - cam.translation);
    let view = xz(*cam.forward()).normalize_or(Vec2::NEG_Y);
    view.angle_to(to).abs() > 1.05 || !line_clear(spatial, cam.translation, at)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
pub(super) fn officer_ai(
    mut commands: Commands,
    time: Res<Time>,
    here: Situation,
    walks: Option<Res<WalkMap>>,
    trail: Res<Trail>,
    mut officers: Query<
        (Entity, &mut Transform, &mut Officer, &mut Humanoid),
        (Without<Player>, Without<DrivenBy>, Without<PoliceAi>),
    >,
    mut homes: Query<
        (&Transform, &VehicleHealth, &mut PoliceAi),
        (Without<Officer>, Without<Player>, Without<DrivenBy>),
    >,
    cam: Single<&Transform, (crate::core::MainCamera, Without<Officer>)>,
    spatial: SpatialQuery,
    action: Res<PlayerAction>,
    mut custody: ResMut<Custody>,
    mut gun: Gunfire,
) {
    let dt = time.delta_secs();
    let stars = here.wanted.stars;
    let plan = response(stars);
    let mut target = here.target();
    target.low = action.crouched && !target.in_car;
    // Caché, il est là où la police l'a vu en dernier.
    let known = here.zone.known;
    let at = here.believed();
    let speed = xz(target.velocity).length();
    let hidden = here.inside.0.is_some() || !known;
    let over = here.over();
    let stance = force(stars, custody.threat > 0.0);
    let car_stopped = target.in_car && speed < rules::CAR_STOPPED;
    let helpless = custody.helpless() && !target.in_car;
    let car_fwd = here.car_forward();
    let storey = here.floor();
    let town = walks.as_deref();
    // Rang de chaque agent, du plus proche au plus loin, et positions pour s'écarter.
    let mut ranks: Vec<(Entity, Vec2, f32, bool)> = officers
        .iter()
        .filter(|(_, _, o, _)| o.active())
        .map(|(e, tf, o, _)| {
            let p = xz(tf.translation);
            (e, p, p.distance(at), o.sees)
        })
        .collect();
    ranks.sort_by(|a, b| a.2.total_cmp(&b.2));
    custody.hands = 0;
    let shaken = std::mem::take(&mut custody.shaken);
    let loose = custody.free > 0.0 && !target.in_car;
    custody.nearest = ranks.first().map_or(f32::INFINITY, |r| r.2);

    for (e, mut tf, mut officer, mut person) in &mut officers {
        let officer = &mut *officer;
        let pos = xz(tf.translation);
        // Le joueur est à un autre étage de l'aérogare : l'escalier d'abord. Là-haut et sur les
        // marches, les murs de la ville (vus du dessus) ne valent plus : `steer` tire des rayons.
        let goal_floor = if known { storey } else { officer.floor };
        let via = here.climb(pos, officer.floor, at, goal_floor);
        let walks = town.filter(|_| officer.floor < 0.05 && via.is_none());
        if officer.slide != Vec2::ZERO {
            // Projeté par une voiture : il glisse, arrêté par les murs.
            let next = pos + officer.slide * dt;
            let free = match walks {
                Some(w) => w.clear_step(pos, next),
                // À l'étage, ou carte sans murs : un rayon, comme `steer_at`.
                None => {
                    let from = Vec3::new(pos.x, officer.floor + 0.7, pos.y);
                    let push = Vec3::new(officer.slide.x, 0.0, officer.slide.y);
                    let reach = push.normalize_or_zero() * 0.4;
                    super::line_open(&spatial, from, from + push * dt + reach)
                }
            };
            if free {
                tf.translation.x = next.x;
                tf.translation.z = next.y;
            }
            officer.slide *= (1.0 - 3.0 * dt).max(0.0);
            if officer.slide.length() < 0.2 {
                officer.slide = Vec2::ZERO;
            }
        }
        if let Some(t) = officer.down {
            officer.down = Some(t + dt);
            person.act = Act::Down {
                face_down: officer.face_down,
            };
            if t > CORPSE_MAX_SECS || (t > CORPSE_SECS && unseen(&cam, &spatial, tf.translation)) {
                commands.entity(e).despawn();
            }
            continue;
        }
        if officer.knocked > 0.0 {
            officer.knocked -= dt;
            person.act = Act::Down {
                face_down: officer.face_down,
            };
            continue;
        }
        for t in [
            &mut officer.cooldown,
            &mut officer.taser_in,
            &mut officer.baton_in,
            &mut officer.strike,
            &mut officer.stagger,
        ] {
            *t = (*t - dt).max(0.0);
        }
        let rank = ranks.iter().position(|r| r.0 == e).unwrap_or(usize::MAX);
        // Un étage d'écart compte comme dix mètres : ni prise, ni matraque à travers le plancher.
        let apart = (goal_floor - officer.floor).abs();
        let dist = pos.distance(at).hypot(3.0 * apart);
        if shaken && dist < GRAB_DIST + 0.6 {
            // Le joueur s'arrache : il repousse ceux qui le tenaient.
            officer.stagger = rules::SHAKEN_SECS;
            officer.slide = (pos - at).normalize_or(Vec2::Y) * 3.0;
            person.hit(officer.slide.normalize());
        }
        let to = (at - pos).normalize_or(Vec2::NEG_Y);
        let chest = tf.translation + Vec3::Y * 1.0;
        let clear = if storey.max(officer.floor) > 0.3 {
            super::line_open(&spatial, chest + Vec3::Y * 0.5, target.pos + Vec3::Y * 0.5)
        } else {
            line_clear(&spatial, chest, target.pos)
        } && (!target.low
            || dist < 2.5
            || super::exposed(&spatial, e, chest + Vec3::Y * 0.5, target.chest()));
        officer.sees = !hidden && dist < 70.0 && clear;
        officer.lost = if officer.sees { 0.0 } else { officer.lost + dt };

        // Le joueur est arrêté ou mort : tout le monde se fige, les plus proches le tiennent.
        if over {
            officer.yaw = ease_angle(officer.yaw, yaw_to(to), TURN_RATE, dt);
            tf.rotation = facing(officer.yaw);
            person.act = match dist {
                d if d < 2.2 => Act::Grab,
                d if d < 14.0 && stance == Force::Gun => Act::Aim {
                    long: officer.elite,
                },
                _ => Act::Free,
            };
            continue;
        }

        // Retour à la voiture : recherche finie, ou joueur reparti au volant sous ses yeux. Caché,
        // les agents fouillent à pied jusqu'à `LOST_SECS`.
        let away = known && target.in_car && !car_stopped && dist > LEFT_BEHIND;
        // Un agent de barrage attend le joueur : il n'a pas encore pu le perdre.
        let post = officer.post && (GUARD_DIST..GUARD_KEEP).contains(&dist);
        if post {
            officer.lost = 0.0;
        }
        let gone = away || dist > DESPAWN_DIST || officer.lost > LOST_SECS;
        if stars == 0 || (gone && !post) {
            let home = officer.home.and_then(|h| {
                let (home_tf, hp, brain) = homes.get_mut(h).ok()?;
                let p = xz(home_tf.translation);
                (hp.hp > 0.0 && p.distance(pos) < HOME_REACH).then(|| {
                    let fwd = xz(*home_tf.forward());
                    (p, fwd, brain)
                })
            });
            if let Some((car, fwd, mut brain)) = home {
                let late =
                    officer.lost > LOST_SECS + HOME_LATE && unseen(&cam, &spatial, tf.translation);
                if late || rules::gap_to_car(pos.into(), car.into(), fwd.into(), CAR_HALF) < 1.2 {
                    brain.out = brain.out.saturating_sub(1);
                    brain.aboard += 1;
                    commands.entity(e).despawn();
                    continue;
                }
                let pace = if stars == 0 { STROLL_SPEED } else { RUN_SPEED };
                let way = here.climb(pos, officer.floor, car, 0.0).unwrap_or(car);
                let dir = (way - pos).normalize_or(Vec2::NEG_Y);
                let side = officer.side;
                if !advance(&mut tf, officer, walks, &spatial, dir, pace * dt, pace) {
                    officer.side = -side; // coincé : on essaiera l'autre côté
                }
            } else if unseen(&cam, &spatial, tf.translation) {
                if let Some((_, _, mut brain)) = officer.home.and_then(|h| homes.get_mut(h).ok()) {
                    brain.out = brain.out.saturating_sub(1);
                }
                commands.entity(e).despawn();
                continue;
            } else if stars == 0 {
                advance(
                    &mut tf,
                    officer,
                    walks,
                    &spatial,
                    -to,
                    STROLL_SPEED * dt,
                    STROLL_SPEED,
                );
            }
            person.act = if officer.elite { Act::Carry } else { Act::Free };
            continue;
        }

        // Au contact : à pied, du joueur ; au volant, de la carrosserie d'une voiture arrêtée.
        let contact = if target.in_car {
            car_stopped
                && rules::gap_to_car(pos.into(), at.into(), car_fwd.into(), CAR_HALF)
                    < GRAB_CAR_DIST
        } else {
            dist < GRAB_DIST && (tf.translation.y - target.pos.y).abs() < 2.5
        } && officer.sees;
        // Qui va au corps à corps ? Tout le monde pour une interpellation ; seulement les deux
        // plus proches quand les autres tiennent le joueur en joue.
        let close_in = match stance {
            Force::Gun => (car_stopped || helpless) && rank < 2,
            _ => !helpless || rank < 2,
        };
        if contact && close_in && !loose && officer.stagger <= 0.0 {
            custody.hands += 1;
        }

        officer.goal_in -= dt;
        if officer.goal_in <= 0.0 {
            officer.goal_in = GOAL_EVERY;
            let aim = if known && target.in_car {
                // La portière la plus proche de lui.
                let side = car_fwd.perp() * (CAR_HALF[0] + 0.5);
                let near = if (pos - at).dot(side) >= 0.0 {
                    side
                } else {
                    -side
                };
                at + near
            } else {
                at
            };
            officer.goal = match walks {
                Some(w) if !w.clear(pos, aim) => {
                    trail.reachable(|p| w.clear(pos, p)).unwrap_or(aim)
                }
                _ => aim,
            };
        }
        let route = (officer.goal - pos).normalize_or(to);

        let mut wish = Vec2::ZERO;
        let mut pace = 0.0;
        // Reste à parcourir avant de s'arrêter : on ne le dépasse pas, même à peu d'images par
        // seconde.
        let mut reach = f32::INFINITY;
        let guard = officer.post && dist > GUARD_DIST;
        let hold = if officer.elite {
            STANDOFF + 4.0
        } else {
            STANDOFF
        };
        if officer.stagger > 0.0 {
            // Sonné par un coup : il lâche prise.
        } else if guard {
            // Il garde le barrage.
        } else if let Some(step) = via {
            wish = (step - pos).normalize_or(to);
            pace = RUN_SPEED * 0.85 * officer.pace;
        } else if close_in {
            let stop = if target.in_car { 0.35 } else { 0.85 };
            reach = officer.goal.distance(pos) - stop;
            if reach > 0.0 {
                wish = route;
                pace = RUN_SPEED * officer.pace;
            }
        } else if !officer.sees || dist > hold + 3.0 {
            if known {
                wish = route;
                pace = RUN_SPEED * 0.85 * officer.pace;
            } else {
                // Il va voir là où on l'a perdu, et s'y arrête.
                reach = officer.goal.distance(pos) - 1.5;
                if reach > 0.0 {
                    wish = route;
                    pace = RUN_SPEED * 0.85 * officer.pace;
                }
            }
        } else if stance == Force::Gun || helpless {
            // En joue : il tourne autour du joueur et recule s'il est trop près.
            let around = to.perp() * officer.side;
            wish = if dist < hold * 0.5 {
                around - to
            } else {
                around
            };
            wish = wish.normalize_or(around);
            pace = STRAFE_SPEED;
        }
        // On ne se marche pas dessus.
        let mut push = Vec2::ZERO;
        for &(other, p, ..) in &ranks {
            let gap = pos - p;
            if other != e && gap.length() < PERSONAL_SPACE {
                push +=
                    gap.normalize_or(to.perp() * officer.side) * (PERSONAL_SPACE - gap.length());
            }
        }
        if push != Vec2::ZERO && !contact {
            wish = (wish + push * 1.5).normalize_or(wish);
            pace = pace.max(STRAFE_SPEED);
        }
        let running = pace > 2.5;
        // Le souffle : il ralentit en courant, et récupère deux fois plus vite.
        officer.run_for = if running {
            pace *= run_factor(officer.run_for);
            officer.run_for + dt
        } else {
            (officer.run_for - 2.0 * dt).max(0.0)
        };
        let old_side = officer.side;
        if pace > 0.0 {
            let step = (pace * dt).min(reach.max(0.02));
            let moved = advance(&mut tf, officer, walks, &spatial, wish, step, pace);
            if !moved {
                officer.side = -old_side; // coincé : on essaiera l'autre côté
            }
        }
        // Deux corps ne se traversent pas.
        let gap = xz(tf.translation) - at;
        if known && !target.in_car && apart < 1.0 && gap.length() < BODY_GAP {
            let next = at + gap.normalize_or(-to) * BODY_GAP;
            if walks.is_none_or(|w| w.clear_step(xz(tf.translation), next)) {
                tf.translation.x = next.x;
                tf.translation.z = next.y;
            }
        }
        if !running && !known && pace <= 0.0 {
            // Sur place, le joueur introuvable : il regarde autour de lui.
            officer.yaw += LOOK_AROUND_RATE * officer.side * dt;
            tf.rotation = facing(officer.yaw);
        } else if !running {
            officer.yaw = ease_angle(officer.yaw, yaw_to(to), TURN_RATE, dt);
            tf.rotation = facing(officer.yaw);
        }

        // Violences : plaquage, pistolet électrique, matraque, tir.
        let chest_of = target.chest();
        let muzzle = tf.translation + Vec3::Y * MUZZLE_UP + Vec3::new(to.x, 0.0, to.y) * MUZZLE_FWD;
        let fleeing = known && !target.in_car && speed > TACKLE_SPEED;
        if stance != Force::Cuff
            && fleeing
            && dist < TACKLE_DIST
            && officer.stagger <= 0.0
            && custody.knock_down(TACKLE_STUN)
        {
            officer.knocked = DIVE_SECS;
            officer.face_down = true;
            gun.damage.write(Damage {
                target: target.entity,
                amount: 5.0,
                dir: to,
            });
            continue;
        }
        if stance == Force::Taser
            && !target.in_car
            && speed > 1.0
            && officer.sees
            && dist < TASER_RANGE
            && officer.taser_in <= 0.0
            && officer.stagger <= 0.0
            && custody.immune <= 0.0
        {
            officer.taser_in = TASER_EVERY;
            person.kick(0.5);
            let hit = gun.rng.chance(TASER_CHANCE);
            let miss = Vec3::new(to.y, 0.0, -to.x) * 0.9 * officer.side;
            gun.taser(muzzle, if hit { chest_of } else { chest_of + miss });
            if hit && custody.knock_down(TASER_STUN) {
                gun.damage.write(Damage {
                    target: target.entity,
                    amount: 3.0,
                    dir: to,
                });
            }
        }
        if contact
            && stars >= 2
            && !target.in_car
            && !helpless
            && officer.baton_in <= 0.0
            && officer.stagger <= 0.0
        {
            officer.baton_in = BATON_EVERY;
            officer.strike = 0.35;
            gun.damage.write(Damage {
                target: target.entity,
                amount: BATON_DAMAGE,
                dir: to,
            });
        }
        let gun_up = stance == Force::Gun && officer.sees && dist <= FIRE_RANGE && !running;
        officer.aim = if gun_up { officer.aim + dt } else { 0.0 };
        if gun_up
            && !close_in
            && !helpless
            && officer.aim >= AIM_DELAY
            && officer.cooldown <= 0.0
            && officer.stagger <= 0.0
            // Seuls les plus proches qui le voient tirent en même temps.
            && ranks.iter().filter(|r| r.3).position(|r| r.0 == e)
                .is_some_and(|k| k < plan.shooters)
        {
            officer.cooldown = plan.fire_every * (0.75 + 0.5 * gun.rng.next_f32());
            person.kick(0.8);
            gun.shoot(
                Shot {
                    muzzle,
                    chance: hit_chance(dist, speed, plan.accuracy),
                    damage: plan.damage,
                    pitch: if officer.elite { 0.8 } else { 1.0 },
                },
                &target,
            );
        }

        let taser_up = stance == Force::Taser && dist < 10.0 && officer.sees;
        person.aim_pitch = 0.0;
        person.act = if officer.strike > 0.0 {
            Act::PunchRight
        } else if contact && close_in && !loose {
            Act::Grab
        } else if gun_up || (taser_up && !contact) {
            Act::Aim {
                long: officer.elite,
            }
        } else if officer.elite {
            Act::Carry
        } else {
            Act::Free
        };
    }
}

/// Avance d'un pas en se tournant vers la direction suivie. Faux si tout est bouché.
fn advance(
    tf: &mut Transform,
    officer: &mut Officer,
    walks: Option<&WalkMap>,
    spatial: &SpatialQuery,
    dir: Vec2,
    step: f32,
    pace: f32,
) -> bool {
    let pos = xz(tf.translation);
    let floor = officer.floor;
    let Some((next, d)) = steer_at(walks, spatial, pos, floor, dir, step, officer.side) else {
        return false;
    };
    tf.translation.x = next.x;
    tf.translation.z = next.y;
    if pace > 1.3 {
        officer.yaw = ease_angle(officer.yaw, yaw_to(d), TURN_RATE, step / pace);
        tf.rotation = facing(officer.yaw);
    }
    true
}

/// Près de l'aérogare, un agent a les pieds sur la marche ou l'étage où il est.
fn feet_on_floor(
    levels: Option<Res<crate::airfield::TerminalLevels>>,
    mut officers: Query<(&mut Transform, &mut Officer)>,
) {
    let Some(levels) = levels else { return };
    for (mut tf, mut officer) in &mut officers {
        let floor = levels
            .floor(officer.floor, xz(tf.translation))
            .unwrap_or(0.0);
        if officer.floor != floor {
            officer.floor = floor;
        }
        if floor > 0.0 {
            tf.translation.y = floor;
        }
    }
}

/// Branche les systèmes des agents dans la chaîne de la police.
pub(super) fn chain(app: &mut App) {
    app.add_systems(
        Update,
        (
            hand_out_weapons,
            follow_tracks,
            super::custody::struggle,
            super::custody::watch_player,
            dismount,
            officer_damage,
            officer_ai,
            crate::map::feet_on_kerb::<Officer>,
            feet_on_floor,
            super::custody::arrest,
        )
            .chain()
            .in_set(GameSet::Ai)
            .after(super::PursuitSet)
            .run_if(in_state(AppState::Playing)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_trail_leads_around_the_corner() {
        let mut trail = Trail::default();
        for k in 0..20 {
            trail.push(Vec2::new(k as f32, 0.0));
        }
        for k in 0..20 {
            trail.push(Vec2::new(19.0, k as f32));
        }
        // Un mur cache tout ce qui est après le coin.
        let seen = |p: Vec2| p.y < 1.0;
        let goal = trail.reachable(seen).expect("traces visibles");
        assert!(goal.x > 17.0 && goal.y < 1.0, "le coin : {goal}");
        assert_eq!(trail.reachable(|_| false), None);
        // Un saut (téléportation) efface les traces.
        trail.push(Vec2::new(500.0, 500.0));
        assert_eq!(trail.0.len(), 1);
    }

    #[test]
    fn yaw_and_facing_agree_with_the_model() {
        for d in [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::new(0.6, -0.8)] {
            let front = facing(yaw_to(d)) * Vec3::Z;
            assert!((front - Vec3::new(d.x, 0.0, d.y)).length() < 1e-5, "{d}");
        }
    }
}
