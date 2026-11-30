#![allow(deprecated)]
//! Fenêtre de réglages Windows (egui, 100 % Rust). Processus séparé lancé à la demande :
//! ne consomme rien quand elle est fermée. Style sobre inspiré des Réglages d'Apple :
//! catégories à gauche, cartes à droite, clair/sombre, ombres légères, pas d'animation.

use crate::config::{self, display_code, Config};
use crate::i18n::tr;
use crate::ctl::{self, Snapshot};
use crate::detect::Edge;
use crate::proto::normalize_code;
use crate::ui::APP_ICON_64;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Layout, Margin, Pos2,
    Rect, Response, RichText, Sense, Shadow, Stroke, Ui, Vec2,
};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const WINDOW_TITLE: &str = "Réglages Traverse";

#[derive(Clone, Copy, PartialEq)]
enum Page {
    General,
    Devices,
    Passage,
    Update,
    About,
}

impl Page {
    const ALL: [Page; 5] = [Page::General, Page::Devices, Page::Passage, Page::Update, Page::About];

    fn title(self) -> &'static str {
        match self {
            Page::General => tr("Général"),
            Page::Devices => tr("Appareils"),
            Page::Passage => tr("Passage"),
            Page::Update => tr("Mise à jour"),
            Page::About => tr("À propos"),
        }
    }

    fn tint(self) -> Color32 {
        match self {
            Page::General => Color32::from_rgb(142, 142, 147),
            Page::Devices => Color32::from_rgb(10, 132, 255),
            Page::Passage => Color32::from_rgb(52, 199, 89),
            Page::Update => Color32::from_rgb(94, 92, 230),
            Page::About => Color32::from_rgb(99, 99, 102),
        }
    }
}

/// Palette façon macOS.
struct Pal {
    dark: bool,
    bg: Color32,
    sidebar: Color32,
    card: Color32,
    text: Color32,
    sub: Color32,
    sep: Color32,
    accent: Color32,
    ctrl: Color32,
    ctrl_sel: Color32,
    hover: Color32,
    field: Color32,
}

fn pal(dark: bool) -> Pal {
    if dark {
        Pal {
            dark,
            bg: Color32::from_rgb(30, 30, 30),
            sidebar: Color32::from_rgb(40, 40, 42),
            card: Color32::from_rgb(44, 44, 46),
            text: Color32::from_rgb(242, 242, 247),
            sub: Color32::from_rgb(152, 152, 157),
            sep: Color32::from_rgb(58, 58, 60),
            accent: Color32::from_rgb(10, 132, 255),
            ctrl: Color32::from_rgb(58, 58, 60),
            ctrl_sel: Color32::from_rgb(99, 99, 102),
            hover: Color32::from_rgb(52, 52, 54),
            field: Color32::from_rgb(30, 30, 30),
        }
    } else {
        Pal {
            dark,
            bg: Color32::from_rgb(242, 242, 247),
            sidebar: Color32::from_rgb(232, 232, 237),
            card: Color32::WHITE,
            text: Color32::from_rgb(29, 29, 31),
            sub: Color32::from_rgb(110, 110, 115),
            sep: Color32::from_rgb(229, 229, 234),
            accent: Color32::from_rgb(0, 122, 255),
            ctrl: Color32::from_rgb(227, 227, 232),
            ctrl_sel: Color32::WHITE,
            hover: Color32::from_rgb(220, 220, 226),
            field: Color32::from_rgb(246, 246, 248),
        }
    }
}

fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let mut regular = false;
    if let Ok(b) = std::fs::read(format!(r"{windir}\Fonts\segoeui.ttf")) {
        fonts.font_data.insert("segoe".into(), Arc::new(FontData::from_owned(b)));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
        regular = true;
    }
    let mut sb = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if let Ok(b) = std::fs::read(format!(r"{windir}\Fonts\seguisb.ttf")) {
        fonts.font_data.insert("segoe-sb".into(), Arc::new(FontData::from_owned(b)));
        sb.insert(0, "segoe-sb".into());
    } else if regular {
        // pas de semi-gras : on garde la police normale
    }
    fonts.families.insert(semibold(), sb);
    ctx.set_fonts(fonts);
}

fn apply_style(ctx: &egui::Context, p: &Pal) {
    let mut v = if p.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.bg;
    v.extreme_bg_color = p.field;
    v.override_text_color = Some(p.text);
    v.selection.bg_fill = p.accent.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, p.accent);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.noninteractive] {
        w.corner_radius = CornerRadius::same(6);
    }
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.sep);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.sub);
    v.widgets.active.bg_stroke = Stroke::new(1.5, p.accent);
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(13.5));
        s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(12.0));
    });
}

// ---------------------------------------------------------------- icônes (dessinées, pas d'emoji)

fn glyph(painter: &egui::Painter, r: Rect, page: Page, c: Color32) {
    let s = Stroke::new(1.6, c);
    let o = r.center();
    let p = |x: f32, y: f32| Pos2::new(o.x + x, o.y + y);
    match page {
        Page::General => {
            painter.circle_stroke(o, 3.0, s);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                painter.line_segment([p(a.cos() * 5.0, a.sin() * 5.0), p(a.cos() * 6.8, a.sin() * 6.8)], Stroke::new(2.0, c));
            }
        }
        Page::Devices => {
            painter.rect_stroke(Rect::from_min_max(p(-7.0, -5.5), p(3.0, 2.5)), 1.5, s, egui::StrokeKind::Middle);
            painter.line_segment([p(-4.5, 5.5), p(0.5, 5.5)], s);
            painter.rect_filled(Rect::from_min_max(p(4.0, -2.5), p(7.5, 5.5)), 1.0, c);
        }
        Page::Passage => {
            painter.line_segment([p(3.5, -6.5), p(3.5, 6.5)], s);
            painter.line_segment([p(-6.5, 0.0), p(6.5, 0.0)], s);
            painter.line_segment([p(3.0, -3.5), p(6.5, 0.0)], s);
            painter.line_segment([p(3.0, 3.5), p(6.5, 0.0)], s);
        }
        Page::Update => {
            painter.line_segment([p(0.0, -6.5), p(0.0, 3.0)], s);
            painter.line_segment([p(-3.5, -0.5), p(0.0, 3.0)], s);
            painter.line_segment([p(3.5, -0.5), p(0.0, 3.0)], s);
            painter.line_segment([p(-6.0, 6.0), p(6.0, 6.0)], s);
        }
        Page::About => {
            painter.circle_stroke(o, 6.5, s);
            painter.circle_filled(p(0.0, -3.0), 1.1, c);
            painter.line_segment([p(0.0, -0.5), p(0.0, 3.8)], s);
        }
    }
}

// ---------------------------------------------------------------- petits composants

fn text_size(ui: &Ui, text: &str, font: FontId) -> Vec2 {
    ui.painter().layout_no_wrap(text.to_string(), font, Color32::WHITE).size()
}

fn card(ui: &mut Ui, p: &Pal, add: impl FnOnce(&mut Ui)) {
    Frame::default()
        .fill(p.card)
        .corner_radius(10)
        .stroke(Stroke::new(1.0, if p.dark { p.sep } else { Color32::from_rgb(232, 232, 236) }))
        .shadow(Shadow { offset: [0, 1], blur: 4, spread: 0, color: Color32::from_black_alpha(if p.dark { 70 } else { 14 }) })
        .inner_margin(Margin::symmetric(14, 2))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
    ui.add_space(18.0);
}

fn separator(ui: &mut Ui, p: &Pal) {
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(r.left()..=r.right() + 14.0, r.top(), Stroke::new(1.0, p.sep));
}

fn row(ui: &mut Ui, p: &Pal, label: &str, sub: Option<&str>, right: impl FnOnce(&mut Ui)) {
    row_colored(ui, p, label, sub, p.sub, right);
}

/// Ligne : libellé + sous-titre à gauche (qui passent à la ligne), contrôle à droite.
fn row_colored(ui: &mut Ui, p: &Pal, label: &str, sub: Option<&str>, sub_color: Color32, right: impl FnOnce(&mut Ui)) {
    let w = ui.available_width();
    let text_w = (w * 0.52).max(160.0);
    let lg = ui.painter().layout(label.to_string(), FontId::proportional(14.0), p.text, text_w);
    let sg = sub.map(|s| ui.painter().layout(s.to_string(), FontId::proportional(12.0), sub_color, text_w));
    let content_h = lg.size().y + sg.as_ref().map(|g| g.size().y + 2.0).unwrap_or(0.0);
    let h = (content_h + 22.0).max(46.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let mut y = rect.center().y - content_h / 2.0;
    let lh = lg.size().y;
    ui.painter().galley(Pos2::new(rect.left(), y), lg, p.text);
    y += lh + 2.0;
    if let Some(g) = sg {
        ui.painter().galley(Pos2::new(rect.left(), y), g, sub_color);
    }
    // Contrôle aligné à droite, jamais par-dessus le texte.
    let right_rect = Rect::from_min_max(Pos2::new(rect.left() + text_w + 12.0, rect.top()), rect.max);
    ui.scope_builder(egui::UiBuilder::new().max_rect(right_rect).layout(Layout::right_to_left(Align::Center)), right);
}

/// Curseur façon macOS : piste fine, partie remplie en bleu, pastille blanche ombrée.
/// Échelle en racine carrée : plus de précision sur les petites durées.
fn slider(ui: &mut Ui, p: &Pal, value: &mut f32, min: f32, max: f32, width: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::click_and_drag());
    let to_t = |v: f32| ((v - min) / (max - min)).clamp(0.0, 1.0).sqrt();
    let from_t = |t: f32| min + t.clamp(0.0, 1.0).powi(2) * (max - min);
    let track = Rect::from_center_size(rect.center(), Vec2::new(width - 20.0, 4.0));
    if let Some(pos) = resp.interact_pointer_pos() {
        let t = (pos.x - track.left()) / track.width();
        *value = (from_t(t) * 10.0).round() / 10.0;
    }
    let x = track.left() + to_t(*value) * track.width();
    let painter = ui.painter();
    painter.rect_filled(track, 2.0, p.ctrl);
    painter.rect_filled(Rect::from_min_max(track.min, Pos2::new(x, track.max.y)), 2.0, p.accent);
    let c = Pos2::new(x, rect.center().y);
    painter.circle_filled(c + Vec2::new(0.0, 1.0), 9.5, Color32::from_black_alpha(45));
    painter.circle_filled(c, 9.0, Color32::WHITE);
    painter.circle_stroke(c, 9.0, Stroke::new(0.5, p.sep));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// "1234abcd" → "1234-ABCD" ; ignore les caractères non alphanumériques, 8 max.
fn format_code_input(s: &str) -> String {
    let n: String = normalize_code(s).chars().take(8).collect();
    if n.len() > 4 {
        format!("{}-{}", &n[..4], &n[4..])
    } else {
        n
    }
}

/// Place le curseur du champ en fin de texte (après reformatage).
fn set_cursor_end(ui: &Ui, id: egui::Id, len: usize) {
    if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
        let c = egui::text::CCursor::new(len);
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(c)));
        state.store(ui.ctx(), id);
    }
}

fn secs(v: f32) -> String {
    format!("{v:.1} s").replace('.', ",")
}

/// Champ de saisie façon macOS : fond doux, bordure fine, anneau bleu quand actif.
fn field(ui: &mut Ui, p: &Pal, text: &mut String, width: f32, hint: &str, mono: bool) -> Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::hover());
    let id = egui::Id::new(("field", hint, width as i32));
    let focused = ui.memory(|m| m.has_focus(id));
    let painter = ui.painter().clone();
    if focused {
        painter.rect_filled(rect.expand(3.0), 9.5, p.accent.gamma_multiply(0.30));
    }
    painter.rect_filled(rect, 7.0, p.field);
    let border = if focused { p.accent } else { p.sep };
    painter.rect_stroke(rect, 7.0, Stroke::new(1.0, border), egui::StrokeKind::Inside);
    let font = if mono { FontId::monospace(15.0) } else { FontId::proportional(14.0) };
    let edit = egui::TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .hint_text(RichText::new(hint).color(p.sub))
        .font(font)
        .text_color(p.text)
        .vertical_align(Align::Center)
        .desired_width(width - 20.0);
    ui.put(rect.shrink2(Vec2::new(10.0, 4.0)), edit)
}

fn button(ui: &mut Ui, p: &Pal, text: &str, primary: bool) -> Response {
    let font = FontId::proportional(13.5);
    let size = text_size(ui, text, font.clone()) + Vec2::new(26.0, 12.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(size.x, size.y.max(28.0)), Sense::click());
    let fill = match (primary, resp.hovered()) {
        (true, false) => p.accent,
        (true, true) => p.accent.gamma_multiply(0.88),
        (false, false) => p.ctrl,
        (false, true) => p.hover,
    };
    ui.painter().rect_filled(rect, 7.0, fill);
    let color = if primary { Color32::WHITE } else { p.text };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, font, color);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn toggle(ui: &mut Ui, p: &Pal, on: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(40.0, 24.0), Sense::click());
    let painter = ui.painter();
    painter.rect_filled(rect, 12.0, if on { p.accent } else { p.ctrl });
    let x = if on { rect.right() - 12.0 } else { rect.left() + 12.0 };
    let c = Pos2::new(x, rect.center().y);
    painter.circle_filled(c + Vec2::new(0.0, 0.8), 10.0, Color32::from_black_alpha(40));
    painter.circle_filled(c, 10.0, Color32::WHITE);
    resp.clicked()
}

/// Contrôle segmenté façon macOS. Renvoie l'index cliqué.
fn segmented(ui: &mut Ui, p: &Pal, labels: &[&str], selected: usize) -> Option<usize> {
    let font = FontId::proportional(13.0);
    let widths: Vec<f32> = labels.iter().map(|l| text_size(ui, l, font.clone()).x + 24.0).collect();
    let total: f32 = widths.iter().sum::<f32>() + 4.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total, 28.0), Sense::hover());
    ui.painter().rect_filled(rect, 7.0, p.ctrl);
    let mut x = rect.left() + 2.0;
    let mut clicked = None;
    for (i, (label, w)) in labels.iter().zip(&widths).enumerate() {
        let seg = Rect::from_min_size(Pos2::new(x, rect.top() + 2.0), Vec2::new(*w, 24.0));
        let resp = ui.interact(seg, egui::Id::new(("seg", *label, i)), Sense::click());
        if i == selected {
            ui.painter().rect_filled(seg.translate(Vec2::new(0.0, 0.6)), 6.0, Color32::from_black_alpha(30));
            ui.painter().rect_filled(seg, 6.0, p.ctrl_sel);
        } else if resp.hovered() {
            ui.painter().rect_filled(seg, 6.0, p.hover);
        }
        ui.painter().text(seg.center(), Align2::CENTER_CENTER, *label, font.clone(), p.text);
        if resp.clicked() {
            clicked = Some(i);
        }
        x += w;
    }
    clicked
}

// ---------------------------------------------------------------- application

struct Settings {
    cfg: Config,
    page: Page,
    other: String,
    name: String,
    peer_ip: String,
    exclude: String,
    /// Configuration du premier lancement : écran en cours (0 langue … 3 place).
    wizard_step: usize,
    lang_seen: String,
    /// Barre de titre peinte pour ce thème (sombre ?).
    title_styled: Option<bool>,
    logo: Option<egui::TextureHandle>,
    /// Logo couleur (sans fond) de la barre latérale.
    mark: Option<egui::TextureHandle>,
    /// Dossier choisi dans la fenêtre de sélection (rempli par un autre fil).
    picked: Arc<Mutex<Option<String>>>,
    /// Taille de fenêtre appliquée : Some(vrai) = assistant (étroite).
    narrow: Option<bool>,
    status: Arc<Mutex<Option<Snapshot>>>,
    flash: Option<(String, Instant)>,
    last_dark: Option<bool>,
    /// Enregistrement de la touche panique en cours (+ erreur éventuelle).
    recording: bool,
    panic_err: Option<String>,
}

const RED: Color32 = Color32::from_rgb(255, 69, 58);

/// Touche egui → code HID (pour enregistrer la touche panique).
fn egui_key_hid(k: egui::Key) -> Option<u16> {
    let n = k.name();
    let b = n.as_bytes();
    if b.len() == 1 {
        return match b[0] {
            c @ b'A'..=b'Z' => Some(0x04 + (c - b'A') as u16),
            b'0' => Some(0x27),
            c @ b'1'..=b'9' => Some(0x1E + (c - b'1') as u16),
            _ => None,
        };
    }
    if let Some(f) = n.strip_prefix('F').and_then(|s| s.parse::<u16>().ok()) {
        return match f {
            1..=12 => Some(0x3A + f - 1),
            13..=20 => Some(0x68 + f - 13),
            _ => None,
        };
    }
    Some(match n {
        "Escape" | "Esc" => 0x29,
        "Space" => 0x2C,
        "Enter" => 0x28,
        "Tab" => 0x2B,
        "Backspace" => 0x2A,
        "Delete" => 0x4C,
        "Insert" => 0x49,
        "Home" => 0x4A,
        "End" => 0x4D,
        "PageUp" => 0x4B,
        "PageDown" => 0x4E,
        "Right" | "ArrowRight" => 0x4F,
        "Left" | "ArrowLeft" => 0x50,
        "Down" | "ArrowDown" => 0x51,
        "Up" | "ArrowUp" => 0x52,
        _ => return None,
    })
}

impl Settings {
    /// Configuration du premier lancement : petit assistant vertical (langue → ordinateur → place).
    fn wizard(&mut self, ui: &mut Ui, p: &Pal, st: &Snapshot) {
        // Windows : pas d'autorisation à donner, l'écran 2 est sauté.
        if self.wizard_step == 1 {
            self.wizard_step = 2;
        }
        let (n, total) = match self.wizard_step {
            0 => (1, 3),
            2 => (2, 3),
            _ => (3, 3),
        };
        if self.logo.is_none() {
            let img = egui::ColorImage::from_rgba_unmultiplied([64, 64], APP_ICON_64);
            self.logo = Some(ui.ctx().load_texture("logo", img, Default::default()));
        }
        let width = ui.available_width().min(400.0);
        let side = ((ui.available_width() - width) / 2.0).max(0.0);
        ui.horizontal(|ui| {
            ui.add_space(side);
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.vertical_centered(|ui| {
                    if let Some(t) = &self.logo {
                        ui.add(egui::Image::new(t).fit_to_exact_size(Vec2::splat(56.0)));
                    }
                    ui.add_space(8.0);
                    ui.label(RichText::new(crate::i18n::trf("Étape {} sur {}", &[&n.to_string(), &total.to_string()])).color(p.sub).size(12.0));
                    ui.add_space(4.0);
                    let dots = total as f32 * 28.0;
                    let (r, _) = ui.allocate_exact_size(Vec2::new(dots, 6.0), Sense::hover());
                    for i in 0..total {
                        let d = Rect::from_min_size(Pos2::new(r.left() + i as f32 * 28.0 + 3.0, r.top()), Vec2::new(22.0, 5.0));
                        ui.painter().rect_filled(d, 2.5, if i < n { p.accent } else { p.ctrl });
                    }
                    ui.add_space(16.0);
                });
                let header = |ui: &mut Ui, title: &str, sub: &str| {
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(title).family(semibold()).size(22.0));
                        ui.add_space(6.0);
                        ui.label(RichText::new(sub).color(p.sub).size(13.5));
                        ui.add_space(14.0);
                    });
                };
                match self.wizard_step {
                    0 => {
                        header(ui, tr("Bienvenue dans Traverse"), tr("Une souris et un clavier pour tous tes ordinateurs. Quelques réglages et c'est parti."));
                        let cur = if st.lang.is_empty() { "auto" } else { st.lang.as_str() };
                        let mut choices = vec![("auto", tr("Automatique (langue du système)"))];
                        choices.extend(crate::i18n::LANGS.iter().map(|(c, n)| (*c, *n)));
                        for (code, name) in choices {
                            if choice_row(ui, p, name, cur == code) {
                                ctl::request(&format!("lang={code}"));
                            }
                            ui.add_space(6.0);
                        }
                    }
                    2 => {
                        header(ui, tr("Trouve ton autre ordinateur"), tr("Installe Traverse sur l'autre ordinateur (même Wi-Fi ou même box), puis clique sur Connecter et accepte là-bas."));
                        if st.devices.is_empty() {
                            ui.vertical_centered(|ui| {
                                ui.add(egui::Spinner::new());
                                ui.label(RichText::new(tr("Aucun autre ordinateur avec Traverse pour l'instant.")).color(p.sub));
                            });
                            ui.add_space(10.0);
                        }
                        let mut ask = None;
                        for (id, os, paired, name) in &st.devices {
                            card(ui, p, |ui| {
                                row(ui, p, name, Some(os), |ui| {
                                    if *paired {
                                        ui.label(RichText::new(tr("Connecté")).color(Color32::from_rgb(52, 199, 89)));
                                    } else if button(ui, p, tr("Connecter"), true).clicked() {
                                        ask = Some(*id);
                                    }
                                });
                            });
                        }
                        if let Some(id) = ask {
                            ctl::request(&format!("pair-request={id}"));
                        }
                        ui.vertical_centered(|ui| {
                            if !st.pair_msg.is_empty() {
                                ui.label(RichText::new(&st.pair_msg).color(p.accent).size(13.0));
                            }
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(crate::i18n::trf("Code de cet ordinateur, si besoin : {}", &[&display_code(&self.cfg.code)]))
                                    .color(p.sub)
                                    .size(12.5),
                            );
                        });
                    }
                    _ => {
                        header(ui, tr("Où est-il ?"), tr("Clique sur le côté de ton écran où se trouve chaque ordinateur. La souris passera par ce bord."));
                        if st.peers.is_empty() {
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new(tr("Tu pourras en ajouter plus tard dans Réglages › Appareils.")).color(p.sub));
                            });
                        }
                        for (edge, code, _, name) in &st.peers {
                            card(ui, p, |ui| {
                                ui.add_space(8.0);
                                ui.vertical_centered(|ui| ui.label(RichText::new(name).family(semibold()).size(15.0)));
                                let cur = Edge::parse(edge).unwrap_or(Edge::Right);
                                if let Some(e) = edge_picker(ui, p, cur, name, code) {
                                    ctl::request(&format!("peer-edge={code}|{}", e.name()));
                                }
                                ui.add_space(6.0);
                            });
                        }
                    }
                }
                ui.add_space(18.0);
                let last = self.wizard_step >= 3;
                let label = if last {
                    tr("Terminer")
                } else if self.wizard_step == 2 && st.peers.is_empty() {
                    tr("Passer")
                } else {
                    tr("Suivant")
                };
                if wide_button(ui, p, label) {
                    if last {
                        ctl::request("setup-done");
                    } else {
                        self.wizard_step += 1;
                    }
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if self.wizard_step > 0 && ui.link(RichText::new(tr("Retour")).color(p.accent)).clicked() {
                        self.wizard_step = if self.wizard_step == 2 { 0 } else { self.wizard_step - 1 };
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !last && ui.link(RichText::new(tr("Plus tard")).color(p.sub)).clicked() {
                            ctl::request("setup-done");
                        }
                    });
                });
            });
        });
    }

    fn panic_row(&mut self, ui: &mut Ui, p: &Pal) {
        let current = crate::keymap::shortcut_name(self.cfg.panic_mods, self.cfg.panic_key);
        let (sub, color) = match (&self.panic_err, self.recording) {
            (Some(e), _) => (e.clone(), RED),
            (None, true) => (tr("Appuie sur la nouvelle combinaison… (Échap seul pour annuler)").to_string(), p.accent),
            (None, false) => (tr("Depuis n'importe quel clavier : chaque ordinateur reprend sa souris.").to_string(), p.sub),
        };
        let mut clicked = false;
        let mut reset = false;
        let recording = self.recording;
        row_colored(ui, p, tr("Touche panique"), Some(&sub), color, |ui| {
            clicked = button(ui, p, if recording { tr("Annuler") } else { tr("Modifier") }, false).clicked();
            if !recording && (self.cfg.panic_mods, self.cfg.panic_key) != (3, 0x29) {
                reset = button(ui, p, tr("Par défaut"), false).clicked();
            }
            ui.add_space(4.0);
            let text = if recording { "…".to_string() } else { current.clone() };
            ui.label(RichText::new(text).color(p.text).size(14.0));
        });
        if clicked {
            self.recording = !self.recording;
            self.panic_err = None;
        }
        if reset {
            self.cfg.panic_mods = 3;
            self.cfg.panic_key = 0x29;
            self.save(tr("Touche panique réinitialisée"));
        }
        if !self.recording || clicked {
            return;
        }
        let pressed = ui.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                _ => None,
            })
        });
        let Some((key, m)) = pressed else { return };
        let mods = (m.ctrl as u8) | (m.alt as u8) << 1 | (m.shift as u8) << 2 | (m.mac_cmd as u8) << 3;
        if key == egui::Key::Escape && mods == 0 {
            self.recording = false;
            return;
        }
        match egui_key_hid(key) {
            None => self.panic_err = Some(tr("Erreur : cette touche n'est pas prise en charge.").into()),
            Some(_) if mods == 0 => {
                self.panic_err = Some(tr("Erreur : ajoute au moins Ctrl, Alt ou Maj à la combinaison.").into())
            }
            Some(hid) => {
                self.cfg.panic_mods = mods;
                self.cfg.panic_key = hid;
                self.recording = false;
                self.panic_err = None;
                self.save(tr("Touche panique enregistrée"));
            }
        }
    }

    fn save(&mut self, msg: &str) {
        self.cfg.save();
        ctl::request("reload");
        self.flash = Some((msg.to_string(), Instant::now()));
    }

    fn sidebar(&mut self, ui: &mut Ui, p: &Pal) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            if self.mark.is_none() {
                self.mark = logo_texture(ui.ctx());
            }
            match &self.mark {
                Some(t) => {
                    ui.add(egui::Image::new(t).fit_to_exact_size(Vec2::splat(24.0)));
                }
                None => {
                    ui.add_space(24.0);
                }
            }
            ui.add_space(2.0);
            ui.label(RichText::new("Traverse").family(semibold()).size(15.0));
        });
        ui.add_space(14.0);
        for page in Page::ALL {
            let w = ui.available_width();
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 32.0), Sense::click());
            let selected = self.page == page;
            if selected {
                ui.painter().rect_filled(rect, 7.0, p.accent);
            } else if resp.hovered() {
                ui.painter().rect_filled(rect, 7.0, p.hover);
            }
            let tile = Rect::from_center_size(Pos2::new(rect.left() + 18.0, rect.center().y), Vec2::splat(22.0));
            ui.painter().rect_filled(tile, 5.5, page.tint());
            glyph(ui.painter(), tile, page, Color32::WHITE);
            let color = if selected { Color32::WHITE } else { p.text };
            ui.painter().text(
                Pos2::new(rect.left() + 38.0, rect.center().y),
                Align2::LEFT_CENTER,
                page.title(),
                FontId::proportional(14.0),
                color,
            );
            if resp.clicked() {
                self.page = page;
            }
            ui.add_space(2.0);
        }
    }

    fn content(&mut self, ui: &mut Ui, p: &Pal, st: &Option<Snapshot>) {
        ui.label(RichText::new(self.page.title()).family(semibold()).size(22.0));
        ui.add_space(14.0);

        if st.is_none() {
            card(ui, p, |ui| {
                row(ui, p, tr("Traverse n'est pas lancé"), Some(tr("Le partage souris/clavier est arrêté.")), |ui| {
                    if button(ui, p, tr("Lancer"), true).clicked() {
                        if let Ok(exe) = std::env::current_exe() {
                            let _ = std::process::Command::new(exe).spawn();
                        }
                    }
                });
            });
        }
        let st = st.clone().unwrap_or_default();

        match self.page {
            Page::General => {
                card(ui, p, |ui| {
                    let mut flip = false;
                    let sub = if st.enabled {
                        tr("Souris, clavier, presse-papier… Le basculer ici le bascule aussi sur l'autre ordinateur.")
                    } else {
                        tr("En pause : on reste connecté mais plus rien ne passe d'un ordinateur à l'autre.")
                    };
                    row(ui, p, tr("Traverse activé"), Some(sub), |ui| flip = toggle(ui, p, st.enabled));
                    if flip {
                        ctl::request(if st.enabled { "enabled=0" } else { "enabled=1" });
                        self.flash = Some((if st.enabled { tr("Traverse en pause") } else { tr("Traverse activé") }.into(), Instant::now()));
                    }
                });
                card(ui, p, |ui| {
                    let current_lang = if st.lang.is_empty() { "auto" } else { st.lang.as_str() };
                    let name = crate::i18n::LANGS.iter().find(|(c, _)| *c == current_lang).map(|(_, n)| *n).unwrap_or(tr("Automatique (langue du système)"));
                    let mut pick = None;
                    row(ui, p, tr("Langue"), None, |ui| {
                        egui::ComboBox::from_id_salt("lang").selected_text(name).width(220.0).show_ui(ui, |ui| {
                            if ui.selectable_label(current_lang == "auto", tr("Automatique (langue du système)")).clicked() {
                                pick = Some("auto");
                            }
                            for (c, n) in crate::i18n::LANGS {
                                if ui.selectable_label(current_lang == c, n).clicked() {
                                    pick = Some(c);
                                }
                            }
                        });
                    });
                    if let Some(c) = pick {
                        ctl::request(&format!("lang={c}"));
                    }
                    separator(ui, p);
                    let mut again = false;
                    row(ui, p, tr("Configuration de départ"), Some(tr("Refaire les étapes du premier lancement.")), |ui| {
                        again = button(ui, p, tr("Relancer"), false).clicked();
                    });
                    if again {
                        self.wizard_step = 0;
                        ctl::request("setup-again");
                    }
                });
                card(ui, p, |ui| {
                    let current = match self.cfg.theme.as_str() {
                        "light" => 1,
                        "dark" => 2,
                        _ => 0,
                    };
                    let mut chosen = None;
                    row(ui, p, tr("Apparence"), None, |ui| chosen = segmented(ui, p, &[tr("Système"), tr("Clair"), tr("Sombre")], current));
                    if let Some(i) = chosen {
                        self.cfg.theme = ["system", "light", "dark"][i].into();
                        self.save(tr("Apparence enregistrée"));
                    }
                    separator(ui, p);
                    let mut flip = false;
                    row(ui, p, tr("Lancer au démarrage"), Some(tr("Traverse démarre avec l'ordinateur.")), |ui| {
                        flip = toggle(ui, p, st.autostart)
                    });
                    if flip {
                        ctl::request(if st.autostart { "autostart=0" } else { "autostart=1" });
                    }
                });
                card(ui, p, |ui| {
                    let mut commit = false;
                    row(ui, p, tr("Nom de cet appareil"), Some(tr("Affiché sur l'autre ordinateur.")), |ui| {
                        let r = field(ui, p, &mut self.name, 210.0, tr("Nom"), false);
                        commit = r.lost_focus();
                    });
                    let name = self.name.trim().to_string();
                    if commit && !name.is_empty() && name != self.cfg.name {
                        self.cfg.name = name;
                        self.save(tr("Nom enregistré"));
                    }
                });
                card(ui, p, |ui| {
                    let mut flip_clip = false;
                    row(ui, p, tr("Presse-papier partagé"), Some(tr("Texte, images et fichiers copiés sur un ordinateur se collent sur l'autre.")), |ui| {
                        flip_clip = toggle(ui, p, self.cfg.clipboard)
                    });
                    if flip_clip {
                        self.cfg.clipboard = !self.cfg.clipboard;
                        self.save(if self.cfg.clipboard { tr("Presse-papier partagé activé") } else { tr("Presse-papier partagé désactivé") });
                    }
                    separator(ui, p);
                    let mut flip_lock = false;
                    row(ui, p, tr("Verrouillage et veille synchronisés"), Some(tr("Verrouiller ou mettre en veille un ordinateur fait pareil sur l'autre.")), |ui| {
                        flip_lock = toggle(ui, p, self.cfg.lock_sync)
                    });
                    if flip_lock {
                        self.cfg.lock_sync = !self.cfg.lock_sync;
                        self.save(if self.cfg.lock_sync { tr("Synchronisation activée") } else { tr("Synchronisation désactivée") });
                    }
                    separator(ui, p);
                    let mut flip_awake = false;
                    row(ui, p, tr("Ne jamais mettre en veille"), Some(tr("Cet ordinateur ne se met plus en veille et l'écran ne s'éteint plus tout seul.")), |ui| {
                        flip_awake = toggle(ui, p, self.cfg.never_sleep)
                    });
                    if flip_awake {
                        self.cfg.never_sleep = !self.cfg.never_sleep;
                        self.save(tr("Réglage enregistré"));
                    }
                    separator(ui, p);
                    let mut flip_files = false;
                    row(ui, p, tr("Glisser des fichiers"), Some(tr("Un fichier glissé contre le bord arrive dans Téléchargements sur l'autre ordinateur.")), |ui| {
                        flip_files = toggle(ui, p, self.cfg.drop_files)
                    });
                    if flip_files {
                        self.cfg.drop_files = !self.cfg.drop_files;
                        self.save(tr("Réglage enregistré"));
                    }
                    if self.cfg.drop_files {
                        separator(ui, p);
                        let mut choice = None;
                        row(ui, p, tr("Dossier des fichiers reçus"), Some(&st.drop_dir), |ui| {
                            if button(ui, p, tr("Choisir…"), false).clicked() {
                                choice = Some("pick");
                            }
                            if button(ui, p, tr("Bureau"), false).clicked() {
                                choice = Some("desktop");
                            }
                            if button(ui, p, tr("Téléchargements"), false).clicked() {
                                choice = Some("");
                            }
                        });
                        match choice {
                            Some("pick") => {
                                let out = self.picked.clone();
                                let title = tr("Où ranger les fichiers reçus ?").replace('\'', "''");
                                std::thread::spawn(move || {
                                    use std::os::windows::process::CommandExt;
                                    let script = format!(
                                        "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Add-Type -AssemblyName System.Windows.Forms; \
                                         $d = New-Object System.Windows.Forms.FolderBrowserDialog; $d.Description = '{title}'; \
                                         if ($d.ShowDialog() -eq 'OK') {{ [Console]::Out.Write($d.SelectedPath) }}"
                                    );
                                    let r = std::process::Command::new("powershell")
                                        .args(["-NoProfile", "-STA", "-Command", &script])
                                        .creation_flags(0x0800_0000)
                                        .output();
                                    if let Ok(o) = r {
                                        let path = String::from_utf8_lossy(&o.stdout).trim().to_string();
                                        if !path.is_empty() {
                                            *out.lock().unwrap() = Some(path);
                                        }
                                    }
                                });
                            }
                            Some(d) => {
                                self.cfg.drop_dir = if d == "desktop" {
                                    config::home().join("Desktop").display().to_string()
                                } else {
                                    String::new()
                                };
                                self.save(tr("Dossier enregistré"));
                            }
                            None => {}
                        }
                        let picked = self.picked.lock().unwrap().take();
                        if let Some(path) = picked {
                            self.cfg.drop_dir = path;
                            self.save(tr("Dossier enregistré"));
                        }
                    }
                    separator(ui, p);
                    let mut flip_links = false;
                    row(ui, p, tr("Glisser des liens"), Some(tr("Un lien ou le cadenas de la barre d'adresse glissé contre le bord ouvre la page sur l'autre ordinateur.")), |ui| {
                        flip_links = toggle(ui, p, self.cfg.drop_links)
                    });
                    if flip_links {
                        self.cfg.drop_links = !self.cfg.drop_links;
                        self.save(tr("Réglage enregistré"));
                    }
                });
            }
            Page::Devices => {
                card(ui, p, |ui| {
                    row(ui, p, tr("État"), None, |ui| {
                        ui.label(RichText::new(if st.text.is_empty() { "—" } else { st.text.as_str() }).color(p.sub));
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                        let c = if st.connected { Color32::from_rgb(52, 199, 89) } else { p.sub };
                        ui.painter().circle_filled(r.center(), 4.5, c);
                    });
                });
                card(ui, p, |ui| {
                    ui.add_space(10.0);
                    ui.label(RichText::new(tr("Mes ordinateurs")).color(p.sub).size(12.5));
                    ui.add_space(4.0);
                    if st.peers.is_empty() {
                        row(ui, p, tr("Aucun pour l'instant"), Some(tr("Connecte un ordinateur de la liste ci-dessous (jusqu'à 4, un par côté de l'écran).")), |_| {});
                    }
                    let mut set_edge = None;
                    let mut forget = None;
                    for (i, (edge, code, online, name)) in st.peers.iter().enumerate() {
                        if i > 0 {
                            separator(ui, p);
                        }
                        let sub = if *online { tr("Connecté — choisis de quel côté de l'écran il se trouve.") } else { tr("Hors ligne") };
                        row(ui, p, name, Some(sub), |ui| {
                            if button(ui, p, tr("Oublier"), false).clicked() {
                                forget = Some(code.clone());
                            }
                            ui.add_space(6.0);
                            let cur = ["left", "right", "top", "bottom"].iter().position(|e| e == edge).unwrap_or(1);
                            if let Some(k) = segmented(ui, p, &[tr("Gauche"), tr("Droite"), tr("Haut"), tr("Bas")], cur) {
                                set_edge = Some((code.clone(), ["left", "right", "top", "bottom"][k]));
                            }
                            ui.add_space(6.0);
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                            let c = if *online { Color32::from_rgb(52, 199, 89) } else { p.sub };
                            ui.painter().circle_filled(r.center(), 4.5, c);
                        });
                    }
                    if let Some((code, edge)) = set_edge {
                        ctl::request(&format!("peer-edge={code}|{edge}"));
                        self.flash = Some((tr("Place enregistrée (aussi sur l'autre ordinateur)").into(), Instant::now()));
                    }
                    if let Some(code) = forget {
                        ctl::request(&format!("peer-forget={code}"));
                        self.flash = Some((tr("Ordinateur oublié").into(), Instant::now()));
                    }
                    ui.add_space(8.0);
                });
                card(ui, p, |ui| {
                    ui.add_space(10.0);
                    ui.label(RichText::new(tr("Sur ce réseau")).color(p.sub).size(12.5));
                    ui.add_space(4.0);
                    let others: Vec<_> = st.devices.iter().filter(|d| !d.2).collect();
                    if others.is_empty() {
                        row(ui, p, tr("Aucun autre ordinateur trouvé"), Some(tr("Lance Traverse sur l'autre ordinateur (même Wi-Fi ou même box).")), |_| {});
                    }
                    let mut ask = None;
                    for (i, (id, os, _, name)) in others.iter().enumerate() {
                        if i > 0 {
                            separator(ui, p);
                        }
                        let sub = crate::i18n::trf("{} — clique sur Connecter, puis accepte sur cet ordinateur", &[os]);
                        row(ui, p, name, Some(&sub), |ui| {
                            if button(ui, p, tr("Connecter"), true).clicked() {
                                ask = Some(*id);
                            }
                        });
                    }
                    if let Some(id) = ask {
                        ctl::request(&format!("pair-request={id}"));
                    }
                    if !st.pair_msg.is_empty() {
                        ui.label(RichText::new(&st.pair_msg).color(p.accent).size(12.5));
                    }
                    ui.add_space(8.0);
                });
                card(ui, p, |ui| {
                    let code = display_code(&self.cfg.code);
                    let mut copy = false;
                    row(ui, p, tr("Code de cet appareil"), Some(tr("À taper sur l'autre ordinateur.")), |ui| {
                        copy = button(ui, p, tr("Copier"), false).clicked();
                        ui.add_space(6.0);
                        ui.label(RichText::new(&code).family(FontFamily::Monospace).size(17.0).color(p.text));
                    });
                    if copy {
                        ui.ctx().copy_text(code.clone());
                        self.flash = Some((tr("Code copié").into(), Instant::now()));
                    }
                    separator(ui, p);
                    let mut regen = false;
                    row(ui, p, tr("Nouveau code"), Some(tr("Les appareils déjà appairés devront retaper le code.")), |ui| {
                        regen = button(ui, p, tr("Générer"), false).clicked();
                    });
                    if regen {
                        self.cfg.code = config::new_code();
                        self.save(tr("Nouveau code généré"));
                    }
                });
                card(ui, p, |ui| {
                    let mut pair = false;
                    let sub = tr("Autre méthode : tape le code affiché dans ses réglages, onglet Appareils.");
                    row(ui, p, tr("Code d'un autre ordinateur"), Some(sub), |ui| {
                        pair = button(ui, p, tr("Ajouter"), true).clicked();
                        let r = field(ui, p, &mut self.other, 140.0, "ABCD-EFGH", true);
                        if r.changed() {
                            // Majuscules, 8 caractères max, tiret automatique après le 4e.
                            self.other = format_code_input(&self.other);
                            set_cursor_end(ui, r.id, self.other.chars().count());
                        }
                        pair |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    });
                    if pair && !self.other.is_empty() {
                        ctl::request(&format!("peer-add={}", normalize_code(&self.other)));
                        self.other.clear();
                    }
                });
                card(ui, p, |ui| {
                    let mine = if st.ip.is_empty() {
                        tr("Facultatif, si les ordinateurs ne se trouvent pas tout seuls.").to_string()
                    } else {
                        crate::i18n::trf("Facultatif, si les ordinateurs ne se trouvent pas tout seuls. Cet ordinateur : {}", &[&st.ip])
                    };
                    let mut commit = false;
                    row(ui, p, tr("Adresse IP de l'autre appareil"), Some(&mine), |ui| {
                        let r = field(ui, p, &mut self.peer_ip, 150.0, "192.168.1.20", true);
                        commit = r.lost_focus();
                    });
                    let ip = self.peer_ip.trim().to_string();
                    if commit && ip != self.cfg.peer_ip {
                        if ip.is_empty() || ip.parse::<std::net::Ipv4Addr>().is_ok() {
                            self.cfg.peer_ip = ip;
                            self.save(tr("Adresse enregistrée"));
                        } else {
                            self.flash = Some((tr("Adresse invalide (ex. 192.168.1.20)").into(), Instant::now()));
                        }
                    }
                });
            }
            Page::Passage => {
                card(ui, p, |ui| {
                    ui.add_space(10.0);
                    ui.label(RichText::new(tr("Côté de chaque ordinateur")).color(p.sub).size(12.5));
                    ui.add_space(4.0);
                    if st.peers.is_empty() {
                        let mut open = false;
                        row(ui, p, tr("Aucun ordinateur connecté"), Some(tr("Connecte d'abord un ordinateur dans Appareils.")), |ui| {
                            open = button(ui, p, tr("Ouvrir"), false).clicked();
                        });
                        if open {
                            self.page = Page::Devices;
                        }
                    }
                    let mut set_edge = None;
                    for (i, (edge, code, online, name)) in st.peers.iter().enumerate() {
                        if i > 0 {
                            separator(ui, p);
                        }
                        row(ui, p, name, Some(if *online { tr("Connecté") } else { tr("Hors ligne") }), |ui| {
                            let cur = ["left", "right", "top", "bottom"].iter().position(|e| e == edge).unwrap_or(1);
                            if let Some(k) = segmented(ui, p, &[tr("Gauche"), tr("Droite"), tr("Haut"), tr("Bas")], cur) {
                                set_edge = Some((code.clone(), ["left", "right", "top", "bottom"][k]));
                            }
                        });
                    }
                    if let Some((code, edge)) = set_edge {
                        ctl::request(&format!("peer-edge={code}|{edge}"));
                        self.flash = Some((tr("Place enregistrée (aussi sur l'autre ordinateur)").into(), Instant::now()));
                    }
                    ui.add_space(8.0);
                });
                card(ui, p, |ui| {
                    let mut done = false;
                    let mut hold = self.cfg.hold;
                    row(ui, p, tr("Temps de poussée"), Some(tr("Durée à forcer contre le bord avant de passer (0,2 à 10 s).")), |ui| {
                        ui.label(RichText::new(secs(hold)).color(p.text).family(FontFamily::Monospace).size(14.0));
                        ui.add_space(4.0);
                        let r = slider(ui, p, &mut hold, 0.2, 10.0, 200.0);
                        done = r.drag_stopped() || r.clicked();
                    });
                    self.cfg.hold = hold;
                    if done {
                        self.save(tr("Durée enregistrée"));
                    }
                    separator(ui, p);
                    self.panic_row(ui, p);
                    separator(ui, p);
                    row(ui, p, tr("Jeux"), Some(tr("Désactivé quand un jeu cache ou bloque la souris.")), |_| {});
                });
                card(ui, p, |ui| {
                    let mut flip = false;
                    row(ui, p, tr("Raccourcis traduits"), Some(tr("Avec le clavier d'un PC sur un Mac (ou l'inverse), les raccourcis font la même chose.")), |ui| {
                        flip = toggle(ui, p, self.cfg.translate_shortcuts)
                    });
                    if flip {
                        self.cfg.translate_shortcuts = !self.cfg.translate_shortcuts;
                        self.save(tr("Réglage enregistré"));
                    }
                    if self.cfg.translate_shortcuts {
                        for (win, mac) in crate::shortcuts::LIST {
                            separator(ui, p);
                            row(ui, p, tr(win), None, |ui| {
                                ui.label(RichText::new(tr(mac)).color(p.sub));
                                ui.label(RichText::new("→").color(p.sub));
                            });
                        }
                    }
                });
                card(ui, p, |ui| {
                    let mut flip_full = false;
                    row(ui, p, tr("Pas de passage en plein écran"), Some(tr("Jeux (Roblox, Valorant…) et vidéos en plein écran : la souris ne change jamais d'ordinateur.")), |ui| {
                        flip_full = toggle(ui, p, self.cfg.block_fullscreen)
                    });
                    if flip_full {
                        self.cfg.block_fullscreen = !self.cfg.block_fullscreen;
                        self.save(tr("Réglage enregistré"));
                    }
                    separator(ui, p);
                    let mut commit = false;
                    row(ui, p, tr("Applis exclues"), Some(tr("Jamais de passage quand l'une d'elles est au premier plan. Noms séparés par des virgules.")), |ui| {
                        let r = field(ui, p, &mut self.exclude, 220.0, "valorant, photoshop", false);
                        commit = r.lost_focus();
                    });
                    let ex = self.exclude.trim().to_string();
                    if commit && ex != self.cfg.exclude {
                        self.cfg.exclude = ex;
                        self.save(tr("Applis exclues enregistrées"));
                    }
                });
            }
            Page::Update => {
                card(ui, p, |ui| {
                    row(ui, p, tr("Version installée"), None, |ui| {
                        ui.label(RichText::new(format!("v{}", env!("CARGO_PKG_VERSION"))).color(p.sub));
                    });
                    separator(ui, p);
                    let mut check = false;
                    row(ui, p, tr("Mises à jour automatiques"), Some(if st.update.is_empty() { tr("Vérifiées toutes les heures.") } else { &st.update }), |ui| {
                        check = button(ui, p, tr("Rechercher"), false).clicked();
                    });
                    if check {
                        ctl::request("update");
                    }
                });
            }
            Page::About => {
                card(ui, p, |ui| {
                    ui.add_space(12.0);
                    ui.label(RichText::new("Traverse").family(semibold()).size(17.0));
                    ui.label(RichText::new(crate::i18n::trf("Version {}", &[env!("CARGO_PKG_VERSION")])).color(p.sub));
                    ui.add_space(6.0);
                    ui.label(tr("Une souris et un clavier pour plusieurs ordinateurs. Pousse la souris contre le bord choisi : elle passe sur l'autre écran."));
                    ui.add_space(6.0);
                    ui.label(RichText::new(crate::i18n::trf("Réglages et journal : {}", &[&config::dir().display().to_string()])).color(p.sub).size(12.0));
                    ui.add_space(12.0);
                });
                card(ui, p, |ui| {
                    let mut go = false;
                    row(ui, p, tr("Désinstaller Traverse"), Some(tr("Retire l'appli de cet ordinateur. Tes réglages sont gardés.")), |ui| {
                        go = button(ui, p, tr("Désinstaller…"), false).clicked();
                    });
                    if go {
                        ctl::request("uninstall");
                    }
                });
            }
        }

        if let Some((msg, t)) = &self.flash {
            if t.elapsed() < Duration::from_secs(3) {
                ui.label(RichText::new(msg).color(p.sub).size(12.5));
            } else {
                self.flash = None;
            }
        }
    }
}

/// Ligne de choix pleine largeur (cochée si choisie). Renvoie vrai si cliquée.
fn choice_row(ui: &mut Ui, p: &Pal, text: &str, selected: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), Sense::click());
    let fill = if selected {
        p.accent.gamma_multiply(0.16)
    } else if resp.hovered() {
        p.hover
    } else {
        p.card
    };
    ui.painter().rect_filled(r, 9.0, fill);
    if selected {
        ui.painter().rect_stroke(r, 9.0, Stroke::new(1.2, p.accent), egui::StrokeKind::Inside);
    }
    ui.painter().text(Pos2::new(r.left() + 14.0, r.center().y), Align2::LEFT_CENTER, text, FontId::proportional(14.0), p.text);
    if selected {
        check_mark(ui.painter(), Pos2::new(r.right() - 22.0, r.center().y), p.accent);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Barre de titre Windows aux couleurs de l'appli (Windows 11 ; ignoré ailleurs).
fn style_title_bar(dark: bool, caption: Color32, text: Color32) -> bool {
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(hwnd: *mut std::ffi::c_void, attr: u32, value: *const std::ffi::c_void, size: u32) -> i32;
    }
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> *mut std::ffi::c_void;
    }
    let title: Vec<u16> = WINDOW_TITLE.encode_utf16().chain(Some(0)).collect();
    let rgb = |c: Color32| (c.r() as u32) | (c.g() as u32) << 8 | (c.b() as u32) << 16;
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd.is_null() {
            return false;
        }
        let dark_flag: i32 = dark as i32;
        // 20 : thème sombre des contrôles du cadre ; 35/36/34 : couleurs du titre, du texte, de la bordure.
        DwmSetWindowAttribute(hwnd, 20, &dark_flag as *const i32 as *const _, 4);
        for (attr, color) in [(35u32, rgb(caption)), (36, rgb(text)), (34, rgb(caption))] {
            DwmSetWindowAttribute(hwnd, attr, &color as *const u32 as *const _, 4);
        }
    }
    true
}

/// Logo couleur de Traverse (assets/logo-color.png), décodé une fois.
fn logo_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    const PNG: &[u8] = include_bytes!("../assets/logo-color.png");
    let mut dec = png::Decoder::new(PNG);
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let rgba: Vec<u8> = match info.color_type.samples() {
        4 => buf[..w * h * 4].to_vec(),
        3 => buf[..w * h * 3].chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        _ => return None,
    };
    let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
    Some(ctx.load_texture("logo-color", img, egui::TextureOptions::LINEAR))
}

/// Coche dessinée (rond plein + trait blanc) : ne dépend d'aucune police.
fn check_mark(painter: &egui::Painter, c: Pos2, color: Color32) {
    painter.circle_filled(c, 9.0, color);
    let pts = vec![c + Vec2::new(-4.2, 0.2), c + Vec2::new(-1.2, 3.2), c + Vec2::new(4.4, -3.0)];
    painter.add(egui::Shape::line(pts, Stroke::new(1.8, Color32::WHITE)));
}

/// Grand bouton principal sur toute la largeur.
fn wide_button(ui: &mut Ui, p: &Pal, text: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::click());
    let fill = if resp.hovered() { p.accent.gamma_multiply(0.88) } else { p.accent };
    ui.painter().rect_filled(r, 9.0, fill);
    ui.painter().text(r.center(), Align2::CENTER_CENTER, text, FontId::proportional(15.0), Color32::WHITE);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Schéma cliquable : l'écran de cet ordinateur au centre, l'autre autour.
fn edge_picker(ui: &mut Ui, p: &Pal, current: Edge, label: &str, id: &str) -> Option<Edge> {
    let w = ui.available_width();
    let (area, _) = ui.allocate_exact_size(Vec2::new(w, 200.0), Sense::hover());
    let c = area.center();
    let me = Rect::from_center_size(c, Vec2::new(124.0, 78.0));
    let gap = 10.0;
    let side = Vec2::new(96.0, 64.0);
    let flat = Vec2::new(110.0, 40.0);
    let spots = [
        (Edge::Left, Rect::from_center_size(Pos2::new(me.left() - gap - side.x / 2.0, c.y), side)),
        (Edge::Right, Rect::from_center_size(Pos2::new(me.right() + gap + side.x / 2.0, c.y), side)),
        (Edge::Top, Rect::from_center_size(Pos2::new(c.x, me.top() - gap - flat.y / 2.0), flat)),
        (Edge::Bottom, Rect::from_center_size(Pos2::new(c.x, me.bottom() + gap + flat.y / 2.0), flat)),
    ];
    let mut out = None;
    for (edge, r) in spots {
        let resp = ui.interact(r, egui::Id::new(("edge", id, edge as u8)), Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        if edge == current {
            ui.painter().rect_filled(r, 8.0, p.accent.gamma_multiply(0.16));
            ui.painter().rect_stroke(r, 8.0, Stroke::new(1.5, p.accent), egui::StrokeKind::Inside);
            ui.painter().text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(12.5), p.accent);
        } else {
            let fill = if resp.hovered() { p.hover } else { Color32::TRANSPARENT };
            ui.painter().rect_filled(r, 8.0, fill);
            ui.painter().rect_stroke(r, 8.0, Stroke::new(1.0, p.sep), egui::StrokeKind::Inside);
        }
        if resp.clicked() {
            out = Some(edge);
        }
    }
    ui.painter().rect_filled(me.translate(Vec2::new(0.0, 1.0)), 8.0, Color32::from_black_alpha(25));
    ui.painter().rect_filled(me, 8.0, p.ctrl);
    ui.painter().text(me.center(), Align2::CENTER_CENTER, tr("Cet écran"), FontId::proportional(13.0), p.text);
    out
}

impl eframe::App for Settings {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let dark = match self.cfg.theme.as_str() {
            "dark" => true,
            "light" => false,
            _ => ctx.system_theme() == Some(egui::Theme::Dark),
        };
        let p = pal(dark);
        if self.title_styled != Some(dark) && style_title_bar(dark, p.sidebar, p.text) {
            self.title_styled = Some(dark);
        }
        if self.last_dark != Some(dark) {
            self.last_dark = Some(dark);
            apply_style(&ctx, &p);
            let t = if dark { egui::SystemTheme::Dark } else { egui::SystemTheme::Light };
            ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(t));
        }
        let st = self.status.lock().unwrap().clone();
        if let Some(s) = &st {
            if !s.lang.is_empty() && s.lang != self.lang_seen {
                self.lang_seen = s.lang.clone();
                crate::i18n::set_lang(&s.lang);
            }
            if self.narrow != Some(!s.setup_done) {
                self.narrow = Some(!s.setup_done);
                let size = if s.setup_done { [780.0, 520.0] } else { [480.0, 700.0] };
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size.into()));
            }
            if !s.setup_done {
                egui::CentralPanel::default()
                    .frame(Frame::default().fill(p.bg).inner_margin(Margin { left: 24, right: 24, top: 24, bottom: 20 }))
                    .show(ui, |ui| egui::ScrollArea::vertical().show(ui, |ui| self.wizard(ui, &p, s)));
                return;
            }
        }

        egui::Panel::left("categories")
            .exact_size(210.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::default().fill(p.sidebar).inner_margin(Margin { left: 10, right: 10, top: 14, bottom: 10 }))
            .show(ui, |ui| self.sidebar(ui, &p));
        egui::CentralPanel::default()
            .frame(Frame::default().fill(p.bg).inner_margin(Margin { left: 28, right: 28, top: 22, bottom: 16 }))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.content(ui, &p, &st));
            });
    }
}

pub fn run() {
    let cfg = Config::load();
    crate::i18n::set_lang(&cfg.lang);
    let status: Arc<Mutex<Option<Snapshot>>> = Arc::new(Mutex::new(ctl::request("status").map(|s| Snapshot::decode(&s))));
    let icon = egui::IconData { rgba: APP_ICON_64.to_vec(), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(WINDOW_TITLE)
            .with_inner_size(if cfg.setup_done { [780.0, 520.0] } else { [480.0, 700.0] })
            .with_min_inner_size([460.0, 440.0])
            .with_icon(Arc::new(icon)),
        ..Default::default()
    };
    let st = status.clone();
    let setup_done = cfg.setup_done;
    let start_page = if std::env::args().any(|a| a == "--devices") { Page::Devices } else { Page::General };
    let r = eframe::run_native(
        "Traverse",
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            // État de l'appli rafraîchi chaque seconde, hors du fil d'affichage.
            let ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || loop {
                let s = ctl::request("status").map(|s| Snapshot::decode(&s));
                *st.lock().unwrap() = s;
                ctx.request_repaint();
                std::thread::sleep(Duration::from_secs(1));
            });
            Ok(Box::new(Settings {
                name: cfg.name.clone(),
                peer_ip: cfg.peer_ip.clone(),
                wizard_step: 0,
                lang_seen: String::new(),
                title_styled: None,
                logo: None,
                mark: None,
                picked: Default::default(),
                narrow: Some(!setup_done),
                exclude: cfg.exclude.clone(),
                cfg,
                page: start_page,
                other: String::new(),
                status,
                flash: None,
                last_dark: None,
                recording: false,
                panic_err: None,
            }))
        }),
    );
    if let Err(e) = r {
        config::log(&format!("réglages : {e}"));
    }
}
