//! Building blocks for the pages drawn for Command deck and the Line: a big title, plain rows of
//! buttons and one large text box.
//!
//! These only draw and report clicks. What a button does stays in the page's own module, next to
//! the code Original uses.
use super::{
    widgets::{self, Icon},
    FeatureWindow, UiAction, UiView,
};
use crate::{app::Page, theme::Palette};
use eframe::egui::{
    self, epaint::RectShape, pos2, text::LayoutJob, vec2, Align, Color32, CornerRadius, CursorIcon, FontFamily, FontId,
    Galley, Id, Layout, Margin, Rect, Response, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, TextEdit, Ui,
    UiBuilder, WidgetInfo, WidgetType,
};
use std::sync::Arc;

pub(crate) const GAP: f32 = 8.0;
/// How wide a [`symbol`] is.
pub(crate) const SYMBOL: f32 = 34.0;
/// How tall a button is.
pub(crate) const TALL: f32 = 38.0;
const PAD: f32 = 14.0;
const ROUND: CornerRadius = CornerRadius::same(10);

/// How a page draws its text box. What the box does is the same everywhere.
pub(crate) struct BoxStyle {
    pub size: f32,
    pub line: Option<f32>,
    pub rows: usize,
    pub margin: Margin,
    pub frame: bool,
    pub hint: String,
}

impl BoxStyle {
    /// The large box, for a [`pad`] that may grow up to `most`.
    pub fn large(most: f32, hint: String) -> Self {
        Self { size: 18.0, line: Some(27.0), rows: if most > 300.0 { 6 } else { 5 }, margin: Margin::symmetric(18, 16), frame: false, hint }
    }

    /// Plain words in this box's size and line height.
    pub fn layout(&self, ui: &Ui, text: &str, width: f32, color: Color32) -> Arc<Galley> {
        let mut job = LayoutJob::simple(text.to_owned(), FontId::proportional(self.size), color, width);
        job.sections.iter_mut().for_each(|s| s.format.line_height = self.line);
        ui.fonts(|f| f.layout_job(job))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// The one thing most people do next. At most one on a page.
    Main,
    Plain,
}

pub(crate) fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// One line, cut short with an ellipsis when it has no room.
pub(crate) fn fit(ui: &Ui, text: &str, font: FontId, color: Color32, room: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(8.0));
    ui.fonts(|f| f.layout_job(job))
}

fn ring(ui: &Ui, p: &Palette, rect: Rect, resp: &Response) {
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, ROUND, Stroke::new(2.0_f32, p.fg), StrokeKind::Inside);
    }
}

fn button_text(ui: &Ui, label: &str, color: Color32, room: f32) -> Arc<Galley> {
    fit(ui, label, FontId::proportional(14.5), color, room)
}

/// How wide a row of these buttons is.
pub(crate) fn row_width(ui: &Ui, labels: &[&str]) -> f32 {
    let words: f32 = labels.iter().map(|l| button_text(ui, l, Color32::PLACEHOLDER, 280.0).size().x.ceil() + PAD * 2.0).sum();
    words + GAP * labels.len().saturating_sub(1) as f32
}

fn draw_button(ui: &mut Ui, p: &Palette, label: &str, fill: Color32, ink: Color32, enabled: bool) -> Response {
    let room = (ui.max_rect().width() - PAD * 2.0).min(280.0);
    let text = button_text(ui, label, ink, room);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(text.size().x.ceil() + PAD * 2.0, TALL), sense);
    ui.painter().rect_filled(rect, ROUND, if enabled && resp.hovered() && fill == p.surface { p.surface2 } else { fill });
    ui.painter().galley(rect.center() - text.size() * 0.5, text, ink);
    if enabled && resp.hovered() && fill != p.surface {
        ui.painter().rect_stroke(rect, ROUND, Stroke::new(1.5_f32, p.fg), StrokeKind::Inside);
    }
    ring(ui, p, rect, &resp);
    if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp }
}

/// A button. `name` is what a screen reader says, `tip` shows when you point at it.
pub(crate) fn named_button(ui: &mut Ui, p: &Palette, label: &str, name: &str, kind: Kind, enabled: bool, tip: &str) -> Response {
    let (fill, ink) = match kind {
        _ if !enabled => (p.surface, p.muted),
        Kind::Main => (p.accent, p.accent_fg),
        Kind::Plain => (p.surface, p.fg),
    };
    let resp = draw_button(ui, p, label, fill, ink, enabled);
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, name));
    if tip.is_empty() { resp } else { resp.on_hover_text(tip) }
}

pub(crate) fn button(ui: &mut Ui, p: &Palette, label: &str, kind: Kind, enabled: bool, tip: &str) -> Response {
    named_button(ui, p, label, label, kind, enabled, tip)
}

/// A symbol you can press. Its name is read out, and shown when you point at it.
pub(crate) fn symbol(ui: &mut Ui, p: &Palette, icon: Icon, name: &str, on: Option<bool>, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(SYMBOL, SYMBOL), sense);
    if enabled && resp.hovered() {
        ui.painter().rect_filled(rect, ROUND, p.surface2);
    }
    let ink = if on == Some(true) { p.accent } else if enabled && resp.hovered() { p.fg } else { p.muted };
    if icon == Icon::Star && on == Some(true) {
        fill_star(ui, rect.center(), 6.2, ink);
    }
    widgets::draw_icon(ui.painter(), Rect::from_center_size(rect.center(), vec2(17.0, 17.0)), icon, ink);
    ring(ui, p, rect, &resp);
    resp.widget_info(|| match on {
        Some(on) => WidgetInfo::selected(WidgetType::Checkbox, enabled, on, name),
        None => WidgetInfo::labeled(WidgetType::Button, enabled, name),
    });
    let resp = resp.on_hover_text(name);
    if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp }
}

/// So a starred recipe differs by shape, not only by color.
fn fill_star(ui: &Ui, mid: egui::Pos2, size: f32, ink: Color32) {
    let mut star = egui::Mesh::default();
    star.colored_vertex(mid, ink);
    for i in 0..=10_u32 {
        let turn = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
        star.colored_vertex(mid + egui::Vec2::angled(turn) * if i % 2 == 0 { size } else { size * 0.43 }, ink);
        if i > 0 {
            star.add_triangle(0, i, i + 1);
        }
    }
    ui.painter().add(Shape::mesh(star));
}

/// A button in a page's title row: its label, what a screen reader says, its kind and if it works now.
pub(crate) type HeadButton<'a> = (&'a str, &'a str, Kind, bool);

/// The page's big title with its plain name small beside it, and its buttons on the right.
pub(crate) fn head(ui: &mut Ui, p: &Palette, title: &str, plain: &str, buttons: &[HeadButton<'_>]) -> Vec<Response> {
    let w = ui.available_width();
    let big = FontId::new(if w < 520.0 { 27.0 } else { 34.0 }, FontFamily::Name("brand".into()));
    let title_text = fit(ui, title, big, p.fg, w);
    let plain_text = fit(ui, plain, FontId::proportional(14.0), p.muted, w);
    let labels: Vec<&str> = buttons.iter().map(|b| b.0).collect();
    let keys = row_width(ui, &labels);
    let words = title_text.size().x + 12.0 + plain_text.size().x;
    let beside = words <= w;
    let one_row = words + 16.0 + keys <= w;
    let tall = title_text.size().y.max(TALL) + if beside { 0.0 } else { 20.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, tall), Sense::hover());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, format!("{title}. {plain}")));
    let line = if beside { rect.center().y } else { rect.top() + title_text.size().y * 0.5 };
    let at = pos2(rect.left(), line - title_text.size().y * 0.5);
    let small = if beside {
        // Both sit on the same line of writing.
        let drop = title_text.rows.first().map_or(0.0, |r| r.glyphs.first().map_or(0.0, |g| g.pos.y));
        let own = plain_text.rows.first().map_or(0.0, |r| r.glyphs.first().map_or(0.0, |g| g.pos.y));
        pos2(at.x + title_text.size().x + 12.0, at.y + drop - own)
    } else {
        pos2(rect.left(), rect.bottom() - 19.0)
    };
    ui.painter().galley(at, title_text, p.fg);
    ui.painter().galley(small, plain_text, p.muted);
    let draw = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        buttons.iter().map(|(label, name, kind, on)| named_button(ui, p, label, name, *kind, *on, if name == label { "" } else { name })).collect()
    };
    if one_row {
        let place = Rect::from_min_max(pos2(rect.right() - keys - 1.0, rect.top()), rect.right_bottom());
        draw(&mut ui.new_child(UiBuilder::new().max_rect(place).layout(Layout::left_to_right(Align::Center))))
    } else {
        ui.add_space(GAP);
        ui.horizontal_wrapped(draw).inner
    }
}

/// One of a few to pick from. The one in use is filled.
pub(crate) fn choice(ui: &mut Ui, p: &Palette, label: &str, on: bool, tip: &str) -> Response {
    let (fill, ink) = if on { (p.fg, p.bg) } else { (p.surface, p.fg) };
    let resp = draw_button(ui, p, label, fill, ink, true).on_hover_text(tip);
    resp.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, ui.is_enabled(), on, label));
    resp
}

/// Rewrite and Prompt Lab, side by side.
pub(crate) fn write_tabs(ui: &mut Ui, p: &Palette, view: &UiView<'_>, page: Page, actions: &mut Vec<UiAction>) {
    let row = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        for (to, label, tip) in [(Page::Transforms, "Rewrite", "Rewrite text (Ctrl+7)"), (Page::Lab, "Prompt Lab", "Prompt Lab (Ctrl+2)")] {
            if choice(ui, p, label, to == page, tip).clicked() && to != page {
                actions.push(UiAction::GoPage(to));
            }
        }
    });
    view.tour_registry.track("writing.tabs", &row.response);
}

/// The large text box. It grows with your words up to `most`, then scrolls inside, so the buttons
/// under it stay in reach. `edit` draws the text itself without a frame.
pub(crate) fn pad(ui: &mut Ui, p: &Palette, id: Id, most: f32, edit: impl FnOnce(&mut Ui)) -> Rect {
    let back = ui.painter().add(Shape::Noop);
    let area = ScrollArea::vertical().id_salt(id.with("pad")).max_height(most).min_scrolled_height(most).auto_shrink([false, true]);
    let shown = area.show(ui, edit);
    // `inner_rect` is the most room there was, not what the text took.
    let rect = shown.inner_rect.with_max_y(shown.inner_rect.top() + shown.inner_rect.height().min(shown.content_size.y));
    let edge = if ui.memory(|m| m.has_focus(id)) { Stroke::new(2.0_f32, p.accent) } else { Stroke::NONE };
    ui.painter().set(back, RectShape::new(rect, CornerRadius::same(12), p.surface, edge, StrokeKind::Inside));
    rect
}

/// The most room the large text box may take in a page this high: what is left under everything
/// above it, less the rows that follow.
pub(crate) fn pad_room(ui: &Ui, page: f32) -> f32 {
    let above = ui.cursor().top() - ui.min_rect().top();
    (page - above - 196.0).clamp(150.0, 440.0)
}

/// A one-line box to type in. `name` is what a screen reader says.
pub(crate) fn field(ui: &mut Ui, p: &Palette, id: Id, text: &mut String, name: &str, hint: &str, width: f32) -> Response {
    let resp = framed(ui, |ui| {
        let edit = TextEdit::singleline(text).id(id).font(FontId::proportional(15.0)).desired_width(width - 24.0);
        // As tall as the buttons beside it, whatever the style's letters are.
        let edit = edit.min_size(vec2(0.0, TALL)).vertical_align(Align::Center);
        ui.add(edit.margin(Margin::symmetric(12, 9)).background_color(p.surface).hint_text(RichText::new(hint).size(15.0).color(p.muted)))
    });
    name_it(ui, resp.id, name);
    resp
}

/// A box for a few lines.
pub(crate) fn lines(ui: &mut Ui, p: &Palette, id: Id, text: &mut String, name: &str, hint: &str, rows: usize) -> Response {
    let resp = framed(ui, |ui| {
        let edit = TextEdit::multiline(text).id(id).font(FontId::proportional(15.0)).desired_width(f32::INFINITY).desired_rows(rows);
        ui.add(edit.margin(Margin::symmetric(12, 10)).background_color(p.surface).hint_text(RichText::new(hint).size(15.0).color(p.muted)))
    });
    name_it(ui, resp.id, name);
    resp
}

fn framed(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> Response) -> Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for state in [&mut w.inactive, &mut w.hovered, &mut w.active] {
            state.corner_radius = ROUND;
            state.bg_stroke = Stroke::NONE;
            state.expansion = 0.0;
        }
        add(ui)
    })
    .inner
}

/// What a screen reader calls a text box.
pub(crate) fn name_it(ui: &Ui, id: Id, name: &str) {
    ui.ctx().accesskit_node_builder(id, |node| node.set_label(name));
}

/// The name above a box, with an optional line that explains it.
pub(crate) fn field_name(ui: &mut Ui, p: &Palette, name: &str, small: &str) {
    ui.add_space(14.0);
    ui.label(RichText::new(name).font(semibold(15.0)).color(p.fg));
    if !small.is_empty() {
        ui.add(egui::Label::new(RichText::new(small).size(13.5).color(p.muted)).wrap());
    }
    ui.add_space(5.0);
}

/// Quiet words that explain the thing above them.
pub(crate) fn note(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    ui.add(egui::Label::new(RichText::new(text).size(14.0).color(p.muted)).wrap())
}

/// The heading above a part of a page.
pub(crate) fn part(ui: &mut Ui, p: &Palette, text: &str) {
    ui.add_space(22.0);
    let resp = ui.add(egui::Label::new(RichText::new(text).font(semibold(18.0)).color(p.fg)).wrap());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    ui.add_space(6.0);
}

/// Words on the left and buttons on the right. When fewer than `least` points are left for the
/// words, the buttons go underneath. `keys` is how wide the buttons are.
pub(crate) fn beside(ui: &mut Ui, keys: f32, least: f32, words: impl FnOnce(&mut Ui), buttons: impl FnOnce(&mut Ui)) {
    let w = ui.available_width();
    let wide = w >= keys + 16.0 + least;
    let room = if wide { w - keys - 16.0 } else { w };
    let left = ui.allocate_ui_with_layout(vec2(room, 0.0), Layout::top_down(Align::Min), |ui| {
        ui.set_width(room);
        // Before the words, or it adds this much under them.
        if wide {
            ui.set_min_height(TALL);
        }
        words(ui);
    });
    if wide {
        let r = left.response.rect;
        let place = Rect::from_min_max(pos2(r.left() + w - keys - 1.0, r.top()), pos2(r.left() + w, r.bottom()));
        let mut child = ui.new_child(UiBuilder::new().max_rect(place).layout(Layout::left_to_right(Align::Center)));
        child.spacing_mut().item_spacing.x = GAP;
        buttons(&mut child);
    } else {
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            buttons(ui);
        });
    }
}

/// One thing in a list: its name, a quiet line, and its buttons on the right.
pub(crate) fn item(ui: &mut Ui, p: &Palette, first: bool, name: &str, small: &str, keys: f32, buttons: impl FnOnce(&mut Ui)) {
    let w = ui.available_width();
    if !first {
        let y = ui.cursor().top();
        ui.painter().hline(ui.cursor().left()..=ui.cursor().left() + w, y, Stroke::new(1.0_f32, p.line_soft()));
    }
    ui.add_space(11.0);
    let words = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add(egui::Label::new(RichText::new(name).font(semibold(15.0)).color(p.fg)).wrap());
        if !small.is_empty() {
            note(ui, p, small);
        }
    };
    beside(ui, keys, 214.0, words, buttons);
    ui.add_space(11.0);
}

/// A thing to tick: the whole line can be pressed. True when it was.
pub(crate) fn tick(ui: &mut Ui, p: &Palette, on: bool, text: &str) -> bool {
    let w = ui.available_width();
    let words = ui.fonts(|f| f.layout(text.to_owned(), FontId::proportional(15.0), p.fg, w - 30.0));
    let (rect, resp) = ui.allocate_exact_size(vec2(w, (words.size().y + 14.0).max(36.0)), Sense::click());
    let first = words.rows.first().map_or(18.0, |r| r.rect.height());
    let top = rect.center().y - words.size().y * 0.5;
    let square = Rect::from_center_size(pos2(rect.left() + 10.0, top + first * 0.5), vec2(20.0, 20.0));
    let edge = if resp.hovered() { p.fg } else { p.muted };
    ui.painter().rect(square, CornerRadius::same(4), if on { p.accent } else { p.surface }, if on { Stroke::NONE } else { Stroke::new(1.5_f32, edge) }, StrokeKind::Inside);
    if on {
        widgets::draw_icon(ui.painter(), square.shrink(3.0), Icon::Check, p.accent_fg);
    }
    ui.painter().galley(pos2(rect.left() + 30.0, top), words, p.fg);
    ring(ui, p, rect.expand2(vec2(4.0, 0.0)), &resp);
    resp.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, text));
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Says what is being worked on. True when Cancel was pressed.
pub(crate) fn working(ui: &mut Ui, p: &Palette, says: &str) -> bool {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        ui.add(egui::Spinner::new().size(18.0).color(p.accent));
        let room = ui.available_width() - row_width(ui, &["Cancel"]) - 10.0;
        let text = fit(ui, says, semibold(15.0), p.fg, room);
        ui.add(egui::Label::new(text));
        button(ui, p, "Cancel", Kind::Plain, true, "Cancel (Esc)").clicked()
    })
    .inner
}

/// Words to read or copy, not to change.
pub(crate) fn reading(ui: &mut Ui, p: &Palette, salt: &str, text: &str, size: f32, most: f32) -> Response {
    egui::Frame::default().fill(p.surface).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(16, 14)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ScrollArea::vertical().id_salt(salt).max_height(most).min_scrolled_height(most).auto_shrink([false, true]).show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(text).size(size).line_height(Some(size * 1.5)).color(p.fg)).wrap().selectable(true));
        });
    }).response
}

/// Says what was just removed. `Some(true)` puts it back, `Some(false)` hides the bar.
pub(crate) fn undo_bar(ui: &mut Ui, p: &Palette, said: &str) -> Option<bool> {
    said_bar(ui, p, said, "Undo")
}

/// One line of news with a thing to do about it. `Some(true)` does it, `Some(false)` hides the bar.
pub(crate) fn said_bar(ui: &mut Ui, p: &Palette, said: &str, does: &str) -> Option<bool> {
    let mut pick = None;
    egui::Frame::default().fill(p.surface).corner_radius(CornerRadius::same(12)).inner_margin(Margin { left: 16, right: 8, top: 8, bottom: 8 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, 4.0);
            ui.label(RichText::new(said).size(14.5).color(p.fg));
            if button(ui, p, does, Kind::Main, true, "").clicked() {
                pick = Some(true);
            }
            if button(ui, p, "Dismiss", Kind::Plain, true, "").clicked() {
                pick = Some(false);
            }
        });
    });
    ui.add_space(14.0);
    pick
}

/// Opens the page's options panel, or closes it when it is open.
pub(crate) fn toggle_options(view: &UiView<'_>, window: FeatureWindow, actions: &mut Vec<UiAction>) {
    actions.push(if view.feature_options_open == Some(window) {
        UiAction::CloseFeatureOptions
    } else {
        UiAction::OpenFeatureOptions { window, home_tab: None, highlight: None }
    });
}

/// A dropdown as tall as the buttons beside it. `name` is what a screen reader says.
pub(crate) fn pick(ui: &mut Ui, p: &Palette, id: impl std::hash::Hash, name: &str, now: &str, width: f32, list: impl FnOnce(&mut Ui)) -> Response {
    // It may shrink a little to stay on the row, but never to where its words are gone.
    if ui.layout().main_wrap() && ui.available_size_before_wrap().x < width.min(140.0) {
        ui.end_row();
    }
    let resp = ui
        .scope(|ui| {
            ui.spacing_mut().interact_size.y = TALL;
            ui.spacing_mut().button_padding = vec2(PAD, 8.0);
            let w = &mut ui.visuals_mut().widgets;
            for (state, fill) in [(&mut w.inactive, p.surface), (&mut w.hovered, p.surface2), (&mut w.active, p.surface2), (&mut w.open, p.surface2)] {
                (state.weak_bg_fill, state.bg_fill, state.bg_stroke) = (fill, fill, Stroke::NONE);
                (state.corner_radius, state.expansion, state.fg_stroke.color) = (ROUND, 0.0, p.fg);
            }
            widgets::bounded_combo(ui, id, RichText::new(now).size(14.5).color(p.fg), Some(name), width, list).response
        })
        .inner;
    name_it(ui, resp.id, &format!("{name}: {now}"));
    ring(ui, p, resp.rect, &resp);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// One line of a slim list: a plain name with a quiet line under it. Only the open one has a box.
pub(crate) fn slim_row(ui: &mut Ui, p: &Palette, name: &str, small: &str, on: bool, says: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
    if on || resp.hovered() {
        ui.painter().rect_filled(rect, ROUND, if on { p.surface } else { p.surface2 });
    }
    if on {
        let bar = Rect::from_min_size(rect.left_top() + vec2(1.0, 10.0), vec2(3.0, rect.height() - 20.0));
        ui.painter().rect_filled(bar, CornerRadius::same(2), p.accent);
    }
    let room = rect.width() - 20.0;
    let (title, under) = (fit(ui, name, semibold(14.5), p.fg, room), fit(ui, small, FontId::proportional(12.5), p.muted, room));
    ui.painter().galley(rect.left_top() + vec2(11.0, 6.0), title, p.fg);
    ui.painter().galley(rect.left_top() + vec2(11.0, 26.0), under, p.muted);
    ring(ui, p, rect, &resp);
    resp.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, ui.is_enabled(), on, says));
    resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(says)
}

/// "Today, 10:00" or "Monday, 10:00" or "Nov 25, 10:00" from "2026-11-25 10:00".
pub(crate) fn friendly_time(when: &str) -> String {
    friendly_time_on(when, crate::storage::local_today_ymd())
}

fn friendly_time_on(when: &str, today: (i32, u32, u32)) -> String {
    let when = when.trim();
    let number = |from: usize, to: usize| when.get(from..to).and_then(|t| t.parse::<u32>().ok());
    let (Some(y), Some(m), Some(d)) = (number(0, 4), number(5, 7), number(8, 10)) else {
        return when.to_owned();
    };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return when.to_owned();
    }
    let days = |y: i32, m: u32, d: u32| crate::insights::days_from_civil(y, m, d);
    let day = days(y as i32, m, d);
    let name = match days(today.0, today.1, today.2) - day {
        0 => "Today".to_owned(),
        1 => "Yesterday".to_owned(),
        // Day 0 was a Thursday.
        2..=6 => ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"][day.rem_euclid(7) as usize].to_owned(),
        _ => {
            let month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][m as usize - 1];
            if y as i32 == today.0 { format!("{month} {d}") } else { format!("{month} {d}, {y}") }
        }
    };
    match when.get(11..16) {
        Some(time) => format!("{name}, {time}"),
        None => name,
    }
}

#[cfg(test)]
mod tests {
    use super::friendly_time_on;

    #[test]
    fn dates_read_like_a_person_says_them() {
        let on = |when| friendly_time_on(when, (2026, 12, 23));
        assert_eq!(on("2026-12-23 09:05"), "Today, 09:05");
        assert_eq!(on("2026-12-22T16:02:11"), "Yesterday, 16:02");
        assert_eq!(on("2026-12-21 10:00"), "Monday, 10:00");
        assert_eq!(on("2026-12-16 10:00"), "Dec 16, 10:00");
        assert_eq!(on("2025-12-23 10:00"), "Dec 23, 2025, 10:00");
        assert_eq!(on("2026-12-24 10:00"), "Dec 24, 10:00");
        assert_eq!(on("2026-12-20"), "Sunday");
        for odd in ["", "soon", "2026-13-01 10:00", "ééééééééééé"] {
            assert_eq!(on(odd), odd);
        }
    }
}
