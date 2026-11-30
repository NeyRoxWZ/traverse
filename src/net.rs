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
    /// Dernier (sel, compteur) reçu : anti-rejeu.
    last_rx: Option<([u8; 4], u64)>,
}

struct Shared {
    me: Beacon,
    cipher: Cipher,
    peer: Option<Peer>,
    salt: [u8; 4],
    counter: u64,
}

impl Shared {
    fn paired(&self, b: &Beacon) -> bool {
        b.tag == self.me.tag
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
        tag: proto::code_tag(&cfg.code),
        name: cfg.name.clone(),
    }
}

impl Net {
    /// Démarre le thread réseau. `notify` est appelé depuis ce thread.
    pub fn start(cfg: &Config, notify: impl Fn(NetEvent) + Send + 'static) -> std::io::Result<Net> {
        let sock = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, PORT))?;
        sock.set_broadcast(true)?;
        sock.set_read_timeout(Some(Duration::from_millis(250)))?;
        let shared = Arc::new(Mutex::new(Shared {
            me: beacon_for(cfg),
            cipher: Cipher::new(&cfg.code),
            peer: None,
            salt: config::random_bytes::<4>(),
            counter: 0,
        }));
        let rx_sock = sock.try_clone()?;
        let sh = shared.clone();
        std::thread::Builder::new().name("net".into()).spawn(move || run(rx_sock, sh, notify))?;
        Ok(Net { sock, shared })
    }

    pub fn update_identity(&self, cfg: &Config) {
        let mut s = self.shared.lock().unwrap();
        let code_changed = s.me.tag != proto::code_tag(&cfg.code);
        s.me = beacon_for(cfg);
        if code_changed {
            s.cipher = Cipher::new(&cfg.code);
            if let Some(p) = s.peer.as_mut() {
                p.last_rx = None;
            }
        }
    }

    pub fn send(&self, msg: Msg) {
        let (pkt, addr) = {
            let mut s = self.shared.lock().unwrap();
            let Some(p) = s.peer.as_ref() else { return };
            if !s.paired(&p.beacon) {
                return;
            }
            let addr = p.addr;
            s.counter += 1;
            (proto::encode_data(&s.cipher, s.me.id, s.salt, s.counter, &msg), addr)
        };
        let _ = self.sock.send_to(&pkt, addr);
        if msg.critical() {
            // Même paquet deux fois : le second est ignoré par l'anti-rejeu s'il arrive.
            let _ = self.sock.send_to(&pkt, addr);
        }
    }
}

fn broadcast_targets() -> Vec<SocketAddr> {
    vec![SocketAddr::from((Ipv4Addr::BROADCAST, PORT))]
}

fn run(sock: UdpSocket, shared: Arc<Mutex<Shared>>, notify: impl Fn(NetEvent)) {
    let mut buf = [0u8; 1500];
    let mut last_beacon = Instant::now() - BEACON_EVERY;
    let mut reported: Option<PeerInfo> = None;
    let mut rx_count: u64 = 0;
    loop {
        if last_beacon.elapsed() >= BEACON_EVERY {
            last_beacon = Instant::now();
            let (pkt, direct) = {
                let s = shared.lock().unwrap();
                (proto::encode_beacon(&s.me), s.peer.as_ref().map(|p| p.addr))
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
            match proto::decode(&buf[..n], Some(&s.cipher)) {
                Some(Packet::Beacon(b)) if b.id != s.me.id => {
                    let paired = s.paired(&b);
                    let replace = match s.peer.as_ref() {
                        None => true,
                        Some(p) if p.beacon.id == b.id => true,
                        // Un pair appairé passe devant un pair inconnu.
                        Some(p) => paired && !s.paired(&p.beacon),
                    };
                    if replace {
                        let last_rx = s.peer.as_ref().filter(|p| p.beacon.id == b.id).and_then(|p| p.last_rx);
                        s.peer = Some(Peer { beacon: b, addr: from, last_seen: Instant::now(), last_rx });
                    }
                }
                Some(Packet::Data { id, salt, counter, msg: m }) if id != s.me.id => {
                    // Message déchiffré avec notre code = appareil appairé, même si on n'a
                    // jamais reçu ses annonces (broadcast bloqué dans un sens).
                    if s.peer.as_ref().is_none_or(|p| p.beacon.id != id && !s.paired(&p.beacon)) {
                        config::log(&format!("appareil appairé connu par ses messages ({from})"));
                        let tag = s.me.tag;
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
                        let fresh = match p.last_rx {
                            Some((ls, lc)) if ls == salt => counter > lc,
                            _ => true, // nouvelle session de l'autre côté
                        };
                        if fresh {
                            p.last_rx = Some((salt, counter));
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
