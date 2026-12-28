//! Les tirs qui visent le joueur : agents, passagers des voitures, hélicoptère et voyous des
//! missions passent tous par `Gunfire::shoot` (chance de toucher, trace, son, dégâts).

use bevy::audio::Volume;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::combat::GunShot;
use crate::combat::guns::{FxAssets, spawn_tracer};
use crate::core::{Damage, DrivenBy, GameRng, VehicleHealth};

/// Une balle qui touche une voiture conduite : le joueur protégé par la carrosserie ne prend que
/// cette part des dégâts, la voiture prend `CAR_DAMAGE` points.
const DRIVER_SHARE: f32 = 0.4;
const CAR_DAMAGE: f32 = 3.0;
/// Dispersion (m) d'une balle qui rate, autour de la cible.
const MISS_SPREAD: f32 = 1.8;
/// Anticipation (s) du déplacement de la cible.
const LEAD_SECS: f32 = 0.12;
/// Accroupi : hauteur de la poitrine par rapport au centre du corps debout, et chances de toucher.
const LOW_CHEST: f32 = -0.25;
const LOW_CHANCE: f32 = 0.7;
const SHOT_VOLUME: f32 = 0.6;
const HEAR_DIST: f32 = 90.0;

/// La cible des tireurs : le joueur, à pied ou au volant.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Target {
    pub entity: Entity,
    /// Centre du corps, ou de la voiture.
    pub pos: Vec3,
    pub velocity: Vec3,
    pub in_car: bool,
    /// Accroupi : plus difficile à toucher, et caché par une voiture.
    pub low: bool,
}

impl Target {
    /// Le point visé : la poitrine, plus bas s'il est accroupi.
    pub fn chest(&self) -> Vec3 {
        self.pos + Vec3::Y * if self.low { LOW_CHEST } else { 0.3 }
    }
}

/// Un tir : d'où, avec quelle probabilité de toucher, pour combien de dégâts, à quelle hauteur
/// de son (1 : pistolet).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Shot {
    pub muzzle: Vec3,
    pub chance: f32,
    pub damage: f32,
    pub pitch: f32,
}

#[derive(SystemParam)]
pub(crate) struct Gunfire<'w, 's> {
    commands: Commands<'w, 's>,
    fx: Option<Res<'w, FxAssets>>,
    assets: Res<'w, AssetServer>,
    pub damage: MessageWriter<'w, Damage>,
    shots: MessageWriter<'w, GunShot>,
    pub rng: ResMut<'w, GameRng>,
    car_hp: Query<'w, 's, &'static mut VehicleHealth, With<DrivenBy>>,
}

impl Gunfire<'_, '_> {
    /// Tire sur `target` ; renvoie vrai si la balle a touché.
    pub fn shoot(&mut self, shot: Shot, target: &Target) -> bool {
        let aimed =
            target.pos + target.velocity.with_y(0.0) * LEAD_SECS + target.chest() - target.pos;
        let ease = if target.low { LOW_CHANCE } else { 1.0 };
        let hit = self.rng.chance(shot.chance * ease);
        let dir = (aimed - shot.muzzle).with_y(0.0).normalize_or(Vec3::NEG_Z);
        let end = if hit {
            aimed
        } else {
            let side = Vec3::new(-dir.z, 0.0, dir.x);
            let off = (self.rng.next_f32() - 0.5) * 2.0;
            // Jamais au ras du corps : une balle qui rate se voit passer à côté.
            aimed + side * (off + 0.35 * off.signum()) * MISS_SPREAD + dir * 6.0
        };
        if let Some(fx) = &self.fx {
            spawn_tracer(&mut self.commands, fx, shot.muzzle, end);
        }
        if hit {
            self.damage.write(Damage {
                target: target.entity,
                amount: shot.damage * if target.in_car { DRIVER_SHARE } else { 1.0 },
                dir: dir.xz(),
            });
            if target.in_car {
                for mut hp in &mut self.car_hp {
                    hp.hp = (hp.hp - CAR_DAMAGE).max(0.0);
                }
            }
        }
        self.shots.write(GunShot { pos: shot.muzzle });
        let dist = shot.muzzle.distance(target.pos);
        self.sound("sounds/shot_pistol.ogg", SHOT_VOLUME, shot.pitch, dist);
        hit
    }

    /// Décharge du pistolet électrique, de `muzzle` à `end`.
    pub fn taser(&mut self, muzzle: Vec3, end: Vec3) {
        if let Some(fx) = &self.fx {
            spawn_tracer(&mut self.commands, fx, muzzle, end);
        }
        self.sound("sounds/shot_pistol.ogg", 0.25, 2.4, muzzle.distance(end));
    }

    fn sound(&mut self, path: &'static str, volume: f32, pitch: f32, dist: f32) {
        let volume = volume * (1.0 - dist / HEAR_DIST).clamp(0.0, 1.0);
        if volume <= 0.0 {
            return;
        }
        self.commands.spawn((
            AudioPlayer::new(self.assets.load(path)),
            PlaybackSettings::DESPAWN
                .with_volume(Volume::Linear(volume))
                .with_speed(pitch * (0.92 + 0.16 * self.rng.next_f32())),
        ));
    }
}
