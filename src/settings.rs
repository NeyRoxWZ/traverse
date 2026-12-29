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
    News,
    General,
    Devices,
    Passage,
    Snippets,
    Sound,
    Update,
    About,
}

impl Page {
    const ALL: [Page; 7] = [Page::General, Page::Devices, Page::Passage, Page::Snippets, Page::Sound, Page::Update, Page::About];

    fn title(self) -> &'static str {
        match self {
            Page::News => tr("What's new"),
            Page::General => tr("General"),
            Page::Devices => tr("Devices"),
            Page::Passage => tr("Switching"),
            Page::Snippets => tr("Text shortcuts"),
            Page::Sound => tr("Sound"),
            Page::Update => tr("Updates"),
            Page::About => tr("About"),
        }
    }

    fn tint(self) -> Color32 {
        match self {
            Page::News => Color32::from_rgb(255, 159, 10),
            Page::General => Color32::from_rgb(142, 142, 147),
            Page::Devices => Color32::from_rgb(10, 132, 255),
            Page::Passage => Color32::from_rgb(52, 199, 89),
            Page::Snippets => Color32::from_rgb(48, 176, 199),
            Page::Sound => Color32::from_rgb(255, 55, 95),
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

fn load_font(windir: &str, candidates: &[(&str, u32)]) -> Option<FontData> {
    for &(file, wanted) in candidates {
        let Ok(bytes) = std::fs::read(format!(r"{windir}\Fonts\{file}")) else { continue };
        let index = if bytes.get(..4) == Some(b"ttcf") && bytes.len() >= 12 {
            let count = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
            if wanted < count { wanted } else { 0 }
        } else {
            0
        };
        return Some(FontData::from_blob(Arc::new(bytes), index));
    }
    None
}

fn build_fonts(hant: bool) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let mut regular = false;
    if let Ok(b) = std::fs::read(format!(r"{windir}\Fonts\segoeui.ttf")) {
        fonts.font_data.insert("segoe".into(), Arc::new(FontData::from_owned(b)));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
        regular = true;
    }
    let cjk_regular: &[(&str, u32)] = if hant {
        &[("msjh.ttc", 1), ("msjh.ttf", 0), ("msyh.ttc", 1), ("msyh.ttf", 0), ("simhei.ttf", 0), ("simsun.ttc", 0)]
    } else {
        &[("msyh.ttc", 1), ("msyh.ttf", 0), ("msjh.ttc", 1), ("msjh.ttf", 0), ("simhei.ttf", 0), ("simsun.ttc", 0)]
    };
    let has_cjk = if let Some(fd) = load_font(&windir, cjk_regular) {
        fonts.font_data.insert("cjk".into(), Arc::new(fd));
        let prop = fonts.families.entry(FontFamily::Proportional).or_default();
        prop.insert(usize::from(regular).min(prop.len()), "cjk".into());
        let mono = fonts.families.entry(FontFamily::Monospace).or_default();
        mono.insert(1.min(mono.len()), "cjk".into());
        true
    } else {
        false
    };
    let mut sb = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut has_sb = false;
    if let Ok(b) = std::fs::read(format!(r"{windir}\Fonts\seguisb.ttf")) {
        fonts.font_data.insert("segoe-sb".into(), Arc::new(FontData::from_owned(b)));
        sb.insert(0, "segoe-sb".into());
        has_sb = true;
    }
    let cjk_bold: &[(&str, u32)] = if hant {
        &[("msjhbd.ttc", 1), ("msjhbd.ttf", 0), ("msyhbd.ttc", 1), ("msyhbd.ttf", 0)]
    } else {
        &[("msyhbd.ttc", 1), ("msyhbd.ttf", 0), ("msjhbd.ttc", 1), ("msjhbd.ttf", 0)]
    };
    if let Some(fd) = load_font(&windir, cjk_bold) {
        fonts.font_data.insert("cjk-bold".into(), Arc::new(fd));
        let pos = usize::from(has_sb) + usize::from(regular && !has_sb);
        sb.insert(pos.min(sb.len()), "cjk-bold".into());
    } else if !has_cjk && regular {
        // pas de semi-gras ni CJK : on garde la police normale
    }
    fonts.families.insert(semibold(), sb);
    fonts
}

fn setup_fonts(ctx: &egui::Context) {
    ctx.set_fonts(build_fonts(crate::i18n::current_lang() == "zh-Hant"));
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
        Page::News => {
            // Étoile à quatre branches.
            let pts = vec![p(0.0, -7.0), p(1.8, -1.8), p(7.0, 0.0), p(1.8, 1.8), p(0.0, 7.0), p(-1.8, 1.8), p(-7.0, 0.0), p(-1.8, -1.8)];
            painter.add(egui::Shape::convex_polygon(pts, c, Stroke::NONE));
        }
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
        Page::Snippets => {
            // Texte et curseur.
            painter.line_segment([p(-6.5, -4.0), p(1.5, -4.0)], s);
            painter.line_segment([p(-6.5, 0.0), p(1.5, 0.0)], s);
            painter.line_segment([p(-6.5, 4.0), p(-1.0, 4.0)], s);
            painter.line_segment([p(5.0, -6.0), p(5.0, 6.0)], s);
        }
        Page::Sound => {
            // Haut-parleur et deux ondes.
            let body = vec![p(-6.5, -2.0), p(-3.5, -2.0), p(0.0, -5.5), p(0.0, 5.5), p(-3.5, 2.0), p(-6.5, 2.0)];
            painter.add(egui::Shape::convex_polygon(body, c, Stroke::NONE));
            painter.line_segment([p(2.5, -2.0), p(2.5, 2.0)], s);
            painter.line_segment([p(5.0, -4.5), p(5.0, 4.5)], s);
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

/// Réglage à montrer après « Régler » dans les nouveautés : (repère, depuis quand, déjà défilé).
static FOCUS: Mutex<Option<(String, Instant, bool)>> = Mutex::new(None);

/// Repère d'un réglage : si on y est mené, on descend jusqu'à lui et on le surligne un instant.
fn mark(ui: &mut Ui, p: &Pal, key: &str) {
    let mut f = FOCUS.lock().unwrap();
    let Some((k, t, scrolled)) = f.as_mut() else { return };
    if k != key {
        return;
    }
    let age = t.elapsed().as_secs_f32();
    if age > 3.0 {
        *f = None;
        return;
    }
    if !*scrolled {
        ui.scroll_to_cursor(Some(egui::Align::Center));
        *scrolled = true;
    }
    let alpha = (1.0 - (age - 2.0).max(0.0)).clamp(0.0, 1.0) * 0.22;
    let top = ui.cursor().min;
    ui.painter().rect_filled(Rect::from_min_size(top - Vec2::new(8.0, 0.0), Vec2::new(ui.available_width() + 16.0, 52.0)), 10.0, p.accent.gamma_multiply(alpha));
    ui.ctx().request_repaint();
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
    // Le contrôle (même vide) ne doit pas faire remonter la suite par-dessus la ligne.
    ui.advance_cursor_after_rect(rect);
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
    field_id(ui, p, text, width, hint, mono, egui::Id::new(("field", hint, width as i32)))
}

/// Comme `field`, avec un identifiant donné (plusieurs champs pareils dans une liste).
fn field_id(ui: &mut Ui, p: &Pal, text: &mut String, width: f32, hint: &str, mono: bool, id: egui::Id) -> Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::hover());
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
        .horizontal_align(Align::LEFT)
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
            ui.painter().rect_filled(seg, 5.0, p.ctrl_sel);
        } else if resp.hovered() {
            ui.painter().rect_filled(seg, 5.0, p.ctrl_sel.gamma_multiply(0.45));
        }
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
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
    /// Dernier défilement (la barre ne s'affiche que pendant).
    scrolled_at: Option<Instant>,
    /// Date du config.txt déjà lu (réglages partagés changés par un autre ordinateur).
    cfg_mtime: Option<std::time::SystemTime>,
    status: Arc<Mutex<Option<Snapshot>>>,
    flash: Option<(String, Instant)>,
    /// Installation d'une mise à jour lancée : écran d'attente pendant le redémarrage.
    installing: Option<Instant>,
    last_dark: Option<bool>,
    /// Enregistrement de la touche panique en cours (+ erreur éventuelle).
    recording: bool,
    panic_err: Option<String>,
    /// Enregistrement du raccourci « changer d'ordinateur » en cours.
    recording_switch: bool,
    /// Nom du profil à enregistrer.
    new_profile: String,
    /// Raccourcis texte en cours d'édition (mot-clé, texte), chargés à l'ouverture de la page.
    snips: Option<Vec<(String, String)>>,
}

const RED: Color32 = Color32::from_rgb(255, 69, 58);

/// État partagé avec le fil de rafraîchissement (pour réagir tout de suite après un clic).
static LIVE: std::sync::OnceLock<(Arc<Mutex<Option<Snapshot>>>, egui::Context)> = std::sync::OnceLock::new();

/// Côtés choisis à l'instant : affichés tels quels le temps que l'appli (et l'autre ordinateur) confirment.
static EDGE_CHOICE: Mutex<Vec<(String, String, Instant)>> = Mutex::new(Vec::new());

fn keep_choices(s: &mut Snapshot) {
    let mut o = EDGE_CHOICE.lock().unwrap();
    o.retain(|(_, _, t)| t.elapsed() < Duration::from_millis(2500));
    for (code, edge, _) in o.iter() {
        for peer in s.peers.iter_mut().filter(|p| &p.1 == code) {
            peer.0 = edge.clone();
        }
    }
}

/// Envoie une commande à l'appli, met l'écran à jour sans attendre, puis relit l'état aussitôt.
fn cmd(c: &str) -> Option<String> {
    let r = ctl::request(c);
    let Some((status, ctx)) = LIVE.get() else { return r };
    if let Some((code, edge)) = c.strip_prefix("peer-edge=").and_then(|x| x.split_once('|')) {
        let mut o = EDGE_CHOICE.lock().unwrap();
        o.retain(|(c, _, _)| c != code);
        o.push((code.to_string(), edge.to_string(), Instant::now()));
        drop(o);
        if let Some(s) = status.lock().unwrap().as_mut() {
            keep_choices(s);
        }
    }
    ctx.request_repaint();
    let (status, ctx) = (status.clone(), ctx.clone());
    std::thread::spawn(move || {
        for ms in [40, 160, 450] {
            std::thread::sleep(Duration::from_millis(ms));
            if let Some(s) = ctl::request("status") {
                let mut snap = Snapshot::decode(&s);
                keep_choices(&mut snap);
                *status.lock().unwrap() = Some(snap);
                ctx.request_repaint();
            }
        }
    });
    r
}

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
    /// En-tête et boutons fixes ; seule la liste du milieu défile.
    fn wizard(&mut self, ui: &mut Ui, p: &Pal, st: &Snapshot) {
        // Windows : pas d'autorisation à donner, l'écran 2 est sauté.
        if self.wizard_step == 1 {
            self.wizard_step = 2;
        }
        let (n, total) = match self.wizard_step {
            0 => (1, 5),
            2 => (2, 5),
            3 => (3, 5),
            4 => (4, 5),
            _ => (5, 5),
        };
        if self.logo.is_none() {
            let img = egui::ColorImage::from_rgba_unmultiplied([64, 64], APP_ICON_64);
            self.logo = Some(ui.ctx().load_texture("logo", img, Default::default()));
        }
        const COL: f32 = 400.0;
        let full = ui.available_width();
        let width = full.min(COL);
        let side = ((full - width) / 2.0).max(0.0);
        let (title, sub) = match self.wizard_step {
            0 => (tr("Welcome to Traverse"), tr("One mouse and keyboard for all your computers. A few settings and you're ready.")),
            2 => (tr("Find your other computer"), tr("Install Traverse on the other computer (same Wi-Fi or router), then click Connect and accept over there.")),
            3 => (tr("Where is it?"), tr("Click the side of your screen where each computer is. The mouse will cross through that edge.")),
            4 => (tr("Your options"), tr("Choose what Traverse shares. You can change everything later in settings.")),
            _ => (tr("Final touches"), tr("Already set up for you: change anything, or click Finish.")),
        };

        // En-tête fixe.
        column(ui, side, width, |ui| {
            ui.vertical_centered(|ui| {
                if let Some(t) = &self.logo {
                    ui.add(egui::Image::new(t).fit_to_exact_size(Vec2::splat(52.0)));
                }
                ui.add_space(8.0);
                ui.label(RichText::new(crate::i18n::trf("Step {} of {}", &[&n.to_string(), &total.to_string()])).color(p.sub).size(12.0));
                ui.add_space(4.0);
                let dots = total as f32 * 28.0;
                let (r, _) = ui.allocate_exact_size(Vec2::new(dots, 6.0), Sense::hover());
                for i in 0..total {
                    let d = Rect::from_min_size(Pos2::new(r.left() + i as f32 * 28.0 + 3.0, r.top()), Vec2::new(22.0, 5.0));
                    ui.painter().rect_filled(d, 2.5, if i < n { p.accent } else { p.ctrl });
                }
                ui.add_space(14.0);
                ui.label(RichText::new(title).family(semibold()).size(22.0));
                ui.add_space(6.0);
                ui.label(RichText::new(sub).color(p.sub).size(13.5));
                ui.add_space(12.0);
            });
        });

        // Liste qui défile (barre fine collée au bord de la fenêtre).
        const FOOTER: f32 = 40.0 + 10.0 + 22.0;
        let list_h = (ui.available_height() - FOOTER - 14.0).max(80.0);
        let pad = side.min(120.0) as i8;
        egui::ScrollArea::vertical()
            .id_salt(("wizard", self.wizard_step))
            .auto_shrink([false, false])
            .max_height(list_h)
            .min_scrolled_height(list_h)
            .content_margin(Margin { left: pad, right: pad, top: 2, bottom: 2 })
            .show(ui, |ui| {
                ui.set_width(width);
                match self.wizard_step {
                    0 => {
                        let cur = if st.lang.is_empty() { "auto" } else { st.lang.as_str() };
                        let mut choices = vec![("auto", tr("Automatic (system language)"))];
                        choices.extend(crate::i18n::langs().iter().map(|(c, n)| (*c, *n)));
                        for (code, name) in choices {
                            if choice_row(ui, p, name, cur == code) {
                                cmd(&format!("lang={code}"));
                            }
                            ui.add_space(6.0);
                        }
                    }
                    2 => {
                        if st.devices.is_empty() {
                            ui.vertical_centered(|ui| {
                                ui.add_space(10.0);
                                ui.add(egui::Spinner::new());
                                ui.label(RichText::new(tr("No other computer with Traverse yet.")).color(p.sub));
                            });
                            ui.add_space(10.0);
                        }
                        let mut ask = None;
                        for (id, os, paired, name) in &st.devices {
                            card(ui, p, |ui| {
                                row(ui, p, name, Some(os), |ui| {
                                    if *paired {
                                        ui.label(RichText::new(tr("Connected")).color(Color32::from_rgb(52, 199, 89)));
                                    } else if button(ui, p, tr("Connect"), true).clicked() {
                                        ask = Some(*id);
                                    }
                                });
                            });
                        }
                        if let Some(id) = ask {
                            cmd(&format!("pair-request={id}"));
                        }
                        ui.vertical_centered(|ui| {
                            if !st.pair_msg.is_empty() {
                                ui.label(RichText::new(&st.pair_msg).color(p.accent).size(13.0));
                            }
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(crate::i18n::trf("This computer's code, if needed: {}", &[&display_code(&self.cfg.code)]))
                                    .color(p.sub)
                                    .size(12.5),
                            );
                        });
                    }
                    4 => self.sharing_card(ui, p, st, true),
                    5 => self.last_touches(ui, p),
                    _ => {
                        if st.peers.is_empty() {
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new(tr("You can add some later in Settings › Devices.")).color(p.sub));
                            });
                        }
                        let here = self.cfg.name.clone();
                        for (edge, code, _, name) in &st.peers {
                            card(ui, p, |ui| {
                                ui.add_space(10.0);
                                let w = ui.available_width();
                                let g = elided(ui, name, FontId::new(15.0, semibold()), p.text, w - 16.0);
                                let (r, _) = ui.allocate_exact_size(Vec2::new(w, g.size().y), Sense::hover());
                                ui.painter().galley(Pos2::new(r.center().x - g.size().x / 2.0, r.top()), g, p.text);
                                let cur = Edge::parse(edge).unwrap_or(Edge::Right);
                                if let Some(e) = edge_picker(ui, p, cur, name, code, &here) {
                                    cmd(&format!("peer-edge={code}|{}", e.name()));
                                }
                                ui.add_space(6.0);
                            });
                        }
                    }
                }
            });

        // Boutons fixes, toujours au même endroit.
        ui.add_space(14.0);
        let last = self.wizard_step >= 5;
        let label = if last {
            tr("Finish")
        } else if self.wizard_step == 2 && st.peers.is_empty() {
            tr("Skip")
        } else {
            tr("Next")
        };
        column(ui, side, width, |ui| {
            if wide_button(ui, p, label) {
                if last {
                    if std::env::args().any(|a| a == "--wizard" || a.starts_with("--wizard=")) {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    } else {
                        cmd("setup-done");
                    }
                } else {
                    self.wizard_step += 1;
                }
            }
            ui.add_space(10.0);
            let (r, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::hover());
            if self.wizard_step > 0 && text_link(ui, r, Align2::LEFT_CENTER, tr("Back"), p.accent, "back") {
                self.wizard_step = if self.wizard_step == 2 { 0 } else { self.wizard_step - 1 };
            }
            if !last && text_link(ui, r, Align2::RIGHT_CENTER, tr("Later"), p.sub, "later") {
                cmd("setup-done");
            }
        });
    }

    /// Dernière étape de l'assistant : le son, le micro, ton adresse pour `;mail`, le dossier
    /// partagé et les versions expérimentales. Tout est déjà réglé : on peut juste continuer.
    fn last_touches(&mut self, ui: &mut Ui, p: &Pal) {
        card(ui, p, |ui| {
            card_header(ui, p, tr("In your headset, you hear"), tr("Other computers' sound plays on this one."));
            ui.add_space(4.0);
            let mut pick = None;
            for (key, label) in [("follow", tr("The computer I control")), ("always", tr("All at the same time")), ("never", tr("Only this computer's sound"))] {
                if choice_row(ui, p, label, self.cfg.sound_in == key) {
                    pick = Some(key);
                }
                ui.add_space(4.0);
            }
            if let Some(k) = pick {
                self.cfg.sound_in = k.into();
                self.save(tr("Setting saved"));
            }
            let mut flip_mic = false;
            row(ui, p, tr("My microphone works on the controlled computer"), None, |ui| flip_mic = toggle(ui, p, self.cfg.mic_share));
            if flip_mic {
                self.cfg.mic_share = !self.cfg.mic_share;
                self.save(tr("Setting saved"));
            }
            ui.add_space(4.0);
        });
        card(ui, p, |ui| {
            card_header(ui, p, tr("The ;mail shortcut"), tr("Type ;mail then space: your address types itself. Optional."));
            ui.add_space(4.0);
            let path = config::dir().join(crate::extras::SNIPPETS);
            let snips = self.snips.get_or_insert_with(|| {
                let _ = crate::extras::snippets(); // crée le fichier par défaut
                std::fs::read_to_string(&path)
                    .unwrap_or_default()
                    .lines()
                    .filter_map(|l| l.split_once('\t').map(|(k, v)| (k.to_string(), v.replace("\\n", "\n"))))
                    .collect()
            });
            if !snips.iter().any(|(k, _)| k == "mail") {
                snips.insert(0, ("mail".into(), String::new()));
            }
            let mail = &mut snips.iter_mut().find(|(k, _)| k == "mail").unwrap().1;
            let w = ui.available_width() - 4.0;
            if field(ui, p, mail, w, tr("your.address@example.com"), false).lost_focus() {
                let text: String = snips.iter().map(|(k, v)| format!("{k}\t{}\n", v.replace('\n', "\\n"))).collect();
                let _ = std::fs::write(&path, text);
            }
            ui.add_space(8.0);
        });
        card(ui, p, |ui| {
            let mut flip = false;
            row(ui, p, tr("Shared folder"), Some(tr("\"Traverse Shared\" the same on all your computers.")), |ui| flip = toggle(ui, p, self.cfg.shared_folder));
            if flip {
                self.cfg.shared_folder = !self.cfg.shared_folder;
                self.save(tr("Setting saved"));
            }
            separator(ui, p);
            let mut flip_beta = false;
            row(ui, p, tr("Experimental versions"), Some(tr("Get new features before everyone else. They may have bugs.")), |ui| {
                flip_beta = toggle(ui, p, self.cfg.beta)
            });
            if flip_beta {
                self.cfg.beta = !self.cfg.beta;
                self.save(tr("Setting saved"));
            }
        });
    }

    /// Options de partage (page Général et dernière étape de l'assistant), en deux blocs :
    /// ce qui vaut pour tous les ordinateurs connectés, et ce qui reste propre à celui-ci.
    fn sharing_card(&mut self, ui: &mut Ui, p: &Pal, st: &Snapshot, with_autostart: bool) {
        card(ui, p, |ui| {
            card_header(ui, p, tr("On all your computers"), tr("Changed here, changed on every connected computer."));
            let mut flip_clip = false;
            row(ui, p, tr("Shared clipboard"), Some(tr("Text, images and files copied on one computer can be pasted on the other.")), |ui| {
                flip_clip = toggle(ui, p, self.cfg.clipboard)
            });
            if flip_clip {
                self.cfg.clipboard = !self.cfg.clipboard;
                self.save(if self.cfg.clipboard { tr("Shared clipboard on") } else { tr("Shared clipboard off") });
            }
            separator(ui, p);
            let mut flip_lock = false;
            mark(ui, p, "lock_sync");
            row(ui, p, tr("Synced lock and sleep"), Some(tr("Locking or sleeping one computer does the same on the other.")), |ui| {
                flip_lock = toggle(ui, p, self.cfg.lock_sync)
            });
            if flip_lock {
                self.cfg.lock_sync = !self.cfg.lock_sync;
                self.save(if self.cfg.lock_sync { tr("Sync on") } else { tr("Sync off") });
            }
            separator(ui, p);
            let mut flip_files = false;
            row(ui, p, tr("Drag files"), Some(tr("A file dragged against the edge lands in Downloads on the other computer.")), |ui| {
                flip_files = toggle(ui, p, self.cfg.drop_files)
            });
            if flip_files {
                self.cfg.drop_files = !self.cfg.drop_files;
                self.save(tr("Setting saved"));
            }
            separator(ui, p);
            let mut flip_links = false;
            row(ui, p, tr("Drag links"), Some(tr("A link, or the padlock in the address bar, dragged against the edge opens the page on the other computer.")), |ui| {
                flip_links = toggle(ui, p, self.cfg.drop_links)
            });
            if flip_links {
                self.cfg.drop_links = !self.cfg.drop_links;
                self.save(tr("Setting saved"));
            }
        });
        card(ui, p, |ui| {
            card_header(ui, p, tr("On this computer only"), tr("Each computer keeps its own choice."));
            if with_autostart {
                let mut flip = false;
                row(ui, p, tr("Start with Windows"), Some(tr("Traverse starts with the computer.")), |ui| flip = toggle(ui, p, st.autostart));
                if flip {
                    cmd(if st.autostart { "autostart=0" } else { "autostart=1" });
                }
                separator(ui, p);
            }
            let mut flip_awake = false;
            row(ui, p, tr("Never sleep"), Some(tr("This computer no longer goes to sleep and the screen no longer turns off on its own.")), |ui| {
                flip_awake = toggle(ui, p, self.cfg.never_sleep)
            });
            if flip_awake {
                self.cfg.never_sleep = !self.cfg.never_sleep;
                self.save(tr("Setting saved"));
            }
            separator(ui, p);
            let mut flip_theme = false;
            row(ui, p, tr("Synced light/dark theme"), Some(tr("Switch one computer to dark mode: the others follow.")), |ui| {
                flip_theme = toggle(ui, p, self.cfg.theme_sync)
            });
            if flip_theme {
                self.cfg.theme_sync = !self.cfg.theme_sync;
                self.save(tr("Setting saved"));
            }
            separator(ui, p);
            let mut flip_game = false;
            mark(ui, p, "game_mode");
            row(ui, p, tr("Automatic game mode"), Some(tr("Fullscreen game or video: shared clipboard and pop-ups paused.")), |ui| {
                flip_game = toggle(ui, p, self.cfg.game_mode)
            });
            if flip_game {
                self.cfg.game_mode = !self.cfg.game_mode;
                self.save(tr("Setting saved"));
            }
            separator(ui, p);
            let (mut flip_phone, mut qr_phone) = (false, false);
            mark(ui, p, "phone_app");
            row(ui, p, tr("Phone app"), Some(tr("A page on the phone's home screen: send photos, files and text to this computer.")), |ui| {
                flip_phone = toggle(ui, p, self.cfg.phone_app);
                ui.add_space(6.0);
                qr_phone = button(ui, p, tr("QR code"), false).clicked();
            });
            if flip_phone {
                self.cfg.phone_app = !self.cfg.phone_app;
                self.save(tr("Setting saved"));
            }
            if qr_phone {
                cmd("phone-app-qr");
            }
            separator(ui, p);
            let (mut flip_shared, mut open_shared) = (false, false);
            mark(ui, p, "shared_folder");
            row(ui, p, tr("Shared folder"), Some(tr("What you put in \"Traverse Shared\" (your home folder) is copied to your other computers.")), |ui| {
                flip_shared = toggle(ui, p, self.cfg.shared_folder);
                ui.add_space(6.0);
                open_shared = button(ui, p, tr("Open"), false).clicked();
            });
            if flip_shared {
                self.cfg.shared_folder = !self.cfg.shared_folder;
                self.save(tr("Setting saved"));
            }
            if open_shared {
                crate::platform::open_path(&crate::shared::root());
            }
            if self.cfg.drop_files {
                separator(ui, p);
                let mut flip_here = false;
                mark(ui, p, "drop_here");
                row(ui, p, tr("Drop where I release"), Some(tr("Into the Explorer or Finder window, or onto the desktop, under the mouse. Otherwise: the folder below.")), |ui| {
                    flip_here = toggle(ui, p, self.cfg.drop_here)
                });
                if flip_here {
                    self.cfg.drop_here = !self.cfg.drop_here;
                    self.save(tr("Setting saved"));
                }
                separator(ui, p);
                row(ui, p, tr("Folder for received files"), Some(&st.drop_dir), |_| {});
                let mut choice = None;
                ui.horizontal(|ui| {
                    if button(ui, p, tr("Downloads"), false).clicked() {
                        choice = Some("");
                    }
                    if button(ui, p, tr("Desktop"), false).clicked() {
                        choice = Some("desktop");
                    }
                    if button(ui, p, tr("Choose…"), false).clicked() {
                        choice = Some("pick");
                    }
                });
                ui.add_space(12.0);
                match choice {
                    Some("pick") => {
                        let out = self.picked.clone();
                        let title = tr("Where should received files go?");
                        std::thread::spawn(move || {
                            if let Some(path) = crate::platform::pick_with(title, true).into_iter().next() {
                                *out.lock().unwrap() = Some(path.display().to_string());
                                if let Some((_, ctx)) = LIVE.get() {
                                    ctx.request_repaint();
                                }
                            }
                        });
                    }
                    Some(d) => {
                        self.cfg.drop_dir = if d == "desktop" { config::home().join("Desktop").display().to_string() } else { String::new() };
                        self.save(tr("Folder saved"));
                    }
                    None => {}
                }
                let picked = {
                    let mut g = self.picked.lock().unwrap();
                    if g.as_deref().is_some_and(|v| v.starts_with("sound:")) { None } else { g.take() }
                };
                if let Some(path) = picked {
                    self.cfg.drop_dir = path;
                    self.save(tr("Folder saved"));
                }
            }
        });
    }

    /// Réglages partagés reçus d'un autre ordinateur : on reprend ce qu'il y a sur le disque.
    fn refresh_shared(&mut self) {
        let Ok(t) = std::fs::metadata(config::dir().join("config.txt")).and_then(|m| m.modified()) else { return };
        if self.cfg_mtime == Some(t) {
            return;
        }
        self.cfg_mtime = Some(t);
        let disk = Config::load();
        self.cfg.clipboard = disk.clipboard;
        self.cfg.lock_sync = disk.lock_sync;
        self.cfg.drop_files = disk.drop_files;
        self.cfg.drop_links = disk.drop_links;
    }

    /// Profils : enregistrer les réglages actuels sous un nom, appliquer, supprimer.
    fn profiles_rows(&mut self, ui: &mut Ui, p: &Pal) {
        let mut save = false;
        mark(ui, p, "profiles");
        row(ui, p, tr("Profiles"), Some(tr("Save your current settings under a name, then come back to them in one click.")), |ui| {
            save = button(ui, p, tr("Save"), false).clicked();
            ui.add_space(6.0);
            let r = field(ui, p, &mut self.new_profile, 150.0, tr("Profile name"), false);
            save |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        });
        if save && !self.new_profile.trim().is_empty() {
            if let Ok(name) = crate::extras::profile_save(&self.new_profile) {
                self.new_profile.clear();
                self.flash = Some((crate::i18n::trf("Profile “{}” saved", &[&name]), Instant::now()));
            }
        }
        let current = crate::extras::current_profile();
        let (mut apply, mut delete) = (None, None);
        for name in crate::extras::profile_names() {
            let sub = (name == current).then_some(tr("Last applied"));
            row(ui, p, &name, sub, |ui| {
                if button(ui, p, tr("Delete"), false).clicked() {
                    delete = Some(name.clone());
                }
                ui.add_space(6.0);
                if button(ui, p, tr("Apply"), true).clicked() {
                    apply = Some(name.clone());
                }
            });
        }
        if let Some(name) = delete {
            crate::extras::profile_delete(&name);
        }
        if let Some(name) = apply {
            if crate::extras::profile_apply(&name).is_ok() {
                let (id, peers, enabled, setup, lang) = (self.cfg.id, self.cfg.peers.clone(), self.cfg.enabled, self.cfg.setup_done, self.cfg.lang.clone());
                self.cfg = Config::load();
                (self.cfg.id, self.cfg.peers, self.cfg.enabled, self.cfg.setup_done, self.cfg.lang) = (id, peers, enabled, setup, lang);
                self.cfg_mtime = std::fs::metadata(config::dir().join("config.txt")).and_then(|m| m.modified()).ok();
                cmd("reload");
                self.flash = Some((crate::i18n::trf("Profile “{}” applied", &[&name]), Instant::now()));
            }
        }
    }

    /// Raccourci « changer d'ordinateur » : interrupteur et combinaison.
    fn switch_row(&mut self, ui: &mut Ui, p: &Pal) {
        let current = crate::keymap::shortcut_name(self.cfg.switch_mods, self.cfg.switch_key);
        let recording = self.recording_switch;
        let sub = if recording {
            tr("Press the new combination… (Esc alone to cancel)").to_string()
        } else {
            tr("Once: you go to the other computer. Again: you come back.").to_string()
        };
        let (mut flip, mut clicked) = (false, false);
        mark(ui, p, "switch");
        row_colored(ui, p, tr("Shortcut to switch computer"), Some(&sub), if recording { p.accent } else { p.sub }, |ui| {
            flip = toggle(ui, p, self.cfg.switch_on);
            ui.add_space(6.0);
            clicked = button(ui, p, if recording { tr("Cancel") } else { tr("Change") }, false).clicked();
            ui.add_space(4.0);
            ui.label(RichText::new(if recording { "…".to_string() } else { current }).color(p.text).size(14.0));
        });
        if flip {
            self.cfg.switch_on = !self.cfg.switch_on;
            self.save(tr("Setting saved"));
        }
        if clicked {
            self.recording_switch = !self.recording_switch;
        }
        if !self.recording_switch || clicked {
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
            self.recording_switch = false;
            return;
        }
        if let (Some(hid), true) = (egui_key_hid(key), mods != 0) {
            self.cfg.switch_mods = mods;
            self.cfg.switch_key = hid;
            self.cfg.switch_on = true;
            self.recording_switch = false;
            self.save(tr("Shortcut saved"));
        }
    }

    fn panic_row(&mut self, ui: &mut Ui, p: &Pal) {
        let current = crate::keymap::shortcut_name(self.cfg.panic_mods, self.cfg.panic_key);
        let (sub, color) = match (&self.panic_err, self.recording) {
            (Some(e), _) => (e.clone(), RED),
            (None, true) => (tr("Press the new combination… (Esc alone to cancel)").to_string(), p.accent),
            (None, false) => (tr("From any keyboard: every computer gets its own mouse back.").to_string(), p.sub),
        };
        let mut clicked = false;
        let mut reset = false;
        let recording = self.recording;
        row_colored(ui, p, tr("Panic key"), Some(&sub), color, |ui| {
            clicked = button(ui, p, if recording { tr("Cancel") } else { tr("Change") }, false).clicked();
            if !recording && (self.cfg.panic_mods, self.cfg.panic_key) != (3, 0x29) {
                reset = button(ui, p, tr("Default"), false).clicked();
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
            self.save(tr("Panic key reset"));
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
            None => self.panic_err = Some(tr("Error: this key isn't supported.").into()),
            Some(_) if mods == 0 => {
                self.panic_err = Some(tr("Error: add at least Ctrl, Alt or Shift to the combination.").into())
            }
            Some(hid) => {
                self.cfg.panic_mods = mods;
                self.cfg.panic_key = hid;
                self.recording = false;
                self.panic_err = None;
                self.save(tr("Panic key saved"));
            }
        }
    }

    fn save(&mut self, msg: &str) {
        self.cfg.save();
        self.cfg_mtime = std::fs::metadata(config::dir().join("config.txt")).and_then(|m| m.modified()).ok();
        cmd("reload");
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
        let has_news = !crate::news::read().is_empty();
        for page in std::iter::once(Page::News).filter(|_| has_news).chain(Page::ALL) {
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

        // Mise à jour en cours : Traverse redémarre, on attend au lieu de dire « pas lancé ».
        match st {
            Some(s) if s.updating => self.installing = Some(self.installing.unwrap_or_else(Instant::now)),
            Some(_) if self.installing.is_some_and(|t| t.elapsed() > Duration::from_secs(3)) => self.installing = None,
            _ => {}
        }
        if self.installing.is_some_and(|t| t.elapsed() < Duration::from_secs(120)) {
            ui.add_space(90.0);
            ui.vertical_centered(|ui| {
                ui.add(egui::Spinner::new().size(34.0).color(p.accent));
                ui.add_space(18.0);
                ui.label(RichText::new(tr("Installing, please wait…")).family(semibold()).size(17.0));
                ui.add_space(6.0);
                ui.label(RichText::new(tr("Traverse will restart by itself in a few seconds.")).color(p.sub));
            });
            ui.ctx().request_repaint_after(Duration::from_millis(50));
            return;
        }
        if st.is_none() {
            card(ui, p, |ui| {
                row(ui, p, tr("Traverse isn't running"), Some(tr("Mouse/keyboard sharing is stopped.")), |ui| {
                    if button(ui, p, tr("Start"), true).clicked() {
                        if let Ok(exe) = std::env::current_exe() {
                            let _ = std::process::Command::new(exe).spawn();
                        }
                    }
                });
            });
        }
        let st = st.clone().unwrap_or_default();

        // Versions différentes : on le dit en haut de chaque page.
        for (name, v, newer) in &st.outdated {
            let msg = if *newer {
                crate::i18n::trf(
                    "{} has an older version of Traverse ({}): update it to {} so they work together.",
                    &[name, v, env!("CARGO_PKG_VERSION")],
                )
            } else {
                crate::i18n::trf("{} has a newer version of Traverse ({}): update this computer so they work together.", &[name, v])
            };
            card(ui, p, |ui| {
                ui.add_space(8.0);
                ui.label(RichText::new(msg).color(Color32::from_rgb(255, 159, 10)).size(13.5));
                ui.add_space(8.0);
            });
        }
        match self.page {
            Page::News => {
                let items = crate::news::read();
                if items.is_empty() {
                    self.page = Page::General;
                }
                ui.label(RichText::new(crate::i18n::trf("Traverse {}: here's what changed.", &[env!("CARGO_PKG_VERSION")])).color(p.sub));
                ui.add_space(8.0);
                let mut go = None;
                for (title, text, page) in &items {
                    card(ui, p, |ui| {
                        row(ui, p, title, Some(text), |ui| {
                            if !page.is_empty() && button(ui, p, tr("Set up"), false).clicked() {
                                go = Some(page.clone());
                            }
                        });
                    });
                }
                ui.add_space(6.0);
                if wide_button(ui, p, tr("Got it")) {
                    crate::news::dismiss();
                    self.page = Page::General;
                }
                if let Some(pg) = go {
                    let (pg, key) = pg.split_once('#').map_or((pg.as_str(), None), |(a, b)| (a, Some(b)));
                    if let Some(key) = key {
                        *FOCUS.lock().unwrap() = Some((key.to_string(), Instant::now(), false));
                    }
                    self.page = match pg {
                        "devices" => Page::Devices,
                        "passage" => Page::Passage,
                        "snippets" => Page::Snippets,
                        "sound" => Page::Sound,
                        "update" => Page::Update,
                        "about" => Page::About,
                        _ => Page::General,
                    };
                }
            }
            Page::General => {
                card(ui, p, |ui| {
                    let mut flip = false;
                    let sub = if st.enabled {
                        tr("Mouse, keyboard, clipboard… Switching it here switches it on the other computer too.")
                    } else {
                        tr("Paused: still connected, but nothing goes from one computer to the other.")
                    };
                    row(ui, p, tr("Traverse on"), Some(sub), |ui| flip = toggle(ui, p, st.enabled));
                    if flip {
                        cmd(if st.enabled { "enabled=0" } else { "enabled=1" });
                        self.flash = Some((if st.enabled { tr("Traverse paused") } else { tr("Traverse on") }.into(), Instant::now()));
                    }
                });
                card(ui, p, |ui| {
                    let current_lang = if st.lang.is_empty() { "auto" } else { st.lang.as_str() };
                    let name = crate::i18n::langs().iter().find(|(c, _)| *c == current_lang).map(|(_, n)| *n).unwrap_or(tr("Automatic (system language)"));
                    let mut pick = None;
                    row(ui, p, tr("Language"), None, |ui| {
                        egui::ComboBox::from_id_salt("lang").selected_text(name).width(220.0).show_ui(ui, |ui| {
                            if ui.selectable_label(current_lang == "auto", tr("Automatic (system language)")).clicked() {
                                pick = Some("auto");
                            }
                            for &(c, n) in crate::i18n::langs() {
                                if ui.selectable_label(current_lang == c, n).clicked() {
                                    pick = Some(c);
                                }
                            }
                        });
                    });
                    if let Some(c) = pick {
                        cmd(&format!("lang={c}"));
                    }
                    separator(ui, p);
                    let mut again = false;
                    row(ui, p, tr("Initial setup"), Some(tr("Go through the first-launch steps again.")), |ui| {
                        again = button(ui, p, tr("Restart"), false).clicked();
                    });
                    if again {
                        self.wizard_step = 0;
                        cmd("setup-again");
                    }
                });
                card(ui, p, |ui| {
                    let current = match self.cfg.theme.as_str() {
                        "light" => 1,
                        "dark" => 2,
                        _ => 0,
                    };
                    let mut chosen = None;
                    row(ui, p, tr("Appearance"), None, |ui| chosen = segmented(ui, p, &[tr("System"), tr("Light"), tr("Dark")], current));
                    if let Some(i) = chosen {
                        self.cfg.theme = ["system", "light", "dark"][i].into();
                        self.save(tr("Appearance saved"));
                    }
                    separator(ui, p);
                    let mut flip = false;
                    row(ui, p, tr("Start with Windows"), Some(tr("Traverse starts with the computer.")), |ui| {
                        flip = toggle(ui, p, st.autostart)
                    });
                    if flip {
                        cmd(if st.autostart { "autostart=0" } else { "autostart=1" });
                    }
                });
                card(ui, p, |ui| {
                    let mut commit = false;
                    row(ui, p, tr("This device's name"), Some(tr("Shown on the other computer.")), |ui| {
                        let r = field(ui, p, &mut self.name, 210.0, tr("Name"), false);
                        commit = r.lost_focus();
                    });
                    let name = self.name.trim().to_string();
                    if commit && !name.is_empty() && name != self.cfg.name {
                        self.cfg.name = name;
                        self.save(tr("Name saved"));
                    }
                });
                self.sharing_card(ui, p, &st, false);
                // Pomodoro : durées et son de fin.
                card(ui, p, |ui| {
                    mark(ui, p, "pomo");
                    card_header(ui, p, tr("Pomodoro"), tr("Start it from the icon menu. The time left is shown live."));
                    let mut changed = false;
                    let chosen = {
                        let mut g = self.picked.lock().unwrap();
                        if g.as_deref().is_some_and(|v| v.starts_with("sound:")) { g.take() } else { None }
                    };
                    if let Some(v) = chosen {
                        self.cfg.pomo_sound = v["sound:".len()..].to_string();
                        changed = true;
                    }
                    for (label, val, max) in [(tr("Focus (minutes)"), &mut self.cfg.pomo_work, 180u32), (tr("Break (minutes)"), &mut self.cfg.pomo_break, 60)] {
                        row(ui, p, label, None, |ui| {
                            if button(ui, p, "+", false).clicked() && *val < max {
                                *val += 5 - *val % 5;
                                changed = true;
                            }
                            ui.add_space(4.0);
                            ui.label(RichText::new(val.to_string()).family(semibold()).size(15.0));
                            ui.add_space(4.0);
                            if button(ui, p, "−", false).clicked() && *val > 1 {
                                *val = if *val > 5 { *val - 5 + (5 - *val % 5) % 5 } else { *val - 1 };
                                changed = true;
                            }
                        });
                        separator(ui, p);
                    }
                    let sounds = crate::platform::sound_list();
                    let current = if self.cfg.pomo_sound.is_empty() {
                        sounds.first().map(|(n, _)| n.clone()).unwrap_or_default()
                    } else {
                        sounds
                            .iter()
                            .find(|(_, p)| p.display().to_string() == self.cfg.pomo_sound)
                            .map(|(n, _)| n.clone())
                            .unwrap_or_else(|| std::path::Path::new(&self.cfg.pomo_sound).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
                    };
                    let mut pick = None;
                    let (mut listen, mut custom) = (false, false);
                    row(ui, p, tr("End sound"), None, |ui| {
                        custom = button(ui, p, tr("File…"), false).clicked();
                        ui.add_space(4.0);
                        listen = button(ui, p, tr("Listen"), false).clicked();
                        ui.add_space(4.0);
                        egui::ComboBox::from_id_salt("pomo-sound").selected_text(current.clone()).width(150.0).show_ui(ui, |ui| {
                            for (n, path) in &sounds {
                                if ui.selectable_label(*n == current, n).clicked() {
                                    pick = Some(path.display().to_string());
                                }
                            }
                        });
                    });
                    if let Some(s) = pick {
                        self.cfg.pomo_sound = s;
                        changed = true;
                        cmd(&format!("play-sound={}", self.cfg.pomo_sound));
                    }
                    if listen {
                        cmd(&format!("play-sound={}", self.cfg.pomo_sound));
                    }
                    if custom {
                        let out = self.picked.clone();
                        std::thread::spawn(move || {
                            if let Some(f) = crate::platform::pick_with(tr("Pomodoro end sound"), false).into_iter().next() {
                                *out.lock().unwrap() = Some(format!("sound:{}", f.display()));
                                if let Some((_, ctx)) = LIVE.get() {
                                    ctx.request_repaint();
                                }
                            }
                        });
                    }
                    if changed {
                        self.save(tr("Setting saved"));
                    }
                    ui.add_space(4.0);
                });
            }
            Page::Devices => {
                card(ui, p, |ui| {
                    row(ui, p, tr("Status"), None, |ui| {
                        ui.label(RichText::new(if st.text.is_empty() { "" } else { st.text.as_str() }).color(p.sub));
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                        let c = if st.connected { Color32::from_rgb(52, 199, 89) } else { p.sub };
                        ui.painter().circle_filled(r.center(), 4.5, c);
                    });
                });
                card(ui, p, |ui| {
                    ui.add_space(10.0);
                    ui.label(RichText::new(tr("My computers")).color(p.sub).size(12.5));
                    ui.add_space(4.0);
                    if st.peers.is_empty() {
                        row(ui, p, tr("None yet"), Some(tr("Connect a computer from the list below (up to 4, one per side of the screen).")), |_| {});
                    }
                    let mut set_edge = None;
                    let mut forget = None;
                    let mut wake = None;
                    for (i, (edge, code, online, name)) in st.peers.iter().enumerate() {
                        if i > 0 {
                            separator(ui, p);
                        }
                        let info = st.peer_info.iter().find(|x| &x.0 == code);
                        let bat = info.map(|x| x.1.as_str()).unwrap_or("");
                        let can_wake = info.is_some_and(|x| x.2);
                        let sub = match (*online, bat.is_empty()) {
                            (true, true) => tr("Connected. Choose which side of the screen it's on.").to_string(),
                            (true, false) => format!("{} · {bat}", tr("Connected")),
                            (false, _) => tr("Offline").to_string(),
                        };
                        row(ui, p, name, Some(&sub), |ui| {
                            if button(ui, p, tr("Forget"), false).clicked() {
                                forget = Some(code.clone());
                            }
                            if can_wake {
                                ui.add_space(6.0);
                                if button(ui, p, tr("Wake up"), false).clicked() {
                                    wake = Some(code.clone());
                                }
                            }
                            ui.add_space(6.0);
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                            let c = if *online { Color32::from_rgb(52, 199, 89) } else { p.sub };
                            ui.painter().circle_filled(r.center(), 4.5, c);
                        });
                        if let Some(e) = edge_line(ui, p, edge) {
                            set_edge = Some((code.clone(), e));
                        }
                    }
                    if let Some((code, edge)) = set_edge {
                        cmd(&format!("peer-edge={code}|{edge}"));
                        self.flash = Some((tr("Position saved (on the other computer too)").into(), Instant::now()));
                    }
                    if let Some(code) = wake {
                        cmd(&format!("wake={code}"));
                        self.flash = Some((tr("Wake-up signal sent").into(), Instant::now()));
                    }
                    if let Some(code) = forget {
                        cmd(&format!("peer-forget={code}"));
                        self.flash = Some((tr("Computer forgotten").into(), Instant::now()));
                    }
                    ui.add_space(8.0);
                });
                card(ui, p, |ui| {
                    ui.add_space(10.0);
                    ui.label(RichText::new(tr("On this network")).color(p.sub).size(12.5));
                    ui.add_space(4.0);
                    let others: Vec<_> = st.devices.iter().filter(|d| !d.2).collect();
                    if others.is_empty() {
                        row(ui, p, tr("No other computer found"), Some(tr("Start Traverse on the other computer (same Wi-Fi or router).")), |_| {});
                    }
                    let mut ask = None;
                    for (i, (id, os, _, name)) in others.iter().enumerate() {
                        if i > 0 {
                            separator(ui, p);
                        }
                        let sub = crate::i18n::trf("{}. Click Connect, then accept on that computer.", &[os]);
                        row(ui, p, name, Some(&sub), |ui| {
                            if button(ui, p, tr("Connect"), true).clicked() {
                                ask = Some(*id);
                            }
                        });
                    }
                    if let Some(id) = ask {
                        cmd(&format!("pair-request={id}"));
                    }
                    if !st.pair_msg.is_empty() {
                        ui.label(RichText::new(&st.pair_msg).color(p.accent).size(12.5));
                    }
                    ui.add_space(8.0);
                });
                card(ui, p, |ui| {
                    let code = display_code(&self.cfg.code);
                    let mut copy = false;
                    row(ui, p, tr("This device's code"), Some(tr("To type on the other computer.")), |ui| {
                        copy = button(ui, p, tr("Copy"), false).clicked();
                        ui.add_space(6.0);
                        ui.label(RichText::new(&code).family(FontFamily::Monospace).size(17.0).color(p.text));
                    });
                    if copy {
                        ui.ctx().copy_text(code.clone());
                        self.flash = Some((tr("Code copied").into(), Instant::now()));
                    }
                    separator(ui, p);
                    let mut regen = false;
                    row(ui, p, tr("New code"), Some(tr("Devices already paired will need to type the code again.")), |ui| {
                        regen = button(ui, p, tr("Generate"), false).clicked();
                    });
                    if regen {
                        self.cfg.code = config::new_code();
                        self.save(tr("New code generated"));
                    }
                });
                card(ui, p, |ui| {
                    let mut pair = false;
                    let sub = tr("Other way: type the code shown in its settings, Devices tab.");
                    row(ui, p, tr("Another computer's code"), Some(sub), |ui| {
                        pair = button(ui, p, tr("Add"), true).clicked();
                        let r = field(ui, p, &mut self.other, 140.0, "ABCD-EFGH", true);
                        if r.changed() {
                            // Majuscules, 8 caractères max, tiret automatique après le 4e.
                            self.other = format_code_input(&self.other);
                            set_cursor_end(ui, r.id, self.other.chars().count());
                        }
                        pair |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    });
                    if pair && !self.other.is_empty() {
                        cmd(&format!("peer-add={}", normalize_code(&self.other)));
                        self.other.clear();
                    }
                });
                card(ui, p, |ui| {
                    let mine = if st.ip.is_empty() {
                        tr("Optional, if the computers don't find each other.").to_string()
                    } else {
                        crate::i18n::trf("Optional, if the computers don't find each other. This computer: {}", &[&st.ip])
                    };
                    let mut commit = false;
                    row(ui, p, tr("Other device's IP address"), Some(&mine), |ui| {
                        let r = field(ui, p, &mut self.peer_ip, 150.0, "192.168.1.20", true);
                        commit = r.lost_focus();
                    });
                    let ip = self.peer_ip.trim().to_string();
                    if commit && ip != self.cfg.peer_ip {
                        if ip.is_empty() || ip.parse::<std::net::Ipv4Addr>().is_ok() {
                            self.cfg.peer_ip = ip;
                            self.save(tr("Address saved"));
                        } else {
                            self.flash = Some((tr("Invalid address (e.g. 192.168.1.20)").into(), Instant::now()));
                        }
                    }
                });
            }
            Page::Passage => {
                card(ui, p, |ui| {
                    ui.add_space(10.0);
                    ui.label(RichText::new(tr("Side of each computer")).color(p.sub).size(12.5));
                    ui.add_space(4.0);
                    if st.peers.is_empty() {
                        let mut open = false;
                        row(ui, p, tr("No computer connected"), Some(tr("Connect a computer in Devices first.")), |ui| {
                            open = button(ui, p, tr("Open"), false).clicked();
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
                        row(ui, p, name, Some(if *online { tr("Connected") } else { tr("Offline") }), |_| {});
                        if let Some(e) = edge_line(ui, p, edge) {
                            set_edge = Some((code.clone(), e));
                        }
                        // Éditeur de disposition : quelle partie du bord mène à cet ordinateur.
                        let n = crate::proto::normalize_code(code);
                        if let (Some(e), Some(i)) = (Edge::parse(edge), self.cfg.peers.iter().position(|c| crate::proto::normalize_code(&c.code) == n)) {
                            ui.add_space(4.0);
                            mark(ui, p, "span");
                            ui.label(RichText::new(tr("Alignment: drag the handles to choose which part of the edge leads to this computer.")).color(p.sub).size(12.0));
                            if let Some(s) = span_editor(ui, p, e, self.cfg.peers[i].span, code) {
                                self.cfg.peers[i].span = s;
                                cmd(&format!("peer-span={code}|{:.3}|{:.3}", s.0, s.1));
                                self.flash = Some((tr("Alignment saved").into(), Instant::now()));
                            }
                        }
                    }
                    if let Some((code, edge)) = set_edge {
                        cmd(&format!("peer-edge={code}|{edge}"));
                        self.flash = Some((tr("Position saved (on the other computer too)").into(), Instant::now()));
                    }
                    ui.add_space(8.0);
                });
                card(ui, p, |ui| {
                    let mut done = false;
                    let mut hold = self.cfg.hold;
                    row(ui, p, tr("Push time"), Some(tr("How long to push against the edge before switching (0.2 to 10 s).")), |ui| {
                        ui.label(RichText::new(secs(hold)).color(p.text).family(FontFamily::Monospace).size(14.0));
                        ui.add_space(4.0);
                        let r = slider(ui, p, &mut hold, 0.2, 10.0, 200.0);
                        done = r.drag_stopped() || r.clicked();
                    });
                    self.cfg.hold = hold;
                    if done {
                        self.save(tr("Duration saved"));
                    }
                    separator(ui, p);
                    self.panic_row(ui, p);
                    separator(ui, p);
                    self.switch_row(ui, p);
                    separator(ui, p);
                    let mut flip_locate = false;
                    mark(ui, p, "locate_mouse");
                    row(ui, p, tr("Where's my mouse?"), Some(tr("Shake the mouse: a circle shows where it is.")), |ui| {
                        flip_locate = toggle(ui, p, self.cfg.locate_mouse)
                    });
                    if flip_locate {
                        self.cfg.locate_mouse = !self.cfg.locate_mouse;
                        self.save(tr("Setting saved"));
                    }
                    separator(ui, p);
                    row(ui, p, tr("Games"), Some(tr("Disabled when a game hides or locks the mouse.")), |_| {});
                });
                card(ui, p, |ui| {
                    let mut flip = false;
                    mark(ui, p, "shortcuts");
                    row(ui, p, tr("Translated shortcuts"), Some(tr("Using a PC keyboard on a Mac (or the other way round), shortcuts do the same thing.")), |ui| {
                        flip = toggle(ui, p, self.cfg.translate_shortcuts)
                    });
                    if flip {
                        self.cfg.translate_shortcuts = !self.cfg.translate_shortcuts;
                        self.save(tr("Setting saved"));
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
                    row(ui, p, tr("No switching in fullscreen"), Some(tr("Fullscreen games (Roblox, Valorant…) and videos: the mouse never switches computers.")), |ui| {
                        flip_full = toggle(ui, p, self.cfg.block_fullscreen)
                    });
                    if flip_full {
                        self.cfg.block_fullscreen = !self.cfg.block_fullscreen;
                        self.save(tr("Setting saved"));
                    }
                    separator(ui, p);
                    let mut commit = false;
                    row(ui, p, tr("Excluded apps"), Some(tr("Never switch while one of them is in front. Names separated by commas.")), |ui| {
                        let r = field(ui, p, &mut self.exclude, 220.0, "valorant, photoshop", false);
                        commit = r.lost_focus();
                    });
                    let ex = self.exclude.trim().to_string();
                    if commit && ex != self.cfg.exclude {
                        self.cfg.exclude = ex;
                        self.save(tr("Excluded apps saved"));
                    }
                });
            }
            Page::Snippets => {
                card(ui, p, |ui| {
                    let mut flip = false;
                    row(ui, p, tr("Text shortcuts"), Some(tr("Type ;mail then space: replaced by your address, in every app. The same on all your computers.")), |ui| {
                        flip = toggle(ui, p, self.cfg.snippets_on)
                    });
                    if flip {
                        self.cfg.snippets_on = !self.cfg.snippets_on;
                        self.save(tr("Setting saved"));
                    }
                    separator(ui, p);
                    let mut prefix = self.cfg.snippet_prefix.clone();
                    let mut changed = false;
                    row(ui, p, tr("Prefix"), Some(tr("What you type before the keyword.")), |ui| {
                        changed = field(ui, p, &mut prefix, 70.0, ";", true).lost_focus();
                    });
                    if changed && !prefix.trim().is_empty() && prefix.trim() != self.cfg.snippet_prefix {
                        self.cfg.snippet_prefix = prefix.trim().chars().take(3).collect();
                        self.save(tr("Setting saved"));
                    }
                    separator(ui, p);
                    ui.add_space(6.0);
                    let mut pick = None;
                    for (key, label) in [("space", tr("Replace after a space")), ("instant", tr("Replace right away"))] {
                        if choice_row(ui, p, label, self.cfg.snippet_trigger == key) {
                            pick = Some(key);
                        }
                        ui.add_space(4.0);
                    }
                    if let Some(k) = pick {
                        self.cfg.snippet_trigger = k.into();
                        self.save(tr("Setting saved"));
                    }
                    ui.add_space(4.0);
                });
                let path = config::dir().join(crate::extras::SNIPPETS);
                let snips = self.snips.get_or_insert_with(|| {
                    std::fs::read_to_string(&path)
                        .unwrap_or_default()
                        .lines()
                        .filter_map(|l| l.split_once('\t').map(|(k, v)| (k.to_string(), v.replace("\\n", "\n"))))
                        .collect()
                });
                let mut save = false;
                let mut remove = None;
                card(ui, p, |ui| {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add_sized([116.0, 16.0], egui::Label::new(RichText::new(tr("Keyword")).color(p.sub).size(12.0)));
                        ui.label(RichText::new(tr("Text (empty = off)")).color(p.sub).size(12.0));
                    });
                    ui.add_space(4.0);
                    for (i, (k, v)) in snips.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            // Pas de texte d'aide dans les champs de la liste : il débordait.
                            save |= field_id(ui, p, k, 110.0, "", true, egui::Id::new(("snip-k", i))).changed();
                            ui.add_space(6.0);
                            let w = (ui.available_width() - 46.0).max(120.0);
                            save |= field_id(ui, p, v, w, "", false, egui::Id::new(("snip-v", i))).changed();
                            ui.add_space(6.0);
                            if button(ui, p, "×", false).clicked() {
                                remove = Some(i);
                            }
                        });
                        ui.add_space(6.0);
                    }
                    if button(ui, p, tr("Add"), false).clicked() {
                        snips.push((String::new(), String::new()));
                    }
                    ui.add_space(6.0);
                    ui.label(RichText::new(tr("{date} and {time} are replaced by the date and time.")).color(p.sub).size(12.0));
                    ui.add_space(8.0);
                });
                if let Some(i) = remove {
                    snips.remove(i);
                    save = true;
                }
                if save {
                    let text: String = snips
                        .iter()
                        .filter(|(k, _)| !k.trim().is_empty())
                        .map(|(k, v)| format!("{}\t{}\n", k.trim().to_lowercase().replace(['\t', ' '], ""), v.replace('\n', "\\n")))
                        .collect();
                    let _ = std::fs::write(&path, text);
                }
            }
            Page::Sound => {
                card(ui, p, |ui| {
                    card_header(ui, p, tr("Sound from other computers"), tr("What you hear in this computer's headset or speakers."));
                    ui.add_space(6.0);
                    let mut pick = None;
                    for (key, label) in [
                        ("follow", tr("The computer I'm controlling")),
                        ("always", tr("All at the same time")),
                        ("never", tr("Only this computer's sound")),
                    ] {
                        if choice_row(ui, p, label, self.cfg.sound_in == key) {
                            pick = Some(key);
                        }
                        ui.add_space(4.0);
                    }
                    if let Some(k) = pick {
                        self.cfg.sound_in = k.into();
                        self.save(tr("Setting saved"));
                    }
                    ui.add_space(6.0);
                });
                card(ui, p, |ui| {
                    // Appareils : sortie pour le son des autres, micro envoyé.
                    let mut out_pick = None;
                    let mut mic_pick = None;
                    let default = tr("System default");
                    for (label, sub, current, list, id, slot) in [
                        (tr("Output for other computers' sound"), tr("Headset or speakers where the other computers' sound plays."), &self.cfg.sound_out_dev, &st.out_devs, "outdev", 0),
                        (tr("Microphone"), tr("The one sent to the computer you're controlling."), &self.cfg.mic_dev, &st.in_devs, "indev", 1),
                    ] {
                        if slot == 0 {
                            mark(ui, p, "sound_out");
                        }
                        row(ui, p, label, Some(sub), |ui| {
                            let full = if current.is_empty() { default.to_string() } else { current.clone() };
                            // Noms d'appareils souvent très longs : raccourcis pour ne pas déborder.
                            let shown = if full.chars().count() > 24 { full.chars().take(23).collect::<String>() + "…" } else { full };
                            egui::ComboBox::from_id_salt(id).selected_text(shown).width(190.0).truncate().show_ui(ui, |ui| {
                                if ui.selectable_label(current.is_empty(), default).clicked() {
                                    if slot == 0 { out_pick = Some(String::new()) } else { mic_pick = Some(String::new()) }
                                }
                                for d in list {
                                    if ui.selectable_label(current == d, d).clicked() {
                                        if slot == 0 { out_pick = Some(d.clone()) } else { mic_pick = Some(d.clone()) }
                                    }
                                }
                            });
                        });
                        separator(ui, p);
                    }
                    if let Some(d) = out_pick {
                        self.cfg.sound_out_dev = d;
                        self.save(tr("Setting saved"));
                    }
                    if let Some(d) = mic_pick {
                        self.cfg.mic_dev = d;
                        self.save(tr("Setting saved"));
                    }
                    let mut flip_mute = false;
                    row(ui, p, tr("Mute here when the sound goes elsewhere"), Some(tr("When this computer's sound goes to another one's headset, it's no longer heard here.")), |ui| {
                        flip_mute = toggle(ui, p, self.cfg.sound_mute)
                    });
                    if flip_mute {
                        self.cfg.sound_mute = !self.cfg.sound_mute;
                        self.save(tr("Setting saved"));
                    }
                    separator(ui, p);
                    let mut flip = false;
                    row(ui, p, tr("Share this computer's sound"), Some(tr("Others hear it when they control it (or all the time, as they choose).")), |ui| {
                        flip = toggle(ui, p, self.cfg.sound_share)
                    });
                    if flip {
                        self.cfg.sound_share = !self.cfg.sound_share;
                        self.save(tr("Setting saved"));
                    }
                    separator(ui, p);
                    let mut flip_mic = false;
                    row(ui, p, tr("My microphone works on the controlled computer"), Some(tr("The other computer needs a virtual microphone: \"Traverse Micro\" on Mac (Settings › Sound), VB-Cable on Windows.")), |ui| {
                        flip_mic = toggle(ui, p, self.cfg.mic_share)
                    });
                    if flip_mic {
                        self.cfg.mic_share = !self.cfg.mic_share;
                        self.save(tr("Setting saved"));
                    }
                });
                card(ui, p, |ui| {
                    ui.add_space(10.0);
                    let text = if st.audio.is_empty() { tr("No sound is being shared right now.") } else { &st.audio };
                    ui.label(RichText::new(text).color(p.sub).size(13.0));
                    ui.add_space(4.0);
                    ui.label(RichText::new(tr("About 50 ms of delay: perfect for music, videos and calls.")).color(p.sub).size(12.0));
                    ui.add_space(10.0);
                });
            }
            Page::Update => {
                card(ui, p, |ui| {
                    row(ui, p, tr("Installed version"), None, |ui| {
                        ui.label(RichText::new(format!("v{}", env!("CARGO_PKG_VERSION"))).color(p.sub));
                    });
                    separator(ui, p);
                    let mut check = false;
                    row(ui, p, tr("Automatic updates"), Some(if st.update.is_empty() { tr("Checked every hour.") } else { &st.update }), |ui| {
                        check = button(ui, p, tr("Check now"), false).clicked();
                    });
                    if check {
                        cmd("update");
                    }
                    if !st.avail.is_empty() {
                        separator(ui, p);
                        let mut go = false;
                        let q = crate::i18n::trf("Do you want to install update {}?", &[&st.avail]);
                        row(ui, p, &q, Some(tr("Traverse restarts by itself, it only takes a few seconds.")), |ui| {
                            go = button(ui, p, tr("Install"), true).clicked();
                        });
                        if go {
                            self.installing = Some(Instant::now());
                            cmd("install-update");
                        }
                    }
                    separator(ui, p);
                    let mut flip_beta = false;
                    row(ui, p, tr("Experimental versions"), Some(tr("Get new features before everyone else. They may have bugs.")), |ui| {
                        flip_beta = toggle(ui, p, self.cfg.beta)
                    });
                    if flip_beta {
                        self.cfg.beta = !self.cfg.beta;
                        self.save(tr("Setting saved"));
                    }
                });
            }
            Page::About => {
                card(ui, p, |ui| {
                    ui.add_space(12.0);
                    ui.label(RichText::new("Traverse").family(semibold()).size(17.0));
                    ui.label(RichText::new(crate::i18n::trf("Version {}", &[env!("CARGO_PKG_VERSION")])).color(p.sub));
                    ui.add_space(6.0);
                    ui.label(tr("One mouse and keyboard for several computers. Push the mouse against the chosen edge: it moves to the other screen."));
                    ui.add_space(6.0);
                    ui.label(RichText::new(crate::i18n::trf("Settings and log: {}", &[&config::dir().display().to_string()])).color(p.sub).size(12.0));
                    ui.add_space(12.0);
                });
                card(ui, p, |ui| {
                    let mut go = false;
                    if !st.stats.is_empty() {
                        row(ui, p, tr("Statistics"), Some(&st.stats), |_| {});
                        separator(ui, p);
                    }
                    if !st.usage.is_empty() {
                        mark(ui, p, "usage");
                        row(ui, p, tr("Time spent on each computer"), Some(&st.usage), |_| {});
                        separator(ui, p);
                    }
                    self.profiles_rows(ui, p);
                    separator(ui, p);
                    let (mut exp, mut imp) = (false, false);
                    row(ui, p, tr("Settings"), Some(tr("Keep a copy of your settings, or reuse another computer's.")), |ui| {
                        imp = button(ui, p, tr("Import…"), false).clicked();
                        ui.add_space(6.0);
                        exp = button(ui, p, tr("Export"), false).clicked();
                    });
                    if exp {
                        cmd("export-settings");
                    }
                    if imp {
                        cmd("import-settings");
                    }
                    separator(ui, p);
                    row(ui, p, tr("Uninstall Traverse"), Some(tr("Removes the app from this computer. Your settings are kept.")), |ui| {
                        go = button(ui, p, tr("Uninstall…"), false).clicked();
                    });
                    if go {
                        cmd("uninstall");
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

/// En-tête de bloc : titre discret + précision.
fn card_header(ui: &mut Ui, p: &Pal, title: &str, sub: &str) {
    ui.add_space(12.0);
    ui.label(RichText::new(title).family(semibold()).color(p.text).size(13.0));
    ui.add_space(1.0);
    ui.label(RichText::new(sub).color(p.sub).size(12.0));
    ui.add_space(4.0);
}

/// Colonne centrée de largeur fixe.
fn column(ui: &mut Ui, side: f32, width: f32, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.add_space(side);
        ui.vertical(|ui| {
            ui.set_width(width);
            add(ui);
        });
    });
}

/// Lien texte placé dans `r` (à gauche ou à droite) : sa position ne dépend pas du texte voisin.
fn text_link(ui: &mut Ui, r: Rect, align: Align2, text: &str, color: Color32, id: &str) -> bool {
    let g = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(13.5), color);
    let x = if align == Align2::LEFT_CENTER { r.left() } else { r.right() - g.size().x };
    let tr_ = Rect::from_min_size(Pos2::new(x, r.center().y - g.size().y / 2.0), g.size());
    let resp = ui.interact(tr_.expand(4.0), egui::Id::new(("link", id)), Sense::click());
    let c = if resp.hovered() { color.gamma_multiply(0.8) } else { color };
    ui.painter().galley(tr_.min, g, c);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Texte sur une ligne, coupé avec « … » s'il dépasse.
fn elided(ui: &Ui, text: &str, font: FontId, color: Color32, max_w: f32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping { max_width: max_w.max(10.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    ui.painter().layout_job(job)
}

/// Barre de défilement fine, collée au bord, visible seulement pendant le défilement.
fn thin_scroll(ui: &mut Ui, alpha: f32) {
    let s = &mut ui.spacing_mut().scroll;
    s.floating = true;
    s.bar_width = 5.0;
    s.floating_width = 5.0;
    s.floating_allocated_width = 0.0;
    s.handle_min_length = 28.0;
    s.bar_inner_margin = 0.0;
    s.bar_outer_margin = 3.0;
    s.foreground_color = true;
    s.dormant_background_opacity = 0.0;
    s.active_background_opacity = 0.0;
    s.interact_background_opacity = 0.0;
    s.dormant_handle_opacity = 0.45 * alpha;
    s.active_handle_opacity = 0.45 * alpha;
    s.interact_handle_opacity = (0.45 * alpha).max(0.35);
}

/// Côté de l'écran, sur sa propre ligne (ne recouvre jamais le texte).
fn edge_line(ui: &mut Ui, p: &Pal, edge: &str) -> Option<&'static str> {
    const EDGES: [&str; 4] = ["left", "right", "top", "bottom"];
    let cur = EDGES.iter().position(|e| *e == edge).unwrap_or(1);
    let mut out = None;
    ui.horizontal(|ui| {
        if let Some(k) = segmented(ui, p, &[tr("Left"), tr("Right"), tr("Top"), tr("Bottom")], cur) {
            out = Some(EDGES[k]);
        }
    });
    ui.add_space(12.0);
    out
}

/// Barre de titre maison : glisser pour déplacer, réduire, fermer (pas de plein écran).
fn title_bar(ui: &mut Ui, p: &Pal, sidebar: bool) {
    title_bar_with(ui, p, sidebar, &format!("Traverse — {}", tr("Settings")));
}

/// Bords étirables : Windows n'en donne pas à une fenêtre sans cadre système. (Pas en haut :
/// c'est la barre de titre, qui sert à déplacer.)
fn resize_edges(ctx: &egui::Context) {
    use egui::{CursorIcon, ResizeDirection as D};
    const GRIP: f32 = 8.0;
    let (pos, pressed, down, max) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.primary_pressed(), i.pointer.primary_down(), i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false)));
    let (Some(pos), false) = (pos, max) else { return };
    let r = ctx.content_rect();
    if !r.contains(pos) || pos.y < r.top() + TITLE_H || (down && !pressed) {
        return;
    }
    let (left, right, bottom) = (pos.x < r.left() + GRIP, pos.x > r.right() - GRIP, pos.y > r.bottom() - GRIP);
    let (dir, icon) = match (left, right, bottom) {
        (true, _, true) => (D::SouthWest, CursorIcon::ResizeSouthWest),
        (_, true, true) => (D::SouthEast, CursorIcon::ResizeSouthEast),
        (true, _, _) => (D::West, CursorIcon::ResizeWest),
        (_, true, _) => (D::East, CursorIcon::ResizeEast),
        (_, _, true) => (D::South, CursorIcon::ResizeSouth),
        _ => return,
    };
    ctx.set_cursor_icon(icon);
    if pressed {
        ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
    }
}

fn title_bar_with(ui: &mut Ui, p: &Pal, sidebar: bool, title: &str) {
    title_bar_full(ui, p, sidebar, title, false);
}

/// `grow` : avec un bouton « agrandir » (et le double-clic sur la barre).
fn title_bar_full(ui: &mut Ui, p: &Pal, sidebar: bool, title: &str, grow: bool) {
    let r = ui.max_rect();
    let painter = ui.painter().clone();
    painter.rect_filled(r, 0.0, p.bg);
    if sidebar {
        painter.rect_filled(Rect::from_min_size(r.min, Vec2::new(SIDEBAR_W, r.height())), 0.0, p.sidebar);
    }
    let drag = ui.interact(r, egui::Id::new("titlebar"), Sense::click_and_drag());
    if drag.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    painter.text(Pos2::new(r.left() + 16.0, r.center().y), Align2::LEFT_CENTER, title, FontId::proportional(12.5), p.sub);
    let bw = 44.0;
    let close = Rect::from_min_max(Pos2::new(r.right() - bw, r.top()), r.max);
    let max = close.translate(Vec2::new(-bw, 0.0));
    let min = if grow { max.translate(Vec2::new(-bw, 0.0)) } else { max };
    if grow {
        let r = ui.interact(max, egui::Id::new("tb-max"), Sense::click());
        if r.hovered() {
            painter.rect_filled(max, 0.0, p.hover);
        }
        painter.rect_stroke(Rect::from_center_size(max.center(), Vec2::splat(10.0)), 1.0, Stroke::new(1.2, if r.hovered() { p.text } else { p.sub }), egui::StrokeKind::Middle);
        if r.clicked() || drag.double_clicked() {
            let now = ui.input(|i| i.viewport().maximized.unwrap_or(false));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!now));
        }
    }
    let rc = ui.interact(close, egui::Id::new("tb-close"), Sense::click());
    let rm = ui.interact(min, egui::Id::new("tb-min"), Sense::click());
    let mut glyph = p.sub;
    if rc.hovered() {
        painter.rect_filled(close, 0.0, Color32::from_rgb(232, 17, 35));
        glyph = Color32::WHITE;
    }
    let c = close.center();
    let s = Stroke::new(1.2, glyph);
    painter.line_segment([c + Vec2::new(-5.0, -5.0), c + Vec2::new(5.0, 5.0)], s);
    painter.line_segment([c + Vec2::new(-5.0, 5.0), c + Vec2::new(5.0, -5.0)], s);
    if rm.hovered() {
        painter.rect_filled(min, 0.0, p.hover);
    }
    let m = min.center();
    painter.line_segment([m + Vec2::new(-5.0, 0.0), m + Vec2::new(5.0, 0.0)], Stroke::new(1.2, if rm.hovered() { p.text } else { p.sub }));
    if rc.clicked() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
    }
    if rm.clicked() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true));
    }
}

const SIDEBAR_W: f32 = 210.0;
const TITLE_H: f32 = 34.0;
const WIZARD_SIZE: [f32; 2] = [480.0, 660.0];
const MAIN_SIZE: [f32; 2] = [800.0, 560.0];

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
    style_window(WINDOW_TITLE, dark, caption, text)
}

/// Coins arrondis et bordure fine (Windows 11) pour la fenêtre qui porte ce titre.
fn style_window(window_title: &str, dark: bool, caption: Color32, text: Color32) -> bool {
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(hwnd: *mut std::ffi::c_void, attr: u32, value: *const std::ffi::c_void, size: u32) -> i32;
    }
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> *mut std::ffi::c_void;
    }
    let title: Vec<u16> = window_title.encode_utf16().chain(Some(0)).collect();
    let rgb = |c: Color32| (c.r() as u32) | (c.g() as u32) << 8 | (c.b() as u32) << 16;
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd.is_null() {
            return false;
        }
        let dark_flag: i32 = dark as i32;
        // 20 : thème sombre des contrôles du cadre ; 35/36/34 : couleurs du titre, du texte, de la bordure.
        DwmSetWindowAttribute(hwnd, 20, &dark_flag as *const i32 as *const _, 4);
        // 33 : coins arrondis (Windows 11), même sans cadre système.
        let round: i32 = 2;
        DwmSetWindowAttribute(hwnd, 33, &round as *const i32 as *const _, 4);
        for (attr, color) in [(35u32, rgb(caption)), (36, rgb(text)), (34, rgb(p_border(caption)))] {
            DwmSetWindowAttribute(hwnd, attr, &color as *const u32 as *const _, 4);
        }
    }
    true
}

/// Coins droits et aucune bordure : rien d'autre que l'image dans un partage d'écran.
fn bare_window(window_title: &str) {
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(hwnd: *mut std::ffi::c_void, attr: u32, value: *const std::ffi::c_void, size: u32) -> i32;
    }
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> *mut std::ffi::c_void;
    }
    let title: Vec<u16> = window_title.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        // 33 : coins (1 = droits) ; 34 : bordure (0xFFFFFFFE = aucune).
        for (attr, v) in [(33u32, 1u32), (34, 0xFFFF_FFFE)] {
            DwmSetWindowAttribute(hwnd, attr, &v as *const u32 as *const _, 4);
        }
    }
}

/// Bordure fine un peu plus claire que le fond.
fn p_border(c: Color32) -> Color32 {
    Color32::from_rgb(c.r().saturating_add(28), c.g().saturating_add(28), c.b().saturating_add(30))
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
/// Éditeur de disposition : cet écran, et la partie du bord (entre deux poignées) qui mène à
/// l'autre ordinateur. Renvoie la nouvelle partie quand on lâche une poignée.
fn span_editor(ui: &mut Ui, p: &Pal, edge: Edge, span: (f32, f32), id: &str) -> Option<(f32, f32)> {
    let key = egui::Id::new(("span", id));
    let mut cur: (f32, f32) = ui.data(|d| d.get_temp(key)).unwrap_or(span);
    let (area, _) = ui.allocate_exact_size(Vec2::new(ui.available_width().min(360.0), 150.0), Sense::hover());
    let screen = Rect::from_center_size(area.center(), Vec2::new(170.0, 100.0));
    let painter = ui.painter().clone();
    painter.rect_filled(screen, 8.0, p.sub.gamma_multiply(0.12));
    painter.text(screen.center(), egui::Align2::CENTER_CENTER, tr("This screen"), FontId::proportional(12.0), p.sub);
    let vertical = matches!(edge, Edge::Left | Edge::Right);
    let at = |f: f32| -> Pos2 {
        match edge {
            Edge::Right => Pos2::new(screen.right(), screen.top() + f * screen.height()),
            Edge::Left => Pos2::new(screen.left(), screen.top() + f * screen.height()),
            Edge::Top => Pos2::new(screen.left() + f * screen.width(), screen.top()),
            Edge::Bottom => Pos2::new(screen.left() + f * screen.width(), screen.bottom()),
        }
    };
    // L'autre écran, collé à la partie choisie.
    let (a, b) = (at(cur.0), at(cur.1));
    let out = match edge {
        Edge::Right => Vec2::new(6.0, 0.0),
        Edge::Left => Vec2::new(-46.0, 0.0),
        Edge::Top => Vec2::new(0.0, -46.0),
        Edge::Bottom => Vec2::new(0.0, 6.0),
    };
    let thick = if vertical { Vec2::new(40.0, 0.0) } else { Vec2::new(0.0, 40.0) };
    painter.rect_filled(Rect::from_min_max(a + out, b + out + thick), 6.0, p.accent.gamma_multiply(0.25));
    painter.line_segment([a, b], Stroke::new(4.0, p.accent));
    let mut done = false;
    for (i, f) in [cur.0, cur.1].into_iter().enumerate() {
        let c = at(f);
        let r = ui.interact(Rect::from_center_size(c, Vec2::splat(22.0)), key.with(i), Sense::drag());
        painter.circle_filled(c, if r.hovered() || r.dragged() { 8.0 } else { 6.5 }, p.accent);
        if r.dragged() {
            if let Some(pos) = r.interact_pointer_pos() {
                let f = if vertical { (pos.y - screen.top()) / screen.height() } else { (pos.x - screen.left()) / screen.width() };
                let f = f.clamp(0.0, 1.0);
                if i == 0 {
                    cur.0 = f.min(cur.1 - 0.1);
                } else {
                    cur.1 = f.max(cur.0 + 0.1);
                }
                cur = crate::config::clean_span(cur.0, cur.1);
            }
        }
        done |= r.drag_stopped();
    }
    if done {
        ui.data_mut(|d| d.remove::<(f32, f32)>(key));
        return Some(cur);
    }
    ui.data_mut(|d| d.insert_temp(key, cur));
    None
}

fn edge_picker(ui: &mut Ui, p: &Pal, current: Edge, label: &str, id: &str, here: &str) -> Option<Edge> {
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
            let g = elided(ui, label, FontId::proportional(12.5), p.accent, r.width() - 12.0);
            ui.painter().galley(r.center() - g.size() / 2.0, g, p.accent);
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
    let g = elided(ui, here, FontId::new(13.0, semibold()), p.text, me.width() - 12.0);
    ui.painter().galley(Pos2::new(me.center().x - g.size().x / 2.0, me.center().y - g.size().y + 2.0), g, p.text);
    ui.painter().text(Pos2::new(me.center().x, me.center().y + 10.0), Align2::CENTER_CENTER, tr("Main computer"), FontId::proportional(11.0), p.sub);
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
        // Barre de défilement : visible pendant le défilement, puis s'efface.
        if ctx.input(|i| i.smooth_scroll_delta != Vec2::ZERO || i.raw.events.iter().any(|e| matches!(e, egui::Event::MouseWheel { .. }))) {
            self.scrolled_at = Some(Instant::now());
        }
        let since = self.scrolled_at.map(|t| t.elapsed().as_secs_f32()).unwrap_or(9.0);
        let alpha = if since < 0.8 { 1.0 } else { (1.0 - (since - 0.8) / 0.35).max(0.0) };
        if alpha > 0.0 {
            ctx.request_repaint();
        }
        thin_scroll(ui, alpha);
        self.refresh_shared();

        let st = self.status.lock().unwrap().clone();
        // `--wizard` : aperçu de l'assistant sans toucher à la configuration.
        let preview = std::env::args().any(|a| a == "--wizard" || a.starts_with("--wizard="));
        let mut st = st;
        if preview {
            if let Some(s) = st.as_mut() {
                s.setup_done = false;
            }
        }
        let wizard = st.as_ref().is_some_and(|s| !s.setup_done);
        if let Some(s) = &st {
            if !s.lang.is_empty() && s.lang != self.lang_seen {
                let was_hant = crate::i18n::current_lang() == "zh-Hant";
                self.lang_seen = s.lang.clone();
                crate::i18n::set_lang(&s.lang);
                if (crate::i18n::current_lang() == "zh-Hant") != was_hant {
                    setup_fonts(&ctx);
                }
            }
            if self.narrow != Some(!s.setup_done) {
                self.narrow = Some(!s.setup_done);
                let size = Vec2::from(if s.setup_done { MAIN_SIZE } else { WIZARD_SIZE });
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                if let Some(m) = ctx.input(|i| i.viewport().monitor_size) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(((m - size) / 2.0).max(Vec2::ZERO).to_pos2()));
                }
            }
        }
        egui::Panel::top("titlebar")
            .exact_size(TITLE_H)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE)
            .show(ui, |ui| title_bar(ui, &p, !wizard));
        if let (true, Some(s)) = (wizard, &st) {
            egui::CentralPanel::default()
                .frame(Frame::default().fill(p.bg).inner_margin(Margin { left: 0, right: 0, top: 6, bottom: 20 }))
                .show(ui, |ui| self.wizard(ui, &p, s));
            return;
        }

        egui::Panel::left("categories")
            .exact_size(SIDEBAR_W)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::default().fill(p.sidebar).inner_margin(Margin { left: 10, right: 10, top: 4, bottom: 10 }))
            .show(ui, |ui| self.sidebar(ui, &p));
        egui::CentralPanel::default()
            .frame(Frame::default().fill(p.bg))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .content_margin(Margin { left: 28, right: 28, top: 8, bottom: 16 })
                    .show(ui, |ui| self.content(ui, &p, &st));
            });
    }
}

// ---------------------------------------------------------------- fenêtre de transfert

/// "12,3 Mo", "850 Ko"…
fn human_size(b: u64) -> String {
    let b = b as f64;
    let (v, unit) = if b >= 1e9 {
        (b / 1e9, "Go")
    } else if b >= 1e6 {
        (b / 1e6, "Mo")
    } else {
        (b / 1e3, "Ko")
    };
    let s = if v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") };
    format!("{} {unit}", s.replace('.', ","))
}

struct Transfers {
    status: Arc<Mutex<Option<Snapshot>>>,
    seen: bool,
    empty_since: Option<Instant>,
    placed: bool,
    title_styled: bool,
}

impl eframe::App for Transfers {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let cfg_theme = Config::load().theme;
        let dark = match cfg_theme.as_str() {
            "dark" => true,
            "light" => false,
            _ => ctx.system_theme() != Some(egui::Theme::Light),
        };
        let p = pal(dark);
        apply_style(&ctx, &p);
        if !self.title_styled {
            self.title_styled = style_window(TRANSFER_TITLE, dark, p.bg, p.text);
        }
        if !self.placed {
            if let Some(m) = ctx.input(|i| i.viewport().monitor_size) {
                let pos = Pos2::new(m.x - TRANSFER_SIZE[0] - 24.0, m.y - TRANSFER_SIZE[1] - 72.0);
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos.max(Pos2::ZERO)));
                self.placed = true;
            }
        }
        let xfers = self.status.lock().unwrap().as_ref().map(|s| s.xfers.clone()).unwrap_or_default();
        if xfers.is_empty() {
            let t = *self.empty_since.get_or_insert_with(Instant::now);
            if self.seen && t.elapsed() > Duration::from_millis(600) || t.elapsed() > Duration::from_secs(6) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        } else {
            self.seen = true;
            self.empty_since = None;
        }
        egui::Panel::top("titlebar")
            .exact_size(TITLE_H)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE)
            .show(ui, |ui| title_bar_with(ui, &p, false, &format!("Traverse — {}", tr("Transfers"))));
        egui::CentralPanel::default()
            .frame(Frame::default().fill(p.bg).inner_margin(Margin { left: 18, right: 18, top: 4, bottom: 16 }))
            .show(ui, |ui| {
                // Le plus récent en premier, deux au plus.
                for x in xfers.iter().rev().take(2) {
                    transfer_row(ui, &p, x);
                    ui.add_space(10.0);
                }
                if xfers.len() > 2 {
                    ui.label(RichText::new(crate::i18n::trf("And {} more", &[&(xfers.len() - 2).to_string()])).color(p.sub).size(12.0));
                }
            });
        ctx.request_repaint_after(Duration::from_millis(200));
    }
}

fn transfer_row(ui: &mut Ui, p: &Pal, x: &crate::bulk::XferView) {
    let head = match (x.sending, x.state) {
        (true, 0) => tr("Sending"),
        (true, 1) => tr("Sent"),
        (false, 0) => tr("Receiving"),
        (false, 1) => tr("Received"),
        _ => tr("Transfer interrupted"),
    };
    let w = ui.available_width();
    let name = if x.name.is_empty() { tr("Files").to_string() } else { x.name.clone() };
    let reveal = !x.sending && x.state == 1 && !x.path.is_empty();
    ui.horizontal(|ui| {
        ui.label(RichText::new(head).color(if x.state == 2 { RED } else { p.sub }).size(12.0));
    });
    let btn_w = if reveal { 92.0 } else { 0.0 };
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::hover());
    let g = elided(ui, &name, FontId::new(15.0, semibold()), p.text, w - btn_w);
    ui.painter().galley(Pos2::new(r.left(), r.center().y - g.size().y / 2.0), g, p.text);
    if reveal {
        let b = Rect::from_min_size(Pos2::new(r.right() - 84.0, r.top() - 2.0), Vec2::new(84.0, 26.0));
        let resp = ui.interact(b, egui::Id::new(("reveal", x.id)), Sense::click());
        ui.painter().rect_filled(b, 7.0, if resp.hovered() { p.hover } else { p.ctrl });
        ui.painter().text(b.center(), Align2::CENTER_CENTER, tr("Show"), FontId::proportional(13.0), p.text);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            let mut arg = std::ffi::OsString::from("/select,");
            arg.push(&x.path);
            let _ = std::process::Command::new("explorer").arg(arg).spawn();
        }
    }
    ui.add_space(8.0);
    let (bar, _) = ui.allocate_exact_size(Vec2::new(w, 6.0), Sense::hover());
    ui.painter().rect_filled(bar, 3.0, p.ctrl);
    let frac = if x.total > 0 { (x.done as f32 / x.total as f32).clamp(0.0, 1.0) } else if x.state == 1 { 1.0 } else { 0.0 };
    if x.total == 0 && x.state == 0 {
        // Taille inconnue (ancienne version en face) : segment qui va et vient.
        let t = ui.input(|i| i.time) as f32;
        let k = (t * 1.3).fract();
        let seg = Rect::from_min_size(Pos2::new(bar.left() + (bar.width() * 1.3 * k) - bar.width() * 0.3, bar.top()), Vec2::new(bar.width() * 0.3, bar.height()));
        ui.painter().with_clip_rect(bar).rect_filled(seg, 3.0, p.accent);
    } else if frac > 0.0 {
        let fill = Rect::from_min_size(bar.min, Vec2::new((bar.width() * frac).max(6.0), bar.height()));
        let c = if x.state == 2 { RED } else if x.state == 1 { Color32::from_rgb(52, 199, 89) } else { p.accent };
        ui.painter().rect_filled(fill, 3.0, c);
    }
    ui.add_space(6.0);
    let detail = if x.total > 0 {
        if x.state == 0 && x.rate > 0 {
            let left = x.total.saturating_sub(x.done) / x.rate.max(1);
            let eta = if left >= 60 { format!("{} min", left / 60 + 1) } else { format!("{} s", left.max(1)) };
            crate::i18n::trf("{} of {}, {}/s, {} left", &[&human_size(x.done), &human_size(x.total), &human_size(x.rate), &eta])
        } else {
            crate::i18n::trf("{} of {}", &[&human_size(x.done), &human_size(x.total)])
        }
    } else {
        human_size(x.done)
    };
    ui.label(RichText::new(detail).color(p.sub).size(12.0));
}

const TRANSFER_TITLE: &str = "Transferts Traverse";
const TRANSFER_SIZE: [f32; 2] = [380.0, 150.0];

pub fn run_transfers() {
    let cfg = Config::load();
    crate::i18n::set_lang(&cfg.lang);
    let status: Arc<Mutex<Option<Snapshot>>> = Arc::new(Mutex::new(None));
    let icon = egui::IconData { rgba: APP_ICON_64.to_vec(), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TRANSFER_TITLE)
            .with_inner_size(TRANSFER_SIZE)
            .with_decorations(false)
            .with_resizable(false)
            .with_maximize_button(false)
            .with_always_on_top()
            .with_active(false)
            .with_icon(Arc::new(icon)),
        ..Default::default()
    };
    let st = status.clone();
    let _ = eframe::run_native(
        "Traverse transferts",
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            let ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || loop {
                let s = ctl::request("status").map(|s| Snapshot::decode(&s));
                *st.lock().unwrap() = s;
                ctx.request_repaint();
                std::thread::sleep(Duration::from_millis(250));
            });
            Ok(Box::new(Transfers { status, seen: false, empty_since: None, placed: false, title_styled: false }))
        }),
    );
}

pub fn run() {
    let cfg = Config::load();
    crate::i18n::set_lang(&cfg.lang);
    let status: Arc<Mutex<Option<Snapshot>>> = Arc::new(Mutex::new(ctl::request("status").map(|s| Snapshot::decode(&s))));
    let icon = egui::IconData { rgba: APP_ICON_64.to_vec(), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(WINDOW_TITLE)
            .with_inner_size(if cfg.setup_done { MAIN_SIZE } else { WIZARD_SIZE })
            .with_decorations(false)
            .with_resizable(false)
            .with_maximize_button(false)
            .with_icon(Arc::new(icon)),
        centered: true,
        ..Default::default()
    };
    let st = status.clone();
    let setup_done = cfg.setup_done;
    let start_page = if std::env::args().any(|a| a == "--devices") {
        Page::Devices
    } else if !crate::news::read().is_empty() {
        Page::News
    } else {
        Page::General
    };
    let r = eframe::run_native(
        "Traverse",
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            let _ = LIVE.set((status.clone(), cc.egui_ctx.clone()));
            // État de l'appli rafraîchi chaque seconde, hors du fil d'affichage.
            let ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || loop {
                let mut s = ctl::request("status").map(|s| Snapshot::decode(&s));
                if let Some(s) = s.as_mut() {
                    keep_choices(s);
                }
                *st.lock().unwrap() = s;
                ctx.request_repaint();
                std::thread::sleep(Duration::from_secs(1));
            });
            Ok(Box::new(Settings {
                name: cfg.name.clone(),
                peer_ip: cfg.peer_ip.clone(),
                // `--wizard=N` : aperçu d'une étape précise.
                wizard_step: std::env::args().find_map(|a| a.strip_prefix("--wizard=").and_then(|n| n.parse().ok())).unwrap_or(0),
                lang_seen: String::new(),
                title_styled: None,
                logo: None,
                mark: None,
                picked: Default::default(),
                narrow: Some(!setup_done),
                scrolled_at: None,
                cfg_mtime: None,
                exclude: cfg.exclude.clone(),
                cfg,
                page: start_page,
                other: String::new(),
                status,
                flash: None,
                installing: None,
                last_dark: None,
                recording: false,
                panic_err: None,
                recording_switch: false,
                new_profile: String::new(),
                snips: None,
            }))
        }),
    );
    if let Err(e) = r {
        config::log(&format!("réglages : {e}"));
    }
}

// ---------------------------------------------------------------- installation (Windows)

pub const INSTALL_TITLE: &str = "Installer Traverse";
const INSTALL_SIZE: [f32; 2] = [460.0, 560.0];

pub type InstallFn = Arc<dyn Fn(bool, bool) -> Result<(), String> + Send + Sync>;
pub type LaunchFn = Arc<dyn Fn() + Send + Sync>;

struct Installer {
    step: u8, // 0 choix, 1 installation, 2 terminé, 3 erreur
    autostart: bool,
    desktop: bool,
    started: Instant,
    shown: Instant,
    result: Arc<Mutex<Option<Result<(), String>>>>,
    logo: Option<egui::TextureHandle>,
    title_styled: bool,
    install: InstallFn,
    launch: LaunchFn,
}

/// Fenêtre d'installation : options, progression, puis « Ouvrir Traverse ».
pub fn run_installer(install: InstallFn, launch: LaunchFn) {
    let cfg = Config::load();
    crate::i18n::set_lang(&cfg.lang);
    let icon = egui::IconData { rgba: APP_ICON_64.to_vec(), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(INSTALL_TITLE)
            .with_inner_size(INSTALL_SIZE)
            .with_decorations(false)
            .with_resizable(false)
            .with_maximize_button(false)
            .with_icon(Arc::new(icon)),
        centered: true,
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Traverse installation",
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            Ok(Box::new(Installer {
                step: 0,
                autostart: true,
                desktop: true,
                started: Instant::now(),
                shown: Instant::now(),
                result: Arc::new(Mutex::new(None)),
                logo: None,
                title_styled: false,
                install,
                launch,
            }))
        }),
    );
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

impl eframe::App for Installer {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let dark = ctx.system_theme() != Some(egui::Theme::Light);
        let p = pal(dark);
        apply_style(&ctx, &p);
        if !self.title_styled {
            self.title_styled = style_window(INSTALL_TITLE, dark, p.bg, p.text);
        }
        if self.logo.is_none() {
            self.logo = logo_texture(&ctx);
        }
        ctx.request_repaint_after(Duration::from_millis(16));
        let t = ctx.input(|i| i.time) as f32;

        // Fin de l'installation : on laisse la barre finir sa course.
        if self.step == 1 {
            let done = self.result.lock().unwrap().clone();
            match done {
                Some(Err(e)) => {
                    self.step = 3;
                    config::log(&format!("installation impossible : {e}"));
                }
                Some(Ok(())) if self.started.elapsed() > Duration::from_millis(1900) => {
                    self.step = 2;
                    self.shown = Instant::now();
                }
                _ => {}
            }
        }

        egui::Panel::top("titlebar")
            .exact_size(TITLE_H)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE)
            .show(ui, |ui| title_bar_with(ui, &p, false, &format!("Traverse — {}", tr("Install"))));
        egui::CentralPanel::default()
            .frame(Frame::default().fill(p.bg).inner_margin(Margin { left: 32, right: 32, top: 6, bottom: 26 }))
            .show(ui, |ui| {
                // Logo qui flotte doucement, apparition en fondu.
                let appear = ease_out(self.shown.elapsed().as_secs_f32() / 0.6);
                ui.add_space(14.0 + (1.0 - appear) * 10.0);
                let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 96.0), Sense::hover());
                if let Some(logo) = &self.logo {
                    let float = (t * 1.6).sin() * 3.0;
                    let img = Rect::from_center_size(r.center() + Vec2::new(0.0, float), Vec2::splat(92.0));
                    ui.painter().image(logo.id(), img, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE.gamma_multiply(appear));
                }
                ui.add_space(10.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("Traverse").family(semibold()).size(26.0).color(p.text));
                    ui.label(RichText::new(crate::i18n::trf("Version {}", &[env!("CARGO_PKG_VERSION")])).color(p.sub).size(12.5));
                });
                ui.add_space(18.0);

                match self.step {
                    0 => {
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new(tr("One mouse and keyboard for all your computers.")).color(p.sub).size(14.0));
                        });
                        ui.add_space(18.0);
                        card(ui, &p, |ui| {
                            let mut a = false;
                            row(ui, &p, tr("Start with Windows"), Some(tr("Traverse starts by itself when you sign in.")), |ui| a = toggle(ui, &p, self.autostart));
                            if a {
                                self.autostart = !self.autostart;
                            }
                            separator(ui, &p);
                            let mut d = false;
                            row(ui, &p, tr("Desktop shortcut"), None, |ui| d = toggle(ui, &p, self.desktop));
                            if d {
                                self.desktop = !self.desktop;
                            }
                        });
                        ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(120.0, 26.0), Sense::click());
                            ui.painter().text(r.center(), Align2::CENTER_CENTER, tr("Cancel"), FontId::proportional(13.0), if resp.hovered() { p.text } else { p.sub });
                            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                            ui.add_space(6.0);
                            if wide_button(ui, &p, tr("Install")) {
                                self.step = 1;
                                self.started = Instant::now();
                                let (install, result) = (self.install.clone(), self.result.clone());
                                let (a, d) = (self.autostart, self.desktop);
                                std::thread::spawn(move || {
                                    let r = install(a, d);
                                    *result.lock().unwrap() = Some(r);
                                });
                            }
                        });
                    }
                    1 => {
                        ui.add_space(26.0);
                        let k = ease_out(self.started.elapsed().as_secs_f32() / 1.9);
                        let finished = self.result.lock().unwrap().is_some();
                        let frac = if finished { k } else { k.min(0.92) };
                        let text = if frac < 0.4 {
                            tr("Copying Traverse…")
                        } else if frac < 0.8 {
                            tr("Creating shortcuts…")
                        } else {
                            tr("Almost done…")
                        };
                        ui.vertical_centered(|ui| ui.label(RichText::new(text).color(p.text).size(14.5)));
                        ui.add_space(14.0);
                        let w = ui.available_width();
                        let (bar, _) = ui.allocate_exact_size(Vec2::new(w, 8.0), Sense::hover());
                        ui.painter().rect_filled(bar, 4.0, p.ctrl);
                        let fill = Rect::from_min_size(bar.min, Vec2::new((bar.width() * frac).max(8.0), bar.height()));
                        ui.painter().rect_filled(fill, 4.0, p.accent);
                        // Reflet qui glisse sur la barre.
                        let x = fill.left() + (t * 0.9).fract() * (fill.width() + 60.0) - 30.0;
                        let shine = Rect::from_center_size(Pos2::new(x, fill.center().y), Vec2::new(30.0, fill.height()));
                        ui.painter().with_clip_rect(fill).rect_filled(shine, 4.0, Color32::from_white_alpha(60));
                    }
                    2 => {
                        let k = ease_out(self.shown.elapsed().as_secs_f32() / 0.5);
                        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 64.0), Sense::hover());
                        let c = r.center();
                        let green = Color32::from_rgb(52, 199, 89);
                        ui.painter().circle_filled(c, 26.0 * (0.6 + 0.4 * k), green.gamma_multiply(k));
                        let pts = [c + Vec2::new(-10.0, 0.5), c + Vec2::new(-3.0, 7.5), c + Vec2::new(11.0, -7.0)];
                        // Coche tracée progressivement.
                        let d = ease_out((self.shown.elapsed().as_secs_f32() - 0.2) / 0.45);
                        let mid = if d < 0.4 { pts[0] + (pts[1] - pts[0]) * (d / 0.4) } else { pts[1] };
                        let mut line = vec![pts[0], mid];
                        if d >= 0.4 {
                            line.push(pts[1] + (pts[2] - pts[1]) * ((d - 0.4) / 0.6));
                        }
                        if d > 0.0 {
                            ui.painter().add(egui::Shape::line(line, Stroke::new(3.2, Color32::WHITE)));
                        }
                        ui.add_space(14.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new(tr("Traverse is installed")).family(semibold()).size(19.0).color(p.text));
                            ui.add_space(4.0);
                            ui.label(RichText::new(tr("Install it on your other computer too, then click Connect.")).color(p.sub).size(13.5));
                        });
                        ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                            if wide_button(ui, &p, tr("Open Traverse")) {
                                (self.launch)();
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        });
                    }
                    _ => {
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new(tr("The installation could not finish.")).family(semibold()).size(16.0).color(p.text));
                            ui.add_space(6.0);
                            if let Some(Err(e)) = self.result.lock().unwrap().as_ref() {
                                ui.label(RichText::new(e).color(p.sub).size(12.5));
                            }
                        });
                        ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                            if wide_button(ui, &p, tr("Close")) {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        });
                    }
                }
            });
    }
}

// ---------------------------------------------------------------- fenêtres à la place de celles de Windows

const DIALOG_TITLE: &str = "Traverse";
const DIALOG_SIZE: [f32; 2] = [440.0, 214.0];

struct Dialog {
    message: String,
    yes: String,
    no: String,
    answer: Arc<Mutex<bool>>,
    logo: Option<egui::TextureHandle>,
    title_styled: bool,
    shown: Instant,
}

/// Question ou message au style de Traverse (remplace la boîte de dialogue de Windows).
/// `no` vide : un seul bouton. Renvoie vrai si on a cliqué `yes`.
pub fn run_dialog(message: &str, yes: &str, no: &str) -> bool {
    let cfg = Config::load();
    crate::i18n::set_lang(&cfg.lang);
    let answer = Arc::new(Mutex::new(false));
    let icon = egui::IconData { rgba: APP_ICON_64.to_vec(), width: 64, height: 64 };
    // Hauteur selon la longueur du texte (environ 48 caractères par ligne).
    // Lignes non vides (environ 44 caractères par ligne) ; les lignes vides font un petit écart.
    let lines = message.lines().map(|l| if l.trim().is_empty() { 0.3 } else { l.chars().count().div_ceil(44).max(1) as f32 }).sum::<f32>().max(1.0);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(DIALOG_TITLE)
            .with_inner_size([DIALOG_SIZE[0], TITLE_H + 6.0 + (lines * 20.0 + 8.0).max(52.0) + 18.0 + 30.0 + 20.0])
            .with_decorations(false)
            .with_resizable(false)
            .with_always_on_top()
            .with_active(true)
            .with_icon(Arc::new(icon)),
        centered: true,
        ..Default::default()
    };
    let (m, y, n, a) = (message.to_string(), yes.to_string(), no.to_string(), answer.clone());
    let _ = eframe::run_native(
        "Traverse dialogue",
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            Ok(Box::new(Dialog { message: m, yes: y, no: n, answer: a, logo: None, title_styled: false, shown: Instant::now() }))
        }),
    );
    let r = *answer.lock().unwrap();
    r
}

impl eframe::App for Dialog {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let dark = ctx.system_theme() != Some(egui::Theme::Light);
        let p = pal(dark);
        apply_style(&ctx, &p);
        if !self.title_styled {
            self.title_styled = style_window(DIALOG_TITLE, dark, p.bg, p.text);
        }
        if self.logo.is_none() {
            self.logo = logo_texture(&ctx);
        }
        let (enter, esc) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        if enter {
            *self.answer.lock().unwrap() = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if esc {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let k = ease_out(self.shown.elapsed().as_secs_f32() / 0.35);
        if k < 1.0 {
            ctx.request_repaint();
        }
        egui::Panel::top("titlebar")
            .exact_size(TITLE_H)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE)
            .show(ui, |ui| title_bar_with(ui, &p, false, DIALOG_TITLE));
        egui::CentralPanel::default()
            .frame(Frame::default().fill(p.bg).inner_margin(Margin { left: 24, right: 24, top: 6, bottom: 20 }))
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
                    if let Some(logo) = &self.logo {
                        let img = Rect::from_center_size(r.center() + Vec2::new(0.0, (1.0 - k) * 6.0), Vec2::splat(48.0));
                        ui.painter().image(logo.id(), img, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE.gamma_multiply(k));
                    }
                    ui.add_space(14.0);
                    ui.vertical(|ui| {
                        ui.add_space(4.0);
                        let mut first = true;
                        for line in self.message.split('\n') {
                            if line.trim().is_empty() {
                                ui.add_space(6.0);
                                continue;
                            }
                            let rt = RichText::new(line).size(if first { 14.5 } else { 13.5 });
                            ui.label(if first { rt.family(semibold()).color(p.text) } else { rt.color(p.sub) });
                            first = false;
                        }
                    });
                });
                ui.with_layout(Layout::bottom_up(Align::Max), |ui| {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if button(ui, &p, &self.yes, true).clicked() {
                                *self.answer.lock().unwrap() = true;
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                            if !self.no.is_empty() {
                                ui.add_space(8.0);
                                if button(ui, &p, &self.no, false).clicked() {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                            }
                        });
                    });
                });
            });
    }
}

// ---------------------------------------------------------------- bulle de notification

const TOAST_TITLE: &str = "Traverse notification";
const TOAST_W: f32 = 360.0;

/// Hauteur de la bulle selon son texte (environ 44 caractères par ligne).
fn toast_height(text: &str) -> f32 {
    let lines: usize = text.lines().map(|l| l.chars().count().div_ceil(44).max(1)).sum::<usize>().max(1);
    34.0 + 18.0 * lines as f32 + 6.0
}

struct Toast {
    text: String,
    shown: Instant,
    placed: bool,
    styled: bool,
    logo: Option<egui::TextureHandle>,
}

/// Petite bulle en bas à droite de l'écran, qui disparaît toute seule (remplace les
/// notifications de Windows, signées « Windows PowerShell »).
pub fn run_toast(text: &str) {
    let cfg = Config::load();
    crate::i18n::set_lang(&cfg.lang);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TOAST_TITLE)
            .with_inner_size([TOAST_W, toast_height(text).max(64.0)])
            .with_decorations(false)
            .with_resizable(false)
            .with_always_on_top()
            .with_active(false)
            .with_taskbar(false),
        ..Default::default()
    };
    let t = text.to_string();
    let _ = eframe::run_native(
        "Traverse bulle",
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            Ok(Box::new(Toast { text: t, shown: Instant::now(), placed: false, styled: false, logo: None }))
        }),
    );
}

impl eframe::App for Toast {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let dark = ctx.system_theme() != Some(egui::Theme::Light);
        let p = pal(dark);
        apply_style(&ctx, &p);
        if !self.styled {
            self.styled = style_window(TOAST_TITLE, dark, p.card, p.text);
        }
        if self.logo.is_none() {
            self.logo = logo_texture(&ctx);
        }
        let t = self.shown.elapsed().as_secs_f32();
        if !self.placed {
            if let Some(m) = ctx.input(|i| i.viewport().monitor_size) {
                let pos = Pos2::new(m.x - TOAST_W - 18.0, m.y - toast_height(&self.text).max(64.0) - 64.0);
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos.max(Pos2::ZERO)));
                self.placed = true;
            }
        }
        // Visible 5 s, puis s'efface ; un clic la ferme.
        let alpha = ease_out(t / 0.3).min(((5.6 - t) / 0.5).clamp(0.0, 1.0));
        if t > 5.6 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint_after(Duration::from_millis(16));
        egui::CentralPanel::default()
            .frame(Frame::default().fill(p.card).inner_margin(Margin { left: 14, right: 14, top: 10, bottom: 8 }))
            .show(ui, |ui| {
                let r = ui.max_rect();
                if ui.interact(r, egui::Id::new("toast"), Sense::click()).clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                ui.horizontal_top(|ui| {
                    let (lr, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                    if let Some(logo) = &self.logo {
                        ui.painter().image(logo.id(), lr, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE.gamma_multiply(alpha));
                    }
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new("Traverse").family(semibold()).size(13.0).color(p.text.gamma_multiply(alpha)));
                        ui.add(egui::Label::new(RichText::new(&self.text).size(12.5).color(p.sub.gamma_multiply(alpha))).wrap());
                    });
                });
            });
    }
}

// ---------------------------------------------------------------- QR code pour le téléphone

const QR_TITLE: &str = "Send to phone";

struct QrWin {
    url: String,
    modules: Vec<bool>,
    width: usize,
    styled: bool,
    /// Ouverture de la fenêtre = début du partage (fermé au bout de 10 minutes).
    opened: std::time::Instant,
    /// Appli du téléphone : adresse permanente, pas de compte à rebours.
    app: bool,
}

/// Temps restant avant la fermeture de l'adresse du téléphone (« 9:42 »), None si expirée.
fn qr_left(opened: std::time::Instant) -> Option<String> {
    let left = 600u64.checked_sub(opened.elapsed().as_secs())?;
    (left > 0).then(|| format!("{}:{:02}", left / 60, left % 60))
}

pub fn run_qr(url: &str, app: bool) {
    let cfg = Config::load();
    crate::i18n::set_lang(&cfg.lang);
    let Ok(code) = qrcode::QrCode::new(url.as_bytes()) else { return };
    let width = code.width();
    let modules: Vec<bool> = code.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect();
    let icon = egui::IconData { rgba: APP_ICON_64.to_vec(), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(QR_TITLE)
            .with_inner_size([380.0, 500.0])
            .with_decorations(false)
            .with_resizable(false)
            .with_always_on_top()
            .with_icon(Arc::new(icon)),
        centered: true,
        ..Default::default()
    };
    let u = url.to_string();
    let _ = eframe::run_native(
        "Traverse QR",
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            Ok(Box::new(QrWin { url: u, modules, width, styled: false, opened: std::time::Instant::now(), app }))
        }),
    );
}

impl eframe::App for QrWin {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let dark = ctx.system_theme() != Some(egui::Theme::Light);
        let p = pal(dark);
        apply_style(&ctx, &p);
        if !self.styled {
            self.styled = style_window(QR_TITLE, dark, p.bg, p.text);
        }
        egui::Panel::top("titlebar")
            .exact_size(TITLE_H)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE)
            .show(ui, |ui| title_bar_with(ui, &p, false, tr(QR_TITLE)));
        egui::CentralPanel::default()
            .frame(Frame::default().fill(p.bg).inner_margin(Margin { left: 26, right: 26, top: 6, bottom: 22 }))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(tr("Scan with your phone's camera")).family(semibold()).size(16.0));
                    ui.add_space(4.0);
                    ctx.request_repaint_after(std::time::Duration::from_secs(1));
                    let left = if self.app { Some(String::new()) } else { qr_left(self.opened) };
                    let (text, color) = match &left {
                        Some(_) if self.app => (tr("Open the page, then Share › Add to Home Screen. Same Wi-Fi as this computer.").to_string(), p.sub),
                        Some(t) => (crate::i18n::trf("Same Wi-Fi as this computer. {} left.", &[t]), p.sub),
                        None => (tr("Expired: send again from the icon menu.").to_string(), p.accent),
                    };
                    ui.label(RichText::new(text).color(color).size(12.5));
                    ui.add_space(16.0);
                    let side = 268.0;
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
                    ui.painter().rect_filled(r, 16.0, Color32::WHITE);
                    let quiet = 2.0;
                    let cell = (side - 24.0) / (self.width as f32 + quiet * 2.0);
                    let origin = r.min + Vec2::splat(12.0 + quiet * cell);
                    for (i, dark_mod) in self.modules.iter().enumerate() {
                        if *dark_mod {
                            let (x, y) = ((i % self.width) as f32, (i / self.width) as f32);
                            let m = Rect::from_min_size(origin + Vec2::new(x * cell, y * cell), Vec2::splat(cell + 0.5));
                            let ink = if left.is_some() { Color32::from_rgb(20, 20, 24) } else { Color32::from_rgb(200, 200, 204) };
                            ui.painter().rect_filled(m, 0.0, ink);
                        }
                    }
                    ui.add_space(14.0);
                    ui.label(RichText::new(&self.url).color(p.sub).size(11.5));
                    ui.add_space(12.0);
                    if button(ui, &p, tr("Close"), true).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
    }
}

// ---------------------------------------------------------------- aperçu de l'écran d'un autre ordinateur

struct Viewer {
    title: String,
    tex: Option<egui::TextureHandle>,
    /// Images décodées dans un fil à part : l'affichage reste fluide.
    frames: std::sync::mpsc::Receiver<egui::ColorImage>,
    styled: bool,
    full: bool,
    /// À ouvrir en grand dès la première image (écran en direct).
    grow: bool,
}

/// Image d'aperçu ou image de l'écran en direct (JPEG).
fn load_image(path: &std::path::Path) -> Option<egui::ColorImage> {
    if path.extension().is_none_or(|e| e != "jpg") {
        return load_png(path);
    }
    use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
    let data = std::fs::read(path).ok()?;
    let opts = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut dec = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(&data[..]), opts);
    let px = dec.decode().ok()?;
    let (w, h) = dec.dimensions()?;
    (px.len() == w * h * 4).then(|| egui::ColorImage::from_rgba_premultiplied([w, h], &px))
}

fn load_png(path: &std::path::Path) -> Option<egui::ColorImage> {
    let f = std::fs::File::open(path).ok()?;
    let mut dec = png::Decoder::new(std::io::BufReader::new(f));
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
    Some(egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba))
}

pub fn run_viewer(path: &std::path::Path, name: &str) {
    let cfg = Config::load();
    crate::i18n::set_lang(&cfg.lang);
    let title = crate::i18n::trf("{}'s screen", &[name]);
    let live = path.extension().is_some_and(|e| e == "jpg");
    let icon = egui::IconData { rgba: APP_ICON_64.to_vec(), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title.clone())
            .with_inner_size(if live { [1280.0, 720.0 + TITLE_H] } else { [720.0, 450.0 + TITLE_H] })
            .with_min_inner_size([360.0, 240.0])
            .with_decorations(false)
            .with_resizable(true)
            .with_icon(Arc::new(icon)),
        centered: true,
        ..Default::default()
    };
    let p = path.to_path_buf();
    let _ = eframe::run_native(
        "Traverse aperçu",
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            let (tx, frames) = std::sync::mpsc::sync_channel(1);
            let ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || {
                let mut seen = None;
                loop {
                    let m = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
                    if m.is_some() && m != seen {
                        if let Some(img) = load_image(&p) {
                            seen = m;
                            if tx.send(img).is_err() {
                                return;
                            }
                            ctx.request_repaint();
                        }
                    }
                    std::thread::sleep(Duration::from_millis(if live { 8 } else { 300 }));
                }
            });
            Ok(Box::new(Viewer { title, tex: None, frames, styled: false, full: false, grow: live }))
        }),
    );
}

impl eframe::App for Viewer {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let dark = ctx.system_theme() != Some(egui::Theme::Light);
        let p = pal(dark);
        apply_style(&ctx, &p);
        if !self.styled {
            self.styled = style_window(&self.title, dark, p.bg, p.text);
            if self.styled {
                bare_window(&self.title);
            }
        }
        while let Ok(img) = self.frames.try_recv() {
            let opts = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
            match &mut self.tex {
                Some(t) => t.set(img, opts),
                None => self.tex = Some(ctx.load_texture("apercu", img, opts)),
            }
        }
        // Fenêtre à la forme exacte de l'image : ni cadre ni bandes noires quand on la partage.
        // Discord la filme à sa taille réelle : en direct, elle s'ouvre donc en grand.
        if let Some(img) = self.tex.as_ref().map(|t| t.size_vec2()).filter(|s| s.x > 0.0 && s.y > 0.0) {
            let (free, down, screen) = ctx.input(|i| {
                let v = i.viewport();
                (!v.maximized.unwrap_or(false) && !v.fullscreen.unwrap_or(false) && !self.full, i.pointer.any_down(), v.monitor_size)
            });
            let now = ctx.content_rect().size();
            if let (true, Some(m)) = (self.grow, screen) {
                self.grow = false;
                let size = img * (m.x * 0.96 / img.x).min(m.y * 0.92 / img.y);
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(((m - size) * Vec2::new(0.5, 0.35)).to_pos2()));
            } else if free && !down && (now.x * img.y / img.x - now.y).abs() > 2.0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(now.x, now.x * img.y / img.x)));
            }
        }
        let was = self.full;
        if ctx.input(|i| i.key_pressed(egui::Key::F11)) {
            self.full = !self.full;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.full = false;
        }
        egui::CentralPanel::default().frame(Frame::default().fill(Color32::BLACK)).show(ui, |ui| {
            let area = ui.max_rect();
            if ui.interact(area, egui::Id::new("ecran"), Sense::click()).double_clicked() {
                self.full = !self.full;
            }
            match &self.tex {
                Some(t) => {
                    let s = t.size_vec2();
                    let k = (area.width() / s.x).min(area.height() / s.y);
                    let r = Rect::from_center_size(area.center(), s * k);
                    ui.painter().image(t.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                }
                None => {
                    ui.painter().text(area.center(), Align2::CENTER_CENTER, tr("Connecting to the screen…"), FontId::proportional(15.0), Color32::from_gray(170));
                }
            }
        });
        // Barre de titre par-dessus l'image, seulement quand la souris est en haut.
        let r = ctx.content_rect();
        if !self.full && ctx.input(|i| i.pointer.hover_pos()).is_some_and(|m| r.contains(m) && m.y < r.top() + TITLE_H) {
            let bar = Rect::from_min_size(r.min, Vec2::new(r.width(), TITLE_H));
            egui::Area::new(egui::Id::new("barre")).order(egui::Order::Foreground).fixed_pos(r.min).show(&ctx, |ui| {
                ui.scope_builder(egui::UiBuilder::new().max_rect(bar), |ui| {
                    ui.set_min_size(bar.size());
                    title_bar_full(ui, &p, false, &format!("{}   ·   {}", self.title, tr("double-click: full screen")), true);
                });
            });
        }
        resize_edges(&ctx);
        if self.full != was {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.full));
        }
    }
}

// ---------------------------------------------------------------- pastille du minuteur Pomodoro

const CLOCK_TITLE: &str = "Traverse minuteur";
const CLOCK_SIZE: [f32; 2] = [236.0, 78.0];

struct Clock {
    state: Arc<Mutex<Option<(u8, u64)>>>,
    total: (u64, u64),
    placed: bool,
    styled: bool,
}

/// Petite fenêtre toujours visible : temps restant du minuteur, qui se ferme à la fin.
pub fn run_clock() {
    let cfg = Config::load();
    crate::i18n::set_lang(&cfg.lang);
    let state = Arc::new(Mutex::new(None));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(CLOCK_TITLE)
            .with_inner_size(CLOCK_SIZE)
            .with_decorations(false)
            .with_resizable(false)
            .with_always_on_top()
            .with_active(false)
            .with_taskbar(false),
        ..Default::default()
    };
    let st = state.clone();
    let total = (cfg.pomo_work as u64 * 60, cfg.pomo_break as u64 * 60);
    let _ = eframe::run_native(
        "Traverse minuteur",
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            let ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || loop {
                let s = ctl::request("status").map(|s| Snapshot::decode(&s)).and_then(|s| s.pomodoro);
                *st.lock().unwrap() = s;
                ctx.request_repaint();
                std::thread::sleep(Duration::from_millis(500));
            });
            Ok(Box::new(Clock { state, total, placed: false, styled: false }))
        }),
    );
}

impl eframe::App for Clock {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let dark = ctx.system_theme() != Some(egui::Theme::Light);
        let p = pal(dark);
        apply_style(&ctx, &p);
        if !self.styled {
            self.styled = style_window(CLOCK_TITLE, dark, p.card, p.text);
        }
        if !self.placed {
            if let Some(m) = ctx.input(|i| i.viewport().monitor_size) {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(Pos2::new(m.x - CLOCK_SIZE[0] - 20.0, 20.0)));
                self.placed = true;
            }
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        let state = *self.state.lock().unwrap();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        egui::CentralPanel::default()
            .frame(Frame::default().fill(p.card).inner_margin(Margin { left: 14, right: 10, top: 10, bottom: 10 }))
            .show(ui, |ui| {
                // Toute la pastille sert à la déplacer.
                let drag = ui.interact(ui.max_rect(), egui::Id::new("clock-drag"), Sense::click_and_drag());
                if drag.drag_started_by(egui::PointerButton::Primary) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                let Some((kind, end)) = state else {
                    ui.label(RichText::new(tr("Timer stopped")).color(p.sub));
                    if self.placed {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    return;
                };
                let left = end.saturating_sub(now);
                let total = if kind == crate::extras::POMO_WORK { self.total.0 } else { self.total.1 }.max(1);
                let color = if kind == crate::extras::POMO_WORK { Color32::from_rgb(255, 69, 58) } else { Color32::from_rgb(52, 199, 89) };
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let what = if kind == crate::extras::POMO_WORK { tr("Focus") } else { tr("Break") };
                        ui.label(RichText::new(what).size(12.0).color(p.sub));
                        ui.label(RichText::new(crate::extras::clock(left)).family(semibold()).size(26.0).color(p.text));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, &p, "×", false).on_hover_text(tr("Hide")).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        ui.add_space(4.0);
                        if button(ui, &p, "■", false).on_hover_text(tr("Stop")).clicked() {
                            let _ = ctl::request("pomodoro-stop");
                        }
                    });
                });
                // Barre d'avancement.
                let r = ui.max_rect();
                let bar = Rect::from_min_max(Pos2::new(r.left(), r.bottom() - 3.0), Pos2::new(r.right() - 4.0, r.bottom()));
                ui.painter().rect_filled(bar, 1.5, p.ctrl);
                let done = 1.0 - left as f32 / total as f32;
                ui.painter().rect_filled(Rect::from_min_size(bar.min, Vec2::new(bar.width() * done.clamp(0.0, 1.0), bar.height())), 1.5, color);
            });
    }
}

// ---------------------------------------------------------------- chercher un fichier sur un autre ordinateur

struct SearchWin {
    id: u64,
    title: String,
    query: String,
    asked: bool,
    snap: (bool, Vec<String>),
    polled: Option<Instant>,
    fetched: Vec<String>,
    styled: bool,
}

pub fn run_search(id: u64, name: &str) {
    let cfg = Config::load();
    crate::i18n::set_lang(&cfg.lang);
    let title = crate::i18n::trf("Search on {}", &[name]);
    let icon = egui::IconData { rgba: APP_ICON_64.to_vec(), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title.clone())
            .with_inner_size([560.0, 520.0])
            .with_min_inner_size([420.0, 300.0])
            .with_decorations(false)
            .with_resizable(true)
            .with_icon(Arc::new(icon)),
        centered: true,
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Traverse recherche",
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            Ok(Box::new(SearchWin { id, title, query: String::new(), asked: false, snap: (false, Vec::new()), polled: None, fetched: Vec::new(), styled: false }))
        }),
    );
}

impl eframe::App for SearchWin {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let dark = ctx.system_theme() != Some(egui::Theme::Light);
        let p = pal(dark);
        apply_style(&ctx, &p);
        if !self.styled {
            self.styled = style_window(&self.title, dark, p.bg, p.text);
        }
        ctx.request_repaint_after(Duration::from_millis(400));
        if self.polled.is_none_or(|t| t.elapsed() > Duration::from_millis(350)) {
            self.polled = Some(Instant::now());
            if let Some(s) = ctl::request("status") {
                let st = ctl::Snapshot::decode(&s);
                self.snap = (st.searching, st.found);
            }
        }
        egui::Panel::top("titlebar")
            .exact_size(TITLE_H)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE)
            .show(ui, |ui| title_bar_with(ui, &p, false, &self.title));
        resize_edges(ui.ctx());
        egui::CentralPanel::default()
            .frame(Frame::default().fill(p.bg).inner_margin(Margin { left: 22, right: 22, top: 8, bottom: 18 }))
            .show(ui, |ui| {
                let mut go = false;
                ui.horizontal(|ui| {
                    let r = field(ui, &p, &mut self.query, ui.available_width() - 110.0, tr("File name"), false);
                    if !self.asked {
                        r.request_focus();
                    }
                    go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.add_space(8.0);
                    go |= button(ui, &p, tr("Search"), true).clicked();
                });
                if go && !self.query.trim().is_empty() {
                    cmd(&format!("search={}|{}", self.id, self.query.trim()));
                    self.asked = true;
                    self.snap = (true, Vec::new());
                }
                ui.add_space(12.0);
                let (searching, found) = self.snap.clone();
                let note = if !self.asked {
                    tr("Type part of the name, then Enter.").to_string()
                } else if searching {
                    tr("Searching…").to_string()
                } else if found.is_empty() {
                    tr("No files found.").to_string()
                } else {
                    tr("Click Get: the file arrives in Downloads.").to_string()
                };
                ui.label(RichText::new(note).color(p.sub).size(12.5));
                ui.add_space(8.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    for path in found.iter() {
                        let (dir, name) = match path.rfind(['\\', '/']) {
                            Some(i) => (&path[..i], &path[i + 1..]),
                            None => ("", path.as_str()),
                        };
                        let done = self.fetched.contains(path);
                        let mut get = false;
                        row(ui, &p, name, Some(dir), |ui| {
                            get = button(ui, &p, if done { tr("Requested") } else { tr("Get") }, !done).clicked();
                        });
                        if get && !done {
                            cmd(&format!("fetch={}|{path}", self.id));
                            self.fetched.push(path.clone());
                        }
                    }
                });
            });
    }
}

// ---------------------------------------------------------------- étagère

struct ShelfWin {
    items: Vec<std::path::PathBuf>,
    peers: Vec<(String, String)>,
    polled: Option<Instant>,
    styled: bool,
}

pub fn run_shelf() {
    let cfg = Config::load();
    crate::i18n::set_lang(&cfg.lang);
    let icon = egui::IconData { rgba: APP_ICON_64.to_vec(), width: 64, height: 64 };
    let (sw, sh) = unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
        (GetSystemMetrics(SM_CXSCREEN) as f32, GetSystemMetrics(SM_CYSCREEN) as f32)
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(tr("Shelf"))
            .with_inner_size([300.0, 420.0])
            .with_position([sw - 320.0, (sh - 420.0) / 2.0])
            .with_decorations(false)
            .with_resizable(true)
            .with_always_on_top()
            .with_drag_and_drop(true)
            .with_icon(Arc::new(icon)),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Traverse étagère",
        options,
        Box::new(|cc| {
            setup_fonts(&cc.egui_ctx);
            Ok(Box::new(ShelfWin { items: crate::extras::shelf(), peers: Vec::new(), polled: None, styled: false }))
        }),
    );
}

impl eframe::App for ShelfWin {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let dark = ctx.system_theme() != Some(egui::Theme::Light);
        let p = pal(dark);
        apply_style(&ctx, &p);
        if !self.styled {
            self.styled = style_window(tr("Shelf"), dark, p.bg, p.text);
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        if self.polled.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            self.polled = Some(Instant::now());
            if let Some(s) = ctl::request("status") {
                let st = ctl::Snapshot::decode(&s);
                self.peers = st.peers.iter().filter(|(_, _, online, _)| *online).map(|(_, code, _, name)| (code.clone(), name.clone())).collect();
            }
        }
        // Fichiers lâchés sur la fenêtre : posés sur l'étagère.
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if !dropped.is_empty() {
            for d in dropped {
                if !self.items.contains(&d) {
                    self.items.push(d);
                }
            }
            crate::extras::set_shelf(&self.items);
        }
        egui::Panel::top("titlebar")
            .exact_size(TITLE_H)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE)
            .show(ui, |ui| title_bar_with(ui, &p, false, tr("Shelf")));
        resize_edges(ui.ctx());
        egui::CentralPanel::default()
            .frame(Frame::default().fill(p.bg).inner_margin(Margin { left: 14, right: 14, top: 6, bottom: 14 }))
            .show(ui, |ui| {
                if self.items.is_empty() {
                    ui.add_space(40.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(tr("Drag files here to keep them at hand.")).color(p.sub).size(13.0));
                    });
                    return;
                }
                let mut remove = None;
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    for (i, path) in self.items.iter().enumerate() {
                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        ui.label(RichText::new(&name).color(p.text).size(13.5));
                        ui.horizontal_wrapped(|ui| {
                            for (code, peer) in &self.peers {
                                if button(ui, &p, &crate::i18n::trf("To {}", &[peer]), true).clicked() {
                                    cmd(&format!("shelf-send={code}|{}", path.display()));
                                    self.polled = None;
                                }
                            }
                            if button(ui, &p, tr("Open"), false).clicked() {
                                crate::platform::open_path(path);
                            }
                            if button(ui, &p, tr("Remove"), false).clicked() {
                                remove = Some(i);
                            }
                        });
                        separator(ui, &p);
                    }
                });
                if let Some(i) = remove {
                    self.items.remove(i);
                    crate::extras::set_shelf(&self.items);
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_fonts_include_cjk_fallback() {
        for hant in [false, true] {
            let defs = build_fonts(hant);
            assert!(defs.font_data.contains_key("cjk"), "police CJK manquante (hant={hant})");
            let prop = &defs.families[&FontFamily::Proportional];
            let mono = &defs.families[&FontFamily::Monospace];
            let sb = &defs.families[&semibold()];
            assert!(prop.iter().any(|f| f == "cjk"));
            assert!(mono.iter().any(|f| f == "cjk"));
            if let (Some(si), Some(ci)) = (prop.iter().position(|f| f == "segoe"), prop.iter().position(|f| f == "cjk")) {
                assert_eq!(ci, si + 1, "cjk doit suivre segoe");
            }
            assert!(sb.iter().any(|f| f == "cjk-bold" || f == "cjk"));
        }
    }
}
