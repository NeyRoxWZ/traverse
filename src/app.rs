//! Colle entre le moteur, le système, le menu et la mise à jour.

use crate::config;
use crate::engine::{Backend, Engine, Mode};
use crate::net::NetEvent;
use crate::platform;
use crate::proto::normalize_code;
use crate::ui::{Action, Tray};
use crate::update;
use std::sync::atomic::{AtomicBool, Ordering};
use tray_icon::menu::MenuId;

/// Vrai quand on pilote ou qu'on est piloté : la mise à jour attend.
pub static BUSY: AtomicBool = AtomicBool::new(false);

pub struct Runtime<B: Backend> {
    pub engine: Engine,
    pub backend: B,
    pub tray: Option<Tray>,
}

impl<B: Backend> Runtime<B> {
    /// À appeler après chaque évènement : répercute l'état dans le menu.
    pub fn after(&mut self) {
        BUSY.store(self.engine.mode() != Mode::Idle, Ordering::Relaxed);
        if let Some((text, connected)) = self.engine.take_status() {
            if let Some(t) = self.tray.as_mut() {
                t.set_status(&text, connected);
            }
        }
    }

    pub fn on_net(&mut self, ev: NetEvent) {
        self.engine.on_net(&mut self.backend, ev);
        self.after();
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
        let Some(action) = self.tray.as_ref().and_then(|t| t.action_for(&id)) else { return };
        match action {
            Action::EnterCode => {
                std::thread::spawn(|| {
                    let Some(code) = platform::prompt_code() else { return };
                    let code = normalize_code(&code);
                    if code.len() < 4 {
                        return;
                    }
                    platform::run_on_main(move || {
                        platform::with_rt(|rt| {
                            rt.engine.cfg.code = config::display_code(&code);
                            rt.engine.settings_changed();
                            rt.sync_menu();
                        });
                    });
                });
            }
            Action::Edge(e) => {
                self.engine.cfg.edge = e;
                self.engine.settings_changed();
            }
            Action::Hold(h) => {
                self.engine.cfg.hold = h;
                self.engine.settings_changed();
            }
            Action::Autostart => platform::set_autostart(!platform::autostart_enabled()),
            Action::CheckUpdate => {
                if let Some(t) = &self.tray {
                    t.set_update_text("Recherche de mise à jour…");
                }
                std::thread::spawn(|| {
                    let text = match update::check_and_install() {
                        Ok(t) => t,
                        Err(e) => format!("Mise à jour impossible : {e}"),
                    };
                    platform::run_on_main(move || {
                        platform::with_rt(|rt| {
                            if let Some(t) = &rt.tray {
                                t.set_update_text(&text);
                            }
                        });
                    });
                });
            }
            Action::Quit => platform::quit(),
        }
        self.sync_menu();
        self.after();
    }

    pub fn sync_menu(&self) {
        if let Some(t) = &self.tray {
            t.sync(&self.engine.cfg, platform::autostart_enabled());
        }
    }
}
