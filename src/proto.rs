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
/// Version annoncée dans les balises. Jusqu'à 0.6.7 : 1 (sans battement de cœur) ou
/// 2 (avec). Depuis 0.6.8 : la version de l'appli, codée majeur×10000 + mineur×100 + correctif
/// (0.6.8 → 608) ; toujours ≥ 2, donc les versions 0.6.4 à 0.6.7 y voient le battement de cœur.
pub fn app_version_code() -> u16 {
    version_code(env!("CARGO_PKG_VERSION")).unwrap_or(2)
}

pub fn version_code(v: &str) -> Option<u16> {
    let mut it = v.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u32>().ok());
    let (a, b, c) = (it.next()??, it.next()??, it.next().flatten().unwrap_or(0));
    u16::try_from(a * 10000 + b * 100 + c).ok().filter(|v| *v > 2)
}

/// Texte d'une version annoncée ("0.6.8", ou "ancienne" pour les versions d'avant 0.6.8).
pub fn version_text(code: u16) -> String {
    if code <= 2 {
        "≤ 0.6.7".into()
    } else {
        format!("{}.{}.{}", code / 10000, (code / 100) % 100, code % 100)
    }
}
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
    /// Interrupteur général basculé chez l'expéditeur.
    Enabled(bool),
    /// Lien glissé jusqu'au bord : à ouvrir dans le navigateur.
    OpenUrl(String),
    /// "Je te connais : voici mon code, et tu es derrière mon bord `edge`."
    /// Le destinataire m'ajoute derrière son bord opposé ; si `update`, il me replace
    /// même s'il me connaissait déjà (réglage fait par l'utilisateur).
    Introduce { edge: Edge, update: bool, code: String, name: String },
    /// Battement de cœur pendant une session (et accusé de réception d'Enter).
    Ping,
    /// "Oublie-moi" : l'expéditeur (de ce code) a été retiré de la liste de l'autre.
    Forget { code: String },
    /// Réglages communs à tous les ordinateurs connectés (bits : presse-papier, verrouillage
    /// synchronisé, fichiers glissés, liens glissés).
    Shared(u8),
    /// "Je pousse vers toi" : bord de sortie de l'expéditeur, position le long du bord,
    /// avancement 0–255 (0 = j'ai relâché). Sert à montrer l'arrivée chez l'autre.
    Approach { edge: Edge, frac: f32, progress: u8 },
    /// Son : « je veux entendre ton son » / « j'ai un micro virtuel pour ton micro ».
    /// Renvoyé chaque seconde, il expire tout seul.
    AudioHello { want_sound: bool, mic_sink: bool },
    /// 5 ms de son (0) ou de micro (1), PCM 16 bits 48 kHz.
    Audio { kind: u8, seq: u16, data: Vec<u8> },
    /// Batterie, thème, adresse matérielle de l'expéditeur (toutes les 10 s).
    Status(crate::extras::Info),
    /// L'expéditeur vient de passer en thème sombre (vrai) ou clair.
    Theme(bool),
    /// Note partagée : date d'enregistrement (secondes) et texte.
    Note { ts: u64, text: String },
    /// Minuteur Pomodoro démarré (1 travail, 2 pause) ou arrêté (0), secondes restantes.
    Pomodoro { kind: u8, secs: u32 },
    /// « Envoie-moi une capture de ton écran. »
    Shot,
    /// Applis qu'on peut ouvrir chez l'expéditeur (noms).
    Apps(Vec<String>),
    /// « Ouvre cette appli » (un nom de sa liste).
    Launch(String),
    /// Raccourcis texte (contenu de snippets.txt) et date d'enregistrement.
    Snippets { ts: u64, text: String },
    /// Dossier partagé : ce que l'expéditeur a (chemin, taille, date), par morceaux.
    FolderList(Vec<(String, u64, u64)>),
    /// Dossier partagé : « envoie-moi ces fichiers ».
    FolderWant(Vec<String>),
    /// Dossier partagé : fichier supprimé chez l'expéditeur.
    FolderDelete(String),
    /// « Montre-moi ton écran » (renvoyé chaque seconde tant que la fenêtre est ouverte).
    PreviewStart,
    PreviewStop,
    /// « Montre-moi ton écran en direct » (1 léger, 2 normal, 3 haute qualité), renvoyé chaque seconde.
    LiveStart(u8),
    /// « Envoie-moi l'image de ta caméra » (renvoyé chaque seconde tant qu'on s'en sert).
    CamStart,
    CamStop,
    /// Pas de caméra : 1 partage coupé dans ses réglages, 2 refusée par macOS, 3 aucune caméra.
    CamDenied(u8),
    /// Presse-papier épinglé (contenu de pins.txt) et date d'enregistrement.
    Pins { ts: u64, text: String },
    /// Cet ordinateur vient d'être déverrouillé : rallumez vos écrans.
    Unlock,
    /// Touche appuyée, avec le caractère qu'elle tape chez l'expéditeur. `text` : on veut ce
    /// caractère (tapé tel quel si la disposition d'ici le place ailleurs) ; sinon c'est un
    /// raccourci (Ctrl/Cmd + lettre), joué avec la touche qui porte cette lettre ici.
    KeyChar { hid: u16, ch: char, text: bool },
    /// Chercher des fichiers par nom chez celui qui reçoit.
    Search(String),
    /// Réponse : chemins trouvés (25 au plus).
    Found(Vec<String>),
    /// Envoie-moi ce fichier (un de ceux que tu viens de trouver).
    Fetch(String),
}

impl Msg {
    /// Messages qu'on ne doit pas perdre : envoyés en double.
    pub fn critical(&self) -> bool {
        !matches!(self, Msg::Motion { .. } | Msg::Ping | Msg::Audio { .. } | Msg::AudioHello { .. } | Msg::Status(_))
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
            Msg::Enabled(on) => {
                out.push(11);
                out.push(on as u8);
            }
            Msg::OpenUrl(ref url) => {
                out.push(12);
                out.extend_from_slice(url.as_bytes());
            }
            Msg::Ping => out.push(14),
            Msg::Shared(bits) => {
                out.push(16);
                out.push(bits);
            }
            Msg::Approach { edge, frac, progress } => {
                out.push(17);
                out.push(edge_to_u8(edge));
                out.extend_from_slice(&frac.to_le_bytes());
                out.push(progress);
            }
            Msg::AudioHello { want_sound, mic_sink } => {
                out.push(18);
                out.push(want_sound as u8 | (mic_sink as u8) << 1);
            }
            Msg::Audio { kind, seq, ref data } => {
                out.push(19);
                out.push(kind);
                out.extend_from_slice(&seq.to_le_bytes());
                out.extend_from_slice(data);
            }
            Msg::Status(ref info) => {
                out.push(20);
                info.encode(out);
            }
            Msg::Theme(dark) => {
                out.push(21);
                out.push(dark as u8);
            }
            Msg::Shot => out.push(25),
            Msg::PreviewStart => out.push(32),
            Msg::Pins { ts, ref text } => {
                out.push(34);
                out.extend_from_slice(&ts.to_le_bytes());
                out.extend_from_slice(text.as_bytes());
            }
            Msg::PreviewStop => out.push(33),
            Msg::CamStart => out.push(41),
            Msg::CamStop => out.push(42),
            Msg::CamDenied(why) => {
                out.push(43);
                out.push(why);
            }
            Msg::LiveStart(q) => {
                out.push(40);
                out.push(q);
            }
            Msg::Unlock => out.push(35),
            Msg::Search(ref q) => {
                out.push(37);
                out.extend_from_slice(q.as_bytes());
            }
            Msg::Found(ref list) => {
                out.push(38);
                let mut text = String::new();
                for n in list {
                    if text.len() + n.len() > 7_000 {
                        break;
                    }
                    text.push_str(n);
                    text.push('\n');
                }
                out.extend_from_slice(text.as_bytes());
            }
            Msg::Fetch(ref p) => {
                out.push(39);
                out.extend_from_slice(p.as_bytes());
            }
            Msg::KeyChar { hid, ch, text } => {
                out.push(36);
                out.extend_from_slice(&hid.to_le_bytes());
                out.extend_from_slice(&(ch as u32).to_le_bytes());
                out.push(text as u8);
            }
            Msg::FolderList(ref list) => {
                out.push(29);
                for (rel, size, mtime) in list {
                    out.extend_from_slice(&size.to_le_bytes());
                    out.extend_from_slice(&mtime.to_le_bytes());
                    out.extend_from_slice(&(rel.len().min(u16::MAX as usize) as u16).to_le_bytes());
                    out.extend_from_slice(&rel.as_bytes()[..rel.len().min(u16::MAX as usize)]);
                }
            }
            Msg::FolderWant(ref list) => {
                out.push(30);
                out.extend_from_slice(list.join("\n").as_bytes());
            }
            Msg::FolderDelete(ref rel) => {
                out.push(31);
                out.extend_from_slice(rel.as_bytes());
            }
            Msg::Snippets { ts, ref text } => {
                out.push(28);
                out.extend_from_slice(&ts.to_le_bytes());
                out.extend_from_slice(text.as_bytes());
            }
            Msg::Apps(ref list) => {
                out.push(26);
                let mut text = String::new();
                for n in list {
                    if text.len() + n.len() > 7_000 {
                        break;
                    }
                    text.push_str(n);
                    text.push('\n');
                }
                out.extend_from_slice(text.as_bytes());
            }
            Msg::Launch(ref name) => {
                out.push(27);
                out.extend_from_slice(name.as_bytes());
            }
            Msg::Pomodoro { kind, secs } => {
                out.push(24);
                out.push(kind);
                out.extend_from_slice(&secs.to_le_bytes());
            }
            Msg::Note { ts, ref text } => {
                out.push(22);
                out.extend_from_slice(&ts.to_le_bytes());
                out.extend_from_slice(text.as_bytes());
            }
            Msg::Forget { ref code } => {
                out.push(15);
                out.extend_from_slice(code.as_bytes());
            }
            Msg::Introduce { edge, update, ref code, ref name } => {
                out.push(13);
                out.push(edge_to_u8(edge) | if update { 0x80 } else { 0 });
                let c = code.as_bytes();
                out.push(c.len().min(32) as u8);
                out.extend_from_slice(&c[..c.len().min(32)]);
                let n = name.as_bytes();
                out.extend_from_slice(&n[..n.len().min(64)]);
            }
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
            11 => Msg::Enabled(*r.first()? != 0),
            12 => Msg::OpenUrl(String::from_utf8(r.to_vec()).ok()?),
            14 => Msg::Ping,
            16 => Msg::Shared(*r.first()?),
            17 => Msg::Approach { edge: edge_from_u8(*r.first()?)?, frac: f32_at(1)?.clamp(0.0, 1.0), progress: *r.get(5)? },
            15 => Msg::Forget { code: String::from_utf8(r.to_vec()).ok()? },
            18 => {
                let b = *r.first()?;
                Msg::AudioHello { want_sound: b & 1 != 0, mic_sink: b & 2 != 0 }
            }
            20 => Msg::Status(crate::extras::Info::decode(r)?),
            21 => Msg::Theme(*r.first()? != 0),
            25 => Msg::Shot,
            32 => Msg::PreviewStart,
            34 => Msg::Pins { ts: u64::from_le_bytes(r.get(..8)?.try_into().ok()?), text: String::from_utf8(r.get(8..)?.to_vec()).ok()? },
            33 => Msg::PreviewStop,
            40 => Msg::LiveStart(*r.first()?),
            41 => Msg::CamStart,
            42 => Msg::CamStop,
            43 => Msg::CamDenied(*r.first()?),
            35 => Msg::Unlock,
            37 => Msg::Search(String::from_utf8(r.to_vec()).ok()?),
            38 => Msg::Found(String::from_utf8(r.to_vec()).ok()?.lines().filter(|l| !l.is_empty()).map(String::from).collect()),
            39 => Msg::Fetch(String::from_utf8(r.to_vec()).ok()?),
            36 => Msg::KeyChar {
                hid: i16_at(0)? as u16,
                ch: char::from_u32(u32::from_le_bytes(r.get(2..6)?.try_into().ok()?))?,
                text: *r.get(6)? != 0,
            },
            29 => {
                let mut list = Vec::new();
                let mut i = 0;
                while i + 18 <= r.len() {
                    let size = u64::from_le_bytes(r[i..i + 8].try_into().ok()?);
                    let mtime = u64::from_le_bytes(r[i + 8..i + 16].try_into().ok()?);
                    let n = u16::from_le_bytes(r[i + 16..i + 18].try_into().ok()?) as usize;
                    let rel = String::from_utf8(r.get(i + 18..i + 18 + n)?.to_vec()).ok()?;
                    list.push((rel, size, mtime));
                    i += 18 + n;
                }
                Msg::FolderList(list)
            }
            30 => Msg::FolderWant(String::from_utf8(r.to_vec()).ok()?.lines().filter(|l| !l.is_empty()).map(String::from).collect()),
            31 => Msg::FolderDelete(String::from_utf8(r.to_vec()).ok()?),
            28 => Msg::Snippets { ts: u64::from_le_bytes(r.get(..8)?.try_into().ok()?), text: String::from_utf8(r.get(8..)?.to_vec()).ok()? },
            26 => Msg::Apps(String::from_utf8(r.to_vec()).ok()?.lines().filter(|l| !l.is_empty()).map(String::from).collect()),
            27 => Msg::Launch(String::from_utf8(r.to_vec()).ok()?),
            24 => Msg::Pomodoro { kind: *r.first()?, secs: u32::from_le_bytes(r.get(1..5)?.try_into().ok()?) },
            22 => Msg::Note { ts: u64::from_le_bytes(r.get(..8)?.try_into().ok()?), text: String::from_utf8(r.get(8..)?.to_vec()).ok()? },
            19 => Msg::Audio { kind: *r.first()?, seq: i16_at(1)? as u16, data: r.get(3..)?.to_vec() },
            13 => {
                let e = *r.first()?;
                let edge = edge_from_u8(e & 0x7F)?;
                let len = *r.get(1)? as usize;
                let code = String::from_utf8(r.get(2..2 + len)?.to_vec()).ok()?;
                let name = String::from_utf8_lossy(r.get(2 + len..)?).into_owned();
                Msg::Introduce { edge, update: e & 0x80 != 0, code, name }
            }
            _ => return None,
        })
    }
}

/// Lien web acceptable à ouvrir (http/https, pas d'espace ni de caractère de contrôle).
pub fn safe_url(u: &str) -> Option<&str> {
    // Texte avec un titre autour ("Titre https://… ") : on prend le lien.
    let u = u.trim();
    let u = match u.find("https://").or_else(|| u.find("http://")) {
        Some(i) => u[i..].split(|c: char| c.is_whitespace() || c == '"' || c == '<' || c == '>').next().unwrap_or(""),
        None => u,
    };
    let ok = (u.starts_with("https://") || u.starts_with("http://"))
        && u.len() <= 4096
        && !u.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"');
    ok.then_some(u)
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

/// Demande d'appairage (type 3, en clair) : clé publique éphémère X25519 + nom.
pub fn encode_pair_request(id: u64, public: &[u8; 32], name: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + 32 + name.len());
    out.extend_from_slice(MAGIC);
    out.push(3);
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(public);
    let n = name.as_bytes();
    out.extend_from_slice(&n[..n.len().min(64)]);
    out
}

/// Réponse (type 4) : accepté ? | clé publique [32] | nonce [12] | code chiffré avec la clé partagée.
pub fn encode_pair_reply(id: u64, accepted: bool, public: &[u8; 32], shared: &[u8; 32], code: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + 64 + code.len());
    out.extend_from_slice(MAGIC);
    out.push(4);
    out.extend_from_slice(&id.to_le_bytes());
    out.push(accepted as u8);
    out.extend_from_slice(public);
    if accepted {
        let key = Key::from(pair_key(shared));
        let nonce = crate::config::random_bytes::<12>();
        let aad = out.clone();
        let ct = ChaCha20Poly1305::new(&key)
            .encrypt(&Nonce::from(nonce), Payload { msg: code.as_bytes(), aad: &aad })
            .expect("chiffrement");
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&ct);
    }
    out
}

fn pair_key(shared: &[u8; 32]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"traverse/v1/pair/");
    h.update(shared);
    h.finalize().into()
}

/// Déchiffre le code reçu dans une réponse d'appairage.
pub fn open_pair_reply(raw: &[u8], shared: &[u8; 32]) -> Option<String> {
    let aad = raw.get(..HEADER + 1 + 32)?;
    let nonce: [u8; 12] = raw.get(HEADER + 33..HEADER + 45)?.try_into().ok()?;
    let key = Key::from(pair_key(shared));
    let plain = ChaCha20Poly1305::new(&key).decrypt(&Nonce::from(nonce), Payload { msg: raw.get(HEADER + 45..)?, aad }).ok()?;
    String::from_utf8(plain).ok()
}

pub enum Packet {
    Beacon(Beacon),
    /// Demande d'appairage : id, clé publique, nom.
    PairRequest { id: u64, public: [u8; 32], name: String },
    /// Réponse : id, accepté, clé publique (le reste se déchiffre avec open_pair_reply).
    PairReply { id: u64, accepted: bool, public: [u8; 32] },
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
        3 if r.len() >= 32 => Some(Packet::PairRequest {
            id,
            public: r[..32].try_into().unwrap(),
            name: String::from_utf8_lossy(&r[32..]).into_owned(),
        }),
        4 if r.len() >= 33 => Some(Packet::PairReply { id, accepted: r[0] == 1, public: r[1..33].try_into().unwrap() }),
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
            Msg::Unlock,
            Msg::Search("rapport".into()),
            Msg::Found(vec!["/Users/a/Rapport.pdf".into(), "C:\\x\\rapport.docx".into()]),
            Msg::Fetch("/Users/a/Rapport.pdf".into()),
            Msg::LiveStart(2),
            Msg::CamStart,
            Msg::CamStop,
            Msg::CamDenied(2),
            Msg::KeyChar { hid: 0x27, ch: '@', text: true },
            Msg::KeyChar { hid: 0x14, ch: 'a', text: false },
            Msg::Sleep,
            Msg::Enabled(false),
            Msg::Shared(0b1010),
            Msg::OpenUrl("https://youtu.be/x?t=42".into()),
            Msg::Introduce { edge: Edge::Left, update: true, code: "ABCD-EFGH".into(), name: "PC de Léo".into() },
            Msg::Introduce { edge: Edge::Bottom, update: false, code: "WXYZ-2345".into(), name: String::new() },
            Msg::Ping,
            Msg::Forget { code: "ABCD-EFGH".into() },
            Msg::Approach { edge: Edge::Right, frac: 0.25, progress: 128 },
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

    #[test]
    fn pairing_exchange() {
        use x25519_dalek::{PublicKey, StaticSecret};
        // A demande, B accepte et envoie son code chiffré.
        let a = StaticSecret::from([7u8; 32]);
        let a_pub = PublicKey::from(&a);
        let req = encode_pair_request(1, a_pub.as_bytes(), "MacBook");
        let Some(Packet::PairRequest { id, public, name }) = decode(&req, None) else { panic!() };
        assert_eq!((id, name.as_str()), (1, "MacBook"));
        let b = StaticSecret::from([9u8; 32]);
        let b_shared = b.diffie_hellman(&PublicKey::from(public));
        let reply = encode_pair_reply(2, true, PublicKey::from(&b).as_bytes(), b_shared.as_bytes(), "ABCD-EFGH");
        let Some(Packet::PairReply { accepted, public, .. }) = decode(&reply, None) else { panic!() };
        assert!(accepted);
        let a_shared = a.diffie_hellman(&PublicKey::from(public));
        assert_eq!(open_pair_reply(&reply, a_shared.as_bytes()).as_deref(), Some("ABCD-EFGH"));
        // Un tiers sans la bonne clé ne lit rien.
        assert_eq!(open_pair_reply(&reply, &[0u8; 32]), None);
    }

    #[test]
    fn version_codes() {
        assert_eq!(version_code("0.6.9"), Some(609));
        assert_eq!(version_code("v1.2.3"), Some(10203));
        assert_eq!(version_text(609), "0.6.9");
        assert_eq!(version_text(2), "≤ 0.6.7");
        assert!(app_version_code() > 2);
    }
}
