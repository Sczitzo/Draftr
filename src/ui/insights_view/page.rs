//! Insights as drawn for Command deck and the Line. The numbers and what a click does are
//! Original's; only the way they are arranged is different.
use super::*;
use crate::app::Page;
use crate::insights::DailyMetricPoint;
use crate::ui::look_pages::{self as look, buttons, plural, semibold, Kind, GAP};
use crate::ui::{personalize::to_check, FeatureWindow};

/// Two charts beside each other need this much.
const PAIR: f32 = 420.0;
const NOTHING: &str = "Nothing yet";
/// The picture you are about to save, and how many dictations there were when it was made.
type Picture = (usize, egui::TextureHandle);
const PICTURE: &str = "look-share-picture";

pub(super) fn render(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut InsightsUiState, actions: &mut Vec<UiAction>) {
    if state.sharing == Some(state.tab) {
        return share(ui, p, view, state, actions);
    }
    state.sharing = None;
    ui.data_mut(|d| d.remove::<Picture>(egui::Id::new(PICTURE)));
    let tabs = crate::app::room_tabs(Page::Insights, state.tab, DictionaryTab::Dictionary, view.settings.dictation_only);
    look::room_tabs(ui, p, view, tabs, actions);
    let keys = [("Share as picture", "Share as picture", Kind::Plain, true), ("Options", "Insights options", Kind::Plain, true)];
    let done = look::head(ui, p, "How you talk", "Insights", &keys);
    if done[0].clicked() {
        state.sharing = Some(state.tab);
    }
    if done[1].clicked() {
        look::toggle_options(view, FeatureWindow::Insights, actions);
    }
    ui.add_space(12.0);
    saved(ui, p, state);
    buttons(ui, |ui| {
        for (tab, tip) in [(InsightsTab::Overview, "Overview (Alt+1)"), (InsightsTab::VoiceProfile, "Voice Profile (Alt+2)")] {
            if look::choice(ui, p, tab.label(), state.tab == tab, tip).clicked() && state.tab != tab {
                actions.push(UiAction::GoInsightsTab(tab));
            }
        }
    });
    ui.add_space(GAP);
    if state.tab == InsightsTab::VoiceProfile {
        voice(ui, p, view, state, actions);
    } else {
        overview(ui, p, view, state, actions);
    }
}

/// Where the picture went, or why it could not be saved.
fn saved(ui: &mut Ui, p: &Palette, state: &mut InsightsUiState) {
    let Some(said) = &state.export_status else { return };
    if look::said_bar(ui, p, said, "").is_some() {
        state.export_status = None;
    }
}

/// The picture itself, before it is saved.
fn share(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut InsightsUiState, actions: &mut Vec<UiAction>) {
    let id = egui::Id::new(PICTURE);
    let done = look::head(ui, p, "Share your stats", "Insights", &[("Back to Insights", "Back to Insights", Kind::Plain, true)]);
    if done[0].clicked() {
        state.sharing = None;
        return;
    }
    ui.add_space(12.0);
    look::note(ui, p, "Only what you see here goes in the picture. It never includes your messages.");
    ui.add_space(12.0);
    let now = view.history.len();
    let made = ui.data(|d| d.get_temp::<Picture>(id)).filter(|made| made.0 == now).map(|made| Ok(made.1)).unwrap_or_else(|| {
        let png = crate::insights::render_insights_card_png(view.insights_report, view.voice_profile)?;
        let img = image::load_from_memory(&png).map_err(|e| format!("Could not show the picture: {e}"))?.to_rgba8();
        let pixels = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], &img);
        let made = ui.ctx().load_texture("share-picture", pixels, egui::TextureOptions::LINEAR);
        ui.data_mut(|d| d.insert_temp(id, (now, made.clone())));
        Ok::<_, String>(made)
    });
    match made {
        Ok(picture) => {
            let w = ui.available_width().min(640.0);
            let says = "The picture: your words, pace, time saved, streak, last 16 weeks and the kinds of apps you talk in";
            ui.add(egui::Image::new((picture.id(), vec2(w, w * 450.0 / 800.0))).corner_radius(CornerRadius::same(10)).alt_text(says));
        }
        Err(problem) => look::wrong(ui, p, &problem),
    }
    ui.add_space(14.0);
    if look::button(ui, p, "Save picture", Kind::Main, true, "Saves an 800 by 450 picture on this PC").clicked() {
        actions.push(UiAction::InsightsExportCardPng);
    }
    ui.add_space(14.0);
    saved(ui, p, state);
}

// ---- Overview ----

fn overview(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut InsightsUiState, actions: &mut Vec<UiAction>) {
    let rep = view.insights_report;
    let top = ui.cursor().min;
    if view.voice_profile.total_dictations == 0 && rep.meeting_count == 0 {
        look::note(ui, p, "Nothing to show yet. Talk for a day or two and your charts appear here.");
        for spot in ["insights.overview", "insights.vocabulary"] {
            register_tour_anchor_rect(ui, view, spot, Rect::from_min_max(top, pos2(ui.max_rect().right(), ui.cursor().top())));
        }
        return;
    }
    buttons(ui, |ui| {
        for (days, label, name) in [(7, "7 days", "The last 7 days"), (30, "30 days", "The last 30 days"), (0, "All", "All time")] {
            if look::named_choice(ui, p, label, name, state.range_days == days, "").clicked() && state.range_days != days {
                actions.push(UiAction::InsightsSetWindowDays(days));
            }
        }
        let all = "All kinds";
        look::pick(ui, p, "look-insights-kind", "Kind of writing", state.category_filter.map_or(all, |c| c.label()), 190.0, |ui| {
            for kind in std::iter::once(None).chain(AppCategory::ALL.into_iter().map(Some)) {
                let on = state.category_filter == kind;
                if ui.selectable_label(on, kind.map_or(all, |c| c.label())).clicked() && !on {
                    actions.push(UiAction::InsightsSetCategoryFilter(kind));
                }
            }
        });
    });
    ui.add_space(14.0);

    let days = if rep.window_series.is_empty() { &rep.daily_30d } else { &rep.window_series };
    let charts = charts(rep, days);
    let shown = if state.show_all_kpis { charts.len() + 1 } else { 4 };
    pairs(ui, shown, |ui, i, row| match charts.get(i) {
        Some(c) => {
            // As much room as the longest text of the row needs, so the bars line up.
            let tall = charts[row.start..row.end.min(charts.len())].iter().map(|c| notes_tall(ui, c)).fold(0.0, f32::max);
            chart(ui, p, c, tall, days, state, actions);
            if c.name == "Snippets used" {
                ui.add_space(6.0);
                if look::button(ui, p, "Open Snippets", Kind::Plain, true, "").clicked() {
                    actions.push(UiAction::GoDictionaryTab(DictionaryTab::Snippets));
                }
            }
        }
        None => space_used(ui, p, rep, actions),
    });
    if state.show_all_kpis {
        milestones(ui, p, view.voice_profile);
        look::part(ui, p, "Busiest hours");
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().min(640.0), 112.0), Sense::hover());
        paint_24h_histogram(ui, rect, p, &view.voice_profile.hourly_histogram, view.voice_profile.peak_hour);
        look::note(ui, p, "All time, in every app.");
    }
    register_tour_anchor_rect(ui, view, "insights.overview", Rect::from_min_max(top, pos2(ui.max_rect().right(), ui.cursor().top())));

    ui.add_space(18.0);
    let row = buttons(ui, |ui| {
        if look::button(ui, p, if state.show_all_kpis { "Show 4 charts" } else { "Show all charts" }, Kind::Plain, true, "").clicked() {
            state.show_all_kpis = !state.show_all_kpis;
        }
        if rep.total_quality_fixes > 0 && look::button(ui, p, "See what I fixed", Kind::Plain, true, "Opens those dictations in History").clicked() {
            actions.push(UiAction::InsightsDrillHistory { day: None, category: state.category_filter, fixes_only: true, query: None });
        }
        let new = to_check(rep, view.dictionary).len().max(rep.triage_total_count);
        // With one kind picked, the count would be for that kind and Words asks about all of them.
        let says = if rep.active_filter.is_some() { "New words to check".to_owned() } else { format!("{} to check", plural(new, "word")) };
        if new > 0 && look::button(ui, p, &says, Kind::Plain, true, "Opens Words").clicked() {
            actions.push(UiAction::GoDictionaryTab(DictionaryTab::Dictionary));
        }
    });
    view.tour_registry.track("insights.vocabulary", &row.response);

    weeks(ui, p, rep, state, actions);
    places(ui, p, rep, state, actions);

    look::part(ui, p, "Your calls");
    if rep.meeting_count == 0 {
        look::note(ui, p, "No calls recorded yet.");
    } else {
        let each = rep.meeting_minutes / rep.meeting_count as f64;
        look::text(ui, p, &format!("{}, {} in total, {} on average.", plural(rep.meeting_count as usize, "call"), long(rep.meeting_minutes), long(each)));
    }
    ui.add_space(GAP);
    if look::button(ui, p, "Open Meet", Kind::Plain, true, "").clicked() {
        actions.push(UiAction::GoPage(Page::Meetings));
    }
}

/// Things two beside each other, or one under the other when there is no room. `add` gets the
/// number of the thing and which ones share its row.
fn pairs(ui: &mut Ui, count: usize, mut add: impl FnMut(&mut Ui, usize, std::ops::Range<usize>)) {
    let w = ui.available_width();
    let cols = if w >= PAIR { 2 } else { 1 };
    let seam = if w >= look::WIDE { 34.0 } else { 18.0 };
    for row in (0..count).step_by(cols) {
        if row > 0 {
            ui.add_space(24.0);
        }
        ui.horizontal_top(|ui| {
            let gaps = std::mem::replace(&mut ui.spacing_mut().item_spacing.x, seam);
            let beside = row..(row + cols).min(count);
            for i in beside.clone() {
                look::column(ui, ((w - seam * (cols - 1) as f32) / cols as f32).floor(), 0.0, |ui| {
                    ui.spacing_mut().item_spacing = vec2(gaps, 3.0);
                    add(ui, i, beside.clone());
                });
            }
        });
    }
}

struct Chart {
    name: &'static str,
    /// How it is counted, for who wants to know.
    tip: String,
    value: String,
    small: String,
    change: Option<String>,
    days: Vec<Option<f32>>,
    says: fn(f32) -> String,
}

fn charts(rep: &InsightsSnapshot, days: &[DailyMetricPoint]) -> Vec<Chart> {
    let d = &rep.deltas;
    let each = |f: fn(&DailyMetricPoint) -> Option<f32>| days.iter().map(f).collect::<Vec<_>>();
    let against = |how: Option<String>| how.map(|how| against(rep, &how));
    let (some, enough) = (rep.total_dictations > 0, rep.total_dictations >= 5);
    let real = |x: Option<f32>| x.filter(|x| x.is_finite());
    vec![
        Chart {
            name: "Total words",
            tip: "Every word you dictated in this time. Voice commands are not counted.".into(),
            value: format_u64_commas(rep.total_words),
            small: format!("In {}", plural(rep.total_dictations as usize, "dictation")),
            change: against(change(d.words_pct, 0.5, ["more", "less"], |x| format!("{x:.0}%"))),
            days: each(|d| (d.dictations > 0 || d.words > 0).then_some(d.words as f32)),
            says: |v| plural(v.round() as usize, "word"),
        },
        Chart {
            name: "Time saved",
            tip: "An estimate: typing those words at 40 words a minute, minus the time you talked.".into(),
            value: long(rep.time_saved_minutes),
            small: "Compared with typing 40 words a minute".into(),
            change: against(change(d.time_saved_hours_delta.map(|h| (h * 60.0) as f32), 0.5, ["more", "less"], |x| long(x.into()))),
            days: each(|d| (d.dictations > 0).then_some(d.time_saved_minutes as f32)),
            says: |v| format!("{} saved", long(v.into())),
        },
        Chart {
            name: "Talking speed",
            tip: rep.wpm_tier.description().into(),
            value: if rep.avg_wpm.is_finite() && rep.avg_wpm >= 0.5 { format!("{:.0} words a minute", rep.avg_wpm) } else { NOTHING.into() },
            small: if some { format!("{} pace", rep.wpm_tier.label()) } else { String::new() },
            change: if some && !enough {
                let left = 5 - rep.total_dictations;
                Some(format!("Dictate {left} more {} to compare", if left == 1 { "time" } else { "times" }))
            } else if rep.active_window_days.is_none() {
                // This one may compare with your pace of all time, so it says with what.
                change(d.wpm_delta, 0.5, ["faster", "slower"], |x| format!("{x:.0} a minute")).zip(d.wpm_baseline).map(|(how, base)| format!("Lately {how} {base:.0}"))
            } else {
                against(change(d.wpm_delta, 0.5, ["faster", "slower"], |x| format!("{x:.0} a minute")))
            },
            days: each(|d| (d.dictations > 0 && d.avg_wpm > 0.0).then_some(d.avg_wpm)),
            says: |v| format!("{v:.0} words a minute"),
        },
        Chart {
            name: "Clean rate",
            tip: "100% minus fixes for each word. I count cleanup and dictionary fixes, or estimate them from what changed. Snippets are left out. A word I missed can still score 100%.".into(),
            value: real(d.clean_rate_pct).map_or(NOTHING.into(), |x| format!("{x:.1}%")),
            small: "Words that needed no fix".into(),
            change: against(change(d.clean_rate_delta_pct, 0.05, ["better", "worse"], |x| format!("{x:.1} points"))),
            days: each(|d| (d.dictations > 0).then(|| d.clean_rate_pct.unwrap_or(100.0))),
            says: |v| format!("{v:.1}% needed no fix"),
        },
        Chart {
            name: "Snippets used",
            tip: "How often a snippet typed its text for you.".into(),
            value: format_u64_commas(d.window_snippet_uses.into()),
            small: {
                let added = if d.snippets_added_7d > 0 { format!(", {} new this week", d.snippets_added_7d) } else { String::new() };
                let on = rep.enabled_snippets_count;
                format!("In the last {} days. {} {} on{added}", d.window_days.max(1), plural(on as usize, "snippet"), if on == 1 { "is" } else { "are" })
            },
            change: against(change(Some(d.snippet_uses_delta as f32).filter(|by| *by != 0.0), 0.5, ["more", "fewer"], |x| format!("{x:.0}"))),
            days: each(|d| (d.snippet_uses > 0).then_some(d.snippet_uses as f32)),
            says: |v| plural(v.round() as usize, "use"),
        },
        Chart {
            name: "Wait after you stop",
            tip: "The average time from when you stop talking until the text is ready.".into(),
            value: real(d.avg_processing_secs).filter(|s| *s > 0.0).map_or(NOTHING.into(), |s| format!("{s:.1} seconds")),
            small: "Speech and cleanup together".into(),
            change: against(change(d.processing_secs_delta, 0.05, ["slower", "faster"], |x| format!("{x:.1} seconds"))),
            days: each(|d| (d.dictations > 0 && d.avg_processing_secs > 0.0).then_some(d.avg_processing_secs)),
            says: |v| format!("{v:.2} seconds"),
        },
        Chart {
            name: "Active days",
            tip: "Days with at least one dictation.".into(),
            value: plural(rep.active_days_in_window as usize, "day"),
            small: "Days you dictated".into(),
            change: None,
            days: each(|d| (d.dictations > 0).then_some(d.dictations as f32)),
            says: |v| plural(v.round() as usize, "dictation"),
        },
    ]
}

/// "12% more than", with the word for up or down. Too small a step is "about the same as".
fn change(by: Option<f32>, least: f32, [up, down]: [&str; 2], say: impl Fn(f32) -> String) -> Option<String> {
    let by = by.filter(|x| x.is_finite())?;
    Some(if by.abs() < least { "about the same as".into() } else { format!("{} {} than", say(by.abs()), if by > 0.0 { up } else { down }) })
}

/// Nothing comes before all time, so there it is about the last 30 days.
fn against(rep: &InsightsSnapshot, how: &str) -> String {
    let n = rep.deltas.window_days.max(1);
    if rep.active_window_days.is_none() {
        return format!("Last {n} days: {how} the {n} before");
    }
    let mut line = format!("{how} the {n} days before");
    line[..1].make_ascii_uppercase();
    line
}

fn long(mins: f64) -> String {
    let whole = if mins.is_finite() { mins.max(0.0).round() as u64 } else { 0 };
    match (whole / 60, whole % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{} h", format_u64_commas(h)),
        (h, m) => format!("{} h {m} min", format_u64_commas(h)),
    }
}

fn number(ui: &mut Ui, p: &Palette, name: &str, tip: &str, value: &str, small: &str) {
    ui.add(Label::new(RichText::new(name).font(semibold(15.0)).color(p.fg))).on_hover_text(tip);
    let size = if ui.available_width() >= 280.0 { 28.0 } else { 22.0 };
    ui.add(Label::new(RichText::new(value).font(semibold(size)).color(p.fg)).wrap());
    if !small.is_empty() {
        look::note(ui, p, small);
    }
}

fn notes(c: &Chart) -> String {
    [c.small.as_str(), c.change.as_deref().unwrap_or("")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n")
}

fn notes_tall(ui: &Ui, c: &Chart) -> f32 {
    ui.fonts(|f| f.layout(notes(c), FontId::proportional(14.0), Color32::PLACEHOLDER, ui.available_width()).size().y)
}

fn chart(ui: &mut Ui, p: &Palette, c: &Chart, tall: f32, days: &[DailyMetricPoint], state: &InsightsUiState, actions: &mut Vec<UiAction>) {
    number(ui, p, c.name, &c.tip, &c.value, "");
    let top = ui.cursor().top();
    look::note(ui, p, &notes(c));
    ui.add_space((top + tall + 3.0 - ui.cursor().top()).max(0.0));
    if days.is_empty() {
        return;
    }
    // A mouse can pick a day here. The keyboard has the same days in the map below.
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::CLICK);
    let step = rect.width() / days.len() as f32;
    let over = resp.hover_pos().map(|at| (((at.x - rect.left()) / step).max(0.0) as usize).min(days.len() - 1));
    let most = c.days.iter().flatten().fold(0.0_f32, |a, b| a.max(*b)).max(f32::EPSILON);
    let floor = rect.bottom() - 1.0;
    for (i, v) in c.days.iter().enumerate() {
        let x = rect.left() + (i as f32 + 0.5) * step;
        let half = (step - 2.0).clamp(1.5, 24.0) * 0.5;
        let tall = v.map_or(2.0, |v| (v / most * 54.0).clamp(4.0, 54.0));
        let color = if over == Some(i) { p.fg } else if v.is_some() { p.accent } else { p.surface2 };
        let bar = Rect::from_min_max(pos2(x - half, floor - tall), pos2(x + half, floor));
        ui.painter().rect_filled(bar, CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 }, color);
    }
    ui.painter().hline(rect.x_range(), floor, Stroke::new(1.0_f32, p.muted));
    let (ends, _) = ui.allocate_exact_size(vec2(rect.width(), 16.0), Sense::hover());
    for (at, align, day) in [(ends.left_top(), Align2::LEFT_TOP, &days[0]), (ends.right_top(), Align2::RIGHT_TOP, &days[days.len() - 1])] {
        ui.painter().text(at, align, look::friendly_time(&day.date), FontId::proportional(12.5), p.muted);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Image, true, format!("{} chart, {}", c.name, plural(days.len(), "day"))));
    let Some((day, v)) = over.map(|i| (&days[i], c.days[i])) else { return };
    let when = look::friendly_time(&day.date);
    match v {
        Some(v) => {
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("{when}: {}. Click to open that day in History.", (c.says)(v))).clicked() {
                let fixes_only = c.name == "Clean rate" && day.clean_rate_pct.is_some_and(|pct| pct < 100.0);
                actions.push(UiAction::InsightsDrillHistory { day: Some(day.date.clone()), category: state.category_filter, fixes_only, query: None });
            }
        }
        None => {
            resp.on_hover_text(format!("{when}: nothing"));
        }
    }
}

/// One line with a bar. `part` is how much of the longest one it is.
fn bar(ui: &mut Ui, p: &Palette, name: &str, part: f32, says: &str, on: Option<bool>) -> Response {
    let w = ui.available_width().min(640.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 30.0), if on.is_some() { Sense::click() } else { Sense::hover() });
    if on == Some(true) || (on.is_some() && resp.hovered()) {
        ui.painter().rect_filled(rect.expand2(vec2(6.0, 0.0)), CornerRadius::same(8), if on == Some(true) { p.surface } else { p.surface2 });
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(rect.expand2(vec2(6.0, 0.0)), CornerRadius::same(8), Stroke::new(2.0_f32, p.fg), StrokeKind::Inside);
    }
    let (left, right) = (150.0_f32.min(w * 0.34), 150.0_f32.min(w * 0.36));
    let line = |text: &str, font, room| look::fit(ui, text, font, p.fg, room);
    let (title, much) = (line(name, FontId::proportional(14.5), left - 10.0), line(says, semibold(13.5), right - 10.0));
    let y = rect.center().y;
    let long = (w - left - right) * part.clamp(0.0, 1.0);
    if part > 0.0 {
        let fill = Rect::from_min_size(pos2(rect.left() + left, y - 7.0), vec2(long.max(3.0), 14.0));
        ui.painter().rect_filled(fill, CornerRadius { nw: 0, sw: 0, ne: 4, se: 4 }, p.accent);
    }
    ui.painter().galley(pos2(rect.left(), y - title.size().y * 0.5), title, p.fg);
    ui.painter().galley(pos2(rect.right() - right + 10.0, y - much.size().y * 0.5), much, p.fg);
    let kind = if on.is_some() { egui::WidgetType::SelectableLabel } else { egui::WidgetType::Label };
    resp.widget_info(|| egui::WidgetInfo::selected(kind, true, on == Some(true), format!("{name}: {says}")));
    if on.is_some() { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

fn space_used(ui: &mut Ui, p: &Palette, rep: &InsightsSnapshot, actions: &mut Vec<UiAction>) {
    let s = &rep.model_storage;
    number(ui, p, "Space used by AI", "Speech and writing models on this PC, and what runs them.", &format_bytes_human(s.total_bytes), "On this PC, for every app");
    ui.add_space(GAP);
    let most = s.speech_bytes.max(s.local_ai_bytes).max(s.runtime_bytes).max(1) as f32;
    let writing = s.active_local_ai_label.as_deref().unwrap_or("None in use");
    for (name, bytes, tip) in [("Speech", s.speech_bytes, s.active_speech_label.as_str()), ("Writing", s.local_ai_bytes, writing), ("Engines", s.runtime_bytes, "What runs the models")] {
        bar(ui, p, name, bytes as f32 / most, &format_bytes_human(bytes), None).on_hover_text(tip);
    }
    ui.add_space(6.0);
    if look::button(ui, p, "Open Speech and AI", Kind::Plain, true, "Opens it in Settings").clicked() {
        actions.push(UiAction::GoSettingsSection(SettingsSection::VoiceAi));
    }
}

fn milestones(ui: &mut Ui, p: &Palette, profile: &VoiceProfile) {
    let m = &profile.milestone;
    look::part(ui, p, "Milestones");
    let so_far = format!("{}. {} words so far", m.tier_label, format_u64_commas(m.current_words));
    let left = m.next_milestone.saturating_sub(m.current_words);
    look::note(ui, p, &if m.completed_all { format!("{so_far}. You reached them all.") } else { format!("{so_far}, {} more to the next one.", format_u64_commas(left)) });
    ui.add_space(GAP);
    paint_milestone_bar(ui, p, m.current_words, m.progress);
}

fn weeks(ui: &mut Ui, p: &Palette, rep: &InsightsSnapshot, state: &mut InsightsUiState, actions: &mut Vec<UiAction>) {
    look::part(ui, p, "Last 16 weeks");
    let row = match rep.current_streak_days {
        0 => String::new(),
        1 => "You talked today or yesterday. ".into(),
        n => format!("{n} days in a row now. "),
    };
    let longest = if rep.longest_streak_days > 1 { format!("Your longest is {} days in a row. ", rep.longest_streak_days) } else { String::new() };
    let picked = state.selected_day.as_ref().and_then(|day| rep.heatmap_16w.iter().find(|c| c.date == *day));
    let end = match picked {
        Some(c) => format!("{}: {}, {}.", look::friendly_time(&c.date), plural(c.words as usize, "word"), plural(c.dictations as usize, "dictation")),
        None => "Pick a day to open it in History.".into(),
    };
    look::note(ui, p, &format!("{row}{longest}{end}"));
    ui.add_space(GAP);
    heatmap_grid(ui, p, rep, state, actions, 26.0);
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(RichText::new("Fewer").size(12.5).color(p.muted));
        for level in 0..=4 {
            let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(3), p.heatmap_color(level));
        }
        ui.label(RichText::new("More words").size(12.5).color(p.muted));
    });
}

fn places(ui: &mut Ui, p: &Palette, rep: &InsightsSnapshot, state: &InsightsUiState, actions: &mut Vec<UiAction>) {
    look::part(ui, p, "Where you talk");
    look::note(ui, p, &format!("In {}. Pick a kind to see only that.", plural(apps_used(rep) as usize, "app")));
    ui.add_space(6.0);
    let rows = usage_rows(rep);
    let most = rows.iter().map(|r| r.3).fold(1.0_f32, f32::max);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for (kind, words, times, share) in rows {
            let on = state.category_filter == Some(kind);
            let says = format!("{:.0}%, {}", share.clamp(0.0, 100.0), plural(words as usize, "word"));
            let resp = bar(ui, p, kind.label(), if words > 0 { share / most } else { 0.0 }, &says, Some(on));
            if resp.on_hover_text(plural(times as usize, "dictation")).clicked() {
                push_category_filter(actions, on, kind);
            }
        }
    });
}

// ---- Voice Profile ----

fn voice(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &InsightsUiState, actions: &mut Vec<UiAction>) {
    let (who, cache) = (view.voice_profile, view.voice_profile_cache);
    let top = ui.cursor().min;
    ui.add_space(6.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        let (r, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
        paint_archetype_emblem(ui.painter(), r, p, who.archetype);
        look::column(ui, ui.available_width(), 0.0, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            number(ui, p, "Your voice", "Picked from how you dictate, on this PC", who.archetype.label(), who.archetype.tagline());
            // When you talk most is said below.
            for why in who.evidence.iter().filter(|why| !why.contains(&who.peak_label)) {
                look::note(ui, p, why);
            }
        });
    });
    ui.add_space(24.0);

    let also = |all: &[(String, u32)], n: usize| {
        let more: Vec<_> = all.iter().skip(1).take(n).map(|(what, times)| format!("{what} ({times})")).collect();
        if more.is_empty() { String::new() } else { format!("Also {}", more.join(", ")) }
    };
    let times = |all: &[(String, u32)]| all.first().map_or(String::new(), |(_, n)| plural(*n as usize, "time"));
    let lines = |parts: [String; 2]| parts.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(". ");
    let first = |all: &[(String, u32)], none: &str| all.first().map_or(none.to_owned(), |(what, _)| what.clone());
    pairs(ui, 4, |ui, i, _| match i {
        0 => {
            let place = who.peak_app.as_deref().map_or(String::new(), |app| format!("Mostly in {app}"));
            number(ui, p, "Busiest time and place", "When and where you dictate most", if who.total_dictations == 0 { NOTHING } else { &who.peak_label }, &place);
        }
        1 => {
            number(ui, p, "Most used word", "Small words like \"the\" are not counted", &first(&who.most_used_words, NOTHING), &lines([times(&who.most_used_words), also(&who.most_used_words, 5)]));
            if let Some((word, _)) = who.most_used_words.first() {
                ui.add_space(6.0);
                if look::button(ui, p, "See uses", Kind::Plain, true, "Opens them in History").clicked() {
                    actions.push(UiAction::InsightsDrillHistory { day: None, category: None, fixes_only: false, query: Some(word.clone()) });
                }
            }
        }
        2 => {
            let small = if who.catchphrases.is_empty() { "Say a few more things and it shows up here".to_owned() } else { lines([times(&who.catchphrases), also(&who.catchphrases, 3)]) };
            let phrase = who.catchphrases.first().map_or(NOTHING.to_owned(), |(what, _)| format!("\"{what}\""));
            number(ui, p, "Catchphrase", "What you say most often, word for word", &phrase, &small);
        }
        _ => {
            let fixed = &who.most_corrected_words;
            let small = if fixed.is_empty() { "No fixes so far".to_owned() } else { lines([times(fixed), also(fixed, 4)]) };
            number(ui, p, "Most corrected word", "From cleanup and your saved words", &first(fixed, NOTHING), &small);
            ui.add_space(6.0);
            if look::button(ui, p, "Open Words", Kind::Plain, true, "").clicked() {
                actions.push(UiAction::GoDictionaryTab(DictionaryTab::Dictionary));
            }
        }
    });
    register_tour_anchor_rect(ui, view, "insights.voice", Rect::from_min_max(top, pos2(ui.max_rect().right(), ui.cursor().top())));

    look::part(ui, p, "Your week");
    let most = who.weekday_histogram.iter().copied().max().unwrap_or(0).max(1) as f32;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for (name, day) in [("Monday", 1), ("Tuesday", 2), ("Wednesday", 3), ("Thursday", 4), ("Friday", 5), ("Saturday", 6), ("Sunday", 0)] {
            let n = who.weekday_histogram[day];
            bar(ui, p, name, n as f32 / most, &plural(n as usize, "dictation"), None);
        }
    });

    look::part(ui, p, "In a few words");
    let ours = cache.archetype_id.is_empty() || cache.archetype_id == who.archetype.id();
    let words = Some(cache.narrative.trim()).filter(|t| !t.is_empty() && ours);
    match words {
        Some(words) => {
            look::reading(ui, p, "look-voice-summary", words, 16.0, 260.0);
            let old = cache.generated_unix > 0 && !cache.is_fresh_for(who, crate::storage::now_unix());
            let by = Some(cache.model_used.trim()).filter(|m| !m.is_empty()).map(|m| format!("Written on this PC with {m}.")).unwrap_or_default();
            let old = if old { "You talked more since then. Write it again to include that." } else { "" };
            let small = [by.as_str(), old].join(" ");
            if !small.trim().is_empty() {
                ui.add_space(4.0);
                look::note(ui, p, small.trim());
            }
        }
        None => {
            look::note(ui, p, "The AI on this PC can describe how you talk.");
        }
    }
    if let Some(problem) = &state.narrative_error {
        ui.add_space(6.0);
        look::wrong(ui, p, problem);
    }
    ui.add_space(10.0);
    if state.generating_narrative {
        if look::working(ui, p, "Writing your summary") {
            actions.push(UiAction::VoiceProfileCancelNarrative);
        }
    } else if look::button(ui, p, if words.is_some() { "Write it again" } else { "Write my summary" }, if words.is_some() { Kind::Plain } else { Kind::Main }, true, "").clicked() {
        actions.push(UiAction::VoiceProfileGenerateNarrative);
    }
}
