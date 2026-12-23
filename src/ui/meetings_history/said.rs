//! Everything you've said, as drawn for Command deck and the Line: one line of numbers, a search
//! with a few filters, and a plain list by day or by app. What is hard to need is behind More.
//!
//! Only the arrangement lives here. What matches, how it is grouped and what each button does is
//! the same code Original uses.
use super::*;
use crate::app::Page;
use crate::app_tone::TonePreset;
use crate::ui::{
    look_pages::{self as look, boxed, buttons, plural, Kind, GAP},
    DictionaryTab, FeatureWindow, InsightsTab,
};

type Group<'a> = (String, Vec<(usize, &'a HistoryEntry)>);

pub(super) fn render(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut HistoryUiState, actions: &mut Vec<UiAction>) {
    ui.spacing_mut().item_spacing.y = 0.0;
    look::room_tabs(ui, p, view, crate::app::room_tabs(Page::Insights, InsightsTab::History, DictionaryTab::Dictionary, false), actions);
    if look::head(ui, p, "Everything you've said", "History", &[("Options", "History options (Ctrl+,)", Kind::Plain, true)])[0].clicked() {
        look::toggle_options(view, FeatureWindow::Insights, actions);
    }
    ui.add_space(4.0);
    numbers(ui, p, view);
    ui.add_space(14.0);

    let before = (state.grouping, state.app_filter.clone());
    let tools = ui.scope(|ui| find(ui, p, view, state));
    view.tour_registry.track("insights.history", &tools.response);
    if state.grouping != before.0 {
        state.selected_group = None;
        state.jump_target = None;
    }
    if state.display_limit == 0 || state.filter != state.last_filter || (state.grouping, state.app_filter.clone()) != before {
        state.display_limit = HISTORY_PAGE_SIZE;
        state.last_filter = state.filter.clone();
    }

    let matched = matched_history(view.history, state, state.app_filter.as_deref());
    let groups = group_entries(&matched, state.grouping);
    narrow(ui, p, view, state, &groups, matched.len());
    if view.history.is_empty() {
        look::note(ui, p, &format!("Nothing yet. Hold {} and say something. What you say is saved here, only on this PC.", view.hotkey_display));
    } else if matched.is_empty() {
        look::note(ui, p, "Nothing matches. Try fewer words, or clear the filters.");
        ui.add_space(10.0);
        if look::button(ui, p, "Clear the search and filters", Kind::Plain, true, "").clicked() {
            state.filter.clear();
            state.clear_drill();
        }
    } else {
        list(ui, p, view, state, &groups, matched.len(), actions);
    }
    clear(ui, p, view, state, actions);
    ui.add_space(18.0);
}

/// Today and this week in one line. How fast you talk is one hover away, and in Insights.
fn numbers(ui: &mut Ui, p: &Palette, view: &UiView<'_>) {
    let s = view.history_stats;
    let week = format!("This week: {} words in {}, {:.0} min.", format_count(s.words_week), plural(s.week_count, "dictation"), s.minutes_week);
    let line = look::note(ui, p, &format!("Today: {}. {week}", plural(s.today, "dictation")));
    let mut more = Vec::new();
    more.extend((s.wpm > 0).then(|| format!("You talk at {} words a minute.", s.wpm)));
    more.extend((s.latency > 0.0).then(|| format!("Your words are ready in {:.1} seconds on average.", s.latency)));
    if !more.is_empty() {
        line.on_hover_text(more.join("\n"));
    }
}

fn find(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut HistoryUiState) {
    let w = ui.available_width();
    let slim = w < 620.0;
    let half = ((w - GAP) * 0.5 - 1.0).min(170.0);
    buttons(ui, |ui| {
        let clear = if state.filter.is_empty() { 0.0 } else { look::SYMBOL + GAP };
        let room = if slim { w } else { w - (half + GAP) * 2.0 } - clear;
        look::field(ui, p, Id::new(HISTORY_SEARCH_ID), &mut state.filter, "Search your words (Ctrl+F)", "Search your words", room - 2.0);
        if clear > 0.0 && look::symbol(ui, p, Icon::Close, "Clear the search", None, true).clicked() {
            state.filter.clear();
        }
        if !slim {
            app_shown(ui, p, view, state, half);
            grouped(ui, p, state, half);
        }
    });
    if slim {
        ui.add_space(GAP);
        buttons(ui, |ui| {
            app_shown(ui, p, view, state, half);
            grouped(ui, p, state, half);
        });
    }
}

/// Every app you talked in, by name.
fn app_shown(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut HistoryUiState, width: f32) {
    let now = state.app_filter.clone().unwrap_or_else(|| "All apps".to_owned());
    look::pick(ui, p, "look-history-app", "App", &now, width, |ui| {
        if ui.selectable_label(state.app_filter.is_none(), "All apps").clicked() {
            state.app_filter = None;
        }
        let apps: std::collections::BTreeMap<String, &str> =
            view.history.iter().map(|e| e.app_name.trim()).filter(|a| !a.is_empty()).map(|a| (a.to_lowercase(), a)).collect();
        for app in apps.into_values() {
            let on = state.app_filter.as_deref().is_some_and(|now| now.eq_ignore_ascii_case(app));
            if ui.selectable_label(on, app).clicked() {
                state.app_filter = Some(app.to_owned());
            }
        }
    });
}

fn grouped(ui: &mut Ui, p: &Palette, state: &mut HistoryUiState, width: f32) {
    let says = |by| if by == HistoryGrouping::App { "By app" } else { "By day" };
    look::pick(ui, p, "look-history-group", "Group", says(state.grouping), width, |ui| {
        for by in [HistoryGrouping::Day, HistoryGrouping::App] {
            if ui.selectable_label(state.grouping == by, says(by)).clicked() {
                state.grouping = by;
            }
        }
    });
}

fn named(state: &HistoryUiState, key: &str) -> String {
    if state.grouping == HistoryGrouping::App { key.to_owned() } else { look::friendly_time(key) }
}

/// How many entries come before each group.
fn starts<'a>(groups: &'a [Group<'a>]) -> impl Iterator<Item = usize> + 'a {
    groups.iter().scan(0, |n, g| Some(std::mem::replace(n, *n + g.1.len())))
}

/// The rest of the filters, a way to a day or an app, and how many there are.
fn narrow(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut HistoryUiState, groups: &[Group<'_>], total: usize) {
    if view.history.is_empty() {
        ui.add_space(12.0);
        return;
    }
    ui.add_space(GAP);
    let mut jump = None;
    buttons(ui, |ui| {
        if look::choice(ui, p, "Only ones I fixed", state.fixes_only, "Where I corrected a word, a number or a name").clicked() {
            state.fixes_only = !state.fixes_only;
            state.display_limit = HISTORY_PAGE_SIZE;
        }
        // What you clicked in Insights to get here.
        let mut from = Vec::new();
        from.extend(state.day_filter.as_deref().map(look::friendly_time));
        from.extend(state.category_filter.map(|c| c.short_label().to_owned()));
        if !from.is_empty() {
            ui.label(RichText::new(from.join(", ")).font(look::semibold(14.5)).color(p.fg));
        }
        if (state.has_drill() || state.app_filter.is_some()) && look::button(ui, p, "Clear filters", Kind::Plain, true, "").clicked() {
            state.clear_drill();
            state.display_limit = HISTORY_PAGE_SIZE;
        }
        if groups.len() > 1 {
            look::pick(ui, p, "look-history-jump", "Jump to", "Jump to", 130.0, |ui| {
                for ((key, entries), start) in groups.iter().zip(starts(groups)) {
                    if ui.selectable_label(false, format!("{} ({})", named(state, key), format_count(entries.len()))).clicked() {
                        jump = Some((key, start, entries.len()));
                    }
                }
            });
        }
        let (shown, stored) = (total.min(state.display_limit), view.history.len());
        if total > 0 {
            look::note(ui, p, &match (shown > 0 && shown < total, total < stored) {
                (true, _) => format!("{} of {}", format_count(shown), plural(total, "dictation")),
                (_, true) => format!("{} of {}", format_count(total), plural(stored, "dictation")),
                _ => plural(total, "dictation"),
            });
        }
    });
    if let Some((key, start, count)) = jump {
        jump_to(ui, state, key, start, count);
    }
    if total == 0 {
        ui.add_space(12.0);
    }
}

// ---- The list ----

fn list(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut HistoryUiState, groups: &[Group<'_>], total: usize, actions: &mut Vec<UiAction>) {
    let icons = history_icons(view, state);
    let by_app = state.grouping == HistoryGrouping::App;
    let shown = total.min(state.display_limit);
    for ((key, entries), start) in groups.iter().zip(starts(groups)) {
        if start >= state.display_limit {
            break;
        }
        let open = !state.collapsed_groups.contains(key);
        ui.add_space(18.0);
        let head = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            let tall = widgets::disclosure_btn(ui, p, &named(state, key), open, 17.0, true, p.fg);
            if by_app && key != "Unknown app" {
                widgets::app_icon(ui, p, key, icons.get(&key.to_ascii_lowercase()).map(String::as_str), 18.0);
            }
            look::note(ui, p, &format_count(entries.len()));
            tall.on_hover_text(if open { "Hide these" } else { "Show these" }).clicked()
        });
        if head.inner {
            if open { state.collapsed_groups.insert(key.clone()) } else { state.collapsed_groups.remove(key) };
        }
        if state.jump_target.as_ref() == Some(key) {
            head.response.scroll_to_me(Some(Align::TOP));
            state.jump_frames = state.jump_frames.saturating_sub(1);
            if state.jump_frames == 0 {
                state.jump_target = None;
            } else {
                ui.ctx().request_repaint();
            }
        }
        if open {
            for (i, &(at, entry)) in entries.iter().take(state.display_limit - start).enumerate() {
                ui.push_id(("look-said", at), |ui| one(ui, p, view, state, entry, at, i == 0, by_app, &icons, actions));
            }
        }
    }

    let left = total - shown;
    if left > 0 {
        ui.add_space(16.0);
        buttons(ui, |ui| {
            if look::button(ui, p, "Show more", Kind::Plain, true, &format!("{} left", format_count(left))).clicked() {
                state.display_limit = shown + HISTORY_PAGE_SIZE;
            }
            if left > HISTORY_PAGE_SIZE && look::button(ui, p, "Show 500 more", Kind::Plain, true, "").clicked() {
                state.display_limit = shown + HISTORY_PAGE_SIZE * 5;
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn one(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut HistoryUiState,
    entry: &HistoryEntry,
    at: usize,
    first: bool,
    by_app: bool,
    icons: &std::collections::HashMap<String, String>,
    actions: &mut Vec<UiAction>,
) {
    let (text, app, outcome) = (entry.text(), entry.app_name.trim(), entry.outcome.trim());
    let open = state.open_ids.contains(&at);
    let check = widgets::needs_delivery_check(outcome);
    if !first {
        ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0_f32, p.line_soft()));
    }
    ui.add_space(11.0);
    let mut small = vec![if by_app { look::friendly_time(&entry.when) } else { extract_time_hhmm(&entry.when).to_owned() }];
    small.extend((entry.seconds > 0.0).then(|| format!("{:.1} s", entry.seconds)));
    // A paste that worked is what you expect, so only the rest is said here.
    small.extend((!outcome.is_empty() && !check && !outcome.eq_ignore_ascii_case("paste confirmed")).then(|| outcome.to_owned()));
    small.retain(|s| !s.is_empty());
    let words = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        let long = !open && text.chars().count() > LONG_ENTRY_CHAR_LIMIT;
        let short: String = if long { text.chars().take(LONG_ENTRY_PREVIEW_CHARS).chain(['…']).collect() } else { String::new() };
        ui.add(Label::new(RichText::new(if long { &short } else { text }).size(15.0).color(p.fg)).wrap().selectable(true));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 2.0);
            ui.spacing_mut().interact_size.y = 18.0;
            if !by_app && !app.is_empty() {
                let icon = icons.get(&app.to_ascii_lowercase()).map(String::as_str).or(entry.app_icon.as_deref().filter(|s| !s.is_empty()));
                widgets::app_icon(ui, p, app, icon, 16.0);
                ui.label(RichText::new(app).size(13.5).color(p.muted));
            }
            ui.label(RichText::new(small.join(" · ")).size(13.5).color(p.muted));
        });
        if check {
            let ink = Palette::ensure_text_aa(p.amber, p.bg, p.fg);
            ui.add(Label::new(RichText::new(format!("Paste not confirmed. {}", widgets::CHECK_THE_APP)).size(13.5).color(ink)).wrap());
        }
    };
    let said = history_button_a11y_label("", text);
    let more = if open { "Less" } else { "More" };
    let keys = look::row_width(ui, &["Copy", more]);
    look::beside(ui, keys, 214.0, words, |ui| {
        if look::named_button(ui, p, "Copy", &format!("Copy{said}"), Kind::Plain, !text.is_empty(), "").clicked() {
            actions.push(UiAction::CopyText(crate::file_import::history_copy(entry, text), "Copied"));
        }
        let tip = if open { "" } else { "The whole text, what I heard, and how to write for this app" };
        if look::named_button(ui, p, more, &format!("{more}{said}"), Kind::Plain, true, tip).clicked() {
            if open { state.open_ids.remove(&at) } else { state.open_ids.insert(at) };
        }
    });
    ui.add_space(11.0);
    if open {
        details(ui, p, view, entry, at, actions);
        ui.add_space(12.0);
    }
}

/// What More shows under an entry.
fn details(ui: &mut Ui, p: &Palette, view: &UiView<'_>, entry: &HistoryEntry, at: usize, actions: &mut Vec<UiAction>) {
    let (text, app, raw) = (entry.text(), entry.app_name.trim(), entry.raw.as_str());
    let differs = !raw.trim().is_empty() && raw != text;
    boxed(ui, p, |ui| {
        if differs {
            ui.label(RichText::new("What I heard").font(look::semibold(14.5)).color(p.fg));
            ui.add_space(4.0);
            ui.add(Label::new(RichText::new(raw).size(14.5).color(p.fg)).wrap().selectable(true));
            ui.add_space(12.0);
        }
        buttons(ui, |ui| {
            if differs && look::button(ui, p, "Copy original", Kind::Plain, true, "").clicked() {
                actions.push(UiAction::CopyText(crate::file_import::history_copy(entry, raw), "Copied original"));
            }
            if !view.settings.dictation_only {
                let ready = !text.is_empty() && !view.transform_run.running;
                let tip = if view.transform_run.running { "A rewrite is still running" } else { "Edits a copy in Rewrite. Your last draft stays in Kept." };
                if look::button(ui, p, "Edit in Write", Kind::Plain, ready, tip).clicked() {
                    actions.push(UiAction::SendRecentToWriting(crate::file_import::history_copy(entry, text)));
                }
            }
            if look::button(ui, p, "Report a problem", Kind::Plain, true, "The report opens first, so you can check it").clicked() {
                actions.push(UiAction::OpenProblemReportForHistory(at));
            }
        });
        if !app.is_empty() {
            ui.add_space(12.0);
            tone(ui, p, view, app, at, actions);
        }
    });
}

/// How the next ones in this app should sound.
fn tone(ui: &mut Ui, p: &Palette, view: &UiView<'_>, app: &str, at: usize, actions: &mut Vec<UiAction>) {
    let rule = view.settings.app_tone_rules.iter().position(|r| crate::app_tone::same_app_rule(&r.app, app));
    let now = rule.map(|i| view.settings.app_tone_rules[i].tone);
    let says = |tone: Option<TonePreset>| tone.map_or("Auto", |t| t.ui_label());
    look::field_name(ui, p, &format!("From now on in {app}"), "");
    buttons(ui, |ui| {
        look::pick(ui, p, ("look-said-tone", at), "Tone", says(now), 160.0, |ui| {
            if ui.selectable_label(now.is_none(), "Auto").clicked() {
                actions.extend(rule.map(UiAction::DeleteAppToneRule));
            }
            for preset in [TonePreset::Casual, TonePreset::Polished, TonePreset::Technical, TonePreset::Default] {
                if ui.selectable_label(now == Some(preset), preset.ui_label()).clicked() && now != Some(preset) {
                    actions.push(UiAction::AddAppToneRule { app: app.to_owned(), tone: preset, source: crate::ui::ToneRuleSource::History });
                }
            }
        });
        if !view.settings.dictation_only && look::button(ui, p, "Tones for all apps", Kind::Plain, true, "").clicked() {
            actions.push(UiAction::OpenFeatureOptions { window: FeatureWindow::Insights, home_tab: None, highlight: Some("insights.history") });
        }
    });
    ui.add_space(4.0);
    let all_sites = if crate::app_tone::is_browser_app(app) { " It counts for every site you open in it." } else { "" };
    look::note(ui, p, &format!("Works when AI cleanup is on. What you already said stays as it is.{all_sites}"));
}

fn clear(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut HistoryUiState, actions: &mut Vec<UiAction>) {
    let total = view.history.len();
    if total == 0 {
        state.confirm_clear = false;
        return;
    }
    let idle = view.snap.phase == crate::engine::Phase::Idle && view.stacked_in_flight == 0 && !view.file_import.active;
    state.confirm_clear &= idle;
    look::part(ui, p, "Saved on this PC");
    if !state.confirm_clear {
        let tip = if idle { "" } else { "Wait until I'm done with what you're saying" };
        let keys = look::row_width(ui, &["Clear history"]);
        look::item(ui, p, true, &plural(total, "dictation"), "", keys, |ui| {
            state.confirm_clear = look::button(ui, p, "Clear history", Kind::Plain, idle, tip).clicked();
        });
        return;
    }
    boxed(ui, p, |ui| {
        look::wrong(ui, p, "Clear all history?");
        ui.add_space(4.0);
        look::text(ui, p, &format!("This removes {} and your Voice Profile for good. You can't undo it. Notes, tasks and calls stay.", plural(total, "dictation")));
        ui.add_space(12.0);
        buttons(ui, |ui| {
            if look::button(ui, p, "Clear it for good", Kind::Plain, true, "").clicked() {
                state.confirm_clear = false;
                actions.push(UiAction::ClearHistory);
            }
            if look::button(ui, p, "Keep my history", Kind::Plain, true, "").clicked() {
                state.confirm_clear = false;
            }
        });
    });
}
