//! Protocole réseau : annonces en clair (découverte) + messages chiffrés (souris/clavier).
//!
//! Paquet : "TRV1" | type u8 | id expéditeur u64 | contenu
//!   type 0 (annonce) : version u16 | os u8 | bord u8 | tag code [8] | nom (utf8)
//!   type 1 (données) : sel [4] | compteur u64 | ChaCha20-Poly1305(message)

use crate::detect::Edge;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use sha2::{Digest, Sha256};

pub const PORT: u16 = 24842;
pub const MAGIC: &[u8; 4] = b"TRV1";
pub const PROTO_VERSION: u16 = 1;
const HEADER: usize = 4 + 1 + 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Os {
    Windows,
    Mac,
    Linux,
}

impl Os {
    pub fn current() -> Os {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::Mac
        } else {
            Os::Linux
        }
    }
    fn to_u8(self) -> u8 {
        match self {
            Os::Windows => 1,
            Os::Mac => 2,
            Os::Linux => 3,
        }
    }
    fn from_u8(v: u8) -> Option<Os> {
        Some(match v {
            1 => Os::Windows,
            2 => Os::Mac,
            3 => Os::Linux,
            _ => return None,
        })
    }
}

fn edge_to_u8(e: Edge) -> u8 {
    match e {
        Edge::Left => 0,
        Edge::Right => 1,
        Edge::Top => 2,
        Edge::Bottom => 3,
    }
}

fn edge_from_u8(v: u8) -> Option<Edge> {
    Some(match v {
        0 => Edge::Left,
        1 => Edge::Right,
        2 => Edge::Top,
        3 => Edge::Bottom,
        _ => return None,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Beacon {
    pub id: u64,
    pub version: u16,
    pub os: Os,
    pub edge: Edge,
    pub tag: [u8; 8],
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    /// Le curseur arrive chez toi. `edge` = bord de l'expéditeur par lequel il est sorti.
    Enter { edge: Edge, frac: f32 },
    /// Le curseur repart chez l'expéditeur du Enter, à la position `frac` le long du bord.
    Leave { frac: f32 },
    /// Arrêt immédiat (touche panique, perte de connexion).
    Abort,
    Motion { dx: i16, dy: i16 },
    Button { button: u8, down: bool },
    /// Molette en 1/120e de cran (convention Windows).
    Wheel { dx: i16, dy: i16 },
    /// Touche en code HID (USB usage page 0x07), indépendant du système.
    Key { hid: u16, down: bool },
    /// Texte du presse-papier de l'expéditeur (copié chez lui).
    Clipboard(String),
    /// L'expéditeur vient d'être verrouillé.
    Lock,
    /// L'expéditeur se met en veille.
    Sleep,
}

impl Msg {
    /// Messages qu'on ne doit pas perdre : envoyés en double.
    pub fn critical(&self) -> bool {
        !matches!(self, Msg::Motion { .. })
    }

    fn encode(&self, out: &mut Vec<u8>) {
        match *self {
            Msg::Enter { edge, frac } => {
                out.push(1);
                out.push(edge_to_u8(edge));
                out.extend_from_slice(&frac.to_le_bytes());
            }
            Msg::Leave { frac } => {
                out.push(2);
                out.extend_from_slice(&frac.to_le_bytes());
            }
            Msg::Abort => out.push(3),
            Msg::Motion { dx, dy } => {
                out.push(4);
                out.extend_from_slice(&dx.to_le_bytes());
                out.extend_from_slice(&dy.to_le_bytes());
            }
            Msg::Button { button, down } => {
                out.push(5);
                out.push(button);
                out.push(down as u8);
            }
            Msg::Wheel { dx, dy } => {
                out.push(6);
                out.extend_from_slice(&dx.to_le_bytes());
                out.extend_from_slice(&dy.to_le_bytes());
            }
            Msg::Key { hid, down } => {
                out.push(7);
                out.extend_from_slice(&hid.to_le_bytes());
                out.push(down as u8);
            }
            Msg::Clipboard(ref text) => {
                out.push(8);
                out.extend_from_slice(text.as_bytes());
            }
            Msg::Lock => out.push(9),
            Msg::Sleep => out.push(10),
        }
    }

    fn decode(b: &[u8]) -> Option<Msg> {
        let (&t, r) = b.split_first()?;
        let f32_at = |i: usize| r.get(i..i + 4).map(|s| f32::from_le_bytes(s.try_into().unwrap()));
        let i16_at = |i: usize| r.get(i..i + 2).map(|s| i16::from_le_bytes(s.try_into().unwrap()));
        Some(match t {
            1 => Msg::Enter { edge: edge_from_u8(*r.first()?)?, frac: f32_at(1)?.clamp(0.0, 1.0) },
            2 => Msg::Leave { frac: f32_at(0)?.clamp(0.0, 1.0) },
            3 => Msg::Abort,
            4 => Msg::Motion { dx: i16_at(0)?, dy: i16_at(2)? },
            5 => Msg::Button { button: *r.first()?, down: *r.get(1)? != 0 },
            6 => Msg::Wheel { dx: i16_at(0)?, dy: i16_at(2)? },
            7 => Msg::Key { hid: i16_at(0)? as u16, down: *r.get(2)? != 0 },
            8 => Msg::Clipboard(String::from_utf8(r.to_vec()).ok()?),
            9 => Msg::Lock,
            10 => Msg::Sleep,
            _ => return None,
        })
    }
}

/// Code d'appairage normalisé : majuscules, lettres/chiffres seulement.
pub fn normalize_code(code: &str) -> String {
    code.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).collect()
}

fn hash(label: &str, code: &str) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(label.as_bytes());
    h.update(normalize_code(code).as_bytes());
    h.finalize().into()
}

/// Empreinte publique du code (annonces) : deux machines avec le même code ont le même tag.
pub fn code_tag(code: &str) -> [u8; 8] {
    hash("traverse/v1/tag/", code)[..8].try_into().unwrap()
}

#[derive(Clone)]
pub struct Cipher {
    aead: ChaCha20Poly1305,
}

impl Cipher {
    pub fn new(code: &str) -> Cipher {
        let key = Key::from(hash("traverse/v1/key/", code));
        Cipher { aead: ChaCha20Poly1305::new(&key) }
    }
}

pub fn encode_beacon(b: &Beacon) -> Vec<u8> {
    let mut out = Vec::with_capacity(64);
    out.extend_from_slice(MAGIC);
    out.push(0);
    out.extend_from_slice(&b.id.to_le_bytes());
    out.extend_from_slice(&b.version.to_le_bytes());
    out.push(b.os.to_u8());
    out.push(edge_to_u8(b.edge));
    out.extend_from_slice(&b.tag);
    let name = b.name.as_bytes();
    out.extend_from_slice(&name[..name.len().min(64)]);
    out
}

pub fn encode_data(c: &Cipher, id: u64, salt: [u8; 4], counter: u64, msg: &Msg) -> Vec<u8> {
    let mut out = Vec::with_capacity(48);
    out.extend_from_slice(MAGIC);
    out.push(1);
    out.extend_from_slice(&id.to_le_bytes());
    let mut nonce = [0u8; 12];
    nonce[..4].copy_from_slice(&salt);
    nonce[4..].copy_from_slice(&counter.to_le_bytes());
    out.extend_from_slice(&nonce);
    let mut plain = Vec::with_capacity(8);
    msg.encode(&mut plain);
    let aad = out[..HEADER].to_vec();
    let ct = c.aead.encrypt(&Nonce::from(nonce), Payload { msg: &plain, aad: &aad }).expect("chiffrement");
    out.extend_from_slice(&ct);
    out
}

/// Trame du canal TCP (gros transferts) : "TRV1" | 2 | id u64 | nonce aléatoire [12] | chiffré.
pub fn encode_bulk(c: &Cipher, id: u64, plain: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(plain.len() + 48);
    out.extend_from_slice(MAGIC);
    out.push(2);
    out.extend_from_slice(&id.to_le_bytes());
    let nonce = crate::config::random_bytes::<12>();
    out.extend_from_slice(&nonce);
    let aad = out[..HEADER].to_vec();
    let ct = c.aead.encrypt(&Nonce::from(nonce), Payload { msg: plain, aad: &aad }).expect("chiffrement");
    out.extend_from_slice(&ct);
    out
}

/// Déchiffre une trame TCP. Renvoie (id expéditeur, contenu).
pub fn decode_bulk(buf: &[u8], c: &Cipher) -> Option<(u64, Vec<u8>)> {
    if buf.len() < HEADER + 12 + 16 || &buf[..4] != MAGIC || buf[4] != 2 {
        return None;
    }
    let id = u64::from_le_bytes(buf[5..13].try_into().unwrap());
    let nonce: [u8; 12] = buf[HEADER..HEADER + 12].try_into().unwrap();
    let plain = c.aead.decrypt(&Nonce::from(nonce), Payload { msg: &buf[HEADER + 12..], aad: &buf[..HEADER] }).ok()?;
    Some((id, plain))
}

pub enum Packet {
    Beacon(Beacon),
    /// id expéditeur, sel, compteur, message déchiffré
    Data { id: u64, salt: [u8; 4], counter: u64, msg: Msg },
}

/// Décode un paquet reçu. Les données ne sont acceptées que si elles se déchiffrent avec notre code.
pub fn decode(buf: &[u8], cipher: Option<&Cipher>) -> Option<Packet> {
    if buf.len() < HEADER || &buf[..4] != MAGIC {
        return None;
    }
    let kind = buf[4];
    let id = u64::from_le_bytes(buf[5..13].try_into().unwrap());
    let r = &buf[HEADER..];
    match kind {
        0 => {
            if r.len() < 12 {
                return None;
            }
            Some(Packet::Beacon(Beacon {
                id,
                version: u16::from_le_bytes([r[0], r[1]]),
                os: Os::from_u8(r[2])?,
                edge: edge_from_u8(r[3])?,
                tag: r[4..12].try_into().unwrap(),
                name: String::from_utf8_lossy(&r[12..]).into_owned(),
            }))
        }
        1 => {
            let c = cipher?;
            if r.len() < 12 + 16 {
                return None;
            }
            let nonce: [u8; 12] = r[..12].try_into().unwrap();
            let plain = c.aead.decrypt(&Nonce::from(nonce), Payload { msg: &r[12..], aad: &buf[..HEADER] }).ok()?;
            Some(Packet::Data {
                id,
                salt: nonce[..4].try_into().unwrap(),
                counter: u64::from_le_bytes(nonce[4..].try_into().unwrap()),
                msg: Msg::decode(&plain)?,
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_data() {
        let c = Cipher::new("abcd-1234");
        let msgs = [
            Msg::Enter { edge: Edge::Right, frac: 0.25 },
            Msg::Leave { frac: 0.5 },
            Msg::Abort,
            Msg::Motion { dx: -3, dy: 7 },
            Msg::Button { button: 1, down: true },
            Msg::Wheel { dx: 0, dy: -120 },
            Msg::Key { hid: 0xE3, down: false },
            Msg::Clipboard("copié → collé ✓".into()),
            Msg::Lock,
            Msg::Sleep,
        ];
        for (i, m) in msgs.iter().enumerate() {
            let p = encode_data(&c, 42, [1, 2, 3, 4], i as u64, m);
            match decode(&p, Some(&Cipher::new("ABCD1234"))) {
                Some(Packet::Data { id, counter, msg, .. }) => {
                    assert_eq!(id, 42);
                    assert_eq!(counter, i as u64);
                    assert_eq!(msg, *m);
                }
                _ => panic!("décodage raté"),
            }
        }
    }

    #[test]
    fn wrong_code_rejected() {
        let p = encode_data(&Cipher::new("AAAA"), 1, [0; 4], 0, &Msg::Abort);
        assert!(decode(&p, Some(&Cipher::new("BBBB"))).is_none());
    }

    #[test]
    fn beacon_roundtrip() {
        let b = Beacon { id: 7, version: 1, os: Os::Mac, edge: Edge::Left, tag: code_tag("x"), name: "MacBook".into() };
        match decode(&encode_beacon(&b), None) {
            Some(Packet::Beacon(d)) => assert_eq!(d, b),
            _ => panic!(),
        }
        assert_eq!(code_tag("ab-cd"), code_tag("ABCD"));
    }
}
