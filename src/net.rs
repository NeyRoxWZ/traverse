//! Réseau local UDP : annonces toutes les secondes (broadcast), plusieurs ordinateurs
//! appairés à la fois (un par bord), messages chiffrés avec les codes d'appairage.

use crate::config::{self, Config};
use crate::detect::Edge;
use crate::proto::{self, Beacon, Cipher, Msg, Os, Packet, PORT};
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const BEACON_EVERY: Duration = Duration::from_secs(1);
/// Sans nouvelles (annonces ou messages) depuis ce délai : l'ordinateur est parti.
/// Large : le Wi-Fi perd parfois plusieurs annonces de suite (économie d'énergie, borne).
const PEER_TIMEOUT: Duration = Duration::from_secs(8);

/// Un ordinateur appairé et connecté.
#[derive(Clone, Debug, PartialEq)]
pub struct PeerInfo {
    pub id: u64,
    pub name: String,
    pub os: Os,
    /// Bord de notre écran derrière lequel il se trouve (None : inconnu).
    pub edge: Option<Edge>,
    /// Version du protocole (2+ : envoie des battements de cœur).
    pub version: u16,
    /// Son code, si on le connaît (sinon c'est lui qui connaît le nôtre).
    pub code: Option<String>,
    /// Il a le même code que nous (appairage des toutes premières versions).
    pub same_code: bool,
}

/// Un ordinateur avec Traverse vu sur le réseau.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: u64,
    pub name: String,
    pub os: Os,
    pub paired: bool,
    pub edge: Option<Edge>,
}

pub enum NetEvent {
    /// Les ordinateurs appairés connectés ont changé.
    Peers(Vec<PeerInfo>),
    /// Un autre ordinateur demande à s'appairer avec celui-ci.
    PairRequest { id: u64, name: String, addr: SocketAddr, public: [u8; 32] },
    /// Notre demande a été acceptée : id et code de l'autre appareil.
    Paired { id: u64, name: String, code: String },
    /// Notre demande a été refusée.
    PairRefused { name: String },
    /// Message chiffré reçu d'un ordinateur appairé (son id).
    Msg(u64, Msg),
}

/// File entre le fil réseau et le fil principal : les `Motion` consécutifs d'un même
/// ordinateur sont additionnés si le fil principal est occupé (évite l'accumulation sur Mac).
pub struct NetInbox {
    inner: Mutex<(Vec<NetEvent>, bool)>,
}

impl NetInbox {
    pub const fn new() -> Self {
        Self { inner: Mutex::new((Vec::new(), false)) }
    }

    /// Ajoute un évènement. Renvoie vrai s'il faut réveiller le fil principal.
    pub fn push(&self, ev: NetEvent) -> bool {
        let mut g = self.inner.lock().unwrap();
        if let NetEvent::Msg(from, Msg::Motion { dx, dy }) = ev {
            if let Some(NetEvent::Msg(last_from, Msg::Motion { dx: ldx, dy: ldy })) = g.0.last_mut() {
                if *last_from == from {
                    *ldx = ldx.saturating_add(dx);
                    *ldy = ldy.saturating_add(dy);
                    return false;
                }
            }
        }
        g.0.push(ev);
        if g.1 {
            false
        } else {
            g.1 = true;
            true
        }
    }

    /// Récupère tous les évènements en attente (appelé sur le fil principal).
    pub fn drain(&self) -> Vec<NetEvent> {
        let mut g = self.inner.lock().unwrap();
        g.1 = false;
        std::mem::take(&mut g.0)
    }
}

/// Demande d'appairage envoyée, en attente de réponse.
struct Pending {
    id: u64,
    name: String,
    secret: x25519_dalek::StaticSecret,
    since: Instant,
}

/// Un ordinateur vu sur le réseau (annonces ou messages).
struct Remote {
    beacon: Beacon,
    addr: SocketAddr,
    last_seen: Instant,
    /// Tag de la clé qui a déchiffré ses messages (s'il nous connaît sans qu'on le connaisse).
    msg_tag: Option<[u8; 8]>,
    /// Anti-rejeu de sa session en cours.
    last_rx: Option<Replay>,
    /// Sessions précédentes (sels) : leurs paquets rejoués sont refusés.
    old_salts: Vec<[u8; 4]>,
    /// Dernier message chiffré reçu de lui.
    last_data: Option<Instant>,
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

/// Clé d'un ordinateur appairé (son code), et sa place autour de notre écran.
struct PeerKey {
    cipher: Cipher,
    tag: [u8; 8],
    edge: Edge,
    code: String,
}

/// Clés : notre code + ceux des ordinateurs appairés. Deux ordinateurs sont appairés si
/// l'un connaît le code de l'autre ; après échange (Introduce), chacun connaît les deux.
struct Keys {
    own: Cipher,
    own_tag: [u8; 8],
    peers: Vec<PeerKey>,
}

impl Keys {
    fn new(cfg: &Config) -> Keys {
        let peers = cfg
            .peers
            .iter()
            .map(|p| PeerKey { cipher: Cipher::new(&p.code), tag: proto::code_tag(&p.code), edge: p.edge, code: p.code.clone() })
            .collect();
        Keys { own: Cipher::new(&cfg.code), own_tag: proto::code_tag(&cfg.code), peers }
    }
    fn peer(&self, tag: &[u8; 8]) -> Option<&PeerKey> {
        self.peers.iter().find(|p| p.tag == *tag)
    }
    /// Déchiffre avec notre clé ou celle d'un appareil ; renvoie aussi le tag de la clé.
    fn decode(&self, buf: &[u8]) -> Option<(Packet, [u8; 8])> {
        if let Some(p) = proto::decode(buf, Some(&self.own)) {
            return Some((p, self.own_tag));
        }
        self.peers.iter().find_map(|k| proto::decode(buf, Some(&k.cipher)).map(|p| (p, k.tag)))
    }
    fn open_bulk(&self, buf: &[u8]) -> Option<(u64, Vec<u8>)> {
        proto::decode_bulk(buf, &self.own).or_else(|| self.peers.iter().find_map(|k| proto::decode_bulk(buf, &k.cipher)))
    }
}

struct Shared {
    me: Beacon,
    keys: Keys,
    remotes: Vec<Remote>,
    salt: [u8; 4],
    counter: u64,
    /// IP de l'autre appareil saisie dans les réglages (annonces envoyées en direct).
    manual: Option<SocketAddr>,
    pending: Option<Pending>,
    peers_dirty: bool,
}

impl Shared {
    /// La clé qui nous lie à cet ordinateur (la sienne si on la connaît, sinon la nôtre).
    fn link<'a>(&'a self, r: &Remote) -> Option<(&'a Cipher, Option<&'a PeerKey>)> {
        if let Some(k) = self.keys.peer(&r.beacon.tag).or_else(|| r.msg_tag.and_then(|t| self.keys.peer(&t))) {
            return Some((&k.cipher, Some(k)));
        }
        let knows_us = r.beacon.tag == self.keys.own_tag || r.msg_tag == Some(self.keys.own_tag);
        knows_us.then_some((&self.keys.own, None))
    }

    fn paired(&self, r: &Remote) -> bool {
        self.link(r).is_some()
    }

    /// Appairés, présents, et avec la même version de Traverse que nous.
    fn connected(&self) -> impl Iterator<Item = &Remote> {
        self.remotes.iter().filter(|r| r.last_seen.elapsed() < PEER_TIMEOUT && self.paired(r) && same_version(r))
    }

    /// Appairés et présents, mais avec une autre version : mis à l'écart.
    fn outdated(&self) -> impl Iterator<Item = &Remote> {
        self.remotes.iter().filter(|r| r.last_seen.elapsed() < PEER_TIMEOUT && self.paired(r) && !same_version(r))
    }

    fn info(&self, r: &Remote) -> PeerInfo {
        let key = self.link(r).and_then(|(_, k)| k);
        // Inconnu de notre côté : il nous a placé derrière son bord `beacon.edge`.
        let edge = key.map(|k| k.edge).or_else(|| self.paired(r).then(|| r.beacon.edge.opposite()));
        let same_code = r.beacon.tag == self.keys.own_tag;
        PeerInfo {
            id: r.beacon.id,
            name: r.beacon.name.clone(),
            os: r.beacon.os,
            edge,
            version: r.beacon.version,
            code: key.map(|k| k.code.clone()),
            same_code,
        }
    }

    fn peers_info(&self) -> Vec<PeerInfo> {
        let mut v: Vec<PeerInfo> = self.connected().map(|r| self.info(r)).collect();
        v.sort_by_key(|p| p.id);
        v
    }

    /// Paquet chiffré pour cet ordinateur.
    fn encode_for(&mut self, id: u64, msg: &Msg) -> Option<(Vec<u8>, SocketAddr)> {
        let r = self.remotes.iter().find(|r| r.beacon.id == id)?;
        let (cipher, _) = self.link(r)?;
        let cipher = cipher.clone();
        let addr = r.addr;
        self.counter += 1;
        Some((proto::encode_data(&cipher, self.me.id, self.salt, self.counter, msg), addr))
    }
}

pub struct Net {
    sock: UdpSocket,
    shared: Arc<Mutex<Shared>>,
}

impl Net {
    /// Envoi utilisable depuis n'importe quel fil (son).
    pub fn sender(&self) -> impl Fn(u64, Msg) + Send + Sync + 'static {
        let sock = self.sock.try_clone().ok();
        let shared = self.shared.clone();
        move |id, msg| {
            let Some(sock) = &sock else { return };
            let enc = shared.lock().unwrap().encode_for(id, &msg);
            if let Some((pkt, addr)) = enc {
                let _ = sock.send_to(&pkt, addr);
            }
        }
    }
}

fn beacon_for(cfg: &Config) -> Beacon {
    Beacon {
        id: cfg.id,
        version: proto::app_version_code(),
        os: Os::current(),
        // Pour les anciennes versions : le bord du premier appareil.
        edge: cfg.peers.first().map(|p| p.edge).unwrap_or(Edge::Right),
        tag: proto::code_tag(&cfg.code),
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
            remotes: Vec::new(),
            salt: config::random_bytes::<4>(),
            counter: 0,
            manual: cfg.peer_addr(),
            pending: None,
            peers_dirty: true,
        }));
        let rx_sock = sock.try_clone()?;
        let sh = shared.clone();
        std::thread::Builder::new().name("net".into()).spawn(move || run(rx_sock, sh, notify))?;
        Ok(Net { sock, shared })
    }

    pub fn update_identity(&self, cfg: &Config) {
        let mut s = self.shared.lock().unwrap();
        s.me = beacon_for(cfg);
        s.keys = Keys::new(cfg);
        s.manual = cfg.peer_addr();
        // Codes changés (ordinateur oublié…) : on oublie aussi qui nous écrivait avec quelle clé.
        for r in s.remotes.iter_mut() {
            r.msg_tag = None;
        }
        s.peers_dirty = true;
    }

    /// Ordinateurs avec Traverse vus sur le réseau.
    pub fn devices(&self) -> Vec<Device> {
        let s = self.shared.lock().unwrap();
        let mut v: Vec<Device> = s
            .remotes
            .iter()
            .filter(|r| r.last_seen.elapsed() < PEER_TIMEOUT)
            .map(|r| {
                let i = s.info(r);
                Device { id: i.id, name: i.name, os: i.os, paired: s.paired(r), edge: i.edge }
            })
            .collect();
        v.sort_by_key(|d| d.id);
        v
    }


    /// Demande à un ordinateur du réseau de s'appairer. Renvoie son nom.
    pub fn request_pair(&self, id: u64) -> Option<String> {
        let (pkt, addr, name) = {
            let mut s = self.shared.lock().unwrap();
            let d = s.remotes.iter().find(|d| d.beacon.id == id)?;
            let (addr, name) = (d.addr, d.beacon.name.clone());
            let secret = x25519_dalek::StaticSecret::from(config::random_bytes::<32>());
            let public = x25519_dalek::PublicKey::from(&secret);
            let pkt = proto::encode_pair_request(s.me.id, public.as_bytes(), &s.me.name);
            s.pending = Some(Pending { id, name: name.clone(), secret, since: Instant::now() });
            (pkt, addr, name)
        };
        let _ = self.sock.send_to(&pkt, addr);
        let _ = self.sock.send_to(&pkt, addr);
        Some(name)
    }

    /// Répond à une demande d'appairage. Si accepté, notre code part chiffré.
    pub fn answer_pair(&self, addr: SocketAddr, their_public: [u8; 32], accept: bool, my_code: &str) {
        let id = self.shared.lock().unwrap().me.id;
        let secret = x25519_dalek::StaticSecret::from(config::random_bytes::<32>());
        let public = x25519_dalek::PublicKey::from(&secret);
        let shared = secret.diffie_hellman(&x25519_dalek::PublicKey::from(their_public));
        let pkt = proto::encode_pair_reply(id, accept, public.as_bytes(), shared.as_bytes(), my_code);
        let _ = self.sock.send_to(&pkt, addr);
        let _ = self.sock.send_to(&pkt, addr);
    }

    /// Pour un gros transfert vers `id` : adresse TCP, chiffrement à utiliser, notre id.
    pub fn bulk_target(&self, id: u64) -> Option<(SocketAddr, Cipher, u64)> {
        let s = self.shared.lock().unwrap();
        let r = s.connected().find(|r| r.beacon.id == id)?;
        let (c, _) = s.link(r)?;
        Some((SocketAddr::new(r.addr.ip(), PORT), c.clone(), s.me.id))
    }

    /// Tous les ordinateurs appairés connectés (presse-papier).
    pub fn bulk_targets(&self) -> Vec<(SocketAddr, Cipher, u64)> {
        let s = self.shared.lock().unwrap();
        s.connected()
            .filter_map(|r| s.link(r).map(|(c, _)| (SocketAddr::new(r.addr.ip(), PORT), c.clone(), s.me.id)))
            .collect()
    }

    /// Pour le serveur TCP : déchiffre une trame si elle vient de l'appareil appairé.
    pub fn bulk_opener(&self) -> impl Fn(&[u8]) -> Option<Vec<u8>> + Send + Clone + 'static {
        let shared = self.shared.clone();
        move |buf: &[u8]| {
            let s = shared.lock().unwrap();
            let (id, plain) = s.keys.open_bulk(buf)?;
            // Pas de transfert avec un ordinateur d'une autre version.
            let other_version = s.remotes.iter().any(|r| r.beacon.id == id && !same_version(r));
            (id != s.me.id && !other_version).then_some(plain)
        }
    }

    /// Ordinateurs appairés avec une autre version : (id, nom, version annoncée).
    pub fn outdated(&self) -> Vec<(u64, String, u16)> {
        let s = self.shared.lock().unwrap();
        s.outdated().map(|r| (r.beacon.id, r.beacon.name.clone(), r.beacon.version)).collect()
    }

    /// Cet ordinateur a-t-il la même version que nous ? (inconnu : oui)
    pub fn compatible(&self, id: u64) -> bool {
        self.shared.lock().unwrap().remotes.iter().find(|r| r.beacon.id == id).is_none_or(same_version)
    }

    /// Dernier message chiffré reçu de cet ordinateur.
    pub fn last_data(&self, id: u64) -> Option<Instant> {
        self.shared.lock().unwrap().remotes.iter().find(|r| r.beacon.id == id).and_then(|r| r.last_data)
    }

    /// Message pour un ordinateur appairé précis.
    pub fn send_to(&self, id: u64, msg: Msg) {
        let Some((pkt, addr)) = self.shared.lock().unwrap().encode_for(id, &msg) else { return };
        self.emit(&pkt, addr, msg.critical());
    }

    /// Message pour tous les ordinateurs appairés connectés.
    pub fn send_all(&self, msg: Msg) {
        let pkts: Vec<(Vec<u8>, SocketAddr)> = {
            let mut s = self.shared.lock().unwrap();
            let ids: Vec<u64> = s.connected().map(|r| r.beacon.id).collect();
            ids.into_iter().filter_map(|id| s.encode_for(id, &msg)).collect()
        };
        for (pkt, addr) in pkts {
            self.emit(&pkt, addr, msg.critical());
        }
    }

    fn emit(&self, pkt: &[u8], addr: SocketAddr, twice: bool) {
        if let Err(e) = self.sock.send_to(pkt, addr) {
            config::log(&format!("envoi impossible ({} octets) : {e}", pkt.len()));
        }
        if twice {
            // Même paquet deux fois : le second est ignoré par l'anti-rejeu s'il arrive.
            let _ = self.sock.send_to(pkt, addr);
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

/// Même version de Traverse que nous (indispensable pour fonctionner ensemble).
fn same_version(r: &Remote) -> bool {
    r.beacon.version == proto::app_version_code()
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
    let mut reported: Vec<PeerInfo> = Vec::new();
    let mut rx_count: u64 = 0;
    loop {
        let mut peers_dirty = false;
        if last_beacon.elapsed() >= BEACON_EVERY {
            last_beacon = Instant::now();
            peers_dirty = true;
            let (pkt, direct) = {
                let mut s = shared.lock().unwrap();
                s.remotes.retain(|r| r.last_seen.elapsed() < PEER_TIMEOUT * 4);
                let mut direct: Vec<SocketAddr> = s.connected().map(|r| r.addr).collect();
                if let Some(m) = s.manual.filter(|m| !direct.contains(m)) {
                    direct.push(m);
                }
                (proto::encode_beacon(&s.me), direct)
            };
            // Broadcast + envoi direct aux appareils connus : marche même si le broadcast ne passe que dans un sens.
            for t in broadcast_targets().into_iter().chain(direct) {
                if let Err(e) = sock.send_to(&pkt, t) {
                    config::log(&format!("annonce impossible : {e}"));
                }
            }
        }

        let mut events = Vec::new();
        let mut audio_pkt: Option<(u64, u8, Vec<u8>)> = None;
        if let Ok((n, from)) = sock.recv_from(&mut buf) {
            let mut s = shared.lock().unwrap();
            if std::mem::take(&mut s.peers_dirty) {
                peers_dirty = true;
            }
            let decoded = proto::decode(&buf[..n], None)
                .filter(|p| matches!(p, Packet::Beacon(_) | Packet::PairRequest { .. } | Packet::PairReply { .. }))
                .map(|p| (p, [0u8; 8]))
                .or_else(|| s.keys.decode(&buf[..n]));
            match decoded {
                Some((Packet::PairRequest { id, public, name }, _)) if id != s.me.id => {
                    events.push(NetEvent::PairRequest { id, name, addr: from, public });
                }
                Some((Packet::PairReply { id, accepted, public }, _)) if id != s.me.id => {
                    peers_dirty = true;
                    if let Some(p) = s.pending.take_if(|p| p.id == id && p.since.elapsed() < Duration::from_secs(120)) {
                        events.push(if !accepted {
                            NetEvent::PairRefused { name: p.name }
                        } else {
                            let shared = p.secret.diffie_hellman(&x25519_dalek::PublicKey::from(public));
                            match proto::open_pair_reply(&buf[..n], shared.as_bytes()) {
                                Some(code) => NetEvent::Paired { id, name: p.name, code },
                                None => NetEvent::PairRefused { name: p.name },
                            }
                        });
                    }
                }
                Some((Packet::Beacon(b), _)) if b.id != s.me.id => {
                    peers_dirty = true;
                    match s.remotes.iter_mut().find(|r| r.beacon.id == b.id) {
                        Some(r) => {
                            r.beacon = b;
                            r.addr = from;
                            r.last_seen = Instant::now();
                        }
                        None => s.remotes.push(Remote {
                            beacon: b,
                            addr: from,
                            last_seen: Instant::now(),
                            msg_tag: None,
                            last_rx: None,
                            old_salts: Vec::new(),
                            last_data: None,
                        }),
                    }
                }
                Some((Packet::Data { id, salt, counter, msg: m }, key_tag)) if id != s.me.id => {
                    // Message déchiffré avec une de nos clés = appareil appairé, même si on n'a
                    // jamais reçu ses annonces (broadcast bloqué dans un sens).
                    if !s.remotes.iter().any(|r| r.beacon.id == id) {
                        peers_dirty = true;
                        config::log(&format!("appareil appairé connu par ses messages ({from})"));
                        let edge = Edge::Right;
                        let beacon = Beacon { id, version: proto::app_version_code(), os: Os::Linux, edge, tag: [0; 8], name: "Autre appareil".into() };
                        s.remotes.push(Remote {
                            beacon,
                            addr: from,
                            last_seen: Instant::now(),
                            msg_tag: None,
                            last_rx: None,
                            old_salts: Vec::new(),
                            last_data: None,
                        });
                    }
                    rx_count += 1;
                    if (rx_count == 1 || rx_count % 2000 == 0) && !matches!(m, Msg::Audio { .. }) {
                        config::log(&format!("messages reçus : {rx_count} (dernier : {m:?})"));
                    }
                    let r = s.remotes.iter_mut().find(|r| r.beacon.id == id).unwrap();
                    let fresh = match r.last_rx.as_mut() {
                        Some(x) if x.salt == salt => x.accept(counter),
                        // Sel d'une session précédente : paquet rejoué, refusé.
                        _ if r.old_salts.contains(&salt) => false,
                        prev => {
                            // Nouvelle session de l'autre côté.
                            if let Some(p) = prev {
                                let old = p.salt;
                                r.old_salts.push(old);
                                if r.old_salts.len() > 64 {
                                    r.old_salts.remove(0);
                                }
                            }
                            r.last_rx = Some(Replay::new(salt, counter));
                            true
                        }
                    };
                    if fresh {
                        if r.msg_tag != Some(key_tag) {
                            r.msg_tag = Some(key_tag);
                            peers_dirty = true;
                        }
                        r.last_seen = Instant::now();
                        r.last_data = Some(Instant::now());
                        r.addr = from;
                        match m {
                            // Le son ne passe pas par le fil principal (traité hors du verrou shared).
                            Msg::Audio { kind, data, .. } => audio_pkt = Some((id, kind, data)),
                            m => events.push(NetEvent::Msg(id, m)),
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some((id, kind, data)) = audio_pkt {
            crate::audio::on_audio(id, kind, &data);
        }

        if peers_dirty {
            let info = shared.lock().unwrap().peers_info();
            if info != reported {
                reported = info.clone();
                let names: Vec<String> = info.iter().map(|p| format!("{} ({:?}, {:?})", p.name, p.os, p.edge)).collect();
                config::log(&format!("appareils connectés : {}", if names.is_empty() { "aucun".into() } else { names.join(", ") }));
                notify(NetEvent::Peers(info));
            }
        }
        for e in events {
            notify(e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{NetEvent, NetInbox, Replay};
    use crate::proto::Msg;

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

    #[test]
    fn net_inbox_coalesces_adjacent_motion_preserving_order() {
        let inbox = NetInbox::new();
        assert!(inbox.push(NetEvent::Msg(1, Msg::Motion { dx: 1, dy: 2 })));
        assert!(!inbox.push(NetEvent::Msg(1, Msg::Motion { dx: 3, dy: -1 })));
        assert!(!inbox.push(NetEvent::Msg(1, Msg::Button { button: 0, down: true })));
        assert!(!inbox.push(NetEvent::Msg(1, Msg::Motion { dx: 5, dy: 6 })));
        assert!(!inbox.push(NetEvent::Msg(1, Msg::Motion { dx: -2, dy: 4 })));
        assert!(!inbox.push(NetEvent::Msg(2, Msg::Motion { dx: 1, dy: 1 })));

        let got = inbox.drain();
        assert_eq!(got.len(), 4);
        assert!(matches!(got[0], NetEvent::Msg(1, Msg::Motion { dx: 4, dy: 1 })));
        assert!(matches!(got[1], NetEvent::Msg(1, Msg::Button { button: 0, down: true })));
        assert!(matches!(got[2], NetEvent::Msg(1, Msg::Motion { dx: 3, dy: 10 })));
        assert!(matches!(got[3], NetEvent::Msg(2, Msg::Motion { dx: 1, dy: 1 })));

        // Après drain, un nouvel évènement demande de nouveau le réveil du fil principal.
        assert!(inbox.push(NetEvent::Msg(1, Msg::Motion { dx: 2, dy: 0 })));
    }
}
