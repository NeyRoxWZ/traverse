//! Colle entre le moteur, le système, le menu, les réglages et la mise à jour.

use crate::config::{self, Config};
use crate::ctl;
use crate::engine::{Backend, Engine, Mode};
use crate::net::NetEvent;
use crate::platform;
use crate::proto::{Msg, CLIPBOARD_MAX};
use crate::ui::{Action, Tray};
use crate::update;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use tray_icon::menu::MenuId;

/// Vrai quand on pilote ou qu'on est piloté : la mise à jour attend.
pub static BUSY: AtomicBool = AtomicBool::new(false);

pub struct Runtime<B: Backend> {
    pub engine: Engine,
    pub backend: B,
    pub tray: Option<Tray>,
}

/// Démarre l'écoute des commandes des réglages (à appeler une fois, thread principal prêt).
pub fn start_control() {
    start_clipboard_sync();
    {
        let mut s = ctl::STATUS.lock().unwrap();
        s.autostart = platform::autostart_enabled();
    }
    ctl::serve(|cmd| {
        let cmd = cmd.to_string();
        platform::run_on_main(move || {
            platform::with_rt(|rt| rt.on_control(&cmd));
        });
    });
}

/// Presse-papier partagé : dernier compteur de copie vu et empreinte du dernier texte
/// échangé (envoyé ou reçu), pour ne pas renvoyer en boucle ce qu'on vient de recevoir.
static CLIP_SEQ: AtomicU64 = AtomicU64::new(u64::MAX);
static CLIP_LAST: Mutex<Option<u64>> = Mutex::new(None);

fn text_hash(t: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    t.hash(&mut h);
    h.finish()
}

/// Surveille le presse-papier (le travail se fait sur le thread principal).
pub fn start_clipboard_sync() {
    std::thread::Builder::new()
        .name("clipboard".into())
        .spawn(|| loop {
            std::thread::sleep(std::time::Duration::from_millis(400));
            platform::run_on_main(|| {
                platform::with_rt(|rt| rt.on_clipboard_poll());
            });
        })
        .ok();
}

pub fn check_update_in_background() {
    ctl::STATUS.lock().unwrap().update = "Recherche…".into();
    std::thread::spawn(|| {
        let text = match update::check_and_install() {
            Ok(t) => t,
            Err(e) => format!("Impossible : {e}"),
        };
        ctl::STATUS.lock().unwrap().update = text;
    });
}

impl<B: Backend> Runtime<B> {
    /// À appeler après chaque évènement : répercute l'état dans le menu et les réglages.
    pub fn after(&mut self) {
        BUSY.store(self.engine.mode() != Mode::Idle, Ordering::Relaxed);
        if let Some((mut text, connected)) = self.engine.take_status() {
            if !platform::input_allowed() {
                text = "Autorise Traverse : Réglages › Confidentialité › Accessibilité".into();
            }
            if let Some(t) = self.tray.as_mut() {
                t.set_status(&text, connected);
            }
            let mut s = ctl::STATUS.lock().unwrap();
            s.text = text;
            s.connected = connected;
        }
    }

    pub fn on_net(&mut self, ev: NetEvent) {
        if let NetEvent::Msg(Msg::Clipboard(text)) = &ev {
            *CLIP_LAST.lock().unwrap() = Some(text_hash(text));
            platform::set_clipboard_text(text);
            CLIP_SEQ.store(platform::clipboard_change_count(), Ordering::Relaxed);
            config::log(&format!("presse-papier reçu ({} caractères)", text.chars().count()));
            return;
        }
        self.engine.on_net(&mut self.backend, ev);
        self.after();
    }

    /// Copie faite sur cette machine → envoi du texte à l'autre.
    pub fn on_clipboard_poll(&mut self) {
        let seq = platform::clipboard_change_count();
        let prev = CLIP_SEQ.swap(seq, Ordering::Relaxed);
        if seq == prev {
            return;
        }
        let Some(text) = platform::clipboard_text() else { return };
        let h = text_hash(&text);
        {
            let mut last = CLIP_LAST.lock().unwrap();
            if prev == u64::MAX {
                // Premier passage (démarrage) : on mémorise sans envoyer.
                *last = Some(h);
                return;
            }
            if *last == Some(h) || text.is_empty() {
                return;
            }
            *last = Some(h);
        }
        if text.len() > CLIPBOARD_MAX {
            config::log(&format!("presse-papier trop gros pour être partagé ({} octets)", text.len()));
            return;
        }
        config::log(&format!("presse-papier envoyé ({} caractères)", text.chars().count()));
        self.engine.send_to_peer(Msg::Clipboard(text));
    }

    pub fn on_tick(&mut self) {
        self.engine.on_tick(&mut self.backend);
        self.after();
    }

    pub fn on_local_motion(&mut self, dx: i32, dy: i32) {
        self.engine.on_local_motion(&mut self.backend, dx, dy);
        self.after();
    }

    pub fn on_captured_key(&mut self, hid: u16, down: bool) -> bool {
        let r = self.engine.on_captured_key(&mut self.backend, hid, down);
        self.after();
        r
    }

    pub fn on_menu(&mut self, id: MenuId) {
        match self.tray.as_ref().and_then(|t| t.action_for(&id)) {
            Some(Action::Settings) => platform::open_settings(),
            Some(Action::Quit) => platform::quit(),
            None => {}
        }
    }

    pub fn on_control(&mut self, cmd: &str) {
        match cmd {
            "reload" => {
                let id = self.engine.cfg.id;
                let mut cfg = Config::load();
                cfg.id = id;
                self.engine.cfg = cfg;
                self.engine.settings_changed();
                config::log("réglages rechargés");
            }
            "update" => check_update_in_background(),
            "screen-permission" => platform::request_screen_capture(),
            "open-settings" => platform::open_settings(),
            "autostart=1" | "autostart=0" => {
                platform::set_autostart(cmd.ends_with('1'));
                ctl::STATUS.lock().unwrap().autostart = platform::autostart_enabled();
            }
            _ => {}
        }
        self.after();
    }
}
