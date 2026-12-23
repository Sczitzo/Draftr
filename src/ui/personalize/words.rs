//! Words and Snippets as drawn for Command deck and the Line. Every button does what Original's
//! does; only the way they are arranged is different.
use super::*;
use crate::insights::VocabTriageCandidate;
use crate::ui::look_pages::{self as look, buttons, plural, Kind, GAP, SYMBOL, TALL};
use crate::ui::{presets, FeatureWindow, InsightsTab};

const FORM: f32 = 520.0;

pub(super) fn render(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut DictionaryUiState, actions: &mut Vec<UiAction>) {
    if state.tab == DictionaryTab::Snippets && writing(view, state) {
        editor(ui, p, view, state, actions);
        return;
    }
    let tabs = crate::app::room_tabs(crate::app::Page::Dictionary, InsightsTab::Overview, state.tab, view.settings.dictation_only);
    look::room_tabs(ui, p, view, tabs, actions);
    let (title, plain, new) = match state.tab {
        DictionaryTab::Dictionary => ("Words I should know", "Dictionary", "Add a word"),
        DictionaryTab::Snippets => ("Say a little, type a lot", "Snippets", "New snippet"),
    };
    let keys = [("Presets", "Presets", Kind::Plain, true), ("Options", "Dictionary options", Kind::Plain, true), (new, new, Kind::Main, true)];
    let done = look::head(ui, p, title, plain, &keys);
    view.tour_registry.track("dictionary.add", &done[2]);
    if done[0].clicked() {
        presets::open(state);
    }
    if done[1].clicked() {
        look::toggle_options(view, FeatureWindow::Dictionary, actions);
    }
    let start = done[2].clicked();
    ui.add_space(12.0);
    undo(ui, p, state, actions);
    presets::picker(ui, p, view, state, actions);
    match state.tab {
        DictionaryTab::Dictionary => {
            if start {
                state.clear_dict_form();
                (state.dict_composer_open, state.focus_dict_wrong) = (true, true);
            }
            words(ui, p, view, state, actions);
        }
        DictionaryTab::Snippets => {
            if start {
                state.clear_snippet_form();
                (state.snippet_composer_open, state.focus_snippet_trigger) = (true, true);
            }
            snippets(ui, p, view, state, actions);
        }
    }
}

/// What was just taken away, with a way to get it back.
fn undo(ui: &mut Ui, p: &Palette, state: &mut DictionaryUiState, actions: &mut Vec<UiAction>) {
    if let Some(record) = &state.last_removed {
        match look::undo_bar(ui, p, &undo_text(record)) {
            Some(true) => actions.push(UiAction::DictionaryUndoDelete),
            Some(false) => actions.push(UiAction::DictionaryDismissUndo),
            None => {}
        }
    }
    let words = state.tab == DictionaryTab::Dictionary;
    if let Some(said) = state.presets.said(words) {
        match look::undo_bar(ui, p, &said) {
            Some(true) => actions.push(UiAction::Preset(if words { presets::Change::UndoWords } else { presets::Change::UndoSnippet })),
            Some(false) => state.presets.forget(words),
            None => {}
        }
    }
    if let Some(problem) = state.presets.problem() {
        look::wrong(ui, p, problem);
        ui.add_space(GAP);
    }
}

// ---- Words ----

/// Every word waiting for a yes or a no, the ones you fixed yourself first.
pub(crate) fn to_check(report: &crate::insights::InsightsSnapshot, known: &crate::dictionary::DictionaryStore) -> Vec<VocabTriageCandidate> {
    let mut all = report.triage_candidates.clone();
    // A fix for something that already has a rule is not in that list, but it still wants an answer.
    for s in &known.suggestions {
        if !all.iter().any(|c| c.suggestion_id == Some(s.id)) {
            let at = all.iter().take_while(|c| c.is_correction).count();
            let new = VocabTriageCandidate {
                term: s.right.clone(),
                wrong: Some(s.wrong.clone()),
                suggestion_id: Some(s.id),
                category: None,
                frequency: s.count.max(1),
                first_used: "--".into(),
                is_correction: true,
            };
            all.insert(at, new);
        }
    }
    all
}

fn words(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut DictionaryUiState, actions: &mut Vec<UiAction>) {
    if state.dict_composer_open || state.editing_entry_id.is_some() {
        word_form(ui, p, view, state, actions);
    } else {
        ask(ui, p, view, state, actions);
        if let Some(problem) = &state.error {
            ui.add_space(GAP);
            look::wrong(ui, p, problem);
        }
    }

    let total = view.dictionary.entries.len();
    look::part(ui, p, &if total == 0 { "Saved words".to_owned() } else { format!("Saved words, {}", crate::formatting::format_grouped_u64(total as u64)) });
    if total > 0 {
        buttons(ui, |ui| {
            let w = ui.available_width();
            let rest = 160.0 + look::row_width(ui, &["Only starred"]) + GAP * 2.0;
            let find = if w >= rest + 200.0 { w - rest } else { w };
            look::field(ui, p, Id::new(DICT_SEARCH_ID), &mut state.dict_search, "Find a word", "Find a word", find);
            look::pick(ui, p, "look-words-sort", "Sort", state.sort.label(), 160.0, |ui| {
                for mode in DictionarySort::ALL {
                    ui.selectable_value(&mut state.sort, mode, mode.label());
                }
            });
            if look::choice(ui, p, "Only starred", state.only_starred, "").clicked() {
                state.only_starred = !state.only_starred;
            }
        });
        ui.add_space(6.0);
    }
    let shown = filter_and_sort_dictionary(&view.dictionary.entries, &state.dict_search, state.only_starred, state.sort);
    if shown.is_empty() {
        if total == 0 {
            look::note(ui, p, "Nothing here yet. Add names and special words that I get wrong.");
        } else if nothing_found(ui, p, "No words match.") {
            state.dict_search.clear();
            state.only_starred = false;
        }
    }
    for (i, entry) in shown.into_iter().enumerate() {
        ui.push_id(("look-word", entry.id), |ui| word_row(ui, p, i == 0, entry, state, actions));
    }

    ui.add_space(18.0);
    let mut learn = view.settings.auto_learn_edits;
    let small = "When you fix a word I typed, I ask about it here. I never look at password boxes.";
    if look::switch(ui, p, "Learn from my corrections", small, &mut learn) {
        actions.push(UiAction::SetAutoLearnEdits(learn));
    }
}

fn nothing_found(ui: &mut Ui, p: &Palette, says: &str) -> bool {
    look::note(ui, p, says);
    ui.add_space(GAP);
    look::button(ui, p, "Clear filters", Kind::Plain, true, "").clicked()
}

/// New words, asked one at a time.
fn ask(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &DictionaryUiState, actions: &mut Vec<UiAction>) {
    let all = to_check(view.insights_report, view.dictionary);
    let more = view.insights_report.triage_total_count.max(all.len()).saturating_sub(1);
    let undo = |ui: &mut Ui, actions: &mut Vec<UiAction>| {
        if state.can_undo_answer && look::button(ui, p, "Undo last answer", Kind::Plain, true, "Undo last answer (Z)").clicked() {
            actions.push(UiAction::VocabTriageUndo);
        }
    };
    let Some(word) = all.first() else {
        let ignored = view.settings.vocab_dismissed.len();
        buttons(ui, |ui| {
            look::note(ui, p, "No new words to check.");
            undo(ui, actions);
            if ignored > 0 && look::button(ui, p, &format!("Bring back {ignored} ignored"), Kind::Plain, true, "").clicked() {
                actions.push(UiAction::ClearDismissedVocab);
            }
        });
        return;
    };
    let times = plural(word.frequency as usize, "time");
    let fixed_in = word.suggestion_id.and_then(|id| view.dictionary.suggestions.iter().find(|s| s.id == id)).map(|s| s.app_name.trim());
    let place = match (fixed_in.filter(|a| !a.is_empty()), word.category) {
        (Some(app), _) => format!(" in {app}"),
        (_, Some(kind)) => format!(" in {}", kind.short_label()),
        _ => String::new(),
    };
    let since = if word.is_correction || word.first_used == "--" { String::new() } else { format!(" since {}", word.first_used) };
    let did = if word.is_correction { "You fixed this" } else { "I heard this" };
    look::note(ui, p, &format!("{did} {times}{place}{since}. Should I remember it for all apps?"));
    let big = match &word.wrong {
        Some(wrong) => format!("{wrong} should be {}", word.term),
        None => word.term.clone(),
    };
    ui.add_space(4.0);
    ui.add(Label::new(RichText::new(big).size(24.0).color(p.fg)).wrap());
    ui.add_space(GAP);
    buttons(ui, |ui| {
        if look::button(ui, p, "Remember it", Kind::Main, true, "Remember it (Y)").clicked() {
            actions.push(UiAction::VocabTriageAccept(word.clone()));
        }
        if look::button(ui, p, "Ignore", Kind::Plain, true, "Ignore it (N)").clicked() {
            actions.push(UiAction::VocabTriageDismiss(word.clone()));
        }
        // History isn't there in Dictation Only.
        if !view.settings.dictation_only && look::button(ui, p, "See uses", Kind::Plain, true, "Find it in History").clicked() {
            actions.push(UiAction::InsightsDrillHistory { day: None, category: None, fixes_only: false, query: Some(word.term.clone()) });
        }
        undo(ui, actions);
        look::note(ui, p, &if more > 0 { format!("{} more. Or press Y or N.", crate::formatting::format_grouped_u64(more as u64)) } else { "Or press Y or N.".to_owned() });
    });
}

fn word_form(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut DictionaryUiState, actions: &mut Vec<UiAction>) {
    let editing = state.editing_entry_id;
    let (mut save, mut close, mut remove) = (false, false, false);
    let form = ui.scope(|ui| {
        look::boxed(ui, p, |ui| {
            let w = ui.available_width().min(FORM);
            let (right, wrong, exact) = match editing {
                Some(_) => (&mut state.edit_right_input, &mut state.edit_wrong_input, &mut state.edit_case_sensitive),
                None => (&mut state.right_input, &mut state.wrong_input, &mut state.case_sensitive),
            };
            look::field_name(ui, p, "Correct spelling", "");
            let a = look::field(ui, p, Id::new("draftr_dict_right_input"), right, "Correct spelling", "Like: Parakeet", w);
            look::field_name(ui, p, "What I hear instead, if you know it", "");
            let b = look::field(ui, p, Id::new("draftr_dict_wrong_input"), wrong, "What I hear instead", "Leave empty if you are not sure", w);
            ui.add_space(6.0);
            if look::tick(ui, p, *exact, "Only when the capital letters match too") {
                *exact = !*exact;
                state.error = None;
            }
            if std::mem::take(&mut state.focus_dict_wrong) {
                a.request_focus();
            }
            if a.changed() || b.changed() {
                state.error = None;
            }
            save = (a.lost_focus() || b.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter));
            if let Some(problem) = &state.error {
                look::wrong(ui, p, problem);
                ui.add_space(GAP);
            }
            let ready = !right.trim().is_empty();
            buttons(ui, |ui| {
                save |= look::button(ui, p, "Save word", Kind::Main, ready, "").clicked();
                close = look::button(ui, p, "Cancel", Kind::Plain, true, "Cancel (Esc)").clicked();
                remove = editing.is_some() && look::button(ui, p, "Delete word", Kind::Plain, true, "").clicked();
            });
            save &= ready;
        });
    });
    view.tour_registry.track("dictionary.add", &form.response);
    if std::mem::take(&mut state.scroll_to_word_form) {
        ui.scroll_to_rect(form.response.rect, Some(Align::Center));
    }
    match editing {
        Some(id) if save => actions.push(UiAction::DictUpdateEntry { id, wrong: state.edit_wrong_input.clone(), right: state.edit_right_input.clone(), case_sensitive: state.edit_case_sensitive }),
        Some(id) if remove => actions.push(UiAction::DictRemoveEntry(id)),
        None if save => actions.push(UiAction::DictAddEntry { wrong: state.wrong_input.clone(), right: state.right_input.clone(), case_sensitive: state.case_sensitive }),
        _ => {}
    }
    if close || remove {
        state.dict_composer_open = false;
        state.clear_dict_form();
    }
}

fn word_row(ui: &mut Ui, p: &Palette, first: bool, entry: &DictionaryEntry, state: &mut DictionaryUiState, actions: &mut Vec<UiAction>) {
    let heard = entry.wrong.trim();
    let mut small = vec![if heard.is_empty() { "A word to listen for".to_owned() } else { format!("When I hear {heard}") }];
    if entry.hits > 0 {
        small.push(format!("Used {}", plural(entry.hits as usize, "time")));
    }
    if entry.case_sensitive {
        small.push("Capital letters must match".into());
    }
    match entry.source {
        DictSource::AutoLearned => small.push("Learned from your fix".into()),
        DictSource::VibeCode => small.push("From your code".into()),
        DictSource::Manual => {}
    }
    if state.presets.made(Some(entry), None) {
        small.push("From Presets".into());
    }
    let keys = SYMBOL + GAP + look::row_width(ui, &["Edit"]);
    look::item(ui, p, first, &entry.right, &small.join(" · "), keys, |ui| {
        let star = format!("{} {}", if entry.starred { "Unstar" } else { "Star" }, entry.right);
        if look::symbol(ui, p, Icon::Star, &star, Some(entry.starred), true).clicked() {
            actions.push(UiAction::DictToggleStar(entry.id));
        }
        if look::named_button(ui, p, "Edit", &format!("Edit {}", entry.right), Kind::Plain, true, "").clicked() {
            state.clear_dict_form();
            state.dict_composer_open = false;
            state.editing_entry_id = Some(entry.id);
            state.edit_wrong_input = entry.wrong.clone();
            state.edit_right_input = entry.right.clone();
            state.edit_case_sensitive = entry.case_sensitive;
            (state.focus_dict_wrong, state.scroll_to_word_form) = (true, true);
        }
    });
}

// ---- Snippets ----

/// The snippet being written has a page of its own.
fn writing(view: &UiView<'_>, state: &DictionaryUiState) -> bool {
    state.snippet_composer_open || state.editing_snippet_idx.is_some_and(|i| i < view.settings.snippets.len())
}

fn snippets(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut DictionaryUiState, actions: &mut Vec<UiAction>) {
    find_repeated_phrases(view, state);
    offer(ui, p, state, actions);
    if let Some(problem) = &state.snippet_error {
        look::wrong(ui, p, problem);
        ui.add_space(GAP);
    }
    let all = &view.settings.snippets;
    buttons(ui, |ui| {
        let w = ui.available_width();
        let rest = look::row_width(ui, &["Quick launcher"]) + GAP;
        if !all.is_empty() {
            let find = if w >= rest + 200.0 { w - rest } else { w };
            look::field(ui, p, Id::new(SNIPPET_SEARCH_ID), &mut state.snippet_search, "Find a snippet", "Find a snippet", find);
        }
        let tip = "Pick a snippet in any app: press the talk key three times, then More, then Snippets. In here, press Ctrl+Shift+S.";
        if look::button(ui, p, "Quick launcher", Kind::Plain, true, tip).clicked() {
            actions.push(UiAction::OpenSnippetLauncher);
        }
    });
    ui.add_space(6.0);
    let shown = filter_snippets(all, &state.snippet_search);
    if shown.is_empty() {
        if all.is_empty() {
            look::note(ui, p, "Nothing here yet. Make one, and I type the long text when you say the short phrase.");
        } else if nothing_found(ui, p, "No snippets match.") {
            state.snippet_search.clear();
        }
    }
    for (row, (index, snip)) in shown.into_iter().enumerate() {
        ui.push_id(("look-snippet", index), |ui| {
            let mut small = Vec::new();
            if !snip.category.trim().is_empty() {
                small.push(snip.category.trim().to_owned());
            }
            if snip.format == SnippetFormat::RichHtml {
                small.push("Rich text".into());
            }
            if snip.use_count > 0 {
                small.push(format!("Used {}", plural(snip.use_count as usize, "time")));
            }
            if state.presets.made(None, Some(snip)) {
                small.push("From Presets".into());
            }
            let text = BLANKS.iter().fold(truncate_snippet_preview(&snip.expansion), |t, (name, blank)| t.replace(blank, &format!("[{name}]")));
            let small = if small.is_empty() { text } else { format!("{text}\n{}", small.join(" · ")) };
            let keys = look::row_width(ui, &[if snip.enabled { "On" } else { "Off" }, "Edit"]);
            look::item(ui, p, row == 0, &format!("Say “{}”", snip.trigger), &small, keys, |ui| {
                let label = if snip.enabled { "On" } else { "Off" };
                if look::named_choice(ui, p, label, &format!("Use {}", snip.trigger), snip.enabled, "").clicked() {
                    actions.push(UiAction::SetSnippetEnabled { index, enabled: !snip.enabled });
                }
                if look::named_button(ui, p, "Edit", &format!("Edit {}", snip.trigger), Kind::Plain, true, "").clicked() {
                    state.clear_snippet_form();
                    state.snippet_composer_open = true;
                    state.editing_snippet_idx = Some(index);
                    state.snippet_trigger = snip.trigger.clone();
                    state.snippet_expansion = snip.expansion.clone();
                    state.snippet_category = snip.category.clone();
                    state.snippet_format = snip.format;
                    state.focus_snippet_trigger = true;
                }
            });
        });
    }
}

/// Something you say often could be a snippet. One at a time, like new words.
fn offer(ui: &mut Ui, p: &Palette, state: &mut DictionaryUiState, actions: &mut Vec<UiAction>) {
    let Some(found) = state.cached_phrase_suggestions.first().cloned() else { return };
    let more = state.cached_phrase_suggestions.len() - 1;
    look::note(ui, p, &format!("You said this {}. I noticed on this PC, nothing was sent. Should it be a snippet?", plural(found.count as usize, "time")));
    ui.add_space(4.0);
    ui.add(Label::new(RichText::new(truncate_snippet_preview(&found.phrase)).size(20.0).color(p.fg)).wrap());
    look::note(ui, p, &format!("You would say “{}”.", found.suggested_trigger));
    ui.add_space(GAP);
    buttons(ui, |ui| {
        if look::button(ui, p, "Save snippet", Kind::Main, true, "").clicked() {
            actions.push(UiAction::AcceptLocalPhraseSuggestion { trigger: found.suggested_trigger.clone(), expansion: found.phrase.clone() });
        }
        if look::button(ui, p, "Change it first", Kind::Plain, true, "").clicked() {
            state.clear_snippet_form();
            state.snippet_composer_open = true;
            state.snippet_trigger = found.suggested_trigger.clone();
            state.snippet_expansion = found.phrase.clone();
            state.snippet_category = "Replies".into();
            state.focus_snippet_trigger = true;
        }
        if look::button(ui, p, "Ignore", Kind::Plain, true, "").clicked() {
            actions.push(UiAction::DismissLocalPhraseSuggestion { fingerprint: found.fingerprint.clone(), preview: found.phrase.clone() });
        }
        if more > 0 {
            look::note(ui, p, &format!("{more} more."));
        }
    });
    ui.add_space(18.0);
}

/// What each blank is called, and what it is filled with.
const BLANKS: [(&str, &str); 6] = [
    ("Date", "{{date}}"),
    ("Long date", "{{date_long}}"),
    ("Time", "{{time}}"),
    ("Weekday", "{{weekday}}"),
    ("What you copied", "{{clipboard}}"),
    ("App name", "{{app}}"),
];

fn editor(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut DictionaryUiState, actions: &mut Vec<UiAction>) {
    let old = state.editing_snippet_idx.and_then(|i| view.settings.snippets.get(i).map(|s| (i, s)));
    let title = if old.is_some() { "Edit snippet" } else { "New snippet" };
    let done = look::head(ui, p, title, "", &[("All snippets", "All snippets", Kind::Plain, true)]);
    let mut close = done[0].clicked();
    let w = ui.available_width().min(FORM);
    if old.is_none() {
        ui.add_space(12.0);
        buttons(ui, |ui| {
            look::note(ui, p, "Start from");
            for start in &SNIPPET_STARTER_TEMPLATES {
                if look::button(ui, p, start.label, Kind::Plain, true, "").clicked() {
                    apply_snippet_template(state, start);
                }
            }
        });
    }
    look::field_name(ui, p, "When I hear", "");
    let say = look::field(ui, p, Id::new("draftr_snippet_trigger"), &mut state.snippet_trigger, "Phrase you say", "Like: my sign-off", w);
    view.tour_registry.track("dictionary.add", &say);
    if std::mem::take(&mut state.focus_snippet_trigger) {
        say.request_focus();
    }
    look::field_name(ui, p, "I type", "");
    let id = Id::new(DICT_SNIPPET_EXPANSION_ID);
    let text = look::lines(ui, p, id, &mut state.snippet_expansion, "Text I type", "The long text", 5);
    ui.add_space(GAP);
    buttons(ui, |ui| {
        for (name, blank) in BLANKS {
            if look::named_button(ui, p, name, &format!("Add a blank: {name}"), Kind::Plain, true, blank).clicked() {
                put_at_cursor(ui.ctx(), id, &mut state.snippet_expansion, blank);
                state.snippet_error = None;
            }
        }
    });
    look::note(ui, p, "These add a blank. I fill it in when you use the snippet.");

    look::field_name(ui, p, "Format", "Rich text keeps bold, links and lists in apps that allow it.");
    let rich = state.snippet_format == SnippetFormat::RichHtml;
    buttons(ui, |ui| {
        if look::choice(ui, p, "Plain text", !rich, "").clicked() && rich {
            state.snippet_format = SnippetFormat::Plain;
        }
        if look::choice(ui, p, "Rich text", rich, "").clicked() {
            state.snippet_format = SnippetFormat::RichHtml;
        }
    });
    if rich {
        look::note(ui, p, "Write **bold**, *italic*, [name](link), and start a line with - for a list.");
    }
    look::field_name(ui, p, "Group, if you like", "");
    let group = look::field(ui, p, Id::new("draftr_snippet_category"), &mut state.snippet_category, "Group", "Like: Email", w);
    if say.changed() || text.changed() || group.changed() {
        state.snippet_error = None;
    }

    look::part(ui, p, "What you'd get");
    look::boxed(ui, p, |ui| match preview(ui, p, &state.snippet_expansion, rich, 15.5) {
        Some(job) => {
            ui.add(Label::new(job).wrap());
        }
        None => {
            look::note(ui, p, "Your text shows here.");
        }
    });
    ui.add_space(14.0);
    if let Some(problem) = &state.snippet_error {
        look::wrong(ui, p, problem);
        ui.add_space(GAP);
    }
    let ready = !state.snippet_trigger.trim().is_empty() && !state.snippet_expansion.trim().is_empty();
    buttons(ui, |ui| {
        if look::button(ui, p, "Save snippet", Kind::Main, ready, if ready { "" } else { "It needs a phrase and some text" }).clicked() {
            let (trigger, expansion) = (state.snippet_trigger.clone(), state.snippet_expansion.clone());
            let (category, format) = (state.snippet_category.clone(), state.snippet_format);
            actions.push(match old {
                Some((index, snip)) => UiAction::UpdateRichSnippet { index, trigger, expansion, category, format, enabled: snip.enabled },
                None => UiAction::AddRichSnippet { trigger, expansion, category, format },
            });
        }
        close |= look::button(ui, p, "Cancel", Kind::Plain, true, "Cancel (Esc)").clicked();
        if let Some((index, _)) = old {
            if look::button(ui, p, "Delete snippet", Kind::Plain, true, "").clicked() {
                actions.push(UiAction::DeleteSnippet(index));
            }
        }
    });
    if close {
        state.snippet_composer_open = false;
        state.clear_snippet_form();
    }
    ui.add_space(TALL);
}

/// Adds a blank where you last typed, or at the end.
fn put_at_cursor(ctx: &egui::Context, id: Id, text: &mut String, blank: &str) {
    let mut edit = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    let count = text.chars().count();
    let at = edit.cursor.char_range().map_or(count, |r| r.primary.index.max(r.secondary.index).min(count));
    let byte = text.char_indices().nth(at).map_or(text.len(), |(i, _)| i);
    text.insert_str(byte, blank);
    let after = egui::text::CCursor::new(at + blank.chars().count());
    edit.cursor.set_char_range(Some(egui::text::CCursorRange::one(after)));
    edit.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
}
