//! Icône dans la barre des tâches (Windows) / barre de menu (Mac) : état, Réglages…, Quitter.

use tray_icon::menu::{Menu, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

/// État affiché par l'icône.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Light {
    /// Aucun appareil appairé connecté.
    Off,
    /// Connecté, chacun sur sa machine.
    Connected,
    /// Notre souris/clavier pilotent l'autre machine.
    Sending,
    /// Cette machine est pilotée par l'autre.
    Receiving,
}

#[derive(Clone)]
pub enum Action {
    Toggle,
    SendFiles,
    Settings,
    Quit,
    Note,
    /// Élément n° i de l'historique du presse-papier.
    History(usize),
    PinLatest,
    /// Texte épinglé n° i.
    Pinned(usize),
    EditPins,
    PomoWork,
    PomoBreak,
    PomoStop,
    SharedFolder,
    PhoneFiles,
    PhoneClip,
    /// Capture d'écran de cet ordinateur.
    Shot(u64),
    /// Voir l'écran de cet ordinateur (petite fenêtre).
    /// Écran de l'autre : 0 aperçu simple, 1 léger, 2 normal, 3 haute qualité.
    Preview(u64, u8),
    /// Se servir de sa caméra ici, ou arrêter.
    #[cfg(windows)]
    Camera(u64),
    /// Choisir des fichiers à imprimer sur cet ordinateur.
    Print(u64),
    /// Appliquer ce profil (rang dans la liste).
    Profile(usize),
    /// Chercher un fichier sur cet ordinateur.
    Search(u64),
    /// QR code de l'appli du téléphone.
    PhoneApp,
    /// Ouvrir l'étagère.
    Shelf,
    /// Ouvrir cette appli sur cet ordinateur.
    Launch(u64, String),
}

pub struct Tray {
    icon: TrayIcon,
    menu: Menu,
    status: MenuItem,
    details: Vec<MenuItem>,
    toggle: MenuItem,
    note: MenuItem,
    history: Submenu,
    history_items: Vec<MenuItem>,
    pin_latest: MenuItem,
    pins: Submenu,
    pins_items: Vec<MenuItem>,
    pins_edit: MenuItem,
    profiles: Submenu,
    profile_items: Vec<MenuItem>,
    profiles_manage: MenuItem,
    pomo: Submenu,
    pomo_status: MenuItem,
    pomo_work: MenuItem,
    pomo_break: MenuItem,
    pomo_stop: MenuItem,
    remote: Submenu,
    phone_files: MenuItem,
    phone_app: MenuItem,
    shelf: MenuItem,
    shared: MenuItem,
    phone_clip: MenuItem,
    remote_items: Vec<(MenuId, Action)>,
    remote_subs: Vec<Submenu>,
    remote_plain: Vec<MenuItem>,
    send: MenuItem,
    settings: MenuItem,
    quit: MenuItem,
    light: Option<Light>,
}

/// Le menu prend la largeur de sa plus longue ligne : on garde les lignes d'état courtes.
fn short(text: &str) -> String {
    const MAX: usize = 46;
    if text.chars().count() > MAX {
        text.chars().take(MAX - 1).collect::<String>().trim_end().to_string() + "…"
    } else {
        text.to_string()
    }
}

/// Logo unicolore 32×32 (noir + transparence), recoloré à la volée.
const TRAY_MASK: &[u8] = include_bytes!("../assets/tray-32.rgba");

/// Icône d'appli 64×64 (carré blanc arrondi + logo), pour les fenêtres.
#[allow(dead_code)]
pub const APP_ICON_64: &[u8] = include_bytes!("../assets/app-64.rgba");

fn tinted(rgb: (u8, u8, u8), alpha: f32) -> Vec<u8> {
    TRAY_MASK
        .chunks_exact(4)
        .flat_map(|p| [rgb.0, rgb.1, rgb.2, (p[3] as f32 * alpha) as u8])
        .collect()
}

const GREEN: (u8, u8, u8) = (48, 209, 88);
const ORANGE: (u8, u8, u8) = (255, 159, 10);

/// Pastille ronde (bas à droite) : la machine où se trouvent la souris et le clavier.
fn with_badge(mut px: Vec<u8>, rgb: (u8, u8, u8)) -> Vec<u8> {
    let (cx, cy, r) = (25.0f32, 25.0f32, 6.5f32);
    for y in 0..32 {
        for x in 0..32 {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let i = (y * 32 + x) * 4;
            if d <= r + 2.0 {
                // Anneau transparent autour de la pastille pour la détacher du logo.
                px[i + 3] = 0;
            }
            if d <= r {
                let a = ((r - d + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
                px[i..i + 4].copy_from_slice(&[rgb.0, rgb.1, rgb.2, a]);
            }
        }
    }
    px
}

/// Icône + "template" (Mac : noir et blanc automatique).
fn make_icon(light: Light) -> (Icon, bool) {
    let mac = cfg!(target_os = "macos");
    let (px, template) = match light {
        Light::Off if mac => (tinted((0, 0, 0), 0.45), true),
        Light::Connected if mac => (tinted((0, 0, 0), 1.0), true),
        Light::Off => (tinted((150, 150, 155), 1.0), false),
        Light::Connected => (tinted((10, 132, 255), 1.0), false),
        // Sur Mac, une icône en couleur ne peut pas être "template" : logo gris foncé + pastille.
        Light::Sending => (with_badge(tinted(if mac { (140, 140, 145) } else { (10, 132, 255) }, 1.0), GREEN), false),
        Light::Receiving => (with_badge(tinted(if mac { (140, 140, 145) } else { (10, 132, 255) }, 1.0), ORANGE), false),
    };
    (Icon::from_rgba(px, 32, 32).expect("icône"), template)
}

impl Tray {
    pub fn new() -> Result<Tray, String> {
        let status = MenuItem::new(crate::i18n::tr("Recherche d'un appareil…"), false, None);
        let toggle = MenuItem::new(crate::i18n::tr("Mettre en pause"), true, None);
        let send = MenuItem::new(crate::i18n::tr("Envoyer des fichiers…"), true, None);
        let note = MenuItem::new(crate::i18n::tr("Note partagée…"), true, None);
        let history = Submenu::new(crate::i18n::tr("Presse-papier récent"), false);
        let pin_latest = MenuItem::new(crate::i18n::tr("Épingler la dernière copie"), true, None);
        history.append_items(&[&pin_latest, &PredefinedMenuItem::separator()]).map_err(|e| e.to_string())?;
        let pins = Submenu::new(crate::i18n::tr("Épinglés"), true);
        let pins_edit = MenuItem::new(crate::i18n::tr("Modifier la liste…"), true, None);
        pins.append_items(&[&PredefinedMenuItem::separator(), &pins_edit]).map_err(|e| e.to_string())?;
        let profiles = Submenu::new(crate::i18n::tr("Profils"), true);
        let profiles_manage = MenuItem::new(crate::i18n::tr("Gérer les profils…"), true, None);
        profiles.append_items(&[&PredefinedMenuItem::separator(), &profiles_manage]).map_err(|e| e.to_string())?;
        let pomo = Submenu::new(crate::i18n::tr("Pomodoro"), true);
        let pomo_status = MenuItem::new(crate::i18n::tr("Minuteur arrêté"), false, None);
        let pomo_work = MenuItem::new(crate::i18n::tr("Concentration (25 min)"), true, None);
        let pomo_break = MenuItem::new(crate::i18n::tr("Pause (5 min)"), true, None);
        let pomo_stop = MenuItem::new(crate::i18n::tr("Arrêter"), false, None);
        pomo.append_items(&[&pomo_status, &PredefinedMenuItem::separator(), &pomo_work, &pomo_break, &pomo_stop]).map_err(|e| e.to_string())?;
        let remote = Submenu::new(crate::i18n::tr("Autres ordinateurs"), false);
        let shared = MenuItem::new(crate::i18n::tr("Dossier partagé"), true, None);
        let shelf = MenuItem::new(crate::i18n::tr("Étagère"), true, None);
        let phone = Submenu::new(crate::i18n::tr("Envoyer au téléphone"), true);
        let phone_files = MenuItem::new(crate::i18n::tr("Des fichiers…"), true, None);
        let phone_clip = MenuItem::new(crate::i18n::tr("Le presse-papier"), true, None);
        let phone_app = MenuItem::new(crate::i18n::tr("Appli du téléphone…"), true, None);
        phone.append_items(&[&phone_files, &phone_clip, &PredefinedMenuItem::separator(), &phone_app]).map_err(|e| e.to_string())?;
        let settings = MenuItem::new(crate::i18n::tr("Réglages…"), true, None);
        let quit = MenuItem::new(crate::i18n::tr("Quitter Traverse"), true, None);
        let menu = Menu::new();
        menu.append_items(&[&status, &PredefinedMenuItem::separator(), &send, &phone, &shared, &shelf, &remote, &history, &pins, &note, &pomo, &profiles, &PredefinedMenuItem::separator(), &toggle, &settings, &quit])
            .map_err(|e| e.to_string())?;

        let (icon, _template) = make_icon(Light::Off);
        #[cfg(target_os = "macos")]
        let builder = TrayIconBuilder::new().with_icon_templated(icon);
        #[cfg(not(target_os = "macos"))]
        let builder = TrayIconBuilder::new().with_icon(icon);
        let icon = builder
            .with_menu(Box::new(menu.clone()))
            .with_menu_on_left_click(true)
            .with_tooltip("Traverse")
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Tray {
            icon,
            menu,
            status,
            details: Vec::new(),
            toggle,
            note,
            history,
            history_items: Vec::new(),
            pin_latest,
            pins,
            pins_items: Vec::new(),
            pins_edit,
            profiles,
            profile_items: Vec::new(),
            profiles_manage,
            pomo,
            pomo_status,
            pomo_work,
            pomo_break,
            pomo_stop,
            remote,
            phone_files,
            phone_app,
            shelf,
            phone_clip,
            shared,
            remote_items: Vec::new(),
            remote_subs: Vec::new(),
            remote_plain: Vec::new(),
            send,
            settings,
            quit,
            light: Some(Light::Off),
        })
    }

    pub fn action_for(&self, id: &MenuId) -> Option<Action> {
        if id == self.toggle.id() {
            Some(Action::Toggle)
        } else if id == self.send.id() {
            Some(Action::SendFiles)
        } else if id == self.settings.id() {
            Some(Action::Settings)
        } else if id == self.quit.id() {
            Some(Action::Quit)
        } else if id == self.note.id() {
            Some(Action::Note)
        } else if id == self.pomo_work.id() {
            Some(Action::PomoWork)
        } else if id == self.pomo_break.id() {
            Some(Action::PomoBreak)
        } else if id == self.pomo_stop.id() {
            Some(Action::PomoStop)
        } else if id == self.shared.id() {
            Some(Action::SharedFolder)
        } else if id == self.phone_files.id() {
            Some(Action::PhoneFiles)
        } else if id == self.phone_clip.id() {
            Some(Action::PhoneClip)
        } else if id == self.phone_app.id() {
            Some(Action::PhoneApp)
        } else if id == self.shelf.id() {
            Some(Action::Shelf)
        } else if let Some((_, a)) = self.remote_items.iter().find(|(i, _)| i == id) {
            Some(a.clone())
        } else {
            if id == self.pin_latest.id() {
                return Some(Action::PinLatest);
            }
            if id == self.pins_edit.id() {
                return Some(Action::EditPins);
            }
            if id == self.profiles_manage.id() {
                return Some(Action::Settings);
            }
            if let Some(i) = self.profile_items.iter().position(|i| i.id() == id) {
                return Some(Action::Profile(i));
            }
            if let Some(i) = self.pins_items.iter().position(|i| i.id() == id) {
                return Some(Action::Pinned(i));
            }
            self.history_items.iter().position(|i| i.id() == id).map(Action::History)
        }
    }

    /// Textes du menu dans la langue en cours.
    pub fn relabel(&mut self) {
        self.settings.set_text(crate::i18n::tr("Réglages…"));
        self.send.set_text(crate::i18n::tr("Envoyer des fichiers…"));
        self.quit.set_text(crate::i18n::tr("Quitter Traverse"));
        self.note.set_text(crate::i18n::tr("Note partagée…"));
        self.history.set_text(crate::i18n::tr("Presse-papier récent"));
    }

    pub fn set_enabled(&mut self, on: bool) {
        self.toggle.set_text(crate::i18n::tr(if on { "Mettre en pause" } else { "Réactiver Traverse" }));
    }

    /// Sous-menu « Autres ordinateurs » : pour chacun, capture d'écran et ses applis.
    /// `camera` : l'ordinateur dont la caméra sert ici en ce moment.
    pub fn set_remote(&mut self, peers: &[(u64, String, Vec<String>)], camera: Option<u64>) {
        #[cfg(not(windows))]
        let _ = camera;
        for s in self.remote_subs.drain(..) {
            let _ = self.remote.remove(&s);
        }
        for i in self.remote_plain.drain(..) {
            let _ = self.remote.remove(&i);
        }
        self.remote_items.clear();
        for (id, name, apps) in peers {
            let sub = Submenu::new(name, true);
            let view = Submenu::new(crate::i18n::tr("Voir son écran"), true);
            let shot = MenuItem::new(crate::i18n::tr("Capture d'écran"), true, None);
            let print = MenuItem::new(crate::i18n::tr("Imprimer un fichier ici…"), true, None);
            let search = MenuItem::new(crate::i18n::tr("Chercher un fichier…"), true, None);
            let _ = sub.append(&search);
            self.remote_items.push((search.id().clone(), Action::Search(*id)));
            let _ = sub.append(&view);
            for (q, label) in [(0u8, "Aperçu simple (une image par seconde)"), (1, "Direct léger"), (2, "Direct normal"), (3, "Direct haute qualité")] {
                let item = MenuItem::new(crate::i18n::tr(label), true, None);
                let _ = view.append(&item);
                self.remote_items.push((item.id().clone(), Action::Preview(*id, q)));
            }
            #[cfg(windows)]
            {
                let cam = MenuItem::new(crate::i18n::tr(if camera == Some(*id) { "Arrêter sa caméra" } else { "Utiliser sa caméra" }), true, None);
                let _ = sub.append(&cam);
                self.remote_items.push((cam.id().clone(), Action::Camera(*id)));
            }
            let _ = sub.append(&shot);
            let _ = sub.append(&print);
            self.remote_items.push((shot.id().clone(), Action::Shot(*id)));
            self.remote_items.push((print.id().clone(), Action::Print(*id)));
            if !apps.is_empty() {
                let _ = sub.append(&PredefinedMenuItem::separator());
                let open = Submenu::new(crate::i18n::tr("Ouvrir une appli"), true);
                for a in apps.iter().take(120) {
                    let item = MenuItem::new(a, true, None);
                    let _ = open.append(&item);
                    self.remote_items.push((item.id().clone(), Action::Launch(*id, a.clone())));
                }
                let _ = sub.append(&open);
            }
            let _ = self.remote.append(&sub);
            self.remote_subs.push(sub);
        }
        self.remote.set_enabled(!peers.is_empty());
    }

    /// Mac : temps restant affiché à côté de l'icône, dans la barre des menus.
    pub fn set_clock(&mut self, text: Option<&str>) {
        #[cfg(target_os = "macos")]
        self.icon.set_title(text);
        #[cfg(not(target_os = "macos"))]
        let _ = text;
    }

    /// État du minuteur (vide = arrêté).
    pub fn set_pomodoro(&mut self, label: &str) {
        let running = !label.is_empty();
        self.pomo_status.set_text(if running { label } else { crate::i18n::tr("Minuteur arrêté") });
        self.pomo.set_text(if running { label } else { crate::i18n::tr("Pomodoro") });
        self.pomo_stop.set_enabled(running);
    }

    /// Historique du presse-papier (le plus récent en premier). Clic = recopié.
    pub fn set_history(&mut self, labels: &[String]) {
        for i in self.history_items.drain(..) {
            let _ = self.history.remove(&i);
        }
        for l in labels {
            let item = MenuItem::new(l.replace('\t', " "), true, None);
            let _ = self.history.append(&item);
            self.history_items.push(item);
        }
        self.history.set_enabled(true);
    }

    /// Profils (en tête du sous-menu) ; celui appliqué en dernier est coché.
    pub fn set_profiles(&mut self, names: &[String], current: &str) {
        for i in self.profile_items.drain(..) {
            let _ = self.profiles.remove(&i);
        }
        for (n, name) in names.iter().enumerate() {
            let label = if name == current { format!("✓ {name}") } else { name.clone() };
            let item = MenuItem::new(label, true, None);
            let _ = self.profiles.insert(&item, n);
            self.profile_items.push(item);
        }
    }

    /// Textes épinglés (en tête du sous-menu, avant « Modifier la liste… »).
    pub fn set_pins(&mut self, labels: &[String]) {
        for i in self.pins_items.drain(..) {
            let _ = self.pins.remove(&i);
        }
        for (n, l) in labels.iter().enumerate() {
            let item = MenuItem::new(l.replace('\t', " "), true, None);
            let _ = self.pins.insert(&item, n);
            self.pins_items.push(item);
        }
    }

    /// Lignes d'état sous la première (batteries, son, minuteur, transferts), non cliquables.
    pub fn set_details(&mut self, lines: &[String]) {
        for i in self.details.drain(..) {
            let _ = self.menu.remove(&i);
        }
        for (n, l) in lines.iter().enumerate() {
            let item = MenuItem::new(short(l), false, None);
            let _ = self.menu.insert(&item, n + 1);
            self.details.push(item);
        }
    }

    pub fn set_status(&mut self, text: &str, light: Light) {
        self.status.set_text(short(text));
        let _ = self.icon.set_tooltip(Some(format!("Traverse
{text}")));
        if self.light != Some(light) {
            self.light = Some(light);
            let (icon, _template) = make_icon(light);
            #[cfg(target_os = "macos")]
            let _ = if _template { self.icon.set_icon_templated(Some(icon)) } else { self.icon.set_icon(Some(icon)) };
            #[cfg(not(target_os = "macos"))]
            let _ = self.icon.set_icon(Some(icon));
        }
    }
}
