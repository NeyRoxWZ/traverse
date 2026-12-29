//! Colle entre le moteur, le système, le menu, les réglages et la mise à jour.

use crate::bulk::{self, Clip, Incoming};
use crate::config::{self, Config};
use crate::ctl;
use crate::engine::{Backend, Engine, Mode};
use crate::net::{NetEvent, NetInbox};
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

/// Enfile un évènement réseau pour le fil principal en fusionnant les `Motion` consécutifs.
pub fn enqueue_net(ev: NetEvent) {
    static INBOX: NetInbox = NetInbox::new();
    if INBOX.push(ev) {
        platform::run_on_main(|| {
            for ev in INBOX.drain() {
                platform::with_rt(|rt| rt.on_net(ev));
            }
        });
    }
}

/// Démarre l'écoute des commandes des réglages (à appeler une fois, thread principal prêt).
pub fn start_control() {
    start_clipboard_sync();
    platform::with_rt(|rt| {
        let on = rt.engine.cfg.enabled;
        rt.engine.apply_awake(&mut rt.backend);
        {
            let mut st = ctl::STATUS.lock().unwrap();
            st.enabled = on;
            st.setup_done = rt.engine.cfg.setup_done;
            st.lang = rt.engine.cfg.lang.clone();
        }
        if !rt.engine.cfg.setup_done {
            // Premier lancement : la fenêtre de réglages s'ouvre sur la configuration.
            platform::open_settings();
        }
        // Mise à jour faite : on le dit.
        let now = env!("CARGO_PKG_VERSION");
        if rt.engine.cfg.last_version != now {
            let before = std::mem::replace(&mut rt.engine.cfg.last_version, now.into());
            rt.engine.cfg.save();
            if !before.is_empty() {
                let msg = crate::i18n::trf("Traverse has been updated (v{}).", &[now]);
                config::log(&format!("mis à jour {before} → {now}"));
                ctl::STATUS.lock().unwrap().update = msg.clone();
                platform::notify(&msg);
                // Ce qui a changé depuis : page « Nouveautés » des réglages.
                if crate::proto::version_code(&before).is_some_and(crate::news::write_since) {
                    platform::open_settings();
                }
            }
        }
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
/// Derniers fichiers trouvés pour un autre ordinateur : lui seul peut en demander un.
static FETCHABLE: Mutex<(u64, Vec<String>)> = Mutex::new((0, Vec::new()));
static CLIP_SEQ: AtomicU64 = AtomicU64::new(u64::MAX);
static CLIP_LAST: Mutex<Option<u64>> = Mutex::new(None);

/// Verrouillage/veille demandés par l'autre appareil : on ne lui renvoie pas l'ordre.
static REMOTE_POWER: Mutex<Option<std::time::Instant>> = Mutex::new(None);
static WAS_LOCKED: AtomicBool = AtomicBool::new(false);
/// Une fenêtre "X veut se connecter" est déjà affichée.
static ASKING: AtomicBool = AtomicBool::new(false);
/// Ordinateurs à qui on s'est présenté depuis le lancement (une fois par connexion).
static INTRODUCED: Mutex<Vec<u64>> = Mutex::new(Vec::new());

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
    platform::with_rt(|rt| bulk::set_drop_dir(&rt.engine.cfg.drop_dir));
    if let Some(Some(opener)) = platform::with_rt(|rt| rt.engine.net.as_ref().map(|n| n.bulk_opener())) {
        bulk::serve(opener, |inc| {
            #[cfg(windows)]
            if let bulk::Incoming::Camera(jpeg) = &inc {
                return crate::camera::feed(jpeg);
            }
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
                    rt.engine.heartbeat(&mut rt.backend);
                    rt.on_clipboard_poll();
                    rt.poll_lock();
                    rt.refresh_devices();
                    rt.after();
                });
            });
        })
        .ok();
}

/// Aperçu d'écran : celui qu'on regarde (et dernier « continue ») ; celui qui nous regarde.
static PREVIEW_TARGET: Mutex<Option<(u64, std::time::Instant)>> = Mutex::new(None);
static PREVIEW_FOR: Mutex<Option<(u64, std::time::Instant, u8)>> = Mutex::new(None);
/// Qualité choisie pour l'écran de l'autre : 0 aperçu simple, 1 à 3 direct.
static PREVIEW_QUALITY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// Caméra : l'ordinateur dont on se sert (et dernier « continue ») ; celui qui se sert de la nôtre.
static CAM_TARGET: Mutex<Option<(u64, std::time::Instant)>> = Mutex::new(None);
#[cfg(target_os = "macos")]
static CAM_FOR: Mutex<Option<(u64, std::time::Instant)>> = Mutex::new(None);
#[cfg(target_os = "macos")]
static CAM_RUNNING: AtomicBool = AtomicBool::new(false);
static PREVIEW_RUNNING: AtomicBool = AtomicBool::new(false);

/// Versions déjà proposées dans une fenêtre (une seule fois chacune).
static ASKED_UPDATE: Mutex<String> = Mutex::new(String::new());

/// Cherche une mise à jour. `ask` : propose de l'installer dans une fenêtre
/// (vérification automatique) ; sinon les réglages affichent la question eux-mêmes.
pub fn check_update(ask: bool) {
    {
        let mut st = ctl::STATUS.lock().unwrap();
        if st.updating {
            return;
        }
        if !ask {
            st.update = crate::i18n::tr("Searching…").into();
        }
    }
    let text = match update::check() {
        Ok(Some(tag)) => {
            ctl::STATUS.lock().unwrap().avail = tag.clone();
            let first = std::mem::replace(&mut *ASKED_UPDATE.lock().unwrap(), tag.clone()) != tag;
            if ask && first {
                platform::ask_choice(
                    crate::i18n::trf("A Traverse update is available ({}).\n\nDo you want to install it now?", &[&tag]),
                    crate::i18n::tr("Install"),
                    crate::i18n::tr("Later"),
                    |yes| {
                        if yes {
                            install_update_in_background();
                        }
                    },
                );
            }
            crate::i18n::trf("Version {} available.", &[&tag])
        }
        Ok(None) => {
            ctl::STATUS.lock().unwrap().avail.clear();
            crate::i18n::trf("Up to date (v{})", &[env!("CARGO_PKG_VERSION")])
        }
        Err(e) => crate::i18n::trf("Failed: {}", &[&e]),
    };
    config::log(&format!("mise à jour : {text}"));
    ctl::STATUS.lock().unwrap().update = text;
}

pub fn check_update_in_background() {
    std::thread::spawn(|| check_update(true));
}

/// Installe la version trouvée : les réglages affichent « Installation en cours ».
pub fn install_update_in_background() {
    let tag = {
        let mut st = ctl::STATUS.lock().unwrap();
        if st.avail.is_empty() || st.updating {
            return;
        }
        st.updating = true;
        st.update = crate::i18n::tr("Installing, please wait…").into();
        st.avail.clone()
    };
    std::thread::spawn(move || {
        if let Err(e) = update::install(&tag) {
            config::log(&format!("mise à jour impossible : {e}"));
            let mut st = ctl::STATUS.lock().unwrap();
            st.updating = false;
            st.update = crate::i18n::trf("Failed: {}", &[&e]);
        }
    });
}

/// Image de l'écran (BGRA, lignes jointives).
pub struct Frame {
    pub px: Vec<u8>,
    pub w: usize,
    pub h: usize,
}

/// Écran en direct : (largeur max, images par seconde, qualité JPEG) selon le niveau demandé.
fn live_params(q: u8) -> (usize, u64, u8) {
    match q {
        0 | 1 => (1600, 15, 75),
        2 => (1920, 30, 85),
        _ => (2560, 30, 90),
    }
}

fn preview_wanted(from: u64, q: u8) -> bool {
    PREVIEW_FOR.lock().unwrap().is_some_and(|(id, t, want)| id == from && want == q && t.elapsed() < std::time::Duration::from_secs(3))
}

fn encode_jpeg(f: &Frame, quality: u8) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(f.w * f.h / 6);
    let mut e = jpeg_encoder::Encoder::new(&mut out, quality);
    // Couleurs à demi-résolution même en haute qualité : deux fois plus rapide, net à l'œil.
    e.set_sampling_factor(jpeg_encoder::SamplingFactor::F_2_2);
    e.encode(&f.px, f.w as u16, f.h as u16, jpeg_encoder::ColorType::Bgra).ok()?;
    Some(out)
}

/// Envoie l'écran en JPEG à `from` tant qu'il redemande (une fois par seconde) la même qualité.
fn live_stream(from: u64, target: bulk::Target, q: u8) {
    let (max_w, fps, quality) = live_params(q);
    let Some(mut screen) = platform::ScreenStream::open(max_w, fps) else {
        config::log("écran en direct : capture impossible");
        return;
    };
    let mut last = (Vec::new(), std::time::Instant::now());
    bulk::stream_screen(target, || loop {
        if !preview_wanted(from, q) {
            return None;
        }
        match screen.next(std::time::Duration::from_millis(250)).ok()? {
            Some(f) => {
                let out = encode_jpeg(&f, quality)?;
                last = (out.clone(), std::time::Instant::now());
                return Some(out);
            }
            // Écran immobile : on renvoie l'image de temps en temps pour garder la connexion.
            None if !last.0.is_empty() && last.1.elapsed() > std::time::Duration::from_secs(5) => {
                last.1 = std::time::Instant::now();
                return Some(last.0.clone());
            }
            None => {}
        }
    });
}

impl<B: Backend> Runtime<B> {
    /// Demande d'écran à l'autre : en direct (fluide) ou aperçu simple, selon le choix du menu.
    fn preview_request(&self) -> Msg {
        match PREVIEW_QUALITY.load(Ordering::Relaxed) {
            0 => Msg::PreviewStart,
            q => Msg::LiveStart(q),
        }
    }

    /// Un autre ordinateur veut l'image de la caméra d'ici.
    fn camera_wanted(&mut self, from: u64) {
        let deny = |n: &Option<crate::net::Net>, why: u8| {
            if let Some(n) = n {
                n.send_to(from, Msg::CamDenied(why));
            }
        };
        #[cfg(not(target_os = "macos"))]
        deny(&self.engine.net, 3);
        #[cfg(target_os = "macos")]
        {
            let who = self.engine.peers().iter().find(|p| p.id == from).map(|p| p.name.clone()).unwrap_or_default();
            if !self.engine.cfg.cam_share {
                platform::notify(&crate::i18n::trf("{} asks for your camera. To accept: Settings › General › Share my camera.", &[&who]));
                return deny(&self.engine.net, 1);
            }
            *CAM_FOR.lock().unwrap() = Some((from, std::time::Instant::now()));
            if CAM_RUNNING.swap(true, Ordering::SeqCst) {
                return;
            }
            let Some(target) = self.engine.net.as_ref().and_then(|n| n.bulk_target(from)) else {
                CAM_RUNNING.store(false, Ordering::SeqCst);
                return;
            };
            platform::notify(&crate::i18n::trf("{} is using your camera", &[&who]));
            std::thread::spawn(move || {
                let wanted = move || CAM_FOR.lock().unwrap().is_some_and(|(id, t)| id == from && t.elapsed() < std::time::Duration::from_secs(4));
                let r = crate::camera::send(target, wanted);
                CAM_RUNNING.store(false, Ordering::SeqCst);
                if let Err(why) = r {
                    platform::run_on_main(move || {
                        platform::with_rt(|rt| {
                            if let Some(n) = &rt.engine.net {
                                n.send_to(from, Msg::CamDenied(why));
                            }
                        });
                    });
                }
            });
        }
    }

    /// Se sert de la caméra de `id` ici, ou arrête si c'est déjà le cas.
    #[cfg(windows)]
    fn toggle_camera(&mut self, id: u64) {
        let was = CAM_TARGET.lock().unwrap().take().map(|(id, _)| id);
        if let Some(old) = was {
            crate::camera::stop();
            if let Some(n) = &self.engine.net {
                n.send_to(old, Msg::CamStop);
            }
            if old == id {
                return;
            }
        }
        if !crate::camera::driver_installed() {
            let text = crate::i18n::tr("For Discord to see the Mac's camera, this PC needs OBS Studio (free). Install it once, no need to open it, then try again.");
            platform::ask_choice(text.into(), crate::i18n::tr("Open obsproject.com"), crate::i18n::tr("Cancel"), |yes| {
                if yes {
                    platform::open_url("https://obsproject.com/download");
                }
            });
            return;
        }
        *CAM_TARGET.lock().unwrap() = Some((id, std::time::Instant::now()));
        crate::camera::start(|| {
            platform::notify(crate::i18n::tr("OBS is already using its virtual camera: stop it in OBS, then try again."));
            *CAM_TARGET.lock().unwrap() = None;
        });
        if let Some(n) = &self.engine.net {
            n.send_to(id, Msg::CamStart);
        }
        platform::notify(crate::i18n::tr("Camera ready: in Discord, pick \"OBS Virtual Camera\"."));
    }

    /// À appeler après chaque évènement : répercute l'état dans le menu et les réglages.
    pub fn after(&mut self) {
        BUSY.store(self.engine.mode() != Mode::Idle, Ordering::Relaxed);
        // Menu « Autres ordinateurs » : refait quand la liste ou leurs applis changent.
        {
            static SHOWN: Mutex<(Vec<(u64, String)>, Option<u64>)> = Mutex::new((Vec::new(), None));
            let cam = CAM_TARGET.lock().unwrap().map(|(id, _)| id);
            let peers: Vec<(u64, String)> = self.engine.peers().iter().map(|p| (p.id, p.name.clone())).collect();
            let dirty = crate::extras::take_apps_dirty();
            let mut shown = SHOWN.lock().unwrap();
            if dirty || shown.0 != peers || shown.1 != cam {
                let full: Vec<(u64, String, Vec<String>)> = peers.iter().map(|(id, n)| (*id, n.clone(), crate::extras::remote_apps(*id))).collect();
                if let Some(t) = self.tray.as_mut() {
                    t.set_remote(&full, cam);
                }
                *shown = (peers, cam);
            }
        }
        // Épinglés : le menu suit le fichier (modifié ici, ou reçu d'un autre ordinateur).
        {
            static SHOWN: Mutex<Option<Vec<String>>> = Mutex::new(None);
            static CHECKED: Mutex<Option<std::time::Instant>> = Mutex::new(None);
            // after() tourne à chaque évènement : le fichier n'est relu qu'une fois par seconde.
            let due = CHECKED.lock().unwrap().is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(1));
            if due {
            *CHECKED.lock().unwrap() = Some(std::time::Instant::now());
            static PROFILES: Mutex<Option<(Vec<String>, String)>> = Mutex::new(None);
            let profiles = (crate::extras::profile_names(), crate::extras::current_profile());
            let mut shown_p = PROFILES.lock().unwrap();
            if shown_p.as_ref() != Some(&profiles) {
                if let Some(t) = self.tray.as_mut() {
                    t.set_profiles(&profiles.0, &profiles.1);
                }
                *shown_p = Some(profiles);
            }
            drop(shown_p);
            let labels: Vec<String> = crate::extras::pins().iter().map(|t| crate::extras::short_label(t)).collect();
            let mut shown = SHOWN.lock().unwrap();
            if shown.as_ref() != Some(&labels) {
                if let Some(t) = self.tray.as_mut() {
                    t.set_pins(&labels);
                }
                *shown = Some(labels);
            }
            }
        }
        if let Some(labels) = crate::extras::history_labels_if_changed() {
            if let Some(t) = self.tray.as_mut() {
                t.set_history(&labels);
            }
        }
        if let Some((to, files)) = self.engine.take_drop() {
            self.send_dropped(to, files, false);
        }
        if let Some((to, w)) = self.engine.take_window() {
            // Lecture des onglets / du document hors du fil principal, puis envoi.
            platform::handoff_window(w, move |h| {
                platform::run_on_main(move || {
                    platform::with_rt(|rt| rt.deliver_handoff(to, h));
                })
            });
        }
        if let Some((mut text, connected)) = self.engine.take_status() {
            let first_outdated = ctl::STATUS.lock().unwrap().outdated.first().cloned();
            if let Some((name, v, _)) = first_outdated {
                // Court : c'est la première ligne du menu de l'icône (le détail est dans les réglages).
                text = outdated_short(&name, crate::proto::version_code(&v).unwrap_or(1));
            }
            if crate::extras::game_on() {
                text = crate::i18n::tr("Game mode: clipboard paused").into();
            }
            if !platform::input_allowed() {
                text = crate::i18n::tr("Allow Traverse: Settings › Privacy › Accessibility").into();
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
        if matches!(ev, NetEvent::Msg(_, Msg::Motion { .. })) {
            self.engine.on_net(&mut self.backend, ev);
            return;
        }
        // Ordinateur d'une autre version : ni presse-papier, ni verrouillage, ni liens.
        if let NetEvent::Msg(from, ref m) = ev {
            let blocked = matches!(m, Msg::Clipboard(_) | Msg::Lock | Msg::Sleep | Msg::Enabled(_) | Msg::OpenUrl(_) | Msg::Shared(_));
            if blocked && self.engine.net.as_ref().is_some_and(|n| !n.compatible(from)) {
                return;
            }
        }
        match ev {
            NetEvent::PairRequest { id, name, addr, public } => {
                if ASKING.swap(true, Ordering::SeqCst) {
                    return; // une demande à la fois
                }
                // Sans réponse (fenêtre ignorée) : on accepte de nouveau des demandes plus tard.
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_secs(90));
                    ASKING.store(false, Ordering::SeqCst);
                });
                config::log(&format!("demande d'appairage de {name}"));
                let name2 = name.clone();
                platform::ask_yes_no(
                    crate::i18n::trf("“{}” wants to connect to this computer with Traverse.\n\nAccept?", &[&name]),
                    move |yes| {
                        platform::run_on_main(move || {
                            ASKING.store(false, Ordering::SeqCst);
                            platform::with_rt(|rt| rt.answer_pair(id, &name2, addr, public, yes));
                        })
                    },
                );
                return;
            }
            NetEvent::Paired { id, name, code } => {
                if crate::proto::normalize_code(&code) == crate::proto::normalize_code(&self.engine.cfg.code) {
                    // Même code que nous : déjà reconnu, rien à ajouter.
                    ctl::STATUS.lock().unwrap().pair_msg = crate::i18n::trf("Connected to {}", &[&name]);
                    return;
                }
                let edge = self.engine.cfg.add_peer(&code, &name, None);
                config::log(&format!("appairé avec {name}, placé à {edge:?}"));
                self.engine.settings_changed();
                if PAIR_ASKED.lock().unwrap().take() == Some(id) {
                    // C'est nous qui l'avons ajouté : il prend nos réglages communs.
                    if let Some(n) = &self.engine.net {
                        n.send_to(id, Msg::Shared(shared_bits(&self.engine.cfg)));
                    }
                }
                // Qu'il nous connaisse aussi, et sache où il est.
                self.introduce(id, &code, true);
                ctl::STATUS.lock().unwrap().pair_msg = crate::i18n::trf("Connected to {}", &[&name]);
                self.after();
                return;
            }
            NetEvent::Peers(ref list) => {
                // Même code que nous (anciennes versions) : on l'ajoute à "Mes ordinateurs",
                // à la place qu'il a déjà, pour pouvoir la régler.
                let own = self.engine.cfg.code.clone();
                let mut added = false;
                for p in list.iter().filter(|p| p.same_code && p.code.is_none()) {
                    if self.engine.cfg.peer_by_code(&own).is_none() {
                        let e = self.engine.cfg.add_peer(&own, &p.name, p.edge);
                        config::log(&format!("{} (même code) ajouté à mes ordinateurs, à {e:?}", p.name));
                        added = true;
                    }
                }
                if added {
                    self.engine.settings_changed();
                }
                // Nouvelle connexion : on se présente (sans changer ses réglages s'il nous connaît déjà).
                let fresh: Vec<(u64, String)> = {
                    let mut done = INTRODUCED.lock().unwrap();
                    done.retain(|id| list.iter().any(|p| p.id == *id));
                    let v: Vec<(u64, String)> =
                        list.iter().filter(|p| !done.contains(&p.id)).filter_map(|p| p.code.clone().map(|c| (p.id, c))).collect();
                    done.extend(v.iter().map(|(id, _)| *id));
                    v
                };
                for (id, code) in fresh {
                    self.introduce(id, &code, false);
                }
            }
            NetEvent::Msg(from, Msg::Introduce { edge, update, code, name }) => {
                // (Même code que nous : c'est l'ancien appairage, on le traite pareil.)
                {
                    let known = self.engine.cfg.peer_by_code(&code).cloned();
                    let mine = edge.opposite();
                    let changed = match &known {
                        None => true,
                        Some(k) => (update && k.edge != mine) || (!name.is_empty() && k.name != name),
                    };
                    if changed {
                        let place = if known.is_none() || update { Some(mine) } else { known.map(|k| k.edge) };
                        let e = self.engine.cfg.add_peer(&code, &name, place);
                        config::log(&format!("{name} ({from}) se présente : placé à {e:?}"));
                        self.engine.settings_changed();
                    }
                }
                self.after();
                return;
            }
            NetEvent::PairRefused { name } => {
                ctl::STATUS.lock().unwrap().pair_msg = crate::i18n::trf("{} declined the connection", &[&name]);
                return;
            }
            NetEvent::Msg(_, Msg::Clipboard(text)) => {
                // Ancien format (v0.3.5) : texte par UDP.
                self.on_incoming(Incoming::Clip(Clip::Text(text)));
                return;
            }
            NetEvent::Msg(_, Msg::Forget { code }) => {
                if self.engine.cfg.peer_by_code(&code).is_some() {
                    self.engine.cfg.remove_peer(&code);
                    self.engine.settings_changed();
                    config::log("l'autre ordinateur nous a oubliés : retiré de la liste");
                }
                self.after();
                return;
            }
            NetEvent::Msg(from, Msg::Status(info)) => {
                crate::extras::on_info(from, info);
                // Adresse matérielle retenue : on pourra le réveiller même éteint.
                let code = self.engine.peers().iter().find(|p| p.id == from).and_then(|p| p.code.clone());
                if let (Some(code), Some(mac)) = (code, info.mac) {
                    if crate::extras::remember_mac(&mut self.engine.cfg, &code, mac) {
                        self.engine.cfg.save();
                    }
                }
                return;
            }
            NetEvent::Msg(from, Msg::FolderList(list)) => {
                if self.engine.cfg.enabled && self.engine.cfg.shared_folder {
                    let want = crate::shared::wanted(&list);
                    if !want.is_empty() {
                        config::log(&format!("dossier partagé : {} fichier(s) à récupérer", want.len()));
                        if let Some(n) = &self.engine.net {
                            for part in crate::shared::chunks(&want, |s| s.len()) {
                                n.send_to(from, Msg::FolderWant(part));
                            }
                        }
                    }
                }
                return;
            }
            NetEvent::Msg(from, Msg::FolderWant(list)) => {
                if self.engine.cfg.enabled && self.engine.cfg.shared_folder {
                    if let Some(t) = self.engine.net.as_ref().and_then(|n| n.bulk_target(from)) {
                        for rel in list {
                            if let Some((path, mtime)) = crate::shared::file_for(&rel) {
                                let sub = rel.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
                                bulk::send_folder(t.clone(), sub, path, mtime);
                            }
                        }
                    }
                }
                return;
            }
            NetEvent::Msg(_, Msg::FolderDelete(rel)) => {
                if self.engine.cfg.enabled && self.engine.cfg.shared_folder {
                    crate::shared::delete(&rel);
                }
                return;
            }
            NetEvent::Msg(_, Msg::Pins { ts, text }) => {
                if self.engine.cfg.enabled {
                    crate::extras::on_file(crate::extras::PINS, ts, text);
                }
                return;
            }
            NetEvent::Msg(_, Msg::Snippets { ts, text }) => {
                if self.engine.cfg.enabled {
                    crate::extras::on_file(crate::extras::SNIPPETS, ts, text);
                }
                return;
            }
            NetEvent::Msg(from, req @ (Msg::PreviewStart | Msg::LiveStart(_))) => {
                if !self.engine.cfg.enabled {
                    return;
                }
                let first = PREVIEW_FOR.lock().unwrap().is_none_or(|(id, t, _)| id != from || t.elapsed() > std::time::Duration::from_secs(5));
                let q = if let Msg::LiveStart(q) = req { q.clamp(1, 3) } else { 0 };
                *PREVIEW_FOR.lock().unwrap() = Some((from, std::time::Instant::now(), q));
                if first {
                    let who = self.engine.peers().iter().find(|p| p.id == from).map(|p| p.name.clone()).unwrap_or_default();
                    platform::notify(&crate::i18n::trf("{} is viewing your screen", &[&who]));
                }
                if !PREVIEW_RUNNING.swap(true, Ordering::SeqCst) {
                    if let Some(t) = self.engine.net.as_ref().and_then(|n| n.bulk_target(from)) {
                        std::thread::spawn(move || {
                            if q > 0 {
                                live_stream(from, t, q);
                                PREVIEW_RUNNING.store(false, Ordering::SeqCst);
                                return;
                            }
                            let tmp = std::env::temp_dir().join("traverse-preview-out.png");
                            loop {
                                if !preview_wanted(from, 0) {
                                    break;
                                }
                                let t0 = std::time::Instant::now();
                                if platform::capture_preview(&tmp) {
                                    bulk::send_preview(t.clone(), &tmp);
                                }
                                std::thread::sleep(std::time::Duration::from_millis(900).saturating_sub(t0.elapsed()));
                            }
                            let _ = std::fs::remove_file(&tmp);
                            PREVIEW_RUNNING.store(false, Ordering::SeqCst);
                        });
                    } else {
                        PREVIEW_RUNNING.store(false, Ordering::SeqCst);
                    }
                }
                return;
            }
            NetEvent::Msg(from, Msg::CamStart) => {
                if self.engine.cfg.enabled {
                    self.camera_wanted(from);
                }
                return;
            }
            NetEvent::Msg(_from, Msg::CamStop) => {
                #[cfg(target_os = "macos")]
                {
                    let mut g = CAM_FOR.lock().unwrap();
                    if g.is_some_and(|(id, _)| id == _from) {
                        *g = None;
                    }
                }
                return;
            }
            NetEvent::Msg(from, Msg::CamDenied(why)) => {
                let mut g = CAM_TARGET.lock().unwrap();
                if g.is_some_and(|(id, _)| id == from) {
                    *g = None;
                    drop(g);
                    #[cfg(windows)]
                    crate::camera::stop();
                    platform::notify(crate::i18n::tr(match why {
                        1 => "Camera off: on the Mac, turn on \"Share my camera\" in Settings › General.",
                        2 => "macOS blocks the camera: on the Mac, allow Traverse in System Settings › Privacy › Camera.",
                        _ => "This computer has no usable camera.",
                    }));
                }
                return;
            }
            NetEvent::Msg(from, Msg::PreviewStop) => {
                let mut g = PREVIEW_FOR.lock().unwrap();
                if g.is_some_and(|(id, _, _)| id == from) {
                    *g = None;
                }
                return;
            }
            NetEvent::Msg(from, Msg::Shot) => {
                if !self.engine.cfg.enabled {
                    return;
                }
                let who = self.engine.peers().iter().find(|p| p.id == from).map(|p| p.name.clone()).unwrap_or_default();
                config::log(&format!("capture d'écran demandée par {who}"));
                std::thread::spawn(move || {
                    let name = format!("{} {}.png", crate::i18n::tr("Screenshot"), crate::extras::stamp());
                    let path = std::env::temp_dir().join(name);
                    if platform::capture_screen(&path) {
                        platform::run_on_main(move || {
                            platform::with_rt(|rt| rt.send_dropped(from, vec![path], false));
                        });
                    } else {
                        config::log("capture d'écran impossible");
                    }
                });
                return;
            }
            NetEvent::Msg(from, Msg::Search(q)) => {
                if !self.engine.cfg.enabled {
                    return;
                }
                config::log(&format!("recherche de fichiers demandée : « {q} »"));
                std::thread::spawn(move || {
                    let found = platform::search_files(&q);
                    *FETCHABLE.lock().unwrap() = (from, found.clone());
                    platform::run_on_main(move || {
                        platform::with_rt(|rt| {
                            if let Some(n) = &rt.engine.net {
                                n.send_to(from, Msg::Found(found));
                            }
                        });
                    });
                });
                return;
            }
            NetEvent::Msg(_, Msg::Found(list)) => {
                let mut st = ctl::STATUS.lock().unwrap();
                st.searching = false;
                st.found = list;
                return;
            }
            NetEvent::Msg(from, Msg::Fetch(path)) => {
                // Seulement un fichier qu'on vient de lui trouver.
                let ok = { FETCHABLE.lock().unwrap().clone() };
                if self.engine.cfg.enabled && ok.0 == from && ok.1.contains(&path) {
                    config::log(&format!("fichier demandé par l'autre ordinateur : {path}"));
                    self.send_dropped(from, vec![std::path::PathBuf::from(path)], false);
                }
                return;
            }
            NetEvent::Msg(from, Msg::Apps(list)) => {
                crate::extras::set_remote_apps(from, list);
                return;
            }
            NetEvent::Msg(_, Msg::Launch(app)) => {
                if self.engine.cfg.enabled {
                    config::log(&format!("ouverture demandée : {app}"));
                    std::thread::spawn(move || platform::launch_app(&app));
                }
                return;
            }
            NetEvent::Msg(_, Msg::Pomodoro { kind, secs }) => {
                crate::extras::pomodoro_set(kind, secs);
                if kind != crate::extras::POMO_STOP {
                    platform::show_clock();
                }
                if let Some(t) = self.tray.as_mut() {
                    t.set_pomodoro(&crate::extras::pomodoro_label());
                }
                return;
            }
            NetEvent::Msg(_, Msg::Note { ts, text }) => {
                if self.engine.cfg.enabled {
                    crate::extras::on_note(ts, text);
                }
                return;
            }
            NetEvent::Msg(_, Msg::Theme(dark)) => {
                if self.engine.cfg.enabled && self.engine.cfg.theme_sync {
                    crate::extras::apply_theme(dark);
                }
                return;
            }
            NetEvent::Msg(from, Msg::AudioHello { want_sound, mic_sink }) => {
                crate::audio::on_hello(from, want_sound, mic_sink);
                return;
            }
            NetEvent::Msg(_, Msg::OpenUrl(url)) => {
                if self.engine.cfg.enabled && self.engine.cfg.drop_links {
                    if let Some(u) = crate::proto::safe_url(&url) {
                        config::log("ouverture d'un lien reçu");
                        platform::open_url(u);
                    }
                }
                return;
            }
            NetEvent::Msg(_, Msg::Shared(bits)) => {
                if shared_bits(&self.engine.cfg) != bits {
                    set_shared_bits(&mut self.engine.cfg, bits);
                    self.engine.settings_changed();
                    config::log("réglages communs reçus de l'autre ordinateur");
                }
                self.after();
                return;
            }
            NetEvent::Msg(_, Msg::Enabled(on)) => {
                if self.engine.cfg.enabled != on {
                    config::log(if on { "activé depuis l'autre appareil" } else { "mis en pause depuis l'autre appareil" });
                    self.apply_enabled(on);
                }
                self.after();
                return;
            }
            NetEvent::Msg(_, Msg::Unlock) => {
                if self.engine.cfg.lock_sync && self.engine.cfg.enabled {
                    config::log("déverrouillé sur l'autre appareil → écran rallumé");
                    platform::wake_screen();
                }
                self.after();
                return;
            }
            NetEvent::Msg(_, m @ (Msg::Lock | Msg::Sleep)) => {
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
    /// Envoie notre code à l'ordinateur `id` (dont on connaît `code`) et sa place chez nous.
    fn introduce(&self, id: u64, code: &str, update: bool) {
        let Some(p) = self.engine.cfg.peer_by_code(code) else { return };
        if let Some(n) = &self.engine.net {
            n.send_to(id, Msg::Introduce { edge: p.edge, update, code: self.engine.cfg.code.clone(), name: self.engine.cfg.name.clone() });
        }
    }

    /// Réponse à "X veut se connecter".
    fn answer_pair(&mut self, _id: u64, name: &str, addr: std::net::SocketAddr, public: [u8; 32], yes: bool) {
        config::log(&format!("appairage avec {name} : {}", if yes { "accepté" } else { "refusé" }));
        if let Some(n) = &self.engine.net {
            n.answer_pair(addr, public, yes, &self.engine.cfg.code);
        }
        if yes {
            // Il nous enverra son code (Introduce) : on l'ajoutera alors à la liste.
            ctl::STATUS.lock().unwrap().pair_msg = crate::i18n::trf("Connected to {}", &[&name]);
        }
    }

    /// Liste des ordinateurs vus, pour les réglages.
    /// État unifié dans le menu de l'icône : batterie de chaque ordinateur, son, minuteur et
    /// transferts en cours. Le menu n'est retouché que si une ligne change.
    fn refresh_details(&mut self) {
        let mut lines = Vec::new();
        let here = ctl::STATUS.lock().unwrap().my_battery.clone();
        if !here.is_empty() {
            lines.push(crate::i18n::trf("Here: {}", &[&here]));
        }
        for p in self.engine.peers() {
            let bat = crate::extras::info_of(p.id).map(|i| crate::extras::battery_text(&i)).unwrap_or_default();
            if !bat.is_empty() {
                lines.push(format!("{} : {bat}", p.name));
            }
        }
        let names: Vec<(u64, String)> = self.engine.peers().iter().map(|p| (p.id, p.name.clone())).collect();
        let sound = crate::audio::status(&|id| names.iter().find(|(i, _)| *i == id).map(|(_, n)| n.clone()).unwrap_or_default());
        if !sound.is_empty() {
            lines.push(sound);
        }
        if crate::extras::pomodoro_left().is_some() {
            lines.push(crate::extras::pomodoro_label());
        }
        for x in crate::bulk::transfers().iter().filter(|x| x.state == 0) {
            let pct = (x.done * 100).checked_div(x.total).unwrap_or(0);
            let what = if x.sending { "Sending {}: {} %" } else { "Receiving {}: {} %" };
            lines.push(crate::i18n::trf(what, &[&x.name, &pct.to_string()]));
        }
        static SHOWN: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let mut shown = SHOWN.lock().unwrap();
        if *shown != lines {
            if let Some(t) = self.tray.as_mut() {
                t.set_details(&lines);
            }
            *shown = lines;
        }
    }

    /// Temps passé par ordinateur : tant que quelqu'un se sert du clavier ou de la souris
    /// d'ici, le temps compte pour l'ordinateur piloté (ou celui-ci). En étant piloté, on ne
    /// compte rien : l'ordinateur qui pilote le fait déjà.
    fn count_usage(&mut self) {
        static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
        let dt = LAST.lock().unwrap().replace(std::time::Instant::now()).map_or(0.0, |t| t.elapsed().as_secs_f64().min(5.0));
        if dt == 0.0 || platform::idle_secs() > 60.0 {
            return;
        }
        let name = match self.engine.mode() {
            Mode::Receiving => return,
            Mode::Sending => self.engine.target_name(),
            Mode::Idle => self.engine.cfg.name.clone(),
        };
        if !name.is_empty() {
            crate::extras::usage_add(&name, dt);
        }
    }

    pub fn refresh_devices(&mut self) {
        // Raccourci « changer d'ordinateur » : (ré)enregistré quand le réglage change.
        {
            static SWITCH: Mutex<Option<(bool, u8, u16)>> = Mutex::new(None);
            let c = &self.engine.cfg;
            let now = (c.switch_on && c.enabled, c.switch_mods, c.switch_key);
            let mut last = SWITCH.lock().unwrap();
            if *last != Some(now) {
                self.backend.set_switch_hotkey(now.0, now.1, now.2);
                *last = Some(now);
            }
        }
        // Caméra de l'autre en service : on redit de continuer.
        if let Some((id, last)) = CAM_TARGET.lock().unwrap().as_mut() {
            if last.elapsed() > std::time::Duration::from_secs(1) {
                *last = std::time::Instant::now();
                if let Some(n) = &self.engine.net {
                    n.send_to(*id, Msg::CamStart);
                }
            }
        }
        // Aperçu ouvert : on redit à l'autre de continuer (il s'arrête seul sinon).
        {
            let mut g = PREVIEW_TARGET.lock().unwrap();
            if let Some((id, last)) = g.as_mut() {
                if last.elapsed() > std::time::Duration::from_secs(1) {
                    *last = std::time::Instant::now();
                    if let Some(n) = &self.engine.net {
                        n.send_to(*id, self.preview_request());
                    }
                }
            }
        }
        // Mode jeu (plein écran depuis 3 s) et minuteur Pomodoro.
        {
            let was = crate::extras::game_on();
            let fs = self.engine.cfg.enabled && self.backend.foreground_fullscreen();
            if crate::extras::game_tick(fs, self.engine.cfg.game_mode) != was {
                config::log(if was { "mode jeu terminé" } else { "mode jeu : presse-papier et bulles en pause" });
                self.engine.mark_status_dirty();
            }
            if let Some(msg) = crate::extras::pomodoro_due() {
                platform::notify(msg);
                platform::play_sound(&crate::extras::pomo_sound_path(&self.engine.cfg.pomo_sound));
            }
            // Temps restant à la seconde : menu, barre des menus (Mac), réglages et pastille.
            static POMO_SHOWN: Mutex<String> = Mutex::new(String::new());
            let label = crate::extras::pomodoro_label();
            let mut shown = POMO_SHOWN.lock().unwrap();
            if *shown != label {
                let left = crate::extras::pomodoro_left();
                if let Some(t) = self.tray.as_mut() {
                    t.set_pomodoro(&label);
                    t.set_clock(left.map(|(_, s)| crate::extras::clock(s)).as_deref());
                }
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                ctl::STATUS.lock().unwrap().pomodoro = left.map(|(k, s)| (k, now + s));
                *shown = label;
            }
        }
        // Batterie, thème, adresse : toutes les 10 s ; thème changé ici : tout de suite.
        {
            static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
            let due = LAST.lock().unwrap().is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(10));
            let theme = crate::extras::theme_changed();
            if let Some(n) = self.engine.net.as_ref().filter(|_| self.engine.cfg.enabled) {
                if let Some(dark) = theme.filter(|_| self.engine.cfg.theme_sync) {
                    config::log(if dark { "thème sombre ici : envoyé aux autres" } else { "thème clair ici : envoyé aux autres" });
                    n.send_all(Msg::Theme(dark));
                }
                // Note partagée enregistrée ici : envoyée tout de suite ; un ordinateur qui
                // arrive reçoit la nôtre (il garde la plus récente).
                if let Some((ts, text)) = crate::extras::poll_note() {
                    n.send_all(Msg::Note { ts, text });
                }
                if let Some((ts, text)) = crate::extras::poll_file(crate::extras::SNIPPETS) {
                    n.send_all(Msg::Snippets { ts, text });
                }
                if let Some((ts, text)) = crate::extras::poll_file(crate::extras::PINS) {
                    n.send_all(Msg::Pins { ts, text });
                }
                // Dossier partagé : ce qui a changé ici part chez les autres (toutes les ~3 s).
                static FOLDER_AT: Mutex<Option<std::time::Instant>> = Mutex::new(None);
                let folder_due = FOLDER_AT.lock().unwrap().is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(3));
                if self.engine.cfg.shared_folder && folder_due {
                    *FOLDER_AT.lock().unwrap() = Some(std::time::Instant::now());
                    let (changed, deleted) = crate::shared::poll();
                    if !changed.is_empty() || !deleted.is_empty() {
                        config::log(&format!("dossier partagé : {} envoi(s), {} suppression(s)", changed.len(), deleted.len()));
                    }
                    for t in n.bulk_targets() {
                        for (rel, path, mtime) in &changed {
                            let sub = rel.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
                            bulk::send_folder(t.clone(), sub, path.clone(), *mtime);
                        }
                    }
                    for rel in deleted {
                        n.send_all(Msg::FolderDelete(rel));
                    }
                }
                static KNOWN: Mutex<Vec<u64>> = Mutex::new(Vec::new());
                let ids: Vec<u64> = self.engine.peers().iter().map(|p| p.id).collect();
                let newcomers: Vec<u64> = {
                    let mut k = KNOWN.lock().unwrap();
                    let fresh = ids.iter().copied().filter(|id| !k.contains(id)).collect();
                    *k = ids;
                    fresh
                };
                if !newcomers.is_empty() {
                    // Nos applis, pour qu'il puisse les ouvrir d'ici.
                    let apps: Vec<String> = platform::app_list().into_iter().map(|(n, _)| n).collect();
                    for &id in &newcomers {
                        n.send_to(id, Msg::Apps(apps.clone()));
                    }
                    if self.engine.cfg.shared_folder {
                        let list = crate::shared::listing();
                        for &id in &newcomers {
                            for part in crate::shared::chunks(&list, |(r, _, _)| r.len() + 18) {
                                n.send_to(id, Msg::FolderList(part));
                            }
                        }
                    }
                    if let Some((ts, text)) = crate::extras::current_file(crate::extras::PINS) {
                        for &id in &newcomers {
                            n.send_to(id, Msg::Pins { ts, text: text.clone() });
                        }
                    }
                    if let Some((ts, text)) = crate::extras::current_file(crate::extras::SNIPPETS) {
                        for &id in &newcomers {
                            n.send_to(id, Msg::Snippets { ts, text: text.clone() });
                        }
                    }
                    if let Some((ts, text)) = crate::extras::current_note() {
                        for id in newcomers {
                            n.send_to(id, Msg::Note { ts, text: text.clone() });
                        }
                    }
                }
                if due {
                    *LAST.lock().unwrap() = Some(std::time::Instant::now());
                    let info = crate::extras::my_info();
                    n.send_all(Msg::Status(info));
                    let mut st = ctl::STATUS.lock().unwrap();
                    st.my_battery = crate::extras::battery_text(&info);
                    st.stats = crate::extras::stats_text();
                    st.usage = crate::extras::usage_text();
                }
            }
            let online: Vec<(String, u64)> = self.engine.peers().iter().filter_map(|p| p.code.as_deref().map(|c| (crate::proto::normalize_code(c), p.id))).collect();
            let info: Vec<(String, String, bool)> = self
                .engine
                .cfg
                .peers
                .iter()
                .map(|p| {
                    let n = crate::proto::normalize_code(&p.code);
                    let id = online.iter().find(|(c, _)| *c == n).map(|(_, id)| *id);
                    let bat = id.and_then(crate::extras::info_of).map(|i| crate::extras::battery_text(&i)).unwrap_or_default();
                    let wake = id.is_none() && crate::extras::mac_for(&self.engine.cfg, &p.code).is_some();
                    (config::display_code(&p.code), bat, wake)
                })
                .collect();
            ctl::STATUS.lock().unwrap().peer_info = info;
        }
        // Son partagé : qui écoute qui (renouvelé à chaque passage, ~2,5 fois par seconde).
        {
            let cfg = &self.engine.cfg;
            let peers: Vec<u64> = self.engine.peers().iter().map(|p| p.id).collect();
            let names: Vec<(u64, String)> = self.engine.peers().iter().map(|p| (p.id, p.name.clone())).collect();
            crate::audio::set_devices(&cfg.sound_out_dev, &cfg.mic_dev, cfg.sound_mute);
            crate::audio::tick(cfg.enabled, crate::audio::Listen::parse(&cfg.sound_in), cfg.sound_share, cfg.mic_share, &peers, self.engine.target());
            let (outs, ins) = crate::audio::device_lists();
            let text = crate::audio::status(&|id| names.iter().find(|(i, _)| *i == id).map(|(_, n)| n.clone()).unwrap_or_default());
            let mut st = ctl::STATUS.lock().unwrap();
            if st.audio != text {
                st.audio = text;
            }
            st.out_devs = outs;
            st.in_devs = ins;
        }
        self.refresh_details();
        self.count_usage();
        crate::phone::set_app(self.engine.cfg.phone_app);
        let Some(n) = &self.engine.net else { return };
        // Versions différentes : on le dit (une fois par ordinateur et par version).
        static WARNED: Mutex<Vec<(u64, u16)>> = Mutex::new(Vec::new());
        let mine = crate::proto::app_version_code();
        let mut lines = Vec::new();
        let outdated = n.outdated();
        for (id, name, v) in outdated {
            let we_are_newer = v < mine;
            lines.push((name.clone(), crate::proto::version_text(v), we_are_newer));
            let first = {
                let mut warned = WARNED.lock().unwrap();
                let first = !warned.contains(&(id, v));
                if first {
                    warned.push((id, v));
                }
                first
            };
            if first {
                let msg = outdated_message(&name, v);
                config::log(&msg);
                platform::notify(&msg);
                if !we_are_newer {
                    // L'autre est plus récent : on cherche la mise à jour tout de suite.
                    check_update_in_background();
                }
            }
        }
        let changed = ctl::STATUS.lock().unwrap().outdated != lines;
        if changed {
            ctl::STATUS.lock().unwrap().outdated = lines;
        }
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
        // Mes ordinateurs (réglages), connectés ou non.
        let online: Vec<String> =
            self.engine.peers().iter().filter_map(|p| p.code.as_deref().map(crate::proto::normalize_code)).collect();
        let peers = self
            .engine
            .cfg
            .peers
            .iter()
            .map(|p| {
                let on = online.contains(&crate::proto::normalize_code(&p.code));
                let name = if p.name.is_empty() { config::display_code(&p.code) } else { p.name.clone() };
                (p.edge.name().to_string(), config::display_code(&p.code), on, name)
            })
            .collect();
        let mut st = ctl::STATUS.lock().unwrap();
        st.devices = list;
        st.peers = peers;
        drop(st);
        if changed {
            self.engine.mark_status_dirty();
        }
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
        self.engine.send_all(Msg::Enabled(on));
        self.after();
    }

    /// Cet ordinateur vient d'être déverrouillé : les autres rallument leur écran (le
    /// déverrouillage lui-même reste à faire sur chacun, le système l'impose).
    pub fn on_local_unlock(&mut self) {
        if self.engine.cfg.lock_sync && self.engine.cfg.enabled {
            config::log("déverrouillage → écrans des autres rallumés");
            self.engine.send_all(Msg::Unlock);
        }
    }

    pub fn on_local_lock(&mut self) {
        // Le clavier/la souris reviennent chacun chez soi.
        self.engine.local_panic(&mut self.backend);
        let idle = platform::idle_secs();
        if self.engine.cfg.lock_sync && self.engine.cfg.enabled && !remote_power_recent() {
            if idle < USER_ACTION_SECS {
                config::log("verrouillage → l'autre appareil aussi");
                self.engine.send_all(Msg::Lock);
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
                self.engine.send_all(Msg::Sleep);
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
            } else if !locked && WAS_LOCKED.swap(false, Ordering::Relaxed) {
                self.on_local_unlock();
            }
        }
    }

    /// Contenu reçu de l'autre appareil.
    pub fn on_incoming(&mut self, inc: Incoming) {
        match inc {
            // Déjà traitée dans le fil réseau (30 images par seconde).
            Incoming::Camera(_) => {}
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
                crate::extras::history_push(&clip);
                // Écriture (conversion d'image comprise) hors du fil principal.
                std::thread::spawn(move || {
                    platform::clipboard_write(&clip);
                    // Ce changement vient de nous : ne pas le renvoyer.
                    CLIP_SEQ.store(platform::clipboard_change_count(), Ordering::Relaxed);
                    config::log(&format!("presse-papier reçu ({what})"));
                });
            }
            Incoming::Opened(paths) => {
                if !self.engine.cfg.enabled || !self.engine.cfg.drop_files {
                    return;
                }
                config::log(&format!("{} document(s) reçu(s), ouverture", paths.len()));
                for p in paths.iter().filter(|p| p.is_file()) {
                    platform::open_path(p);
                }
            }
            Incoming::Printed(paths) => {
                if !self.engine.cfg.enabled {
                    return;
                }
                for p in paths.iter().filter(|p| p.is_file()) {
                    config::log(&format!("impression demandée par l'autre ordinateur : {}", p.display()));
                    platform::print_file(p);
                }
                let first = paths.first().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                platform::notify(&crate::i18n::trf("Printing {}…", &[&first]));
            }
            Incoming::Dropped(paths) => {
                if !self.engine.cfg.enabled || !self.engine.cfg.drop_files {
                    config::log("fichiers glissés refusés (désactivé dans les réglages)");
                    return;
                }
                if self.engine.cfg.drop_here {
                    // Déplacés dans le dossier sous le point où le fichier a été lâché (hors du
                    // fil principal : demander au Finder ou à l'Explorateur prend un moment).
                    let at = self.engine.drop_point(&self.backend);
                    std::thread::spawn(move || {
                        let paths = match platform::folder_at(at) {
                            Some(dir) if dir != bulk::downloads_dir() => crate::extras::move_into(&paths, &dir),
                            _ => paths,
                        };
                        platform::run_on_main(move || {
                            platform::with_rt(|rt| rt.announce_dropped(&paths));
                        });
                    });
                    return;
                }
                self.announce_dropped(&paths);
            }
        }
    }

    /// Fichiers glissés arrivés (et rangés) : on le dit et on les montre.
    pub fn announce_dropped(&mut self, paths: &[std::path::PathBuf]) {
        let dir = paths.first().and_then(|p| p.parent()).map(|d| d.display().to_string()).unwrap_or_default();
        config::log(&format!("{} élément(s) déposé(s) dans {dir}", paths.len()));
        let first = paths.first().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        platform::notify(&if paths.len() == 1 {
            crate::i18n::trf("Received: {}", &[&first])
        } else {
            crate::i18n::trf("{} items received", &[&paths.len().to_string()])
        });
        if let Some(p) = paths.first() {
            platform::reveal(p);
        }
    }

    /// Copie faite sur cette machine → envoi à l'autre.
    pub fn on_clipboard_poll(&mut self) {
        let seq = platform::clipboard_change_count();
        let prev = CLIP_SEQ.swap(seq, Ordering::Relaxed);
        if seq == prev || !self.engine.cfg.clipboard || !self.engine.cfg.enabled {
            return;
        }
        if crate::extras::game_on() {
            // Mode jeu : on ne partage pas ; on regardera de nouveau après.
            CLIP_SEQ.store(prev, Ordering::Relaxed);
            return;
        }
        // Lecture, conversion d'image et empreinte : hors du fil principal, qui doit rester
        // libre pour la souris et le clavier (sinon le système retire la capture).
        static READING: AtomicBool = AtomicBool::new(false);
        if READING.swap(true, Ordering::SeqCst) {
            CLIP_SEQ.store(prev, Ordering::Relaxed); // on réessaiera au prochain passage
            return;
        }
        let targets = self.engine.net.as_ref().map(|n| n.bulk_targets()).unwrap_or_default();
        std::thread::spawn(move || {
            let r = (|| {
                let clip = platform::clipboard_read()?;
                let h = clip_hash(&clip);
                {
                    let mut last = CLIP_LAST.lock().unwrap();
                    if prev == u64::MAX {
                        // Premier passage (démarrage) : on mémorise sans envoyer.
                        *last = Some(h);
                        return None;
                    }
                    if *last == Some(h) {
                        return None;
                    }
                    *last = Some(h);
                }
                crate::extras::history_push(&clip);
                let too_big = match &clip {
                    Clip::Image(b) => b.len() > bulk::CLIP_IMAGE_MAX,
                    Clip::Text(t) => t.len() > bulk::CLIP_IMAGE_MAX,
                    Clip::Files(_) => false,
                };
                if too_big {
                    config::log("presse-papier trop gros pour être partagé");
                    return None;
                }
                if !targets.is_empty() {
                    crate::extras::stat("clip", 1);
                }
                for target in targets {
                    bulk::send_clip(target, clip.clone());
                }
                Some(())
            })();
            let _ = r;
            READING.store(false, Ordering::SeqCst);
        });
    }

    /// Envoi « à la LocalSend » (menu, Envoyer vers) : à tous les ordinateurs connectés.
    pub fn send_files(&mut self, paths: Vec<std::path::PathBuf>) {
        let paths: Vec<_> = paths.into_iter().filter(|p| p.exists()).collect();
        if paths.is_empty() {
            return;
        }
        let peers: Vec<(u64, String)> = self.engine.peers().iter().map(|p| (p.id, p.name.clone())).collect();
        if peers.is_empty() {
            platform::notify(crate::i18n::tr("No computer connected"));
            return;
        }
        for (id, name) in peers {
            if let Some(t) = self.engine.net.as_ref().and_then(|n| n.bulk_target(id)) {
                config::log(&format!("envoi de {} élément(s) à {name}", paths.len()));
                platform::notify(&crate::i18n::trf("Sending {} item(s) to {}…", &[&paths.len().to_string(), &name]));
                bulk::send_drop(t, paths.clone(), false);
            }
        }
    }

    /// Fichiers à imprimer sur l'imprimante d'un autre ordinateur.
    pub fn print_on(&mut self, to: u64, paths: Vec<std::path::PathBuf>) {
        if paths.is_empty() {
            return;
        }
        match self.engine.net.as_ref().and_then(|n| n.bulk_target(to)) {
            Some(t) => {
                config::log(&format!("impression à distance : {} fichier(s)", paths.len()));
                bulk::send_print(t, paths);
            }
            None => platform::notify(crate::i18n::tr("No computer connected")),
        }
    }

    /// Fichiers glissés jusqu'au bord : envoyés à l'autre appareil.
    pub fn send_dropped(&mut self, to: u64, paths: Vec<std::path::PathBuf>, open: bool) {
        if paths.is_empty() {
            return;
        }
        match self.engine.net.as_ref().and_then(|n| n.bulk_target(to)) {
            Some(t) => {
                config::log(&format!("glisser-déposer : {} élément(s)", paths.len()));
                bulk::send_drop(t, paths, open);
            }
            None => config::log("glisser-déposer : pas d'appareil connecté"),
        }
    }

    /// Fenêtre fermée ici : ses pages et documents s'ouvrent sur l'autre ordinateur.
    pub fn deliver_handoff(&mut self, to: u64, h: crate::engine::Handoff) {
        config::log(&format!("fenêtre passée : {} page(s), {} document(s)", h.urls.len(), h.files.len()));
        if let Some(n) = self.engine.net.as_ref() {
            for u in h.urls.iter().filter(|u| crate::proto::safe_url(u).is_some()).take(30) {
                n.send_to(to, Msg::OpenUrl(u.clone()));
            }
        }
        if !h.files.is_empty() {
            self.send_dropped(to, h.files, true);
        }
    }

    /// Caractère tapé ici (hors pilotage) : raccourci texte à remplacer ?
    pub fn on_typed(&mut self, c: char) {
        if self.engine.mode() != Mode::Idle {
            return;
        }
        if let Some((erase, text)) = crate::extras::on_typed(c, &self.engine.cfg) {
            platform::type_replace(erase, text);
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
            Some(Action::SendFiles) => platform::pick_files(|paths| {
                platform::run_on_main(move || {
                    platform::with_rt(|rt| rt.send_files(paths));
                })
            }),
            Some(Action::Quit) => platform::quit(),
            Some(Action::Note) => crate::extras::open_note(),
            Some(Action::PinLatest) => {
                if !crate::extras::pin_latest() {
                    platform::notify(crate::i18n::tr("Only copied text can be pinned."));
                }
            }
            Some(Action::EditPins) => crate::extras::edit_pins(),
            Some(Action::Pinned(i)) => {
                if let Some(t) = crate::extras::pins().get(i).cloned() {
                    std::thread::spawn(move || platform::clipboard_write(&Clip::Text(t)));
                }
            }
            Some(Action::SharedFolder) => platform::open_path(&crate::shared::root()),
            Some(Action::PhoneFiles) => platform::pick_files(|files| {
                if let Some(url) = crate::phone::share(files, None) {
                    platform::show_qr(&url);
                }
            }),
            Some(Action::PhoneClip) => {
                std::thread::spawn(|| {
                    let (files, text) = match platform::clipboard_read() {
                        Some(Clip::Text(t)) => (Vec::new(), Some(t)),
                        Some(Clip::Files(f)) => (f, None),
                        Some(Clip::Image(png)) => {
                            let p = std::env::temp_dir().join(format!("{} {}.png", crate::i18n::tr("Image"), crate::extras::stamp()));
                            let _ = std::fs::write(&p, png);
                            (vec![p], None)
                        }
                        None => (Vec::new(), None),
                    };
                    match crate::phone::share(files, text) {
                        Some(url) => platform::show_qr(&url),
                        None => platform::notify(crate::i18n::tr("The clipboard is empty.")),
                    }
                });
            }
            #[cfg(windows)]
            Some(Action::Camera(id)) => self.toggle_camera(id),
            Some(Action::Preview(id, quality)) => {
                let mut target = PREVIEW_TARGET.lock().unwrap();
                if target.is_some() {
                    return; // une fenêtre d'aperçu à la fois
                }
                *target = Some((id, std::time::Instant::now()));
                drop(target);
                PREVIEW_QUALITY.store(quality, Ordering::Relaxed);
                let live = quality > 0;
                let image = std::env::temp_dir().join(if live { bulk::LIVE_FILE } else { bulk::PREVIEW_FILE });
                let _ = std::fs::remove_file(&image);
                if let Some(n) = &self.engine.net {
                    n.send_to(id, self.preview_request());
                }
                let name = self.engine.peers().iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_default();
                std::thread::spawn(move || {
                    platform::show_preview(&image, &name);
                    platform::run_on_main(move || {
                        *PREVIEW_TARGET.lock().unwrap() = None;
                        platform::with_rt(|rt| {
                            if let Some(n) = &rt.engine.net {
                                n.send_to(id, Msg::PreviewStop);
                            }
                        });
                    });
                });
            }
            Some(Action::PhoneApp) => self.on_control("phone-app-qr"),
            Some(Action::Shelf) => platform::show_shelf(),
            Some(Action::Search(id)) => {
                let name = self.engine.peers().iter().find(|p| p.id == id).map(|p| p.name.clone()).unwrap_or_default();
                ctl::STATUS.lock().unwrap().found.clear();
                platform::show_search(id, &name);
            }
            Some(Action::Profile(i)) => {
                if let Some(name) = crate::extras::profile_names().get(i).cloned() {
                    self.on_control(&format!("profile-apply={name}"));
                }
            }
            Some(Action::Print(id)) => platform::pick_files(move |paths| {
                platform::run_on_main(move || {
                    platform::with_rt(|rt| rt.print_on(id, paths));
                })
            }),
            Some(Action::Shot(id)) => {
                if let Some(n) = &self.engine.net {
                    n.send_to(id, Msg::Shot);
                    platform::notify(crate::i18n::tr("Screenshot requested: it will arrive in Downloads."));
                }
            }
            Some(Action::Launch(id, app)) => {
                if let Some(n) = &self.engine.net {
                    n.send_to(id, Msg::Launch(app));
                }
            }
            Some(a @ (Action::PomoWork | Action::PomoBreak | Action::PomoStop)) => {
                let (kind, secs) = match a {
                    Action::PomoWork => (crate::extras::POMO_WORK, self.engine.cfg.pomo_work * 60),
                    Action::PomoBreak => (crate::extras::POMO_BREAK, self.engine.cfg.pomo_break * 60),
                    _ => (crate::extras::POMO_STOP, 0),
                };
                crate::extras::pomodoro_set(kind, secs);
                if kind != crate::extras::POMO_STOP {
                    platform::show_clock();
                }
                if let Some(n) = &self.engine.net {
                    n.send_all(Msg::Pomodoro { kind, secs });
                }
                if let Some(t) = self.tray.as_mut() {
                    t.set_pomodoro(&crate::extras::pomodoro_label());
                }
            }
            Some(Action::History(i)) => {
                if let Some(clip) = crate::extras::history_get(i) {
                    std::thread::spawn(move || platform::clipboard_write(&clip));
                }
            }
            None => {}
        }
    }

    pub fn on_control(&mut self, cmd: &str) {
        match cmd {
            "reload" => {
                let id = self.engine.cfg.id;
                let enabled = self.engine.cfg.enabled;
                let peers = self.engine.cfg.peers.clone();
                let (setup, lang) = (self.engine.cfg.setup_done, self.engine.cfg.lang.clone());
                let mut cfg = Config::load();
                cfg.id = id;
                // L'interrupteur général et la liste des ordinateurs passent par des
                // commandes ("enabled=", "peer-…"), pas par le fichier.
                cfg.enabled = enabled;
                cfg.peers = peers;
                cfg.setup_done = setup;
                cfg.lang = lang;
                cfg.last_version = env!("CARGO_PKG_VERSION").into();
                bulk::set_drop_dir(&cfg.drop_dir);
                let awake_changed = cfg.never_sleep != self.engine.cfg.never_sleep;
                let shared_changed = shared_bits(&cfg) != shared_bits(&self.engine.cfg);
                self.engine.cfg = cfg;
                self.engine.settings_changed();
                if awake_changed {
                    self.engine.apply_awake(&mut self.backend);
                    config::log(if self.engine.cfg.never_sleep { "anti-veille activé" } else { "anti-veille désactivé" });
                }
                if shared_changed {
                    // Réglage commun changé ici : pareil sur chaque ordinateur connecté.
                    self.engine.send_all(Msg::Shared(shared_bits(&self.engine.cfg)));
                }
                config::log("réglages rechargés");
            }
            "update" => {
                std::thread::spawn(|| check_update(false));
            }
            "install-update" => install_update_in_background(),
            "screen-permission" => platform::request_screen_capture(),
            "install-mic" => platform::install_mic_driver(),
            "pomodoro-stop" => {
                crate::extras::pomodoro_set(crate::extras::POMO_STOP, 0);
                if let Some(n) = &self.engine.net {
                    n.send_all(Msg::Pomodoro { kind: crate::extras::POMO_STOP, secs: 0 });
                }
            }
            c if c.starts_with("play-sound=") => platform::play_sound(&crate::extras::pomo_sound_path(&c[11..])),
            "export-settings" => match crate::extras::export_settings() {
                Some(p) => {
                    platform::notify(crate::i18n::tr("Settings exported to Downloads"));
                    platform::reveal(&p);
                }
                None => platform::notify(crate::i18n::tr("Export failed")),
            },
            "import-settings" => platform::pick_files(|files| {
                let Some(f) = files.into_iter().next() else { return };
                let r = crate::extras::import_settings(&f);
                platform::run_on_main(move || {
                    match r {
                        Ok(()) => {
                            platform::with_rt(|rt| rt.on_control("reload"));
                            platform::notify(crate::i18n::tr("Settings imported: reopen the settings window to see them."));
                        }
                        Err(e) => platform::notify(&crate::i18n::trf("Import failed: {}", &[&e])),
                    }
                });
            }),
            c if c.starts_with("shelf-send=") => {
                let Some((code, path)) = c["shelf-send=".len()..].split_once('|') else { return };
                let n = crate::proto::normalize_code(code);
                let id = self.engine.peers().iter().find(|p| p.code.as_deref().map(crate::proto::normalize_code) == Some(n.clone())).map(|p| p.id);
                match id {
                    Some(id) => self.send_dropped(id, vec![std::path::PathBuf::from(path)], false),
                    None => platform::notify(crate::i18n::tr("No computer connected")),
                }
            }
            "phone-app-qr" => {
                if !self.engine.cfg.phone_app {
                    self.engine.cfg.phone_app = true;
                    self.engine.cfg.save();
                    crate::phone::set_app(true);
                }
                match crate::phone::app_url() {
                    Some(url) => platform::show_qr_app(&url),
                    None => platform::notify(crate::i18n::tr("No local network")),
                }
            }
            c if c.starts_with("search=") => {
                let Some((id, q)) = c["search=".len()..].split_once('|') else { return };
                let Ok(id) = id.parse::<u64>() else { return };
                {
                    let mut st = ctl::STATUS.lock().unwrap();
                    st.found.clear();
                    st.searching = true;
                }
                if let Some(n) = &self.engine.net {
                    n.send_to(id, Msg::Search(q.to_string()));
                }
            }
            c if c.starts_with("fetch=") => {
                let Some((id, path)) = c["fetch=".len()..].split_once('|') else { return };
                let Ok(id) = id.parse::<u64>() else { return };
                if let Some(n) = &self.engine.net {
                    n.send_to(id, Msg::Fetch(path.to_string()));
                    let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    platform::notify(&crate::i18n::trf("Getting {}…", &[&name]));
                }
            }
            c if c.starts_with("profile-apply=") => {
                let name = &c["profile-apply=".len()..];
                match crate::extras::profile_apply(name) {
                    Ok(()) => {
                        self.on_control("reload");
                        platform::notify(&crate::i18n::trf("Profile “{}” applied", &[name]));
                    }
                    Err(e) => platform::notify(&crate::i18n::trf("Couldn't apply profile: {}", &[&e])),
                }
            }
            c if c.starts_with("profile-save=") => {
                if let Ok(name) = crate::extras::profile_save(&c["profile-save=".len()..]) {
                    platform::notify(&crate::i18n::trf("Profile “{}” saved", &[&name]));
                }
            }
            c if c.starts_with("profile-delete=") => crate::extras::profile_delete(&c["profile-delete=".len()..]),
            c if c.starts_with("wake=") => {
                let code = &c[5..];
                match crate::extras::mac_for(&self.engine.cfg, code) {
                    Some(mac) => {
                        std::thread::spawn(move || crate::extras::wake(mac));
                        platform::notify(crate::i18n::tr("Wake-up signal sent"));
                    }
                    None => platform::notify(crate::i18n::tr("This computer's address is unknown: it must have been connected at least once.")),
                }
            }
            "open-settings" => platform::open_settings(),
            "quit" => platform::quit(),
            "uninstall" => platform::uninstall_self(),
            "enabled=1" | "enabled=0" => self.set_enabled(cmd.ends_with('1')),
            "setup-done" => {
                self.engine.cfg.setup_done = true;
                self.engine.settings_changed();
                ctl::STATUS.lock().unwrap().setup_done = true;
                config::log("configuration du premier lancement terminée");
            }
            "setup-again" => {
                self.engine.cfg.setup_done = false;
                self.engine.settings_changed();
                ctl::STATUS.lock().unwrap().setup_done = false;
                platform::open_settings();
            }
            _ if cmd.starts_with("lang=") => {
                let l = &cmd[5..];
                if l == "auto" || crate::i18n::is_supported(l) {
                    self.engine.cfg.lang = l.into();
                    self.engine.settings_changed();
                    ctl::STATUS.lock().unwrap().lang = l.into();
                    crate::i18n::set_lang(l);
                    if let Some(t) = self.tray.as_mut() {
                        t.relabel(self.engine.cfg.enabled, &crate::extras::pomodoro_label());
                    }
                    crate::extras::mark_apps_dirty();
                    self.engine.mark_status_dirty();
                }
            }
            _ if cmd.starts_with("send-files=") => {
                // Liste de chemins (une ligne chacun) dans un fichier temporaire.
                let list = std::path::PathBuf::from(&cmd["send-files=".len()..]);
                let paths = std::fs::read_to_string(&list).unwrap_or_default().lines().map(std::path::PathBuf::from).collect();
                let _ = std::fs::remove_file(&list);
                self.send_files(paths);
            }
            _ if cmd.starts_with("peer-add=") => {
                let code = crate::proto::normalize_code(&cmd["peer-add=".len()..]);
                ctl::STATUS.lock().unwrap().pair_msg = if code.len() != 8 {
                    crate::i18n::tr("Error: the code has 8 characters (e.g. ABCD-EFGH).").into()
                } else if code == crate::proto::normalize_code(&self.engine.cfg.code) {
                    crate::i18n::tr("Error: that's this computer's code. Type the one shown on the other computer.").into()
                } else {
                    let e = self.engine.cfg.add_peer(&code, "", None);
                    self.engine.settings_changed();
                    config::log(&format!("code ajouté à la main, placé à {e:?}"));
                    crate::i18n::tr("Code saved: connecting…").into()
                };
            }
            _ if cmd.starts_with("peer-edge=") => {
                if let Some((code, edge)) = cmd["peer-edge=".len()..].split_once('|') {
                    if let Some(edge) = crate::detect::Edge::parse(edge) {
                        self.engine.cfg.set_peer_edge(code, edge);
                        self.engine.settings_changed();
                        // Prévenir l'ordinateur concerné (et celui qui a échangé de bord).
                        let online: Vec<(u64, String)> =
                            self.engine.peers().iter().filter_map(|p| p.code.clone().map(|c| (p.id, c))).collect();
                        for (id, c) in online {
                            self.introduce(id, &c, true);
                        }
                    }
                }
            }
            _ if cmd.starts_with("peer-span=") => {
                let v: Vec<&str> = cmd["peer-span=".len()..].split('|').collect();
                if let [code, a, b] = v[..] {
                    if let (Ok(a), Ok(b)) = (a.parse::<f32>(), b.parse::<f32>()) {
                        self.engine.cfg.set_peer_span(code, a, b);
                        self.engine.cfg.save();
                    }
                }
            }
            _ if cmd.starts_with("peer-forget=") => {
                let code = &cmd["peer-forget=".len()..];
                // Qu'il nous oublie aussi (sinon il connaît encore notre code et revient).
                let n = crate::proto::normalize_code(code);
                let ids: Vec<u64> = self
                    .engine
                    .peers()
                    .iter()
                    .filter(|p| p.code.as_deref().map(crate::proto::normalize_code).as_deref() == Some(n.as_str()))
                    .map(|p| p.id)
                    .collect();
                if let Some(net) = &self.engine.net {
                    for id in ids {
                        net.send_to(id, Msg::Forget { code: self.engine.cfg.code.clone() });
                    }
                }
                self.engine.cfg.remove_peer(code);
                self.engine.settings_changed();
                config::log("ordinateur oublié");
            }
            _ if cmd.starts_with("pair-request=") => {
                let id = cmd["pair-request=".len()..].parse::<u64>().ok();
                *PAIR_ASKED.lock().unwrap() = id;
                let name = id.and_then(|id| self.engine.net.as_ref().and_then(|n| n.request_pair(id)));
                let msg = match &name {
                    Some(n) => crate::i18n::trf("Request sent to {}: accept on that computer.", &[n]),
                    None => crate::i18n::tr("Device not found: try again.").into(),
                };
                ctl::STATUS.lock().unwrap().pair_msg = msg.clone();
                if let Some(n) = name {
                    // Toujours rien au bout d'une minute : on le dit.
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_secs(60));
                        let mut st = ctl::STATUS.lock().unwrap();
                        if st.pair_msg == msg {
                            st.pair_msg = crate::i18n::trf("No answer from {}. Make sure Traverse is up to date there, then try again.", &[&n]);
                        }
                    });
                }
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

/// "Mets à jour Traverse sur X" (ou sur cet ordinateur si c'est l'autre le plus récent).
/// Version courte, pour le menu de l'icône.
fn outdated_short(name: &str, their: u16) -> String {
    if their < crate::proto::app_version_code() {
        crate::i18n::trf("Update Traverse on {}", &[name])
    } else {
        crate::i18n::tr("Update Traverse on this computer").into()
    }
}

fn outdated_message(name: &str, their: u16) -> String {
    if their < crate::proto::app_version_code() {
        crate::i18n::trf(
            "{} has an older version of Traverse ({}): update it to {} so they work together.",
            &[name, &crate::proto::version_text(their), env!("CARGO_PKG_VERSION")],
        )
    } else {
        crate::i18n::trf(
            "{} has a newer version of Traverse ({}): update this computer so they work together.",
            &[name, &crate::proto::version_text(their)],
        )
    }
}

/// Ordinateur à qui on vient de demander l'appairage (il prendra nos réglages communs).
static PAIR_ASKED: std::sync::Mutex<Option<u64>> = std::sync::Mutex::new(None);

/// Réglages communs à tous les ordinateurs connectés, en bits.
fn shared_bits(c: &Config) -> u8 {
    c.clipboard as u8 | (c.lock_sync as u8) << 1 | (c.drop_files as u8) << 2 | (c.drop_links as u8) << 3
}

fn set_shared_bits(c: &mut Config, b: u8) {
    c.clipboard = b & 1 != 0;
    c.lock_sync = b & 2 != 0;
    c.drop_files = b & 4 != 0;
    c.drop_links = b & 8 != 0;
}

#[cfg(test)]
mod live_tests {
    /// À lancer à la main (autorisation d'enregistrement de l'écran) : `cargo test ecran_reel -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn ecran_reel() {
        for q in 1..=3u8 {
            let (max_w, fps, quality) = super::live_params(q);
            let mut s = crate::platform::ScreenStream::open(max_w, fps).expect("capture");
            let (t, mut n, mut enc, mut size) = (std::time::Instant::now(), 0, 0, (0, 0, 0));
            while t.elapsed().as_secs() < 2 {
                let Some(f) = s.next(std::time::Duration::from_millis(250)).expect("flux") else { continue };
                let e = std::time::Instant::now();
                let out = super::encode_jpeg(&f, quality).unwrap();
                enc += e.elapsed().as_millis();
                n += 1;
                size = (f.w, f.h, out.len());
                std::fs::write(std::env::temp_dir().join(format!("traverse-ecran-{q}.jpg")), &out).unwrap();
            }
            assert!(n > 0);
            println!("niveau {q} : {size:?}, {n} images en 2 s, encodage {} ms", enc / n);
        }
    }
}
