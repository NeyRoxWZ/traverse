//! Réseau local UDP : annonces toutes les secondes (broadcast), un pair à la fois,
//! messages chiffrés avec le code d'appairage.

use crate::config::{self, Config};
use crate::proto::{self, Beacon, Cipher, Msg, Os, Packet, PORT, PROTO_VERSION};
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const BEACON_EVERY: Duration = Duration::from_secs(1);
const PEER_TIMEOUT: Duration = Duration::from_millis(3500);

#[derive(Clone, Debug, PartialEq)]
pub struct PeerInfo {
    pub name: String,
    pub os: Os,
    pub paired: bool,
}

pub enum NetEvent {
    Peer(Option<PeerInfo>),
    Msg(Msg),
}

struct Peer {
    beacon: Beacon,
    addr: SocketAddr,
    last_seen: Instant,
    /// Anti-rejeu de la session en cours de l'autre appareil.
    last_rx: Option<Replay>,
}

/// Anti-rejeu à fenêtre glissante : un compteur déjà vu ou trop ancien est refusé,
/// mais un paquet qui arrive un peu en retard (ex. gros presse-papier fragmenté) passe.
#[derive(Clone)]
struct Replay {
    salt: [u8; 4],
    max: u64,
    seen: std::collections::BTreeSet<u64>,
}

const REPLAY_WINDOW: u64 = 4096;

impl Replay {
    fn new(salt: [u8; 4], counter: u64) -> Replay {
        Replay { salt, max: counter, seen: [counter].into() }
    }

    /// Vrai si le paquet est nouveau (et le mémorise).
    fn accept(&mut self, counter: u64) -> bool {
        if counter + REPLAY_WINDOW <= self.max || !self.seen.insert(counter) {
            return false;
        }
        if counter > self.max {
            self.max = counter;
            let floor = self.max.saturating_sub(REPLAY_WINDOW);
            self.seen = self.seen.split_off(&floor);
        }
        true
    }
}

/// Clés : le code de cet appareil, et éventuellement celui de l'autre appareil.
/// Deux appareils sont appairés si l'un connaît le code de l'autre.
struct Keys {
    own: Cipher,
    own_tag: [u8; 8],
    pair: Option<(Cipher, [u8; 8])>,
}

impl Keys {
    fn new(cfg: &Config) -> Keys {
        let pair = (proto::normalize_code(&cfg.pair_code).len() >= 4)
            .then(|| (Cipher::new(&cfg.pair_code), proto::code_tag(&cfg.pair_code)));
        Keys { own: Cipher::new(&cfg.code), own_tag: proto::code_tag(&cfg.code), pair }
    }
    /// Tag annoncé : celui du code de l'autre si on l'a saisi, sinon le nôtre.
    fn advertised(&self) -> [u8; 8] {
        self.pair.as_ref().map(|p| p.1).unwrap_or(self.own_tag)
    }
    fn knows(&self, tag: &[u8; 8]) -> bool {
        *tag == self.own_tag || self.pair.as_ref().is_some_and(|p| p.1 == *tag)
    }
    fn cipher_for(&self, tag: &[u8; 8]) -> &Cipher {
        match &self.pair {
            Some((c, t)) if t == tag => c,
            _ => &self.own,
        }
    }
    /// Déchiffre avec l'une ou l'autre clé ; renvoie aussi le tag de la clé utilisée.
    fn decode(&self, buf: &[u8]) -> Option<(Packet, [u8; 8])> {
        if let Some(p) = proto::decode(buf, Some(&self.own)) {
            return Some((p, self.own_tag));
        }
        let (c, t) = self.pair.as_ref()?;
        proto::decode(buf, Some(c)).map(|p| (p, *t))
    }
}

struct Shared {
    me: Beacon,
    keys: Keys,
    peer: Option<Peer>,
    salt: [u8; 4],
    counter: u64,
    /// IP de l'autre appareil saisie dans les réglages (annonces envoyées en direct).
    manual: Option<SocketAddr>,
}

impl Shared {
    /// Déchiffre une trame TCP avec notre code ou celui de l'appareil appairé.
    fn open_bulk(&self, buf: &[u8]) -> Option<(u64, Vec<u8>)> {
        proto::decode_bulk(buf, &self.keys.own).or_else(|| self.keys.pair.as_ref().and_then(|(c, _)| proto::decode_bulk(buf, c)))
    }

    fn paired(&self, b: &Beacon) -> bool {
        self.keys.knows(&b.tag)
    }
    fn peer_info(&self) -> Option<PeerInfo> {
        self.peer.as_ref().map(|p| PeerInfo { name: p.beacon.name.clone(), os: p.beacon.os, paired: self.paired(&p.beacon) })
    }
}

pub struct Net {
    sock: UdpSocket,
    shared: Arc<Mutex<Shared>>,
}

fn beacon_for(cfg: &Config) -> Beacon {
    Beacon {
        id: cfg.id,
        version: PROTO_VERSION,
        os: Os::current(),
        edge: cfg.edge,
        tag: Keys::new(cfg).advertised(),
        name: cfg.name.clone(),
    }
}

impl Net {
    /// Démarre le thread réseau. `notify` est appelé depuis ce thread.
    pub fn start(cfg: &Config, notify: impl Fn(NetEvent) + Send + 'static) -> std::io::Result<Net> {
        // Après une mise à jour, l'ancienne instance peut tenir le port quelques secondes.
        let mut tries = 0;
        let sock = loop {
            match UdpSocket::bind((Ipv4Addr::UNSPECIFIED, PORT)) {
                Ok(s) => break s,
                Err(_) if tries < 50 => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(200));
                }
                Err(e) => return Err(e),
            }
        };
        no_inherit(&sock);
        sock.set_broadcast(true)?;
        sock.set_read_timeout(Some(Duration::from_millis(250)))?;
        let shared = Arc::new(Mutex::new(Shared {
            me: beacon_for(cfg),
            keys: Keys::new(cfg),
            peer: None,
            salt: config::random_bytes::<4>(),
            counter: 0,
            manual: cfg.peer_addr(),
        }));
        let rx_sock = sock.try_clone()?;
        let sh = shared.clone();
        std::thread::Builder::new().name("net".into()).spawn(move || run(rx_sock, sh, notify))?;
        Ok(Net { sock, shared })
    }

    pub fn update_identity(&self, cfg: &Config) {
        let mut s = self.shared.lock().unwrap();
        let new = Keys::new(cfg);
        let code_changed = new.own_tag != s.keys.own_tag || new.pair.as_ref().map(|p| p.1) != s.keys.pair.as_ref().map(|p| p.1);
        s.me = beacon_for(cfg);
        s.keys = new;
        s.manual = cfg.peer_addr();
        if code_changed {
            if let Some(p) = s.peer.as_mut() {
                p.last_rx = None;
            }
        }
    }

    /// Pour un gros transfert : adresse TCP de l'appareil appairé, chiffrement à utiliser, notre id.
    pub fn bulk_target(&self) -> Option<(SocketAddr, Cipher, u64)> {
        let s = self.shared.lock().unwrap();
        let p = s.peer.as_ref().filter(|p| s.paired(&p.beacon))?;
        Some((SocketAddr::new(p.addr.ip(), PORT), s.keys.cipher_for(&p.beacon.tag).clone(), s.me.id))
    }

    /// Pour le serveur TCP : déchiffre une trame si elle vient de l'appareil appairé.
    pub fn bulk_opener(&self) -> impl Fn(&[u8]) -> Option<Vec<u8>> + Send + Clone + 'static {
        let shared = self.shared.clone();
        move |buf: &[u8]| {
            let s = shared.lock().unwrap();
            let (id, plain) = s.open_bulk(buf)?;
            (id != s.me.id).then_some(plain)
        }
    }

    pub fn send(&self, msg: Msg) {
        let (pkt, addr) = {
            let mut s = self.shared.lock().unwrap();
            let Some(p) = s.peer.as_ref() else { return };
            if !s.paired(&p.beacon) {
                return;
            }
            let (addr, tag) = (p.addr, p.beacon.tag);
            s.counter += 1;
            let cipher = s.keys.cipher_for(&tag);
            (proto::encode_data(cipher, s.me.id, s.salt, s.counter, &msg), addr)
        };
        if let Err(e) = self.sock.send_to(&pkt, addr) {
            config::log(&format!("envoi impossible ({} octets) : {e}", pkt.len()));
        }
        if msg.critical() {
            // Même paquet deux fois : le second est ignoré par l'anti-rejeu s'il arrive.
            let _ = self.sock.send_to(&pkt, addr);
        }
    }
}

/// Adresse IP locale de cet ordinateur (celle utilisée pour sortir sur le réseau).
pub fn local_ip() -> Option<Ipv4Addr> {
    // "connect" en UDP n'envoie rien : il choisit juste l'interface de sortie.
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    s.connect((Ipv4Addr::new(192, 168, 255, 255), 9)).or_else(|_| s.connect((Ipv4Addr::new(8, 8, 8, 8), 9))).ok()?;
    match s.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(ip) if !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

fn broadcast_targets() -> Vec<SocketAddr> {
    vec![SocketAddr::from((Ipv4Addr::BROADCAST, PORT))]
}

/// Empêche les processus lancés (curl, nouvelle version) d'hériter du socket :
/// sinon le port reste pris après la fermeture de l'ancienne instance.
pub fn no_inherit(_sock: &UdpSocket) {
    #[cfg(windows)]
    unsafe {
        use std::os::windows::io::AsRawSocket;
        use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT};
        SetHandleInformation(_sock.as_raw_socket() as _, HANDLE_FLAG_INHERIT, 0);
    }
}

fn run(sock: UdpSocket, shared: Arc<Mutex<Shared>>, notify: impl Fn(NetEvent)) {
    // Assez grand pour un presse-papier (datagramme UDP jusqu'à 64 Ko).
    let mut buf = vec![0u8; 65_536];
    let mut last_beacon = Instant::now() - BEACON_EVERY;
    let mut reported: Option<PeerInfo> = None;
    let mut rx_count: u64 = 0;
    loop {
        if last_beacon.elapsed() >= BEACON_EVERY {
            last_beacon = Instant::now();
            let (pkt, direct) = {
                let s = shared.lock().unwrap();
                let mut direct: Vec<SocketAddr> = s.peer.as_ref().map(|p| p.addr).into_iter().collect();
                direct.extend(s.manual.filter(|m| !direct.contains(m)));
                (proto::encode_beacon(&s.me), direct)
            };
            // Broadcast + envoi direct au pair connu : marche même si le broadcast ne passe que dans un sens.
            for t in broadcast_targets().into_iter().chain(direct) {
                if let Err(e) = sock.send_to(&pkt, t) {
                    config::log(&format!("annonce impossible : {e}"));
                }
            }
            // Pair perdu ?
            let mut s = shared.lock().unwrap();
            if s.peer.as_ref().is_some_and(|p| p.last_seen.elapsed() > PEER_TIMEOUT) {
                s.peer = None;
            }
        }

        let mut msg = None;
        if let Ok((n, from)) = sock.recv_from(&mut buf) {
            let mut s = shared.lock().unwrap();
            let decoded = proto::decode(&buf[..n], None)
                .filter(|p| matches!(p, Packet::Beacon(_)))
                .map(|p| (p, [0u8; 8]))
                .or_else(|| s.keys.decode(&buf[..n]));
            match decoded {
                Some((Packet::Beacon(b), _)) if b.id != s.me.id => {
                    let paired = s.paired(&b);
                    let replace = match s.peer.as_ref() {
                        None => true,
                        Some(p) if p.beacon.id == b.id => true,
                        // Un pair appairé passe devant un pair inconnu.
                        Some(p) => paired && !s.paired(&p.beacon),
                    };
                    if replace {
                        let last_rx = s.peer.as_ref().filter(|p| p.beacon.id == b.id).and_then(|p| p.last_rx.clone());
                        s.peer = Some(Peer { beacon: b, addr: from, last_seen: Instant::now(), last_rx });
                    }
                }
                Some((Packet::Data { id, salt, counter, msg: m }, key_tag)) if id != s.me.id => {
                    // Message déchiffré avec notre code = appareil appairé, même si on n'a
                    // jamais reçu ses annonces (broadcast bloqué dans un sens).
                    if s.peer.as_ref().is_none_or(|p| p.beacon.id != id && !s.paired(&p.beacon)) {
                        config::log(&format!("appareil appairé connu par ses messages ({from})"));
                        let tag = key_tag;
                        let edge = s.me.edge.opposite();
                        s.peer = Some(Peer {
                            beacon: Beacon { id, version: PROTO_VERSION, os: Os::Linux, edge, tag, name: "Autre appareil".into() },
                            addr: from,
                            last_seen: Instant::now(),
                            last_rx: None,
                        });
                    }
                    rx_count += 1;
                    if rx_count == 1 || rx_count % 2000 == 0 {
                        config::log(&format!("messages reçus : {rx_count} (dernier : {m:?})"));
                    }
                    if let Some(p) = s.peer.as_mut().filter(|p| p.beacon.id == id) {
                        let fresh = match p.last_rx.as_mut() {
                            Some(r) if r.salt == salt => r.accept(counter),
                            _ => {
                                // Nouvelle session de l'autre côté.
                                p.last_rx = Some(Replay::new(salt, counter));
                                true
                            }
                        };
                        if fresh {
                            p.last_seen = Instant::now();
                            p.addr = from;
                            msg = Some(m);
                        }
                    }
                }
                _ => {}
            }
        }

        let info = shared.lock().unwrap().peer_info();
        if info != reported {
            reported = info.clone();
            config::log(&format!("pair : {info:?}"));
            notify(NetEvent::Peer(info));
        }
        if let Some(m) = msg {
            notify(NetEvent::Msg(m));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Replay;

    #[test]
    fn replay_window() {
        let mut r = Replay::new([0; 4], 10);
        assert!(!r.accept(10)); // déjà vu
        assert!(r.accept(12));
        assert!(r.accept(11)); // en retard mais nouveau
        assert!(!r.accept(11));
        assert!(r.accept(10_000));
        assert!(!r.accept(12)); // trop ancien
    }
}
