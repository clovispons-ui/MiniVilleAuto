//! Lot 2 : où et combien faire apparaître voitures et piétons. Fonctions pures, sans ECS,
//! partagées par `traffic`, `npc` et la simulation de `sim.rs`.
//!
//! Trois défauts corrigés :
//! - les voitures étaient tirées rue par rue, sans regarder la longueur : une rue de 25 m en
//!   recevait autant qu'une avenue de 300 m. On tire maintenant un point au prorata de la
//!   longueur des voies qui tombent dans l'anneau (`Pieces`) ;
//! - aucune voiture n'apparaissait devant la caméra (la règle « assez loin pour ne pas être
//!   vue » ne s'appliquait jamais). Une apparition est permise partout où la caméra ne voit
//!   pas : derrière elle, trop loin, ou cachée par un immeuble (`View::sees`). L'anneau avance
//!   aussi dans le sens de la marche quand on roule vite (`spawn_center`) ;
//! - le nombre de piétons ne dépendait pas de la place : 44 sur 340 m de trottoir, c'est une
//!   foule. Il suit maintenant la longueur de trottoir proche (`ped_target`).

use bevy::math::Vec2;

use super::rules::WallGrid;

/// Demi-angle horizontal (rad) hors duquel rien n'est à l'écran. Le champ horizontal fait au
/// plus ~104° (58° vertical en 16/9, élargi de 7° en virage) : 1,1 rad laisse 11° de marge.
pub const SCREEN_HALF_ANGLE: f32 = 1.1;
/// Au-delà de cette distance (m), une voiture fait moins de 6 pixels de haut en 1080p : son
/// apparition ne se remarque pas.
pub const CAR_REACH: f32 = 260.0;
/// Même seuil pour un passant (1,75 m) : 13 pixels, fondus dans la brume et le décor.
pub const PED_REACH: f32 = 140.0;
/// Demi-longueur d'une voiture (m) : on vérifie ses deux bouts, pas seulement son centre.
const CAR_HALF: f32 = 2.4;
/// Pas d'échantillonnage des voies (m) pour découper les morceaux dans l'anneau.
const PIECE_STEP: f32 = 4.0;

/// Ce que voit la caméra, à plat.
#[derive(Debug, Clone, Copy)]
pub struct View {
    pub eye: Vec2,
    /// Direction du regard (normée).
    pub dir: Vec2,
    pub half_angle: f32,
    /// Caméra en altitude (avion, hélicoptère) : les toits ne cachent plus rien.
    pub above_roofs: bool,
    /// Joueur dans un intérieur : la ville n'est pas à l'écran.
    pub indoors: bool,
}

impl View {
    pub fn new(eye: Vec2, dir: Vec2) -> Self {
        Self {
            eye,
            dir: dir.normalize_or(Vec2::NEG_Y),
            half_angle: SCREEN_HALF_ANGLE,
            above_roofs: false,
            indoors: false,
        }
    }

    /// `p` est-il à l'écran : devant la caméra, à moins de `reach` mètres et pas derrière un mur ?
    pub fn sees(&self, walls: &WallGrid, p: Vec2, reach: f32) -> bool {
        if self.indoors {
            return false;
        }
        let to = p - self.eye;
        let d = to.length();
        if d > reach {
            return false;
        }
        if d < 1.0 {
            return true;
        }
        if self.dir.angle_to(to).abs() > self.half_angle {
            return false;
        }
        self.above_roofs || !walls.blocked(self.eye, p)
    }

    /// Une voiture en `pos`, tournée vers `dir`, est-elle visible, même en partie ?
    pub fn sees_car(&self, walls: &WallGrid, pos: Vec2, dir: Vec2) -> bool {
        [pos, pos + dir * CAR_HALF, pos - dir * CAR_HALF]
            .iter()
            .any(|&p| self.sees(walls, p, CAR_REACH))
    }

    pub fn sees_ped(&self, walls: &WallGrid, pos: Vec2) -> bool {
        self.sees(walls, pos, PED_REACH)
    }
}

/// Centre de l'anneau d'apparition : devant le joueur, de `lead` secondes de route, au plus
/// `max` mètres. À l'arrêt ou à pied, il reste presque sur le joueur.
pub fn spawn_center(me: Vec2, vel: Vec2, lead: f32, max: f32) -> Vec2 {
    me + (vel * lead).clamp_length_max(max)
}

/// Au-delà de cette vitesse apparente (m/s), le joueur a sauté d'un endroit à un autre
/// (intérieur, téléportation) : ce n'est pas une vitesse.
const JUMP_SPEED: f32 = 120.0;

/// Vitesse du joueur estimée d'après ses positions successives, lissée.
#[derive(Debug, Default, Clone, Copy)]
pub struct Motion {
    last: Option<Vec2>,
    pub vel: Vec2,
}

impl Motion {
    pub fn update(&mut self, pos: Vec2, dt: f32) -> Vec2 {
        if let Some(last) = self.last
            && dt > 0.0
        {
            let v = (pos - last) / dt;
            self.vel = if v.length() > JUMP_SPEED {
                Vec2::ZERO
            } else {
                self.vel.lerp(v, 0.5)
            };
        }
        self.last = Some(pos);
        self.vel
    }
}

/// Un morceau de voie (ou de trottoir) dans l'anneau : laquelle (`key`), où il commence le long
/// d'elle (m) et sa longueur (m).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub key: usize,
    pub start: f32,
    pub len: f32,
}

/// Les morceaux de lignes qui tombent dans l'anneau [`min`, `max`] autour de `center`, pour un
/// tirage au prorata de la longueur.
#[derive(Debug, Default)]
pub struct Pieces {
    pub list: Vec<Piece>,
    total: f32,
}

impl Pieces {
    pub fn in_ring<'a>(
        lines: impl IntoIterator<Item = (usize, &'a [Vec2])>,
        center: Vec2,
        min: f32,
        max: f32,
    ) -> Self {
        let mut list = Vec::new();
        for (key, pts) in lines {
            let mut run: Option<f32> = None;
            let mut along = 0.0;
            for w in pts.windows(2) {
                let len = w[0].distance(w[1]);
                let n = (len / PIECE_STEP).ceil().max(1.0) as usize;
                for i in 0..n {
                    let t = (i as f32 + 0.5) / n as f32;
                    let d = w[0].lerp(w[1], t).distance(center);
                    let at = along + len * i as f32 / n as f32;
                    let inside = (min..=max).contains(&d);
                    match (inside, run) {
                        (true, None) => run = Some(at),
                        (false, Some(s)) => {
                            list.push(Piece {
                                key,
                                start: s,
                                len: at - s,
                            });
                            run = None;
                        }
                        _ => {}
                    }
                }
                along += len;
            }
            if let Some(s) = run {
                list.push(Piece {
                    key,
                    start: s,
                    len: along - s,
                });
            }
        }
        list.retain(|p| p.len > 0.0);
        let total = list.iter().map(|p| p.len).sum();
        Self { list, total }
    }

    /// Longueur totale (m).
    pub fn total(&self) -> f32 {
        self.total
    }

    /// Ligne et distance le long d'elle (m), tirées au prorata de la longueur (`roll` dans [0, 1[).
    pub fn pick(&self, roll: f32) -> Option<(usize, f32)> {
        let mut left = roll.clamp(0.0, 1.0) * self.total;
        for p in &self.list {
            if left <= p.len {
                return Some((p.key, p.start + left));
            }
            left -= p.len;
        }
        self.list.last().map(|p| (p.key, p.start + p.len))
    }
}

/// Piétons visés par 100 m de trottoir à portée, et bornes. Avant : 44 partout.
pub const PEDS_PER_100M: f32 = 1.4;
pub const PEDS_MIN: usize = 8;
pub const PEDS_MAX: usize = 50;

/// Nombre de piétons visé pour `sidewalk` mètres de trottoir à portée du joueur.
pub fn ped_target(sidewalk: f32) -> usize {
    ((sidewalk / 100.0 * PEDS_PER_100M).round() as usize).clamp(PEDS_MIN, PEDS_MAX)
}

/// Pas de nouvelle apparition là où il y a déjà ce nombre de personnes à moins de
/// `CROWD_RADIUS` : un groupe de deux de plus n'y fait pas une foule.
pub const CROWD_RADIUS: f32 = 8.0;
pub const CROWD_SPAWN_MAX: usize = 2;

/// Un passant ne s'arrête pas (téléphone, pause) là où il y a déjà ce nombre d'autres
/// personnes à moins de `CROWD_RADIUS` : on ne fait pas de pause au milieu d'un coin animé.
pub const PAUSE_CROWD: usize = 2;

/// Peut-il faire une pause en `pos` (`people` : tout le monde, lui compris) ?
pub fn quiet_spot(pos: Vec2, people: &[Vec2]) -> bool {
    people
        .iter()
        .filter(|&&q| q != pos && q.distance(pos) < CROWD_RADIUS)
        .count()
        < PAUSE_CROWD
}

/// Taille d'attroupement (personnes à moins de `CROWD_RADIUS`, la personne comprise) à partir de
/// laquelle un passant hors de vue s'en va (il entre dans un immeuble). Au-delà de 6, la rue
/// fait foule ; éclaircir dès 5 laisse de la marge aux attroupements qui se forment à l'écran.
pub const CROWD_THIN: usize = 5;

/// Le passant en `pos` est-il dans un attroupement à éclaircir (`people` : tout le monde) ?
pub fn crowded(pos: Vec2, people: &[Vec2]) -> bool {
    people
        .iter()
        .filter(|&&q| q.distance(pos) < CROWD_RADIUS)
        .count()
        >= CROWD_THIN
}

/// Peut-on faire apparaître un groupe en `at`, vu les personnes déjà là (`people`) ?
pub fn crowd_ok(people: &[Vec2], at: Vec2) -> bool {
    people
        .iter()
        .filter(|p| p.distance(at) < CROWD_RADIUS)
        .count()
        < CROWD_SPAWN_MAX
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    fn block(x0: f32, x1: f32, z0: f32, z1: f32) -> WallGrid {
        let r = [v(x0, z0), v(x1, z0), v(x1, z1), v(x0, z1)];
        WallGrid::new((0..4).map(|i| (r[i], r[(i + 1) % 4])), 20.0)
    }

    #[test]
    fn the_camera_sees_in_front_only_and_not_through_walls() {
        let walls = block(40.0, 80.0, 10.0, 60.0);
        let view = View::new(v(0.0, 0.0), v(1.0, 0.0));
        assert!(view.sees(&walls, v(100.0, 0.0), CAR_REACH), "rue dégagée");
        assert!(!view.sees(&walls, v(-100.0, 0.0), CAR_REACH), "derrière");
        assert!(!view.sees(&walls, v(300.0, 0.0), CAR_REACH), "trop loin");
        assert!(
            !view.sees(&walls, v(100.0, 40.0), CAR_REACH),
            "derrière l'immeuble"
        );
        let mut high = view;
        high.above_roofs = true;
        assert!(high.sees(&walls, v(100.0, 40.0), CAR_REACH), "vu d'avion");
        let mut inside = view;
        inside.indoors = true;
        assert!(!inside.sees(&walls, v(10.0, 0.0), CAR_REACH));
        // Une voiture dont seul le nez dépasse du coin est déjà visible.
        let corner = block(40.0, 80.0, -60.0, -1.0);
        let pos = v(60.0, -3.4);
        assert!(!view.sees(&corner, pos, CAR_REACH));
        assert!(view.sees_car(&corner, v(82.0, -3.0), v(0.0, 1.0)));
    }

    #[test]
    fn the_ring_moves_ahead_when_driving_fast() {
        let me = v(10.0, 0.0);
        assert_eq!(spawn_center(me, Vec2::ZERO, 5.0, 90.0), me);
        assert_eq!(spawn_center(me, v(14.0, 0.0), 5.0, 90.0), v(80.0, 0.0));
        assert_eq!(spawn_center(me, v(0.0, 40.0), 5.0, 90.0), v(10.0, 90.0));
    }

    /// Le tirage se fait au mètre : une rue courte n'est pas favorisée.
    #[test]
    fn picks_follow_length_not_street_count() {
        let short = [v(0.0, 150.0), v(30.0, 150.0)];
        let long = [v(-150.0, -150.0), v(150.0, -150.0)];
        let lines = [(0, &short[..]), (1, &long[..])];
        let pieces = Pieces::in_ring(lines, Vec2::ZERO, 0.0, 1000.0);
        assert!((pieces.total() - 330.0).abs() < 0.5);
        let n = 3300;
        let on_short = (0..n)
            .filter(|i| pieces.pick(*i as f32 / n as f32).is_some_and(|p| p.0 == 0))
            .count();
        assert!((290..=310).contains(&on_short), "{on_short}");
        // Seule la partie dans l'anneau compte : la longue rue est coupée.
        let ring = Pieces::in_ring([(1, &long[..])], Vec2::ZERO, 0.0, 170.0);
        assert!(
            ring.total() > 140.0 && ring.total() < 175.0,
            "{}",
            ring.total()
        );
        let (_, at) = ring.pick(0.5).unwrap();
        assert!((at - 150.0).abs() < 10.0, "{at}");
    }

    #[test]
    fn motion_is_smoothed_and_ignores_jumps() {
        let mut m = Motion::default();
        assert_eq!(m.update(v(0.0, 0.0), 0.5), Vec2::ZERO);
        m.update(v(7.0, 0.0), 0.5);
        let vel = m.update(v(14.0, 0.0), 0.5);
        assert!(vel.x > 9.0 && vel.x <= 14.0, "{vel}");
        assert_eq!(m.update(v(900.0, 0.0), 0.5), Vec2::ZERO, "saut");
    }

    #[test]
    fn ped_count_follows_the_sidewalk_length() {
        assert_eq!(ped_target(0.0), PEDS_MIN);
        assert_eq!(ped_target(340.0), PEDS_MIN);
        assert_eq!(ped_target(1500.0), 21);
        assert_eq!(ped_target(2800.0), 39);
        assert_eq!(ped_target(9000.0), PEDS_MAX);
    }

    #[test]
    fn no_pause_in_a_busy_corner() {
        let me = v(0.0, 0.0);
        assert!(quiet_spot(me, &[me, v(3.0, 0.0), v(20.0, 0.0)]));
        assert!(!quiet_spot(me, &[me, v(3.0, 0.0), v(-4.0, 1.0)]));
    }

    #[test]
    fn a_crowd_gets_thinned() {
        let few: Vec<Vec2> = (0..CROWD_THIN - 1).map(|i| v(i as f32, 0.0)).collect();
        assert!(!crowded(v(0.0, 0.0), &few));
        let mut more = few.clone();
        more.push(v(2.0, 3.0));
        assert!(crowded(v(0.0, 0.0), &more));
        assert!(!crowded(v(30.0, 0.0), &more), "loin de l'attroupement");
    }

    #[test]
    fn no_spawn_into_a_crowd() {
        let people = [v(0.0, 0.0), v(3.0, 0.0), v(20.0, 0.0)];
        assert!(!crowd_ok(&people, v(1.0, 1.0)));
        assert!(crowd_ok(&people, v(18.0, 0.0)));
    }
}
