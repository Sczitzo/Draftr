//! Style as drawn for Command deck and the Line: a page of its own. What a control does, and the
//! example it shows, are Original's; only the way they are arranged is different.
use super::*;
use crate::app::Page;
use crate::ui::look_pages::{self as look, buttons, semibold, Kind, GAP, TALL};
use crate::ui::InsightsTab;
use eframe::egui::{pos2, Align2, Rect, Response};

const SAMPLE: &str = "I'll send the notes after lunch. Please take a look when you have time.";

pub(crate) fn render(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut StyleUiState, actions: &mut Vec<UiAction>) {
    let top = ui.cursor().min;
    let tabs = crate::app::room_tabs(Page::Style, InsightsTab::Overview, DictionaryTab::Dictionary, view.settings.dictation_only);
    look::room_tabs(ui, p, view, tabs, actions);
    look::head(ui, p, "Make me sound like you", "Writing preferences", &[]);
    ui.add_space(12.0);
    undo(ui, p, view, state, actions);
    buttons(ui, |ui| {
        for kind in StyleCategory::ALL {
            let used = format!("For {}", style_category_example_apps(kind).join(", "));
            if look::named_choice(ui, p, kind.short_label(), kind.label(), state.selected_category == kind, &used).clicked() && state.select_category(kind) {
                actions.push(UiAction::CancelToneComparison);
            }
        }
    });
    let kind = state.selected_category;
    tone(ui, p, view, state, kind, actions);
    let seen = Rect::from_min_max(top, pos2(ui.max_rect().right(), ui.cursor().top()));
    for spot in ["style.cards", "settings.dictation_tone"] {
        view.tour_registry.register(spot, seen);
    }
    view.tour_registry.track_rect("settings.writing_preferences", ui, seen);
    fine_tune(ui, p, view, state, kind, actions);
    all_five(ui, p, view, state, kind, actions);
    samples(ui, p, view, state, kind, actions);
    apps(ui, p, view, state, actions);
}

/// "in work messages"
fn place(kind: StyleCategory) -> &'static str {
    match kind {
        StyleCategory::PersonalMessages => "in personal messages",
        StyleCategory::WorkMessages => "in work messages",
        StyleCategory::Email => "in email",
        StyleCategory::CodeAndTechnical => "in code and technical writing",
        StyleCategory::Other => "everywhere else",
    }
}

/// What was just taken away, with a way to get it back.
fn undo(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut StyleUiState, actions: &mut Vec<UiAction>) {
    let Some(back) = &state.removed else { return };
    let said = match back {
        // It is only gone once it was saved that way.
        UiAction::StyleAddSample { category, text } if !view.style_profile.samples_for(*category).iter().any(|s| s.text == *text) => "Removed that sample".to_owned(),
        UiAction::AddAppToneRule { app, .. } if !view.settings.app_tone_rules.iter().any(|r| r.app == *app) => format!("Removed {app}"),
        _ => return,
    };
    match look::undo_bar(ui, p, &said) {
        Some(true) => actions.extend(state.removed.take()),
        Some(false) => state.removed = None,
        None => {}
    }
}

fn custom(cfg: &CategoryStyleConfig) -> bool {
    (cfg.lowercase_start, cfg.drop_trailing_period, cfg.keep_contractions) != level_preset(cfg.level)
}

/// The five tones, and the example in the one you picked or point at.
fn tone(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut StyleUiState, kind: StyleCategory, actions: &mut Vec<UiAction>) {
    let cfg = view.style_profile.config_for(kind);
    look::part(ui, p, &format!("How should I sound {}?", place(kind)));
    let used = style_category_example_apps(kind).join(", ");
    look::note(ui, p, &if kind == StyleCategory::Other { format!("{used} and any app not named elsewhere.") } else { format!("{used} and apps like them.") });
    ui.add_space(GAP);

    let mut trying = None;
    let mut one = |level: StyleLevel, resp: Response| {
        let tip = if level == cfg.level && custom(&cfg) { "Click again to undo your fine-tuning" } else { level.instruction() };
        if resp.hovered() || resp.has_focus() {
            trying = Some(level);
        }
        if resp.on_hover_text(tip).clicked() && (level != cfg.level || custom(&cfg)) {
            actions.push(UiAction::StyleSetLevel { category: kind, level });
        }
    };
    let most = StyleLevel::ALL.map(|l| look::row_width(ui, &[l.label()])).into_iter().fold(0.0, f32::max);
    let w = ui.available_width().min(640.0);
    if most * 5.0 <= w {
        // One joined row, like a dial.
        let (row, _) = ui.allocate_exact_size(vec2(w, TALL + 8.0), Sense::hover());
        ui.painter().rect_filled(row, CornerRadius::same(10), look::quiet(ui, p));
        for (i, level) in StyleLevel::ALL.into_iter().enumerate() {
            let cell = Rect::from_min_size(row.min + vec2(i as f32 * w / 5.0, 0.0), vec2(w / 5.0, row.height()));
            let resp = ui.interact(cell, ui.id().with(("look-tone", kind, level)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let on = level == cfg.level;
            if on || resp.hovered() {
                ui.painter().rect_filled(cell, CornerRadius::same(10), if on { p.accent } else { p.surface2 });
            }
            if resp.has_focus() {
                ui.painter().rect_stroke(cell.shrink(2.0), CornerRadius::same(8), Stroke::new(2.0_f32, if on { p.accent_fg } else { p.fg }), StrokeKind::Inside);
            }
            ui.painter().text(cell.center(), Align2::CENTER_CENTER, level.label(), semibold(15.0), if on { p.accent_fg } else { p.fg });
            resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, level.label()));
            one(level, resp);
        }
    } else {
        buttons(ui, |ui| {
            for level in StyleLevel::ALL {
                let resp = look::choice(ui, p, level.label(), level == cfg.level, "");
                one(level, resp);
            }
        });
    }
    ui.add_space(16.0);

    let own = state.preview_input.trim();
    let input = if own.is_empty() { default_style_preview_input(kind) } else { own };
    let say = |level: StyleLevel| {
        let mut cfg = cfg.clone();
        if level != cfg.level {
            (cfg.lowercase_start, cfg.drop_trailing_period, cfg.keep_contractions) = level_preset(level);
            cfg.level = level;
        }
        if view.settings.cleanup {
            cfg.auto_cleanup = AutoCleanupLevel::Light;
        }
        apply_deterministic_style_with_vocab(input, &cfg, &view.settings.vocab, true, crate::formatting::um_is_a_word(input, &view.settings.speech_language))
    };
    let trying = trying.filter(|l| *l != cfg.level);
    let output = say(trying.unwrap_or(cfg.level));
    let diff = compute_proof_diff(input, &output);
    let font = semibold(if ui.available_width() < 520.0 { 20.0 } else { 26.0 });
    // As tall as the longest of the five, so nothing jumps when you point at another one.
    let tall = StyleLevel::ALL.map(|l| ui.fonts(|f| f.layout(say(l), font.clone(), p.fg, ui.available_width()).size().y)).into_iter().fold(0.0, f32::max);
    let from = ui.cursor().top();
    let plain = egui::TextFormat::simple(font, p.fg);
    let mut job = egui::text::LayoutJob::default();
    if diff.words.is_empty() {
        job.append(&output, 0.0, plain);
    } else {
        for (i, (word, changed)) in diff.words.iter().enumerate() {
            if i > 0 {
                job.append(" ", 0.0, plain.clone());
            }
            let background = if *changed { p.proof_highlight_fill() } else { Color32::TRANSPARENT };
            job.append(word, 0.0, egui::TextFormat { background, ..plain.clone() });
        }
    }
    ui.add(Label::new(job).wrap());
    ui.add_space((from + tall - ui.cursor().top()).max(0.0) + 6.0);
    look::note(ui, p, &format!("You said: {input}"));
    let small = match trying {
        Some(level) => format!("Click to use {}.", level.label()),
        None if diff.pairs.is_empty() => "Nothing changes in this tone.".into(),
        None => {
            let pairs: Vec<_> = diff.pairs.iter().map(|(a, b)| format!("{a} → {b}")).collect();
            let more = if diff.extra_count > 0 { format!(" and {} more", diff.extra_count) } else { String::new() };
            format!("I changed: {}{more}", pairs.join(" · "))
        }
    };
    look::note(ui, p, &small);
    if view.settings.cleanup {
        look::note(ui, p, "AI cleanup is on, so when you dictate the AI also rewords it.");
    }
}

fn fine_tune(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut StyleUiState, kind: StyleCategory, actions: &mut Vec<UiAction>) {
    let cfg = view.style_profile.config_for(kind);
    ui.add_space(14.0);
    buttons(ui, |ui| {
        if look::button(ui, p, if state.fine_tune_open { "Hide fine-tuning" } else { "Fine-tune" }, Kind::Plain, true, "Capitals, the last period, short forms and filler words").clicked() {
            state.fine_tune_open = !state.fine_tune_open;
        }
        if look::button(ui, p, "Change the example", Kind::Plain, true, "Try a sentence of your own").clicked() {
            state.preview_edit_open = !state.preview_edit_open;
        }
        if custom(&cfg) && look::button(ui, p, "Undo fine-tuning", Kind::Plain, true, &format!("Back to plain {}", cfg.level.label())).clicked() {
            actions.push(UiAction::StyleSetLevel { category: kind, level: cfg.level });
        }
    });
    if state.preview_edit_open {
        ui.add_space(GAP);
        buttons(ui, |ui| {
            let mine = !state.preview_input.trim().is_empty();
            let w = ui.available_width();
            let rest = if mine { look::row_width(ui, &["Reset"]) + GAP } else { 0.0 };
            look::field(ui, p, Id::new("look-style-example"), &mut state.preview_input, "Example sentence", "Type a sentence of your own", w - rest);
            state.preview_input = state.preview_input.chars().take(240).collect();
            if mine && look::button(ui, p, "Reset", Kind::Plain, true, "Use my example again").clicked() {
                state.preview_input.clear();
            }
        });
    }
    if !state.fine_tune_open {
        return;
    }
    ui.add_space(10.0);
    let (lazy, loud) = (cfg.level == StyleLevel::VeryCasual, cfg.level == StyleLevel::Excited);
    let (mut lower, mut drop, mut keep) = (lazy || cfg.lowercase_start, lazy || (!loud && cfg.drop_trailing_period), cfg.keep_contractions);
    let row = |ui: &mut Ui, on: &mut bool, name: &str, small: &str, open: bool| {
        let changed = ui.add_enabled_ui(open, |ui| look::switch(ui, p, name, small, on)).inner;
        ui.add_space(12.0);
        changed && open
    };
    let mut changed = row(ui, &mut lower, "Start with a small letter", if lazy { "Very casual always does this" } else { "\"sounds good\" instead of \"Sounds good\"" }, !lazy);
    changed |= row(ui, &mut drop, "Drop the last period", if lazy { "Very casual always does this" } else if loud { "Excited ends with ! instead" } else { "On short messages of one line" }, !lazy && !loud);
    changed |= row(ui, &mut keep, "Keep short forms", "I'll, can't, we're", true);
    if changed {
        actions.push(UiAction::StyleSetFlags { category: kind, lowercase_start: lower, drop_trailing_period: drop, keep_contractions: keep });
    }
    let ai = view.settings.cleanup;
    let mut fillers = ai || cfg.auto_cleanup != AutoCleanupLevel::None;
    if row(ui, &mut fillers, "Take out filler words", if ai { "AI cleanup already does this" } else { "um, uh" }, !ai) {
        actions.push(UiAction::StyleSetAutoCleanup { category: kind, level: if fillers { AutoCleanupLevel::Light } else { AutoCleanupLevel::None } });
    }
}

/// One sentence written by the AI in every tone.
fn all_five(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut StyleUiState, kind: StyleCategory, actions: &mut Vec<UiAction>) {
    look::part(ui, p, "Hear all five");
    let limit = crate::engine::TONE_COMPARISON_MAX_CHARS;
    let five = &mut state.tone_comparison;
    let long = five.source.trim().chars().count() > limit;
    let mut close = false;
    buttons(ui, |ui| {
        let w = ui.available_width();
        let rest = look::row_width(ui, &["Show all five"]) + GAP;
        let wide = if w >= rest + 220.0 && !five.running { w - rest } else { w };
        if look::field(ui, p, Id::new(TONE_COMPARISON_INPUT_ID), &mut five.source, "Sentence to compare", "Your own sentence, or leave empty", wide).changed() {
            close = true;
        }
        if !five.running && look::button(ui, p, "Show all five", Kind::Plain, !long, "The AI writes it in all five tones").clicked() {
            if five.source.trim().is_empty() {
                let own = state.preview_input.trim();
                five.source = if own.is_empty() { SAMPLE } else { own }.to_owned();
            }
            actions.push(UiAction::StartToneComparison { source: five.source.trim().to_owned() });
        }
    });
    if five.running {
        ui.add_space(GAP);
        close |= look::working(ui, p, "Writing five versions");
    }
    ui.add_space(6.0);
    let ai = crate::ui::settings::resolve_active_ai_summary(view);
    let small = match &five.status {
        _ if long => format!("Keep it to {limit} letters or fewer."),
        Some(status) => status.clone(),
        None if ai.status_label.contains(ai.backend_tag) => format!("{}, {}", ai.model_label, ai.status_label),
        None => format!("{} · {} · {}", ai.model_label, ai.backend_tag, ai.status_label),
    };
    look::note(ui, p, &small);
    if !view.settings.cleanup {
        look::note(ui, p, "AI cleanup is off, so only Dictate, Clean & Paste writes like this.");
    }
    let some = five.rows.iter().any(Option::is_some);
    if some || five.running {
        let level_now = view.style_profile.config_for(kind).level;
        let keys = look::row_width(ui, &["Use this"]);
        for (i, level) in StyleLevel::ALL.into_iter().enumerate() {
            let name = level.label();
            let (text, small) = match &five.rows[i] {
                Some(Ok(done)) => (done.text.as_str(), done.warning.as_ref().map_or(name.to_owned(), |w| format!("{name}. {w}"))),
                Some(Err(problem)) => ("I couldn't write this one", format!("{name}. {problem}")),
                None if five.running => ("Waiting", name.to_owned()),
                None => continue,
            };
            look::item(ui, p, i == 0, text, &small, keys, |ui| {
                let on = level == level_now;
                if look::named_button(ui, p, if on { "In use" } else { "Use this" }, &format!("Use {name}"), Kind::Plain, !on, "").clicked() {
                    actions.push(UiAction::StyleSetLevel { category: kind, level });
                }
            });
        }
    }
    if some && !five.running && look::named_button(ui, p, "Close", "Close the five versions", Kind::Plain, true, "").clicked() {
        close = true;
    }
    if close {
        five.clear_results();
        actions.push(UiAction::CancelToneComparison);
    }
}

fn samples(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut StyleUiState, kind: StyleCategory, actions: &mut Vec<UiAction>) {
    let saved = view.style_profile.samples_for(kind);
    look::part(ui, p, "Samples of your writing");
    look::note(ui, p, &format!("I copy how these sound {}, never what they say. {} of {MAX_SAMPLES_PER_CATEGORY}.", place(kind), saved.len()));
    let remove = look::row_width(ui, &["Remove"]);
    for (i, sample) in saved.iter().enumerate() {
        ui.push_id(("look-sample", sample.id), |ui| {
            look::item(ui, p, i == 0, &sample.text, "", remove, |ui| {
                if look::named_button(ui, p, "Remove", "Remove this sample", Kind::Plain, true, "").clicked() {
                    state.removed = Some(UiAction::StyleAddSample { category: kind, text: sample.text.clone() });
                    actions.push(UiAction::StyleRemoveSample(sample.id));
                }
            });
        });
    }
    ui.add_space(GAP);
    if saved.len() >= MAX_SAMPLES_PER_CATEGORY {
        look::note(ui, p, "Remove one to add another.");
    } else {
        look::lines(ui, p, Id::new(STYLE_SAMPLE_ID), &mut state.new_sample_text, "Writing sample", "Paste something you wrote", 2);
        ui.add_space(GAP);
        buttons(ui, |ui| {
            let long = state.new_sample_text.chars().count();
            let fits = long <= MAX_SAMPLE_CHARS;
            if look::named_button(ui, p, "Add", "Add this sample", Kind::Plain, fits && !state.new_sample_text.trim().is_empty(), "").clicked() {
                actions.push(UiAction::StyleAddSample { category: kind, text: state.new_sample_text.clone() });
            }
            // Original's box for pasting is always open here, so this remembers the list instead.
            if look::button(ui, p, if state.paste_open { "Close History" } else { "Pick from History" }, Kind::Plain, true, "").clicked() {
                state.paste_open = !state.paste_open;
            }
            if !fits {
                look::wrong(ui, p, &format!("{long} of {MAX_SAMPLE_CHARS} letters. Make it shorter."));
            } else if long > 0 {
                look::note(ui, p, &format!("{long} of {MAX_SAMPLE_CHARS} letters"));
            }
        });
        if state.paste_open {
            let said = importable_history_samples(view, kind, &saved, 5);
            if said.is_empty() {
                ui.add_space(6.0);
                look::note(ui, p, "Nothing you dictated lately fits here.");
            }
            let keys = look::row_width(ui, &["Add"]);
            for (i, text) in said.into_iter().enumerate() {
                look::item(ui, p, i == 0, &text, "", keys, |ui| {
                    if look::named_button(ui, p, "Add", &format!("Add: {text}"), Kind::Plain, true, "").clicked() {
                        actions.push(UiAction::StyleImportSampleFromHistory { category: kind, text: text.clone() });
                    }
                });
            }
        }
    }
    if let Some(problem) = &state.error {
        ui.add_space(6.0);
        look::wrong(ui, p, problem);
    }
}

fn apps(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut StyleUiState, actions: &mut Vec<UiAction>) {
    look::part(ui, p, "Apps with their own tone");
    if !view.settings.cleanup {
        look::note(ui, p, "AI cleanup is off, so this only counts for Dictate, Clean & Paste.");
        ui.add_space(GAP);
    }
    let mut auto = view.settings.auto_app_tone;
    if look::switch(ui, p, "Match the tone to the app", "I look at which app you are typing in. The apps you add below always win.", &mut auto) {
        actions.push(UiAction::SetAutoAppTone(auto));
    }
    ui.add_space(6.0);
    let rules = &view.settings.app_tone_rules;
    if rules.is_empty() {
        look::note(ui, p, "No apps added yet.");
    }
    let keys = 150.0 + GAP + look::row_width(ui, &["Remove"]);
    for (i, rule) in rules.iter().enumerate() {
        let small = match rule_note(view, rule) {
            RuleNote::Recipe(name) => format!("The recipe \"{name}\" runs here instead while AI cleanup is on"),
            RuleNote::Browser => "Counts for every website in this browser".into(),
            RuleNote::Instead(kind, level) => format!("Used here instead of {} for {}", level.label(), kind.label().to_lowercase()),
            RuleNote::With(kind, level) => format!("{}, {}", kind.label(), level.label()),
        };
        ui.push_id(("look-app", &rule.app), |ui| {
            look::item(ui, p, i == 0, &rule.app, &small, keys, |ui| {
                let mut to = rule.tone;
                tones(ui, p, "look-app-tone", &format!("Tone in {}", rule.app), &mut to);
                if to != rule.tone {
                    actions.push(UiAction::UpdateAppToneRule { index: i, tone: to });
                }
                if look::named_button(ui, p, "Remove", &format!("Remove {}", rule.app), Kind::Plain, true, "").clicked() {
                    state.removed = Some(UiAction::AddAppToneRule { app: rule.app.clone(), tone: rule.tone, source: ToneRuleSource::Style });
                    actions.push(UiAction::DeleteAppToneRule(i));
                }
            });
        });
    }
    ui.add_space(GAP);
    buttons(ui, |ui| {
        let w = ui.available_width();
        let rest = 150.0 + look::row_width(ui, &["Add app"]) + GAP * 2.0;
        let app = look::field(ui, p, Id::new("look-style-app"), &mut state.exception_app_input, "App name", "App name, like Slack", if w >= rest + 180.0 { w - rest } else { w });
        if app.changed() {
            state.exception_error = None;
        }
        let named = !state.exception_app_input.trim().is_empty();
        let enter = named && app.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        tones(ui, p, "look-new-app-tone", "Tone for the new app", &mut state.exception_tone);
        if look::button(ui, p, "Add app", Kind::Plain, named, "").clicked() || enter {
            actions.push(UiAction::AddAppToneRule { app: state.exception_app_input.clone(), tone: state.exception_tone, source: ToneRuleSource::Style });
        }
    });
    if is_browser_app(&state.exception_app_input) {
        ui.add_space(4.0);
        look::note(ui, p, "This counts for every website in that browser.");
    }
    if let Some(problem) = state.exception_error.as_deref().filter(|s| !s.is_empty()) {
        ui.add_space(4.0);
        look::wrong(ui, p, problem);
    }
    let lately = recent_apps_without_rule(view);
    if !lately.is_empty() {
        ui.add_space(10.0);
        look::note(ui, p, "Apps you used lately");
        ui.add_space(4.0);
        buttons(ui, |ui| {
            for app in lately {
                let on = state.exception_app_input.eq_ignore_ascii_case(&app);
                if look::choice(ui, p, &app, on, "Puts it in the box above").clicked() {
                    state.exception_app_input = app;
                    state.exception_error = None;
                }
            }
        });
    }
}

fn tones(ui: &mut Ui, p: &Palette, id: &str, name: &str, now: &mut TonePreset) {
    look::pick(ui, p, id, name, now.ui_label(), 150.0, |ui| {
        for tone in TonePreset::ALL {
            ui.selectable_value(now, tone, tone.ui_label());
        }
    });
}
