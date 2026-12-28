//! Modèles d'armes procéduraux, en fonctions pures et dans un repère commun.
//!
//! Les proportions et les primitives s'inspirent de `src/characters/guns.js` du dépôt
//! GTA-Times-Square, commit `46247fd70c84b1059c1e2bbf3e3291f36e0c8fdb` (MIT).

mod arms;
mod geometry;
pub(crate) mod render;
mod weapons;

pub(crate) use arms::build_arms;

pub(crate) use weapons::build_weapon;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum WeaponKind {
    Knife,
    Pistol,
    SubmachineGun,
    Shotgun,
    AssaultRifle,
    SniperRifle,
    RocketLauncher,
    Grenade,
}

impl WeaponKind {
    pub const ALL: [Self; 8] = [
        Self::Knife,
        Self::Pistol,
        Self::SubmachineGun,
        Self::Shotgun,
        Self::AssaultRifle,
        Self::SniperRifle,
        Self::RocketLauncher,
        Self::Grenade,
    ];

    pub const PLAYER_WEAPONS: [Self; 8] = [
        Self::Pistol,
        Self::SubmachineGun,
        Self::Shotgun,
        Self::Knife,
        Self::AssaultRifle,
        Self::SniperRifle,
        Self::RocketLauncher,
        Self::Grenade,
    ];

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Knife => "Couteau",
            Self::Pistol => "Pistolet",
            Self::SubmachineGun => "Pistolet-mitrailleur",
            Self::Shotgun => "Fusil à pompe",
            Self::AssaultRifle => "Fusil d'assaut",
            Self::SniperRifle => "Fusil de précision",
            Self::RocketLauncher => "Lance-roquettes",
            Self::Grenade => "Grenade",
        }
    }

    #[cfg(test)]
    pub const fn is_firearm(self) -> bool {
        matches!(
            self,
            Self::Pistol
                | Self::SubmachineGun
                | Self::Shotgun
                | Self::AssaultRifle
                | Self::SniperRifle
                | Self::RocketLauncher
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum PartNode {
    Root,
    Slide,
    Magazine,
    FrontSight,
    RearSight,
    Rocket,
    /// Canon : caché quand l'œil est dans l'optique, sinon on le verrait dans le verre.
    Barrel,
    Optic,
    /// Mains gantées et manches, en première personne seulement.
    Arm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Surface {
    Polymer,
    DarkSteel,
    Steel,
    Aluminum,
    Wood,
    Rubber,
    Brass,
    Blade,
    OlivePolymer,
    /// Finition sable du fusil d'assaut.
    Sand,
    Glove,
    Sleeve,
}

pub(crate) struct WeaponPart {
    pub(crate) node: PartNode,
    pub(crate) surface: Surface,
    pub(crate) mesh: crate::map::MeshData,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct WeaponPoints {
    pub(crate) right_grip: [f32; 3],
    pub(crate) trigger: [f32; 3],
    pub(crate) left_hand: Option<[f32; 3]>,
    pub(crate) muzzle: Option<[f32; 3]>,
    /// Où se place l'œil quand on vise : sur l'axe de l'optique, derrière elle.
    pub(crate) eye: Option<[f32; 3]>,
    pub(crate) optic: Option<Optic>,
}

/// Optique ronde : centre du verre arrière et rayon du verre (m, repère de l'arme).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Optic {
    pub(crate) lens: [f32; 3],
    pub(crate) radius: f32,
}

pub(crate) struct WeaponModel {
    pub(crate) kind: WeaponKind,
    pub(crate) parts: Vec<WeaponPart>,
    pub(crate) points: WeaponPoints,
}
