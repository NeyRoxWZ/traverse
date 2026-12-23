//! Réglages persistants (fichier texte clé=valeur) + journal.

use crate::detect::Edge;
use std::io::Write;
use std::path::PathBuf;

/// Nombre maximum d'autres ordinateurs : un par bord de l'écran.
pub const MAX_PEERS: usize = 4;

/// Un autre ordinateur appairé, et le bord de l'écran derrière lequel il se trouve.
#[derive(Clone, Debug, PartialEq)]
pub struct PeerCfg {
    pub code: String,
    pub edge: Edge,
    pub name: String,
    /// Partie du bord (0 → 1, de haut en bas ou de gauche à droite) qui mène à cet ordinateur,
    /// pour aligner des écrans de tailles différentes. (0, 1) = tout le bord.
    pub span: (f32, f32),
}

/// Partie de bord valable (au moins 10 % du bord, dans l'ordre).
pub fn clean_span(a: f32, b: f32) -> (f32, f32) {
    let (a, b) = (a.clamp(0.0, 1.0), b.clamp(0.0, 1.0));
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    if b - a < 0.1 { (a.min(0.9), a.min(0.9) + 0.1) } else { (a, b) }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub id: u64,
    pub name: String,
    pub code: String,
    /// Autres ordinateurs appairés (au plus un par bord).
    pub peers: Vec<PeerCfg>,
    pub hold: f32,
    /// Apparence des réglages : system | light | dark.
    pub theme: String,
    /// Touche panique : modificateurs (1 Ctrl, 2 Alt/Option, 4 Maj, 8 Win/Cmd) + touche HID.
    pub panic_mods: u8,
    pub panic_key: u16,
    /// « Où est ma souris ? » : secouer la souris fait apparaître un anneau autour du curseur.
    pub locate_mouse: bool,
    /// Fichier glissé : déposé dans le dossier (Finder, Explorateur, bureau) où on le lâche,
    /// sinon dans le dossier des fichiers reçus.
    pub drop_here: bool,
    /// Mes autres ordinateurs peuvent se servir de la caméra de ce Mac.
    pub cam_share: bool,
    /// Appli du téléphone (page sur l'écran d'accueil) ouverte sur le réseau local.
    pub phone_app: bool,
    /// Raccourci pour passer sur l'autre ordinateur (et revenir) : activé, modificateurs, touche.
    pub switch_on: bool,
    pub switch_mods: u8,
    pub switch_key: u16,
    /// Interrupteur général : faux = on reste connecté mais plus rien ne passe.
    pub enabled: bool,
    /// Presse-papier partagé (texte, images, fichiers).
    pub clipboard: bool,
    /// Verrouiller / mettre en veille un ordinateur fait pareil sur l'autre.
    pub lock_sync: bool,
    /// Adresse IP de l'autre appareil, si la découverte automatique ne marche pas.
    pub peer_ip: String,
    /// Applis (noms séparés par des virgules) au premier plan desquelles on ne passe jamais.
    pub exclude: String,
    /// Pas de passage quand l'appli au premier plan est en plein écran (jeux).
    pub block_fullscreen: bool,
    /// Glisser des fichiers vers l'autre ordinateur.
    pub drop_files: bool,
    /// Raccourcis traduits entre Windows et Mac (Alt+Tab → Cmd+Tab…).
    pub translate_shortcuts: bool,
    /// Langue de l'interface : "auto" (celle du système) ou en, fr, es, de, pt, it.
    pub lang: String,
    /// Configuration du premier lancement terminée (ou passée).
    pub setup_done: bool,
    /// Ne jamais laisser cet ordinateur se mettre en veille ni éteindre l'écran tout seul.
    pub never_sleep: bool,
    /// Recevoir aussi les versions expérimentales.
    pub beta: bool,
    /// Son des autres ordinateurs dans ce casque : "follow" (celui que je pilote), "always", "never".
    pub sound_in: String,
    /// Les autres peuvent entendre le son de cet ordinateur.
    pub sound_share: bool,
    /// Mon micro sert sur l'ordinateur que je pilote (s'il a un micro virtuel).
    pub mic_share: bool,
    /// Thème clair/sombre identique sur tous les ordinateurs.
    pub theme_sync: bool,
    /// Mode jeu automatique : en plein écran, pas de presse-papier partagé ni de bulles.
    pub game_mode: bool,
    /// Dossier « Traverse partagé » identique sur tous les ordinateurs.
    pub shared_folder: bool,
    /// Son : sortie pour le son des autres, micro à envoyer ("" = ceux du système), et
    /// coupure du son d'ici quand il part dans le casque d'un autre ordinateur.
    pub sound_out_dev: String,
    pub mic_dev: String,
    pub sound_mute: bool,
    /// Pomodoro : minutes de concentration et de pause, son de fin ("" = celui par défaut).
    pub pomo_work: u32,
    pub pomo_break: u32,
    pub pomo_sound: String,
    /// Raccourcis texte : activés, préfixe (";"), déclenchement ("space" ou "instant").
    pub snippets_on: bool,
    pub snippet_prefix: String,
    pub snippet_trigger: String,
    /// Adresses matérielles des ordinateurs appairés (réveil à distance) : `CODE>aa:bb:…,…`.
    pub wake: String,
    /// Version lancée la dernière fois (pour dire "mis à jour").
    pub last_version: String,
    /// Dossier où arrivent les fichiers glissés depuis un autre ordinateur (vide = Téléchargements).
    pub drop_dir: String,
    /// Glisser un lien/une page vers l'autre ordinateur l'ouvre dans son navigateur.
    pub drop_links: bool,
}

pub fn dir() -> PathBuf {
    // Les tests ne touchent ni au journal ni aux réglages de la vraie appli.
    if cfg!(test) {
        return std::env::temp_dir().join("traverse-tests");
    }
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    #[cfg(target_os = "macos")]
    let base = home().join("Library").join("Application Support");
    #[cfg(not(any(windows, target_os = "macos")))]
    let base = home().join(".config");
    base.join("Traverse")
}

#[allow(dead_code)]
pub fn home() -> PathBuf {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default()
}

fn path() -> PathBuf {
    dir().join("config.txt")
}

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    if getrandom::fill(&mut b).is_err() {
        // Ne devrait jamais arriver ; repli non cryptographique.
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        for (i, x) in b.iter_mut().enumerate() {
            *x = (t >> ((i % 16) * 8)) as u8 ^ (std::process::id() as u8).wrapping_mul(i as u8 + 1);
        }
    }
    b
}

/// Code de 8 caractères sans lettres ambiguës (0/O, 1/I/L), affiché "ABCD-EFGH".
pub fn new_code() -> String {
    const ALPHA: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    let raw: String = random_bytes::<8>().iter().map(|b| ALPHA[*b as usize % ALPHA.len()] as char).collect();
    format!("{}-{}", &raw[..4], &raw[4..])
}

fn hostname() -> String {
    #[cfg(windows)]
    if let Ok(n) = std::env::var("COMPUTERNAME") {
        return n;
    }
    #[cfg(target_os = "macos")]
    if let Ok(o) = std::process::Command::new("scutil").args(["--get", "ComputerName"]).output() {
        let n = String::from_utf8_lossy(&o.stdout).trim().to_string();
        if !n.is_empty() {
            return n;
        }
    }
    "Ordinateur".into()
}

#[allow(dead_code)]
pub fn display_code(code: &str) -> String {
    let n = crate::proto::normalize_code(code);
    if n.len() == 8 {
        format!("{}-{}", &n[..4], &n[4..])
    } else {
        n
    }
}

impl Config {
    pub fn load() -> Config {
        let default_edge = if cfg!(target_os = "macos") { Edge::Left } else { Edge::Right };
        let mut c = Config {
            id: u64::from_le_bytes(random_bytes::<8>()),
            name: hostname(),
            code: new_code(),
            peers: Vec::new(),
            hold: 1.0,
            theme: "system".into(),
            panic_mods: 3,
            panic_key: 0x29,
            switch_on: false,
            locate_mouse: true,
            drop_here: true,
            cam_share: false,
            phone_app: false,
            switch_mods: 3,
            switch_key: 0x4F, // Ctrl+Alt+→
            enabled: true,
            clipboard: true,
            lock_sync: true,
            peer_ip: String::new(),
            exclude: String::new(),
            block_fullscreen: true,
            drop_files: true,
            drop_links: true,
            translate_shortcuts: true,
            lang: "auto".into(),
            setup_done: false,
            drop_dir: String::new(),
            last_version: String::new(),
            never_sleep: false,
            beta: false,
            sound_in: "follow".into(),
            sound_share: true,
            mic_share: true,
            theme_sync: true,
            game_mode: true,
            snippets_on: true,
            shared_folder: true,
            sound_out_dev: String::new(),
            mic_dev: String::new(),
            sound_mute: true,
            pomo_work: 25,
            pomo_break: 5,
            pomo_sound: String::new(),
            snippet_prefix: ";".into(),
            snippet_trigger: "space".into(),
            wake: String::new(),
        };
        let mut found = false;
        // Ancien format (un seul appareil) : pair= + edge=.
        let (mut legacy_pair, mut legacy_edge) = (String::new(), default_edge);
        if let Ok(text) = std::fs::read_to_string(path()) {
            for line in text.lines() {
                let Some((k, v)) = line.split_once('=') else { continue };
                let v = v.trim();
                match k.trim() {
                    "id" => {
                        if let Ok(x) = v.parse() {
                            c.id = x;
                            found = true;
                        }
                    }
                    "name" if !v.is_empty() => c.name = v.into(),
                    "code" if !v.is_empty() => c.code = v.into(),
                    "pair" => legacy_pair = v.into(),
                    "edge" => legacy_edge = Edge::parse(v).unwrap_or(legacy_edge),
                    "peer" => {
                        // peer=bord|code|nom[|début|fin]
                        let p: Vec<&str> = v.splitn(5, '|').collect();
                        let span = match p.get(3..5) {
                            Some([a, b]) => clean_span(a.parse().unwrap_or(0.0), b.parse().unwrap_or(1.0)),
                            _ => (0.0, 1.0),
                        };
                        if let [edge, code, name, ..] = p[..] {
                            if let Some(edge) = Edge::parse(edge) {
                                let n = crate::proto::normalize_code(code);
                                let dup = c.peers.iter().any(|p| crate::proto::normalize_code(&p.code) == n || p.edge == edge);
                                if n.len() >= 4 && c.peers.len() < MAX_PEERS && !dup {
                                    c.peers.push(PeerCfg { code: code.into(), edge, name: name.into(), span });
                                }
                            }
                        }
                    }
                    "hold" => c.hold = v.parse().unwrap_or(c.hold),
                    "switch" => c.switch_on = v == "1",
                    "locate_mouse" => c.locate_mouse = v != "0",
                    "drop_here" => c.drop_here = v != "0",
                    "cam_share" => c.cam_share = v == "1",
                    "phone_app" => c.phone_app = v == "1",
                    "switch_key" => {
                        if let Some((m, k)) = v.split_once(':') {
                            if let (Ok(m), Ok(k)) = (m.parse::<u8>(), k.parse::<u16>()) {
                                if m != 0 && k != 0 {
                                    c.switch_mods = m;
                                    c.switch_key = k;
                                }
                            }
                        }
                    }
                    "panic" => {
                        if let Some((m, k)) = v.split_once(':') {
                            if let (Ok(m), Ok(k)) = (m.parse::<u8>(), k.parse::<u16>()) {
                                if m != 0 && k != 0 {
                                    c.panic_mods = m;
                                    c.panic_key = k;
                                }
                            }
                        }
                    }
                    "theme" if matches!(v, "system" | "light" | "dark") => c.theme = v.into(),
                    "enabled" => c.enabled = v != "0",
                    "clipboard" => c.clipboard = v != "0",
                    "lock_sync" => c.lock_sync = v != "0",
                    "peer_ip" => c.peer_ip = v.into(),
                    "exclude" => c.exclude = v.into(),
                    "block_fullscreen" => c.block_fullscreen = v != "0",
                    "drop_files" => c.drop_files = v != "0",
                    "drop_links" => c.drop_links = v != "0",
                    "shortcuts" => c.translate_shortcuts = v != "0",
                    "lang" if !v.is_empty() => c.lang = v.into(),
                    "setup" => c.setup_done = v == "1",
                    "drop_dir" => c.drop_dir = v.into(),
                    "last_version" => c.last_version = v.into(),
                    "never_sleep" => c.never_sleep = v == "1",
                    "beta" => c.beta = v == "1",
                    "sound_in" if !v.is_empty() => c.sound_in = v.into(),
                    "sound_share" => c.sound_share = v != "0",
                    "mic_share" => c.mic_share = v != "0",
                    "theme_sync" => c.theme_sync = v != "0",
                    "game_mode" => c.game_mode = v != "0",
                    "snippets" => c.snippets_on = v != "0",
                    "shared_folder" => c.shared_folder = v != "0",
                    "sound_out_dev" => c.sound_out_dev = v.into(),
                    "mic_dev" => c.mic_dev = v.into(),
                    "sound_mute" => c.sound_mute = v != "0",
                    "pomo_work" => c.pomo_work = v.parse().unwrap_or(25).clamp(1, 180),
                    "pomo_break" => c.pomo_break = v.parse().unwrap_or(5).clamp(1, 60),
                    "pomo_sound" => c.pomo_sound = v.into(),
                    "snippet_prefix" if !v.trim().is_empty() => c.snippet_prefix = v.trim().into(),
                    "snippet_trigger" if !v.is_empty() => c.snippet_trigger = v.into(),
                    "wake" => c.wake = v.into(),
                    _ => {}
                }
            }
        }
        if c.peers.is_empty() && crate::proto::normalize_code(&legacy_pair).len() >= 4 {
            c.peers.push(PeerCfg { code: legacy_pair, edge: legacy_edge, name: String::new(), span: (0.0, 1.0) });
        }
        // Déjà appairé (ancienne version) : pas besoin de la configuration du premier lancement.
        if !c.peers.is_empty() {
            c.setup_done = true;
        }
        c.hold = c.hold.clamp(0.2, 10.0);
        if !found {
            c.save();
        }
        c
    }

    pub fn save(&self) {
        let _ = std::fs::create_dir_all(dir());
        let mut text = format!(
            "id={}\nname={}\ncode={}\nhold={}\ntheme={}\npanic={}:{}\nenabled={}\nclipboard={}\nlock_sync={}\npeer_ip={}\nexclude={}\nblock_fullscreen={}\ndrop_files={}\ndrop_links={}\nshortcuts={}\nlang={}\nsetup={}\ndrop_dir={}\nlast_version={}\nnever_sleep={}\nbeta={}\nsound_in={}\nsound_share={}\nmic_share={}\ntheme_sync={}\nwake={}\ngame_mode={}\nsnippets={}\nsnippet_prefix={}\nsnippet_trigger={}\nshared_folder={}\nsound_out_dev={}\nmic_dev={}\nsound_mute={}\npomo_work={}\npomo_break={}\npomo_sound={}\nswitch={}\nswitch_key={}:{}\nlocate_mouse={}\ndrop_here={}\ncam_share={}\nphone_app={}\n",
            self.id,
            self.name,
            self.code,
            self.hold,
            self.theme,
            self.panic_mods,
            self.panic_key,
            self.enabled as u8,
            self.clipboard as u8,
            self.lock_sync as u8,
            self.peer_ip.trim(),
            self.exclude.replace('\n', " ").trim(),
            self.block_fullscreen as u8,
            self.drop_files as u8,
            self.drop_links as u8,
            self.translate_shortcuts as u8,
            self.lang,
            self.setup_done as u8,
            self.drop_dir.replace('\n', "").trim(),
            self.last_version,
            self.never_sleep as u8,
            self.beta as u8,
            self.sound_in,
            self.sound_share as u8,
            self.mic_share as u8,
            self.theme_sync as u8,
            self.wake,
            self.game_mode as u8,
            self.snippets_on as u8,
            self.snippet_prefix,
            self.snippet_trigger,
            self.shared_folder as u8,
            self.sound_out_dev.replace('\n', ""),
            self.mic_dev.replace('\n', ""),
            self.sound_mute as u8,
            self.pomo_work,
            self.pomo_break,
            self.pomo_sound.replace('\n', ""),
            self.switch_on as u8,
            self.switch_mods,
            self.switch_key,
            self.locate_mouse as u8,
            self.drop_here as u8,
            self.cam_share as u8,
            self.phone_app as u8,
        );
        for p in &self.peers {
            text.push_str(&format!("peer={}|{}|{}|{:.3}|{:.3}\n", p.edge.name(), p.code, p.name.replace(['|', '\n'], " "), p.span.0, p.span.1));
        }
        let _ = std::fs::write(path(), text);
    }
}

impl Config {
    pub fn peer_by_code(&self, code: &str) -> Option<&PeerCfg> {
        let n = crate::proto::normalize_code(code);
        self.peers.iter().find(|p| crate::proto::normalize_code(&p.code) == n)
    }

    /// Ajoute (ou met à jour) un appareil. Il prend `edge` si on le donne, sinon sa place
    /// actuelle, sinon le premier bord libre. Celui qui occupait ce bord prend l'ancienne
    /// place de l'appareil (ou un bord libre). Renvoie son bord.
    pub fn add_peer(&mut self, code: &str, name: &str, edge: Option<Edge>) -> Edge {
        let n = crate::proto::normalize_code(code);
        let existing = self.peers.iter().position(|p| crate::proto::normalize_code(&p.code) == n);
        let prev = existing.map(|i| self.peers[i].edge);
        let used_by_others = |c: &Config, e: Edge| c.peers.iter().enumerate().any(|(j, p)| Some(j) != existing && p.edge == e);
        let target = edge
            .or(prev)
            .or_else(|| Edge::ALL.into_iter().find(|e| !used_by_others(self, *e)))
            .unwrap_or(Edge::Right);
        // L'occupant du bord visé déménage.
        if let Some(j) = self.peers.iter().enumerate().position(|(j, p)| Some(j) != existing && p.edge == target) {
            let dest = prev.or_else(|| Edge::ALL.into_iter().find(|e| *e != target && !used_by_others(self, *e)));
            match dest {
                Some(d) => self.peers[j].edge = d,
                None => {
                    // Plus aucune place : il cède la sienne.
                    self.peers.remove(j);
                }
            }
        }
        let existing = self.peers.iter().position(|p| crate::proto::normalize_code(&p.code) == n);
        match existing {
            Some(i) => {
                self.peers[i].edge = target;
                if !name.is_empty() {
                    self.peers[i].name = name.to_string();
                }
            }
            None => {
                if self.peers.len() >= MAX_PEERS {
                    self.peers.retain(|p| p.edge != target);
                }
                self.peers.push(PeerCfg { code: display_code(code), edge: target, name: name.to_string(), span: (0.0, 1.0) });
            }
        }
        target
    }

    /// Place un appareil sur un bord ; celui qui y était prend l'ancien bord du premier.
    /// Partie du bord qui mène à cet ordinateur (éditeur de disposition).
    pub fn set_peer_span(&mut self, code: &str, a: f32, b: f32) {
        let n = crate::proto::normalize_code(code);
        if let Some(p) = self.peers.iter_mut().find(|p| crate::proto::normalize_code(&p.code) == n) {
            p.span = clean_span(a, b);
        }
    }

    pub fn set_peer_edge(&mut self, code: &str, edge: Edge) {
        let n = crate::proto::normalize_code(code);
        let Some(i) = self.peers.iter().position(|p| crate::proto::normalize_code(&p.code) == n) else { return };
        let old = self.peers[i].edge;
        for (j, p) in self.peers.iter_mut().enumerate() {
            if j != i && p.edge == edge {
                p.edge = old;
            }
        }
        self.peers[i].edge = edge;
    }

    pub fn remove_peer(&mut self, code: &str) {
        let n = crate::proto::normalize_code(code);
        self.peers.retain(|p| crate::proto::normalize_code(&p.code) != n);
    }

    /// Applis exclues, en minuscules, sans extension (.exe/.app).
    pub fn excluded_apps(&self) -> Vec<String> {
        self.exclude
            .split([',', ';'])
            .map(|a| {
                let a = a.trim().to_lowercase();
                a.strip_suffix(".exe").or_else(|| a.strip_suffix(".app")).map(str::to_string).unwrap_or(a)
            })
            .filter(|a| !a.is_empty())
            .collect()
    }

    /// IP de l'autre appareil saisie à la main (port par défaut).
    pub fn peer_addr(&self) -> Option<std::net::SocketAddr> {
        let ip: std::net::Ipv4Addr = self.peer_ip.trim().parse().ok()?;
        Some(std::net::SocketAddr::from((ip, crate::proto::PORT)))
    }
}

/// Journal dans le dossier de config (traverse.log), gardé petit.
pub fn log(msg: &str) {
    let p = dir().join("traverse.log");
    if std::fs::metadata(&p).map(|m| m.len() > 512 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&p);
    }
    let _ = std::fs::create_dir_all(dir());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
        let _ = writeln!(f, "[{t}] {msg}");
    }
    if cfg!(debug_assertions) {
        eprintln!("{msg}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty() -> Config {
        let mut c = Config::load();
        c.peers.clear();
        c.code = "AAAA-AAAA".into();
        c
    }

    #[test]
    fn peers_placement() {
        let mut c = empty();
        assert_eq!(c.add_peer("BBBBBBBB", "Mac", None), Edge::Right);
        assert_eq!(c.add_peer("CCCC-CCCC", "PC", None), Edge::Left);
        // Même code : mis à jour, pas dupliqué, garde sa place.
        assert_eq!(c.add_peer("bbbb-bbbb", "", None), Edge::Right);
        assert_eq!(c.peers.len(), 2);
        assert_eq!(c.peer_by_code("BBBB-BBBB").unwrap().name, "Mac");
        // Changer de bord échange avec celui qui y était.
        c.set_peer_edge("CCCCCCCC", Edge::Right);
        assert_eq!(c.peer_by_code("CCCCCCCC").unwrap().edge, Edge::Right);
        assert_eq!(c.peer_by_code("BBBBBBBB").unwrap().edge, Edge::Left);
        // 4 au maximum : le 5e remplace celui de son bord.
        c.add_peer("DDDDDDDD", "", None);
        c.add_peer("EEEEEEEE", "", None);
        assert_eq!(c.peers.len(), 4);
        c.add_peer("FFFFFFFF", "Nouveau", Some(Edge::Top));
        assert_eq!(c.peers.len(), 4);
        assert_eq!(c.peers.iter().filter(|p| p.edge == Edge::Top).count(), 1);
        c.remove_peer("FFFF-FFFF");
        assert_eq!(c.peers.len(), 3);

        // Un nouveau venu sur un bord occupé : l'occupant prend un bord libre, jamais deux sur un bord.
        let mut c = empty();
        c.add_peer("W1W1W1W1", "W1", Some(Edge::Right));
        c.add_peer("W2W2W2W2", "W2", Some(Edge::Left));
        c.add_peer("W1W1W1W1", "W1", Some(Edge::Left));
        assert_eq!(c.peer_by_code("W1W1W1W1").unwrap().edge, Edge::Left);
        assert_eq!(c.peer_by_code("W2W2W2W2").unwrap().edge, Edge::Right, "W2 prend l'ancienne place de W1");
        c.add_peer("W3W3W3W3", "W3", Some(Edge::Left));
        let edges: Vec<Edge> = c.peers.iter().map(|p| p.edge).collect();
        for e in Edge::ALL {
            assert!(edges.iter().filter(|x| **x == e).count() <= 1, "deux appareils sur {e:?}");
        }
    }
}
