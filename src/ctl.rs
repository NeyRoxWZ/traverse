//! Canal de contrôle local (127.0.0.1, UDP) entre l'appli en arrière-plan et la fenêtre
//! de réglages (Rust sur Windows, SwiftUI sur Mac). Protocole texte, une ligne par commande :
//!   status            → réponse "clé=valeur" par ligne
//!   reload            → relire config.txt
//!   update            → chercher une mise à jour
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
}

pub static STATUS: Mutex<Snapshot> = Mutex::new(Snapshot {
    connected: false,
    text: String::new(),
    update: String::new(),
    autostart: false,
    ip: String::new(),
});

impl Snapshot {
    pub fn encode(&self) -> String {
        format!(
            "connected={}\ntext={}\nupdate={}\nautostart={}\nversion={}\nscreen={}\nip={}\n",
            self.connected as u8,
            self.text,
            self.update,
            self.autostart as u8,
            env!("CARGO_PKG_VERSION"),
            crate::platform::screen_capture_allowed() as u8,
            crate::net::local_ip().map(|i| i.to_string()).unwrap_or_default()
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
            let mut buf = [0u8; 512];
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
    let mut buf = [0u8; 2048];
    let (n, _) = sock.recv_from(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf[..n]).into_owned())
}
