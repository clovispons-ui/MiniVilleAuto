//! Les alertes : un danger partagé par toute la rue. Avant, chaque passant fuyait pour son compte,
//! loin de la dernière chose qui l'avait effrayé, et la foule courait dans tous les sens. Ici le
//! danger a un centre, un rayon et un sens de fuite communs : tout le monde s'en éloigne et
//! personne n'y revient tant qu'il dure. Aucune dépendance à Bevy hors `Resource`.

use bevy::math::Vec2;
use bevy::prelude::Resource;

/// Deux sources plus proches que ça (m) sont le même danger. Son centre ne suit la source que
/// lorsqu'elle s'en est éloignée de `DRIFT` m : la foule ne change pas d'avis à chaque pas.
const MERGE: f32 = 32.0;
const DRIFT: f32 = 14.0;
/// Poids du sens de fuite commun face à l'éloignement du centre (0 : chacun droit devant lui).
/// Sous 1, même quelqu'un qui est du mauvais côté s'éloigne du danger.
const FLOW: f32 = 0.6;
/// Dangers suivis en même temps, au plus.
const MAX_ALERTS: usize = 6;

/// Ce qu'on fuit : un point, et le sens où part la foule (nul : tout droit à l'opposé).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Danger {
    pub at: Vec2,
    pub flow: Vec2,
}

impl Danger {
    /// Un danger sans sens de fuite particulier.
    pub fn at(at: Vec2) -> Self {
        Self {
            at,
            flow: Vec2::ZERO,
        }
    }

    /// À quel point on est à l'abri en `p` (m) : plus c'est grand, mieux c'est. Fuir, c'est faire
    /// monter ce nombre.
    pub fn safety(&self, p: Vec2) -> f32 {
        p.distance(self.at) + FLOW * (p - self.at).dot(self.flow)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Alert {
    pub danger: Danger,
    /// On fuit à moins de `radius` m du centre.
    pub radius: f32,
    /// Numéro du danger : un curieux ne s'arrête qu'une fois pour chacun.
    pub id: u32,
    left: f32,
}

#[derive(Resource, Default)]
pub struct Alerts {
    list: Vec<Alert>,
    last_id: u32,
}

impl Alerts {
    /// Un danger en `at`, ressenti à `radius` m pendant `secs`. `flow` : sens de fuite, s'il y en
    /// a un (loin des voitures de police).
    pub fn raise(&mut self, at: Vec2, radius: f32, secs: f32, flow: Vec2) {
        let near = |a: &&mut Alert| a.danger.at.distance(at) < MERGE;
        if let Some(a) = self.list.iter_mut().find(near) {
            let moved = a.danger.at.distance(at) > DRIFT;
            if moved {
                a.danger.at = at;
            }
            if flow != Vec2::ZERO && (moved || a.danger.flow == Vec2::ZERO) {
                a.danger.flow = flow;
            }
            a.radius = a.radius.max(radius);
            a.left = a.left.max(secs);
            return;
        }
        if self.list.len() >= MAX_ALERTS {
            self.list.remove(0);
        }
        self.last_id += 1;
        self.list.push(Alert {
            danger: Danger { at, flow },
            radius,
            id: self.last_id,
            left: secs,
        });
    }

    pub fn tick(&mut self, dt: f32) {
        self.list.retain_mut(|a| {
            a.left -= dt;
            a.left > 0.0
        });
    }

    pub fn clear(&mut self) {
        self.list.clear();
    }

    /// Le danger dont on est le plus au cœur en `pos`, rayon élargi de `margin` m.
    pub fn around(&self, pos: Vec2, margin: f32) -> Option<&Alert> {
        self.list
            .iter()
            .map(|a| (a.danger.at.distance(pos) - a.radius, a))
            .filter(|(d, _)| *d < margin)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, a)| a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    #[test]
    fn shots_from_a_walking_shooter_are_one_steady_danger() {
        let mut alerts = Alerts::default();
        for i in 0..20 {
            alerts.raise(v(i as f32 * 0.6, 0.0), 32.0, 10.0, Vec2::ZERO);
        }
        assert_eq!(alerts.list.len(), 1);
        assert_eq!(
            alerts.list[0].danger.at,
            Vec2::ZERO,
            "le centre ne bouge pas"
        );
        alerts.raise(v(20.0, 0.0), 32.0, 10.0, Vec2::ZERO);
        assert_eq!(alerts.list.len(), 1);
        assert_eq!(alerts.list[0].danger.at, v(20.0, 0.0), "puis il suit");
        alerts.raise(v(200.0, 0.0), 32.0, 10.0, Vec2::ZERO);
        assert_eq!(alerts.list.len(), 2, "loin : un autre danger");
    }

    #[test]
    fn a_danger_reaches_its_radius_and_ends() {
        let mut alerts = Alerts::default();
        alerts.raise(Vec2::ZERO, 30.0, 5.0, Vec2::ZERO);
        assert!(alerts.around(v(29.0, 0.0), 0.0).is_some());
        assert!(alerts.around(v(40.0, 0.0), 0.0).is_none());
        assert!(alerts.around(v(40.0, 0.0), 15.0).is_some());
        alerts.tick(4.0);
        assert!(alerts.around(Vec2::ZERO, 0.0).is_some());
        alerts.tick(2.0);
        assert!(alerts.around(Vec2::ZERO, 0.0).is_none());
    }

    /// Les voitures de police arrivent par l'ouest : autour du joueur tout le monde part vers
    /// l'est, et de l'autre côté on s'éloigne quand même du danger.
    #[test]
    fn the_crowd_shares_one_way_out() {
        let danger = Danger {
            at: Vec2::ZERO,
            flow: Vec2::X,
        };
        let goes_east = |x: f32| danger.safety(v(x + 1.0, 4.0)) > danger.safety(v(x - 1.0, 4.0));
        assert!(goes_east(0.0) && goes_east(10.0) && goes_east(-2.0));
        assert!(!goes_east(-20.0), "pas vers la police");
    }
}
