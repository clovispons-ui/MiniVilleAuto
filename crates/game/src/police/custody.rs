//! Arrestation du joueur. Les agents au contact (`officers`) remplissent la jauge de prise ; à 1,
//! il est menotté : séquence « ARRÊTÉ », puis retour au commissariat. Au volant d'une voiture
//! arrêtée, il en est d'abord sorti. Il peut se débattre (Espace, plusieurs fois) : la prise recule,
//! et une fois arraché il a quelques secondes d'avance. Il peut aussi se rendre : désarmé et
//! immobile devant la police, il lève les mains et plus personne ne tire.

use bevy::prelude::*;

use super::officers::Officer;
use super::rules::{self, SURRENDER_SECS};
use super::{Arrest, Situation};
use crate::combat::{LifeCinematic, rules::LifeOutcome};
use crate::core::{
    AppState, Player, PlayerAction, PlayerBusted, PlayerMode, Police, Pose, PulledOut, WantedLevel,
};
use crate::input::offers::PRIORITY_PLACE;
use crate::input::{Action, LastDevice, Offers, actions::binding_hint};

/// Vitesse (m/s) sous laquelle le joueur est « immobile ».
const STILL_SPEED: f32 = 0.3;
/// Distance (m) à laquelle un agent fait lever les mains.
const SURRENDER_DIST: f32 = 18.0;
/// Le joueur armé reste une menace ce temps (s) après avoir visé, puis après avoir tiré.
const AIM_THREAT_SECS: f32 = 4.0;
const SHOT_THREAT_SECS: f32 = 12.0;
/// Part de vitesse perdue par un joueur qu'un agent tient.
const HELD_SLOWDOWN: f32 = 0.45;

#[derive(Resource, Debug, Default)]
pub(super) struct Custody {
    /// Prise, de 0 (libre) à 1 (menotté).
    pub grab: f32,
    /// Agents au contact à cette image.
    pub hands: usize,
    /// Temps restant au sol, puis temps pendant lequel on ne peut plus le remettre à terre (s).
    pub stun: f32,
    pub immune: f32,
    /// Temps restant pendant lequel la police le considère armé (s).
    pub threat: f32,
    /// Distance de l'agent valide le plus proche (m).
    pub nearest: f32,
    /// Temps restant pendant lequel personne ne peut le reprendre, après s'être dégagé (s).
    pub free: f32,
    /// Il vient de s'arracher : les agents au contact sont repoussés (lu par `officers`).
    pub shaken: bool,
    /// Temps passé immobile et désarmé (s).
    still: f32,
}

/// Invite et jauge affichées quand un agent tient le joueur.
#[derive(Component)]
pub(super) struct StruggleRoot;
#[derive(Component)]
pub(super) struct StruggleText;
#[derive(Component)]
pub(super) struct StruggleBar;

impl Custody {
    /// Met le joueur à terre `secs` secondes, s'il ne vient pas de se relever.
    pub fn knock_down(&mut self, secs: f32) -> bool {
        if self.immune > 0.0 {
            return false;
        }
        self.stun = secs;
        self.immune = secs + rules::STUN_IMMUNITY;
        true
    }

    /// À terre ou mains en l'air : plus personne ne tire.
    pub fn helpless(&self) -> bool {
        self.stun > 0.0 || self.surrendered()
    }

    /// Mains en l'air : il a choisi de se rendre.
    pub fn surrendered(&self) -> bool {
        self.still >= SURRENDER_SECS
    }

    /// Un appui pour se débattre : raccourcit le temps au sol et desserre la prise.
    fn wriggle(&mut self) {
        self.stun = (self.stun - rules::STRUGGLE_UP).max(0.0);
        let (grab, free) = rules::struggle(self.grab);
        self.grab = grab;
        if free {
            self.shaken = true;
            self.free = rules::FREE_SECS;
            self.stun = 0.0;
            // Il a gagné sa chance : pas de décharge ni de plaquage dans la foulée.
            self.immune = self.immune.max(rules::FREE_SECS);
        }
    }
}

/// Le joueur tenu ou à terre se débat : chaque appui sur Espace (ou sur le bouton de saut de la
/// manette) desserre la prise. L'invite passe aussi au téléphone.
pub(super) fn struggle(
    keys: Res<ButtonInput<Action>>,
    mode: Res<State<PlayerMode>>,
    cinematic: Res<LifeCinematic>,
    mut offers: ResMut<Offers>,
    mut custody: ResMut<Custody>,
) {
    if *mode.get() != PlayerMode::OnFoot
        || cinematic.0.outcome().is_some()
        || custody.surrendered()
        || (custody.grab <= 0.0 && custody.stun <= 0.0)
    {
        return;
    }
    offers.offer(Action::Jump, PRIORITY_PLACE, "Se débattre");
    if keys.just_pressed(Action::Jump) {
        custody.wriggle();
        if custody.shaken {
            info!("arrestation : le joueur s'est dégagé");
        }
    }
}

pub(super) fn spawn_struggle_ui(mut commands: Commands) {
    commands.spawn((
        Name::new("Invite pour se débattre"),
        StruggleRoot,
        DespawnOnExit(AppState::Playing),
        GlobalZIndex(24),
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            bottom: percent(24),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(8),
            ..default()
        },
        Visibility::Hidden,
        children![
            (
                StruggleText,
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(26.0),
                    ..default()
                },
                TextColor(Color::WHITE),
            ),
            (
                Node {
                    width: px(260),
                    height: px(10),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
                children![(
                    StruggleBar,
                    Node {
                        width: percent(0),
                        height: percent(100),
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.95, 0.25, 0.2)),
                )],
            ),
        ],
    ));
}

/// La jauge se remplit vers les menottes ; se débattre la fait reculer.
pub(super) fn show_struggle(
    custody: Res<Custody>,
    cinematic: Res<LifeCinematic>,
    mode: Res<State<PlayerMode>>,
    last: Res<LastDevice>,
    mut root: Single<&mut Visibility, With<StruggleRoot>>,
    mut text: Single<&mut Text, With<StruggleText>>,
    mut bar: Single<&mut Node, With<StruggleBar>>,
) {
    let in_car = *mode.get() == PlayerMode::Driving;
    let held = custody.grab > 0.0 || (custody.stun > 0.0 && !in_car);
    let shown = held && cinematic.0.outcome().is_none() && !custody.surrendered();
    root.set_if_neq(if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    if !shown {
        return;
    }
    let line = if in_car {
        "ILS OUVRENT LA PORTIÈRE · DÉMARRE !".to_owned()
    } else {
        let key = binding_hint(Action::Jump, *last).unwrap_or("SAUT");
        format!("{key} {key} {key} · DÉBATS-TOI !")
    };
    if text.0 != line {
        text.0 = line;
    }
    let width = percent(custody.grab.clamp(0.0, 1.0) * 100.0);
    if bar.width != width {
        bar.width = width;
    }
}

/// Ce que le joueur montre à la police : armé, à terre, immobile. Règle sa pose en conséquence.
pub(super) fn watch_player(
    time: Res<Time>,
    here: Situation,
    equipped: Res<crate::combat::guns::Equipped>,
    mut action: ResMut<PlayerAction>,
    mut custody: ResMut<Custody>,
) {
    let dt = time.delta_secs();
    let c = &mut *custody;
    c.stun = (c.stun - dt).max(0.0);
    c.immune = (c.immune - dt).max(0.0);
    c.threat = (c.threat - dt).max(0.0);
    c.free = (c.free - dt).max(0.0);
    match action.pose {
        Pose::Shoot => c.threat = SHOT_THREAT_SECS,
        Pose::Aim => c.threat = c.threat.max(AIM_THREAT_SECS),
        _ => {}
    }
    let target = here.target();
    let calm = here.wanted.stars > 0
        && here.zone.known
        && !target.in_car
        && equipped.0.is_none()
        && matches!(action.pose, Pose::Free | Pose::HandsUp)
        && target.velocity.length() < STILL_SPEED
        && c.nearest < SURRENDER_DIST;
    c.still = if calm { c.still + dt } else { 0.0 };
    if action.pose == Pose::Free && c.still >= SURRENDER_SECS {
        action.pose = Pose::HandsUp;
    } else if action.pose == Pose::HandsUp && c.still <= 0.0 {
        action.pose = Pose::Free;
    }
    if c.stun > 0.0 && !target.in_car {
        if !matches!(action.pose, Pose::Down | Pose::Cuffed) {
            action.pose = Pose::Stunned;
        }
    } else if action.pose == Pose::Stunned {
        action.pose = Pose::Free;
    }
    action.held = if c.grab > 0.0 { HELD_SLOWDOWN } else { 0.0 };
}

/// Fait avancer la prise, puis la séquence d'arrestation : à la fin, polices et agents
/// disparaissent (écran noir), les étoiles tombent à 0 et `PlayerBusted` part.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par ressource ou requête
pub(super) fn arrest(
    mut commands: Commands,
    real: Res<Time<Real>>,
    time: Res<Time>,
    mut state: ResMut<Arrest>,
    mut custody: ResMut<Custody>,
    mut cinematic: ResMut<LifeCinematic>,
    mut wanted: ResMut<WantedLevel>,
    driven: Query<&crate::core::DrivenBy>,
    player: Single<Entity, With<Player>>,
    forces: Query<Entity, Or<(With<Police>, With<Officer>)>>,
    mut pulled: MessageWriter<PulledOut>,
    mut busted: MessageWriter<PlayerBusted>,
) {
    if cinematic.0.outcome() == Some(LifeOutcome::Death) {
        // Tué pendant qu'on le menottait : l'hôpital, pas le commissariat ensuite.
        state.0 = None;
        custody.grab = 0.0;
        return;
    }
    if let Some(left) = state.0 {
        state.0 = Some(left - real.delta_secs()).filter(|l| *l > 0.0);
        if state.0.is_none() {
            *wanted = WantedLevel::default();
            for e in &forces {
                commands.entity(e).despawn();
            }
            *custody = Custody::default();
            busted.write(PlayerBusted);
            info!("arrestation : retour au commissariat");
        }
        return;
    }
    if wanted.stars == 0 || cinematic.0.outcome().is_some() {
        custody.grab = 0.0;
        return;
    }
    let in_car = driven.iter().any(|d| d.0 == *player);
    if custody.free > 0.0 && !in_car {
        custody.grab = 0.0; // il vient de s'arracher
        return;
    }
    let helpless = custody.helpless();
    custody.grab = rules::grab_step(
        custody.grab,
        time.delta_secs(),
        custody.hands,
        in_car,
        helpless,
    );
    if custody.grab < 1.0 {
        return;
    }
    if in_car {
        pulled.write(PulledOut);
    }
    custody.stun = 0.0;
    state.0 = Some(crate::combat::rules::LIFE_SEQUENCE_SECS);
    cinematic.0.start(LifeOutcome::Arrest);
    info!(
        "arrestation par {} agent(s){}",
        custody.hands,
        if in_car { ", sorti de sa voiture" } else { "" }
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn busted_count(app: &mut App) -> usize {
        app.world_mut()
            .resource_mut::<Messages<PlayerBusted>>()
            .drain()
            .count()
    }

    fn world(hands: usize) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_secs_f64(0.1),
            ))
            .insert_resource(WantedLevel {
                stars: 1,
                ..default()
            })
            .insert_resource(Custody { hands, ..default() })
            .init_resource::<Arrest>()
            .init_resource::<LifeCinematic>()
            .add_message::<PlayerBusted>()
            .add_message::<PulledOut>()
            .add_systems(Update, arrest);
        app.world_mut().spawn(Player);
        app
    }

    /// Deux agents au contact : prise, séquence de 12,5 s, puis `PlayerBusted` une seule fois.
    #[test]
    fn contact_leads_to_cuffs_then_to_the_station() {
        let mut app = world(2);
        let cop = app.world_mut().spawn(Police).id();
        for _ in 0..5 {
            app.update();
        }
        assert!(app.world().resource::<Arrest>().0.is_none(), "pas encore");
        for _ in 0..30 {
            app.update();
        }
        assert!(app.world().resource::<Arrest>().0.is_some(), "menotté");
        let mut total = 0;
        for _ in 0..130 {
            app.update();
            total += busted_count(&mut app);
        }
        assert_eq!(total, 1);
        assert_eq!(app.world().resource::<WantedLevel>().stars, 0);
        assert!(app.world().get_entity(cop).is_err(), "police partie");
    }

    #[test]
    fn a_police_car_nearby_is_not_enough() {
        let mut app = world(0);
        app.world_mut().spawn(Police);
        for _ in 0..100 {
            app.update();
        }
        assert!(app.world().resource::<Arrest>().0.is_none());
    }

    /// Se débattre desserre la prise, puis protège un instant : même entouré, on peut s'enfuir.
    #[test]
    fn struggling_breaks_the_hold_and_buys_time() {
        let mut app = world(3);
        for _ in 0..12 {
            app.update();
        }
        let held = app.world().resource::<Custody>().grab;
        assert!(held > 0.2, "tenu à {held}");
        let mut custody = app.world_mut().resource_mut::<Custody>();
        for _ in 0..8 {
            custody.wriggle();
        }
        assert!(custody.shaken && custody.free > 0.0, "dégagé");
        for _ in 0..20 {
            app.update();
        }
        assert_eq!(app.world().resource::<Custody>().grab, 0.0);
        assert!(app.world().resource::<Arrest>().0.is_none());
    }

    #[test]
    fn wriggling_on_the_ground_gets_the_player_up_sooner() {
        let mut c = Custody::default();
        assert!(c.knock_down(1.3));
        for _ in 0..6 {
            c.wriggle();
        }
        assert_eq!(c.stun, 0.0);
        assert!(!c.shaken, "personne ne le tenait");
    }

    #[test]
    fn a_player_who_just_got_up_cannot_be_floored_again() {
        let mut c = Custody::default();
        assert!(c.knock_down(2.0));
        assert!(c.helpless());
        c.stun = 0.0;
        c.immune -= 2.0;
        assert!(!c.knock_down(2.0), "encore protégé");
        c.immune = 0.0;
        assert!(c.knock_down(2.0));
    }
}
