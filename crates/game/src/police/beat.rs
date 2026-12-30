//! Police de quartier, côté police (P100) : ce que voient les agents en ronde, et leur passage à la
//! poursuite. Leur vie sur le trottoir est dans `npc::beat`.
//!
//! En ronde, un agent est un passant comme les autres qui porte `OnBeat`. Dès que le joueur est
//! recherché près de lui, il devient un `Officer` ordinaire, avec son arme et ses menottes.

use super::*;
use crate::core::Health;
use crate::player::rig::RigFactory;

/// Il rejoint la poursuite s'il voit le joueur à moins de `JOIN` m ; plus près que `HEARS`, il
/// l'entend, même derrière un coin.
const JOIN: f32 = 45.0;
const HEARS: f32 = 14.0;
/// Distance (m) à laquelle un agent en ronde voit un crime.
const WITNESS: f32 = 42.0;
/// Au-delà de ce niveau viennent les unités d'élite : un agent de quartier garde son uniforme.
const PLAIN_STARS: u8 = 4;

/// Un agent en ronde, et le numéro de son apparence (la même quand il se met à courir).
#[derive(Component, Debug, Clone, Copy)]
pub(crate) struct OnBeat(pub u64);

/// Le joueur garde son arme en main malgré la sommation d'un agent, ou l'a mis en joue.
#[derive(Message, Debug, Clone, Copy)]
pub(crate) struct Defied(pub Vec3);

/// L'un d'eux voit-il ce qui se passe en `at` ?
pub(super) fn beat_sees(
    beats: &Query<&Transform, With<OnBeat>>,
    spatial: &SpatialQuery,
    at: Vec3,
) -> bool {
    beats.iter().any(|tf| {
        xz(tf.translation).distance(xz(at)) <= WITNESS && line_clear(spatial, tf.translation, at)
    })
}

/// Refuser d'obéir vaut une étoile. L'agent a le joueur sous les yeux.
pub(super) fn on_defiance(
    mut refusals: MessageReader<Defied>,
    mut wanted: ResMut<WantedLevel>,
    mut zone: ResMut<SearchZone>,
    mut sought: ResMut<Description>,
    mut notices: MessageWriter<Notice>,
) {
    for Defied(at) in refusals.read() {
        let before = wanted.stars;
        if before > 0 {
            continue;
        }
        wanted.stars = 1;
        wanted.seen_timer = 0.0;
        sought.active = false;
        sought.follow(before, wanted.stars);
        zone.last_seen = Some(xz(*at));
        zone.track = rules::TRACK_GRACE;
        notices.write(Notice("REFUS D'OBÉIR : LA POLICE TE RECHERCHE".into()));
        info!("refus d'obéir à un agent en ronde : recherche 1");
    }
}

/// Le joueur est recherché tout près : la ronde est finie, l'agent court après lui.
pub(super) fn join_the_chase(
    mut commands: Commands,
    here: Situation,
    mut people: RigFactory,
    beats: Query<(Entity, &Transform, &OnBeat, &Health)>,
    spatial: SpatialQuery,
) {
    let stars = here.wanted.stars;
    if stars == 0 || here.over() || here.inside.0.is_some() {
        return;
    }
    let target = here.target().pos;
    for (e, tf, beat, health) in &beats {
        let at = xz(tf.translation);
        let dist = at.distance(xz(target));
        let aware = dist < HEARS || dist < JOIN && line_clear(&spatial, tf.translation, target);
        if health.hp <= 0.0 || !aware {
            continue;
        }
        commands.entity(e).try_despawn();
        // Un piéton avance vers -Z, le modèle d'un agent regarde vers +Z.
        let yaw = officers::yaw_to(xz(*tf.forward()));
        let level = stars.min(PLAIN_STARS);
        let from = officers::Origin::Street;
        officers::spawn_officer(&mut commands, &mut people, at, yaw, level, from, beat.0);
        info!("un agent en ronde rejoint la poursuite, à {dist:.0} m");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_officer_on_the_beat_never_turns_into_a_special_unit() {
        assert!((0..=PLAIN_STARS).all(|s| !rules::response(s).elite));
        const { assert!(HEARS < JOIN && JOIN <= rules::DISMOUNT_DIST * 2.0) };
    }
}
