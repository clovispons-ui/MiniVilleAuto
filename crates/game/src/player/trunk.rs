//! Coffre de voiture : on ne porte que deux armes longues ; les autres restent dans le coffre de la
//! dernière voiture conduite. Derrière elle, G l'ouvre et on échange.
//!
//! Le coffre suit le joueur de voiture en voiture : perdre sa voiture ne fait pas perdre ses armes,
//! il faut seulement en reprendre une autre. Les règles sont des fonctions pures, testées en bas.

use bevy::prelude::*;

use super::Gesture;
use crate::combat::guns::Equipped;
use crate::combat::rules::WEAPONS;
use crate::core::{
    AppState, DrivenBy, GameSet, Model, Player, PlayerAction, PlayerMode, Vehicle, VehicleHealth,
};
use crate::input::Action;
use crate::input::feedback::Notice;
use crate::input::offers::{Offers, PRIORITY_CAR};
use crate::interior::{InteractSet, Prompt};
use crate::player::rig::pose::Act;
use crate::session::SaveNow;
use crate::session::estate::Gear;
use crate::vehicle::catalog::SPECS;
use crate::vehicle::fleet::Fleet;

// --- Réglages -------------------------------------------------------------------------------

/// Armes longues (à deux mains) qu'on porte sur soi.
pub(crate) const LONG_ON_BODY: usize = 2;
/// Où se tenir : à tant de mètres derrière le pare-chocs, et du milieu de la voiture. Assez large
/// pour rester sur le trottoir quand une autre voiture est garée juste derrière.
const BEHIND: (f32, f32) = (-0.4, 1.5);
const ASIDE: f32 = 1.4;
/// Longueur d'une voiture dont le modèle n'est pas encore chargé (m).
const CAR_LEN: f32 = 4.4;

// --- Règles, sans ECS -----------------------------------------------------------------------

/// Les armes longues que le joueur possède, dans l'ordre du catalogue.
pub(crate) fn long_arms(gear: &Gear) -> Vec<usize> {
    (0..WEAPONS.len())
        .filter(|&i| WEAPONS[i].two_handed && gear.owns_weapon(i))
        .collect()
}

fn on_body(gear: &Gear) -> Vec<usize> {
    let mut all = long_arms(gear);
    all.retain(|&i| gear.carries(i));
    all
}

/// Une arme longue de trop sur lui ? Celle qui part au coffre : la moins chère qu'il n'a pas en main.
fn one_too_many(gear: &Gear, in_hand: Option<usize>) -> Option<usize> {
    let carried = on_body(gear);
    if carried.len() <= LONG_ON_BODY {
        return None;
    }
    carried
        .into_iter()
        .filter(|&i| Some(i) != in_hand)
        .min_by_key(|&i| WEAPONS[i].price)
}

/// Passe l'arme `i` du corps au coffre, ou l'inverse. `false` : il en porte déjà assez.
fn swap(gear: &mut Gear, i: usize) -> bool {
    if gear.carries(i) {
        gear.trunk |= 1 << i;
    } else if on_body(gear).len() < LONG_ON_BODY {
        gear.trunk &= !(1 << i);
    } else {
        return false;
    }
    true
}

/// `me` se tient-il derrière une voiture placée en `car`, longue de `len` ?
fn behind(car: &Transform, len: f32, me: Vec3) -> bool {
    let local = car.rotation.inverse() * (me - car.translation);
    let back = local.z - len / 2.0;
    (BEHIND.0..=BEHIND.1).contains(&back) && local.x.abs() <= ASIDE && local.y.abs() < 1.5
}

// --- Dans le jeu ----------------------------------------------------------------------------

/// La voiture dont le coffre est au joueur, et la ligne choisie quand il est ouvert.
#[derive(Resource, Default)]
pub(crate) struct Trunk {
    pub(crate) car: Option<Entity>,
    pub(crate) line: Option<usize>,
    /// Fermé pendant cette image : la même touche ne fait pas autre chose.
    just_closed: bool,
}

impl Trunk {
    pub(crate) fn open(&self) -> bool {
        self.line.is_some() || self.just_closed
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Trunk>()
        .add_systems(OnEnter(AppState::MainMenu), |mut t: ResMut<Trunk>| {
            *t = Trunk::default();
        })
        .add_systems(
            Update,
            at_the_boot
                .in_set(GameSet::Input)
                .after(InteractSet)
                .before(super::BoardSet)
                .run_if(in_state(AppState::Playing)),
        )
        .add_systems(
            Update,
            (adopt, lighten)
                .in_set(GameSet::Simulation)
                .run_if(in_state(AppState::Playing)),
        );
}

/// La dernière voiture conduite devient la sienne.
fn adopt(
    mut trunk: ResMut<Trunk>,
    player: Single<Entity, With<Player>>,
    driven: Query<(Entity, &DrivenBy), (Added<DrivenBy>, With<Vehicle>, With<Model>)>,
) {
    if let Some((car, _)) = driven.iter().find(|(_, by)| by.0 == *player) {
        trunk.car = Some(car);
    }
}

/// Une troisième arme longue sur le dos : la moins chère part au coffre.
fn lighten(mut gear: ResMut<Gear>, equipped: Res<Equipped>, mut notices: MessageWriter<Notice>) {
    if !gear.is_changed() {
        return;
    }
    // Toutes d'un coup : ce système ne voit pas ses propres écritures à l'image suivante.
    while let Some(i) = one_too_many(&gear, equipped.0) {
        gear.trunk |= 1 << i;
        notices.write(Notice(format!(
            "{} : DANS LE COFFRE DE TA VOITURE",
            WEAPONS[i].name.to_uppercase()
        )));
        info!(
            "COFFRE : {} rangé, deux armes longues au plus",
            WEAPONS[i].name
        );
    }
}

/// G derrière sa voiture ouvre le coffre ; haut, bas et Entrée échangent une arme.
#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy
fn at_the_boot(
    mut keys: ResMut<ButtonInput<Action>>,
    mode: Res<State<PlayerMode>>,
    action: Res<PlayerAction>,
    fleet: Option<Res<Fleet>>,
    player: Single<&Transform, With<Player>>,
    cars: Query<(&Transform, &Model, Option<&VehicleHealth>), (With<Vehicle>, Without<Player>)>,
    mut trunk: ResMut<Trunk>,
    mut gear: ResMut<Gear>,
    mut equipped: ResMut<Equipped>,
    mut gesture: ResMut<Gesture>,
    (mut offers, mut prompt): (ResMut<Offers>, ResMut<Prompt>),
    (mut notices, mut save): (MessageWriter<Notice>, MessageWriter<SaveNow>),
    hands: OtherHands,
) {
    trunk.just_closed = false;
    let place = trunk
        .car
        .and_then(|e| cars.get(e).ok())
        .filter(|(car, model, health)| {
            let len = fleet
                .as_ref()
                .map_or(CAR_LEN, |f| f.size(SPECS[model.spec].body()).z);
            health.is_none_or(|h| h.hp > 0.0) && behind(car, len, player.translation)
        });
    let all = long_arms(&gear);
    let ready = *mode.get() == PlayerMode::OnFoot && !action.aiming && !hands.busy();
    let (Some((car, ..)), true, false) = (place, ready, all.is_empty()) else {
        trunk.line = None;
        return;
    };
    let Some(line) = trunk.line else {
        // Devant une planque, G sort une voiture du garage : la porte passe avant.
        if offers.list().iter().any(|o| o.action == Action::Garage) {
            return;
        }
        offers.offer(Action::Garage, PRIORITY_CAR, "Coffre");
        prompt.invite("G : ouvrir le coffre");
        if keys.just_pressed(Action::Garage) {
            keys.clear_just_pressed(Action::Garage);
            trunk.line = Some(0);
        }
        return;
    };
    gesture.wave(Act::Grab, 0.3, (car.translation - player.translation).xz());
    let close = [Action::Garage, Action::Interact, Action::Back];
    if close.iter().any(|&a| keys.just_pressed(a)) {
        close.iter().for_each(|&a| {
            keys.clear_just_pressed(a);
        });
        (trunk.line, trunk.just_closed) = (None, true);
        save.write(SaveNow);
        return;
    }
    let mut line = line.min(all.len() - 1);
    if keys.just_pressed(Action::MoveDown) {
        line = (line + 1) % all.len();
    }
    if keys.just_pressed(Action::MoveUp) {
        line = (line + all.len() - 1) % all.len();
    }
    trunk.line = Some(line);
    if keys.just_pressed(Action::Confirm) {
        let i = all[line];
        if swap(&mut gear, i) {
            if equipped.0 == Some(i) {
                equipped.0 = None;
            }
            let side = if gear.carries(i) { "prise" } else { "rangée" };
            info!("COFFRE : {} {side}", WEAPONS[i].name);
        } else {
            notices.write(Notice(format!(
                "{LONG_ON_BODY} ARMES LONGUES AU PLUS : RANGES-EN UNE"
            )));
        }
    }
}

/// Les mains prises par autre chose que le coffre.
#[derive(bevy::ecs::system::SystemParam)]
struct OtherHands<'w> {
    action: Res<'w, PlayerAction>,
    boarding: Res<'w, super::VehicleTransition>,
    scene: Res<'w, super::Cutscene>,
    riding: Res<'w, super::bike::Riding>,
    fishing: Res<'w, super::fishing::Fishing>,
}

impl OtherHands<'_> {
    fn busy(&self) -> bool {
        self.action.pose.incapacitated()
            || self.boarding.running()
            || self.scene.freezes()
            || self.riding.0.is_some()
            || self.fishing.active()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Toutes les armes, rien au coffre.
    fn arsenal() -> Gear {
        Gear {
            arms: (1 << WEAPONS.len()) - 1,
            ..Gear::default()
        }
    }

    #[test]
    fn two_long_arms_stay_on_the_body_the_cheapest_go_first() {
        let mut gear = arsenal();
        let held = long_arms(&gear)[0];
        let mut stowed = Vec::new();
        while let Some(i) = one_too_many(&gear, Some(held)) {
            gear.trunk |= 1 << i;
            stowed.push(WEAPONS[i].price);
        }
        assert_eq!(on_body(&gear).len(), LONG_ON_BODY);
        assert!(gear.carries(held), "l'arme en main reste");
        assert!(stowed.is_sorted(), "{stowed:?}");
        // Pistolet, couteau et grenades tiennent toujours dans les poches.
        let small = (0..WEAPONS.len()).filter(|&i| !WEAPONS[i].two_handed);
        assert!(small.clone().count() > 0 && small.into_iter().all(|i| gear.carries(i)));
    }

    /// Une vieille sauvegarde peut avoir cinq armes longues sur elle : tout est rangé d'un coup.
    #[test]
    fn an_old_save_is_sorted_out_in_one_frame() {
        let mut app = App::new();
        app.add_message::<Notice>()
            .insert_resource(arsenal())
            .init_resource::<Equipped>()
            .add_systems(Update, lighten);
        app.update();
        assert_eq!(on_body(app.world().resource::<Gear>()).len(), LONG_ON_BODY);
    }

    #[test]
    fn swapping_never_goes_over_the_limit() {
        let mut gear = arsenal();
        while let Some(i) = one_too_many(&gear, None) {
            gear.trunk |= 1 << i;
        }
        let all = long_arms(&gear);
        let inside = *all.iter().find(|&&i| !gear.carries(i)).expect("au coffre");
        assert!(!swap(&mut gear, inside), "déjà deux sur lui");
        let worn = *all.iter().find(|&&i| gear.carries(i)).expect("sur lui");
        assert!(swap(&mut gear, worn) && !gear.carries(worn));
        assert!(swap(&mut gear, inside) && gear.carries(inside));
        assert!(gear.owns_weapon(worn), "rangée, mais toujours à lui");
    }

    #[test]
    fn the_boot_opens_from_behind_only() {
        let car = Transform::from_xyz(10.0, 0.7, 5.0)
            .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
        // Avant vers -Z local : l'arrière est du côté +Z local.
        let at = |x: f32, z: f32| car.translation + car.rotation * Vec3::new(x, 0.2, z);
        assert!(behind(&car, 4.4, at(0.0, 2.9)));
        assert!(behind(&car, 4.4, at(0.8, 3.4)));
        assert!(!behind(&car, 4.4, at(0.0, -2.9)), "devant");
        assert!(!behind(&car, 4.4, at(1.4, 0.0)), "à la portière");
        assert!(!behind(&car, 4.4, at(0.0, 5.0)), "trop loin");
    }
}
