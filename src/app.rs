//! Colle entre le moteur, le système, le menu, les réglages et la mise à jour.

use crate::bulk::{self, Clip, Incoming};
use crate::config::{self, Config};
use crate::ctl;
use crate::engine::{Backend, Engine, Mode};
use crate::net::NetEvent;
use crate::platform;
use crate::proto::Msg;
use crate::ui::{Action, Light, Tray};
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
    platform::with_rt(|rt| {
        let on = rt.engine.cfg.enabled;
        ctl::STATUS.lock().unwrap().enabled = on;
        if let Some(t) = rt.tray.as_mut() {
            t.set_enabled(on);
        }
    });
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

/// Verrouillage/veille demandés par l'autre appareil : on ne lui renvoie pas l'ordre.
static REMOTE_POWER: Mutex<Option<std::time::Instant>> = Mutex::new(None);
static WAS_LOCKED: AtomicBool = AtomicBool::new(false);
/// Une fenêtre "X veut se connecter" est déjà affichée.
static ASKING: AtomicBool = AtomicBool::new(false);

/// Un verrouillage/une veille n'est transmis que s'il vient de l'utilisateur (activité très
/// récente) : pas ceux déclenchés par l'inactivité, sinon le Mac qui s'éteint tout seul
/// verrouillerait le PC pendant qu'on s'en sert.
const USER_ACTION_SECS: f64 = 15.0;

fn remote_power_recent() -> bool {
    REMOTE_POWER.lock().unwrap().is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(15))
}

fn clip_hash(c: &Clip) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    c.hash(&mut h);
    h.finish()
}

/// Surveille le presse-papier (le travail se fait sur le thread principal) et écoute
/// les transferts de l'autre appareil.
pub fn start_clipboard_sync() {
    if let Some(Some(opener)) = platform::with_rt(|rt| rt.engine.net.as_ref().map(|n| n.bulk_opener())) {
        bulk::serve(opener, |inc| {
            platform::run_on_main(move || {
                platform::with_rt(|rt| rt.on_incoming(inc));
            })
        });
    }
    std::thread::Builder::new()
        .name("clipboard".into())
        .spawn(|| loop {
            std::thread::sleep(std::time::Duration::from_millis(400));
            platform::run_on_main(|| {
                platform::with_rt(|rt| {
                    rt.on_clipboard_poll();
                    rt.poll_lock();
                    rt.refresh_devices();
                });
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
        let dropped = self.engine.take_drop();
        if !dropped.is_empty() {
            self.send_dropped(dropped);
        }
        if let Some((mut text, connected)) = self.engine.take_status() {
            if !platform::input_allowed() {
                text = "Autorise Traverse : Réglages › Confidentialité › Accessibilité".into();
            }
            let light = match (connected, self.engine.mode()) {
                (false, _) => Light::Off,
                (true, Mode::Idle) if !self.engine.cfg.enabled => Light::Off,
                (true, Mode::Idle) => Light::Connected,
                (true, Mode::Sending) => Light::Sending,
                (true, Mode::Receiving) => Light::Receiving,
            };
            if let Some(t) = self.tray.as_mut() {
                t.set_status(&text, light);
            }
            let mut s = ctl::STATUS.lock().unwrap();
            s.text = text;
            s.connected = connected;
        }
    }

    pub fn on_net(&mut self, ev: NetEvent) {
        match ev {
            NetEvent::PairRequest { id, name, addr, public } => {
                if ASKING.swap(true, Ordering::SeqCst) {
                    return; // une demande à la fois
                }
                config::log(&format!("demande d'appairage de {name}"));
                let name2 = name.clone();
                platform::ask_yes_no(
                    format!("« {name} » veut se connecter à cet ordinateur avec Traverse.\n\nAccepter ?"),
                    move |yes| {
                        platform::run_on_main(move || {
                            ASKING.store(false, Ordering::SeqCst);
                            platform::with_rt(|rt| rt.answer_pair(id, &name2, addr, public, yes));
                        })
                    },
                );
                return;
            }
            NetEvent::Paired { name, code } => {
                config::log(&format!("appairé avec {name}"));
                self.engine.cfg.pair_code = config::display_code(&code);
                self.engine.settings_changed();
                ctl::STATUS.lock().unwrap().pair_msg = format!("Connecté à {name}");
                self.after();
                return;
            }
            NetEvent::PairRefused { name } => {
                ctl::STATUS.lock().unwrap().pair_msg = format!("{name} a refusé la connexion");
                return;
            }
            NetEvent::Msg(Msg::Clipboard(text)) => {
                // Ancien format (v0.3.5) : texte par UDP.
                self.on_incoming(Incoming::Clip(Clip::Text(text)));
                return;
            }
            NetEvent::Msg(Msg::OpenUrl(url)) => {
                if self.engine.cfg.enabled && self.engine.cfg.drop_links {
                    if let Some(u) = crate::proto::safe_url(&url) {
                        config::log("ouverture d'un lien reçu");
                        platform::open_url(u);
                    }
                }
                return;
            }
            NetEvent::Msg(Msg::Enabled(on)) => {
                if self.engine.cfg.enabled != on {
                    config::log(if on { "activé depuis l'autre appareil" } else { "mis en pause depuis l'autre appareil" });
                    self.apply_enabled(on);
                }
                self.after();
                return;
            }
            NetEvent::Msg(m @ (Msg::Lock | Msg::Sleep)) => {
                if self.engine.cfg.lock_sync && self.engine.cfg.enabled {
                    *REMOTE_POWER.lock().unwrap() = Some(std::time::Instant::now());
                    self.engine.local_panic(&mut self.backend);
                    if m == Msg::Lock {
                        config::log("verrouillé par l'autre appareil");
                        platform::lock_screen();
                    } else {
                        config::log("mis en veille par l'autre appareil");
                        platform::sleep_now();
                    }
                }
                self.after();
                return;
            }
            _ => {}
        }
        self.engine.on_net(&mut self.backend, ev);
        self.after();
    }

    /// Cet ordinateur vient d'être verrouillé.
    /// Réponse à "X veut se connecter".
    fn answer_pair(&mut self, _id: u64, name: &str, addr: std::net::SocketAddr, public: [u8; 32], yes: bool) {
        config::log(&format!("appairage avec {name} : {}", if yes { "accepté" } else { "refusé" }));
        if let Some(n) = &self.engine.net {
            n.answer_pair(addr, public, yes, &self.engine.cfg.code);
        }
        if yes {
            // L'autre connaît maintenant notre code : on annonce le nôtre (ancien appairage oublié).
            if !self.engine.cfg.pair_code.is_empty() {
                self.engine.cfg.pair_code.clear();
                self.engine.settings_changed();
            }
            ctl::STATUS.lock().unwrap().pair_msg = format!("Connecté à {name}");
        }
    }

    /// Liste des ordinateurs vus, pour les réglages.
    pub fn refresh_devices(&mut self) {
        let Some(n) = &self.engine.net else { return };
        let list = n
            .devices()
            .into_iter()
            .map(|d| {
                let os = match d.os {
                    crate::proto::Os::Windows => "Windows",
                    crate::proto::Os::Mac => "Mac",
                    crate::proto::Os::Linux => "Autre",
                };
                (d.id, os.to_string(), d.paired, d.name)
            })
            .collect();
        ctl::STATUS.lock().unwrap().devices = list;
    }

    /// Interrupteur général (sans prévenir l'autre appareil).
    fn apply_enabled(&mut self, on: bool) {
        self.engine.cfg.enabled = on;
        if !on {
            // Chacun reprend sa souris.
            self.engine.local_panic(&mut self.backend);
        }
        self.engine.cfg.save();
        self.engine.mark_status_dirty();
        ctl::STATUS.lock().unwrap().enabled = on;
        if let Some(t) = self.tray.as_mut() {
            t.set_enabled(on);
        }
    }

    /// Interrupteur général basculé ici : appliqué puis transmis à l'autre appareil.
    pub fn set_enabled(&mut self, on: bool) {
        if self.engine.cfg.enabled == on {
            return;
        }
        config::log(if on { "Traverse activé" } else { "Traverse en pause" });
        self.apply_enabled(on);
        self.engine.send(Msg::Enabled(on));
        self.after();
    }

    pub fn on_local_lock(&mut self) {
        // Le clavier/la souris reviennent chacun chez soi.
        self.engine.local_panic(&mut self.backend);
        let idle = platform::idle_secs();
        if self.engine.cfg.lock_sync && self.engine.cfg.enabled && !remote_power_recent() {
            if idle < USER_ACTION_SECS {
                config::log("verrouillage → l'autre appareil aussi");
                self.engine.send(Msg::Lock);
            } else {
                config::log(&format!("verrouillage automatique (inactif depuis {idle:.0} s) : non transmis"));
            }
        }
        self.after();
    }

    /// Cet ordinateur se met en veille.
    pub fn on_local_sleep(&mut self) {
        self.engine.local_panic(&mut self.backend);
        let idle = platform::idle_secs();
        if self.engine.cfg.lock_sync && self.engine.cfg.enabled && !remote_power_recent() {
            if idle < USER_ACTION_SECS {
                config::log("veille → l'autre appareil aussi");
                self.engine.send(Msg::Sleep);
            } else {
                config::log(&format!("veille automatique (inactif depuis {idle:.0} s) : non transmise"));
            }
        }
        self.after();
    }

    /// Verrouillage détecté par sondage (Mac) : appelé régulièrement.
    pub fn poll_lock(&mut self) {
        static STARTED: AtomicBool = AtomicBool::new(false);
        if let Some(locked) = platform::screen_locked() {
            if !STARTED.swap(true, Ordering::Relaxed) {
                // Premier passage : état de départ, rien à transmettre.
                WAS_LOCKED.store(locked, Ordering::Relaxed);
                return;
            }
            if locked && !WAS_LOCKED.swap(true, Ordering::Relaxed) {
                self.on_local_lock();
            } else if !locked {
                WAS_LOCKED.store(false, Ordering::Relaxed);
            }
        }
    }

    /// Contenu reçu de l'autre appareil.
    pub fn on_incoming(&mut self, inc: Incoming) {
        match inc {
            Incoming::Clip(clip) => {
                if !self.engine.cfg.clipboard || !self.engine.cfg.enabled {
                    return;
                }
                let what = match &clip {
                    Clip::Text(t) => format!("texte, {} caractères", t.chars().count()),
                    Clip::Image(b) => format!("image, {} Ko", b.len() >> 10),
                    Clip::Files(f) => format!("{} fichier(s)", f.len()),
                };
                *CLIP_LAST.lock().unwrap() = Some(clip_hash(&clip));
                platform::clipboard_write(&clip);
                // Ce changement vient de nous : ne pas le renvoyer.
                CLIP_SEQ.store(platform::clipboard_change_count(), Ordering::Relaxed);
                config::log(&format!("presse-papier reçu ({what})"));
            }
            Incoming::Dropped(paths) => {
                if !self.engine.cfg.enabled || !self.engine.cfg.drop_files {
                    config::log("fichiers glissés refusés (désactivé dans les réglages)");
                    return;
                }
                config::log(&format!("{} élément(s) déposé(s) dans Téléchargements", paths.len()));
                if let Some(p) = paths.first() {
                    platform::reveal(p);
                }
            }
        }
    }

    /// Copie faite sur cette machine → envoi à l'autre.
    pub fn on_clipboard_poll(&mut self) {
        let seq = platform::clipboard_change_count();
        let prev = CLIP_SEQ.swap(seq, Ordering::Relaxed);
        if seq == prev || !self.engine.cfg.clipboard || !self.engine.cfg.enabled {
            return;
        }
        let Some(clip) = platform::clipboard_read() else { return };
        let h = clip_hash(&clip);
        {
            let mut last = CLIP_LAST.lock().unwrap();
            if prev == u64::MAX {
                // Premier passage (démarrage) : on mémorise sans envoyer.
                *last = Some(h);
                return;
            }
            if *last == Some(h) {
                return;
            }
            *last = Some(h);
        }
        if let Clip::Image(b) = &clip {
            if b.len() > bulk::CLIP_IMAGE_MAX {
                config::log("image copiée trop grosse pour être partagée");
                return;
            }
        }
        let Some(target) = self.engine.net.as_ref().and_then(|n| n.bulk_target()) else { return };
        bulk::send_clip(target, clip);
    }

    /// Fichiers glissés jusqu'au bord : envoyés à l'autre appareil.
    pub fn send_dropped(&mut self, paths: Vec<std::path::PathBuf>) {
        if paths.is_empty() {
            return;
        }
        match self.engine.net.as_ref().and_then(|n| n.bulk_target()) {
            Some(t) => {
                config::log(&format!("glisser-déposer : {} élément(s)", paths.len()));
                bulk::send_drop(t, paths);
            }
            None => config::log("glisser-déposer : pas d'appareil connecté"),
        }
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
            Some(Action::Toggle) => {
                let on = !self.engine.cfg.enabled;
                self.set_enabled(on);
            }
            Some(Action::Quit) => platform::quit(),
            None => {}
        }
    }

    pub fn on_control(&mut self, cmd: &str) {
        match cmd {
            "reload" => {
                let id = self.engine.cfg.id;
                let enabled = self.engine.cfg.enabled;
                let mut cfg = Config::load();
                cfg.id = id;
                // L'interrupteur général passe par "enabled=0|1", pas par le fichier.
                cfg.enabled = enabled;
                self.engine.cfg = cfg;
                self.engine.settings_changed();
                config::log("réglages rechargés");
            }
            "update" => check_update_in_background(),
            "screen-permission" => platform::request_screen_capture(),
            "open-settings" => platform::open_settings(),
            "quit" => platform::quit(),
            "enabled=1" | "enabled=0" => self.set_enabled(cmd.ends_with('1')),
            _ if cmd.starts_with("pair-request=") => {
                let id = cmd["pair-request=".len()..].parse::<u64>().ok();
                let name = id.and_then(|id| self.engine.net.as_ref().and_then(|n| n.request_pair(id)));
                ctl::STATUS.lock().unwrap().pair_msg = match name {
                    Some(n) => format!("Demande envoyée à {n} : accepte sur cet ordinateur-là."),
                    None => "Appareil introuvable : réessaie.".into(),
                };
            }
            "autostart=1" | "autostart=0" => {
                platform::set_autostart(cmd.ends_with('1'));
                ctl::STATUS.lock().unwrap().autostart = platform::autostart_enabled();
            }
            _ => {}
        }
        self.after();
    }
}
