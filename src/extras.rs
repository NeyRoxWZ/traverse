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
        (true, _) if p >= 100 => crate::i18n::trf("Battery {}%, charged", &[&p.to_string()]),
        (true, Some(t)) => crate::i18n::trf("Battery {}%, charging (full in {})", &[&p.to_string(), &t]),
        (true, None) => crate::i18n::trf("Battery {}%, charging", &[&p.to_string()]),
        (false, Some(t)) => crate::i18n::trf("Battery {}%, {} left", &[&p.to_string(), &t]),
        (false, None) => crate::i18n::trf("Battery {}%", &[&p.to_string()]),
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

/// Date et heure pour un nom de fichier : 2026-12-01 21.05.33.
pub fn stamp() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let off = platform::utc_offset_secs();
    let t = secs + off;
    let (days, rem) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    // Jour → date (algorithme de Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02} {:02}.{:02}.{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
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
    fn typing_a_shortcut_replaces_it() {
        let mut cfg = Config::load();
        cfg.enabled = true;
        cfg.snippets_on = true;
        cfg.snippet_prefix = ";".into();
        cfg.snippet_trigger = "space".into();
        let list = vec![("date".to_string(), "{date}".to_string())];
        let typed = |c| on_typed_with(c, &cfg, &list);
        for c in "ab ;dat".chars() {
            assert_eq!(typed(c), None);
        }
        assert_eq!(typed('\u{8}'), None); // effacement : « ;da »
        assert_eq!(typed('t'), None);
        assert_eq!(typed('e'), None);
        let (erase, text) = typed(' ').expect("remplacé après l'espace");
        assert_eq!(erase, 6);
        assert!(text.ends_with(' ') && text.chars().filter(|c| *c == '/').count() == 2, "{text}");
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
        Clip::Image(b) => crate::i18n::trf("Image ({} KB)", &[&(b.len() >> 10).to_string()]),
        Clip::Files(f) if f.len() == 1 => f[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        Clip::Files(f) => crate::i18n::trf("{} files", &[&f.len().to_string()]),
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
        let _ = std::fs::write(&p, crate::i18n::tr("Note shared between your computers. Save it: it arrives on the others.\n"));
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

// ---------------------------------------------------------------- applis des autres

static REMOTE_APPS: LazyLock<Mutex<(HashMap<u64, Vec<String>>, bool)>> = LazyLock::new(|| Mutex::new((HashMap::new(), true)));

pub fn set_remote_apps(from: u64, apps: Vec<String>) {
    let mut g = REMOTE_APPS.lock().unwrap();
    if g.0.get(&from) != Some(&apps) {
        g.0.insert(from, apps);
        g.1 = true;
    }
}

pub fn remote_apps(id: u64) -> Vec<String> {
    REMOTE_APPS.lock().unwrap().0.get(&id).cloned().unwrap_or_default()
}

/// Le menu « Autres ordinateurs » est-il à refaire (applis reçues) ?
pub fn take_apps_dirty() -> bool {
    std::mem::take(&mut REMOTE_APPS.lock().unwrap().1)
}

/// Force la reconstruction du menu « Autres ordinateurs » (ex. changement de langue).
pub fn mark_apps_dirty() {
    REMOTE_APPS.lock().unwrap().1 = true;
}

// ---------------------------------------------------------------- statistiques

#[derive(Clone, Copy, Default)]
pub struct Stats {
    pub switches: u64,
    pub clips: u64,
    pub files: u64,
}

static STATS: LazyLock<Mutex<(Stats, bool)>> = LazyLock::new(|| Mutex::new((load_stats(), false)));

fn stats_path() -> std::path::PathBuf {
    config::dir().join("stats.txt")
}

fn load_stats() -> Stats {
    let mut s = Stats::default();
    for l in std::fs::read_to_string(stats_path()).unwrap_or_default().lines() {
        let Some((k, v)) = l.split_once('=') else { continue };
        let v: u64 = v.trim().parse().unwrap_or(0);
        match k {
            "switches" => s.switches = v,
            "clips" => s.clips = v,
            "files" => s.files = v,
            _ => {}
        }
    }
    s
}

/// Compte : "switch" (passage), "clip" (copie partagée), "files" (éléments envoyés).
pub fn stat(what: &str, n: u64) {
    let mut g = STATS.lock().unwrap();
    match what {
        "switch" => g.0.switches += n,
        "clip" => g.0.clips += n,
        "files" => g.0.files += n,
        _ => return,
    }
    g.1 = true;
}

/// Enregistre si quelque chose a changé ; renvoie le texte pour les réglages.
pub fn stats_text() -> String {
    let mut g = STATS.lock().unwrap();
    let s = g.0;
    if std::mem::take(&mut g.1) {
        let _ = std::fs::write(stats_path(), format!("switches={}\nclips={}\nfiles={}\n", s.switches, s.clips, s.files));
    }
    crate::i18n::trf(
        "{} switches between computers · {} shared copies · {} files sent",
        &[&s.switches.to_string(), &s.clips.to_string(), &s.files.to_string()],
    )
}

// ---------------------------------------------------------------- Pomodoro

pub const POMO_STOP: u8 = 0;
pub const POMO_WORK: u8 = 1;
pub const POMO_BREAK: u8 = 2;

static POMO: Mutex<Option<(u8, Instant)>> = Mutex::new(None);

/// Démarre (ou arrête) le minuteur ici ; renvoie ce qu'il faut annoncer aux autres.
pub fn pomodoro_set(kind: u8, secs: u32) {
    *POMO.lock().unwrap() = (kind != POMO_STOP).then(|| (kind, Instant::now() + Duration::from_secs(secs as u64)));
}

/// Minuteur en cours : (1 concentration / 2 pause, secondes restantes).
pub fn pomodoro_left() -> Option<(u8, u64)> {
    let (kind, end) = (*POMO.lock().unwrap())?;
    Some((kind, end.saturating_duration_since(Instant::now()).as_secs()))
}

/// « 18:42 ».
pub fn clock(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// Texte du minuteur pour le menu, à la seconde près (vide s'il ne tourne pas).
pub fn pomodoro_label() -> String {
    match pomodoro_left() {
        Some((kind, left)) => {
            let what = if kind == POMO_WORK { crate::i18n::tr("Focus") } else { crate::i18n::tr("Break") };
            format!("{what} · {}", clock(left))
        }
        None => String::new(),
    }
}

/// Fin du minuteur ? Renvoie le message à afficher (une seule fois).
pub fn pomodoro_due() -> Option<&'static str> {
    let mut g = POMO.lock().unwrap();
    let (kind, end) = (*g)?;
    if Instant::now() < end {
        return None;
    }
    *g = None;
    Some(if kind == POMO_WORK {
        crate::i18n::tr("Focus time is over: take a break.")
    } else {
        crate::i18n::tr("Break's over: back to it!")
    })
}

/// Son de fin choisi (chemin), ou celui par défaut du système.
pub fn pomo_sound_path(choice: &str) -> std::path::PathBuf {
    if !choice.is_empty() && std::path::Path::new(choice).is_file() {
        return choice.into();
    }
    platform::sound_list().into_iter().next().map(|(_, p)| p).unwrap_or_default()
}

// ---------------------------------------------------------------- mode jeu

static GAME: Mutex<(Option<Instant>, bool)> = Mutex::new((None, false));

/// Appelé régulièrement avec « un jeu ou une vidéo occupe tout l'écran ». Le mode jeu
/// s'active après 3 s de plein écran et se coupe dès qu'on en sort.
pub fn game_tick(fullscreen: bool, enabled: bool) -> bool {
    let mut g = GAME.lock().unwrap();
    if !enabled || !fullscreen {
        *g = (None, false);
        return false;
    }
    let since = *g.0.get_or_insert_with(Instant::now);
    g.1 = since.elapsed() > Duration::from_secs(3);
    g.1
}

pub fn game_on() -> bool {
    GAME.lock().unwrap().1
}

// ---------------------------------------------------------------- fichiers synchronisés (raccourcis)

static FILE_SEEN: LazyLock<Mutex<HashMap<&'static str, (u64, String)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Fichier enregistré ici depuis la dernière fois ? Renvoie (date, texte) à envoyer.
pub fn poll_file(name: &'static str) -> Option<(u64, String)> {
    let p = config::dir().join(name);
    let t = mtime(&p);
    if t == 0 {
        return None;
    }
    let mut seen = FILE_SEEN.lock().unwrap();
    if seen.get(name).is_some_and(|(st, _)| *st == t) {
        return None;
    }
    let text: String = std::fs::read_to_string(&p).ok()?.chars().take(NOTE_MAX).collect();
    let first = !seen.contains_key(name);
    let changed = seen.get(name).is_none_or(|(_, s)| *s != text);
    seen.insert(name, (t, text.clone()));
    (!first && changed).then_some((t, text))
}

pub fn current_file(name: &str) -> Option<(u64, String)> {
    let p = config::dir().join(name);
    let text = std::fs::read_to_string(&p).ok()?;
    Some((mtime(&p), text.chars().take(NOTE_MAX).collect()))
}

/// Version reçue : gardée si plus récente que la nôtre.
pub fn on_file(name: &'static str, ts: u64, text: String) {
    let p = config::dir().join(name);
    let current = std::fs::read_to_string(&p).unwrap_or_default();
    if current == text || (mtime(&p) > ts && !current.is_empty()) {
        return;
    }
    if std::fs::write(&p, &text).is_ok() {
        FILE_SEEN.lock().unwrap().insert(name, (mtime(&p), text));
        config::log(&format!("{name} mis à jour depuis un autre ordinateur"));
    }
}

// ---------------------------------------------------------------- raccourcis texte

pub const SNIPPETS: &str = "snippets.txt";

const DEFAULT_SNIPPETS: &str = "mail\t\nphone\t\naddr\t\nsig\t\ndate\t{date}\ntime\t{time}\n";

/// Raccourcis (mot-clé → texte), depuis snippets.txt (créé avec les mots-clés par défaut).
pub fn snippets() -> Vec<(String, String)> {
    let p = config::dir().join(SNIPPETS);
    if !p.exists() {
        let _ = std::fs::write(&p, DEFAULT_SNIPPETS);
    }
    std::fs::read_to_string(&p)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let (k, v) = l.split_once('\t')?;
            let k = k.trim().to_lowercase();
            (!k.is_empty() && !v.trim().is_empty()).then(|| (k, v.replace("\\n", "\n")))
        })
        .collect()
}

fn expand_vars(text: &str) -> String {
    if !text.contains('{') {
        return text.to_string();
    }
    let s = stamp(); // AAAA-MM-JJ HH.MM.SS
    let (date, time) = s.split_once(' ').unwrap_or((&s, ""));
    let mut d = date.split('-');
    let (y, m, dd) = (d.next().unwrap_or(""), d.next().unwrap_or(""), d.next().unwrap_or(""));
    let lang = crate::i18n::current_lang();
    let date_txt = if lang == "en" { format!("{m}/{dd}/{y}") } else { format!("{dd}/{m}/{y}") };
    text.replace("{date}", &date_txt).replace("{time}", &time.get(..5).unwrap_or("").replace('.', ":"))
}

static TYPED: Mutex<String> = Mutex::new(String::new());
/// Pendant qu'on tape le texte de remplacement, on n'écoute pas.
static EXPANDING: Mutex<Option<Instant>> = Mutex::new(None);

/// Ce que l'utilisateur vient de taper, caractère par caractère (\u{8} = effacement,
/// \u{0} = autre chose : flèche, clic… qui coupe le mot en cours). Renvoie, s'il faut
/// remplacer : (nombre de caractères à effacer, texte à taper).
pub fn on_typed(c: char, cfg: &Config) -> Option<(usize, String)> {
    if !cfg.snippets_on || !cfg.enabled || c == '\u{1}' {
        return None;
    }
    on_typed_with(c, cfg, &snippets())
}

fn on_typed_with(c: char, cfg: &Config, list: &[(String, String)]) -> Option<(usize, String)> {
    if !cfg.snippets_on || !cfg.enabled {
        return None;
    }
    if EXPANDING.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_millis(400)) {
        return None;
    }
    if c == '\u{1}' {
        return None;
    }
    let mut typed = TYPED.lock().unwrap();
    match c {
        '\u{8}' => {
            typed.pop();
            return None;
        }
        '\u{0}' => {
            typed.clear();
            return None;
        }
        _ => {}
    }
    let instant = cfg.snippet_trigger == "instant";
    let ends_word = c == ' ' || c == '\n' || c == '\t';
    if !ends_word {
        typed.push(c);
        let n = typed.chars().count();
        if n > 48 {
            *typed = typed.chars().skip(n - 48).collect();
        }
    }
    let prefix = &cfg.snippet_prefix;
    let found = list.iter().find(|(k, _)| {
        let needle = format!("{prefix}{k}");
        typed.to_lowercase().ends_with(&needle)
            && (instant || ends_word)
            // « Tout de suite » : seulement si aucun autre mot-clé plus long ne commence pareil.
            && (!instant || !list.iter().any(|(o, _)| o.len() > k.len() && o.starts_with(k.as_str())))
    })?;
    let erase = prefix.chars().count() + found.0.chars().count() + ends_word as usize;
    let mut text = expand_vars(&found.1);
    if ends_word {
        text.push(c);
    }
    typed.clear();
    *EXPANDING.lock().unwrap() = Some(Instant::now());
    config::log(&format!("raccourci texte « {} » remplacé", found.0));
    Some((erase, text))
}

// ---------------------------------------------------------------- presse-papier épinglé

pub const PINS: &str = "pins.txt";

/// Textes épinglés : une ligne chacun (« \n » = retour à la ligne).
pub fn pins() -> Vec<String> {
    std::fs::read_to_string(config::dir().join(PINS))
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.replace("\\n", "\n"))
        .collect()
}

/// Épingle la dernière copie (texte seulement). Renvoie faux s'il n'y a rien à épingler.
pub fn pin_latest() -> bool {
    let Some(crate::bulk::Clip::Text(t)) = history_get(0) else { return false };
    let mut list = pins();
    if list.contains(&t) {
        return true;
    }
    list.insert(0, t);
    let text: String = list.iter().map(|p| p.replace('\n', "\\n") + "\n").collect();
    std::fs::write(config::dir().join(PINS), text).is_ok()
}

/// Ouvre la liste des épinglés pour la modifier (une ligne par texte).
pub fn edit_pins() {
    let p = config::dir().join(PINS);
    if !p.exists() {
        let _ = std::fs::write(&p, "");
    }
    platform::open_text(&p);
}

/// Libellé court pour le menu.
pub fn short_label(t: &str) -> String {
    let line = t.trim().lines().next().unwrap_or("").trim();
    let short: String = line.chars().take(40).collect();
    if short.chars().count() < line.chars().count() || t.trim().lines().count() > 1 {
        format!("{short}…")
    } else {
        short
    }
}

// ---------------------------------------------------------------- temps par ordinateur

/// Secondes d'activité par (jour local, ordinateur), sur les 7 derniers jours.
static USAGE: LazyLock<Mutex<(Vec<(i64, String, f64)>, Option<Instant>)>> = LazyLock::new(|| Mutex::new((load_usage(), None)));

fn usage_path() -> std::path::PathBuf {
    config::dir().join("usage.txt")
}

fn load_usage() -> Vec<(i64, String, f64)> {
    let text = std::fs::read_to_string(usage_path()).unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let mut p = l.splitn(3, '\t');
            Some((p.next()?.parse().ok()?, p.next()?.to_string(), p.next()?.parse().ok()?))
        })
        .collect()
}

/// Numéro du jour en heure locale (décalage relu toutes les heures).
fn local_day() -> i64 {
    static OFF: Mutex<Option<(i64, Instant)>> = Mutex::new(None);
    let mut off = OFF.lock().unwrap();
    if off.is_none_or(|(_, t)| t.elapsed() > Duration::from_secs(3600)) {
        *off = Some((platform::utc_offset_secs(), Instant::now()));
    }
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    (secs + off.map_or(0, |(o, _)| o)).div_euclid(86_400)
}

/// Ajoute du temps passé sur `name` aujourd'hui (enregistré au plus une fois par minute).
pub fn usage_add(name: &str, secs: f64) {
    let today = local_day();
    let mut g = USAGE.lock().unwrap();
    g.0.retain(|(d, _, _)| today - d < 7);
    match g.0.iter_mut().find(|(d, n, _)| *d == today && n == name) {
        Some(e) => e.2 += secs,
        None => g.0.push((today, name.to_string(), secs)),
    }
    if g.1.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
        g.1 = Some(Instant::now());
        let text: String = g.0.iter().map(|(d, n, s)| format!("{d}\t{n}\t{s:.0}\n")).collect();
        let _ = std::fs::write(usage_path(), text);
    }
}

fn duration_text(secs: f64) -> String {
    let m = (secs / 60.0) as u64;
    if m < 60 { format!("{m} min") } else { format!("{} h {:02}", m / 60, m % 60) }
}

/// « Aujourd'hui : Mac 2 h 10 · PC 35 min — 7 jours : Mac 12 h 05 · PC 3 h 00 »
pub fn usage_text() -> String {
    let today = local_day();
    let g = USAGE.lock().unwrap();
    let sum = |days: i64| {
        let mut v: Vec<(String, f64)> = Vec::new();
        for (_, n, s) in g.0.iter().filter(|(d, _, _)| today - d < days) {
            match v.iter_mut().find(|(m, _)| m == n) {
                Some(e) => e.1 += s,
                None => v.push((n.clone(), *s)),
            }
        }
        v.retain(|(_, s)| *s >= 60.0);
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        v.iter().map(|(n, s)| format!("{n} {}", duration_text(*s))).collect::<Vec<_>>().join(" · ")
    };
    let (day, week) = (sum(1), sum(7));
    if week.is_empty() {
        return String::new();
    }
    let day = if day.is_empty() { "—".to_string() } else { day };
    crate::i18n::trf("Today: {} — 7 days: {}", &[&day, &week])
}

// ---------------------------------------------------------------- profils

/// Profils : jeux de réglages enregistrés (un fichier chacun), à appliquer d'un clic.
pub fn profiles_dir() -> std::path::PathBuf {
    config::dir().join("profiles")
}

/// Nom de fichier sûr pour un profil (vide si rien d'utilisable).
pub fn profile_name(raw: &str) -> String {
    raw.chars().filter(|c| !"/\\:*?\"<>|\n\r\t".contains(*c)).collect::<String>().trim().trim_matches('.').chars().take(40).collect()
}

pub fn profile_names() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(profiles_dir())
        .map(|d| d.flatten().filter_map(|e| e.file_name().to_string_lossy().strip_suffix(".txt").map(String::from)).collect())
        .unwrap_or_default();
    v.sort_by_key(|n| n.to_lowercase());
    v
}

/// Profil appliqué en dernier (vide : aucun).
pub fn current_profile() -> String {
    std::fs::read_to_string(profiles_dir().join(".current")).unwrap_or_default().trim().to_string()
}

/// Enregistre les réglages actuels sous ce nom (sans ce qui est propre à cet ordinateur).
pub fn profile_save(raw: &str) -> Result<String, String> {
    let name = profile_name(raw);
    if name.is_empty() {
        return Err("nom vide".into());
    }
    let text = std::fs::read_to_string(config::dir().join("config.txt")).map_err(|e| e.to_string())?;
    let keep: Vec<&str> = text
        .lines()
        .filter(|l| {
            let k = l.split('=').next().unwrap_or("");
            l.contains('=') && k != "peer" && !LOCAL_KEYS.contains(&k)
        })
        .collect();
    std::fs::create_dir_all(profiles_dir()).map_err(|e| e.to_string())?;
    std::fs::write(profiles_dir().join(format!("{name}.txt")), keep.join("\n") + "\n").map_err(|e| e.to_string())?;
    let _ = std::fs::write(profiles_dir().join(".current"), &name);
    config::log(&format!("profil enregistré : {name}"));
    Ok(name)
}

/// Applique un profil (remplace les préférences, garde l'identité et les ordinateurs).
pub fn profile_apply(raw: &str) -> Result<(), String> {
    let name = profile_name(raw);
    import_settings(&profiles_dir().join(format!("{name}.txt")))?;
    let _ = std::fs::write(profiles_dir().join(".current"), &name);
    Ok(())
}

pub fn profile_delete(raw: &str) {
    let name = profile_name(raw);
    let _ = std::fs::remove_file(profiles_dir().join(format!("{name}.txt")));
    if current_profile() == name {
        let _ = std::fs::remove_file(profiles_dir().join(".current"));
    }
}

#[cfg(test)]
mod profile_tests {
    #[test]
    fn names_are_safe() {
        assert_eq!(super::profile_name(" ../Jeux: soir "), "Jeux soir");
        assert_eq!(super::profile_name("a/b\\c"), "abc");
        assert_eq!(super::profile_name("..."), "");
    }
}

/// Déplace des fichiers reçus dans `dir` (nom libre trouvé si déjà pris). Renvoie les
/// nouveaux chemins ; un fichier impossible à déplacer reste où il est.
pub fn move_into(paths: &[std::path::PathBuf], dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    paths
        .iter()
        .map(|p| {
            let Some(name) = p.file_name() else { return p.clone() };
            let mut dest = dir.join(name);
            let (stem, ext) = (
                p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default(),
            );
            let mut n = 2;
            while dest.exists() && n < 1000 {
                dest = dir.join(format!("{stem} ({n}){ext}"));
                n += 1;
            }
            if std::fs::rename(p, &dest).is_ok() {
                return dest;
            }
            // Autre disque : copie puis suppression (fichiers seulement).
            if p.is_file() && std::fs::copy(p, &dest).is_ok() {
                let _ = std::fs::remove_file(p);
                return dest;
            }
            p.clone()
        })
        .collect()
}

#[cfg(test)]
mod move_tests {
    #[test]
    fn moves_and_renames_on_clash() {
        let base = std::env::temp_dir().join(format!("traverse-move-{}", std::process::id()));
        let (from, to) = (base.join("from"), base.join("to"));
        std::fs::create_dir_all(&from).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(from.join("a.txt"), "1").unwrap();
        std::fs::write(to.join("a.txt"), "old").unwrap();
        let out = super::move_into(&[from.join("a.txt")], &to);
        assert_eq!(out, [to.join("a (2).txt")]);
        assert_eq!(std::fs::read_to_string(&out[0]).unwrap(), "1");
        let _ = std::fs::remove_dir_all(base);
    }
}

// ---------------------------------------------------------------- étagère

/// Étagère : fichiers posés de côté (chemins, un par ligne), à envoyer ou reprendre plus tard.
pub const SHELF: &str = "shelf.txt";

#[cfg_attr(not(windows), allow(dead_code))]
pub fn shelf() -> Vec<std::path::PathBuf> {
    std::fs::read_to_string(config::dir().join(SHELF))
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(std::path::PathBuf::from)
        .filter(|p| p.exists())
        .collect()
}

#[cfg_attr(not(windows), allow(dead_code))]
pub fn set_shelf(list: &[std::path::PathBuf]) {
    let text: String = list.iter().map(|p| format!("{}\n", p.display())).collect();
    let _ = std::fs::write(config::dir().join(SHELF), text);
}

#[cfg(test)]
mod apps_dirty_tests {
    use super::*;

    #[test]
    fn mark_apps_dirty_triggers_rebuild_once() {
        let _ = take_apps_dirty();
        assert!(!take_apps_dirty());
        mark_apps_dirty();
        assert!(take_apps_dirty());
        assert!(!take_apps_dirty());
    }
}
