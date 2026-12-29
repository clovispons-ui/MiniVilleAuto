//! Garages des planques (P39). Touche G : près de la porte d'une planque achetée, on y range la
//! voiture qu'on conduit (elle disparaît, le joueur est à pied) ou, à pied, on sort la dernière
//! voiture rangée devant la porte. Modèle et peinture sont gardés dans `Estate` (donc dans la
//! sauvegarde). La voiture sortie est une voiture ordinaire : ni garée ni volée, le receleur ne
//! la rachète pas.

use avian3d::prelude::*;
use bevy::prelude::*;

use super::{Doors, Flash, Inside, Prompt};
use crate::core::{
    DrivenBy, Model, Player, PlayerMode, VEHICLE_MAX_HP, Vehicle, VehicleHealth, WantedLevel,
};
use crate::input::Action;
use crate::player::{Occupied, StepOut};
use crate::session::SaveNow;
use crate::session::estate::Estate;
use crate::vehicle::catalog::SPECS;
use crate::vehicle::civilian;

/// Distance à la porte à laquelle G agit (m).
const RANGE: f32 = 9.0;
/// Vitesse maximale pour ranger une voiture (m/s).
const MAX_STORE_SPEED: f32 = 4.0;
/// La voiture sort à cette distance devant la porte (m), si la place est libre dans ce rayon.
pub(super) const OUT_DISTANCE: f32 = 4.5;
const OUT_CLEARANCE: f32 = 3.0;

#[allow(clippy::too_many_arguments, clippy::type_complexity)] // système Bevy : requêtes filtrées
pub(super) fn garage_keys(
    mut commands: Commands,
    fleet: Res<crate::vehicle::fleet::Fleet>,
    keys: Res<ButtonInput<Action>>,
    mode: Res<State<PlayerMode>>,
    hands: Occupied,
    doors: Res<Doors>,
    inside: Res<Inside>,
    wanted: Res<WantedLevel>,
    mut estate: ResMut<Estate>,
    mut flash: ResMut<Flash>,
    mut save: MessageWriter<SaveNow>,
    mut prompt: ResMut<Prompt>,
    mut step_out: StepOut,
    driven: Query<
        (
            Entity,
            &DrivenBy,
            &Model,
            &Transform,
            &LinearVelocity,
            Option<&VehicleHealth>,
        ),
        Without<Player>,
    >,
    vehicles: Query<&Transform, (With<Vehicle>, Without<Player>)>,
) {
    if inside.0.is_some() || hands.busy() {
        return;
    }
    let go = keys.just_pressed(Action::Garage);
    let car = driven.iter().find(|(_, d, ..)| d.0 == step_out.player.0);
    let me = match (mode.get(), car) {
        (PlayerMode::Driving, Some((.., tf, _, _))) => tf.translation,
        (PlayerMode::Driving, None) => return,
        (PlayerMode::OnFoot, _) => step_out.player.1.translation,
    };
    let me = Vec2::new(me.x, me.z);
    // Planque achetée la plus proche, à portée.
    let Some((door, def)) = doors
        .0
        .iter()
        .filter_map(|s| Some((s, &super::PROPERTIES[s.prop?])))
        .filter(|(s, d)| estate.owns(d.id) && s.pos.distance(me) <= RANGE)
        .min_by(|a, b| a.0.pos.distance(me).total_cmp(&b.0.pos.distance(me)))
    else {
        return;
    };
    if let (PlayerMode::Driving, Some((entity, _, model, tf, vel, health))) = (mode.get(), car) {
        let hp = health.map_or(VEHICLE_MAX_HP, |h| h.hp);
        let name = SPECS[model.spec].full_name();
        let refusal = if wanted.stars > 0 {
            Some("Tu es recherché : pas de rangement")
        } else if hp <= 0.0 {
            Some("Cette voiture est détruite")
        } else if vel.0.length() > MAX_STORE_SPEED {
            Some("Ralentis pour ranger la voiture")
        } else if !estate.has_room(def.id) {
            Some("Garage plein")
        } else {
            None
        };
        if let Some(why) = refusal {
            prompt.0.get_or_insert_with(|| why.to_owned());
            return;
        }
        prompt
            .0
            .get_or_insert_with(|| format!("G : ranger · {name}"));
        if go && estate.store(def.id, model.spec, model.paint, hp) {
            // Même sortie de voiture que chez le receleur : le joueur reprend la place de la voiture.
            let pos = tf.translation.with_y(step_out.player.1.translation.y);
            step_out.to(&mut commands, pos);
            commands.entity(entity).despawn();
            flash.say(format!("{name} rangée : {}", def.name));
            save.write(SaveNow);
        }
        return;
    }
    let Some(last) = estate.garage.iter().rev().find(|s| s.prop == def.id) else {
        return;
    };
    let name = SPECS[last.spec].full_name();
    let at = door.pos + door.normal * OUT_DISTANCE;
    if me.distance(at) < OUT_CLEARANCE {
        prompt
            .0
            .get_or_insert_with(|| "Recule pour laisser sortir la voiture".to_owned());
        return;
    }
    let blocked = vehicles
        .iter()
        .any(|t| Vec2::new(t.translation.x, t.translation.z).distance(at) < OUT_CLEARANCE);
    if blocked {
        prompt
            .0
            .get_or_insert_with(|| "Place occupée devant la porte".to_owned());
        return;
    }
    prompt.0.get_or_insert_with(|| {
        format!(
            "G : sortir · {name} ({} au garage)",
            estate.stored_in(def.id)
        )
    });
    if go && let Some(stored) = estate.take(def.id) {
        let out = civilian::spawn(
            &mut commands,
            &fleet,
            stored.spec,
            stored.paint,
            at,
            door.normal,
        );
        // Le garage ne répare pas : elle ressort dans l'état où on l'a rangée.
        commands.entity(out).insert(VehicleHealth {
            hp: stored.hp as f32,
        });
        flash.say(format!("{name} sortie du garage"));
        save.write(SaveNow);
    }
}
