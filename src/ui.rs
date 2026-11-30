//! Icône dans la barre des tâches (Windows) / barre de menu (Mac) + son menu.

use crate::config::{display_code, Config};
use crate::detect::Edge;
use tray_icon::menu::{CheckMenuItem, Menu, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

pub enum Action {
    EnterCode,
    Edge(Edge),
    Hold(f32),
    Autostart,
    CheckUpdate,
    Quit,
}

const HOLDS: [f32; 5] = [0.5, 1.0, 1.5, 2.0, 3.0];
const EDGES: [(Edge, &str); 4] =
    [(Edge::Right, "À droite"), (Edge::Left, "À gauche"), (Edge::Top, "En haut"), (Edge::Bottom, "En bas")];

pub struct Tray {
    icon: TrayIcon,
    status: MenuItem,
    code: MenuItem,
    enter_code: MenuItem,
    edges: Vec<(CheckMenuItem, Edge)>,
    holds: Vec<(CheckMenuItem, f32)>,
    autostart: CheckMenuItem,
    update: MenuItem,
    quit: MenuItem,
    connected: Option<bool>,
}

/// Icône 32x32 dessinée à la volée : anneau + chevron "›" qui traverse.
fn make_icon(connected: bool) -> Icon {
    const S: usize = 32;
    let (r, g, b, alpha) = if cfg!(target_os = "macos") {
        // Icône "template" : macOS n'utilise que l'alpha.
        (0u8, 0u8, 0u8, if connected { 1.0 } else { 0.45 })
    } else if connected {
        (70, 165, 255, 1.0)
    } else {
        (160, 160, 160, 1.0)
    };
    let seg = |px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32| {
        let (vx, vy, wx, wy) = (bx - ax, by - ay, px - ax, py - ay);
        let t = ((wx * vx + wy * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0);
        ((wx - t * vx).powi(2) + (wy - t * vy).powi(2)).sqrt()
    };
    let mut rgba = Vec::with_capacity(S * S * 4);
    for y in 0..S {
        for x in 0..S {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let ring = (((px - 16.0).powi(2) + (py - 16.0).powi(2)).sqrt() - 13.0).abs() - 1.6;
            let chev = seg(px, py, 11.0, 9.0, 20.0, 16.0).min(seg(px, py, 20.0, 16.0, 11.0, 23.0)) - 2.0;
            let d = ring.min(chev);
            let a = ((0.5 - d).clamp(0.0, 1.0) * alpha * 255.0) as u8;
            rgba.extend_from_slice(&[r, g, b, a]);
        }
    }
    Icon::from_rgba(rgba, S as u32, S as u32).expect("icône")
}

impl Tray {
    pub fn new(cfg: &Config, autostart: bool) -> Result<Tray, String> {
        let status = MenuItem::new("Recherche d'un appareil…", false, None);
        let code = MenuItem::new(format!("Code de cet appareil : {}", display_code(&cfg.code)), false, None);
        let enter_code = MenuItem::new("Entrer le code de l'autre appareil…", true, None);

        let side = Submenu::new("Côté de l'autre écran", true);
        let edges: Vec<_> =
            EDGES.iter().map(|(e, label)| (CheckMenuItem::new(*label, true, cfg.edge == *e, None), *e)).collect();
        for (item, _) in &edges {
            side.append(item).map_err(|e| e.to_string())?;
        }

        let hold_menu = Submenu::new("Temps de poussée", true);
        let holds: Vec<_> = HOLDS
            .iter()
            .map(|h| {
                let label = format!("{} s", h.to_string().replace('.', ","));
                (CheckMenuItem::new(label, true, (cfg.hold - h).abs() < 0.01, None), *h)
            })
            .collect();
        for (item, _) in &holds {
            hold_menu.append(item).map_err(|e| e.to_string())?;
        }

        let autostart = CheckMenuItem::new("Lancer au démarrage", true, autostart, None);
        let update = MenuItem::new(format!("Rechercher une mise à jour (v{})", env!("CARGO_PKG_VERSION")), true, None);
        let quit = MenuItem::new("Quitter Traverse", true, None);

        let menu = Menu::new();
        menu.append_items(&[
            &status,
            &code,
            &PredefinedMenuItem::separator(),
            &enter_code,
            &side,
            &hold_menu,
            &autostart,
            &PredefinedMenuItem::separator(),
            &update,
            &quit,
        ])
        .map_err(|e| e.to_string())?;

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

        Ok(Tray { icon, status, code, enter_code, edges, holds, autostart, update, quit, connected: None })
    }

    pub fn action_for(&self, id: &MenuId) -> Option<Action> {
        if id == self.enter_code.id() {
            return Some(Action::EnterCode);
        }
        if id == self.autostart.id() {
            return Some(Action::Autostart);
        }
        if id == self.update.id() {
            return Some(Action::CheckUpdate);
        }
        if id == self.quit.id() {
            return Some(Action::Quit);
        }
        if let Some((_, e)) = self.edges.iter().find(|(i, _)| i.id() == id) {
            return Some(Action::Edge(*e));
        }
        self.holds.iter().find(|(i, _)| i.id() == id).map(|(_, h)| Action::Hold(*h))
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

    pub fn set_update_text(&self, text: &str) {
        self.update.set_text(text);
    }

    /// Recoche les cases selon la config (les clics les inversent tout seuls).
    pub fn sync(&self, cfg: &Config, autostart: bool) {
        for (i, e) in &self.edges {
            i.set_checked(*e == cfg.edge);
        }
        for (i, h) in &self.holds {
            i.set_checked((cfg.hold - h).abs() < 0.01);
        }
        self.autostart.set_checked(autostart);
        self.code.set_text(format!("Code de cet appareil : {}", display_code(&cfg.code)));
    }
}
