//! Le butin d'une banque : un sac sur le dos, pas encore de l'argent. Il devient le sien quand la
//! police l'a perdu. Arrêté ou abattu avant, il perd tout. À pied, le sac le ralentit.

use bevy::prelude::*;

use crate::core::{
    AppState, GameSet, Health, Money, Player, PlayerAction, PlayerBusted, PlayerMode, WantedLevel,
};
use crate::input::feedback::Notice;
use crate::npc::pigeons::Shape;
use crate::session::logic::format_money;
use crate::session::{SaveNow, save::MAX_MONEY};

// --- Réglages -------------------------------------------------------------------------------

/// Sans étoile pendant ce temps (s), le butin est en sûreté.
const SAFE_SECS: f32 = 4.0;
/// Vitesse de course avec le sac, par rapport à la normale.
const LOADED: f32 = 0.84;
/// Le sac, sur le dos du joueur dont le `Transform` est au milieu du corps (m) ; à terre, avec lui.
const ON_BACK: Vec3 = Vec3::new(0.0, 0.22, 0.27);
const ON_GROUND: Vec3 = Vec3::new(0.55, -0.74, 0.25);

// --- Règles, sans ECS -----------------------------------------------------------------------

/// Le butin porté (€) et depuis combien de temps la police l'a perdu (s).
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct Haul {
    euros: u32,
    quiet: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fate {
    Safe(u32),
    Lost(u32),
}

impl Haul {
    pub(crate) fn add(&mut self, euros: u32) {
        self.euros = self.euros.saturating_add(euros);
        self.quiet = 0.0;
    }

    /// Ce qu'il y a dans le sac, s'il en porte un.
    pub(crate) fn carried(&self) -> Option<u32> {
        (self.euros > 0).then_some(self.euros)
    }

    /// Facteur sur la vitesse de course.
    pub(crate) fn pace(&self) -> f32 {
        if self.euros > 0 { LOADED } else { 1.0 }
    }

    fn step(&mut self, hunted: bool, caught: bool, dt: f32) -> Option<Fate> {
        let euros = self.carried()?;
        self.quiet = if hunted { 0.0 } else { self.quiet + dt };
        let fate = if caught {
            Fate::Lost(euros)
        } else if self.quiet >= SAFE_SECS {
            Fate::Safe(euros)
        } else {
            return None;
        };
        *self = Haul::default();
        Some(fate)
    }
}

// --- Dans le jeu ----------------------------------------------------------------------------

#[derive(Component)]
struct Duffel;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Haul>()
        .add_systems(OnEnter(AppState::MainMenu), |mut h: ResMut<Haul>| {
            *h = Haul::default();
        })
        .add_systems(OnEnter(AppState::Playing), build)
        .add_systems(
            Update,
            settle
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            wear.after(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        );
}

/// Un sac de sport noir, ses deux poignées et sa bandoulière.
fn build(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let (cloth, strap) = (
        Color::srgb(0.035, 0.037, 0.04),
        Color::srgb(0.10, 0.10, 0.09),
    );
    let mut bag = Shape::default();
    bag.blob(Vec3::ZERO, Vec3::new(0.31, 0.15, 0.14), 0.0, |_| cloth);
    for x in [-0.13, 0.13] {
        for i in 0..=16 {
            let a = std::f32::consts::TAU * i as f32 / 16.0;
            bag.blob(
                Vec3::new(x, a.sin() * 0.145, a.cos() * 0.135),
                Vec3::new(0.018, 0.02, 0.02),
                0.0,
                |_| strap,
            );
        }
    }
    commands.spawn((
        Name::new("Sac de butin"),
        Duffel,
        DespawnOnExit(AppState::Playing),
        Mesh3d(meshes.add(bag.mesh())),
        MeshMaterial3d(materials.add(StandardMaterial {
            perceptual_roughness: 0.9,
            ..default()
        })),
        Transform::default(),
        Visibility::Hidden,
    ));
}

/// En sûreté, ou perdu.
fn settle(
    time: Res<Time>,
    wanted: Res<WantedLevel>,
    mut busted: MessageReader<PlayerBusted>,
    player: Query<&Health, With<Player>>,
    mut haul: ResMut<Haul>,
    mut money: ResMut<Money>,
    mut notices: MessageWriter<Notice>,
    mut save: MessageWriter<SaveNow>,
) {
    let arrested = busted.read().count() > 0;
    if haul.carried().is_none() {
        return;
    }
    let down = player.iter().any(|h| h.hp <= 0.0);
    match haul.step(wanted.stars > 0, arrested || down, time.delta_secs()) {
        Some(Fate::Safe(euros)) => {
            money.0 = money.0.saturating_add(euros).min(MAX_MONEY);
            notices.write(Notice(format!(
                "BUTIN EN SÛRETÉ : +{} €",
                format_money(euros)
            )));
            save.write(SaveNow);
            info!("BUTIN : {euros} € en sûreté");
        }
        Some(Fate::Lost(euros)) => {
            notices.write(Notice(format!("BUTIN PERDU : {} €", format_money(euros))));
            info!("BUTIN : {euros} € perdus");
        }
        None => {}
    }
}

/// Le sac sur le dos ; au volant, il est dans la voiture.
fn wear(
    haul: Res<Haul>,
    mode: Res<State<PlayerMode>>,
    action: Res<PlayerAction>,
    player: Query<&Transform, (With<Player>, Without<Duffel>)>,
    mut bag: Single<(&mut Transform, &mut Visibility), With<Duffel>>,
) {
    let place = player
        .single()
        .ok()
        .filter(|_| haul.carried().is_some() && *mode.get() == PlayerMode::OnFoot);
    bag.1.set_if_neq(if place.is_some() {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    if let Some(tf) = place {
        let down = action.pose.incapacitated();
        let (at, tilt) = if down {
            (ON_GROUND, 0.0)
        } else {
            (ON_BACK, 0.45) // en travers du dos
        };
        *bag.0 = Transform::from_translation(tf.translation + tf.rotation * at)
            .with_rotation(tf.rotation * Quat::from_rotation_z(tilt));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loot_is_his_once_the_police_lose_him() {
        let mut haul = Haul::default();
        assert_eq!((haul.carried(), haul.pace()), (None, 1.0));
        haul.add(8000);
        assert!(haul.pace() < 1.0);
        assert_eq!(haul.step(true, false, 60.0), None, "poursuivi");
        assert_eq!(haul.step(false, false, SAFE_SECS * 0.6), None);
        // Repéré de nouveau : l'attente repart de zéro.
        assert_eq!(haul.step(true, false, 0.1), None);
        assert_eq!(haul.step(false, false, SAFE_SECS * 0.6), None);
        assert_eq!(
            haul.step(false, false, SAFE_SECS * 0.6),
            Some(Fate::Safe(8000))
        );
        assert_eq!(haul, Haul::default());
    }

    #[test]
    fn caught_he_loses_everything_once() {
        let mut haul = Haul::default();
        haul.add(3000);
        haul.add(500);
        assert_eq!(haul.step(false, true, 100.0), Some(Fate::Lost(3500)));
        assert_eq!(haul.step(false, true, 100.0), None);
    }
}
