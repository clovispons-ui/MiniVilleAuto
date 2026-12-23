//! Manette téléphone (P52) : le jeu reçoit des paquets JSON en UDP, sur `127.0.0.1` seulement.
//! Le relais `tools/phone_pad.py` est le seul à parler au téléphone (HTTPS + code d'appairage).
//!
//! Paquet : `{"seq":12,"mx":0.4,"my":-1,"lx":0,"ly":0,"steer":0,"throttle":0,"brake":0,"btn":["fire"]}`,
//! plus `"pt":[0.3,0.6]` carte ouverte : le point touché sur la carte (0 à 1, origine en haut à gauche).

use std::collections::HashSet;
use std::net::UdpSocket;

use bevy::prelude::*;
use serde::Deserialize;

use super::Action;

/// Port UDP du jeu (loopback). Le relais l'a en dur aussi (`GAME_PORT` dans `phone_pad.py`).
pub const GAME_PORT: u16 = 47821;
/// Port UDP du relais (loopback) : le jeu lui envoie son état et ses vibrations. Même valeur que
/// `RELAY_PORT` dans `phone_pad.py`.
pub const RELAY_PORT: u16 = 47822;
/// Sans paquet pendant ce délai, tout est relâché.
pub const TIMEOUT_S: f32 = 0.45;
/// Sans paquet pendant ce délai, le téléphone est considéré comme déconnecté.
pub const DISCONNECT_S: f32 = 2.0;
/// Sans annonce du relais (une toutes les 5 s) pendant ce délai, il est considéré comme arrêté.
const PAIR_TIMEOUT_S: f32 = 12.0;
/// Taille maximale d'un paquet accepté.
const MAX_PACKET: usize = 2048;
/// Regard : pixels de souris par paquet, au plus.
const MAX_LOOK: f32 = 500.0;
/// Molette : crans par paquet, au plus.
const MAX_SCROLL: f32 = 3.0;
/// Boutons par paquet, au plus.
const MAX_BUTTONS: usize = 32;

/// Paquet tel qu'il arrive, avant bornage.
#[derive(Deserialize, Default, Debug)]
#[serde(default)]
struct Packet {
    seq: u64,
    mx: f32,
    my: f32,
    lx: f32,
    ly: f32,
    scroll: f32,
    steer: f32,
    throttle: f32,
    brake: f32,
    btn: Vec<String>,
    pt: Option<[f32; 2]>,
}

/// Ce que le téléphone demande, valeurs bornées.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct RemoteState {
    /// Stick gauche : x droite, y avant, longueur ≤ 1.
    pub movement: Vec2,
    /// Regard, en pixels de souris. Une seule lecture : `take_deltas` le remet à zéro.
    pub look: Vec2,
    /// Molette (arme suivante), même règle : positif = vers le haut.
    pub scroll: f32,
    pub steer: f32,
    pub throttle: f32,
    pub brake: f32,
    pub buttons: HashSet<Action>,
    /// Carte ouverte : point touché sur la carte du téléphone, de 0 à 1 (x vers la droite, y vers
    /// le bas). Absent hors de la carte.
    pub point: Option<Vec2>,
}

fn finite(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

/// Ce que le relais envoie d'autre que des entrées : l'adresse et le code d'appairage (touche K).
#[derive(Deserialize)]
struct PairPacket {
    pair: PairInfo,
}

#[derive(Deserialize, Debug, Clone, PartialEq, Default)]
pub struct PairInfo {
    pub url: String,
    pub code: String,
}

/// Décode un paquet du relais qui annonce l'adresse d'appairage. Textes bornés.
pub fn decode_pair(bytes: &[u8]) -> Option<PairInfo> {
    if bytes.len() > MAX_PACKET || bytes.first() != Some(&b'{') {
        return None;
    }
    let p: PairPacket = serde_json::from_slice(bytes).ok()?;
    let ok = |s: &str| s.len() <= 200 && s.chars().all(|c| !c.is_control());
    (ok(&p.pair.url) && ok(&p.pair.code)).then_some(p.pair)
}

/// Changement d'état du lien avec le téléphone, pour les messages du HUD.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Connected,
    Disconnected,
}

/// Décode un paquet UDP. `None` si ce n'est pas du JSON valide du bon format.
pub fn decode(bytes: &[u8]) -> Option<(u64, RemoteState)> {
    // serde accepterait aussi un tableau `[1,2]` pour une structure : on exige un objet.
    if bytes.len() > MAX_PACKET || bytes.first() != Some(&b'{') {
        return None;
    }
    let p: Packet = serde_json::from_slice(bytes).ok()?;
    let buttons = p
        .btn
        .iter()
        .take(MAX_BUTTONS)
        .filter_map(|name| Action::from_name(name))
        .collect();
    let state = RemoteState {
        movement: Vec2::new(finite(p.mx), finite(p.my)).clamp_length_max(1.0),
        look: Vec2::new(finite(p.lx), finite(p.ly))
            .clamp(Vec2::splat(-MAX_LOOK), Vec2::splat(MAX_LOOK)),
        scroll: finite(p.scroll).clamp(-MAX_SCROLL, MAX_SCROLL),
        steer: finite(p.steer).clamp(-1.0, 1.0),
        throttle: finite(p.throttle).clamp(0.0, 1.0),
        brake: finite(p.brake).clamp(0.0, 1.0),
        buttons,
        point: p
            .pt
            .map(|[x, y]| Vec2::new(finite(x), finite(y)).clamp(Vec2::ZERO, Vec2::ONE)),
    };
    Some((p.seq, state))
}

/// État reçu, avec le numéro du dernier paquet et sa date.
#[derive(Resource, Default)]
pub struct Remote {
    socket: Option<UdpSocket>,
    last_seq: u64,
    last_rx: f32,
    online: bool,
    link: Option<Link>,
    pub pair: Option<PairInfo>,
    /// Date de la dernière annonce du relais.
    pair_rx: f32,
    pub state: RemoteState,
    /// Boutons vus dans un paquet depuis la dernière lecture : un appui plus court qu'une image
    /// du jeu (deux paquets d'un coup) compte quand même.
    tapped: HashSet<Action>,
}

impl Remote {
    /// Prend un paquet décodé, sauf s'il est plus vieux (ou égal) au dernier reçu : deux POST du
    /// téléphone peuvent se croiser. Rend `true` s'il est accepté.
    pub fn accept(&mut self, seq: u64, mut state: RemoteState, now: f32) -> bool {
        if seq <= self.last_seq {
            return false;
        }
        // Regard et molette sont des déplacements : ceux que le jeu n'a pas encore lus s'ajoutent.
        state.look += self.state.look;
        state.scroll += self.state.scroll;
        self.tapped.extend(state.buttons.iter().copied());
        self.last_seq = seq;
        self.last_rx = now;
        self.state = state;
        if !self.online {
            self.online = true;
            self.link = Some(Link::Connected);
        }
        true
    }

    /// Regard et molette sont des déplacements, pas des états : le jeu les lit une fois, sinon une
    /// image qui tourne plus vite que les paquets les appliquerait deux fois.
    pub fn take_deltas(&mut self) -> (Vec2, f32) {
        (
            std::mem::take(&mut self.state.look),
            std::mem::take(&mut self.state.scroll),
        )
    }

    /// Boutons à considérer comme tenus pour cette image : tenus, ou tapés depuis la dernière.
    pub fn take_buttons(&mut self) -> HashSet<Action> {
        let mut out = std::mem::take(&mut self.tapped);
        out.extend(self.state.buttons.iter().copied());
        out
    }

    /// Relâche tout si le téléphone se tait depuis `TIMEOUT_S`.
    pub fn expire(&mut self, now: f32) {
        if now - self.last_rx > TIMEOUT_S && self.state != RemoteState::default() {
            self.state = RemoteState::default();
            self.tapped.clear();
        }
        if self.online && now - self.last_rx > DISCONNECT_S {
            self.online = false;
            self.link = Some(Link::Disconnected);
            // Un relais relancé recompte depuis 1 : sans cela, il serait ignoré comme « vieux ».
            self.last_seq = 0;
        }
        if now - self.pair_rx > PAIR_TIMEOUT_S {
            self.pair = None; // relais arrêté : l'adresse ne mène plus nulle part
        }
    }

    /// Dernier changement d'état du lien, lu une seule fois.
    pub fn take_link(&mut self) -> Option<Link> {
        self.link.take()
    }

    /// Envoie un message au relais (état, vibrations). Sans relais, l'erreur est ignorée.
    pub fn send_to_relay(&self, bytes: &[u8]) {
        if let Some(socket) = &self.socket {
            let _ = socket.send_to(bytes, ("127.0.0.1", RELAY_PORT));
        }
    }
}

/// Ouvre la socket au démarrage. Port pris (deuxième instance du jeu) : on joue sans téléphone.
pub fn open_socket(mut remote: ResMut<Remote>) {
    match UdpSocket::bind(("127.0.0.1", GAME_PORT))
        .and_then(|s| s.set_nonblocking(true).map(|()| s))
    {
        Ok(s) => remote.socket = Some(s),
        Err(e) => warn!("Manette téléphone désactivée : UDP 127.0.0.1:{GAME_PORT} ({e})"),
    }
}

/// Vide la socket : tous les paquets en attente, dans l'ordre d'arrivée.
pub fn poll(time: Res<Time<Real>>, mut remote: ResMut<Remote>) {
    let now = time.elapsed_secs();
    let mut buf = [0_u8; MAX_PACKET + 1];
    // Au plus 64 paquets par image : un relais fou ne bloque pas le jeu.
    for _ in 0..64 {
        let Some(socket) = &remote.socket else { break };
        let Ok((n, from)) = socket.recv_from(&mut buf) else {
            break;
        };
        if !from.ip().is_loopback() {
            continue;
        }
        if let Some(pair) = decode_pair(&buf[..n]) {
            remote.pair = Some(pair);
            remote.pair_rx = now;
        } else if let Some((seq, state)) = decode(&buf[..n]) {
            remote.accept(seq, state, now);
        }
    }
    remote.expire(now);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_and_clamps() {
        let json = br#"{"seq":3,"mx":3,"my":4,"lx":9999,"ly":-7,"steer":-2,"throttle":5,"brake":-1,"btn":["fire","hack","slot1"],"pt":[1.5,0.25]}"#;
        let (seq, s) = decode(json).expect("paquet valide");
        assert_eq!(seq, 3);
        assert!((s.movement.length() - 1.0).abs() < 1e-5, "stick borné à 1");
        assert_eq!(s.look, Vec2::new(500.0, -7.0));
        assert_eq!((s.steer, s.throttle, s.brake), (-1.0, 1.0, 0.0));
        assert_eq!(
            s.buttons,
            HashSet::from([Action::Fire, Action::Slot1]),
            "« hack » ignoré"
        );
        assert_eq!(
            s.point,
            Some(Vec2::new(1.0, 0.25)),
            "point borné à la carte"
        );
        assert_eq!(
            decode(br#"{"pt":[0.5]}"#),
            None,
            "point mal formé : paquet refusé"
        );
    }

    #[test]
    fn rejects_garbage() {
        assert!(decode(b"pas du json").is_none());
        assert!(decode(b"[1,2]").is_none());
        assert!(decode(&vec![b' '; 3000]).is_none());
        // Champs absents : valeurs neutres.
        assert_eq!(decode(b"{}").map(|p| p.1), Some(RemoteState::default()));
    }

    #[test]
    fn old_packets_are_ignored() {
        let mut r = Remote::default();
        let go = RemoteState {
            steer: 1.0,
            ..default()
        };
        assert!(r.accept(5, go.clone(), 1.0));
        assert!(!r.accept(4, RemoteState::default(), 1.1), "plus vieux");
        assert!(!r.accept(5, RemoteState::default(), 1.1), "même numéro");
        assert_eq!(r.state.steer, 1.0);
        assert!(r.accept(6, RemoteState::default(), 1.2));
    }

    #[test]
    fn link_messages_and_pair_info() {
        let mut r = Remote::default();
        assert_eq!(r.take_link(), None);
        r.accept(1, RemoteState::default(), 0.0);
        assert_eq!(r.take_link(), Some(Link::Connected));
        r.accept(2, RemoteState::default(), 0.5);
        assert_eq!(r.take_link(), None, "un seul message par connexion");
        r.expire(0.5 + DISCONNECT_S - 0.1);
        assert_eq!(r.take_link(), None);
        r.expire(0.5 + DISCONNECT_S + 0.1);
        assert_eq!(r.take_link(), Some(Link::Disconnected));
        let ok = br#"{"pair":{"url":"https://192.168.1.2:8765/?c=ABCD2345","code":"ABCD2345"}}"#;
        assert_eq!(decode_pair(ok).map(|p| p.code), Some("ABCD2345".into()));
        assert!(decode_pair(br#"{"pair":{"url":"x\u0000","code":"y"}}"#).is_none());
        assert!(decode_pair(b"{}").is_none());
    }

    #[test]
    fn packets_received_in_one_frame_add_up() {
        let mut r = Remote::default();
        let first = RemoteState {
            look: Vec2::new(10.0, 1.0),
            scroll: 1.0,
            buttons: HashSet::from([Action::Interact]),
            ..default()
        };
        let second = RemoteState {
            look: Vec2::new(5.0, 0.0),
            ..default()
        };
        r.accept(1, first, 0.0);
        r.accept(2, second, 0.01);
        assert_eq!(r.take_deltas(), (Vec2::new(15.0, 1.0), 1.0));
        assert_eq!(r.take_buttons(), HashSet::from([Action::Interact]), "tapé");
        assert!(r.take_buttons().is_empty(), "une seule fois");
    }

    #[test]
    fn a_restarted_relay_is_heard_again() {
        let mut r = Remote::default();
        r.accept(900, RemoteState::default(), 0.0);
        r.pair = Some(PairInfo::default());
        r.expire(DISCONNECT_S + 0.1);
        assert!(r.pair.is_some(), "l'annonce ne vient que toutes les 5 s");
        assert!(r.accept(1, RemoteState::default(), 5.0), "il recompte de 1");
        r.expire(PAIR_TIMEOUT_S + 0.1);
        assert!(r.pair.is_none(), "relais arrêté");
    }

    #[test]
    fn silence_releases_everything() {
        let mut r = Remote::default();
        r.accept(
            1,
            RemoteState {
                throttle: 1.0,
                ..default()
            },
            10.0,
        );
        r.expire(10.4);
        assert_eq!(r.state.throttle, 1.0, "avant 450 ms");
        r.expire(10.46);
        assert_eq!(r.state, RemoteState::default());
    }
}
