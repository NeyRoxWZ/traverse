//! Traverse — une souris et un clavier pour plusieurs ordinateurs.
//!
//! On pousse la souris contre un bord de l'écran → elle passe sur l'autre machine
//! (même réseau local). Inactif tant qu'aucun appareil appairé n'est connecté.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod audio;
mod bulk;
mod camera;
mod config;
mod ctl;
mod detect;
mod engine;
mod extras;
mod i18n;
mod keymap;
mod net;
mod news;
mod overlay;
mod phone;
mod proto;
mod shared;
mod shortcuts;
#[cfg(windows)]
mod settings;
mod ui;
mod update;

#[cfg(windows)]
#[path = "platform/win.rs"]
mod platform;

#[cfg(target_os = "macos")]
#[path = "platform/mac.rs"]
mod platform;

fn main() {
    platform::main();
}
