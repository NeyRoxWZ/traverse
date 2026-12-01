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

pub enum Action {
    Toggle,
    SendFiles,
    Settings,
    Quit,
    Note,
    /// Élément n° i de l'historique du presse-papier.
    History(usize),
}

pub struct Tray {
    icon: TrayIcon,
    status: MenuItem,
    toggle: MenuItem,
    note: MenuItem,
    history: Submenu,
    history_items: Vec<MenuItem>,
    send: MenuItem,
    settings: MenuItem,
    quit: MenuItem,
    light: Option<Light>,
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
        let settings = MenuItem::new(crate::i18n::tr("Réglages…"), true, None);
        let quit = MenuItem::new(crate::i18n::tr("Quitter Traverse"), true, None);
        let menu = Menu::new();
        menu.append_items(&[&status, &PredefinedMenuItem::separator(), &send, &history, &note, &PredefinedMenuItem::separator(), &toggle, &settings, &quit])
            .map_err(|e| e.to_string())?;

        let (icon, _template) = make_icon(Light::Off);
        #[cfg(target_os = "macos")]
        let builder = TrayIconBuilder::new().with_icon_templated(icon);
        #[cfg(not(target_os = "macos"))]
        let builder = TrayIconBuilder::new().with_icon(icon);
        let icon = builder
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(true)
            .with_tooltip("Traverse")
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Tray { icon, status, toggle, note, history, history_items: Vec::new(), send, settings, quit, light: Some(Light::Off) })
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
        } else {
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
        self.history.set_enabled(!labels.is_empty());
    }

    pub fn set_status(&mut self, text: &str, light: Light) {
        // Le menu prend la largeur de sa plus longue ligne : on garde l'état court.
        const MAX: usize = 46;
        let short: String = if text.chars().count() > MAX {
            text.chars().take(MAX - 1).collect::<String>().trim_end().to_string() + "…"
        } else {
            text.to_string()
        };
        self.status.set_text(&short);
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
