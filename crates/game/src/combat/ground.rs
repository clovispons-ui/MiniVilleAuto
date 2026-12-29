//! Le sol sous un tir, une grenade ou une explosion : chaussée (y = 0), dalle du trottoir, ou eau
//! en contrebas des quais. Dans l'aérogare, le plancher de l'étage est aussi un plafond.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::rules;
use crate::airfield::{TerminalLevels, UNDERSIDE};
use crate::core::MapData;
use crate::map::{Kerb, over_water, water_y};

#[derive(SystemParam)]
pub(crate) struct Ground<'w> {
    map: Option<Res<'w, MapData>>,
    kerb: Option<Res<'w, Kerb>>,
    levels: Option<Res<'w, TerminalLevels>>,
}

/// Où un tir touche le sol.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GroundHit {
    pub dist: f32,
    /// Vers où se tourne ce qui est touché : le haut, ou le bas pour un plafond.
    pub normal: Vec3,
    /// C'est de l'eau : elle ne garde ni trou ni brûlure.
    pub water: bool,
}

impl Ground<'_> {
    fn water(&self, p: Vec2) -> Option<f32> {
        self.map
            .as_ref()
            .is_some_and(|m| over_water(m, p.into()))
            .then(water_y)
    }

    fn slab(&self, p: Vec2) -> f32 {
        self.kerb.as_ref().map_or(0.0, |k| k.height(p.into()))
    }

    /// Hauteur du sol en `p` (m), et vrai si c'est de l'eau.
    pub fn at(&self, p: Vec2) -> (f32, bool) {
        self.water(p)
            .map_or_else(|| (self.slab(p), false), |y| (y, true))
    }

    /// Le sol sous quelqu'un ou quelque chose à `y` m : comme `at`, étage de l'aérogare et cabines
    /// compris.
    pub fn below(&self, p: Vec3) -> (f32, bool) {
        self.upstairs(p.y, p.xz())
            .map_or_else(|| self.at(p.xz()), |y| (y, false))
    }

    /// Plancher sous `p`, pour ce qui est à `y` m, s'il est plus haut que la rue.
    fn upstairs(&self, y: f32, p: Vec2) -> Option<f32> {
        let floor = self.levels.as_ref()?.floor(y, p)?;
        (floor > 0.5 && floor <= y + 0.3).then_some(floor)
    }

    /// À combien (m) le rayon `from` + `dir` (unitaire) touche le plafond du rez-de-chaussée de
    /// l'aérogare, s'il monte : le plancher de l'étage n'a pas de collider.
    pub fn ceiling(&self, from: Vec3, dir: Vec3) -> Option<f32> {
        let levels = self.levels.as_ref()?;
        overhead(from, dir, UNDERSIDE).filter(|dist| levels.covered((from + dir * *dist).xz()))
    }

    /// Où le rayon `from` + `dir` (unitaire) touche le sol s'il descend, ou un plafond s'il monte.
    pub fn hit(&self, from: Vec3, dir: Vec3) -> Option<GroundHit> {
        // À l'étage : le plancher d'abord, là où le rayon le traverse.
        if let Some(floor) = self.upstairs(from.y, from.xz())
            && let Some(dist) = rules::ground_hit(from.y - floor, dir.y)
            && self.upstairs(floor + 0.5, (from + dir * dist).xz()) == Some(floor)
        {
            return Some(GroundHit {
                dist,
                normal: Vec3::Y,
                water: false,
            });
        }
        if let Some(dist) = self.ceiling(from, dir) {
            return Some(GroundHit {
                dist,
                normal: Vec3::NEG_Y,
                water: false,
            });
        }
        reach(from, dir, |p| self.at(p))
    }
}

/// À combien (m) un rayon qui monte depuis dessous atteint la hauteur `y`.
fn overhead(from: Vec3, dir: Vec3, y: f32) -> Option<f32> {
    (dir.y > 1e-4 && from.y < y).then_some((y - from.y) / dir.y)
}

/// Le rayon descend jusqu'à y = 0 ; ce qu'il trouve là décide de la hauteur où il s'arrête.
fn reach(from: Vec3, dir: Vec3, ground: impl Fn(Vec2) -> (f32, bool)) -> Option<GroundHit> {
    let street = rules::ground_hit(from.y, dir.y)?;
    let (y, water) = ground((from + dir * street).xz());
    Some(GroundHit {
        dist: (from.y - y).max(0.0) / -dir.y,
        normal: Vec3::Y,
        water,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shot_stops_on_the_pavement_the_street_or_the_water() {
        let dir = Vec3::new(1.0, -1.0, 0.0).normalize();
        let drop = |ground: fn(Vec2) -> (f32, bool)| {
            let from = Vec3::new(0.0, 2.0, 0.0);
            let hit = reach(from, dir, ground).expect("il descend");
            ((from + dir * hit.dist).y, hit.water)
        };
        let near = |(y, water): (f32, bool), want: f32| (y - want).abs() < 1e-4 && !water;
        assert!(near(drop(|_| (0.0, false)), 0.0));
        assert!(near(drop(|_| (0.15, false)), 0.15));
        let (y, water) = drop(|_| (-6.0, true));
        assert!((y + 6.0).abs() < 1e-4 && water, "la Seine est 6 m plus bas");
        assert_eq!(reach(Vec3::Y, Vec3::X, |_| (0.0, false)), None);
    }

    #[test]
    fn only_what_climbs_from_below_meets_a_ceiling() {
        let up = Vec3::new(1.0, 1.0, 0.0).normalize();
        let dist = overhead(Vec3::Y, up, 3.0).expect("il monte");
        assert!(((Vec3::Y + up * dist).y - 3.0).abs() < 1e-4);
        assert_eq!(overhead(Vec3::Y, Vec3::NEG_Y, 3.0), None, "il descend");
        assert_eq!(overhead(Vec3::Y * 3.4, up, 3.0), None, "déjà à l'étage");
    }
}
