//! La rue filme (GTA VI) : les passants qui voient une scène la mettent sur le fil
//! (`hud::feed`), et un joueur devenu célèbre se fait filmer à visage découvert.

use super::*;
use crate::hud::feed::{Filmed, Story, famous};
use crate::session::estate::Gear;

/// Portée (m) : une scène ordinaire, et une fusillade.
const SEE: f32 = 26.0;
const SEE_SHOTS: f32 = 45.0;
/// Murs vérifiés pour les plus proches seulement.
const CHECKED: usize = 10;
/// Un passant reconnaît une célébrité à moins de `KNOW` m, avec cette chance par seconde ; il la
/// filme ce temps-là (s).
const KNOW: f32 = 7.0;
const KNOW_RATE: f32 = 0.10;
const FILM_SECS: (f32, f32) = (4.0, 8.0);

/// Combien de passants voient `at` ? Un mort ne filme pas.
fn watchers(at: Vec2, reach: f32, walks: &WalkMap, peds: &Query<(&Transform, &mut Ped)>) -> usize {
    peds.iter()
        .filter(|(_, p)| p.alive())
        .map(|(tf, _)| tf.translation.xz())
        .filter(|p| (0.5..reach).contains(&p.distance(at)))
        .take(CHECKED)
        .filter(|&p| walks.clear(p, at))
        .count()
}

pub(super) fn film_crimes(
    mut crimes: MessageReader<CrimeCommitted>,
    inside: Option<Res<Inside>>,
    walks: Option<Res<WalkMap>>,
    peds: Query<(&Transform, &mut Ped)>,
    mut out: MessageWriter<Filmed>,
) {
    let Some(walks) = walks else { return };
    for crime in crimes.read() {
        let at = inside
            .as_ref()
            .map_or(crime.pos, |i| i.street(crime.pos))
            .xz();
        let reach = if crime.kind == CrimeKind::Shooting {
            SEE_SHOTS
        } else {
            SEE
        };
        let watchers = watchers(at, reach, &walks, &peds);
        if watchers > 0 {
            out.write(Filmed {
                story: Story::Crime(crime.kind),
                at,
                watchers,
            });
        }
    }
}

/// Un joueur célèbre, à pied et sans cagoule : on s'arrête pour le filmer.
pub(super) fn film_the_star(
    time: Res<Time>,
    gear: Res<Gear>,
    walks: Option<Res<WalkMap>>,
    inside: Option<Res<Inside>>,
    player: Query<&Transform, OnFoot>,
    mut peds: Query<(&Transform, &mut Ped), Without<OnBeat>>,
    mut rng: ResMut<GameRng>,
    mut out: MessageWriter<Filmed>,
) {
    let (Some(walks), Ok(me)) = (walks, player.single()) else {
        return;
    };
    if gear.masked || !famous(gear.views) || inside.is_some_and(|i| i.0.is_some()) {
        return;
    }
    let me = me.translation.xz();
    for (tf, mut ped) in &mut peds {
        let at = tf.translation.xz();
        let close = ped.state == State::Walk && !ped.calling && at.distance(me) < KNOW;
        if !close
            || !rng.0.chance(KNOW_RATE * time.delta_secs())
            || walks.on_road(at)
            || !walks.clear(at, me)
        {
            continue;
        }
        ped.state = State::Idle {
            left: range(&mut rng, FILM_SECS),
            act: Act::Film,
            face: Some(me),
        };
        out.write(Filmed {
            story: Story::Spotted,
            at: me,
            watchers: 1,
        });
    }
}
