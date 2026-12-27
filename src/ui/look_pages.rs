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
/// Room for a list beside the open thing.
pub(crate) const WIDE: f32 = 640.0;
pub(crate) const LIST: f32 = 196.0;
const SEAM: f32 = 22.0;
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

/// What a button, a dropdown or a text box is filled with. In a box it takes the page's color, so
/// it still stands out.
pub(crate) fn quiet(ui: &Ui, p: &Palette) -> Color32 {
    if ui.visuals().panel_fill == p.surface { p.bg } else { p.surface }
}

fn draw_button(ui: &mut Ui, p: &Palette, label: &str, fill: Color32, ink: Color32, enabled: bool) -> Response {
    let room = (ui.max_rect().width() - PAD * 2.0).min(280.0);
    let text = button_text(ui, label, ink, room);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(text.size().x.ceil() + PAD * 2.0, TALL), sense);
    ui.painter().rect_filled(rect, ROUND, if enabled && resp.hovered() && fill == quiet(ui, p) { p.surface2 } else { fill });
    ui.painter().galley(rect.center() - text.size() * 0.5, text, ink);
    if enabled && resp.hovered() && fill != quiet(ui, p) {
        ui.painter().rect_stroke(rect, ROUND, Stroke::new(1.5_f32, p.fg), StrokeKind::Inside);
    }
    ring(ui, p, rect, &resp);
    if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp }
}

/// A button. `name` is what a screen reader says, `tip` shows when you point at it.
pub(crate) fn named_button(ui: &mut Ui, p: &Palette, label: &str, name: &str, kind: Kind, enabled: bool, tip: &str) -> Response {
    let (fill, ink) = match kind {
        _ if !enabled => (quiet(ui, p), p.muted),
        Kind::Main => (p.accent, p.accent_fg),
        Kind::Plain => (quiet(ui, p), p.fg),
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

/// A page's big title. One that is too wide gets smaller before it loses any words, because each
/// computer has its own fonts.
fn title_line(ui: &Ui, title: &str, color: Color32, room: f32) -> Arc<Galley> {
    let mut font = FontId::new(if room < 520.0 { 27.0 } else { 34.0 }, FontFamily::Name("brand".into()));
    while font.size > 18.0 && ui.fonts(|f| f.layout_no_wrap(title.to_owned(), font.clone(), color)).size().x > room {
        font.size -= 1.0;
    }
    fit(ui, title, font, color, room)
}

/// A button in a page's title row: its label, what a screen reader says, its kind and if it works now.
pub(crate) type HeadButton<'a> = (&'a str, &'a str, Kind, bool);

/// The page's big title with its plain name small beside it, and its buttons on the right.
pub(crate) fn head(ui: &mut Ui, p: &Palette, title: &str, plain: &str, buttons: &[HeadButton<'_>]) -> Vec<Response> {
    let w = ui.available_width();
    let title_text = title_line(ui, title, p.fg, w);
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
    } else if buttons.is_empty() {
        Vec::new()
    } else {
        ui.add_space(GAP);
        ui.horizontal_wrapped(draw).inner
    }
}

/// One of a few to pick from. The one in use is filled.
pub(crate) fn choice(ui: &mut Ui, p: &Palette, label: &str, on: bool, tip: &str) -> Response {
    named_choice(ui, p, label, label, on, tip)
}

/// `name` is what a screen reader says when the words on the button are not enough.
pub(crate) fn named_choice(ui: &mut Ui, p: &Palette, label: &str, name: &str, on: bool, tip: &str) -> Response {
    let (fill, ink) = if on { (p.fg, p.bg) } else { (quiet(ui, p), p.fg) };
    let resp = draw_button(ui, p, label, fill, ink, true);
    resp.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, ui.is_enabled(), on, name));
    if tip.is_empty() { resp } else { resp.on_hover_text(tip) }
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

/// The parts of a room, side by side. Only in windows where the strip above the page has no tabs.
pub(crate) fn room_tabs(ui: &mut Ui, p: &Palette, view: &UiView<'_>, tabs: Vec<crate::app::RoomTab>, actions: &mut Vec<UiAction>) {
    if crate::look::has_room_tabs(view.settings) {
        return;
    }
    buttons(ui, |ui| {
        for (name, on, _, action) in tabs {
            if choice(ui, p, name, on, name).clicked() && !on {
                actions.push(action);
            }
        }
    });
    ui.add_space(14.0);
}

/// A page, or a part of one, that scrolls by itself.
pub(crate) fn scroll(ui: &mut Ui, id: impl std::hash::Hash, add: impl FnOnce(&mut Ui)) {
    ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
        // Room for the scroll bar, so it never covers a button.
        ui.set_max_width(ui.available_width() - 14.0);
        ui.set_width(ui.available_width());
        add(ui);
        ui.add_space(18.0);
    });
}

pub(crate) fn scroll_rows(ui: &mut Ui, id: impl std::hash::Hash, add: impl FnOnce(&mut Ui)) {
    ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, add);
}

pub(crate) fn column(ui: &mut Ui, w: f32, h: f32, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(vec2(w, h), Layout::top_down(Align::Min), |ui| {
        ui.set_width(w);
        ui.set_max_width(w);
        add(ui);
    });
}

/// A slim list with the open thing beside it. `side` draws the list when it is told `true`.
pub(crate) fn list_beside(ui: &mut Ui, p: &Palette, hide: bool, mut side: impl FnMut(&mut Ui, bool)) {
    let (w, h) = (ui.available_width(), ui.available_height());
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if !hide {
            column(ui, LIST, h, |ui| side(ui, true));
            let x = ui.cursor().left() + SEAM * 0.5;
            ui.painter().vline(x, ui.max_rect().top()..=ui.max_rect().top() + h, Stroke::new(1.0_f32, p.line_soft()));
            ui.add_space(SEAM);
        }
        column(ui, if hide { w } else { w - LIST - SEAM }, h, |ui| side(ui, false));
    });
}

/// A row of buttons that goes on to the next line when it has to.
pub(crate) fn buttons<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        ui.set_row_height(TALL);
        add(ui)
    })
}

pub(crate) fn boxed(ui: &mut Ui, p: &Palette, add: impl FnOnce(&mut Ui)) {
    ui.add_space(12.0);
    egui::Frame::default().fill(p.surface).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(16, 14)).show(ui, |ui| {
        ui.visuals_mut().panel_fill = p.surface;
        ui.set_width(ui.available_width());
        add(ui);
    });
}

/// Words to read, in the size of the page. You can select and copy them.
pub(crate) fn text(ui: &mut Ui, p: &Palette, words: &str) {
    ui.add(egui::Label::new(RichText::new(words).size(15.5).line_height(Some(23.0)).color(p.fg)).wrap().selectable(true));
}

pub(crate) fn plural(n: usize, one: &str) -> String {
    format!("{} {one}{}", crate::formatting::format_grouped_u64(n as u64), if n == 1 { "" } else { "s" })
}

/// A folder in a dropdown, with its color.
pub(crate) fn dotted(ui: &mut Ui, dot: Color32, on: bool, name: &str) -> bool {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (r, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 4.0, dot);
        ui.selectable_label(on, name).clicked()
    })
    .inner
}

/// The colors a folder can have.
pub(crate) fn colors(ui: &mut Ui, p: &Palette, color: &mut u8) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for slot in 0..crate::scratchpad::FOLDER_COLOR_SLOTS {
            let on = *color == slot;
            let (r, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
            ui.painter().circle_filled(r.center(), 7.0, p.folder_dot(slot));
            if on || resp.has_focus() {
                ui.painter().circle_stroke(r.center(), 11.0, Stroke::new(if resp.has_focus() { 2.5_f32 } else { 1.5 }, p.fg));
            }
            resp.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, on, format!("Color {}", slot + 1)));
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                *color = slot;
            }
        }
    });
}

/// The name of the open thing, large. Click it and type. A long name goes on to a second line, so
/// Enter is done with it instead of adding one.
pub(crate) fn title_box(ui: &mut Ui, p: &Palette, id: Id, text: &mut String, name: &str, hint: &str) -> Response {
    let hint = RichText::new(hint).font(semibold(24.0)).color(p.muted);
    let edit = TextEdit::multiline(text).id(id).font(semibold(24.0)).text_color(p.fg).desired_rows(1).return_key(None);
    let resp = ui.add(edit.hint_text(hint).frame(false).margin(Margin::symmetric(0, 4)).desired_width(f32::INFINITY));
    if resp.changed() && text.contains(['\n', '\r']) {
        *text = text.replace(['\n', '\r'], " ");
    }
    name_it(ui, id, name);
    if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        resp.surrender_focus();
    }
    if resp.has_focus() || resp.hovered() {
        let line = if resp.has_focus() { Stroke::new(2.0_f32, p.accent) } else { Stroke::new(1.0_f32, p.muted) };
        ui.painter().hline(resp.rect.x_range(), resp.rect.bottom(), line);
    }
    resp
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
    secret(ui, p, id, text, name, hint, width, false)
}

/// A box for one line that can hide what you type, for keys.
#[allow(clippy::too_many_arguments)]
pub(crate) fn secret(ui: &mut Ui, p: &Palette, id: Id, text: &mut String, name: &str, hint: &str, width: f32, hidden: bool) -> Response {
    let resp = framed(ui, |ui| {
        let edit = TextEdit::singleline(text).password(hidden).id(id).font(FontId::proportional(15.0)).desired_width(width - 24.0);
        // As tall as the buttons beside it, whatever the style's letters are.
        let edit = edit.min_size(vec2(0.0, TALL)).vertical_align(Align::Center);
        ui.add(edit.margin(Margin::symmetric(12, 9)).background_color(quiet(ui, p)).hint_text(RichText::new(hint).size(15.0).color(p.muted)))
    });
    name_it(ui, resp.id, name);
    resp
}

/// A box for a few lines.
pub(crate) fn lines(ui: &mut Ui, p: &Palette, id: Id, text: &mut String, name: &str, hint: &str, rows: usize) -> Response {
    let resp = framed(ui, |ui| {
        let edit = TextEdit::multiline(text).id(id).font(FontId::proportional(15.0)).desired_width(f32::INFINITY).desired_rows(rows);
        ui.add(edit.margin(Margin::symmetric(12, 10)).background_color(quiet(ui, p)).hint_text(RichText::new(hint).size(15.0).color(p.muted)))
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

/// A tile that takes you somewhere: its name, a quiet line, and what it is set to now if it is a setting.
pub(crate) fn door(ui: &mut Ui, p: &Palette, id: Id, name: &str, small: &str, now: &str, width: f32) -> Response {
    let (_, rect) = ui.allocate_space(vec2(width, if now.is_empty() { 68.0 } else { 88.0 }));
    let resp = ui.interact(rect, id, Sense::click());
    let painter = ui.painter();
    painter.rect_filled(rect, ROUND, if resp.hovered() { p.surface2 } else { p.surface });
    painter.rect_filled(Rect::from_min_size(rect.min, vec2(3.0, rect.height())), CornerRadius::ZERO, p.accent);
    let mut at = rect.min + vec2(20.0, 13.0);
    for (words, font, ink) in [(name, semibold(16.0), p.fg), (small, FontId::proportional(13.5), p.muted), (now, FontId::proportional(13.5), p.fg)] {
        let text = fit(ui, words, font, ink, width - 34.0);
        let tall = text.size().y;
        ui.painter().galley(at, text, ink);
        at.y += tall + 2.0;
    }
    if resp.gained_focus() {
        resp.scroll_to_me(None);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, ROUND, Stroke::new(2.0_f32, p.fg), StrokeKind::Inside);
    }
    let says = [name, small, now].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(". ");
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), &says));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Tiles in a grid: two across when the page is at least `two_from` wide, with the same room between them each way.
pub(crate) fn doors(ui: &mut Ui, n: usize, two_from: f32, mut add: impl FnMut(&mut Ui, usize, f32)) {
    const ROOM: f32 = 10.0;
    let across = if ui.available_width() >= two_from { 2 } else { 1 };
    let width = ((ui.available_width() - ROOM * (across as f32 - 1.0)) / across as f32).floor();
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(ROOM, ROOM);
        for first in (0..n).step_by(across) {
            ui.horizontal(|ui| (first..n.min(first + across)).for_each(|i| add(ui, i, width)));
        }
    });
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

/// A setting to turn on or off: its name, a line that explains it, and the switch on the right.
/// True when it was changed.
pub(crate) fn switch(ui: &mut Ui, p: &Palette, name: &str, small: &str, on: &mut bool) -> bool {
    let mut changed = false;
    let words = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add(egui::Label::new(RichText::new(name).font(semibold(15.0)).color(p.fg)).wrap());
        if !small.is_empty() {
            note(ui, p, small);
        }
    };
    beside(ui, widgets::TOGGLE_WIDTH + 2.0, 100.0, words, |ui| {
        changed = widgets::pill_toggle_labeled(ui, p, on, name).changed();
    });
    changed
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

/// What went wrong, in plain words.
pub(crate) fn wrong(ui: &mut Ui, p: &Palette, says: &str) {
    let ink = Palette::ensure_text_aa(p.rec, p.bg, p.fg);
    ui.add(egui::Label::new(RichText::new(says).font(semibold(14.0)).color(ink)).wrap());
}

/// The large text box for plain writing.
pub(crate) fn writing_pad(ui: &mut Ui, p: &Palette, id: Id, text: &mut String, name: &str, hint: &str) -> Response {
    let most = pad_room(ui, ui.clip_rect().height());
    let style = BoxStyle::large(most, hint.to_owned());
    let mut resp = None;
    pad(ui, p, id, most, |ui| {
        let mut layouter = |ui: &Ui, text: &str, width: f32| style.layout(ui, text, width, p.fg);
        let edit = TextEdit::multiline(text).id(id).desired_width(f32::INFINITY).desired_rows(style.rows).margin(style.margin);
        let edit = edit.frame(false).font(FontId::proportional(style.size)).layouter(&mut layouter);
        resp = Some(ui.add(edit.hint_text(RichText::new(&style.hint).size(style.size).color(p.muted))));
    });
    name_it(ui, id, name);
    resp.expect("the pad draws its text")
}

/// Says what was just removed. `Some(true)` puts it back, `Some(false)` hides the bar.
pub(crate) fn undo_bar(ui: &mut Ui, p: &Palette, said: &str) -> Option<bool> {
    said_bar(ui, p, said, "Undo")
}

/// One line of news with a thing to do about it, if there is one. `Some(true)` does it, `Some(false)` hides the bar.
pub(crate) fn said_bar(ui: &mut Ui, p: &Palette, said: &str, does: &str) -> Option<bool> {
    let mut pick = None;
    egui::Frame::default().fill(p.surface).corner_radius(CornerRadius::same(12)).inner_margin(Margin { left: 16, right: 8, top: 8, bottom: 8 }).show(ui, |ui| {
        ui.visuals_mut().panel_fill = p.surface;
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, 4.0);
            ui.label(RichText::new(said).size(14.5).color(p.fg));
            if !does.is_empty() && button(ui, p, does, Kind::Main, true, "").clicked() {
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

/// Dropdowns drawn after this are as tall as the buttons beside them.
pub(crate) fn drop_style(ui: &mut Ui, p: &Palette) {
    ui.spacing_mut().interact_size.y = TALL;
    ui.spacing_mut().button_padding = vec2(PAD, 8.0);
    let fill = quiet(ui, p);
    let w = &mut ui.visuals_mut().widgets;
    for (state, fill) in [(&mut w.inactive, fill), (&mut w.hovered, p.surface2), (&mut w.active, p.surface2), (&mut w.open, p.surface2)] {
        (state.weak_bg_fill, state.bg_fill, state.bg_stroke) = (fill, fill, Stroke::NONE);
        (state.corner_radius, state.expansion, state.fg_stroke.color) = (ROUND, 0.0, p.fg);
    }
}

/// A dropdown as tall as the buttons beside it. `name` is what a screen reader says.
pub(crate) fn pick(ui: &mut Ui, p: &Palette, id: impl std::hash::Hash, name: &str, now: &str, width: f32, list: impl FnOnce(&mut Ui)) -> Response {
    // It may shrink a little to stay on the row, but never to where its words are gone.
    if ui.layout().main_wrap() && ui.available_size_before_wrap().x < width.min(140.0) {
        ui.end_row();
    }
    let resp = ui
        .scope(|ui| {
            drop_style(ui, p);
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
    use super::*;

    /// Draws one page title in a space this wide: the words you can read, and how wide and tall they are.
    fn title_in(ctx: &egui::Context, room: f32, title: &str) -> (String, egui::Vec2) {
        let p = crate::look::palette(crate::look_style::Look::CommandDeck, true, crate::look::Room::Talk).unwrap();
        let out = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                column(ui, room, 100.0, |ui| _ = head(ui, &p, title, "", &[]));
            });
        });
        let title = out.shapes.iter().find_map(|s| match &s.shape {
            Shape::Text(t) if !t.galley.text().is_empty() => Some(&t.galley),
            _ => None,
        });
        let title = title.expect("a title");
        (title.rows.iter().flat_map(|r| &r.glyphs).map(|g| g.chr).collect(), title.size())
    }

    /// Macs have no Bahnschrift, and the font they use instead is much wider.
    #[test]
    fn a_title_gets_smaller_before_it_loses_words() {
        let ctx = egui::Context::default();
        crate::app::install_look_fonts(&ctx, crate::look_style::Look::CommandDeck, None);
        let title = "What should I change?";
        let (_, full) = title_in(&ctx, 500.0, title);
        for room in (full.x * 0.75) as u32..full.x as u32 {
            let (words, size) = title_in(&ctx, room as f32, title);
            assert_eq!(words, title, "in {room} of {}", full.x);
            assert!(size.x <= room as f32 && size.y < full.y, "in {room}: {size:?}");
        }
        // With room to spare nothing changes, and a title never gets too small to read.
        assert_eq!(title_in(&ctx, 515.0, title), (title.to_owned(), full));
        let (words, size) = title_in(&ctx, 300.0, &title.repeat(5));
        assert!(words.ends_with('…') && size.x <= 300.0 && size.y > full.y * 0.6, "{words}: {size:?}");
    }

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
