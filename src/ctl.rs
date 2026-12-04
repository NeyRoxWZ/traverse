//! Canal de contrôle local (127.0.0.1, UDP) entre l'appli en arrière-plan et la fenêtre
//! de réglages (Rust sur Windows, SwiftUI sur Mac). Protocole texte, une ligne par commande :
//!   status            → réponse "clé=valeur" par ligne
//!   reload            → relire config.txt
//!   update            → chercher une mise à jour
//!   install-update    → installer la version trouvée
//!   autostart=0|1     → démarrage automatique
//!   open-settings     → ouvrir la fenêtre de réglages

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Mutex;
use std::time::Duration;

pub const PORT: u16 = 24843;

#[derive(Clone, Default, Debug)]
pub struct Snapshot {
    pub connected: bool,
    pub text: String,
    pub update: String,
    pub autostart: bool,
    pub ip: String,
    pub enabled: bool,
    pub setup_done: bool,
    pub lang: String,
    pub drop_dir: String,
    /// Ordinateurs vus : (id, système, appairé ?, nom).
    pub devices: Vec<(u64, String, bool, String)>,
    /// Ordinateurs appairés (réglages) : (bord, code, connecté ?, nom).
    pub peers: Vec<(String, String, bool, String)>,
    /// Dernier message d'appairage par demande ("Demande envoyée…", "Connecté…").
    pub pair_msg: String,
    /// Transferts de fichiers en cours ou récents.
    pub xfers: Vec<crate::bulk::XferView>,
    /// Ordinateurs avec une autre version : (nom, sa version, cette version-ci est plus récente ?).
    pub outdated: Vec<(String, String, bool)>,
    /// Version plus récente trouvée, pas encore installée ("" = aucune).
    pub avail: String,
    /// Installation d'une mise à jour en cours (Traverse va redémarrer).
    pub updating: bool,
    /// État du son partagé (texte).
    pub audio: String,
    /// Par ordinateur appairé : (code, batterie en texte, réveil possible).
    pub peer_info: Vec<(String, String, bool)>,
    /// Batterie de cet ordinateur (texte, vide sans batterie).
    pub my_battery: String,
    /// Statistiques d'utilisation (texte).
    pub stats: String,
    /// Temps passé par ordinateur (texte).
    pub usage: String,
    /// Recherche de fichiers chez un autre ordinateur : en cours, et chemins trouvés.
    pub searching: bool,
    pub found: Vec<String>,
    /// Sorties son et micros disponibles.
    pub out_devs: Vec<String>,
    pub in_devs: Vec<String>,
    /// Pomodoro en cours : (1 travail / 2 pause, fin en secondes depuis 1970).
    pub pomodoro: Option<(u8, u64)>,
}

pub static STATUS: Mutex<Snapshot> = Mutex::new(Snapshot {
    connected: false,
    text: String::new(),
    update: String::new(),
    autostart: false,
    ip: String::new(),
    enabled: true,
    setup_done: true,
    lang: String::new(),
    drop_dir: String::new(),
    devices: Vec::new(),
    peers: Vec::new(),
    pair_msg: String::new(),
    outdated: Vec::new(),
    xfers: Vec::new(),
    avail: String::new(),
    updating: false,
    audio: String::new(),
    peer_info: Vec::new(),
    my_battery: String::new(),
    stats: String::new(),
    usage: String::new(),
    searching: false,
    found: Vec::new(),
    out_devs: Vec::new(),
    in_devs: Vec::new(),
    pomodoro: None,
});

impl Snapshot {
    pub fn encode(&self) -> String {
        let mut extra = String::new();
        for (id, os, paired, name) in &self.devices {
            extra.push_str(&format!("device={id}|{os}|{}|{}\n", *paired as u8, name.replace('\n', " ")));
        }
        for (edge, code, online, name) in &self.peers {
            extra.push_str(&format!("peer={edge}|{code}|{}|{}\n", *online as u8, name.replace('\n', " ")));
        }
        extra.push_str(&format!("pairmsg={}\n", self.pair_msg.replace('\n', " ")));
        extra.push_str(&format!(
            "avail={}\nupdating={}\naudio={}\nmicdriver={}\n",
            self.avail,
            self.updating as u8,
            self.audio.replace('\n', " "),
            crate::platform::mic_driver_installed() as u8
        ));
        for (name, v, newer) in &self.outdated {
            extra.push_str(&format!("outdated={}|{v}|{}\n", *newer as u8, name.replace(['\n', '|'], " ")));
        }
        for (code, bat, wake) in &self.peer_info {
            extra.push_str(&format!("peerinfo={code}|{}|{bat}\n", *wake as u8));
        }
        extra.push_str(&format!("mybattery={}\nstats={}\nusage={}\nsearching={}\n", self.my_battery, self.stats, self.usage, self.searching as u8));
        for f in &self.found {
            extra.push_str(&format!("found={}\n", f.replace('\n', " ")));
        }
        for d in &self.out_devs {
            extra.push_str(&format!("outdev={d}\n"));
        }
        for d in &self.in_devs {
            extra.push_str(&format!("indev={d}\n"));
        }
        if let Some((k, end)) = self.pomodoro {
            extra.push_str(&format!("pomodoro={k}|{end}\n"));
        }
        for x in crate::bulk::transfers() {
            extra.push_str(&format!("xfer={}\n", x.encode()));
        }
        extra + &format!(
            "connected={}\ntext={}\nupdate={}\nautostart={}\nversion={}\nscreen={}\nip={}\nenabled={}\nsetup={}\naccess={}\nlang={}\ndropdir={}\n",
            self.connected as u8,
            self.text,
            self.update,
            self.autostart as u8,
            env!("CARGO_PKG_VERSION"),
            crate::platform::screen_capture_allowed() as u8,
            crate::net::local_ip().map(|i| i.to_string()).unwrap_or_default(),
            self.enabled as u8,
            self.setup_done as u8,
            crate::platform::input_allowed() as u8,
            self.lang,
            crate::bulk::downloads_dir().display()
        )
    }

    #[allow(dead_code)]
    pub fn decode(s: &str) -> Snapshot {
        let mut out = Snapshot::default();
        for line in s.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            match k {
                "connected" => out.connected = v == "1",
                "text" => out.text = v.into(),
                "update" => out.update = v.into(),
                "autostart" => out.autostart = v == "1",
                "ip" => out.ip = v.into(),
                "enabled" => out.enabled = v == "1",
                "setup" => out.setup_done = v == "1",
                "lang" => out.lang = v.into(),
                "dropdir" => out.drop_dir = v.into(),
                "pairmsg" => out.pair_msg = v.into(),
                "avail" => out.avail = v.into(),
                "audio" => out.audio = v.into(),
                "mybattery" => out.my_battery = v.into(),
                "stats" => out.stats = v.into(),
                "usage" => out.usage = v.into(),
                "searching" => out.searching = v == "1",
                "found" => out.found.push(v.into()),
                "outdev" => out.out_devs.push(v.into()),
                "indev" => out.in_devs.push(v.into()),
                "pomodoro" => {
                    if let Some((k, e)) = v.split_once('|') {
                        out.pomodoro = Some((k.parse().unwrap_or(1), e.parse().unwrap_or(0)));
                    }
                }
                "peerinfo" => {
                    let p: Vec<&str> = v.splitn(3, '|').collect();
                    if let [code, wake, bat] = p[..] {
                        out.peer_info.push((code.into(), bat.into(), wake == "1"));
                    }
                }
                "updating" => out.updating = v == "1",
                "outdated" => {
                    let p: Vec<&str> = v.splitn(3, '|').collect();
                    if let [newer, ver, name] = p[..] {
                        out.outdated.push((name.into(), ver.into(), newer == "1"));
                    }
                }
                "xfer" => out.xfers.extend(crate::bulk::decode_xfer(v)),
                "peer" => {
                    let p: Vec<&str> = v.splitn(4, '|').collect();
                    if let [edge, code, online, name] = p[..] {
                        out.peers.push((edge.into(), code.into(), online == "1", name.into()));
                    }
                }
                "device" => {
                    let p: Vec<&str> = v.splitn(4, '|').collect();
                    if let [id, os, paired, name] = p[..] {
                        if let Ok(id) = id.parse() {
                            out.devices.push((id, os.into(), paired == "1", name.into()));
                        }
                    }
                }
                _ => {}
            }
        }
        out
    }
}

/// Côté appli : écoute les commandes. `on_command` est appelé depuis le thread d'écoute.
pub fn serve(on_command: impl Fn(&str) + Send + 'static) {
    let Ok(sock) = UdpSocket::bind((Ipv4Addr::LOCALHOST, PORT)) else {
        crate::config::log("canal de contrôle indisponible");
        return;
    };
    crate::net::no_inherit(&sock);
    std::thread::Builder::new()
        .name("ctl".into())
        .spawn(move || {
            let mut buf = vec![0u8; 8192];
            loop {
                let Ok((n, from)) = sock.recv_from(&mut buf) else { continue };
                if !from.ip().is_loopback() {
                    continue;
                }
                let cmd = String::from_utf8_lossy(&buf[..n]).trim().to_string();
                if cmd == "status" {
                    let reply = STATUS.lock().unwrap().encode();
                    let _ = sock.send_to(reply.as_bytes(), from);
                } else {
                    on_command(&cmd);
                }
            }
        })
        .ok();
}

/// Côté réglages : envoie une commande, attend une réponse pour "status".
#[allow(dead_code)]
pub fn request(cmd: &str) -> Option<String> {
    let sock = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).ok()?;
    sock.set_read_timeout(Some(Duration::from_millis(400))).ok()?;
    sock.send_to(cmd.as_bytes(), SocketAddr::from((Ipv4Addr::LOCALHOST, PORT))).ok()?;
    if cmd != "status" {
        return Some(String::new());
    }
    let mut buf = [0u8; 8192];
    let (n, _) = sock.recv_from(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf[..n]).into_owned())
}
