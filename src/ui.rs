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

/// Icône dessinée à la volée : anneau + chevron "›" qui traverse.
pub fn icon_rgba(size: usize, rgb: (u8, u8, u8), alpha: f32) -> Vec<u8> {
    let k = size as f32 / 32.0;
    let seg = |px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32| {
        let (vx, vy, wx, wy) = (bx - ax, by - ay, px - ax, py - ay);
        let t = ((wx * vx + wy * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0);
        ((wx - t * vx).powi(2) + (wy - t * vy).powi(2)).sqrt()
    };
    let mut rgba = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let (px, py) = ((x as f32 + 0.5) / k, (y as f32 + 0.5) / k);
            let ring = (((px - 16.0).powi(2) + (py - 16.0).powi(2)).sqrt() - 13.0).abs() - 1.6;
            let chev = seg(px, py, 11.0, 9.0, 20.0, 16.0).min(seg(px, py, 20.0, 16.0, 11.0, 23.0)) - 2.0;
            let d = ring.min(chev) * k;
            let a = ((0.5 - d).clamp(0.0, 1.0) * alpha * 255.0) as u8;
            rgba.extend_from_slice(&[rgb.0, rgb.1, rgb.2, a]);
        }
    }
    rgba
}

fn make_icon(connected: bool) -> Icon {
    let (rgb, alpha) = if cfg!(target_os = "macos") {
        // Icône "template" : macOS n'utilise que l'alpha.
        ((0, 0, 0), if connected { 1.0 } else { 0.45 })
    } else if connected {
        ((10, 132, 255), 1.0)
    } else {
        ((160, 160, 160), 1.0)
    };
    Icon::from_rgba(icon_rgba(32, rgb, alpha), 32, 32).expect("icône")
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
