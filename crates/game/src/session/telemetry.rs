//! Télémétrie de playtest : un CSV par session dans `playtests/<date>/session_<horodatage>.csv`
//! (chemin relatif au dossier de lancement, dates et heures en UTC).
//!
//! Colonnes : `t,event,x,z,stars,fps,detail`. Les lignes sont gardées en mémoire ; le fichier est
//! réécrit toutes les minutes (échantillon `progress`, monde libre sans fin de partie), au retour
//! au menu et à la fermeture du jeu. Aucune donnée personnelle (ni nom, ni chemin).

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use bevy::prelude::*;

use super::{DeliveryRefused, logic::escaped};
use crate::core::{
    AppState, CarDelivered, CrimeCommitted, CrimeKind, DrivenBy, GameSet, Money, Pause, Player,
    PlayerBusted, SessionScore, Vehicle, WantedLevel,
};
use crate::input::Action;
use crate::police::Arrest;

/// Période des relevés de fps et de l'échantillon de progression (s).
const FPS_PERIOD: f32 = 5.0;
const PROGRESS_PERIOD: f32 = 60.0;
const HEADER: &str = "t,event,x,z,stars,fps,detail";

/// Lignes de la session en cours et mémoire d'une image à l'autre.
#[derive(Resource, Debug, Default)]
struct Telemetry {
    /// Fichier de destination ; `None` = rien à écrire (déjà vidé, ou pas de session).
    path: Option<PathBuf>,
    rows: Vec<String>,
    prev_stars: u8,
    in_pursuit: bool,
    /// Temps de jeu écoulé (s) et temps depuis le dernier échantillon de progression.
    elapsed: f32,
    since_progress: f32,
    /// Fenêtre de fps en cours : durée, images, pire image (s).
    win_time: f32,
    win_frames: u32,
    win_worst: f32,
}

pub struct TelemetryPlugin;

impl Plugin for TelemetryPlugin {
    fn build(&self, app: &mut App) {
        // Pas de CSV en mesure de perf : les passes `--bench` noyaient les vrais playtests (P24).
        if crate::hud::staged() {
            return;
        }
        app.init_resource::<Telemetry>()
            // Après `start_session` (qui remet les étoiles à zéro).
            .add_systems(
                OnEnter(AppState::Playing),
                begin.after(super::start_session),
            )
            .add_systems(OnExit(AppState::Playing), end)
            .add_systems(
                Update,
                record
                    .after(GameSet::Ui)
                    .run_if(in_state(AppState::Playing)),
            )
            .add_systems(Last, flush_on_exit);
    }
}

/// Jour civil (année, mois, jour) d'un nombre de jours depuis le 1970-01-01
/// (algorithme « days from civil » inversé de H. Hinnant).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// `("2026-12-15", "2026-12-15_143005")` pour des secondes Unix (UTC).
fn stamp(unix_secs: u64) -> (String, String) {
    let (y, m, d) = civil_from_days((unix_secs / 86_400) as i64);
    let s = unix_secs % 86_400;
    let date = format!("{y:04}-{m:02}-{d:02}");
    let full = format!("{date}_{:02}{:02}{:02}", s / 3600, s / 60 % 60, s % 60);
    (date, full)
}

/// Poursuite d'une image à l'autre : renvoie (en poursuite ?, changement). Changement :
/// `"start"` (0 → 1+ étoile), `"busted"` (arrestation), `"died"` (abattu : l'hôpital efface les
/// étoiles), `"escaped"` (retour à 0 par ses propres moyens).
fn pursuit_step(
    in_pursuit: bool,
    prev: u8,
    stars: u8,
    arresting: bool,
    died: bool,
    busted: bool,
) -> (bool, Option<&'static str>) {
    if !in_pursuit {
        return if prev == 0 && stars > 0 {
            (true, Some("start"))
        } else {
            (false, None)
        };
    }
    if busted {
        (false, Some("busted"))
    } else if died && stars == 0 {
        (false, Some("died"))
    } else if escaped(prev, stars, arresting, busted) {
        (false, Some("escaped"))
    } else {
        (true, None)
    }
}

/// Une ligne CSV ; `detail` ne doit pas contenir de virgule.
fn row(t: f32, event: &str, pos: Vec2, stars: u8, fps: f32, detail: &str) -> String {
    format!(
        "{t:.1},{event},{:.1},{:.1},{stars},{fps:.0},{detail}",
        pos.x, pos.y
    )
}

/// Nouvelle session : nouveau fichier, ligne `session_start`.
fn begin(mut tel: ResMut<Telemetry>) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (date, full) = stamp(secs);
    *tel = Telemetry {
        path: Some(PathBuf::from(format!(
            "playtests/{date}/session_{full}.csv"
        ))),
        rows: vec![HEADER.to_string()],
        ..default()
    };
    tel.rows
        .push(row(0.0, "session_start", Vec2::ZERO, 0, 0.0, ""));
}

/// Relève les évènements de l'image.
#[allow(clippy::too_many_arguments)] // système Bevy : un paramètre par source d'évènement
fn record(
    time: Res<Time>,
    // Les images par seconde se comptent en temps réel : le temps du jeu ralentit ou s'arrête.
    (real, pause): (Res<Time<Real>>, Res<State<Pause>>),
    keys: Res<ButtonInput<Action>>,
    money: Res<Money>,
    score: Res<SessionScore>,
    wanted: Res<WantedLevel>,
    arrest: Res<Arrest>,
    tracker: Res<super::Tracker>,
    player: Single<(Entity, &Transform), With<Player>>,
    cars: Query<(&DrivenBy, &Transform), With<Vehicle>>,
    mut crimes: MessageReader<CrimeCommitted>,
    mut busted: MessageReader<PlayerBusted>,
    mut delivered: MessageReader<CarDelivered>,
    mut refused: MessageReader<DeliveryRefused>,
    mut tel: ResMut<Telemetry>,
) {
    let dt = time.delta_secs();
    tel.elapsed += dt;
    let t = tel.elapsed;
    let frame = real.delta_secs();
    let fps = if frame > 0.0 { 1.0 / frame } else { 0.0 };
    // Position : la voiture conduite par le joueur, sinon le joueur.
    let pos = cars
        .iter()
        .find(|(d, _)| d.0 == player.0)
        .map_or(player.1, |(_, tf)| tf)
        .translation
        .xz();
    let stars = wanted.stars;
    let push = |tel: &mut Telemetry, event: &str, detail: &str| {
        tel.rows.push(row(t, event, pos, stars, fps, detail));
    };

    for c in crimes.read().filter(|c| c.kind == CrimeKind::CarTheft) {
        push(&mut tel, "theft", &format!("alarm={}", c.alarm));
    }
    let was_busted = busted.read().count() > 0;
    let prev = tel.prev_stars;
    if stars != prev {
        push(&mut tel, "stars_changed", &format!("{prev}->{stars}"));
    }
    let (in_pursuit, change) = pursuit_step(
        tel.in_pursuit,
        prev,
        stars,
        arrest.0.is_some(),
        tracker.died,
        was_busted,
    );
    tel.in_pursuit = in_pursuit;
    match change {
        Some("start") => push(&mut tel, "pursuit_start", ""),
        Some(end) => push(&mut tel, "pursuit_end", end),
        None => {}
    }
    tel.prev_stars = stars;
    for d in delivered.read() {
        push(&mut tel, "delivery", &d.value.to_string());
    }
    for _ in refused.read() {
        push(&mut tel, "delivery_refused", "");
    }
    if keys.just_pressed(Action::Rescue) {
        push(&mut tel, "unstuck", "");
    }

    if *pause.get() == Pause::Running {
        tel.win_time += frame;
        tel.win_frames += 1;
        tel.win_worst = tel.win_worst.max(frame);
    }
    if tel.win_time >= FPS_PERIOD {
        let avg = tel.win_frames as f32 / tel.win_time;
        let min = 1.0 / tel.win_worst;
        tel.rows.push(row(
            t,
            "fps_sample",
            pos,
            stars,
            avg,
            &format!("min={min:.0}"),
        ));
        (tel.win_time, tel.win_frames, tel.win_worst) = (0.0, 0, 0.0);
    }
    tel.since_progress += dt;
    if tel.since_progress >= PROGRESS_PERIOD {
        tel.since_progress = 0.0;
        let detail = progress_detail(money.0, &score);
        push(&mut tel, "progress", &detail);
        flush(&tel);
    }
}

/// Argent et statistiques de la partie, sans virgule.
fn progress_detail(money: u32, s: &SessionScore) -> String {
    format!(
        "money={money} deliveries={} busts={} escapes={}",
        s.deliveries, s.busts, s.escapes
    )
}

/// Retour au menu : ligne `session_end` (argent et statistiques) puis écriture finale.
fn end(
    money: Res<Money>,
    score: Res<SessionScore>,
    wanted: Res<WantedLevel>,
    mut tel: ResMut<Telemetry>,
) {
    let detail = progress_detail(money.0, &score);
    let t = tel.elapsed;
    tel.rows.push(row(
        t,
        "session_end",
        Vec2::ZERO,
        wanted.stars,
        0.0,
        &detail,
    ));
    write(&mut tel);
}

/// Fermeture du jeu en pleine partie : on écrit quand même ce qu'on a (sans `session_end`).
fn flush_on_exit(mut exit: MessageReader<AppExit>, mut tel: ResMut<Telemetry>) {
    if exit.read().count() > 0 && tel.path.is_some() {
        let quit = row(tel.elapsed, "quit", Vec2::ZERO, tel.prev_stars, 0.0, "");
        tel.rows.push(quit);
        write(&mut tel);
    }
}

/// Écrit les lignes dans le fichier sans le clore (la partie continue).
fn flush(tel: &Telemetry) {
    let Some(path) = &tel.path else { return };
    let mut text = tel.rows.join("\n");
    text.push('\n');
    let res = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(path, text));
    if let Err(e) = res {
        warn!("Télémétrie non écrite ({}) : {e}", path.display());
    }
}

/// Écrit les lignes dans le fichier (une seule fois par session).
/// Écriture finale : le fichier est clos (une seule fois par partie).
fn write(tel: &mut Telemetry) {
    flush(tel);
    let Some(path) = tel.path.take() else {
        return;
    };
    info!("Télémétrie écrite dans {}", path.display());
    tel.rows.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_utc() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        // 2000-02-29 (année bissextile séculaire).
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        // 2026-12-15 14:30:05 UTC = 1 797 345 005 s.
        let (date, full) = stamp(1_797_345_005);
        assert_eq!(date, "2026-12-15");
        assert_eq!(full, "2026-12-15_143005");
    }

    #[test]
    fn pursuit_edges() {
        assert_eq!(
            pursuit_step(false, 0, 1, false, false, false),
            (true, Some("start"))
        );
        assert_eq!(pursuit_step(true, 1, 2, false, false, false), (true, None));
        assert_eq!(
            pursuit_step(true, 1, 0, false, false, false),
            (false, Some("escaped"))
        );
        // Arrestation : fondu (étoiles encore là), message, puis étoiles à 0 l'image suivante.
        assert_eq!(pursuit_step(true, 2, 2, true, false, false), (true, None));
        assert_eq!(
            pursuit_step(true, 2, 2, true, false, true),
            (false, Some("busted"))
        );
        assert_eq!(
            pursuit_step(false, 2, 0, false, false, false),
            (false, None)
        );
        // Abattu : encore recherché à terre, puis l'hôpital efface les étoiles. Fin de poursuite.
        assert_eq!(pursuit_step(true, 3, 3, false, true, false), (true, None));
        assert_eq!(
            pursuit_step(true, 3, 0, false, true, false),
            (false, Some("died"))
        );
    }

    #[test]
    fn row_format() {
        let r = row(12.34, "theft", Vec2::new(1.26, -3.0), 1, 59.6, "alarm=true");
        assert_eq!(r, "12.3,theft,1.3,-3.0,1,60,alarm=true");
        assert_eq!(r.split(',').count(), HEADER.split(',').count());
    }
}
