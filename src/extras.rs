//! Petites fonctions partagées entre ordinateurs (v0.7) : batterie de chaque machine, thème
//! clair/sombre synchronisé, réveil à distance (Wake-on-LAN), export/import des réglages.

use crate::config::{self, Config};
use crate::platform;
use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// Ce qu'un ordinateur dit de lui (message Status).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Info {
    /// 0–100, ou None sans batterie.
    pub battery: Option<u8>,
    pub charging: bool,
    /// Minutes restantes (sur batterie) ou avant la charge complète, si connues.
    pub minutes: Option<u16>,
    pub dark: Option<bool>,
    pub mac: Option<[u8; 6]>,
}

impl Info {
    pub fn encode(&self, out: &mut Vec<u8>) {
        out.push(self.battery.unwrap_or(255));
        out.push(self.charging as u8);
        out.extend_from_slice(&self.minutes.unwrap_or(u16::MAX).to_le_bytes());
        out.push(match self.dark {
            Some(true) => 1,
            Some(false) => 0,
            None => 2,
        });
        out.extend_from_slice(&self.mac.unwrap_or([0; 6]));
    }

    pub fn decode(b: &[u8]) -> Option<Info> {
        let b = b.get(..11)?;
        let minutes = u16::from_le_bytes([b[2], b[3]]);
        let mac: [u8; 6] = b[5..11].try_into().ok()?;
        Some(Info {
            battery: (b[0] <= 100).then_some(b[0]),
            charging: b[1] != 0,
            minutes: (minutes != u16::MAX).then_some(minutes),
            dark: match b[4] {
                1 => Some(true),
                0 => Some(false),
                _ => None,
            },
            mac: (mac != [0; 6]).then_some(mac),
        })
    }
}

/// Infos reçues des autres, par identifiant d'ordinateur.
static PEERS: LazyLock<Mutex<HashMap<u64, (Info, Instant)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// Notre adresse matérielle (pour qu'on puisse nous réveiller), lue une fois.
static MY_MAC: Mutex<Option<[u8; 6]>> = Mutex::new(None);
/// Dernier thème vu ici (pour ne prévenir les autres que d'un vrai changement).
static LAST_DARK: Mutex<Option<bool>> = Mutex::new(None);

/// Lit l'adresse matérielle en arrière-plan (commande système, un peu lente).
pub fn init() {
    std::thread::spawn(|| {
        let mac = platform::mac_address();
        if let Some(m) = mac {
            config::log(&format!("adresse matérielle : {}", format_mac(&m)));
        }
        *MY_MAC.lock().unwrap() = mac;
    });
    *LAST_DARK.lock().unwrap() = platform::is_dark();
}

pub fn my_info() -> Info {
    let (battery, charging, minutes) = match platform::battery() {
        Some((p, c, m)) => (Some(p), c, m),
        None => (None, false, None),
    };
    Info { battery, charging, minutes, dark: platform::is_dark(), mac: *MY_MAC.lock().unwrap() }
}

pub fn on_info(from: u64, info: Info) {
    PEERS.lock().unwrap().insert(from, (info, Instant::now()));
}

pub fn info_of(id: u64) -> Option<Info> {
    PEERS.lock().unwrap().get(&id).filter(|(_, t)| t.elapsed() < Duration::from_secs(60)).map(|(i, _)| *i)
}

/// « Batterie 80 %, en charge » / « Batterie 45 %, encore 2 h 10 » / vide sans batterie.
pub fn battery_text(info: &Info) -> String {
    let Some(p) = info.battery else { return String::new() };
    let time = info.minutes.filter(|m| *m > 0 && *m < 24 * 60).map(|m| format!("{} h {:02}", m / 60, m % 60));
    match (info.charging, time) {
        (true, _) if p >= 100 => crate::i18n::trf("Batterie {} %, chargée", &[&p.to_string()]),
        (true, Some(t)) => crate::i18n::trf("Batterie {} %, en charge (pleine dans {})", &[&p.to_string(), &t]),
        (true, None) => crate::i18n::trf("Batterie {} %, en charge", &[&p.to_string()]),
        (false, Some(t)) => crate::i18n::trf("Batterie {} %, encore {}", &[&p.to_string(), &t]),
        (false, None) => crate::i18n::trf("Batterie {} %", &[&p.to_string()]),
    }
}

// ---------------------------------------------------------------- thème

/// Appelé régulièrement : le thème a-t-il changé ici (par l'utilisateur) ?
pub fn theme_changed() -> Option<bool> {
    let now = platform::is_dark()?;
    let mut last = LAST_DARK.lock().unwrap();
    if *last == Some(now) {
        return None;
    }
    *last = Some(now);
    Some(now)
}

/// Thème reçu d'un autre ordinateur.
pub fn apply_theme(dark: bool) {
    if platform::is_dark() == Some(dark) {
        return;
    }
    // Noté d'abord : ce changement vient de l'autre, on ne le lui renvoie pas.
    *LAST_DARK.lock().unwrap() = Some(dark);
    config::log(if dark { "thème sombre (synchronisé)" } else { "thème clair (synchronisé)" });
    platform::set_dark(dark);
}

// ---------------------------------------------------------------- réveil à distance

pub fn format_mac(m: &[u8; 6]) -> String {
    m.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(":")
}

pub fn parse_mac(s: &str) -> Option<[u8; 6]> {
    let v: Vec<u8> = s.split([':', '-']).filter_map(|p| u8::from_str_radix(p.trim(), 16).ok()).collect();
    (v.len() == 6).then(|| v.try_into().unwrap())
}

/// Paquet magique Wake-on-LAN, envoyé sur le réseau local (ports 9 et 7).
pub fn wake(mac: [u8; 6]) -> bool {
    let mut pkt = vec![0xFFu8; 6];
    for _ in 0..16 {
        pkt.extend_from_slice(&mac);
    }
    let Ok(sock) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else { return false };
    let _ = sock.set_broadcast(true);
    let mut targets = vec![SocketAddr::from((Ipv4Addr::BROADCAST, 9)), SocketAddr::from((Ipv4Addr::BROADCAST, 7))];
    if let Some(ip) = crate::net::local_ip() {
        let o = ip.octets();
        targets.push(SocketAddr::from((Ipv4Addr::new(o[0], o[1], o[2], 255), 9)));
    }
    let mut ok = false;
    for _ in 0..3 {
        for t in &targets {
            ok |= sock.send_to(&pkt, t).is_ok();
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    config::log(&format!("réveil envoyé à {}", format_mac(&mac)));
    ok
}

// ---------------------------------------------------------------- export / import

/// Copie des réglages dans Téléchargements. Renvoie le fichier créé.
pub fn export_settings() -> Option<std::path::PathBuf> {
    let src = config::dir().join("config.txt");
    let dest = crate::bulk::downloads_dir().join("Traverse-reglages.txt");
    std::fs::copy(&src, &dest).ok()?;
    config::log(&format!("réglages exportés : {}", dest.display()));
    Some(dest)
}

/// Clés propres à cet ordinateur, jamais remplacées par un import.
const LOCAL_KEYS: [&str; 7] = ["id", "name", "code", "setup", "last_version", "peer_ip", "wake"];

/// Reprend les préférences d'un fichier exporté (ailleurs ou avant), en gardant l'identité,
/// le nom et les ordinateurs appairés de celui-ci.
pub fn import_settings(file: &std::path::Path) -> Result<(), String> {
    let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    if !text.lines().any(|l| l.starts_with("hold=") || l.starts_with("clipboard=")) {
        return Err("ce fichier n'est pas un export de Traverse".into());
    }
    let path = config::dir().join("config.txt");
    let current = std::fs::read_to_string(&path).unwrap_or_default();
    let keep = |l: &str| {
        let k = l.split('=').next().unwrap_or("");
        k == "peer" || LOCAL_KEYS.contains(&k)
    };
    let mut out: Vec<String> = current.lines().filter(|l| keep(l)).map(String::from).collect();
    out.extend(text.lines().filter(|l| l.contains('=') && !keep(l)).map(String::from));
    std::fs::write(&path, out.join("\n") + "\n").map_err(|e| e.to_string())?;
    config::log(&format!("réglages importés depuis {}", file.display()));
    Ok(())
}

/// Adresses matérielles connues des ordinateurs appairés (code → adresse), gardées dans la
/// config pour pouvoir les réveiller même éteints : `wake=CODE>aa:bb:..,CODE>..`.
pub fn remember_mac(cfg: &mut Config, code: &str, mac: [u8; 6]) -> bool {
    let code = crate::proto::normalize_code(code);
    let entry = format!("{code}>{}", format_mac(&mac));
    let mut list: Vec<String> = cfg.wake.split(',').filter(|e| !e.is_empty() && !e.starts_with(&format!("{code}>"))).map(String::from).collect();
    if cfg.wake.split(',').any(|e| e == entry) {
        return false;
    }
    list.push(entry);
    cfg.wake = list.join(",");
    true
}

pub fn mac_for(cfg: &Config, code: &str) -> Option<[u8; 6]> {
    let code = crate::proto::normalize_code(code);
    cfg.wake.split(',').find_map(|e| e.strip_prefix(&format!("{code}>")).and_then(parse_mac))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_round_trip() {
        let i = Info { battery: Some(76), charging: true, minutes: Some(95), dark: Some(true), mac: Some([1, 2, 3, 4, 5, 6]) };
        let mut b = Vec::new();
        i.encode(&mut b);
        assert_eq!(Info::decode(&b), Some(i));
        let none = Info::default();
        let mut b = Vec::new();
        none.encode(&mut b);
        assert_eq!(Info::decode(&b), Some(Info { dark: None, ..none }));
    }

    #[test]
    fn mac_parsing_and_memory() {
        assert_eq!(parse_mac("AA-bb-0c-1D-2e-3F"), Some([0xaa, 0xbb, 0x0c, 0x1d, 0x2e, 0x3f]));
        assert_eq!(parse_mac("nope"), None);
        let mut cfg = Config::load();
        cfg.wake.clear();
        assert!(remember_mac(&mut cfg, "ab12-cd34", [1, 2, 3, 4, 5, 6]));
        assert!(!remember_mac(&mut cfg, "AB12CD34", [1, 2, 3, 4, 5, 6]));
        assert_eq!(mac_for(&cfg, "AB12-CD34"), Some([1, 2, 3, 4, 5, 6]));
        assert!(remember_mac(&mut cfg, "AB12CD34", [9, 9, 9, 9, 9, 9]));
        assert_eq!(cfg.wake.matches('>').count(), 1);
    }

    #[test]
    fn battery_texts() {
        let i = Info { battery: Some(45), charging: false, minutes: Some(130), ..Info::default() };
        assert!(battery_text(&i).contains("45"));
        assert!(battery_text(&Info::default()).is_empty());
    }
}

// ---------------------------------------------------------------- historique du presse-papier

const HISTORY_MAX: usize = 12;

struct History {
    items: std::collections::VecDeque<crate::bulk::Clip>,
    dirty: bool,
}

static HISTORY: LazyLock<Mutex<History>> = LazyLock::new(|| Mutex::new(History { items: Default::default(), dirty: false }));

fn same_clip(a: &crate::bulk::Clip, b: &crate::bulk::Clip) -> bool {
    use crate::bulk::Clip;
    match (a, b) {
        (Clip::Text(x), Clip::Text(y)) => x == y,
        (Clip::Image(x), Clip::Image(y)) => x.len() == y.len() && x == y,
        (Clip::Files(x), Clip::Files(y)) => x == y,
        _ => false,
    }
}

/// Copie faite ici ou reçue : en tête de l'historique (sans doublon). Les grosses images
/// ne sont pas gardées.
pub fn history_push(clip: &crate::bulk::Clip) {
    if let crate::bulk::Clip::Image(b) = clip {
        if b.len() > 8 << 20 {
            return;
        }
    }
    if let crate::bulk::Clip::Text(t) = clip {
        if t.trim().is_empty() {
            return;
        }
    }
    let mut h = HISTORY.lock().unwrap();
    h.items.retain(|c| !same_clip(c, clip));
    h.items.push_front(clip.clone());
    h.items.truncate(HISTORY_MAX);
    h.dirty = true;
}

/// Libellés pour le menu, si l'historique a changé depuis la dernière fois.
pub fn history_labels_if_changed() -> Option<Vec<String>> {
    let mut h = HISTORY.lock().unwrap();
    if !std::mem::take(&mut h.dirty) {
        return None;
    }
    Some(h.items.iter().map(clip_label).collect())
}

pub fn history_get(i: usize) -> Option<crate::bulk::Clip> {
    HISTORY.lock().unwrap().items.get(i).cloned()
}

fn clip_label(c: &crate::bulk::Clip) -> String {
    use crate::bulk::Clip;
    match c {
        Clip::Text(t) => {
            let line = t.trim().lines().next().unwrap_or("").trim();
            let short: String = line.chars().take(40).collect();
            if short.chars().count() < line.chars().count() || t.trim().lines().count() > 1 {
                format!("{short}…")
            } else {
                short
            }
        }
        Clip::Image(b) => crate::i18n::trf("Image ({} Ko)", &[&(b.len() >> 10).to_string()]),
        Clip::Files(f) if f.len() == 1 => f[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        Clip::Files(f) => crate::i18n::trf("{} fichiers", &[&f.len().to_string()]),
    }
}

// ---------------------------------------------------------------- note partagée

const NOTE_MAX: usize = 30_000;

/// (date de modification connue, texte) de la note telle qu'on l'a vue la dernière fois.
static NOTE_SEEN: Mutex<Option<(u64, String)>> = Mutex::new(None);

pub fn note_path() -> std::path::PathBuf {
    config::dir().join("note.txt")
}

fn mtime(p: &std::path::Path) -> u64 {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Ouvre la note dans l'éditeur de texte (créée si besoin).
pub fn open_note() {
    let p = note_path();
    if !p.exists() {
        let _ = std::fs::write(&p, crate::i18n::tr("Note partagée entre tes ordinateurs. Enregistre : elle arrive sur les autres.\n"));
    }
    platform::open_text(&p);
}

/// La note vient d'être enregistrée ici ? Renvoie (date, texte) à envoyer.
pub fn poll_note() -> Option<(u64, String)> {
    let p = note_path();
    let t = mtime(&p);
    if t == 0 {
        return None;
    }
    let mut seen = NOTE_SEEN.lock().unwrap();
    if seen.as_ref().is_some_and(|(st, _)| *st == t) {
        return None;
    }
    let text: String = std::fs::read_to_string(&p).ok()?.chars().take(NOTE_MAX).collect();
    let first = seen.is_none();
    let changed = seen.as_ref().is_none_or(|(_, s)| *s != text);
    *seen = Some((t, text.clone()));
    // Au démarrage on mémorise seulement ; ensuite, on envoie si le texte a changé.
    (!first && changed).then_some((t, text))
}

/// Note actuelle (pour un ordinateur qui vient de se connecter).
pub fn current_note() -> Option<(u64, String)> {
    let p = note_path();
    let text = std::fs::read_to_string(&p).ok()?;
    Some((mtime(&p), text.chars().take(NOTE_MAX).collect()))
}

/// Note reçue : gardée si elle est plus récente que la nôtre.
pub fn on_note(ts: u64, text: String) {
    let p = note_path();
    let current = std::fs::read_to_string(&p).unwrap_or_default();
    if current == text || (mtime(&p) > ts && !current.is_empty()) {
        return;
    }
    if std::fs::write(&p, &text).is_ok() {
        *NOTE_SEEN.lock().unwrap() = Some((mtime(&p), text));
        config::log("note partagée mise à jour");
    }
}
