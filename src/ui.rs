//! Icône dans la barre des tâches (Windows) / barre de menu (Mac) : état, Réglages…, Quitter.

use tray_icon::menu::{Menu, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

pub enum Action {
    Settings,
    Quit,
}

pub struct Tray {
    icon: TrayIcon,
    status: MenuItem,
    settings: MenuItem,
    quit: MenuItem,
    connected: Option<bool>,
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

fn make_icon(connected: bool) -> Icon {
    let (rgb, alpha) = if cfg!(target_os = "macos") {
        // Icône "template" : macOS n'utilise que l'alpha.
        ((0, 0, 0), if connected { 1.0 } else { 0.45 })
    } else if connected {
        ((10, 132, 255), 1.0)
    } else {
        ((150, 150, 155), 1.0)
    };
    Icon::from_rgba(tinted(rgb, alpha), 32, 32).expect("icône")
}

impl Tray {
    pub fn new() -> Result<Tray, String> {
        let status = MenuItem::new("Recherche d'un appareil…", false, None);
        let settings = MenuItem::new("Réglages…", true, None);
        let quit = MenuItem::new("Quitter Traverse", true, None);
        let menu = Menu::new();
        menu.append_items(&[&status, &PredefinedMenuItem::separator(), &settings, &quit]).map_err(|e| e.to_string())?;

        #[cfg(target_os = "macos")]
        let builder = TrayIconBuilder::new().with_icon_templated(make_icon(false));
        #[cfg(not(target_os = "macos"))]
        let builder = TrayIconBuilder::new().with_icon(make_icon(false));
        let icon = builder
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(true)
            .with_tooltip("Traverse")
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Tray { icon, status, settings, quit, connected: None })
    }

    pub fn action_for(&self, id: &MenuId) -> Option<Action> {
        if id == self.settings.id() {
            Some(Action::Settings)
        } else if id == self.quit.id() {
            Some(Action::Quit)
        } else {
            None
        }
    }

    pub fn set_status(&mut self, text: &str, connected: bool) {
        self.status.set_text(text);
        let _ = self.icon.set_tooltip(Some(format!("Traverse — {text}")));
        if self.connected != Some(connected) {
            self.connected = Some(connected);
            let icon = Some(make_icon(connected));
            #[cfg(target_os = "macos")]
            let _ = self.icon.set_icon_templated(icon);
            #[cfg(not(target_os = "macos"))]
            let _ = self.icon.set_icon(icon);
        }
    }
}
