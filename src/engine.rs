//! Logique commune à tous les systèmes : quand passer, quoi envoyer, quoi animer.

use crate::config::{self, Config};
use crate::detect::{Edge, Pressure};
use crate::i18n::{tr, trf};
use crate::keymap;
use crate::net::{Net, NetEvent, PeerInfo};
use crate::overlay::Fx;
use crate::proto::{Msg, Os};
use std::time::Instant;

const POP_SECS: f32 = 0.30;
const ENTER_SECS: f32 = 0.40;
/// Intensité de l'aperçu d'arrivée chez l'autre (fraction de la déformation locale).
const APPROACH_STRENGTH: f32 = 0.45;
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
/// Fenêtre tirée jusqu'au bord : appli et où était le curseur (coordonnées écran).
#[derive(Clone, Debug)]
pub struct WindowGrab {
    /// Fenêtre (Windows) ou processus (Mac).
    pub token: u64,
    /// Appli : identifiant (Mac) ou nom de l'exe (Windows).
    pub app: String,
    #[allow(dead_code)] // lu sur Mac seulement
    pub x: f64,
    #[allow(dead_code)]
    pub y: f64,
}

/// Ce que la fenêtre transporte : pages web à rouvrir, documents à ouvrir.
#[derive(Clone, Debug, Default)]
pub struct Handoff {
    pub urls: Vec<String>,
    pub files: Vec<std::path::PathBuf>,
}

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
    /// Une fenêtre est-elle tirée par sa barre de titre (bouton gauche enfoncé, pas de
    /// glisser-déposer) ? Vérification rapide : le travail se fait ensuite hors du fil principal.
    fn window_drag(&mut self) -> Option<WindowGrab> {
        None
    }
    /// Termine le déplacement de fenêtre local (elle va être fermée ici, rouverte là-bas).
    fn end_window_drag(&mut self) {}
    /// Caractère tapé par cette touche (sans modificateur) sur la disposition du clavier local.
    fn char_of(&self, hid: u16) -> Option<char> {
        crate::keymap::us_char(hid)
    }
    /// Touche (position) qui tape ce caractère sur la disposition du clavier local.
    fn hid_for_char(&self, c: char) -> Option<u16> {
        crate::keymap::us_hid(c)
    }
    /// Caractère exact tapé par cette touche avec Maj et/ou AltGr (Windows) / Option (Mac) sur
    /// la disposition locale. None : touche morte, touche sans caractère, ou inconnu.
    fn typed_char(&self, _hid: u16, _shift: bool, _alt: bool) -> Option<char> {
        None
    }
    /// Tape ce texte tel quel (sans tenir compte des modificateurs).
    fn inject_text(&mut self, _text: &str) {}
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
    /// Raccourci pour changer d'ordinateur, écouté hors pilotage.
    fn set_switch_hotkey(&mut self, _on: bool, _mods: u8, _hid: u16) {}
    /// Pendant le pilotage : réinstaller la capture si le système l'a retirée en silence.
    fn refresh_capture(&mut self) {}
    /// Empêcher la mise en veille (vrai) ou la permettre de nouveau.
    fn keep_awake(&mut self, _on: bool) {}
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
    /// Ordinateurs appairés connectés (chacun derrière un bord).
    peers: Vec<PeerInfo>,
    /// Idle : bord contre lequel on pousse en ce moment.
    push_edge: Option<Edge>,
    /// Sending : ordinateur piloté et bord par lequel on est sorti.
    target: Option<u64>,
    send_edge: Edge,
    /// Receiving : ordinateur qui nous pilote.
    controller: Option<u64>,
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
    /// Receiving : touches jouées en texte (leur relâchement est ignoré), et touches jouées
    /// sur une autre position (lettre d'un raccourci) : position d'ici, 0 sinon.
    text_keys: [bool; 256],
    /// Receiving : où et quand le bouton gauche a été relâché (fichier déposé là).
    last_release: Option<((i32, i32), Instant)>,
    remap: [u16; 256],
    /// Zoom en cours (pincement ou Ctrl + molette), en attente d'un cran entier.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pinch: f64,
    wheel_zoom: i32,
    /// Modificateurs locaux enfoncés pendant le pilotage (pour la touche panique).
    mods: u8,
    panic: bool,
    /// Raccourci « changer d'ordinateur » tapé pendant le pilotage : on revient ici.
    go_home: bool,
    /// Dernier retour rendu (à qui, où) : répété tant qu'il envoie encore sa souris.
    left: Option<(u64, f32, Instant)>,
    left_again: Instant,
    /// Mouvements reçus alors qu'on n'est pas piloté (son « J'arrive » s'est perdu).
    strays: u8,
    /// Dernier ordinateur piloté (le raccourci y retourne).
    last_target: Option<u64>,
    /// Secousse de la souris : sens du dernier grand mouvement et instants des allers-retours.
    shake_sign: i8,
    shake_flips: Vec<f32>,
    status_dirty: bool,
    /// Fichiers glissés jusqu'au bord, à envoyer (récupérés par app::Runtime).
    pending_drop: Option<(u64, Vec<std::path::PathBuf>)>,
    pending_window: Option<(u64, WindowGrab)>,
    /// Raccourcis traduits : modificateurs enfoncés chez l'autre, accord en cours,
    /// Win/Cmd appuyée seule (pour Win → Spotlight).
    remote_mods: Vec<u16>,
    chord: Option<ActiveChord>,
    gui_tap: bool,
    /// Arrivée annoncée par un autre ordinateur : (bord chez nous, position, avancement, heure).
    approach: Option<(Edge, f32, f32, f32)>,
    /// Dernière annonce envoyée : (destinataire, avancement, heure).
    approach_sent: Option<(u64, f32, f32)>,
    /// Sending : Enter envoyé à ce moment, pas encore confirmé, et nombre d'envois.
    enter_at: Option<Instant>,
    enter_tries: u8,
    /// Début de la session (pilotage ou piloté).
    session_at: Instant,
    /// Sending : déplacements souris cumulés entre deux envois (250 Hz max).
    pending_motion: (i32, i32),
    last_motion: Option<Instant>,
    /// Tests : messages "envoyés".
    #[cfg(test)]
    outbox: std::cell::RefCell<Vec<Msg>>,
}

/// Geste du trackpad (Mac) à rejouer chez l'ordinateur piloté.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub enum Gesture {
    /// Pincement : variation du zoom (+ agrandir).
    Zoom(f64),
    /// Glisser à plusieurs doigts de côté : bureau suivant (true) ou précédent.
    Spaces(bool),
    /// Glisser vers le haut : vue de toutes les fenêtres.
    Overview,
}

/// Raccourci traduit en cours (touche du clavier → touches envoyées).
struct ActiveChord {
    phys_key: u16,
    out_mods: Vec<u16>,
    out_key: u16,
    hold: bool,
    /// Modificateurs du clavier qui maintiennent l'accord (Alt pour Alt+Tab).
    trigger: u8,
}

pub fn frac_along(edge: Edge, r: &Rect, p: (i32, i32)) -> f32 {
    let f = if edge.is_vertical() {
        (p.1 - r.t) as f32 / (r.b - r.t - 1).max(1) as f32
    } else {
        (p.0 - r.l) as f32 / (r.r - r.l - 1).max(1) as f32
    };
    f.clamp(0.0, 1.0)
}

/// Position le long de notre bord → position le long du bord de l'autre (partie `s` seulement).
pub fn span_out(s: (f32, f32), f: f32) -> f32 {
    ((f - s.0) / (s.1 - s.0).max(0.05)).clamp(0.0, 1.0)
}

/// Position le long du bord de l'autre → position le long de notre bord.
pub fn span_in(s: (f32, f32), f: f32) -> f32 {
    s.0 + f.clamp(0.0, 1.0) * (s.1 - s.0)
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
            return_edge: Edge::Left,
            cfg,
            net: None,
            clock: Instant::now(),
            last_tick: 0.0,
            ticking: false,
            mode: Mode::Idle,
            anim: None,
            anchor: (0, 0),
            peers: Vec::new(),
            push_edge: None,
            target: None,
            send_edge: Edge::Right,
            controller: None,
            home: Rect { l: 0, t: 0, r: 1, b: 1 },
            depart_frac: 0.5,
            sent_keys: [false; 256],
            sent_buttons: [false; 5],
            held_keys: [false; 256],
            held_buttons: [false; 5],
            text_keys: [false; 256],
            last_release: None,
            remap: [0; 256],
            pinch: 0.0,
            wheel_zoom: 0,
            mods: 0,
            panic: false,
            go_home: false,
            last_target: None,
            left: None,
            left_again: Instant::now(),
            strays: 0,
            shake_sign: 0,
            shake_flips: Vec::new(),
            status_dirty: true,
            pending_drop: None,
            pending_window: None,
            remote_mods: Vec::new(),
            chord: None,
            gui_tap: false,
            approach: None,
            approach_sent: None,
            enter_at: None,
            enter_tries: 0,
            session_at: Instant::now(),
            pending_motion: (0, 0),
            last_motion: None,
            #[cfg(test)]
            outbox: Default::default(),
        }
    }

    fn now(&self) -> f32 {
        self.clock.elapsed().as_secs_f32()
    }

    /// Fichiers glissés à envoyer : (destinataire, chemins).
    pub fn take_drop(&mut self) -> Option<(u64, Vec<std::path::PathBuf>)> {
        self.pending_drop.take()
    }

    /// Fenêtre passée d'un écran à l'autre : (destinataire, fenêtre).
    pub fn take_window(&mut self) -> Option<(u64, WindowGrab)> {
        self.pending_window.take()
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    fn connected(&self) -> bool {
        !self.peers.is_empty()
    }

    pub fn peers(&self) -> &[PeerInfo] {
        &self.peers
    }

    /// Ordinateur piloté en ce moment (Sending).
    pub fn target(&self) -> Option<u64> {
        self.target.filter(|_| self.mode == Mode::Sending)
    }

    fn peer_at(&self, edge: Edge) -> Option<&PeerInfo> {
        self.peers.iter().find(|p| p.edge == Some(edge))
    }

    /// Où lâcher un fichier qui arrive : là où le bouton a été relâché il y a peu, sinon le curseur.
    pub fn drop_point(&self, b: &dyn Backend) -> (i32, i32) {
        match self.last_release {
            Some((at, t)) if t.elapsed().as_secs() < 60 => at,
            _ => b.cursor(),
        }
    }

    /// Nom de l'ordinateur piloté en ce moment (vide sinon).
    pub fn target_name(&self) -> String {
        self.name_of(self.target())
    }

    /// Partie de notre bord qui mène à cet ordinateur (éditeur de disposition).
    fn span_of(&self, id: Option<u64>) -> (f32, f32) {
        let Some(code) = id.and_then(|id| self.peers.iter().find(|p| p.id == id)).and_then(|p| p.code.as_deref()) else { return (0.0, 1.0) };
        let n = crate::proto::normalize_code(code);
        self.cfg.peers.iter().find(|c| crate::proto::normalize_code(&c.code) == n).map_or((0.0, 1.0), |c| c.span)
    }

    fn name_of(&self, id: Option<u64>) -> String {
        id.and_then(|id| self.peers.iter().find(|p| p.id == id)).map(|p| p.name.clone()).unwrap_or_default()
    }

    /// Texte d'état + "connecté ?" si changé depuis le dernier appel.
    pub fn take_status(&mut self) -> Option<(String, bool)> {
        if !std::mem::take(&mut self.status_dirty) {
            return None;
        }
        let names = self.peers.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ");
        let text = match self.mode {
            _ if self.peers.is_empty() => tr("No device connected").to_string(),
            Mode::Idle if !self.cfg.enabled => trf("Paused (connected to {})", &[&names]),
            Mode::Idle => trf("Connected to {}", &[&names]),
            Mode::Sending => trf("You're controlling {}", &[&self.name_of(self.target)]),
            Mode::Receiving => trf("Controlled by {}", &[&self.name_of(self.controller)]),
        };
        Some((text, self.connected()))
    }

    pub fn mark_status_dirty(&mut self) {
        self.status_dirty = true;
    }

    pub fn settings_changed(&mut self) {
        self.pressure = Pressure::new(self.cfg.hold);
        self.cfg.save();
        if let Some(n) = &self.net {
            n.update_identity(&self.cfg);
        }
    }

    /// Message pour l'ordinateur avec qui on est en lien (piloté ou qui nous pilote).
    fn send(&self, m: Msg) {
        #[cfg(test)]
        self.outbox.borrow_mut().push(m.clone());
        let to = match self.mode {
            Mode::Sending => self.target,
            Mode::Receiving => self.controller,
            Mode::Idle => self.target.or(self.controller),
        };
        if let (Some(n), Some(id)) = (&self.net, to) {
            n.send_to(id, m);
        }
    }

    /// Piloté : bord par lequel la souris repart. Suit le réglage en direct (si on change
    /// le côté de l'ordinateur qui pilote, le retour change tout de suite).
    fn ret_edge(&self) -> Edge {
        self.controller
            .and_then(|id| self.peers.iter().find(|p| p.id == id))
            .and_then(|p| p.edge)
            .unwrap_or(self.return_edge)
    }

    /// Version du protocole de cet ordinateur (2+ : battements de cœur).
    fn version_of(&self, id: Option<u64>) -> u16 {
        id.and_then(|id| self.peers.iter().find(|p| p.id == id)).map(|p| p.version).unwrap_or(1)
    }

    /// Appelé régulièrement (≈ 0,4 s) : battement de cœur, confirmation du passage,
    /// fin propre d'une session dont l'autre ne répond plus.
    pub fn heartbeat(&mut self, b: &mut dyn Backend) {
        const SILENCE: f32 = 5.0;
        let heard = |e: &Engine, id: Option<u64>| -> Option<f32> {
            let id = id?;
            e.net.as_ref()?.last_data(id).map(|t| t.elapsed().as_secs_f32())
        };
        match self.mode {
            Mode::Sending => {
                self.send(Msg::Ping);
                b.refresh_capture();
                let v2 = self.version_of(self.target) >= 2;
                let since_start = self.session_at.elapsed().as_secs_f32();
                let last = heard(self, self.target);
                if let Some(t0) = self.enter_at {
                    let acked = last.is_some_and(|s| s < t0.elapsed().as_secs_f32());
                    if acked {
                        self.enter_at = None;
                    } else if v2 && t0.elapsed().as_secs_f32() > 1.0 * (self.enter_tries as f32 + 1.0) && self.enter_tries < 3 {
                        // "J'arrive" perdu ? On le renvoie.
                        self.enter_tries += 1;
                        config::log("passage non confirmé : nouvel envoi");
                        self.send(Msg::Enter { edge: self.send_edge, frac: span_out(self.span_of(self.target), self.depart_frac) });
                    }
                }
                if v2 && since_start > SILENCE && last.is_none_or(|s| s > SILENCE) {
                    config::log("l'ordinateur piloté ne répond plus : on reprend la souris");
                    self.release_remote();
                    self.send(Msg::Abort);
                    self.stop_sending(b, None);
                }
            }
            Mode::Receiving => {
                self.send(Msg::Ping);
                let v2 = self.version_of(self.controller) >= 2;
                let since_start = self.session_at.elapsed().as_secs_f32();
                if v2 && since_start > SILENCE && heard(self, self.controller).is_none_or(|s| s > SILENCE) {
                    config::log("l'ordinateur qui pilote ne répond plus : fin du pilotage");
                    self.end_receiving(b);
                }
            }
            Mode::Idle => {}
        }
    }

    /// Pendant qu'on pousse : dire à l'ordinateur d'en face où et à quel point (≈ 20 fois/s),
    /// puis "relâché" quand la poussée retombe à zéro.
    fn announce_approach(&mut self, b: &mut dyn Backend, now: f32) {
        let target = match self.mode {
            // Retour : on prévient celui qui nous pilote, par notre bord de retour.
            Mode::Receiving => self.controller.map(|id| (self.ret_edge(), id)),
            _ => self.push_edge.and_then(|e| self.peer_at(e).map(|peer| (e, peer.id))),
        };
        let Some((edge, id)) = target else { return };
        let p = self.pressure.progress();
        let due = self.approach_sent.is_none_or(|(_, last_p, last_t)| (p - last_p).abs() > 0.04 || now - last_t > 0.15);
        if p > 0.0 && due {
            let screen = b.screen_at(self.anchor);
            let frac = frac_along(edge, &screen, self.anchor);
            if let Some(n) = &self.net {
                n.send_to(id, Msg::Approach { edge, frac, progress: (p * 255.0).clamp(1.0, 255.0) as u8 });
            }
            self.approach_sent = Some((id, p, now));
        } else if p == 0.0 {
            if let Some((sent_to, _, _)) = self.approach_sent.take() {
                if let Some(n) = &self.net {
                    n.send_to(sent_to, Msg::Approach { edge, frac: 0.0, progress: 0 });
                }
            }
        }
    }

    /// Anti-veille : toujours si l'option est cochée, sinon seulement quand on est piloté.
    pub fn apply_awake(&self, b: &mut dyn Backend) {
        b.keep_awake(self.cfg.never_sleep || self.mode == Mode::Receiving);
    }

    /// Relâche chez l'ordinateur piloté tout ce qu'on y a enfoncé (touches, boutons).
    pub fn release_remote(&mut self) {
        if self.mode != Mode::Sending {
            return;
        }
        let other_os = self.peers.iter().find(|p| Some(p.id) == self.target).map(|p| p.os).unwrap_or(Os::current());
        for i in 0..256 {
            if std::mem::take(&mut self.sent_keys[i]) {
                let hid = i as u16;
                let wire = if other_os != Os::current() { keymap::swap_ctrl_cmd(hid) } else { hid };
                self.send(Msg::Key { hid: wire, down: false });
            }
        }
        for m in std::mem::take(&mut self.remote_mods) {
            self.send(Msg::Key { hid: m, down: false });
        }
        if let Some(c) = self.chord.take() {
            self.send(Msg::Key { hid: c.out_key, down: false });
            for m in c.out_mods {
                self.send(Msg::Key { hid: m, down: false });
            }
        }
        for i in 0..5 {
            if std::mem::take(&mut self.sent_buttons[i]) {
                self.send(Msg::Button { button: i as u8, down: false });
            }
        }
        self.mods = 0;
        self.gui_tap = false;
    }

    /// Message pour tous les ordinateurs connectés.
    pub fn send_all(&self, m: Msg) {
        if let Some(n) = &self.net {
            n.send_all(m);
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
        if self.mode == Mode::Idle && self.cfg.locate_mouse {
            self.watch_shake(b, dx);
        }
        if self.mode != Mode::Idle || !self.connected() {
            return;
        }
        let pt = b.cursor();
        // Le bord (avec un ordinateur derrière) contre lequel on pousse.
        let Some((edge, push)) = Edge::ALL
            .into_iter()
            .filter(|e| self.peer_at(*e).is_some())
            .map(|e| (e, e.push_amount(dx, dy)))
            .find(|(e, push)| *push > 0 && b.at_outer_edge(*e, pt))
        else {
            return;
        };
        if !self.passage_allowed(b) {
            return;
        }
        // Hors de la partie du bord qui mène à cet ordinateur : c'est un mur.
        let s = self.span_of(self.peer_at(edge).map(|p| p.id));
        let f = frac_along(edge, &b.screen_at(pt), pt);
        if f < s.0 - 0.002 || f > s.1 + 0.002 {
            return;
        }
        if self.push_edge != Some(edge) {
            self.pressure.reset();
            self.push_edge = Some(edge);
        }
        let now = self.now();
        self.pressure.push(now, push);
        self.anchor = pt;
        self.tick_on(b);
    }

    /// Intervalle minimal entre deux paquets de mouvement (250 Hz : fluide sur tout écran,
    /// évite de saturer le Wi-Fi et WindowServer avec une souris 1000 Hz).
    const MOTION_MIN_GAP: std::time::Duration = std::time::Duration::from_millis(4);

    /// Envoie tout déplacement cumulé en attente (appelé avant un clic/touche ou après 4 ms).
    pub fn flush_motion(&mut self) {
        if self.mode != Mode::Sending {
            self.pending_motion = (0, 0);
            return;
        }
        let (dx, dy) = std::mem::take(&mut self.pending_motion);
        if dx != 0 || dy != 0 {
            self.last_motion = Some(Instant::now());
            self.send(Msg::Motion { dx: clamp16(dx), dy: clamp16(dy) });
        }
    }

    /// Renvoie vrai si le mouvement est différé et doit être vidé dans ~4 ms.
    pub fn on_captured_motion(&mut self, dx: i32, dy: i32) -> bool {
        if self.mode != Mode::Sending || (dx == 0 && dy == 0) {
            return false;
        }
        self.pending_motion.0 += dx;
        self.pending_motion.1 += dy;
        if self.last_motion.is_none_or(|t| t.elapsed() >= Self::MOTION_MIN_GAP) {
            self.flush_motion();
            false
        } else {
            true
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
        self.flush_motion();
        self.send(Msg::Button { button, down });
        true
    }

    pub fn on_captured_wheel(&mut self, dx: i32, dy: i32) -> bool {
        if self.mode != Mode::Sending {
            return false;
        }
        self.flush_motion();
        // Ctrl + molette (souris ou pincement du pavé tactile) depuis Windows : zoom Cmd + = / - sur Mac.
        if self.cfg.translate_shortcuts && Os::current() != Os::Mac && self.target_os() == Os::Mac && self.mods & !crate::shortcuts::SHIFT == crate::shortcuts::CTRL && dy != 0 {
            self.wheel_zoom += dy;
            while self.wheel_zoom.abs() >= 120 {
                let zoom_in = self.wheel_zoom > 0;
                self.wheel_zoom -= 120 * self.wheel_zoom.signum();
                self.zoom_step(Os::Mac, zoom_in);
            }
            return true;
        }
        self.send(Msg::Wheel { dx: clamp16(dx), dy: clamp16(dy) });
        true
    }

    pub fn on_captured_key(&mut self, b: &mut dyn Backend, hid: u16, down: bool) -> bool {
        if self.mode != Mode::Sending {
            return false;
        }
        let i = (hid & 0xFF) as usize;
        if down {
            self.sent_keys[i] = true;
        } else if self.sent_keys[i] {
            self.sent_keys[i] = false;
        } else {
            return false;
        }
        let bit = keymap::modifier_bit(hid);
        if bit != 0 {
            let still_down = match bit {
                1 => self.sent_keys[keymap::HID_LCTRL as usize] || self.sent_keys[keymap::HID_RCTRL as usize],
                2 => self.sent_keys[keymap::HID_LALT as usize] || self.sent_keys[keymap::HID_RALT as usize],
                4 => self.sent_keys[keymap::HID_LSHIFT as usize] || self.sent_keys[keymap::HID_RSHIFT as usize],
                8 => self.sent_keys[keymap::HID_LGUI as usize] || self.sent_keys[keymap::HID_RGUI as usize],
                _ => false,
            };
            if still_down {
                self.mods |= bit;
            } else {
                self.mods &= !bit;
            }
        }
        // Raccourci « changer d'ordinateur » : retour ici.
        if self.cfg.switch_on && down && hid == self.cfg.switch_key && self.mods == self.cfg.switch_mods {
            self.go_home = true;
            self.tick_on(b);
            return true;
        }
        // Touche panique (réglable, Ctrl+Alt+Échap par défaut).
        if down && hid == self.cfg.panic_key && self.mods == self.cfg.panic_mods {
            self.panic = true; // traité au prochain tick, hors du hook
            self.tick_on(b);
            return true;
        }
        self.flush_motion();
        let other_os = self.peers.iter().find(|p| Some(p.id) == self.target).map(|p| p.os).unwrap_or(Os::current());
        if self.cfg.translate_shortcuts && other_os != Os::current() {
            if let Some(done) = self.translate_key(b, hid, down, other_os) {
                return done;
            }
        }
        let wire = if other_os != Os::current() { keymap::swap_ctrl_cmd(hid) } else { hid };
        if down && keymap::modifier_bit(hid) == 0 {
            if let Some((ch, text)) = self.key_char(b, hid) {
                self.send(Msg::KeyChar { hid: wire, ch, text });
                return true;
            }
        }
        if keymap::modifier_bit(wire) != 0 {
            self.remote_mods.retain(|m| *m != wire);
            if down {
                self.remote_mods.push(wire);
            }
        }
        self.send(Msg::Key { hid: wire, down });
        true
    }

    fn key(&self, hid: u16, down: bool) {
        self.send(Msg::Key { hid, down });
    }

    /// Caractère voulu par cette touche, pour que l'autre tape le bon même si sa disposition
    /// le place ailleurs (AZERTY PC ≠ AZERTY Mac pour - _ @ # { } [ ] | …) :
    /// (caractère, true) en frappe normale ou AltGr/Option ; (lettre, false) pour Ctrl/Cmd + lettre.
    fn key_char(&self, b: &dyn Backend, hid: u16) -> Option<(char, bool)> {
        use crate::shortcuts::{ALT, CTRL, GUI, SHIFT};
        let rest = self.mods & !SHIFT;
        let altgr = if Os::current() == Os::Mac { rest == ALT } else { rest == CTRL | ALT };
        if rest == 0 || altgr {
            let ch = b.typed_char(hid, self.mods & SHIFT != 0, altgr)?;
            return (!ch.is_control()).then_some((ch, true));
        }
        if rest & (CTRL | GUI) != 0 {
            return b.char_of(hid).filter(|c| c.is_alphabetic()).map(|c| (c, false));
        }
        None
    }

    /// Receiving : touche avec son caractère voulu (voir `key_char`).
    fn on_key_char(&mut self, b: &mut dyn Backend, hid: u16, ch: char, text: bool) {
        let i = (hid & 0xFF) as usize;
        let held: Vec<u16> = (0xE0..=0xE7u16).filter(|m| self.held_keys[*m as usize]).collect();
        let shift_only = held.iter().all(|m| *m == 0xE1 || *m == 0xE5);
        let shift = !held.is_empty() && shift_only;
        if text {
            if shift_only && b.typed_char(hid, shift, false) == Some(ch) {
                self.held_keys[i] = true;
                b.inject_key(hid, true);
                return;
            }
            // Ailleurs (ou introuvable) ici : on tape le caractère, modificateurs levés le temps de le taper.
            for m in &held {
                b.inject_key(*m, false);
            }
            b.inject_text(&ch.to_string());
            for m in &held {
                b.inject_key(*m, true);
            }
            self.text_keys[i] = true;
            return;
        }
        let here = if b.char_of(hid) == Some(ch) { hid } else { b.hid_for_char(ch).unwrap_or(hid) };
        if here != hid {
            self.remap[i] = here;
        }
        self.held_keys[(here & 0xFF) as usize] = true;
        b.inject_key(here, true);
    }

    fn target_os(&self) -> Os {
        self.peers.iter().find(|p| Some(p.id) == self.target).map(|p| p.os).unwrap_or(Os::current())
    }

    /// Accord joué d'un coup chez l'autre (modificateurs du clavier levés le temps de l'accord).
    /// `ch` : la touche est une lettre/un signe à chercher selon la disposition de l'autre.
    fn tap_chord(&mut self, mods: &[u16], key: u16, ch: Option<char>) {
        let held = self.remote_mods.clone();
        for m in &held {
            self.key(*m, false);
        }
        for m in mods {
            self.key(*m, true);
        }
        match ch {
            Some(c) => self.send(Msg::KeyChar { hid: key, ch: c, text: false }),
            None => self.key(key, true),
        }
        self.key(key, false);
        for m in mods.iter().rev() {
            self.key(*m, false);
        }
        for m in &held {
            self.key(*m, true);
        }
    }

    /// Un cran de zoom chez l'autre : Cmd + = / - sur Mac, Ctrl + molette sur Windows.
    fn zoom_step(&mut self, to: Os, zoom_in: bool) {
        if to == Os::Mac {
            let (c, us) = if zoom_in { ('=', 0x2E) } else { ('-', 0x2D) };
            self.tap_chord(&[0xE3], us, Some(c));
        } else {
            let held = self.remote_mods.clone();
            for m in &held {
                self.key(*m, false);
            }
            self.key(0xE0, true);
            self.send(Msg::Wheel { dx: 0, dy: if zoom_in { 120 } else { -120 } });
            self.key(0xE0, false);
            for m in &held {
                self.key(*m, true);
            }
        }
    }

    /// Geste du trackpad capté pendant le pilotage, rejoué en équivalent chez l'autre.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn on_captured_gesture(&mut self, g: Gesture) -> bool {
        if self.mode != Mode::Sending {
            return false;
        }
        self.flush_motion();
        let to = self.target_os();
        match g {
            Gesture::Zoom(z) => {
                self.pinch += z;
                while self.pinch.abs() >= 0.12 {
                    let zoom_in = self.pinch > 0.0;
                    self.pinch -= 0.12f64.copysign(self.pinch);
                    self.zoom_step(to, zoom_in);
                }
            }
            Gesture::Spaces(next) => {
                let arrow = if next { 0x4F } else { 0x50 };
                if to == Os::Mac {
                    self.tap_chord(&[0xE0], arrow, None);
                } else {
                    self.tap_chord(&[0xE0, 0xE3], arrow, None);
                }
            }
            Gesture::Overview => {
                if to == Os::Mac {
                    self.tap_chord(&[0xE0], 0x52, None);
                } else {
                    self.tap_chord(&[0xE3], 0x2B, None);
                }
            }
        }
        true
    }

    /// Raccourci connu de l'autre système ? Renvoie Some(avalé) s'il a été traité ici.
    fn translate_key(&mut self, b: &mut dyn Backend, hid: u16, down: bool, to: Os) -> Option<bool> {
        use crate::shortcuts::{self, Key, GUI, GUI_TAP};
        let bit = keymap::modifier_bit(hid);
        if bit != 0 {
            if down {
                self.gui_tap = bit == GUI && self.mods == GUI;
                return None;
            }
            // Fin d'un Alt+Tab maintenu : on relâche Cmd chez l'autre.
            if self.chord.as_ref().is_some_and(|c| c.hold && self.mods & c.trigger != c.trigger) {
                let c = self.chord.take().unwrap();
                for m in c.out_mods.iter().rev() {
                    self.key(*m, false);
                }
            }
            if bit == GUI && std::mem::take(&mut self.gui_tap) {
                if let Some(ch) = shortcuts::translate(Os::current(), to, 0, GUI_TAP, None) {
                    // Win/Cmd seule : d'abord la relâcher chez l'autre, puis jouer l'accord.
                    let wire = keymap::swap_ctrl_cmd(hid);
                    self.remote_mods.retain(|m| *m != wire);
                    self.key(wire, false);
                    let mods = shortcuts::mod_keys(ch.mods);
                    let k = match ch.key {
                        Some(Key::Hid(h)) => Some(h),
                        Some(Key::Char(c)) => b.hid_for_char(c),
                        None => None,
                    };
                    for m in &mods {
                        self.key(*m, true);
                    }
                    if let Some(k) = k {
                        self.key(k, true);
                        self.key(k, false);
                    }
                    for m in mods.iter().rev() {
                        self.key(*m, false);
                    }
                    return Some(true);
                }
            }
            return None;
        }
        self.gui_tap = false;
        if down {
            // Tab répété pendant Alt+Tab.
            if let Some(c) = self.chord.as_ref().filter(|c| c.hold && c.phys_key == hid) {
                let k = c.out_key;
                self.key(k, true);
                return Some(true);
            }
            let ch = shortcuts::translate(Os::current(), to, self.mods, hid, b.char_of(hid))?;
            let out_mods = shortcuts::mod_keys(ch.mods);
            let out_key = match ch.key {
                Some(Key::Hid(h)) => Some(h),
                Some(Key::Char(c)) => Some(b.hid_for_char(c)?),
                None => None,
            };
            // Les modificateurs du clavier sont relâchés chez l'autre le temps de l'accord.
            for m in self.remote_mods.clone() {
                self.key(m, false);
            }
            for m in &out_mods {
                self.key(*m, true);
            }
            match out_key {
                Some(k) => {
                    self.key(k, true);
                    let trigger = self.mods & !shortcuts::SHIFT;
                    self.chord = Some(ActiveChord { phys_key: hid, out_mods, out_key: k, hold: ch.hold, trigger });
                }
                None => {
                    for m in out_mods.iter().rev() {
                        self.key(*m, false);
                    }
                    for m in self.remote_mods.clone() {
                        self.key(m, true);
                    }
                }
            }
            Some(true)
        } else {
            let c = self.chord.as_ref().filter(|c| c.phys_key == hid)?;
            let (k, hold) = (c.out_key, c.hold);
            self.key(k, false);
            if !hold {
                let c = self.chord.take().unwrap();
                for m in c.out_mods.iter().rev() {
                    self.key(*m, false);
                }
                // On remet les modificateurs encore tenus.
                for m in self.remote_mods.clone() {
                    self.key(m, true);
                }
            }
            Some(true)
        }
    }

    // ------------------------------------------------------------ boucle d'animation

    pub fn on_tick(&mut self, b: &mut dyn Backend) {
        let now = self.now();
        let dt = (now - self.last_tick).clamp(0.0, 0.1);
        self.last_tick = now;

        if std::mem::take(&mut self.go_home) {
            config::log("raccourci : retour sur cette machine");
            self.send(Msg::Abort);
            self.stop_sending(b, None);
        }
        if std::mem::take(&mut self.panic) {
            config::log("touche panique");
            self.send(Msg::Abort);
            self.stop_sending(b, None);
        }

        let mut fx = None;
        match self.mode {
            Mode::Idle => {
                // Arrivée annoncée par l'autre ordinateur : légère déformation là où la souris
                // va apparaître (effacée si plus de nouvelles depuis 0,4 s).
                if let Some((edge, frac, p, t)) = self.approach {
                    if now - t > 0.4 {
                        self.approach = None;
                    } else {
                        let d = b.desktop();
                        let rough = point_on_edge(edge, &d, frac, 0);
                        let screen = b.screen_at(rough);
                        fx = Some((Fx::Push(p * APPROACH_STRENGTH), edge, point_on_edge(edge, &screen, frac, 0)));
                    }
                }
                let pt = b.cursor();
                let edge = self.push_edge.unwrap_or(Edge::Right);
                let ok = self.push_edge.is_some_and(|e| self.peer_at(e).is_some())
                    && b.at_outer_edge(edge, pt)
                    && self.passage_allowed(b);
                if ok {
                    self.anchor = pt;
                }
                self.pressure.window = 0.12;
                if self.pressure.tick(now, dt, ok) {
                    self.approach_sent = None;
                    self.start_sending(b);
                } else if self.pressure.progress() > 0.0 {
                    fx = Some((Fx::Push(self.pressure.progress()), edge, self.anchor));
                }
                self.announce_approach(b, now);
            }
            Mode::Receiving => {
                let pt = b.cursor();
                let ok = b.at_outer_edge(self.ret_edge(), pt);
                if ok {
                    self.anchor = pt;
                }
                self.pressure.window = crate::detect::REMOTE_PUSH_WINDOW;
                if self.pressure.tick(now, dt, ok) {
                    self.approach_sent = None;
                    self.leave_back(b);
                } else {
                    if self.pressure.progress() > 0.0 {
                        fx = Some((Fx::Push(self.pressure.progress()), self.ret_edge(), self.anchor));
                    }
                    self.announce_approach(b, now);
                }
            }
            Mode::Sending => {
                if self.pending_motion != (0, 0) {
                    self.flush_motion();
                }
                // L'ordinateur piloté pousse pour nous rendre la souris : on montre où elle revient.
                if let Some((edge, frac, p, t)) = self.approach {
                    if now - t > 0.4 {
                        self.approach = None;
                    } else {
                        fx = Some((Fx::Push(p * APPROACH_STRENGTH), edge, point_on_edge(edge, &self.home, frac, 0)));
                    }
                }
            }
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

        if fx.is_none() && self.anim.is_none() && self.pressure.progress() == 0.0 && self.approach.is_none() {
            self.ticking = false;
            b.set_ticking(false);
        }
    }

    fn start_sending(&mut self, b: &mut dyn Backend) {
        let Some(edge) = self.push_edge else { return };
        let Some(target) = self.peer_at(edge).map(|p| p.id) else { return };
        self.target = Some(target);
        self.last_target = Some(target);
        self.send_edge = edge;
        self.home = b.screen_at(self.anchor);
        self.depart_frac = frac_along(edge, &self.home, self.anchor);
        self.sent_keys = [false; 256];
        self.sent_buttons = [false; 5];
        self.pending_motion = (0, 0);
        self.last_motion = None;
        self.mods = 0;
        self.remote_mods.clear();
        self.chord = None;
        self.gui_tap = false;
        self.pressure.reset();
        // Fichiers, lien ou fenêtre glissés jusqu'ici : ils partent avec la souris.
        self.carry_drag(b, target);
        self.mode = Mode::Sending;
        b.set_capture(true);
        self.send(Msg::Enter { edge, frac: span_out(self.span_of(Some(target)), self.depart_frac) });
        self.enter_at = Some(Instant::now());
        self.enter_tries = 0;
        self.session_at = Instant::now();
        let at = self.anchor;
        self.start_anim(b, Fx::Pop, POP_SECS, edge, at);
        self.status_dirty = true;
        config::log(&format!("passage vers {} ({edge:?})", self.name_of(Some(target))));
        crate::extras::stat("switch", 1);
    }

    /// Fin du pilotage de l'autre machine ; `frac` = où le curseur revient le long du bord.
    fn stop_sending(&mut self, b: &mut dyn Backend, frac: Option<f32>) {
        if self.mode != Mode::Sending {
            return;
        }
        b.set_capture(false);
        self.mode = Mode::Idle;
        self.pending_motion = (0, 0);
        self.last_motion = None;
        self.pressure.reset();
        self.approach = None;
        let edge = self.send_edge;
        let f = frac.map(|f| span_in(self.span_of(self.target), f)).unwrap_or(self.depart_frac);
        b.warp(point_on_edge(edge, &self.home, f, ENTRY_INSET));
        let at = point_on_edge(edge, &self.home, f, 0);
        self.start_anim(b, Fx::Enter, ENTER_SECS, edge, at);
        self.status_dirty = true;
        config::log("retour sur cette machine");
    }

    /// Ce qui est tenu à la souris au moment du passage part vers `to` : fichiers glissés,
    /// lien glissé, ou fenêtre tirée par sa barre de titre (navigateur, document).
    fn carry_drag(&mut self, b: &mut dyn Backend, to: u64) {
        let files = if self.cfg.drop_files { b.dragged_files() } else { Vec::new() };
        if !files.is_empty() {
            b.cancel_drag();
            self.pending_drop = Some((to, files));
            return;
        }
        if !self.cfg.drop_links {
            return;
        }
        if let Some(url) = b.dragged_url().filter(|u| crate::proto::safe_url(u).is_some()) {
            b.cancel_drag();
            config::log("lien glissé vers l'autre machine");
            if let Some(n) = &self.net {
                n.send_to(to, Msg::OpenUrl(url));
            }
            return;
        }
        if let Some(w) = b.window_drag() {
            config::log(&format!("fenêtre tirée vers l'autre machine ({})", w.app));
            b.end_window_drag();
            self.pending_window = Some((to, w));
        }
    }

    /// Receiving : on a poussé assez fort sur le bord de retour.
    fn leave_back(&mut self, b: &mut dyn Backend) {
        if let Some(to) = self.controller {
            self.carry_drag(b, to);
        }
        let r = b.screen_at(self.anchor);
        let f = frac_along(self.ret_edge(), &r, self.anchor);
        let out = span_out(self.span_of(self.controller), f);
        self.send(Msg::Leave { frac: out });
        self.left = self.controller.map(|id| (id, out, Instant::now()));
        config::log(&format!("retour vers {}", self.name_of(self.controller)));
        self.end_receiving(b);
        // Le curseur local reste un peu en retrait, pour ne pas re-déclencher.
        b.warp(point_on_edge(self.ret_edge(), &r, f, ENTRY_INSET));
        let (edge, at) = (self.ret_edge(), self.anchor);
        self.start_anim(b, Fx::Pop, POP_SECS, edge, at);
        self.status_dirty = true;
    }

    fn end_receiving(&mut self, b: &mut dyn Backend) {
        self.release_all(b);
        b.keep_awake(self.cfg.never_sleep);
        self.mode = Mode::Idle;
        self.controller = None;
        self.pressure.reset();
        b.set_panic_hotkey(false, 0, 0);
        self.status_dirty = true;
    }

    /// « Où est ma souris ? » : 4 allers-retours rapides de gauche à droite en moins de 0,7 s
    /// font apparaître un anneau qui se resserre sur le curseur.
    fn watch_shake(&mut self, b: &mut dyn Backend, dx: i32) {
        if dx.abs() < 12 {
            return;
        }
        let sign = dx.signum() as i8;
        let now = self.now();
        if self.shake_sign != 0 && sign != self.shake_sign {
            self.shake_flips.push(now);
            self.shake_flips.retain(|t| now - t < 0.7);
            if self.shake_flips.len() >= 4 && self.anim.is_none() {
                self.shake_flips.clear();
                let at = b.cursor();
                self.start_anim(b, Fx::Locate, 0.9, Edge::Right, at);
            }
        }
        self.shake_sign = sign;
    }

    /// Raccourci « changer d'ordinateur » tapé ici, hors pilotage : on passe sur le dernier
    /// ordinateur piloté (ou le premier placé), le curseur arrivant au milieu de son bord.
    pub fn hotkey_switch(&mut self, b: &mut dyn Backend) {
        match self.mode {
            Mode::Sending => {
                self.go_home = true;
                self.tick_on(b);
            }
            Mode::Idle if self.cfg.enabled => {
                let peer = self
                    .last_target
                    .and_then(|id| self.peers.iter().find(|p| p.id == id && p.edge.is_some()))
                    .or_else(|| self.peers.iter().find(|p| p.edge.is_some()));
                let Some(edge) = peer.and_then(|p| p.edge) else { return };
                let screen = b.screen_at(b.cursor());
                self.push_edge = Some(edge);
                self.anchor = point_on_edge(edge, &screen, 0.5, 0);
                config::log("raccourci : passage sur l'autre ordinateur");
                self.start_sending(b);
            }
            _ => {}
        }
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

    /// Un ordinateur nous envoie sa souris alors qu'on ne l'est pas : un message s'est perdu.
    /// Sans ça, son curseur restait coincé chez lui (il croyait toujours nous piloter).
    fn on_stray_motion(&mut self, from: u64) {
        let m = match self.left {
            // Notre « je te rends la souris » ne lui est pas parvenu : on le redit.
            Some((id, frac, t)) if id == from && t.elapsed().as_secs_f32() < 30.0 => {
                if self.left_again.elapsed().as_secs_f32() < 0.15 || t.elapsed().as_secs_f32() < 0.15 {
                    return;
                }
                self.left_again = Instant::now();
                Msg::Leave { frac }
            }
            // Son « J'arrive » ne nous est pas parvenu : qu'il reprenne sa souris.
            _ => {
                self.strays = self.strays.saturating_add(1);
                if self.strays < 20 {
                    return;
                }
                self.strays = 0;
                Msg::Abort
            }
        };
        config::log("souris reçue sans pilotage : on le lui redit");
        #[cfg(test)]
        self.outbox.borrow_mut().push(m.clone());
        if let Some(n) = &self.net {
            n.send_to(from, m);
        }
    }

    fn release_all(&mut self, b: &mut dyn Backend) {
        self.text_keys = [false; 256];
        self.remap = [0; 256];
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
            NetEvent::Peers(list) => {
                self.peers = list;
                self.status_dirty = true;
                let present = |id: Option<u64>| id.is_some_and(|id| self.peers.iter().any(|p| p.id == id));
                match self.mode {
                    Mode::Sending if !present(self.target) => {
                        // Au cas où il nous entend encore : qu'il relâche tout.
                        self.release_remote();
                        self.send(Msg::Abort);
                        self.stop_sending(b, None);
                    }
                    Mode::Receiving if !present(self.controller) => {
                        self.send(Msg::Abort);
                        self.end_receiving(b);
                    }
                    Mode::Idle if !self.push_edge.is_some_and(|e| self.peer_at(e).is_some()) => self.pressure.reset(),
                    _ => {}
                }
            }
            NetEvent::Msg(from, m) => self.on_msg(b, from, m),
            // Appairage : traité par app::Runtime.
            NetEvent::PairRequest { .. } | NetEvent::Paired { .. } | NetEvent::PairRefused { .. } => {}
        }
    }

    fn on_msg(&mut self, b: &mut dyn Backend, from: u64, m: Msg) {
        match m {
            Msg::Enter { .. } if self.mode == Mode::Receiving && self.controller == Some(from) => {
                // « J'arrive » renvoyé (accusé perdu) : déjà piloté par lui, on ne replace pas le curseur.
                self.send(Msg::Ping);
            }
            Msg::Enter { .. } if !self.peers.iter().any(|p| p.id == from) => {
                // Ordinateur d'une autre version (ou inconnu) : il reprend sa souris.
                config::log("passage refusé : ordinateur d'une autre version de Traverse");
                if let Some(n) = &self.net {
                    n.send_to(from, Msg::Abort);
                }
            }
            Msg::Enter { edge, frac } => {
                config::log(&format!("le curseur arrive de {} (bord {edge:?}, {frac:.2})", self.name_of(Some(from))));
                if self.mode == Mode::Sending {
                    // Les deux ont poussé en même temps : on lâche le nôtre.
                    self.stop_sending(b, None);
                }
                if self.mode == Mode::Receiving && self.controller != Some(from) {
                    // Déjà piloté par un autre : il reprend sa souris.
                    self.send(Msg::Abort);
                }
                self.release_all(b);
                self.approach = None;
                self.left = None;
                self.strays = 0;
                self.controller = Some(from);
                self.session_at = Instant::now();
                b.keep_awake(true);
                // L'autre est sorti par son bord `edge` : on entre par le bord opposé.
                // On entre (et on repart) par le côté où cet ordinateur est réglé chez nous ;
                // à défaut, en face du bord par lequel il est sorti.
                self.return_edge = self.peers.iter().find(|p| p.id == from).and_then(|p| p.edge).unwrap_or(edge.opposite());
                let frac = span_in(self.span_of(Some(from)), frac);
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
                // Accusé de réception : "je suis bien piloté".
                self.send(Msg::Ping);
            }
            Msg::Leave { frac } if self.target == Some(from) => self.stop_sending(b, Some(frac)),
            Msg::Leave { .. } => {}
            Msg::Abort => match self.mode {
                Mode::Receiving if self.controller == Some(from) => self.end_receiving(b),
                Mode::Sending if self.target == Some(from) => {
                    // Touche panique tapée sur l'autre clavier : on reprend notre souris.
                    config::log("touche panique reçue de l'autre appareil");
                    self.stop_sending(b, None);
                }
                _ => {}
            },
            Msg::Approach { edge, frac, progress } => {
                // Un ordinateur connu pousse vers nous : on montre où la souris va arriver.
                if self.mode == Mode::Idle && self.peers.iter().any(|p| p.id == from) {
                    let local = self.peers.iter().find(|p| p.id == from).and_then(|p| p.edge).unwrap_or(edge.opposite());
                    self.approach = (progress > 0).then(|| (local, frac, progress as f32 / 255.0, self.now()));
                    self.tick_on(b);
                } else if self.mode == Mode::Sending && self.target == Some(from) {
                    // Il pousse pour revenir : la souris réapparaîtra sur notre bord de départ.
                    self.approach = (progress > 0).then(|| (self.send_edge, frac, progress as f32 / 255.0, self.now()));
                    self.tick_on(b);
                }
            }
            Msg::Motion { .. } if self.mode == Mode::Idle => self.on_stray_motion(from),
            _ if self.mode != Mode::Receiving || self.controller != Some(from) => {}
            Msg::Motion { dx, dy } => {
                let (dx, dy) = (dx as i32, dy as i32);
                if dx == 0 && dy == 0 {
                    return;
                }
                b.inject_motion(dx, dy);
                let push = self.ret_edge().push_amount(dx, dy);
                if push > 0 {
                    let pt = b.cursor();
                    if b.at_outer_edge(self.ret_edge(), pt) {
                        let now = self.now();
                        self.pressure.push(now, push);
                        self.anchor = pt;
                        self.tick_on(b);
                    }
                }
            }
            Msg::Button { button: 0, down: false } if self.mode == Mode::Receiving => {
                self.last_release = Some((b.cursor(), Instant::now()));
                self.held_buttons[0] = false;
                b.inject_button(0, false);
            }
            Msg::Button { button, down } => {
                if (button as usize) < 5 {
                    self.held_buttons[button as usize] = down;
                    b.inject_button(button, down);
                }
            }
            Msg::Wheel { dx, dy } => b.inject_wheel(dx as i32, dy as i32),
            Msg::Key { hid, down } => {
                let i = (hid & 0xFF) as usize;
                if !down && std::mem::take(&mut self.text_keys[i]) {
                    return;
                }
                let hid = match std::mem::take(&mut self.remap[i]) {
                    0 => hid,
                    h if !down => h,
                    _ => hid,
                };
                self.held_keys[(hid & 0xFF) as usize] = down;
                b.inject_key(hid, down);
            }
            Msg::KeyChar { hid, ch, text } => self.on_key_char(b, hid, ch, text),
            // Traités par app::Runtime::on_net.
            Msg::Clipboard(_) | Msg::Lock | Msg::Sleep | Msg::Enabled(_) | Msg::OpenUrl(_) | Msg::Introduce { .. } | Msg::Shared(_) => {}
            Msg::Ping | Msg::Forget { .. } | Msg::AudioHello { .. } | Msg::Audio { .. } | Msg::Status(_) | Msg::Theme(_) | Msg::Note { .. } | Msg::Pomodoro { .. } | Msg::Shot | Msg::Apps(_) | Msg::Launch(_) | Msg::Snippets { .. } | Msg::FolderList(_) | Msg::FolderWant(_) | Msg::FolderDelete(_) | Msg::PreviewStart | Msg::PreviewStop | Msg::LiveStart(_) | Msg::CamStart | Msg::CamStop | Msg::CamDenied(_) | Msg::Pins { .. } | Msg::Unlock | Msg::Search(_) | Msg::Found(_) | Msg::Fetch(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::PeerInfo;

    /// Un écran de 1000×800, curseur déplaçable.
    struct Fake {
        cur: (i32, i32),
        captured: bool,
        window: Option<WindowGrab>,
    }

    impl Backend for Fake {
        fn cursor(&self) -> (i32, i32) {
            self.cur
        }
        fn warp(&mut self, p: (i32, i32)) {
            self.cur = p;
        }
        fn screen_at(&self, _p: (i32, i32)) -> Rect {
            Rect { l: 0, t: 0, r: 1000, b: 800 }
        }
        fn desktop(&self) -> Rect {
            Rect { l: 0, t: 0, r: 1000, b: 800 }
        }
        fn at_outer_edge(&self, edge: Edge, (x, y): (i32, i32)) -> bool {
            match edge {
                Edge::Right => x >= 999,
                Edge::Left => x <= 0,
                Edge::Top => y <= 0,
                Edge::Bottom => y >= 799,
            }
        }
        fn input_free(&self) -> bool {
            true
        }
        fn set_capture(&mut self, on: bool) {
            self.captured = on;
        }
        fn inject_motion(&mut self, _: i32, _: i32) {}
        fn inject_button(&mut self, _: u8, _: bool) {}
        fn inject_wheel(&mut self, _: i32, _: i32) {}
        fn inject_key(&mut self, hid: u16, down: bool) {
            INJECTED.with(|l| l.borrow_mut().push(format!("{}{hid:#x}", if down { "+" } else { "-" })));
        }
        fn typed_char(&self, hid: u16, shift: bool, _alt: bool) -> Option<char> {
            crate::keymap::us_char(hid).map(|c| if shift { c.to_ascii_uppercase() } else { c })
        }
        fn inject_text(&mut self, text: &str) {
            INJECTED.with(|l| l.borrow_mut().push(format!("«{text}»")));
        }
        fn show_fx(&mut self, _: Option<(Fx, Edge, (i32, i32))>) {}
        fn set_ticking(&mut self, _: bool) {}
        fn set_panic_hotkey(&mut self, _: bool, _: u8, _: u16) {}
        fn window_drag(&mut self) -> Option<WindowGrab> {
            self.window.take()
        }
    }

    thread_local! {
        /// Ce que le Fake a tapé (« +0x4 » appui, « -0x4 » relâchement, « «@» » texte).
        static INJECTED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    fn injected() -> Vec<String> {
        INJECTED.with(|l| std::mem::take(&mut *l.borrow_mut()))
    }

    #[test]
    fn characters_follow_the_layout() {
        let mut e = Engine::new(Config::load());
        let mut b = Fake { cur: (500, 400), captured: false, window: None };
        e.on_net(&mut b, NetEvent::Peers(vec![peer(1, Edge::Left)]));
        e.on_net(&mut b, NetEvent::Msg(1, Msg::Enter { edge: Edge::Right, frac: 0.5 }));
        injected();
        let mut msg = |e: &mut Engine, m| e.on_net(&mut b, NetEvent::Msg(1, m));
        // Même caractère ici à cette position : la touche est jouée normalement.
        msg(&mut e, Msg::KeyChar { hid: 0x04, ch: 'a', text: true });
        msg(&mut e, Msg::Key { hid: 0x04, down: false });
        assert_eq!(injected(), ["+0x4", "-0x4"]);
        // Caractère placé ailleurs ici (AltGr tenu chez l'autre) : tapé en texte, Cmd levé le temps de le taper.
        msg(&mut e, Msg::Key { hid: 0xE3, down: true });
        msg(&mut e, Msg::KeyChar { hid: 0x27, ch: '@', text: true });
        msg(&mut e, Msg::Key { hid: 0x27, down: false });
        assert_eq!(injected(), ["+0xe3", "-0xe3", "«@»", "+0xe3"], "relâchement ignoré");
        // Raccourci Cmd + A venu d'un clavier où A est à la place du Q : joué avec le A d'ici.
        msg(&mut e, Msg::KeyChar { hid: 0x14, ch: 'a', text: false });
        msg(&mut e, Msg::Key { hid: 0x14, down: false });
        msg(&mut e, Msg::Key { hid: 0xE3, down: false });
        assert_eq!(injected(), ["+0x4", "-0x4", "-0xe3"]);
    }

    #[test]
    fn sender_sends_the_wanted_character() {
        let mut cfg = Config::load();
        cfg.enabled = true;
        let mut e = Engine::new(cfg);
        let mut b = Fake { cur: (500, 400), captured: false, window: None };
        e.on_net(&mut b, NetEvent::Peers(vec![peer(2, Edge::Right)]));
        e.cfg.switch_on = true;
        e.hotkey_switch(&mut b);
        assert_eq!(e.mode(), Mode::Sending);
        e.outbox.borrow_mut().clear();
        e.on_captured_key(&mut b, 0xE1, true);
        e.on_captured_key(&mut b, 0x04, true);
        assert!(e.outbox.borrow().contains(&Msg::KeyChar { hid: 0x04, ch: 'A', text: true }));
        e.on_captured_key(&mut b, 0x04, false);
        e.on_captured_key(&mut b, 0xE1, false);
        // Ctrl + lettre : raccourci, envoyé avec la lettre voulue.
        e.on_captured_key(&mut b, 0xE0, true);
        e.on_captured_key(&mut b, 0x06, true);
        assert!(e.outbox.borrow().contains(&Msg::KeyChar { hid: 0x06, ch: 'c', text: false }));
    }

    #[test]
    fn right_shift_and_overlapping_shifts_stay_active() {
        let mut cfg = Config::load();
        cfg.enabled = true;
        let mut e = Engine::new(cfg);
        let mut b = Fake { cur: (500, 400), captured: false, window: None };
        e.on_net(&mut b, NetEvent::Peers(vec![peer(2, Edge::Right)]));
        e.cfg.switch_on = true;
        e.hotkey_switch(&mut b);
        assert_eq!(e.mode(), Mode::Sending);

        e.outbox.borrow_mut().clear();
        assert!(e.on_captured_key(&mut b, keymap::HID_RSHIFT, true));
        assert!(e.on_captured_key(&mut b, 0x04, true));
        assert!(e.outbox.borrow().contains(&Msg::Key { hid: keymap::HID_RSHIFT, down: true }));
        assert!(e.outbox.borrow().contains(&Msg::KeyChar { hid: 0x04, ch: 'A', text: true }));
        e.on_captured_key(&mut b, 0x04, false);

        // Maintenir Maj gauche en plus puis relâcher Maj gauche : Maj droit reste actif.
        e.on_captured_key(&mut b, keymap::HID_LSHIFT, true);
        e.on_captured_key(&mut b, keymap::HID_LSHIFT, false);
        e.outbox.borrow_mut().clear();
        e.on_captured_key(&mut b, 0x05, true);
        assert!(e.outbox.borrow().contains(&Msg::KeyChar { hid: 0x05, ch: 'B', text: true }));
        e.on_captured_key(&mut b, 0x05, false);
        e.on_captured_key(&mut b, keymap::HID_RSHIFT, false);
        assert_eq!(e.mods, 0);
    }

    #[test]
    fn captured_motion_coalesces_bursts_and_flushes_before_click() {
        let mut cfg = Config::load();
        cfg.enabled = true;
        let mut e = Engine::new(cfg);
        let mut b = Fake { cur: (500, 400), captured: false, window: None };
        e.on_net(&mut b, NetEvent::Peers(vec![peer(2, Edge::Right)]));
        e.cfg.switch_on = true;
        e.hotkey_switch(&mut b);
        assert_eq!(e.mode(), Mode::Sending);
        e.outbox.borrow_mut().clear();

        // Premier mouvement : envoyé sans délai (front montant).
        assert!(!e.on_captured_motion(2, 3));
        assert_eq!(*e.outbox.borrow(), vec![Msg::Motion { dx: 2, dy: 3 }]);

        // Rafale immédiate (< 4 ms) : cumulée, pas encore envoyée.
        assert!(e.on_captured_motion(1, 0));
        assert!(e.on_captured_motion(3, -2));
        assert_eq!(e.outbox.borrow().len(), 1);

        // Un clic vide d'abord le mouvement en attente, dans le bon ordre.
        assert!(e.on_captured_button(0, true));
        assert_eq!(
            *e.outbox.borrow(),
            vec![
                Msg::Motion { dx: 2, dy: 3 },
                Msg::Motion { dx: 4, dy: -2 },
                Msg::Button { button: 0, down: true },
            ]
        );

        // Un mouvement différé est vidé par flush_motion().
        e.outbox.borrow_mut().clear();
        assert!(e.on_captured_motion(-5, 7));
        assert!(e.outbox.borrow().is_empty());
        e.flush_motion();
        assert_eq!(*e.outbox.borrow(), vec![Msg::Motion { dx: -5, dy: 7 }]);

        // Après l'intervalle minimal, le mouvement repart immédiatement.
        std::thread::sleep(std::time::Duration::from_millis(6));
        e.outbox.borrow_mut().clear();
        assert!(!e.on_captured_motion(8, -1));
        assert_eq!(*e.outbox.borrow(), vec![Msg::Motion { dx: 8, dy: -1 }]);
    }

    fn peer(id: u64, edge: Edge) -> PeerInfo {
        PeerInfo { id, name: format!("p{id}"), os: Os::current(), edge: Some(edge), version: 2, code: None, same_code: false }
    }

    /// Pousse contre le bord jusqu'au passage (au plus 2 s).
    fn push(e: &mut Engine, b: &mut Fake, dx: i32) {
        let t = Instant::now();
        while e.mode() == Mode::Idle && t.elapsed().as_secs_f32() < 2.0 {
            e.on_local_motion(b, dx, 0);
            e.on_tick(b);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn crosses_to_the_computer_behind_each_edge() {
        let mut cfg = Config::load();
        cfg.hold = 0.2;
        cfg.enabled = true;
        cfg.block_fullscreen = false;
        cfg.exclude.clear();
        let mut e = Engine::new(cfg);
        let mut b = Fake { cur: (999, 400), captured: false, window: None };
        e.on_net(&mut b, NetEvent::Peers(vec![peer(1, Edge::Left), peer(2, Edge::Right)]));

        push(&mut e, &mut b, 5);
        assert_eq!(e.mode(), Mode::Sending);
        assert_eq!(e.target(), Some(2), "à droite : l'ordinateur de droite");
        assert!(b.captured);

        // Il nous renvoie la souris.
        e.on_net(&mut b, NetEvent::Msg(2, Msg::Leave { frac: 0.5 }));
        assert_eq!(e.mode(), Mode::Idle);
        assert!(!b.captured);

        b.cur = (0, 300);
        push(&mut e, &mut b, -5);
        assert_eq!(e.target(), Some(1), "à gauche : l'ordinateur de gauche");

        // L'ordinateur piloté disparaît : on reprend la souris.
        e.on_net(&mut b, NetEvent::Peers(vec![peer(2, Edge::Right)]));
        assert_eq!(e.mode(), Mode::Idle);

        // Pas d'ordinateur en haut : pousser en haut ne fait rien.
        b.cur = (500, 0);
        let t = Instant::now();
        while t.elapsed().as_secs_f32() < 0.4 {
            e.on_local_motion(&mut b, 0, -5);
            e.on_tick(&mut b);
        }
        assert_eq!(e.mode(), Mode::Idle);
    }

    #[test]
    fn only_the_controller_drives_us() {
        let mut e = Engine::new(Config::load());
        let mut b = Fake { cur: (500, 400), captured: false, window: None };
        e.on_net(&mut b, NetEvent::Peers(vec![peer(1, Edge::Left), peer(2, Edge::Right)]));
        e.on_net(&mut b, NetEvent::Msg(1, Msg::Enter { edge: Edge::Right, frac: 0.5 }));
        assert_eq!(e.mode(), Mode::Receiving);
        let before = b.cur;
        // Un autre ordinateur ne peut pas nous faire lâcher.
        e.on_net(&mut b, NetEvent::Msg(2, Msg::Abort));
        assert_eq!(e.mode(), Mode::Receiving);
        e.on_net(&mut b, NetEvent::Msg(1, Msg::Abort));
        assert_eq!(e.mode(), Mode::Idle);
        let _ = before;
    }

    #[test]
    fn repeated_enter_does_not_move_cursor() {
        let mut e = Engine::new(Config::load());
        let mut b = Fake { cur: (500, 400), captured: false, window: None };
        e.on_net(&mut b, NetEvent::Peers(vec![peer(1, Edge::Left)]));
        e.on_net(&mut b, NetEvent::Msg(1, Msg::Enter { edge: Edge::Right, frac: 0.5 }));
        b.cur = (700, 300);
        // Le même « j'arrive » renvoyé ne doit pas replacer le curseur au bord.
        e.on_net(&mut b, NetEvent::Msg(1, Msg::Enter { edge: Edge::Right, frac: 0.5 }));
        assert_eq!(b.cur, (700, 300));
        assert_eq!(e.mode(), Mode::Receiving);
    }

    /// Clavier de l'autre système : touches réellement envoyées pour un geste.
    fn keys_sent(e: &Engine) -> Vec<(u16, bool)> {
        e.outbox
            .borrow()
            .iter()
            .filter_map(|m| match m {
                Msg::Key { hid, down } => Some((*hid, *down)),
                // Appui avec son caractère : compte comme un appui.
                Msg::KeyChar { hid, .. } => Some((*hid, true)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn shortcuts_are_translated_for_the_other_system() {
        let mut cfg = Config::load();
        cfg.translate_shortcuts = true;
        let mut e = Engine::new(cfg);
        let mut b = Fake { cur: (500, 400), captured: false, window: None };
        let other = if Os::current() == Os::Mac { Os::Windows } else { Os::Mac };
        e.on_net(&mut b, NetEvent::Peers(vec![PeerInfo { id: 7, name: "x".into(), os: other, edge: Some(Edge::Right), version: 2, code: None, same_code: false }]));
        e.mode = Mode::Sending;
        e.target = Some(7);
        let (alt, gui) = (0xE2u16, 0xE3u16);
        let tab = 0x2B;
        if Os::current() == Os::Windows {
            // Alt maintenu + Tab, Tab → Cmd+Tab, Tab puis Cmd relâché avec Alt.
            e.on_captured_key(&mut b, alt, true);
            e.on_captured_key(&mut b, tab, true);
            e.on_captured_key(&mut b, tab, false);
            e.on_captured_key(&mut b, tab, true);
            e.on_captured_key(&mut b, tab, false);
            e.on_captured_key(&mut b, alt, false);
            assert_eq!(
                keys_sent(&e),
                vec![(alt, true), (alt, false), (gui, true), (tab, true), (tab, false), (tab, true), (tab, false), (gui, false), (alt, false)]
            );
        } else {
            // Clavier Mac : Cmd+Tab, Tab → Alt+Tab chez Windows, Alt tenu jusqu'au relâchement de Cmd.
            e.on_captured_key(&mut b, gui, true);
            e.on_captured_key(&mut b, tab, true);
            e.on_captured_key(&mut b, tab, false);
            e.on_captured_key(&mut b, tab, true);
            e.on_captured_key(&mut b, tab, false);
            e.on_captured_key(&mut b, gui, false);
            let ctrl = 0xE0; // Cmd envoyé comme Ctrl (échange habituel)
            assert_eq!(
                keys_sent(&e),
                vec![(ctrl, true), (ctrl, false), (alt, true), (tab, true), (tab, false), (tab, true), (tab, false), (alt, false), (ctrl, false)]
            );
            // Cmd+C reste Ctrl+C.
            e.outbox.borrow_mut().clear();
            e.on_captured_key(&mut b, gui, true);
            e.on_captured_key(&mut b, 0x06, true);
            e.on_captured_key(&mut b, 0x06, false);
            e.on_captured_key(&mut b, gui, false);
            assert_eq!(keys_sent(&e), vec![(ctrl, true), (0x06, true), (0x06, false), (ctrl, false)]);
            // Cmd seule appuyée/relâchée : pas de menu Démarrer intempestif (pas de règle Mac → Windows).
            e.outbox.borrow_mut().clear();
            e.on_captured_key(&mut b, gui, true);
            e.on_captured_key(&mut b, gui, false);
            assert_eq!(keys_sent(&e), vec![(ctrl, true), (ctrl, false)]);
        }
    }

    #[test]
    fn silent_session_ends_cleanly_but_old_peers_are_spared() {
        for (version, should_end) in [(2u16, true), (1, false)] {
            let mut e = Engine::new(Config::load());
            let mut b = Fake { cur: (500, 400), captured: true, window: None };
            let mut p = peer(7, Edge::Right);
            p.version = version;
            e.on_net(&mut b, NetEvent::Peers(vec![p]));
            e.mode = Mode::Sending;
            e.target = Some(7);
            e.sent_keys[0xE1] = true; // Maj enfoncée chez l'autre
            e.session_at = Instant::now() - std::time::Duration::from_secs(6);
            e.heartbeat(&mut b);
            assert_eq!(e.mode() == Mode::Idle, should_end, "version {version}");
            if should_end {
                let out = e.outbox.borrow();
                assert!(out.contains(&Msg::Key { hid: 0xE1, down: false }), "Maj relâchée chez l'autre");
                assert!(out.contains(&Msg::Abort));
                assert!(!b.captured, "capture rendue");
            }
        }
    }

    #[test]
    fn side_change_applies_while_controlled() {
        let mut e = Engine::new(Config::load());
        let mut b = Fake { cur: (500, 400), captured: false, window: None };
        e.on_net(&mut b, NetEvent::Peers(vec![peer(1, Edge::Left)]));
        e.on_net(&mut b, NetEvent::Msg(1, Msg::Enter { edge: Edge::Right, frac: 0.5 }));
        assert_eq!(e.ret_edge(), Edge::Left);
        // Pendant qu'on est piloté, on le place à droite : le retour suit tout de suite.
        e.on_net(&mut b, NetEvent::Peers(vec![peer(1, Edge::Right)]));
        assert_eq!(e.mode(), Mode::Receiving);
        assert_eq!(e.ret_edge(), Edge::Right);
    }

    #[test]
    fn arrival_preview_shows_then_clears() {
        let mut e = Engine::new(Config::load());
        let mut b = Fake { cur: (500, 400), captured: false, window: None };
        e.on_net(&mut b, NetEvent::Peers(vec![peer(1, Edge::Left)]));
        // Il pousse vers nous : aperçu sur NOTRE bord gauche (là où il est réglé).
        e.on_net(&mut b, NetEvent::Msg(1, Msg::Approach { edge: Edge::Right, frac: 0.5, progress: 200 }));
        let (edge, _, p, _) = e.approach.expect("aperçu");
        assert_eq!(edge, Edge::Left);
        assert!(p > 0.7);
        // Il relâche : plus d'aperçu.
        e.on_net(&mut b, NetEvent::Msg(1, Msg::Approach { edge: Edge::Right, frac: 0.5, progress: 0 }));
        assert!(e.approach.is_none());
        // Un inconnu ne déclenche rien.
        e.on_net(&mut b, NetEvent::Msg(9, Msg::Approach { edge: Edge::Right, frac: 0.5, progress: 200 }));
        assert!(e.approach.is_none());
        // Il arrive vraiment : l'aperçu laisse la place à l'arrivée.
        e.on_net(&mut b, NetEvent::Msg(1, Msg::Approach { edge: Edge::Right, frac: 0.5, progress: 250 }));
        e.on_net(&mut b, NetEvent::Msg(1, Msg::Enter { edge: Edge::Right, frac: 0.5 }));
        assert!(e.approach.is_none());
        assert_eq!(e.mode(), Mode::Receiving);
    }

    #[test]
    fn pushing_announces_approach_to_the_target() {
        let mut cfg = Config::load();
        cfg.hold = 5.0;
        cfg.enabled = true;
        cfg.block_fullscreen = false;
        cfg.exclude.clear();
        let mut e = Engine::new(cfg);
        let mut b = Fake { cur: (999, 400), captured: false, window: None };
        e.on_net(&mut b, NetEvent::Peers(vec![peer(2, Edge::Right)]));
        for _ in 0..5 {
            e.on_local_motion(&mut b, 5, 0);
            e.on_tick(&mut b);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(e.approach_sent.is_some_and(|(id, p, _)| id == 2 && p > 0.0), "annonce envoyée à l'ordinateur de droite");
    }

    fn grab() -> WindowGrab {
        WindowGrab { token: 7, app: "com.google.Chrome".into(), x: 10.0, y: 10.0 }
    }

    #[test]
    fn dragged_window_goes_with_the_cursor() {
        let mut cfg = Config::load();
        cfg.hold = 0.2;
        cfg.enabled = true;
        cfg.drop_links = true;
        cfg.drop_files = true;
        cfg.block_fullscreen = false;
        cfg.exclude.clear();
        let mut e = Engine::new(cfg);
        let mut b = Fake { cur: (999, 400), captured: false, window: Some(grab()) };
        e.on_net(&mut b, NetEvent::Peers(vec![peer(2, Edge::Right)]));
        push(&mut e, &mut b, 5);
        assert_eq!(e.mode(), Mode::Sending);
        let (to, w) = e.take_window().expect("fenêtre emportée");
        assert_eq!((to, w.token), (2, 7));
    }

    #[test]
    fn window_dragged_back_goes_to_the_controller() {
        let mut cfg = Config::load();
        cfg.drop_links = true;
        cfg.drop_files = true;
        let mut e = Engine::new(cfg);
        let mut b = Fake { cur: (500, 400), captured: false, window: None };
        e.on_net(&mut b, NetEvent::Peers(vec![peer(1, Edge::Left)]));
        e.on_net(&mut b, NetEvent::Msg(1, Msg::Enter { edge: Edge::Right, frac: 0.5 }));
        assert_eq!(e.mode(), Mode::Receiving);
        b.window = Some(grab());
        e.leave_back(&mut b);
        assert_eq!(e.mode(), Mode::Idle);
        assert_eq!(e.take_window().map(|(to, _)| to), Some(1), "renvoyée à celui qui pilotait");
    }

    #[test]
    fn pushing_back_shows_the_return_on_the_controller() {
        let mut cfg = Config::load();
        cfg.hold = 0.2;
        cfg.enabled = true;
        cfg.block_fullscreen = false;
        cfg.exclude.clear();
        let mut e = Engine::new(cfg);
        let mut b = Fake { cur: (999, 400), captured: false, window: None };
        e.on_net(&mut b, NetEvent::Peers(vec![peer(2, Edge::Right)]));
        push(&mut e, &mut b, 5);
        assert_eq!(e.mode(), Mode::Sending);
        // L'ordinateur piloté pousse vers nous : aperçu sur notre bord de départ (droite).
        e.on_net(&mut b, NetEvent::Msg(2, Msg::Approach { edge: Edge::Left, frac: 0.3, progress: 180 }));
        let (edge, frac, p, _) = e.approach.expect("aperçu du retour");
        assert_eq!(edge, Edge::Right);
        assert!((frac - 0.3).abs() < 1e-6 && p > 0.6);
        // Il revient vraiment : plus d'aperçu.
        e.on_net(&mut b, NetEvent::Msg(2, Msg::Leave { frac: 0.3 }));
        assert!(e.approach.is_none());
    }

    #[test]
    fn switch_hotkey_goes_there_and_back() {
        let mut cfg = Config::load();
        cfg.enabled = true;
        cfg.switch_on = true;
        cfg.switch_mods = 3;
        cfg.switch_key = 0x4F;
        let mut e = Engine::new(cfg);
        let mut b = Fake { cur: (500, 400), captured: false, window: None };
        e.on_net(&mut b, NetEvent::Peers(vec![peer(2, Edge::Right)]));
        e.hotkey_switch(&mut b);
        assert_eq!(e.mode(), Mode::Sending, "raccourci : on part");
        assert_eq!(e.target(), Some(2));
        // Pendant le pilotage, Ctrl+Alt+→ ramène ici (et n'est pas envoyé).
        assert!(e.on_captured_key(&mut b, 0xE0, true));
        assert!(e.on_captured_key(&mut b, 0xE2, true));
        assert!(e.on_captured_key(&mut b, 0x4F, true));
        e.on_tick(&mut b);
        assert_eq!(e.mode(), Mode::Idle, "raccourci : retour");
    }

    #[test]
    fn lost_return_is_repeated() {
        let mut e = Engine::new(Config::load());
        let mut b = Fake { cur: (500, 400), captured: false, window: None };
        e.on_net(&mut b, NetEvent::Peers(vec![peer(1, Edge::Left)]));
        e.on_net(&mut b, NetEvent::Msg(1, Msg::Enter { edge: Edge::Right, frac: 0.5 }));
        e.anchor = b.cur;
        e.leave_back(&mut b);
        e.outbox.borrow_mut().clear();
        std::thread::sleep(std::time::Duration::from_millis(200));
        // Il n'a pas reçu le retour : sa souris arrive encore.
        e.on_net(&mut b, NetEvent::Msg(1, Msg::Motion { dx: -3, dy: 0 }));
        assert!(matches!(e.outbox.borrow()[..], [Msg::Leave { .. }]), "retour répété");
    }

    #[test]
    fn edge_span_maps_both_ways() {
        let s = (0.25, 0.75);
        assert_eq!(span_out(s, 0.5), 0.5);
        assert_eq!(span_out(s, 0.25), 0.0);
        assert_eq!(span_in(s, 1.0), 0.75);
        assert!((span_in(s, span_out(s, 0.4)) - 0.4).abs() < 1e-6);
        assert_eq!(crate::config::clean_span(0.9, 0.2), (0.2, 0.9));
        assert_eq!(crate::config::clean_span(0.5, 0.52), (0.5, 0.6));
    }

    #[test]
    fn shaking_the_mouse_shows_where_it_is() {
        let mut cfg = Config::load();
        cfg.locate_mouse = true;
        let mut e = Engine::new(cfg);
        let mut b = Fake { cur: (500, 400), captured: false, window: None };
        // Petits mouvements ou un seul aller-retour : rien.
        for dx in [5, -5, 5, -5, 40, -40] {
            e.on_local_motion(&mut b, dx, 0);
        }
        assert!(e.anim.is_none());
        // Plusieurs allers-retours rapides : l'anneau apparaît.
        for dx in [40, -40, 40, -40] {
            e.on_local_motion(&mut b, dx, 0);
        }
        assert!(e.anim.is_some(), "secousse : anneau");
    }
}
