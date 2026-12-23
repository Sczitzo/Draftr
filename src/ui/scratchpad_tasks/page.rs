//! Notes and tasks as drawn for Command deck and the Line: a slim list of notes with the open one
//! beside it, and every task in one plain list. A small window shows the list or the note.
//!
//! Only the arrangement lives here. How a note is found, saved, restored or sent on, and what a
//! task does, is the same code Original uses.
use super::*;
use crate::app::Page;
use crate::scratchpad::toggle_checklist_line;
use crate::ui::{
    look_pages::{self as look, boxed, buttons, dotted, plural, scroll, Kind, GAP},
    DictionaryTab, FeatureWindow, InsightsTab, NotesPart,
};

/// Where a folder shows, as you would say it.
const USED_FOR: [(FolderScope, &str); 3] =
    [(FolderScope::Shared, "Notes and calls"), (FolderScope::Scratchpad, "Only notes"), (FolderScope::Meetings, "Only calls")];

pub(super) fn notes(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut ScratchpadUiState, actions: &mut Vec<UiAction>) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let wide = ui.available_width() >= look::WIDE;
    state.compact_layout_active = !wide;
    // Original opens the older versions under the note. Here they have a page.
    if std::mem::take(&mut state.show_versions) {
        state.part = NotesPart::Versions;
    }
    if view.tour_registry.requested_reveal().is_some_and(|t| t.starts_with("scratchpad.")) {
        state.part = NotesPart::Notes;
        state.compact_editor_open = state.selected_note_id.is_some();
    }
    let open = state.selected_note_id.and_then(|id| view.scratchpad.get(id));
    match (state.part, open) {
        (NotesPart::Folders, _) => return scroll(ui, "look-notes-folders", |ui| folders(ui, p, view, state, actions)),
        (NotesPart::Versions, Some(note)) => return scroll(ui, "look-notes-versions", |ui| versions(ui, p, state, note, actions)),
        (NotesPart::More, Some(note)) => return scroll(ui, "look-notes-more", |ui| more(ui, p, view, state, note, actions)),
        _ => state.part = NotesPart::Notes,
    }
    let shown = filter_scratchpad_notes(view.scratchpad, state.selected_folder_id.as_deref(), &state.filter);
    if wide {
        top(ui, p, view, state, open.is_none(), actions);
        news(ui, p, state, actions);
        if view.scratchpad.notes.is_empty() {
            return no_notes_yet(ui, p, view);
        }
        look::list_beside(ui, p, state.hide_list, |ui, list| {
            if list {
                find(ui, p, view, state, shown.len());
                return look::scroll_rows(ui, "look-notes-list", |ui| rows(ui, p, view, state, &shown, actions));
            }
            // Each note starts at its own top.
            scroll(ui, ("look-note", state.selected_note_id), |ui| match open {
                Some(note) => one(ui, p, view, state, note, true, actions),
                None => _ = look::note(ui, p, "Pick a note on the left, or make a new one."),
            });
        });
        return;
    }
    match open.filter(|_| state.compact_editor_open) {
        Some(note) => scroll(ui, ("look-note", Some(note.id)), |ui| {
            news(ui, p, state, actions);
            one(ui, p, view, state, note, false, actions);
        }),
        None => scroll(ui, "look-notes-start", |ui| {
            top(ui, p, view, state, true, actions);
            news(ui, p, state, actions);
            if view.scratchpad.notes.is_empty() {
                return no_notes_yet(ui, p, view);
            }
            find(ui, p, view, state, shown.len());
            rows(ui, p, view, state, &shown, actions);
        }),
    }
}

// ---- The list ----

fn top(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &ScratchpadUiState, main: bool, actions: &mut Vec<UiAction>) {
    look::room_tabs(ui, p, view, crate::app::room_tabs(Page::Scratchpad, InsightsTab::Overview, DictionaryTab::Dictionary, false), actions);
    let kind = if main { Kind::Main } else { Kind::Plain };
    let keys = look::head(ui, p, "Your notes", "Scratchpad", &[("New note", "New note", kind, true), ("Options", "Notes options (Ctrl+,)", Kind::Plain, true)]);
    view.tour_registry.register("scratchpad.create", keys[0].rect);
    if main {
        view.tour_registry.track("scratchpad.dictate", &keys[0]);
    }
    if keys[0].clicked() {
        actions.push(UiAction::ScratchpadCreate { folder_id: state.selected_folder_id.clone() });
    }
    if keys[1].clicked() {
        look::toggle_options(view, FeatureWindow::Scratchpad, actions);
    }
    ui.add_space(16.0);
}

/// Something to undo, or something that went wrong.
fn news(ui: &mut Ui, p: &Palette, state: &ScratchpadUiState, actions: &mut Vec<UiAction>) {
    if let Some(said) = scratchpad_undo_message(state.last_undo.as_ref()) {
        match look::undo_bar(ui, p, &said) {
            Some(true) => actions.push(UiAction::ScratchpadUndo),
            Some(false) => actions.push(UiAction::ScratchpadDismissUndo),
            None => {}
        }
    }
    let stuck = state.dirty_note.as_ref().filter(|edit| edit.validation_failed || edit.retry_after.is_some());
    if let Some(edit) = stuck {
        boxed(ui, p, |ui| {
            look::wrong(ui, p, "This note is not saved yet");
            ui.add_space(4.0);
            if let Some(why) = &state.error {
                look::text(ui, p, why);
            }
            look::note(ui, p, "I still have every word. You can keep them on Home and copy them from there.");
            ui.add_space(10.0);
            if look::button(ui, p, "Keep on Home", Kind::Plain, true, "Copy them there before you quit").clicked() {
                actions.push(UiAction::ScratchpadKeepDraft(edit.note_id));
            }
        });
        ui.add_space(14.0);
    } else if let Some(why) = &state.error {
        look::wrong(ui, p, why);
        ui.add_space(12.0);
    }
}

fn no_notes_yet(ui: &mut Ui, p: &Palette, view: &UiView<'_>) {
    let says = look::note(ui, p, "No notes yet. Make one, then type or talk. Checklist lines show up in Tasks too.");
    view.tour_registry.track("scratchpad.editor", &says);
}

fn find(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut ScratchpadUiState, shown: usize) {
    let id = Id::new(SCRATCHPAD_SEARCH_ID);
    if std::mem::take(&mut state.focus_search_requested) {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let w = ui.available_width();
    let slim = w < 380.0;
    buttons(ui, |ui| {
        let clear = if state.filter.is_empty() { 0.0 } else { look::SYMBOL + GAP };
        let room = if slim { w } else { w - 170.0 - GAP } - clear;
        look::field(ui, p, id, &mut state.filter, "Find a note (Ctrl+F)", "Find a note", room - 1.0);
        if clear > 0.0 && look::symbol(ui, p, Icon::Close, "Clear the search", None, true).clicked() {
            state.filter.clear();
        }
        if !slim {
            folder_shown(ui, p, view, state, 170.0);
        }
    });
    if slim {
        ui.add_space(GAP);
        folder_shown(ui, p, view, state, w - 1.0);
    }
    ui.add_space(8.0);
    let total = view.scratchpad.notes.len();
    let count = if shown == total { plural(total, "note") } else { format!("{shown} of {}", plural(total, "note")) };
    ui.label(RichText::new(count).size(12.5).color(p.muted));
    ui.add_space(4.0);
}

fn folder_shown(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut ScratchpadUiState, width: f32) {
    let notes = &view.scratchpad.notes;
    let mut list = vec![
        (None, format!("All notes ({})", notes.len()), None),
        (Some(PINNED_FOLDER_FILTER.to_owned()), format!("Pinned ({})", notes.iter().filter(|n| n.pinned).count()), None),
    ];
    for f in view.folders.folders_for_scope(FolderScope::Scratchpad) {
        let inside = notes.iter().filter(|n| n.folder_id.as_ref() == Some(&f.id)).count();
        list.push((Some(f.id.clone()), format!("{} ({inside})", f.name), Some(p.folder_dot(f.color_slot))));
    }
    let now = list.iter().find(|(id, _, _)| *id == state.selected_folder_id).map_or("All notes", |l| l.1.as_str()).to_owned();
    look::pick(ui, p, "look-notes-folder", "Show", &now, width, |ui| {
        for (id, name, dot) in list {
            let on = id == state.selected_folder_id;
            let picked = match dot {
                Some(dot) => dotted(ui, dot, on, &name),
                None => ui.selectable_label(on, &name).clicked(),
            };
            if picked {
                state.selected_folder_id = id;
            }
        }
        if ui.selectable_label(false, "Add or change folders").clicked() {
            state.part = NotesPart::Folders;
            state.error = None;
        }
    });
}

fn rows(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut ScratchpadUiState, shown: &[&ScratchNote], actions: &mut Vec<UiAction>) {
    // Beside an open note the list shows which one it is.
    let beside = ui.available_width() <= look::LIST;
    for note in shown {
        let boxes = extract_checklist_lines(&note.body);
        let folder = note.folder_id.as_deref().and_then(|id| view.folders.find(id)).map(|f| f.name.clone());
        let mut small = vec![look::friendly_time(&crate::storage::format_local_unix_stamp(note.updated_unix))];
        small.extend(note.pinned.then(|| "Pinned".to_owned()));
        small.extend(note.incomplete.then(|| "Incomplete".to_owned()));
        small.extend((!boxes.is_empty()).then(|| format!("{} of {} done", boxes.iter().filter(|b| b.done).count(), boxes.len())));
        small.extend(folder);
        if !beside {
            small.push(note_body_preview(&note.body, 64));
        }
        small.retain(|s| !s.is_empty());
        let (name, small) = (note.display_title(), small.join(" · "));
        let on = beside && state.selected_note_id == Some(note.id);
        if look::slim_row(ui, p, name, &small, on, &format!("{name}. {small}")).clicked() {
            actions.push(UiAction::ScratchpadSelect(note.id));
        }
        ui.add_space(2.0);
    }
    if shown.is_empty() {
        look::note(ui, p, if state.filter.trim().is_empty() { "No notes here yet." } else { "No note has these words. Try fewer." });
        ui.add_space(10.0);
        if (state.selected_folder_id.is_some() || !state.filter.is_empty()) && look::button(ui, p, "Show all notes", Kind::Plain, true, "").clicked() {
            state.selected_folder_id = None;
            state.filter.clear();
        }
    }
}

// ---- One note ----

fn one(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut ScratchpadUiState, note: &ScratchNote, wide: bool, actions: &mut Vec<UiAction>) {
    buttons(ui, |ui| {
        if wide {
            let says = if state.hide_list { "Show list" } else { "Hide list" };
            if look::button(ui, p, says, Kind::Plain, true, "").clicked() {
                state.hide_list = !state.hide_list;
            }
        } else if look::button(ui, p, "All notes", Kind::Plain, true, "Back to all notes (Esc)").clicked() {
            actions.push(UiAction::ScratchpadCompactBack);
        }
        if look::choice(ui, p, if note.pinned { "Pinned" } else { "Pin" }, note.pinned, "Pinned notes stay on top of the list").clicked() {
            actions.push(UiAction::ScratchpadTogglePin(note.id));
        }
        if look::button(ui, p, "Older versions", Kind::Plain, true, &plural(note.versions.len(), "version")).clicked() {
            state.part = NotesPart::Versions;
        }
        if look::button(ui, p, "More", Kind::Plain, true, "Run a recipe, send it to Prompt Lab or save it as a file").clicked() {
            state.part = NotesPart::More;
        }
        if look::button(ui, p, "Delete note", Kind::Plain, true, "You can undo this").clicked() {
            actions.push(UiAction::ScratchpadDelete(note.id));
        }
    });
    ui.add_space(14.0);
    let mut changed = look::title_box(ui, p, Id::new(SCRATCHPAD_TITLE_ID), &mut state.editor_title, "Note name", "Name this note").changed();
    ui.add_space(4.0);
    buttons(ui, |ui| {
        folder_of(ui, p, view, note, actions);
        let (words, letters) = note_word_and_char_counts(&state.editor_body);
        let saved = if state.dirty { "Saving" } else { "Saved" };
        look::note(ui, p, &format!("{}, {}. {saved}", plural(words, "word"), plural(letters, "character")));
    });
    if note.incomplete {
        ui.add_space(8.0);
        ui.add(Label::new(RichText::new(crate::file_import::INCOMPLETE_WARNING).font(look::semibold(14.0)).color(p.fg)).wrap());
    }
    ui.add_space(12.0);

    let body = Id::new(SCRATCHPAD_BODY_ID);
    if std::mem::take(&mut state.focus_body_requested) {
        ui.memory_mut(|m| m.request_focus(body));
    }
    let hint = format!("Type here, or hold {} and talk.", view.hotkey_display);
    let written = look::writing_pad(ui, p, body, &mut state.editor_body, "Note", &hint);
    view.tour_registry.track("scratchpad.editor", &written);
    changed |= written.changed();
    ui.add_space(12.0);

    buttons(ui, |ui| {
        let talking = view.snap.phase == Phase::Recording;
        let (says, tip) = if talking { ("Stop dictation", "") } else { ("Dictate here", "What you say goes to the end of this note") };
        let talk = look::button(ui, p, says, Kind::Main, true, tip);
        view.tour_registry.track("scratchpad.dictate", &talk);
        if talking {
            view.tour_registry.register("scratchpad.recording", talk.rect);
        }
        if talk.clicked() && talking {
            actions.push(UiAction::FinishDictation);
        } else if talk.clicked() {
            ui.memory_mut(|m| m.request_focus(body));
            actions.push(UiAction::ScratchpadStartDictation);
        }
        if look::button(ui, p, "Add a checklist line", Kind::Plain, true, "It shows up in Tasks too").clicked() {
            actions.push(UiAction::ScratchpadInsertChecklist(note.id));
        }
        if look::named_button(ui, p, "Copy", "Copy note", Kind::Plain, !state.editor_body.trim().is_empty(), "").clicked() {
            actions.push(UiAction::CopyText(crate::file_import::label_copy(note.incomplete, state.editor_body.clone()), "Copied note"));
        }
    });

    let boxes = extract_checklist_lines(&state.editor_body);
    if !boxes.is_empty() {
        look::part(ui, p, &format!("Checklist, {} of {} done", boxes.iter().filter(|b| b.done).count(), boxes.len()));
        for line in &boxes {
            if look::tick(ui, p, line.done, &line.text) {
                // The same as changing the line by hand, so it is saved the same way.
                if let Some((body, _)) = toggle_checklist_line(&state.editor_body, line.line_index) {
                    state.editor_body = body;
                    changed = true;
                }
            }
        }
        ui.add_space(8.0);
        if look::button(ui, p, "See these in Tasks", Kind::Plain, true, "").clicked() {
            actions.push(UiAction::OpenTasksFilter(TaskFilter::Scratchpad));
        }
    }
    if changed {
        state.dirty = true;
        actions.push(UiAction::ScratchpadUpdate { id: note.id, title: state.editor_title.clone(), body: state.editor_body.clone() });
    }
}

fn folder_of(ui: &mut Ui, p: &Palette, view: &UiView<'_>, note: &ScratchNote, actions: &mut Vec<UiAction>) {
    let folders = view.folders.folders_for_scope(FolderScope::Scratchpad);
    let now = folders.iter().find(|f| Some(&f.id) == note.folder_id.as_ref()).map_or("No folder", |f| f.name.as_str());
    look::pick(ui, p, ("look-note-folder", note.id), "Folder", now, 160.0, |ui| {
        let mut to = None;
        if ui.selectable_label(note.folder_id.is_none(), "No folder").clicked() {
            to = Some(None);
        }
        for f in &folders {
            if dotted(ui, p.folder_dot(f.color_slot), note.folder_id.as_ref() == Some(&f.id), &f.name) {
                to = Some(Some(f.id.clone()));
            }
        }
        if let Some(folder_id) = to.filter(|to| *to != note.folder_id) {
            actions.push(UiAction::ScratchpadMoveFolder { id: note.id, folder_id });
        }
    });
}

// ---- Older versions, more, folders ----

fn head_with_back(ui: &mut Ui, p: &Palette, title: &str, back: &str, state: &mut ScratchpadUiState) {
    if look::head(ui, p, title, "Scratchpad", &[(back, &format!("{back} (Esc)"), Kind::Plain, true)])[0].clicked() {
        state.part = NotesPart::Notes;
        state.show_folder_creator = false;
        state.renaming_folder_id = None;
        state.error = None;
    }
    ui.add_space(6.0);
}

fn versions(ui: &mut Ui, p: &Palette, state: &mut ScratchpadUiState, note: &ScratchNote, actions: &mut Vec<UiAction>) {
    head_with_back(ui, p, "Older versions", "Back to the note", state);
    look::note(ui, p, "I keep one before every big change. Restoring one keeps today's version in this list.");
    ui.add_space(8.0);
    if note.versions.is_empty() {
        look::text(ui, p, "No older versions yet.");
    }
    let seen_id = Id::new(("scratchpad_ver_preview_idx", note.id));
    let mut seen = ui.data(|d| d.get_temp::<Option<usize>>(seen_id)).flatten();
    let keys = look::row_width(ui, &["Hide", "Restore"]);
    for (i, old) in note.versions.iter().enumerate().rev() {
        let when = look::friendly_time(&crate::storage::format_local_unix_stamp(old.saved_unix));
        let why = match old.reason.trim() {
            "" | "major edit" => "a big change",
            "before restore" => "you restored another one",
            other => other,
        };
        let open = seen == Some(i);
        let small = format!("Version {}, saved before {why}.\n{}", i + 1, if open { String::new() } else { note_body_preview(&old.body, 140) });
        look::item(ui, p, i + 1 == note.versions.len(), &when, small.trim_end(), keys, |ui| {
            if look::named_button(ui, p, if open { "Hide" } else { "Read" }, &format!("Read version {}", i + 1), Kind::Plain, true, "").clicked() {
                seen = (!open).then_some(i);
            }
            if look::named_button(ui, p, "Restore", &format!("Restore version {}", i + 1), Kind::Plain, true, "").clicked() {
                actions.push(UiAction::ScratchpadRestoreVersion { id: note.id, version_index: i });
                state.part = NotesPart::Notes;
            }
        });
        if open {
            let whole = if old.title.trim().is_empty() { old.body.clone() } else { format!("{}\n\n{}", old.title, old.body) };
            look::reading(ui, p, "look-note-version", &whole, 15.5, 320.0);
            ui.add_space(12.0);
        }
    }
    ui.data_mut(|d| d.insert_temp(seen_id, seen));
}

fn more(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut ScratchpadUiState, note: &ScratchNote, actions: &mut Vec<UiAction>) {
    head_with_back(ui, p, "Do more with this note", "Back to the note", state);
    let some = !state.editor_body.trim().is_empty();
    let why = if some { "" } else { "Write something in the note first" };
    look::note(ui, p, note.display_title());
    ui.add_space(12.0);
    buttons(ui, |ui| {
        if look::button(ui, p, "Send to Prompt Lab", Kind::Plain, some, why).clicked() {
            actions.push(UiAction::ScratchpadSendToLab(note.id));
        }
        if look::button(ui, p, "Copy as Markdown", Kind::Plain, true, "Keeps headings, lists and ticks").clicked() {
            actions.push(UiAction::ScratchpadCopyMarkdown(note.id));
        }
        if look::button(ui, p, "Save as a .md file", Kind::Plain, true, "").clicked() {
            actions.push(UiAction::ScratchpadExportMarkdown(note.id));
        }
    });
    look::part(ui, p, "Run a recipe");
    let recipes = &view.transforms.recipes;
    look::note(ui, p, if recipes.is_empty() { "No recipes yet. Make one in Rewrite." } else { "It works on a copy in Rewrite. This note stays as it is." });
    ui.add_space(4.0);
    let keys = look::row_width(ui, &["Run"]);
    for (i, recipe) in recipes.iter().enumerate() {
        look::item(ui, p, i == 0, &recipe.name, &recipe.description, keys, |ui| {
            if look::named_button(ui, p, "Run", &format!("Run {}", recipe.name), Kind::Plain, some, why).clicked() {
                actions.push(UiAction::ScratchpadRunTransform { note_id: note.id, recipe_id: recipe.id.clone() });
            }
        });
    }
}

fn folders(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut ScratchpadUiState, actions: &mut Vec<UiAction>) {
    head_with_back(ui, p, "Folders", "Back to notes", state);
    look::note(ui, p, "Deleting a folder keeps everything that was in it.");
    ui.add_space(8.0);
    news(ui, p, state, actions);
    let keys = look::row_width(ui, &["Edit", "Delete"]);
    for (i, folder) in view.folders.folders.iter().enumerate() {
        if state.renaming_folder_id.as_ref() == Some(&folder.id) {
            folder_form(ui, p, view, state, Some(folder), actions);
            continue;
        }
        let inside = view.scratchpad.notes.iter().filter(|n| n.folder_id.as_ref() == Some(&folder.id)).count();
        let used = USED_FOR.iter().find(|u| u.0 == folder.scope).map_or("", |u| u.1);
        let small = format!("{used}. {} in it", plural(inside, "note"));
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (dot, _) = ui.allocate_exact_size(vec2(20.0, 42.0), Sense::hover());
            ui.painter().circle_filled(pos2(dot.left() + 6.0, dot.top() + 21.0), 5.0, p.folder_dot(folder.color_slot));
            ui.vertical(|ui| {
                look::item(ui, p, i == 0, &folder.name, &small, keys, |ui| {
                    if look::named_button(ui, p, "Edit", &format!("Edit {}", folder.name), Kind::Plain, true, "").clicked() {
                        state.renaming_folder_id = Some(folder.id.clone());
                        state.rename_folder_name = folder.name.clone();
                        state.folder_scope = folder.scope;
                        state.focus_rename_requested = true;
                        state.show_folder_creator = false;
                        state.error = None;
                    }
                    if look::named_button(ui, p, "Delete", &format!("Delete {}", folder.name), Kind::Plain, true, "You can undo this").clicked() {
                        actions.push(UiAction::FolderDelete(folder.id.clone()));
                    }
                });
            });
        });
    }
    ui.add_space(14.0);
    if state.show_folder_creator {
        folder_form(ui, p, view, state, None, actions);
    } else if state.renaming_folder_id.is_none() && look::button(ui, p, "New folder", Kind::Main, true, "").clicked() {
        state.show_folder_creator = true;
        state.folder_scope = FolderScope::Shared;
        state.new_folder_color = (view.folders.folders.len() % usize::from(FOLDER_COLOR_SLOTS)) as u8;
        state.error = None;
        ui.memory_mut(|m| m.request_focus(Id::new(SCRATCHPAD_FOLDER_INPUT_ID)));
    }
}

/// The boxes for a new folder, or for the one being changed.
fn folder_form(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut ScratchpadUiState, old: Option<&Folder>, actions: &mut Vec<UiAction>) {
    let (id, name) = match old {
        Some(_) => (Id::new(SCRATCHPAD_FOLDER_RENAME_ID), &mut state.rename_folder_name),
        None => (Id::new(SCRATCHPAD_FOLDER_INPUT_ID), &mut state.new_folder_name),
    };
    if std::mem::take(&mut state.focus_rename_requested) {
        ui.memory_mut(|m| m.request_focus(id));
    }
    look::field_name(ui, p, "Name", "");
    let width = ui.available_width().min(320.0) - 1.0;
    let typed = look::field(ui, p, id, name, "Folder name", "Like Ideas", width);
    let name = name.trim().to_owned();
    look::field_name(ui, p, "Use it for", "");
    buttons(ui, |ui| {
        for (scope, says) in USED_FOR {
            if look::choice(ui, p, says, state.folder_scope == scope, says).clicked() {
                state.folder_scope = scope;
            }
        }
    });
    if old.is_none() {
        look::field_name(ui, p, "Color", "");
        look::colors(ui, p, &mut state.new_folder_color);
    }
    let same = |f: &&Folder| f.name.trim().to_lowercase() == name.to_lowercase() && f.scope.matches(state.folder_scope);
    let taken = view.folders.folders.iter().filter(|f| old.is_none_or(|o| o.id != f.id)).any(|f| same(&f));
    ui.add_space(12.0);
    if taken {
        look::wrong(ui, p, "You already have a folder with that name.");
        ui.add_space(8.0);
    }
    let ready = !name.is_empty() && !taken;
    let enter = typed.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    buttons(ui, |ui| {
        if (look::button(ui, p, "Save folder", Kind::Main, ready, "").clicked() || enter) && ready {
            match old {
                None => actions.push(UiAction::FolderCreate { name, scope: state.folder_scope, color_slot: state.new_folder_color }),
                Some(old) => {
                    if old.scope != state.folder_scope {
                        actions.push(UiAction::FolderSetScope { id: old.id.clone(), scope: state.folder_scope });
                    }
                    actions.push(UiAction::FolderRename { id: old.id.clone(), name });
                }
            }
        }
        if look::button(ui, p, "Cancel", Kind::Plain, true, "").clicked() {
            state.show_folder_creator = false;
            state.renaming_folder_id = None;
            state.error = None;
        }
    });
    ui.add_space(12.0);
}

// ---- Tasks ----

const DUE_TIP: &str = "A date like 2026-12-24, today, tomorrow, or any words, like next sprint";

pub(super) fn tasks(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut TasksUiState, actions: &mut Vec<UiAction>) {
    ui.spacing_mut().item_spacing.y = 0.0;
    look::room_tabs(ui, p, view, crate::app::room_tabs(Page::Tasks, InsightsTab::Overview, DictionaryTab::Dictionary, false), actions);
    if look::head(ui, p, "Things to do", "Tasks", &[("Options", "Tasks options (Ctrl+,)", Kind::Plain, true)])[0].clicked() {
        look::toggle_options(view, FeatureWindow::Tasks, actions);
    }
    ui.add_space(4.0);
    look::note(ui, p, "Yours, the ones from calls, and the checklists in your notes.");
    ui.add_space(14.0);
    if let Some(said) = tasks_undo_message(state.last_undo.as_ref()) {
        match look::undo_bar(ui, p, &said) {
            Some(true) => actions.push(UiAction::TasksUndo),
            Some(false) => actions.push(UiAction::TasksDismissUndo),
            None => {}
        }
    }
    let row = ui.scope(|ui| add_task(ui, p, state, actions));
    view.tour_registry.track("tasks.add", &row.response);
    ui.add_space(18.0);

    let counts = task_filter_counts(view.unified_tasks);
    buttons(ui, |ui| {
        for (filter, name, count) in [
            (TaskFilter::Open, "Open", counts.open),
            (TaskFilter::Done, "Done", counts.done),
            (TaskFilter::All, "All", counts.all),
            (TaskFilter::Meetings, "Meetings", counts.meetings),
            (TaskFilter::Scratchpad, "Notes", counts.scratchpad),
            (TaskFilter::Manual, "Added by you", counts.manual),
        ] {
            if look::choice(ui, p, &format!("{name} {count}"), state.filter == filter, name).clicked() {
                state.filter = filter;
            }
        }
    });
    ui.add_space(GAP);
    let id = Id::new(TASKS_SEARCH_ID);
    if std::mem::take(&mut state.focus_search_requested) {
        ui.memory_mut(|m| m.request_focus(id));
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        let clear = if state.search.is_empty() { 0.0 } else { look::SYMBOL + GAP };
        let room = ui.available_width() - clear;
        look::field(ui, p, id, &mut state.search, "Find a task (Ctrl+F)", "Find a task, a call or a note", room - 1.0);
        if clear > 0.0 && look::symbol(ui, p, Icon::Close, "Clear the search", None, true).clicked() {
            state.search.clear();
        }
    });
    ui.add_space(6.0);

    let shown = filter_unified_tasks(view.unified_tasks, state.filter, &state.search);
    let list = ui.scope(|ui| {
        if shown.is_empty() {
            ui.add_space(8.0);
            look::note(ui, p, match (view.unified_tasks.is_empty(), state.search.trim().is_empty()) {
                (true, _) => "No tasks yet. Add one above. Tasks from your calls and notes show up here by themselves.",
                (_, false) => "No task has these words. Try fewer, or look under All.",
                _ if state.filter == TaskFilter::Open => "Nothing left to do.",
                _ => "No tasks here.",
            });
        }
        let today = crate::storage::local_today_ymd();
        for (i, task) in shown.iter().enumerate() {
            if i > 0 {
                let (x, y) = (ui.max_rect().x_range(), ui.cursor().top());
                ui.painter().hline(x, y, Stroke::new(1.0_f32, p.line_soft()));
            }
            ui.push_id(&task.key, |ui| task_row(ui, p, task, today, state, actions));
        }
    });
    view.tour_registry.track("tasks.list", &list.response);

    let finished = view.tasks_store.tasks.iter().filter(|t| t.done).count();
    if finished > 0 {
        ui.add_space(16.0);
        let tip = "Tasks from calls and notes stay. You can undo this.";
        if look::button(ui, p, &format!("Clear {} you added", plural(finished, "finished task")), Kind::Plain, true, tip).clicked() {
            actions.push(UiAction::TasksClearCompleted);
        }
    }
    ui.add_space(18.0);
}

fn add_task(ui: &mut Ui, p: &Palette, state: &mut TasksUiState, actions: &mut Vec<UiAction>) {
    let w = ui.available_width();
    let one_row = w >= 620.0;
    let mut add = false;
    let enter = |ui: &Ui, resp: &Response| resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let rest = 160.0 + 170.0 + look::row_width(ui, &["Add"]) + GAP * 3.0;
    buttons(ui, |ui| {
        let typed = look::field(ui, p, Id::new(TASKS_QUICK_ADD_ID), &mut state.new_task_text, "New task", "Add a task", if one_row { w - rest } else { w } - 1.0);
        add |= enter(ui, &typed);
        priority(ui, p, "look-task-priority", &mut state.new_task_priority);
        let due = look::field(ui, p, Id::new(TASKS_DUE_INPUT_ID), &mut state.new_task_due, "Due date or words", "Due, like today", 169.0).on_hover_text(DUE_TIP);
        add |= enter(ui, &due);
        add |= look::named_button(ui, p, "Add", "Add task", Kind::Main, !state.new_task_text.trim().is_empty(), "").clicked();
    });
    if add && !state.new_task_text.trim().is_empty() {
        let due_date = (!state.new_task_due.trim().is_empty()).then(|| state.new_task_due.clone());
        actions.push(UiAction::TaskAdd { text: state.new_task_text.clone(), priority: state.new_task_priority, due_date });
    }
    if let Some(why) = state.error.as_deref().filter(|_| state.editing_task_id.is_none()) {
        ui.add_space(8.0);
        look::wrong(ui, p, why);
    }
}

fn priority(ui: &mut Ui, p: &Palette, id: &str, now: &mut TaskPriority) {
    let says = |level: TaskPriority| match level {
        TaskPriority::High => "High priority",
        TaskPriority::Normal => "Normal priority",
        TaskPriority::Low => "Low priority",
    };
    look::pick(ui, p, id, "Priority", says(*now), 160.0, |ui| {
        for level in [TaskPriority::High, TaskPriority::Normal, TaskPriority::Low] {
            if ui.selectable_label(*now == level, says(level)).clicked() {
                *now = level;
            }
        }
    });
}

fn task_row(ui: &mut Ui, p: &Palette, task: &UnifiedTask, today: (i32, u32, u32), state: &mut TasksUiState, actions: &mut Vec<UiAction>) {
    if let Some(id) = task.standalone_id.filter(|id| state.editing_task_id == Some(*id)) {
        return edit_task(ui, p, id, task, state, actions);
    }
    let jump = task_jump_action(&task.source);
    let (says, name) = if jump.is_some() { ("Open source", format!("Open source of {}", task.text)) } else { ("Edit", format!("Edit {}", task.text)) };
    let mut small: Vec<String> = Vec::new();
    small.extend(match task.priority {
        TaskPriority::High => Some("High priority".to_owned()),
        TaskPriority::Low => Some("Low priority".to_owned()),
        TaskPriority::Normal => None,
    });
    small.push(match (&task.source, task.source_label.split_once(": ")) {
        (TaskSource::Manual, _) => "Added by you".to_owned(),
        (_, Some((_, title))) => format!("From {title}"),
        _ => "From a note without a name".to_owned(),
    });
    let due = task.due_date.as_deref().map(str::trim).unwrap_or_default();
    let mut late = false;
    match classify_due_date(Some(due), task.done, today) {
        DueStatus::Overdue => {
            late = true;
            small.insert(0, format!("Late, was due {}", look::friendly_time(due)));
        }
        DueStatus::DueToday => small.insert(0, "Due today".to_owned()),
        DueStatus::UpcomingIso => small.insert(0, format!("Due {}", look::friendly_time(due))),
        DueStatus::Freeform => small.insert(0, due.to_owned()),
        DueStatus::None => {}
    }
    ui.add_space(5.0);
    let keys = look::row_width(ui, &[says]);
    let words = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if look::tick(ui, p, task.done, &task.text) {
            actions.push(UiAction::TaskToggle(task.key.clone()));
        }
        // The tick has room under it already.
        ui.add_space(-6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.spacing_mut().interact_size.y = 18.0;
            ui.add_space(30.0);
            if late {
                let ink = Palette::ensure_text_aa(p.rec, p.bg, p.fg);
                ui.label(RichText::new(small.remove(0)).size(13.5).color(ink));
                ui.label(RichText::new(" · ").size(13.5).color(p.muted));
            }
            ui.label(RichText::new(small.join(" · ")).size(13.5).color(p.muted));
        });
    };
    let mut pressed = false;
    look::beside(ui, keys, 200.0, words, |ui| pressed = look::named_button(ui, p, says, &name, Kind::Plain, true, "").clicked());
    ui.add_space(9.0);
    if pressed {
        match (jump, task.standalone_id) {
            (Some(jump), _) => actions.push(jump),
            (None, Some(id)) => {
                state.editing_task_id = Some(id);
                state.edit_session = state.edit_session.wrapping_add(1);
                state.edit_text = task.text.clone();
                state.edit_due = task.due_date.clone().unwrap_or_default();
                state.edit_priority = task.priority;
                state.focus_edit_requested = true;
                state.error = None;
            }
            _ => {}
        }
    }
}

fn edit_task(ui: &mut Ui, p: &Palette, id: u64, task: &UnifiedTask, state: &mut TasksUiState, actions: &mut Vec<UiAction>) {
    ui.add_space(12.0);
    let words = Id::new(TASKS_EDIT_TEXT_ID);
    if std::mem::take(&mut state.focus_edit_requested) {
        ui.memory_mut(|m| m.request_focus(words));
    }
    let enter = |ui: &Ui, resp: &Response| resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let mut save = false;
    let w = ui.available_width();
    buttons(ui, |ui| {
        let one_row = w >= 560.0;
        let typed = look::field(ui, p, words, &mut state.edit_text, "Task", "What to do", if one_row { w - 330.0 - GAP * 2.0 } else { w } - 1.0);
        save |= enter(ui, &typed);
        priority(ui, p, "look-task-edit-priority", &mut state.edit_priority);
        let due = look::field(ui, p, Id::new(TASKS_EDIT_DUE_ID), &mut state.edit_due, "Due date or words", "Due, like today", 169.0).on_hover_text(DUE_TIP);
        save |= enter(ui, &due);
    });
    if let Some(why) = &state.error {
        ui.add_space(8.0);
        look::wrong(ui, p, why);
    }
    ui.add_space(10.0);
    let ready = !state.edit_text.trim().is_empty();
    let mut close = false;
    buttons(ui, |ui| {
        save |= look::button(ui, p, "Save task", Kind::Main, ready, "").clicked();
        close = look::button(ui, p, "Cancel", Kind::Plain, true, "Leave it as it was (Esc)").clicked();
        if look::button(ui, p, "Delete task", Kind::Plain, true, "You can undo this").clicked() {
            actions.push(UiAction::TaskDelete(id));
        }
    });
    ui.add_space(12.0);
    if save && ready {
        if state.edit_priority != task.priority {
            actions.push(UiAction::TaskSetPriority { id, priority: state.edit_priority });
        }
        let due_date = (!state.edit_due.trim().is_empty()).then(|| state.edit_due.clone());
        actions.push(UiAction::TaskUpdate { id, text: state.edit_text.clone(), due_date });
    } else if close {
        state.editing_task_id = None;
        state.edit_session = state.edit_session.wrapping_add(1);
        state.edit_text.clear();
        state.edit_due.clear();
        state.error = None;
    }
}
