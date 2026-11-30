//! Réglages persistants (fichier texte clé=valeur) + journal.

use crate::detect::Edge;
use std::io::Write;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Config {
    pub id: u64,
    pub name: String,
    pub code: String,
    /// Code de l'autre appareil (vide = pas encore appairé depuis ici).
    pub pair_code: String,
    pub edge: Edge,
    pub hold: f32,
    /// Apparence des réglages : system | light | dark.
    pub theme: String,
    /// Touche panique : modificateurs (1 Ctrl, 2 Alt/Option, 4 Maj, 8 Win/Cmd) + touche HID.
    pub panic_mods: u8,
    pub panic_key: u16,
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
    /// Glisser un lien/une page vers l'autre ordinateur l'ouvre dans son navigateur.
    pub drop_links: bool,
}

pub fn dir() -> PathBuf {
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
            pair_code: String::new(),
            edge: default_edge,
            hold: 1.0,
            theme: "system".into(),
            panic_mods: 3,
            panic_key: 0x29,
            enabled: true,
            clipboard: true,
            lock_sync: true,
            peer_ip: String::new(),
            exclude: String::new(),
            block_fullscreen: true,
            drop_files: true,
            drop_links: true,
        };
        let mut found = false;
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
                    "pair" => c.pair_code = v.into(),
                    "edge" => c.edge = Edge::parse(v).unwrap_or(c.edge),
                    "hold" => c.hold = v.parse().unwrap_or(c.hold),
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
                    _ => {}
                }
            }
        }
        c.hold = c.hold.clamp(0.2, 10.0);
        if !found {
            c.save();
        }
        c
    }

    pub fn save(&self) {
        let _ = std::fs::create_dir_all(dir());
        let edge = match self.edge {
            Edge::Left => "left",
            Edge::Right => "right",
            Edge::Top => "top",
            Edge::Bottom => "bottom",
        };
        let text = format!(
            "id={}\nname={}\ncode={}\npair={}\nedge={}\nhold={}\ntheme={}\npanic={}:{}\nenabled={}\nclipboard={}\nlock_sync={}\npeer_ip={}\nexclude={}\nblock_fullscreen={}\ndrop_files={}\ndrop_links={}\n",
            self.id,
            self.name,
            self.code,
            self.pair_code,
            edge,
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
        );
        let _ = std::fs::write(path(), text);
    }
}

impl Config {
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
