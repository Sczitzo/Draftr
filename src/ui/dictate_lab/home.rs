//! Home in the two redesigns: ready row, your week, four switches, three tools and your last words.
//!
//! Only the arrangement lives here. Everything Home opens (the recording card, kept words, the live
//! transcript, drawers, suggested words, tips) is the same code Original uses.
use super::*;
use crate::look::{self, ink, Room};
use crate::look_style::Look;
use eframe::egui::{text::LayoutJob, Galley, Id, WidgetInfo, WidgetType};
use std::sync::Arc;
use widgets::Icon;

const GAP: f32 = 12.0;
/// Room for the week and the switches side by side.
const WIDE: f32 = 560.0;

/// What Draftr is doing, worked out once by `render_dictate`.
pub(super) struct Now {
    pub recording: bool,
    pub working: bool,
    pub loading: bool,
    pub unavailable: bool,
    pub can_start: bool,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    dictate_ui: &mut DictateUiState,
    show_how: &mut bool,
    recent_open: &mut bool,
    now: Now,
    actions: &mut Vec<UiAction>,
) {
    let only = view.settings.dictation_only;
    ui.spacing_mut().item_spacing.y = 0.0;

    let new = view.settings.new_pages();
    let talking = new && talk::render(ui, p, view, dictate_ui, &now, actions);
    let busy = now.working || now.loading;
    let trouble = now.unavailable || !busy && mic_trouble(view, dictate_ui.mic_off()).is_some();
    if talking && !(trouble && dictate_ui.landed.is_some()) {
        // Your words have the place of the ready row.
    } else if now.recording || trouble {
        if talking {
            ui.add_space(GAP);
        }
        widgets::machined_bezel_frame(ui, p, now.recording, false, Margin::symmetric(16, 13), |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 3.0);
                let w = ui.available_width() - 38.0;
                ui.allocate_ui_with_layout(vec2(w, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(w);
                    render_hero_details(
                        ui, p, view, dictate_ui, now.recording, now.working, now.loading, now.unavailable, now.can_start, show_how, actions,
                    );
                });
                // Your words have it already.
                if !talking {
                    options_symbol(ui, p, view, actions);
                }
            });
        });
    } else {
        ready_row(ui, p, view, &now, show_how, actions);
    }
    if let Some(err) = view.local_llm_status.last_error.as_deref().map(str::trim).filter(|e| !e.is_empty()) {
        ui.add_space(8.0);
        ui.add(egui::Label::new(RichText::new(err).size(12.0).color(p.rec)).wrap());
    }

    if !view.retained.is_empty() || view.clipboard_recovery {
        ui.add_space(GAP);
        if std::mem::take(&mut dictate_ui.kept.scroll_to_review) {
            ui.scroll_to_cursor(Some(Align::Min));
        }
        shared(ui, |ui| {
            render_clipboard_recovery_banner(ui, p, view, actions);
            render_kept(ui, p, view, &mut dictate_ui.kept, actions);
        });
    }
    if !new && (now.recording || dictate_ui.polishing_active) {
        ui.add_space(GAP);
        shared(ui, |ui| render_live_transcript(ui, p, view, dictate_ui, actions));
    }
    if let Some(reply) = view.assistant_reply.filter(|_| !only) {
        ui.add_space(GAP);
        shared(ui, |ui| render_assistant_reply_card(ui, p, view, reply, actions));
    }
    if talking {
        // The words above are not said again below.
        let above = usize::from(view.history.last().zip(dictate_ui.landed.as_ref()).is_some_and(|(e, l)| e.text().trim() == l.text));
        if view.history.len() > above {
            ui.add_space(GAP * 2.0);
            recent(ui, p, view, above, recent_open, actions);
        }
        return;
    }

    ui.add_space(GAP);
    let w = ui.available_width();
    if w >= WIDE {
        let side = (w * 0.4).clamp(236.0, 320.0);
        let (row, _) = ui.allocate_exact_size(vec2(w, 196.0), Sense::hover());
        week(ui, p, view, dictate_ui.lively, row.with_max_x(row.right() - side - GAP), actions);
        switches(ui, p, view, dictate_ui.mic_off(), row.with_min_x(row.right() - side), actions);
    } else {
        let (top, _) = ui.allocate_exact_size(vec2(w, 176.0), Sense::hover());
        week(ui, p, view, dictate_ui.lively, top, actions);
        ui.add_space(GAP);
        let (rest, _) = ui.allocate_exact_size(vec2(w, 112.0), Sense::hover());
        switches(ui, p, view, dictate_ui.mic_off(), rest, actions);
    }

    ui.add_space(GAP);
    tools(ui, p, view, dictate_ui, &now, actions);
    match resolved_home_drawer(view, dictate_ui) {
        HomeDrawer::VoiceTest => {
            ui.add_space(GAP);
            shared(ui, |ui| render_dictate_sandbox_drawer(ui, p, view, dictate_ui, actions));
        }
        HomeDrawer::AudioFile => {
            ui.add_space(GAP);
            shared(ui, |ui| render_file_import_drawer(ui, p, view, dictate_ui, actions));
        }
        HomeDrawer::None => {}
    }

    if !only {
        waiting(ui, p, view, actions);
    }
    if !view.history.is_empty() {
        ui.add_space(GAP + 4.0);
        recent(ui, p, view, 0, recent_open, actions);
    }
    if !only {
        ui.add_space(GAP + 4.0);
        shared(ui, |ui| render_home_info_cards(ui, p, view, dictate_ui, actions));
    }
}

/// Pieces that come from the shared page expect its normal spacing.
pub(super) fn shared(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        add(ui);
    });
}

fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// One line, cut short with an ellipsis when it has no room.
fn fit(ui: &Ui, text: &str, font: FontId, color: Color32, room: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(8.0));
    ui.fonts(|f| f.layout_job(job))
}

fn put(ui: &Ui, left_middle: Pos2, galley: Arc<Galley>) -> f32 {
    let end = left_middle.x + galley.size().x;
    ui.painter().galley(left_middle - vec2(0.0, galley.size().y * 0.5), galley, Color32::PLACEHOLDER);
    end
}

/// The plate every part of the dashboard sits on. Each look gives it its own corners.
fn plate(ui: &Ui, p: &Palette, rect: Rect, fill: Color32, resp: Option<&Response>) {
    let hot = resp.is_some_and(Response::hovered);
    ui.painter().rect_filled(rect, CornerRadius::same(10), fill);
    let edge = if hot { p.accent } else { p.line_soft() };
    ui.painter().rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0_f32, edge), StrokeKind::Inside);
}

fn ring(ui: &Ui, p: &Palette, rect: Rect, resp: &Response) {
    if resp.has_focus() {
        ui.painter().rect_stroke(rect, CornerRadius::same(10), Stroke::new(2.0_f32, p.fg), StrokeKind::Inside);
    }
}

fn hand(resp: Response, tip: &str) -> Response {
    resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A symbol you can press. Its name is read out, and shown when you point at it.
fn symbol(ui: &Ui, p: &Palette, rect: Rect, id: Id, icon: Icon, name: &str, tip: &str, enabled: bool) -> bool {
    let resp = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    if enabled && resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(7), p.surface2);
    }
    let color = if !enabled { p.disabled_btn_fg() } else if resp.hovered() { p.fg } else { p.muted };
    widgets::draw_icon(ui.painter(), Rect::from_center_size(rect.center(), vec2(15.0, 15.0)), icon, color);
    ring(ui, p, rect, &resp);
    let resp = if enabled { hand(resp, tip) } else { resp.on_hover_text(tip) };
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, name));
    enabled && resp.clicked()
}

fn ready_row(ui: &mut Ui, p: &Palette, view: &UiView<'_>, now: &Now, show_how: &mut bool, actions: &mut Vec<UiAction>) {
    let hotkey = if view.hotkey_display.trim().is_empty() { "Right Ctrl" } else { view.hotkey_display };
    let (tip, blocked) = puck_tips(view, false, now.loading, false, false, false);
    let title = if now.working {
        "Tidying that up"
    } else if now.loading {
        "Getting ready"
    } else if view.file_import.active {
        "Turning your file into text"
    } else if view.meeting_active {
        // Not while it writes the summary: you can talk again by then.
        "Working on your meeting"
    } else if view.model_status.benchmark_active {
        "Timing your speech engine"
    } else {
        "Ready when you are"
    };
    let title = RichText::new(title).font(FontId::new(19.0, FontFamily::Name("humanist".into()))).color(p.fg);
    let title_w = egui::WidgetText::from(title.clone()).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body).size().x;
    Frame::default()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.line_soft()))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(14, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut keys_below = false;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let puck = widgets::puck_record_btn(ui, p, false, now.can_start)
                    .on_hover_text(tip)
                    .on_disabled_hover_text(blocked);
                view.tour_registry.track("dictate.puck", &puck);
                if puck.clicked() && now.can_start {
                    actions.push(UiAction::StartDictation);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    options_symbol(ui, p, view, actions);
                    // Long shortcuts get their own line instead of squeezing the words.
                    let keys_w: f32 = hotkey.chars().count() as f32 * 7.0 + 40.0;
                    keys_below = keys_w > ui.available_width() - title_w.max(110.0) - 12.0;
                    if !keys_below {
                        render_hotkey_keycap(ui, p, hotkey, actions);
                    }
                    let left = ui.available_width();
                    ui.allocate_ui_with_layout(vec2(left, 48.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(left);
                        ui.add_space(4.0);
                        ui.add(egui::Label::new(title).truncate().selectable(false));
                        ui.add_space(2.0);
                        let status = view.snap.status.trim();
                        if now.working && !status.is_empty() {
                            ui.add(egui::Label::new(RichText::new(status).size(12.5).color(p.muted)).truncate().selectable(false));
                        } else if widgets::disclosure_btn(ui, p, "How it works", *show_how, 12.5, false, p.accent).clicked() {
                            *show_how = !*show_how;
                        }
                    });
                });
            });
            if keys_below {
                ui.add_space(8.0);
                render_hotkey_keycap(ui, p, hotkey, actions);
            }
            if view.history.is_empty() && !*show_how {
                ui.add_space(8.0);
                let first = format!("Click a text box in another app, then hold {hotkey} and talk. Let go, and your words are typed there.");
                ui.add(egui::Label::new(RichText::new(first).size(13.0).color(p.muted)).wrap());
            }
            if *show_how {
                ui.add_space(10.0);
                render_how_it_works(ui, p, hotkey);
            }
        });
}

pub(super) fn options_symbol(ui: &mut Ui, p: &Palette, view: &UiView<'_>, actions: &mut Vec<UiAction>) {
    let window = crate::ui::FeatureWindow::Home;
    let (rect, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
    let id = Id::new("look-home-options");
    let clicked = symbol(ui, p, rect, id, Icon::Sliders, "Home options (Ctrl+,)", "Home options (Ctrl+,)", true);
    if let Some(resp) = ui.ctx().read_response(id) {
        view.tour_registry.track("home.options", &resp);
    }
    if clicked {
        actions.push(if view.feature_options_open == Some(window) {
            UiAction::CloseFeatureOptions
        } else {
            UiAction::OpenFeatureOptions { window, home_tab: None, highlight: None }
        });
    }
}

const DAYS: [(&str, &str); 7] = [
    ("Mon", "Monday"),
    ("Tue", "Tuesday"),
    ("Wed", "Wednesday"),
    ("Thu", "Thursday"),
    ("Fri", "Friday"),
    ("Sat", "Saturday"),
    ("Sun", "Sunday"),
];

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", crate::formatting::format_grouped_u64(n as u64), if n == 1 { one } else { many })
}

/// Hours and minutes, or nothing when it is under a minute.
pub(super) fn time_saved(words: usize, seconds: f64) -> Option<String> {
    let minutes = (words as f64 / crate::insights::TYPING_BASELINE_WPM - seconds / 60.0).floor();
    if minutes < 1.0 {
        return None;
    }
    let (h, m) = (minutes as u64 / 60, minutes as u64 % 60);
    Some(match (h, m) {
        (0, m) => format!("{m} min saved"),
        (h, 0) => format!("{h} h saved"),
        (h, m) => format!("{h} h {m} min saved"),
    })
}

/// How strong the days before today are drawn, so they still stand out from the plate.
pub(super) fn past_day(p: &Palette) -> Color32 {
    blend(p.surface, p.accent, 0.68)
}

fn week(ui: &mut Ui, p: &Palette, view: &UiView<'_>, lively: bool, rect: Rect, actions: &mut Vec<UiAction>) {
    let days = &view.history_stats.days;
    let words: usize = days.iter().map(|d| d.words).sum();
    let seconds: f64 = days.iter().map(|d| d.seconds).sum();
    let opens = !view.settings.dictation_only;
    let resp = ui.interact(rect, Id::new("look-home-week"), if opens { Sense::click() } else { Sense::hover() });
    plate(ui, p, rect, p.surface, opens.then_some(&resp));
    ring(ui, p, rect, &resp);

    let inner = rect.shrink2(vec2(16.0, 13.0));
    put(ui, pos2(inner.left(), inner.top() + 7.0), fit(ui, "Last 7 days", FontId::proportional(12.5), p.muted, 160.0));
    if opens {
        let go = Rect::from_center_size(pos2(inner.right() - 5.0, inner.top() + 7.0), vec2(12.0, 12.0));
        widgets::draw_icon(ui.painter(), go, Icon::ChevronRight, if resp.hovered() { p.accent } else { p.muted });
    }
    let big = FontId::new(29.0, FontFamily::Name("humanist".into()));
    let line = inner.top() + 33.0;
    if words == 0 {
        put(ui, pos2(inner.left(), line), fit(ui, "Nothing yet", FontId::new(21.0, big.family), p.fg, inner.width()));
    } else {
        let end = put(ui, pos2(inner.left(), line), fit(ui, &crate::formatting::format_grouped_u64(words as u64), big, p.fg, inner.width()));
        put(ui, pos2(end + 7.0, line + 5.0), fit(ui, if words == 1 { "word" } else { "words" }, FontId::proportional(14.0), p.muted, 60.0));
    }

    let pace = (words > 0 && seconds > 30.0).then(|| format!("{} words a minute", (words as f64 * 60.0 / seconds).round() as u64));
    let today = (days[6].words < words).then(|| format!("{} today", crate::formatting::format_grouped_u64(days[6].words as u64)));
    let facts = [today, time_saved(words, seconds), pace];
    let facts_h = if facts.iter().all(Option::is_none) { 0.0 } else { 22.0 };
    let chart = Rect::from_min_max(pos2(inner.left(), inner.top() + 57.0), pos2(inner.right(), inner.bottom() - facts_h - 16.0));
    let col = chart.width() / 7.0;
    let top = days.iter().map(|d| d.words).max().unwrap_or(0).max(1) as f32;
    let full = |i: usize| {
        let want = days[i].words as f32 / top;
        if lively { ui.ctx().animate_value_with_time(Id::new(("look-home-day", i)), want, 0.14) } else { want }
    };
    let at: Vec<Pos2> = (0..7).map(|i| pos2(chart.left() + col * (i as f32 + 0.5), chart.bottom() - 3.0 - full(i) * (chart.height() - 6.0))).collect();
    let over = resp.hover_pos().filter(|m| m.y > chart.top() - 6.0).map(|m| (((m.x - chart.left()) / col).floor().max(0.0) as usize).min(6));
    if let Some(i) = over {
        let strip = Rect::from_center_size(pos2(at[i].x, chart.center().y + 8.0), vec2(col - 2.0, chart.height() + 22.0));
        ui.painter().rect_filled(strip, CornerRadius::same(1), p.surface2);
    }
    let ground = Stroke::new(1.0_f32, p.line_soft());
    ui.painter().line_segment([chart.left_bottom(), chart.right_bottom()], ground);
    match view.settings.effective_look() {
        Look::Line => {
            let skin = look::skin(look::is_night(view.settings), Room::Talk);
            ink::thread(ui.painter(), &smooth(&at), 2.1, &skin);
            for i in [Some(6), over].into_iter().flatten() {
                ui.painter().circle(at[i], 4.5, p.surface, Stroke::new(2.0_f32, p.fg));
            }
        }
        _ => {
            for (i, tip) in at.iter().enumerate().filter(|(i, _)| days[*i].words > 0) {
                let bar = Rect::from_min_max(pos2(tip.x - (col * 0.3).min(15.0), tip.y), pos2(tip.x + (col * 0.3).min(15.0), chart.bottom()));
                ui.painter().rect_filled(bar, CornerRadius::ZERO, if i == 6 { p.accent } else { past_day(p) });
                // Cut into steps like a level meter. The top stays exactly where the number is.
                let gap = if over == Some(i) { p.surface2 } else { p.surface };
                let mut y = chart.bottom() - 6.0;
                while y > bar.top() + 2.0 {
                    ui.painter().line_segment([pos2(bar.left(), y), pos2(bar.right(), y)], Stroke::new(1.5_f32, gap));
                    y -= 6.0;
                }
            }
        }
    }
    for (i, d) in days.iter().enumerate() {
        let (name, font, ink) = if i == 6 { ("Today", semibold(11.0), p.fg) } else { (DAYS[d.weekday as usize % 7].0, FontId::proportional(11.0), p.muted) };
        let g = fit(ui, name, font, ink, col);
        put(ui, pos2(at[i].x - g.size().x * 0.5, chart.bottom() + 10.0), g);
    }
    let mut x = inner.left();
    for fact in facts.into_iter().flatten() {
        let g = fit(ui, &fact, FontId::proportional(12.0), p.muted, 400.0);
        if x + g.size().x > inner.right() {
            break;
        }
        x = put(ui, pos2(x, inner.bottom() - 6.0), g) + 18.0;
    }

    let day = |i: usize| {
        let d = &days[i];
        let name = if i == 6 { "Today" } else { DAYS[d.weekday as usize % 7].1 };
        format!("{name}: {} in {}", plural(d.words, "word", "words"), plural(d.count, "dictation", "dictations"))
    };
    let resp = match over {
        Some(i) => resp.on_hover_text_at_pointer(day(i)),
        None if words > 0 => resp.on_hover_text("Time saved is compared with typing 40 words a minute"),
        None => resp,
    };
    let resp = if opens { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
    resp.widget_info(|| {
        let each = (0..7).map(day).collect::<Vec<_>>().join(". ");
        let kind = if opens { WidgetType::Button } else { WidgetType::Label };
        WidgetInfo::labeled(kind, true, format!("Last 7 days: {}. {each}", plural(words, "word", "words")))
    });
    if opens && resp.clicked() {
        actions.push(UiAction::GoInsightsTab(crate::ui::InsightsTab::Overview));
    }
}

/// A path through every day that never bulges past the days it joins.
pub(super) fn smooth(at: &[Pos2]) -> Vec<Pos2> {
    let n = at.len();
    if n < 3 {
        return at.to_vec();
    }
    let slope = |i: usize| (at[i + 1].y - at[i].y) / (at[i + 1].x - at[i].x);
    let lean: Vec<f32> = (0..n)
        .map(|i| {
            if i == 0 || i == n - 1 {
                return 0.0;
            }
            let (a, b) = (slope(i - 1), slope(i));
            if a * b <= 0.0 { 0.0 } else { 2.0 * a * b / (a + b) }
        })
        .collect();
    let mut out = vec![at[0]];
    for i in 0..n - 1 {
        let wide = at[i + 1].x - at[i].x;
        for step in 1..=14 {
            let t = step as f32 / 14.0;
            let (t2, t3) = (t * t, t * t * t);
            let y = (2.0 * t3 - 3.0 * t2 + 1.0) * at[i].y
                + (t3 - 2.0 * t2 + t) * wide * lean[i]
                + (3.0 * t2 - 2.0 * t3) * at[i + 1].y
                + (t3 - t2) * wide * lean[i + 1];
            out.push(pos2(at[i].x + wide * t, y));
        }
    }
    out
}

/// Why there is nothing to listen with, if that is so.
fn mic_trouble(view: &UiView<'_>, off: bool) -> Option<&'static str> {
    let mic = view.settings.microphone.trim();
    if off {
        Some("Off for Draftr")
    } else if view.mics.is_empty() {
        Some("Not found")
    } else if !mic.is_empty() && !view.mics.iter().any(|m| m == mic) {
        Some("Not plugged in")
    } else {
        None
    }
}

/// What the AI is up to in a few words, and whether it needs you.
///
/// Cleanup only ever runs on this PC, so paid cloud keys (Rewrite, Ask screen) have no say here.
fn ai_state(view: &UiView<'_>) -> (&'static str, bool) {
    let wanted = view.settings.cleanup;
    if crate::ui::feature_options::window_ai_chip_label(view, crate::ui::FeatureWindow::Home).0 == "AI: Built-in error" {
        return ("Has a problem", wanted);
    }
    match local_ai_strip_state(view) {
        LocalAiStripState::LoadedGpu { .. } | LocalAiStripState::LoadedCpu { .. } => ("Awake on this PC", false),
        LocalAiStripState::ReadyIdle { .. } | LocalAiStripState::OllamaReady { .. } => ("Ready", false),
        LocalAiStripState::OllamaOfflineInstalled { .. } if view.ollama_available => ("No model yet", wanted),
        LocalAiStripState::OllamaOfflineInstalled { .. } => ("Not running", wanted),
        LocalAiStripState::NotInstalled { .. } => ("Not set up", wanted),
    }
}

fn switches(ui: &mut Ui, p: &Palette, view: &UiView<'_>, mic_off: bool, rect: Rect, actions: &mut Vec<UiAction>) {
    let s = view.settings;
    let (ai, trouble) = ai_state(view);
    let mut ai_tip = match local_ai_strip_state(view) {
        _ if ai == "Has a problem" => "The AI stopped with an error. Click to check its settings".to_owned(),
        LocalAiStripState::OllamaOfflineInstalled { label } | LocalAiStripState::NotInstalled { label } => {
            format!("{label}. Speech and basic formatting still work. Click to set up the AI")
        }
        LocalAiStripState::LoadedGpu { label, idle_unload_secs, .. } if idle_unload_secs > 0 => {
            format!("{label}. Frees itself after {idle_unload_secs} seconds without work. Click to free it now or switch models")
        }
        LocalAiStripState::LoadedGpu { label, .. } | LocalAiStripState::LoadedCpu { label, .. } => format!("{label}. Click to free it or switch models"),
        LocalAiStripState::ReadyIdle { model_name: Some(name), .. } | LocalAiStripState::OllamaReady { model_name: Some(name), .. } => format!("Uses {name}. Click to switch models"),
        _ => "Switch or unload the AI model".to_owned(),
    };
    if !s.cleanup {
        ai_tip.push_str(". Cleanup inside Draftr is off. Turn it on in Home options");
    }
    let on_off = |on: bool| if on { "On" } else { "Off" }.to_owned();
    let switcher = if view.engine_popover_open == Some(crate::ui::FeatureWindow::Home) {
        UiAction::CloseEnginePopover
    } else {
        UiAction::ToggleEnginePopover(crate::ui::FeatureWindow::Home)
    };
    let fix = UiAction::OpenSettingsSection(SettingsSection::VoiceAi);
    let mic = if s.microphone.trim().is_empty() { "Windows default".to_owned() } else { s.microphone.trim().to_owned() };
    let mic_tip = format!("{mic}, heard by {}. Click to switch it, test it, or change the speech engine", s.speech_engine.label());
    let no_mic = mic_trouble(view, mic_off);
    let mic = no_mic.map_or(mic, str::to_owned);
    let tiles = [
        (Icon::Moon, "Quiet mode", on_off(s.quiet_mode), Some(s.quiet_mode), false, "Hears soft speech in a quiet room".to_owned(), UiAction::SetQuietMode(!s.quiet_mode)),
        (Icon::Panel, "Floating bar", on_off(s.floating_card), Some(s.floating_card), false, "Shows the small bar while you talk in any app".to_owned(), UiAction::SetFloatingCard(!s.floating_card)),
        (Icon::Mic, "Microphone", mic, None, no_mic.is_some(), mic_tip, switcher.clone()),
        (Icon::Sparkle, "AI cleanup", ai.to_owned(), None, trouble, ai_tip, if trouble { fix } else { switcher }),
    ];
    let gap = 8.0;
    let size = (rect.size() - vec2(gap, gap)) * 0.5;
    for (i, (icon, name, state, on, trouble, tip, action)) in tiles.into_iter().enumerate() {
        let body = Rect::from_min_size(rect.min + vec2((i % 2) as f32 * (size.x + gap), (i / 2) as f32 * (size.y + gap)), size);
        let resp = ui.interact(body, Id::new(("look-home-switch", i)), Sense::click());
        let lit = on == Some(true);
        plate(ui, p, body, if lit { p.accent } else { p.surface }, Some(&resp));
        ring(ui, p, body, &resp);
        let strong = if lit { p.accent_fg } else { p.fg };
        let soft = if lit { p.accent_fg } else if trouble { p.amber } else { p.muted };
        // Tall tiles put the symbol on top, low ones beside the words.
        let tall = size.y > 70.0;
        let (mark, x, y) = if tall {
            (pos2(body.left() + 21.0, body.top() + 22.0), body.left() + 13.0, body.bottom() - 32.0)
        } else {
            (pos2(body.left() + 21.0, body.center().y), body.left() + 40.0, body.center().y - 8.0)
        };
        widgets::draw_icon(ui.painter(), Rect::from_center_size(mark, vec2(18.0, 18.0)), icon, if lit { strong } else if trouble { p.amber } else { p.accent });
        if on.is_none() {
            let more = Rect::from_center_size(pos2(body.right() - 15.0, mark.y), vec2(10.0, 10.0));
            widgets::draw_icon(ui.painter(), more, if trouble && name != "Microphone" { Icon::ChevronRight } else { Icon::ChevronDown }, soft);
        }
        let room = body.right() - x - if tall { 10.0 } else { 24.0 };
        put(ui, pos2(x, y), fit(ui, name, semibold(13.0), strong, room));
        put(ui, pos2(x, y + 17.0), fit(ui, &state, FontId::proportional(12.0), soft, room));
        if name == "Quiet mode" {
            view.tour_registry.track("dictate.quiet", &resp);
        }
        let resp = hand(resp, &tip);
        resp.widget_info(|| match on {
            Some(on) => WidgetInfo::selected(WidgetType::Checkbox, true, on, name),
            None => WidgetInfo::labeled(WidgetType::Button, true, format!("{name}: {state}")),
        });
        if resp.clicked() {
            actions.push(action);
        }
    }
}

fn tools(ui: &mut Ui, p: &Palette, view: &UiView<'_>, dictate_ui: &mut DictateUiState, now: &Now, actions: &mut Vec<UiAction>) {
    let s = view.settings;
    let idle = !view.file_import.active;
    let can_ask = now.can_start && !now.recording && !view.demo_recording && !view.meeting_active && idle;
    let notice = format!("Ask screen - {}", screen_capture_notice(view));
    let leaves_pc = s.assistant_provider != PromptProvider::Local;
    let no_ai = !leaves_pc && !view.ollama_available;
    // Looking at "the window you're in" from here could only find Draftr, so this leads to its shortcut instead.
    let whole = s.assistant_capture_full_screen;
    let key = s.effective_assistant_hotkey().map(|k| k.label());
    let (sees, how) = match key {
        _ if whole => ("Sees the whole screen".to_owned(), "Click, then ask about your screen out loud".to_owned()),
        Some(key) => (format!("Press {key} in any app"), format!("Press {key} in the app you want to ask about. Click to change that")),
        None => ("Choose its shortcut".to_owned(), "Click to choose the shortcut you'll press in the app you want to ask about".to_owned()),
    };
    let sees = if no_ai { "Needs Ollama running".to_owned() } else { sees };
    let open = resolved_home_drawer(view, dictate_ui);
    let (voice, audio) = (open == HomeDrawer::VoiceTest, open == HomeDrawer::AudioFile);
    let wait = "Audio transcription in progress";
    let ask_tip = if !whole || can_ask {
        format!("{how}. {}", screen_capture_notice(view))
    } else if now.unavailable {
        "Speech isn't working yet. The card at the top says why".to_owned()
    } else {
        "Finish what Draftr is doing first".to_owned()
    };
    let mut tools = vec![
        (Icon::Screen, "Ask screen", sees.as_str(), ask_tip.as_str(), None, !whole || can_ask, no_ai),
        (Icon::AudioFile, "Audio file", "Turn a recording into text", if idle { "Transcribe a local audio or video file" } else { wait }, Some(audio), idle, false),
        (Icon::Wave, "Voice test", "Try your voice here first", if idle { "Open the local voice test box right on Home" } else { wait }, Some(voice), idle, false),
    ];
    if s.dictation_only {
        tools.remove(0);
    }
    let (w, gap) = (ui.available_width(), 8.0);
    let one = (w - gap * (tools.len() - 1) as f32) / tools.len() as f32;
    // Not enough room for the second line of words, so the name sits alone.
    let brief = one < 168.0;
    let (row, _) = ui.allocate_exact_size(vec2(w, if brief { 44.0 } else { 54.0 }), Sense::hover());
    for (i, (icon, name, sub, tip, drawer, enabled, trouble)) in tools.into_iter().enumerate() {
        let body = Rect::from_min_size(pos2(row.left() + i as f32 * (one + gap), row.top()), vec2(one, row.height()));
        let resp = ui.interact(body, Id::new(("look-home-tool", name)), if enabled { Sense::click() } else { Sense::hover() });
        let shown = drawer == Some(true);
        plate(ui, p, body, if shown { p.surface2 } else { p.bg }, enabled.then_some(&resp));
        ring(ui, p, body, &resp);
        let (strong, soft) = if enabled { (p.fg, if trouble { p.amber } else { p.muted }) } else { (p.disabled_btn_fg(), p.disabled_btn_fg()) };
        let icon_x = body.left() + if brief { 16.0 } else { 22.0 };
        let mark = Rect::from_center_size(pos2(icon_x, body.center().y), vec2(17.0, 17.0));
        widgets::draw_icon(ui.painter(), mark, icon, if !enabled || trouble { soft } else { p.accent });
        let x = icon_x + if brief { 15.0 } else { 19.0 };
        let room = body.right() - x - if drawer.is_some() && !brief { 24.0 } else { 6.0 };
        if brief {
            put(ui, pos2(x, body.center().y), fit(ui, name, semibold(12.5), strong, room));
        } else {
            put(ui, pos2(x, body.center().y - 8.5), fit(ui, name, semibold(13.0), strong, room));
            put(ui, pos2(x, body.center().y + 8.5), fit(ui, sub, FontId::proportional(12.0), soft, room));
            if drawer.is_some() {
                let more = Rect::from_center_size(pos2(body.right() - 14.0, body.center().y), vec2(10.0, 10.0));
                widgets::draw_icon(ui.painter(), more, if shown { Icon::ChevronUp } else { Icon::ChevronDown }, soft);
            }
        }
        match (name, shown) {
            ("Voice test", false) => view.tour_registry.track("dictate.sandbox", &resp),
            ("Audio file", false) => view.tour_registry.track("dictate.audio_drop", &resp),
            _ => {}
        }
        let resp = if enabled { hand(resp, tip) } else { resp.on_hover_text(tip) };
        resp.widget_info(|| match drawer {
            Some(open) => WidgetInfo::selected(WidgetType::CollapsingHeader, enabled, open, name),
            None => WidgetInfo::labeled(WidgetType::Button, enabled, format!("{name}: {sub}")),
        });
        if enabled && resp.clicked() {
            match name {
                "Voice test" => toggle_voice_drawer(dictate_ui, voice),
                "Audio file" => toggle_audio_drawer(view, dictate_ui, audio, actions),
                _ if whole => actions.push(UiAction::StartScreenAssistant),
                _ => actions.push(UiAction::OpenFeatureOptions {
                    window: crate::ui::FeatureWindow::Home,
                    home_tab: Some(crate::ui::HomeOptionsTab::LanternScreen),
                    highlight: None,
                }),
            }
        }
    }
    // Say it on the page, not only on hover, whenever something would leave this PC or cost money,
    // the whole screen is looked at, or the button has no room for words.
    if !s.dictation_only && (leaves_pc || whole || brief || notice.contains("ElevenLabs")) {
        ui.add_space(6.0);
        ui.add(egui::Label::new(RichText::new(notice).size(12.0).color(p.muted)).wrap());
    }
}

/// Open tasks and new words, one line each, and only when there are any.
fn waiting(ui: &mut Ui, p: &Palette, view: &UiView<'_>, actions: &mut Vec<UiAction>) {
    let mut open = view.unified_tasks.iter().filter(|t| !t.done).peekable();
    let next = open.peek().map(|t| t.text.split_whitespace().collect::<Vec<_>>().join(" "));
    let tasks = open.count();
    let words = view.vocab_suggestions.len();
    if tasks + words > 0 {
        ui.add_space(8.0);
    }
    if let Some(next) = next {
        let head = plural(tasks, "open task", "open tasks");
        if line(ui, p, Icon::Tasks, &head, &format!("Next: {next}"), Icon::ChevronRight, "Open your tasks") {
            actions.push(UiAction::GoPage(Page::Tasks));
        }
    }
    if words > 0 {
        let id = Id::new("look-home-words");
        let mut shown = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        let head = plural(words, "new word", "new words");
        let some = view.vocab_suggestions.iter().take(3).map(String::as_str).collect::<Vec<_>>().join(", ");
        let arrow = if shown { Icon::ChevronUp } else { Icon::ChevronDown };
        if line(ui, p, Icon::Dictionary, &head, &format!("Teach Draftr {some}"), arrow, "Pick the words Draftr should learn") {
            shown = !shown;
            ui.data_mut(|d| d.insert_temp(id, shown));
        }
        if shown {
            ui.add_space(6.0);
            shared(ui, |ui| render_suggested_vocabulary_card(ui, p, view, actions));
        }
    }
}

fn line(ui: &mut Ui, p: &Palette, icon: Icon, head: &str, rest: &str, arrow: Icon, tip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(8), p.surface2);
    }
    let y = rect.center().y;
    widgets::draw_icon(ui.painter(), Rect::from_center_size(pos2(rect.left() + 22.0, y), vec2(16.0, 16.0)), icon, p.accent);
    let x = put(ui, pos2(rect.left() + 41.0, y), fit(ui, head, semibold(13.0), p.fg, rect.width() - 80.0)) + 10.0;
    put(ui, pos2(x, y), fit(ui, rest, FontId::proportional(12.5), p.muted, rect.right() - 30.0 - x));
    widgets::draw_icon(ui.painter(), Rect::from_center_size(pos2(rect.right() - 14.0, y), vec2(10.0, 10.0)), arrow, p.muted);
    ring(ui, p, rect, &resp);
    let resp = hand(resp, tip);
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("{head}. {rest}")));
    resp.clicked()
}

/// Your last words. `skip` leaves out the newest ones.
fn recent(ui: &mut Ui, p: &Palette, view: &UiView<'_>, skip: usize, recent_open: &mut bool, actions: &mut Vec<UiAction>) {
    let only = view.settings.dictation_only;
    ui.horizontal(|ui| {
        if widgets::disclosure_btn(ui, p, "Recent", *recent_open, 14.5, true, p.fg).clicked() {
            *recent_open = !*recent_open;
        }
        if !only {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if render_slim_tip_cta(ui, p, "All history").clicked() {
                    actions.push(UiAction::GoInsightsTab(crate::ui::InsightsTab::History));
                }
            });
        }
    });
    if !*recent_open {
        return;
    }
    ui.add_space(4.0);
    let stored = crate::storage::cached_app_icons();
    let icons = widgets::build_app_icon_map(view.history, &stored);
    let max = if only { 8 } else { 6 };
    for (nth, entry) in view.history.iter().rev().skip(skip).take(max).enumerate() {
        let key = entry.app_name.trim().to_ascii_lowercase();
        let app_icon = icons.get(&key).copied().or_else(|| entry.app_icon.as_deref().filter(|s| !s.is_empty()));
        recent_line(ui, p, view, nth, entry, app_icon, actions);
    }
}

fn recent_line(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    nth: usize,
    entry: &crate::storage::HistoryEntry,
    app_icon: Option<&str>,
    actions: &mut Vec<UiAction>,
) {
    let only = view.settings.dictation_only;
    let id = Id::new(("look-home-recent", nth));
    let text = entry.text();
    // Remember which words are open, not which row, because a new dictation moves every row down.
    let open_id = Id::new("look-home-recent-open");
    let mine = Id::new((&entry.when, text));
    let open = ui.data(|d| d.get_temp::<Id>(open_id)) == Some(mine);
    let said = if entry.outcome == "audio file (partial)" { format!("Incomplete - {text}") } else { text.to_owned() };

    let w = ui.available_width();
    let buttons = if only { 34.0 } else { 66.0 };
    let room = w - 42.0 - buttons - 8.0;
    let words = if open {
        ui.fonts(|f| f.layout(clip_text(&said, 4000), FontId::proportional(13.5), p.fg, room.max(80.0)))
    } else {
        fit(ui, &clip_text(&said, 400), FontId::proportional(13.5), p.fg, room)
    };
    let cut = open || words.elided;
    let source = match (entry.kind.as_str(), entry.outcome.as_str(), entry.app_name.trim()) {
        ("file_import", _, _) => "Audio file",
        (_, "voice test", _) => "Voice test",
        (_, _, name) => name,
    };
    let meta = [short_time(&entry.when), source].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ");
    let source = fit(ui, &meta, FontId::proportional(12.0), p.muted, room);
    // The warning stands beside the time when it fits, and on its own lines when it doesn't. It is never cut.
    let warn = widgets::needs_delivery_check(&entry.outcome)
        .then(|| ui.fonts(|f| f.layout(widgets::CHECK_THE_APP.to_owned(), FontId::proportional(12.0), p.amber, room.max(80.0))));
    let beside = warn.as_ref().is_some_and(|g| g.rows.len() == 1 && source.size().x + 12.0 + g.size().x <= room);
    let more = warn.as_ref().filter(|_| !beside).map_or(0.0, |g| g.size().y + 2.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, words.size().y + 32.0 + more), Sense::hover());
    let reads = rect.with_max_x(rect.right() - buttons);
    let resp = ui.interact(reads, id, if cut { Sense::click() } else { Sense::hover() });
    if ui.rect_contains_pointer(rect) {
        ui.painter().rect_filled(rect, CornerRadius::same(8), blend(p.bg, p.accent, if p.dark { 0.08 } else { 0.06 }));
    }

    let face = Rect::from_min_size(rect.min + vec2(9.0, 11.0), vec2(22.0, 22.0));
    let mut corner = ui.new_child(egui::UiBuilder::new().max_rect(face));
    if !entry.app_name.trim().is_empty() {
        widgets::app_icon(&mut corner, p, &entry.app_name, app_icon, 22.0);
    } else {
        let icon = if entry.kind == "file_import" { Icon::AudioFile } else { Icon::Mic };
        render_recent_source_badge_icon(&mut corner, p, icon);
    }

    let x = rect.left() + 42.0;
    let below = rect.top() + 7.0 + words.size().y + 9.0;
    ui.painter().galley(pos2(x, rect.top() + 6.0), words, p.fg);
    let mut under = Rect::from_min_size(pos2(x, below - source.size().y * 0.5), vec2(room.max(8.0), source.size().y + more));
    let end = put(ui, pos2(x, below), source) + 12.0;
    let mut heard = meta;
    if let Some(warn) = warn {
        heard = format!("{heard}. {}", widgets::CHECK_THE_APP);
        let at = if beside { pos2(end, below - warn.size().y * 0.5) } else { pos2(x, under.top() + under.height() - warn.size().y) };
        ui.painter().galley(at, warn, p.amber);
    }
    under.set_right(under.right().min(reads.right()));
    // Painted words are silent, so name them for a screen reader.
    ui.interact(under, id.with("under"), Sense::hover()).widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &heard));

    let snip = clip_text(text, 36);
    ring(ui, p, reads, &resp);
    if cut {
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let does = if open { "Show less" } else { "Show all" };
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("{does}: {snip}")));
        if resp.clicked() {
            ui.data_mut(|d| if open { d.remove::<Id>(open_id) } else { d.insert_temp(open_id, mine) });
        }
    } else {
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &said));
    }
    let mut spot = Rect::from_min_size(pos2(rect.right() - buttons + 2.0, rect.top() + 7.0), vec2(30.0, 30.0));
    if symbol(ui, p, spot, id.with("copy"), Icon::Copy, &format!("Copy: {snip}"), "Copy", true) {
        actions.push(UiAction::CopyText(crate::file_import::history_copy(entry, text), "Copied"));
    }
    if !only {
        spot = spot.translate(vec2(32.0, 0.0));
        let free = !view.transform_run.running;
        let tip = if free { "Edit a copy in Rewrite. Your previous draft stays in Kept." } else { "Wait for the current Rewrite edit to finish." };
        if symbol(ui, p, spot, id.with("write"), Icon::Edit, &format!("To Writing: {snip}"), tip, free) {
            actions.push(UiAction::SendRecentToWriting(crate::file_import::history_copy(entry, text)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_through_your_week_never_bulges_past_a_day() {
        let days = [0.0, 0.0, 80.0, 5.0, 5.0, 60.0, 0.0];
        let at: Vec<Pos2> = days.iter().enumerate().map(|(i, y)| pos2(i as f32 * 40.0, *y)).collect();
        let path = smooth(&at);
        for q in &path {
            let i = ((q.x / 40.0).floor() as usize).min(5);
            let (lo, hi) = (at[i].y.min(at[i + 1].y), at[i].y.max(at[i + 1].y));
            assert!(q.y >= lo - 0.01 && q.y <= hi + 0.01, "{q:?} leaves {lo}..{hi}");
        }
        for day in &at {
            assert!(path.iter().any(|q| (*q - *day).length() < 0.01), "{day:?} is on the line");
        }
    }

    #[test]
    fn time_saved_is_only_said_when_there_is_some() {
        assert_eq!(time_saved(0, 0.0), None);
        assert_eq!(time_saved(40, 60.0), None, "talking as slowly as typing saves nothing");
        assert_eq!(time_saved(400, 180.0).as_deref(), Some("7 min saved"));
        assert_eq!(time_saved(2400, 0.0).as_deref(), Some("1 h saved"));
        assert_eq!(time_saved(3000, 600.0).as_deref(), Some("1 h 5 min saved"));
    }

    #[test]
    fn the_ai_switch_only_says_what_is_true_of_cleanup() {
        use crate::local_llm::{LocalLlmStatus, LOCAL_LLM_CATALOG};
        use crate::storage::{LocalAiBackend, Settings};
        let idle = LocalLlmStatus {
            runtime_installed: false,
            running: false,
            model_id: None,
            cpu_fallback: false,
            in_flight: 0,
            idle_unload_secs: 180,
            last_error: None,
        };
        let set_up = LocalLlmStatus { runtime_installed: true, ..idle.clone() };
        let awake = LocalLlmStatus { running: true, ..set_up.clone() };
        let broken = LocalLlmStatus { last_error: Some("The model stopped".into()), ..set_up.clone() };
        let model = LOCAL_LLM_CATALOG[0].id;
        let ids = std::collections::HashSet::from([model.to_owned()]);
        let mut s = Settings { cleanup: true, local_ai_backend: LocalAiBackend::BuiltIn, local_ai_model_id: model.into(), ..Default::default() };
        fn base(s: &Settings) -> UiView<'_> {
            UiView { ollama_available: false, models: &[], api_keys_present: (false, false, false), ..crate::ui::make_test_view(Page::Dictate, s) }
        }

        // Paid cloud is for rewriting and Ask screen. Cleanup never leaves this PC, so this never says it does.
        s.cloud_enabled = true;
        assert_eq!(ai_state(&UiView { api_keys_present: (true, true, true), local_llm_status: &idle, ..base(&s) }), ("Not set up", true));
        assert_eq!(ai_state(&UiView { local_llm_status: &set_up, installed_local_llm_ids: &ids, ..base(&s) }), ("Ready", false));
        assert_eq!(ai_state(&UiView { local_llm_status: &awake, installed_local_llm_ids: &ids, ..base(&s) }), ("Awake on this PC", false));
        assert_eq!(ai_state(&UiView { local_llm_status: &broken, installed_local_llm_ids: &ids, ..base(&s) }), ("Has a problem", true));

        // Ollama that runs with nothing to run is not the same as Ollama that is shut.
        s.local_ai_backend = LocalAiBackend::Ollama;
        assert_eq!(ai_state(&UiView { ollama_available: true, local_llm_status: &idle, ..base(&s) }), ("No model yet", true));
        let have = ["qwen2.5:7b".to_owned()];
        assert_eq!(ai_state(&UiView { models: &have, local_llm_status: &idle, ..base(&s) }), ("Not running", true));
        // Nobody asked for cleanup, so nothing is wrong.
        s.cleanup = false;
        assert!(!ai_state(&UiView { models: &have, local_llm_status: &idle, ..base(&s) }).1);
    }

    #[test]
    fn every_bar_stands_out_from_its_plate() {
        for look in [Look::CommandDeck, Look::Line] {
            for night in [false, true] {
                let p = look::palette(look, night, Room::Talk).unwrap();
                let ratio = crate::theme::contrast_ratio(past_day(&p), p.surface);
                assert!(ratio >= 3.0, "{look:?} night={night}: {ratio:.2}");
            }
        }
    }
}
