//! Logique commune à tous les systèmes : quand passer, quoi envoyer, quoi animer.

use crate::config::{self, Config};
use crate::detect::{Edge, Pressure};
use crate::keymap;
use crate::net::{Net, NetEvent, PeerInfo};
use crate::overlay::Fx;
use crate::proto::{Msg, Os};
use std::time::Instant;

const POP_SECS: f32 = 0.30;
const ENTER_SECS: f32 = 0.40;
/// Distance (px) à laquelle le curseur réapparaît depuis le bord d'arrivée.
const ENTRY_INSET: i32 = 30;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

/// Ce que chaque système doit savoir faire.
pub trait Backend {
    fn cursor(&self) -> (i32, i32);
    fn warp(&mut self, p: (i32, i32));
    /// Écran qui contient (ou est le plus proche de) ce point.
    fn screen_at(&self, p: (i32, i32)) -> Rect;
    /// Rectangle englobant tous les écrans.
    fn desktop(&self) -> Rect;
    /// Vrai si p est sur un bord du bureau qui ne donne sur aucun autre écran.
    fn at_outer_edge(&self, edge: Edge, p: (i32, i32)) -> bool;
    /// Faux quand une appli (jeu) cache ou enferme le curseur.
    fn input_free(&self) -> bool;
    /// Noms (minuscules, sans .exe/.app) de l'appli au premier plan.
    fn foreground_app(&self) -> Vec<String> {
        Vec::new()
    }
    /// L'appli au premier plan occupe tout l'écran (jeu, vidéo plein écran…).
    fn foreground_fullscreen(&self) -> bool {
        false
    }
    /// Fichiers en cours de glisser-déposer (bouton gauche enfoncé), au moment du passage.
    fn dragged_files(&mut self) -> Vec<std::path::PathBuf> {
        Vec::new()
    }
    /// Lien (page web) en cours de glisser, au moment du passage.
    fn dragged_url(&mut self) -> Option<String> {
        None
    }
    /// Annule le glisser-déposer local (les fichiers partent sur l'autre machine).
    fn cancel_drag(&mut self) {}
    /// Capture : souris/clavier n'agissent plus ici, curseur caché ; les évènements
    /// remontent via `Engine::on_captured_*`.
    fn set_capture(&mut self, on: bool);
    fn inject_motion(&mut self, dx: i32, dy: i32);
    fn inject_button(&mut self, button: u8, down: bool);
    fn inject_wheel(&mut self, dx: i32, dy: i32);
    fn inject_key(&mut self, hid: u16, down: bool);
    fn show_fx(&mut self, fx: Option<(Fx, Edge, (i32, i32))>);
    fn set_ticking(&mut self, on: bool);
    /// Pendant qu'on est piloté : surveiller la touche panique sur le clavier local
    /// (appel de Engine::local_panic).
    fn set_panic_hotkey(&mut self, on: bool, mods: u8, hid: u16);
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    /// On utilise ce PC normalement.
    Idle,
    /// Notre souris/clavier pilotent l'autre machine.
    Sending,
    /// L'autre machine nous pilote.
    Receiving,
}

#[derive(Clone, Copy)]
struct Anim {
    fx: fn(f32) -> Fx,
    dur: f32,
    start: f32,
    edge: Edge,
    at: (i32, i32),
}

pub struct Engine {
    pub cfg: Config,
    pub net: Option<Net>,
    clock: Instant,
    last_tick: f32,
    ticking: bool,
    pressure: Pressure,
    mode: Mode,
    anim: Option<Anim>,
    anchor: (i32, i32),
    peer: Option<PeerInfo>,
    /// Sending : écran et position de départ.
    home: Rect,
    depart_frac: f32,
    /// Receiving : bord par lequel on renvoie le curseur.
    return_edge: Edge,
    /// Sending : touches/boutons dont on a avalé l'appui (pour avaler aussi le relâchement).
    sent_keys: [bool; 256],
    sent_buttons: [bool; 5],
    /// Receiving : ce qu'on a enfoncé pour l'autre, à relâcher si la connexion tombe.
    held_keys: [bool; 256],
    held_buttons: [bool; 5],
    /// Modificateurs locaux enfoncés pendant le pilotage (pour la touche panique).
    mods: u8,
    panic: bool,
    status_dirty: bool,
    /// Fichiers glissés jusqu'au bord, à envoyer (récupérés par app::Runtime).
    pending_drop: Vec<std::path::PathBuf>,
}

pub fn frac_along(edge: Edge, r: &Rect, p: (i32, i32)) -> f32 {
    let f = if edge.is_vertical() {
        (p.1 - r.t) as f32 / (r.b - r.t - 1).max(1) as f32
    } else {
        (p.0 - r.l) as f32 / (r.r - r.l - 1).max(1) as f32
    };
    f.clamp(0.0, 1.0)
}

pub fn point_on_edge(edge: Edge, r: &Rect, f: f32, inset: i32) -> (i32, i32) {
    let ax = r.l + (f * (r.r - r.l - 1) as f32) as i32;
    let ay = r.t + (f * (r.b - r.t - 1) as f32) as i32;
    match edge {
        Edge::Right => (r.r - 1 - inset, ay),
        Edge::Left => (r.l + inset, ay),
        Edge::Bottom => (ax, r.b - 1 - inset),
        Edge::Top => (ax, r.t + inset),
    }
}

fn clamp16(v: i32) -> i16 {
    v.clamp(i16::MIN as i32, i16::MAX as i32) as i16
}

impl Engine {
    pub fn new(cfg: Config) -> Engine {
        Engine {
            pressure: Pressure::new(cfg.hold),
            return_edge: cfg.edge.opposite(),
            cfg,
            net: None,
            clock: Instant::now(),
            last_tick: 0.0,
            ticking: false,
            mode: Mode::Idle,
            anim: None,
            anchor: (0, 0),
            peer: None,
            home: Rect { l: 0, t: 0, r: 1, b: 1 },
            depart_frac: 0.5,
            sent_keys: [false; 256],
            sent_buttons: [false; 5],
            held_keys: [false; 256],
            held_buttons: [false; 5],
            mods: 0,
            panic: false,
            status_dirty: true,
            pending_drop: Vec::new(),
        }
    }

    fn now(&self) -> f32 {
        self.clock.elapsed().as_secs_f32()
    }

    pub fn take_drop(&mut self) -> Vec<std::path::PathBuf> {
        std::mem::take(&mut self.pending_drop)
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    fn connected(&self) -> bool {
        self.peer.as_ref().is_some_and(|p| p.paired)
    }

    fn peer_name(&self) -> String {
        self.peer.as_ref().map(|p| p.name.clone()).unwrap_or_default()
    }

    /// Texte d'état + "connecté ?" si changé depuis le dernier appel.
    pub fn take_status(&mut self) -> Option<(String, bool)> {
        if !std::mem::take(&mut self.status_dirty) {
            return None;
        }
        let name = self.peer_name();
        let text = match (&self.peer, self.mode) {
            (None, _) => "Aucun appareil trouvé".to_string(),
            (Some(p), _) if !p.paired => format!("{name} trouvé — code différent"),
            (_, Mode::Idle) if !self.cfg.enabled => format!("En pause (connecté à {name})"),
            (_, Mode::Idle) => format!("Connecté à {name}"),
            (_, Mode::Sending) => format!("Tu pilotes {name}"),
            (_, Mode::Receiving) => format!("Piloté par {name}"),
        };
        Some((text, self.connected()))
    }

    pub fn mark_status_dirty(&mut self) {
        self.status_dirty = true;
    }

    pub fn settings_changed(&mut self) {
        self.pressure = Pressure::new(self.cfg.hold);
        if self.mode == Mode::Idle {
            self.return_edge = self.cfg.edge.opposite();
        }
        self.cfg.save();
        if let Some(n) = &self.net {
            n.update_identity(&self.cfg);
        }
    }

    pub fn send(&self, m: Msg) {
        if let Some(n) = &self.net {
            n.send(m);
        }
    }

    fn tick_on(&mut self, b: &mut dyn Backend) {
        if !self.ticking {
            self.ticking = true;
            self.last_tick = self.now();
            b.set_ticking(true);
        }
    }

    fn start_anim(&mut self, b: &mut dyn Backend, fx: fn(f32) -> Fx, dur: f32, edge: Edge, at: (i32, i32)) {
        self.anim = Some(Anim { fx, dur, start: self.now(), edge, at });
        self.tick_on(b);
    }

    /// Pas de passage si un jeu bloque la souris ou si une appli exclue est au premier plan.
    fn passage_allowed(&self, b: &dyn Backend) -> bool {
        if !self.cfg.enabled || !b.input_free() {
            return false;
        }
        if self.cfg.block_fullscreen && b.foreground_fullscreen() {
            return false;
        }
        let excluded = self.cfg.excluded_apps();
        excluded.is_empty() || !b.foreground_app().iter().any(|a| excluded.contains(a))
    }

    // ------------------------------------------------------------ entrées locales

    /// Mouvement brut de la souris physique, hors capture.
    pub fn on_local_motion(&mut self, b: &mut dyn Backend, dx: i32, dy: i32) {
        let edge = self.cfg.edge;
        let push = edge.push_amount(dx, dy);
        if self.mode != Mode::Idle || !self.connected() || push <= 0 {
            return;
        }
        let pt = b.cursor();
        if !b.at_outer_edge(edge, pt) || !self.passage_allowed(b) {
            return;
        }
        let now = self.now();
        self.pressure.push(now, push);
        self.anchor = pt;
        self.tick_on(b);
    }

    pub fn on_captured_motion(&mut self, dx: i32, dy: i32) {
        if self.mode == Mode::Sending && (dx != 0 || dy != 0) {
            self.send(Msg::Motion { dx: clamp16(dx), dy: clamp16(dy) });
        }
    }

    /// Renvoie vrai si l'évènement doit être avalé.
    pub fn on_captured_button(&mut self, button: u8, down: bool) -> bool {
        if self.mode != Mode::Sending || button as usize >= 5 {
            return false;
        }
        let i = button as usize;
        if down {
            self.sent_buttons[i] = true;
        } else if self.sent_buttons[i] {
            self.sent_buttons[i] = false;
        } else {
            return false; // bouton appuyé avant le passage : on laisse le relâchement ici
        }
        self.send(Msg::Button { button, down });
        true
    }

    pub fn on_captured_wheel(&mut self, dx: i32, dy: i32) -> bool {
        if self.mode != Mode::Sending {
            return false;
        }
        self.send(Msg::Wheel { dx: clamp16(dx), dy: clamp16(dy) });
        true
    }

    pub fn on_captured_key(&mut self, b: &mut dyn Backend, hid: u16, down: bool) -> bool {
        if self.mode != Mode::Sending {
            return false;
        }
        let bit = keymap::modifier_bit(hid);
        if down {
            self.mods |= bit;
        } else {
            self.mods &= !bit;
        }
        let i = (hid & 0xFF) as usize;
        if down {
            self.sent_keys[i] = true;
        } else if self.sent_keys[i] {
            self.sent_keys[i] = false;
        } else {
            return false;
        }
        // Touche panique (réglable, Ctrl+Alt+Échap par défaut).
        if down && hid == self.cfg.panic_key && self.mods == self.cfg.panic_mods {
            self.panic = true; // traité au prochain tick, hors du hook
            self.tick_on(b);
            return true;
        }
        let other_os = self.peer.as_ref().map(|p| p.os).unwrap_or(Os::current());
        let wire = if other_os != Os::current() { keymap::swap_ctrl_cmd(hid) } else { hid };
        self.send(Msg::Key { hid: wire, down });
        true
    }

    // ------------------------------------------------------------ boucle d'animation

    pub fn on_tick(&mut self, b: &mut dyn Backend) {
        let now = self.now();
        let dt = (now - self.last_tick).clamp(0.0, 0.1);
        self.last_tick = now;

        if std::mem::take(&mut self.panic) {
            config::log("touche panique");
            self.send(Msg::Abort);
            self.stop_sending(b, None);
        }

        let mut fx = None;
        match self.mode {
            Mode::Idle => {
                let edge = self.cfg.edge;
                let pt = b.cursor();
                let ok = self.connected() && b.at_outer_edge(edge, pt) && self.passage_allowed(b);
                if ok {
                    self.anchor = pt;
                }
                if self.pressure.tick(now, dt, ok) {
                    self.start_sending(b);
                } else if self.pressure.progress() > 0.0 {
                    fx = Some((Fx::Push(self.pressure.progress()), edge, self.anchor));
                }
            }
            Mode::Receiving => {
                let pt = b.cursor();
                let ok = b.at_outer_edge(self.return_edge, pt);
                if ok {
                    self.anchor = pt;
                }
                if self.pressure.tick(now, dt, ok) {
                    self.leave_back(b);
                } else if self.pressure.progress() > 0.0 {
                    fx = Some((Fx::Push(self.pressure.progress()), self.return_edge, self.anchor));
                }
            }
            Mode::Sending => {}
        }

        if let Some(a) = self.anim {
            let k = (now - a.start) / a.dur;
            if k >= 1.0 {
                self.anim = None;
            } else if fx.is_none() {
                fx = Some(((a.fx)(k), a.edge, a.at));
            }
        }
        b.show_fx(fx);

        if fx.is_none() && self.anim.is_none() && self.pressure.progress() == 0.0 {
            self.ticking = false;
            b.set_ticking(false);
        }
    }

    fn start_sending(&mut self, b: &mut dyn Backend) {
        let edge = self.cfg.edge;
        self.home = b.screen_at(self.anchor);
        self.depart_frac = frac_along(edge, &self.home, self.anchor);
        self.sent_keys = [false; 256];
        self.sent_buttons = [false; 5];
        self.mods = 0;
        self.pressure.reset();
        // Fichiers ou lien glissés jusqu'ici : ils partent avec la souris.
        let files = if self.cfg.drop_files { b.dragged_files() } else { Vec::new() };
        if !files.is_empty() {
            b.cancel_drag();
            self.pending_drop = files;
        } else if self.cfg.drop_links {
            if let Some(url) = b.dragged_url().filter(|u| crate::proto::safe_url(u).is_some()) {
                b.cancel_drag();
                config::log("lien glissé vers l'autre machine");
                self.send(Msg::OpenUrl(url));
            }
        }
        self.mode = Mode::Sending;
        b.set_capture(true);
        self.send(Msg::Enter { edge, frac: self.depart_frac });
        let at = self.anchor;
        self.start_anim(b, Fx::Pop, POP_SECS, edge, at);
        self.status_dirty = true;
        config::log("passage vers l'autre machine");
    }

    /// Fin du pilotage de l'autre machine ; `frac` = où le curseur revient le long du bord.
    fn stop_sending(&mut self, b: &mut dyn Backend, frac: Option<f32>) {
        if self.mode != Mode::Sending {
            return;
        }
        b.set_capture(false);
        self.mode = Mode::Idle;
        self.pressure.reset();
        let edge = self.cfg.edge;
        let f = frac.unwrap_or(self.depart_frac);
        b.warp(point_on_edge(edge, &self.home, f, ENTRY_INSET));
        let at = point_on_edge(edge, &self.home, f, 0);
        self.start_anim(b, Fx::Enter, ENTER_SECS, edge, at);
        self.status_dirty = true;
        config::log("retour sur cette machine");
    }

    /// Receiving : on a poussé assez fort sur le bord de retour.
    fn leave_back(&mut self, b: &mut dyn Backend) {
        let r = b.screen_at(self.anchor);
        let f = frac_along(self.return_edge, &r, self.anchor);
        self.send(Msg::Leave { frac: f });
        self.end_receiving(b);
        // Le curseur local reste un peu en retrait, pour ne pas re-déclencher.
        b.warp(point_on_edge(self.return_edge, &r, f, ENTRY_INSET));
        let (edge, at) = (self.return_edge, self.anchor);
        self.start_anim(b, Fx::Pop, POP_SECS, edge, at);
        self.status_dirty = true;
    }

    fn end_receiving(&mut self, b: &mut dyn Backend) {
        self.release_all(b);
        self.mode = Mode::Idle;
        self.pressure.reset();
        b.set_panic_hotkey(false, 0, 0);
        self.status_dirty = true;
    }

    /// Touche panique tapée sur le clavier de CETTE machine, quel que soit le sens :
    /// chacun reprend sa souris.
    pub fn local_panic(&mut self, b: &mut dyn Backend) {
        match self.mode {
            Mode::Receiving => {
                config::log("touche panique (machine pilotée)");
                self.send(Msg::Abort);
                self.end_receiving(b);
            }
            Mode::Sending => {
                self.panic = true;
                self.tick_on(b);
            }
            Mode::Idle => {}
        }
    }

    fn release_all(&mut self, b: &mut dyn Backend) {
        for i in 0..256 {
            if std::mem::take(&mut self.held_keys[i]) {
                b.inject_key(i as u16, false);
            }
        }
        for i in 0..5 {
            if std::mem::take(&mut self.held_buttons[i]) {
                b.inject_button(i as u8, false);
            }
        }
    }

    // ------------------------------------------------------------ réseau

    pub fn on_net(&mut self, b: &mut dyn Backend, ev: NetEvent) {
        match ev {
            NetEvent::Peer(info) => {
                self.peer = info;
                self.status_dirty = true;
                if !self.connected() {
                    match self.mode {
                        Mode::Sending => self.stop_sending(b, None),
                        Mode::Receiving => self.end_receiving(b),
                        Mode::Idle => self.pressure.reset(),
                    }
                }
            }
            NetEvent::Msg(m) => self.on_msg(b, m),
            // Appairage : traité par app::Runtime.
            NetEvent::PairRequest { .. } | NetEvent::Paired { .. } | NetEvent::PairRefused { .. } => {}
        }
    }

    fn on_msg(&mut self, b: &mut dyn Backend, m: Msg) {
        match m {
            Msg::Enter { edge, frac } => {
                config::log(&format!("le curseur arrive de l'autre appareil (bord {edge:?}, {frac:.2})"));
                if self.mode == Mode::Sending {
                    // Les deux ont poussé en même temps : on lâche le nôtre.
                    self.stop_sending(b, None);
                }
                self.release_all(b);
                // L'autre est sorti par son bord `edge` : on entre par le bord opposé.
                self.return_edge = edge.opposite();
                let d = b.desktop();
                let rough = point_on_edge(self.return_edge, &d, frac, 0);
                let screen = b.screen_at(rough);
                b.warp(point_on_edge(self.return_edge, &screen, frac, ENTRY_INSET));
                self.mode = Mode::Receiving;
                self.pressure.reset();
                b.set_panic_hotkey(true, self.cfg.panic_mods, self.cfg.panic_key);
                let at = point_on_edge(self.return_edge, &screen, frac, 0);
                let re = self.return_edge;
                self.start_anim(b, Fx::Enter, ENTER_SECS, re, at);
                self.status_dirty = true;
            }
            Msg::Leave { frac } => self.stop_sending(b, Some(frac)),
            Msg::Abort => match self.mode {
                Mode::Receiving => self.end_receiving(b),
                Mode::Sending => {
                    // Touche panique tapée sur l'autre clavier : on reprend notre souris.
                    config::log("touche panique reçue de l'autre appareil");
                    self.stop_sending(b, None);
                }
                Mode::Idle => {}
            },
            _ if self.mode != Mode::Receiving => {}
            Msg::Motion { dx, dy } => {
                let (dx, dy) = (dx as i32, dy as i32);
                b.inject_motion(dx, dy);
                let push = self.return_edge.push_amount(dx, dy);
                if push > 0 {
                    let pt = b.cursor();
                    if b.at_outer_edge(self.return_edge, pt) {
                        let now = self.now();
                        self.pressure.push(now, push);
                        self.anchor = pt;
                        self.tick_on(b);
                    }
                }
            }
            Msg::Button { button, down } => {
                if (button as usize) < 5 {
                    self.held_buttons[button as usize] = down;
                    b.inject_button(button, down);
                }
            }
            Msg::Wheel { dx, dy } => b.inject_wheel(dx as i32, dy as i32),
            Msg::Key { hid, down } => {
                self.held_keys[(hid & 0xFF) as usize] = down;
                b.inject_key(hid, down);
            }
            // Traités par app::Runtime::on_net.
            Msg::Clipboard(_) | Msg::Lock | Msg::Sleep | Msg::Enabled(_) | Msg::OpenUrl(_) => {}
        }
    }
}
