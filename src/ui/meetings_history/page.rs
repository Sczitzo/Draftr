//! Meet as drawn for Command deck and the Line: Start on top, a slim list of calls, and the open
//! call beside it. A small window shows one of the two at a time.
//!
//! Only the arrangement lives here. What a button does, how a call is found, copied or jumped into,
//! and what is saved is the same code Original uses.
use super::*;
use crate::ui::{
    feature_options,
    look_pages::{self as look, Kind, GAP},
    FeatureWindow, MeetPart,
};
use eframe::egui::{Key, Shape, WidgetInfo, WidgetType};

const TITLE: &str = "Remember the whole call";
const PLAIN: &str = "Meetings";
/// Room for the list beside an open call.
const WIDE: f32 = 640.0;
const LIST: f32 = 196.0;
const SEAM: f32 = 22.0;

pub(super) fn render(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut MeetingUiState, actions: &mut Vec<UiAction>) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let is_live = state.active || state.summarizing;
    state.confirm_discard &= state.active;
    if is_live && !state.browse_archive_during_live {
        state.part = MeetPart::Calls;
        scroll(ui, "look-meet-live", |ui| live(ui, p, view, state, actions));
        return;
    }
    let (shown, open) = matched_meetings(state);
    match (state.part, open) {
        (MeetPart::Templates, _) => return scroll(ui, "look-meet-templates", |ui| templates(ui, p, view, state, actions)),
        (MeetPart::Make, Some(open)) => return scroll(ui, "look-meet-make", |ui| make(ui, p, view, state, open, actions)),
        _ => state.part = MeetPart::Calls,
    }
    if ui.available_width() >= WIDE {
        top(ui, p, view, state, is_live, actions);
        news(ui, p, state, actions);
        if state.notes.is_empty() {
            no_calls_yet(ui, p, view);
            return;
        }
        let (w, h) = (ui.available_width(), ui.available_height());
        let list_w = if state.hide_list { 0.0 } else { LIST + SEAM };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if !state.hide_list {
                column(ui, LIST, h, |ui| {
                    find(ui, p, view, state, shown.len(), actions);
                    scroll_rows(ui, |ui| rows(ui, p, view, state, &shown, is_live));
                });
                let x = ui.cursor().left() + SEAM * 0.5;
                ui.painter().vline(x, ui.max_rect().top()..=ui.max_rect().top() + h, Stroke::new(1.0_f32, p.line_soft()));
                ui.add_space(SEAM);
            }
            column(ui, w - list_w, h, |ui| {
                // Each call starts at its own top.
                let id = open.map(|i| state.notes[i].id);
                scroll(ui, ("look-meet-call", id), |ui| match open {
                    Some(open) => call(ui, p, view, state, open, true, actions),
                    None => no_match(ui, p, view, state),
                });
            });
        });
        return;
    }
    let reading = state.compact_detail_open || state.jump_to_timestamp_secs.is_some();
    match open {
        Some(open) if reading => {
            let id = state.notes[open].id;
            scroll(ui, ("look-meet-call", Some(id)), |ui| {
                if is_live {
                    running(ui, p, view, state, actions);
                }
                news(ui, p, state, actions);
                call(ui, p, view, state, open, false, actions);
            });
        }
        _ => {
            state.compact_detail_open = false;
            scroll(ui, "look-meet-start", |ui| {
                top(ui, p, view, state, is_live, actions);
                news(ui, p, state, actions);
                if state.notes.is_empty() {
                    no_calls_yet(ui, p, view);
                    return;
                }
                ask(ui, p, view, state, None, actions);
                look::part(ui, p, "Past calls");
                find(ui, p, view, state, shown.len(), actions);
                if shown.is_empty() {
                    no_match(ui, p, view, state);
                }
                rows(ui, p, view, state, &shown, is_live);
            });
        }
    }
}

fn scroll(ui: &mut Ui, id: impl std::hash::Hash, add: impl FnOnce(&mut Ui)) {
    ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
        // Room for the scroll bar, so it never covers a button.
        ui.set_max_width(ui.available_width() - 14.0);
        ui.set_width(ui.available_width());
        add(ui);
        ui.add_space(18.0);
    });
}

fn scroll_rows(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ScrollArea::vertical().id_salt("look-meet-list").auto_shrink([false, false]).show(ui, add);
}

fn column(ui: &mut Ui, w: f32, h: f32, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(vec2(w, h), Layout::top_down(Align::Min), |ui| {
        ui.set_width(w);
        ui.set_max_width(w);
        add(ui);
    });
}

fn buttons<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        ui.set_row_height(look::TALL);
        add(ui)
    })
}

fn boxed(ui: &mut Ui, p: &Palette, add: impl FnOnce(&mut Ui)) {
    ui.add_space(12.0);
    Frame::default().fill(p.surface).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(16, 14)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

fn text(ui: &mut Ui, p: &Palette, words: &str) {
    ui.add(Label::new(RichText::new(words).size(15.5).line_height(Some(23.0)).color(p.fg)).wrap().selectable(true));
}

fn name_of(note: &MeetingNote) -> &str {
    let name = note.title.trim();
    if name.is_empty() { "Untitled call" } else { name }
}

fn how_long(secs: u64) -> String {
    if secs < 60 { format!("{secs} s") } else { format!("{} min", (secs + 30) / 60) }
}

fn plural(n: usize, one: &str) -> String {
    format!("{} {one}{}", format_count(n), if n == 1 { "" } else { "s" })
}

// ---- Start ----

/// The title and everything you set before a call. While a call is running, how to get back to it.
fn top(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut MeetingUiState, is_live: bool, actions: &mut Vec<UiAction>) {
    if is_live {
        return running(ui, p, view, state, actions);
    }
    // In a small window Options goes with the other buttons, not on a line of its own.
    let small = ui.available_width() < 560.0;
    let options = ("Options", "Meeting options (Ctrl+,)", Kind::Plain, true);
    let mut open_options = look::head(ui, p, TITLE, PLAIN, if small { &[] } else { std::slice::from_ref(&options) }).iter().any(Response::clicked);
    ui.add_space(2.0);
    look::note(ui, p, "I listen here on your PC. No bot joins the call.");
    ui.add_space(12.0);
    let row = buttons(ui, |ui| {
        if look::button(ui, p, "Start meeting", Kind::Main, true, "Take notes on a call or a talk in the room").clicked() {
            state.browsed_other_during_live = false;
            actions.push(UiAction::MeetingStart);
        }
        let on = state.include_system_audio;
        let says = if on { "Computer sound is on" } else { "Computer sound is off" };
        let tip = "On: I hear you and everyone in the call. Off: I hear only your mic.";
        if look::choice(ui, p, says, on, tip).clicked() {
            state.include_system_audio = !on;
            actions.push(UiAction::MeetingToggleSystemAudio(!on));
        }
        let now = template_name(view, &state.selected_template_id).to_owned();
        look::pick(ui, p, "look-meet-template", "Summary template", &now, if small { 150.0 } else { 220.0 }, |ui| {
            if let Some(id) = template_list(ui, view, &state.selected_template_id) {
                state.selected_template_id = id;
            }
            if ui.selectable_label(false, "Add or delete templates").clicked() {
                state.part = MeetPart::Templates;
            }
        });
        if !state.mic_in_menu {
            feature_options::render_engine_quick_chips(ui, p, view, FeatureWindow::Meetings, true, false, actions);
        }
        open_options |= small && look::named_button(ui, p, options.0, options.1, options.2, true, "").clicked();
    });
    if open_options {
        look::toggle_options(view, FeatureWindow::Meetings, actions);
    }
    view.tour_registry.track("meetings.record", &row.response);
    status(ui, p, state, actions);
    ui.add_space(18.0);
}

fn template_name<'a>(view: &'a UiView<'_>, id: &str) -> &'a str {
    view.meeting_templates.iter().find(|t| t.id == id).map_or("General Sync", |t| t.name.as_str())
}

/// Every template to pick from, and the one that was picked.
fn template_list(ui: &mut Ui, view: &UiView<'_>, now: &str) -> Option<String> {
    let mut picked = None;
    for t in view.meeting_templates {
        if ui.selectable_label(t.id == now, &t.name).on_hover_text(&t.description).clicked() {
            picked = Some(t.id.clone());
        }
    }
    picked
}

/// Anything Draftr has to say about the recording that isn't on the page already.
fn status(ui: &mut Ui, p: &Palette, state: &MeetingUiState, actions: &mut Vec<UiAction>) {
    let says = state.status_text.trim();
    // "Recording mic audio…" and the like only repeat the title.
    if says.is_empty() || says.ends_with('…') {
        return;
    }
    ui.add_space(10.0);
    look::note(ui, p, says);
    let lower = says.to_ascii_lowercase();
    if lower.contains("local ai") || lower.contains("ollama") {
        ui.add_space(6.0);
        open_ai_settings(ui, p, actions);
    }
}

fn open_ai_settings(ui: &mut Ui, p: &Palette, actions: &mut Vec<UiAction>) {
    if look::button(ui, p, "Open speech and AI settings", Kind::Plain, true, "").clicked() {
        actions.push(UiAction::GoSettingsSection(SettingsSection::VoiceAi));
    }
}

/// While you look at past calls, the one being recorded stays one click away.
fn running(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut MeetingUiState, actions: &mut Vec<UiAction>) {
    let says = if state.active { format!("Recording, {}", format_timer(state.elapsed_secs)) } else { "Writing your summary".to_owned() };
    let row = buttons(ui, |ui| {
        ui.label(RichText::new(says).font(look::semibold(16.0)).color(p.fg));
        if look::button(ui, p, "Back to the recording", Kind::Main, true, "").clicked() {
            state.browse_archive_during_live = false;
        }
        if state.active && look::button(ui, p, "Stop and summarize", Kind::Plain, true, "").clicked() {
            state.browse_archive_during_live = false;
            actions.push(UiAction::MeetingStopAndSummarize);
        }
    });
    view.tour_registry.track("meetings.record", &row.response);
    ui.add_space(18.0);
}

/// A finished summary, or something to undo. These stay in place while the call below scrolls.
fn news(ui: &mut Ui, p: &Palette, state: &mut MeetingUiState, actions: &mut Vec<UiAction>) {
    if let Some(ready) = state.ready_banner_note_id {
        let pick = if state.notes.iter().any(|n| n.id == ready) { look::said_bar(ui, p, "Your summary is ready.", "Read it") } else { Some(false) };
        if pick == Some(true) {
            state.selected_meeting_id = Some(ready);
            state.compact_detail_open = true;
        }
        if pick.is_some() {
            state.ready_banner_note_id = None;
        }
    }
    if let Some(gone) = &state.last_deleted_note {
        match look::undo_bar(ui, p, &format!("Deleted {}", name_of(gone))) {
            Some(true) => actions.push(UiAction::MeetingUndoDelete),
            Some(false) => state.last_deleted_note = None,
            None => {}
        }
    }
    let open = state.selected_meeting_id;
    if let Some(edit) = state.undo_speaker.clone().filter(|e| Some(e.note_id) == open) {
        match look::undo_bar(ui, p, "Changed who said that part.") {
            Some(true) => actions.push(UiAction::MeetingChangeSpeaker(edit)),
            Some(false) => state.undo_speaker = None,
            None => {}
        }
    }
    if state.undo_speaker_rename.as_ref().is_some_and(|(id, _, _)| Some(*id) == open) {
        match look::undo_bar(ui, p, "Renamed that voice in the whole call.") {
            Some(true) => actions.push(UiAction::MeetingUndoSpeakerRename),
            Some(false) => state.undo_speaker_rename = None,
            None => {}
        }
    }
}

fn no_calls_yet(ui: &mut Ui, p: &Palette, view: &UiView<'_>) {
    look::part(ui, p, "Past calls");
    let says = look::note(ui, p, "Nothing here yet. After a call you get a summary, a task list and everything that was said, all kept on this PC.");
    view.tour_registry.register("meetings.empty", says.rect);
    view.tour_registry.track("meetings.list", &says);
    view.tour_registry.track("meetings.reader", &says);
}

// ---- The list ----

fn find(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut MeetingUiState, shown: usize, actions: &mut Vec<UiAction>) {
    let adding = Id::new("look-meet-new-folder");
    let w = ui.available_width();
    let slim = w < 380.0;
    let row = buttons(ui, |ui| {
        let clear = if state.filter.is_empty() { 0.0 } else { look::SYMBOL + GAP };
        let room = if slim { w } else { w - 170.0 - GAP } - clear;
        look::field(ui, p, Id::new(MEETINGS_SEARCH_ID), &mut state.filter, "Find a call by name or words (Ctrl+F)", "Find a call", room - 1.0);
        if clear > 0.0 && look::symbol(ui, p, Icon::Close, "Clear the search", None, true).clicked() {
            state.filter.clear();
        }
        if !slim {
            folders_shown(ui, p, view, state, adding, 170.0);
        }
    });
    if slim {
        ui.add_space(GAP);
        folders_shown(ui, p, view, state, adding, w - 1.0);
    }
    view.tour_registry.track("meetings.list", &row.response);
    if ui.ctx().data(|d| d.get_temp(adding)).unwrap_or(false) {
        new_folder(ui, p, adding, FolderScope::Meetings, actions);
    }
    ui.add_space(8.0);
    let total = state.notes.len();
    let count = if shown == total { plural(total, "call") } else { format!("{} of {}", format_count(shown), plural(total, "call")) };
    ui.label(RichText::new(count).size(12.5).color(p.muted));
    ui.add_space(4.0);
}

fn folders_shown(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut MeetingUiState, adding: Id, width: f32) {
    let folders = view.folders.folders_for_scope(FolderScope::Meetings);
    let in_folder = |id: Option<&str>| state.notes.iter().filter(|n| id.is_none() || n.folder_id.as_deref() == id).count();
    let all = format!("All folders ({})", in_folder(None));
    let named: Vec<_> = folders.iter().map(|f| (f.id.clone(), format!("{} ({})", f.name, in_folder(Some(&f.id))), p.folder_dot(f.color_slot))).collect();
    let now = named.iter().find(|f| Some(&f.0) == state.selected_folder_id.as_ref()).map_or("All folders", |f| f.1.as_str());
    look::pick(ui, p, "look-meet-folder", "Show calls in", now, width, |ui| {
        if ui.selectable_label(state.selected_folder_id.is_none(), &all).clicked() {
            state.selected_folder_id = None;
        }
        for (id, name, dot) in &named {
            if dotted(ui, *dot, state.selected_folder_id.as_ref() == Some(id), name) {
                state.selected_folder_id = Some(id.clone());
            }
        }
        if ui.selectable_label(false, "New folder").clicked() {
            ui.ctx().data_mut(|d| d.insert_temp(adding, true));
        }
    });
}

/// A folder in a dropdown, with its color.
fn dotted(ui: &mut Ui, dot: Color32, on: bool, name: &str) -> bool {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (r, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 4.0, dot);
        ui.selectable_label(on, name).clicked()
    })
    .inner
}

fn new_folder(ui: &mut Ui, p: &Palette, open: Id, scope: FolderScope, actions: &mut Vec<UiAction>) {
    let (name_id, color_id) = (open.with("name"), open.with("color"));
    let mut name = ui.ctx().data(|d| d.get_temp::<String>(name_id)).unwrap_or_default();
    let mut color = ui.ctx().data(|d| d.get_temp::<u8>(color_id)).unwrap_or(0);
    let mut close = false;
    ui.add_space(8.0);
    let room = ui.available_width().min(260.0) - 1.0;
    let typed = look::field(ui, p, name_id.with("box"), &mut name, "Folder name", "Folder name", room);
    let enter = typed.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for slot in 0..5_u8 {
            let (r, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
            ui.painter().circle_filled(r.center(), 7.0, p.folder_dot(slot));
            if color == slot || resp.has_focus() {
                ui.painter().circle_stroke(r.center(), 11.0, Stroke::new(if resp.has_focus() { 2.5_f32 } else { 1.5 }, p.fg));
            }
            resp.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, color == slot, format!("Color {}", slot + 1)));
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                color = slot;
            }
        }
    });
    ui.add_space(6.0);
    let ready = !name.trim().is_empty();
    buttons(ui, |ui| {
        if (look::button(ui, p, "Add folder", Kind::Plain, ready, "").clicked() || enter) && ready {
            actions.push(UiAction::FolderCreate { name: name.trim().to_owned(), scope, color_slot: color });
            close = true;
        }
        close |= look::button(ui, p, "Cancel", Kind::Plain, true, "").clicked();
    });
    if close {
        name.clear();
    }
    ui.ctx().data_mut(|d| {
        d.insert_temp(open, !close);
        d.insert_temp(name_id, name);
        d.insert_temp(color_id, color);
    });
}

fn rows(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut MeetingUiState, shown: &[usize], is_live: bool) {
    let folders = view.folders.folders_for_scope(FolderScope::Meetings);
    // Beside an open call the list shows which one it is.
    let beside = ui.available_width() <= LIST;
    let mut picked = None;
    for &i in shown {
        let note = &state.notes[i];
        let left = (0..note.action_items.len()).filter(|&n| !note.action_items[n].trim().is_empty() && !note.is_action_item_completed(n)).count();
        let folder = note.folder_id.as_deref().and_then(|id| folders.iter().find(|f| f.id == id)).map(|f| f.name.as_str());
        let mut small = vec![look::friendly_time(&note.ts), how_long(note.duration_secs)];
        small.extend(note.incomplete.then(|| "Incomplete".to_owned()));
        small.extend((left > 0).then(|| format!("{left} to do")));
        small.extend(folder.map(str::to_owned));
        small.retain(|s| !s.is_empty());
        let small = small.join(" · ");
        let on = beside && state.selected_meeting_id == Some(note.id);
        if look::slim_row(ui, p, name_of(note), &small, on, &format!("{}. {small}", name_of(note))).clicked() {
            picked = Some(note.id);
        }
        ui.add_space(2.0);
    }
    if let Some(id) = picked {
        state.selected_meeting_id = Some(id);
        state.compact_detail_open = true;
        state.jump_to_timestamp_secs = None;
        state.browsed_other_during_live |= is_live;
    }
}

fn no_match(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut MeetingUiState) {
    let find = state.filter.trim().to_owned();
    let says = if find.is_empty() { "No calls in this folder yet.".to_owned() } else { format!("No call has \"{find}\" in it. Try fewer words.") };
    let says = look::note(ui, p, &says);
    view.tour_registry.register("meetings.filtered", says.rect);
    view.tour_registry.track("meetings.reader", &says);
    ui.add_space(10.0);
    buttons(ui, |ui| {
        if !find.is_empty() && look::button(ui, p, "Clear the search", Kind::Plain, true, "").clicked() {
            state.filter.clear();
        }
        if state.selected_folder_id.is_some() && look::button(ui, p, "Show all folders", Kind::Plain, true, "").clicked() {
            state.selected_folder_id = None;
        }
    });
}

// ---- One call ----

fn call(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut MeetingUiState, at: usize, wide: bool, actions: &mut Vec<UiAction>) {
    let id = state.notes[at].id;
    buttons(ui, |ui| {
        if wide {
            let says = if state.hide_list { "Show list" } else { "Hide list" };
            if look::button(ui, p, says, Kind::Plain, true, "").clicked() {
                state.hide_list = !state.hide_list;
            }
        } else if look::button(ui, p, "All calls", Kind::Plain, true, "Back to all calls (Esc)").clicked() {
            state.compact_detail_open = false;
            state.jump_to_timestamp_secs = None;
        }
        let tip = if state.skill_running { "I'm still making something" } else { "An email, the decisions, open questions and more from this call" };
        if look::button(ui, p, "Make something", Kind::Plain, !state.skill_running, tip).clicked() {
            state.part = MeetPart::Make;
        }
        if look::button(ui, p, "Delete call", Kind::Plain, true, "You can undo this").clicked() {
            actions.push(UiAction::MeetingDelete(id.to_string()));
        }
    });
    ui.add_space(14.0);
    title(ui, p, state, at, actions);
    ui.add_space(4.0);
    about(ui, p, view, state, at, actions);
    for says in [state.notes[at].incomplete.then_some(crate::file_import::INCOMPLETE_WARNING), needs_speaker_review(&state.notes[at]).then_some(SPEAKER_REVIEW)] {
        if let Some(says) = says {
            ui.add_space(8.0);
            ui.add(Label::new(RichText::new(says).font(look::semibold(14.0)).color(p.fg)).wrap());
        }
    }
    ui.add_space(12.0);
    ask(ui, p, view, state, Some(id), actions);
    made(ui, p, state, at, actions);
    ui.add_space(18.0);

    let tab_id = Id::new(("meeting_card_tab", id));
    let mut tab = ui.ctx().data(|d| d.get_temp(tab_id)).unwrap_or(if state.expanded_transcripts.contains(&id.to_string()) {
        MeetingDetailTab::Transcript
    } else {
        MeetingDetailTab::Summary
    });
    if state.jump_to_timestamp_secs.is_some() {
        tab = MeetingDetailTab::Transcript;
    }
    let words = |t: &str| plural(t.split_whitespace().count(), "word");
    let tabs = buttons(ui, |ui| {
        let note = &state.notes[at];
        for (to, name, tip) in [
            (MeetingDetailTab::Summary, "Summary", "What it was about, and your tasks".to_owned()),
            (MeetingDetailTab::Transcript, "Transcript", words(&note.effective_transcript())),
            (MeetingDetailTab::MyNotes, "My notes", if note.my_notes.trim().is_empty() { "Nothing yet".to_owned() } else { words(&note.my_notes) }),
        ] {
            if look::choice(ui, p, name, tab == to, &tip).clicked() && tab != to {
                tab = to;
                state.jump_to_timestamp_secs = None;
            }
        }
    });
    if tab == MeetingDetailTab::Transcript {
        state.expanded_transcripts.insert(id.to_string());
    } else {
        state.expanded_transcripts.remove(&id.to_string());
    }
    ui.ctx().data_mut(|d| d.insert_temp(tab_id, tab));
    view.tour_registry.track("meetings.reader", &tabs.response);
    ui.add_space(14.0);
    match tab {
        MeetingDetailTab::Summary => summary(ui, p, view, state, at, actions),
        MeetingDetailTab::Transcript => transcript(ui, p, state, at, actions),
        MeetingDetailTab::MyNotes => my_notes(ui, p, state, at, actions),
    }
}

/// The call's name. Click it and type: it is saved when you press Enter or click away.
fn title(ui: &mut Ui, p: &Palette, state: &mut MeetingUiState, at: usize, actions: &mut Vec<UiAction>) {
    let id = state.notes[at].id;
    let renaming = state.renaming_title_id == Some(id);
    let mut name = if renaming { state.rename_title_buf.clone() } else { state.notes[at].title.clone() };
    let box_id = Id::new(("meeting_rename_title", id));
    let hint = RichText::new("Name this call").font(look::semibold(24.0)).color(p.muted);
    // A long name goes on to a second line. Enter saves it instead of adding one.
    let edit = TextEdit::multiline(&mut name).id(box_id).font(look::semibold(24.0)).text_color(p.fg).desired_rows(1).return_key(None);
    let resp = ui.add(edit.hint_text(hint).frame(false).margin(Margin::symmetric(0, 4)).desired_width(f32::INFINITY));
    if resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
        resp.surrender_focus();
    }
    look::name_it(ui, box_id, "Call name");
    if resp.changed() {
        state.renaming_title_id = Some(id);
        state.rename_title_buf = name.replace(['\n', '\r'], " ");
    }
    if resp.has_focus() || resp.hovered() {
        let line = if resp.has_focus() { Stroke::new(2.0_f32, p.accent) } else { Stroke::new(1.0_f32, p.muted) };
        ui.painter().hline(resp.rect.x_range(), resp.rect.bottom(), line);
    }
    // Saved on Enter, on a click elsewhere, and when the box is simply gone.
    if !ui.memory(|m| m.has_focus(box_id)) && state.renaming_title_id == Some(id) {
        state.renaming_title_id = None;
        let name = state.rename_title_buf.trim().to_owned();
        if !name.is_empty() && name != state.notes[at].title {
            state.notes[at].title = name.clone();
            actions.push(UiAction::MeetingRenameTitle { note_id: id, title: name });
        }
    }
    resp.on_hover_text("Click to rename");
}

fn about(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut MeetingUiState, at: usize, actions: &mut Vec<UiAction>) {
    let note = &state.notes[at];
    let heard = if note.loopback_used { "your mic and computer sound" } else { "your mic only" };
    let says = [look::friendly_time(&note.ts), how_long(note.duration_secs), heard.to_owned()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
    let (id, folder) = (note.id, note.folder_id.clone());
    let folders = view.folders.folders_for_scope(FolderScope::Meetings);
    let now = folders.iter().find(|f| Some(&f.id) == folder.as_ref()).map_or("No folder", |f| f.name.as_str());
    let mut picked = None;
    let words = |ui: &mut Ui| {
        ui.add_space(9.0);
        look::note(ui, p, &says);
    };
    look::beside(ui, 170.0, 220.0, words, |ui| {
        look::pick(ui, p, ("look-meet-call-folder", id), "Folder", now, 170.0, |ui| {
            if ui.selectable_label(folder.is_none(), "No folder").clicked() {
                picked = Some(None);
            }
            for f in &folders {
                if dotted(ui, p.folder_dot(f.color_slot), folder.as_ref() == Some(&f.id), &f.name) {
                    picked = Some(Some(f.id.clone()));
                }
            }
        });
    });
    if let Some(folder_id) = picked {
        state.notes[at].folder_id = folder_id.clone();
        actions.push(UiAction::MeetingSetFolder { note_id: id, folder_id });
    }
}

fn summary(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut MeetingUiState, at: usize, actions: &mut Vec<UiAction>) {
    let id = state.notes[at].id;
    let has_words = !state.notes[at].effective_transcript().trim().is_empty();
    let free = !state.active && !state.summarizing;
    let empty = state.notes[at].summary.trim().is_empty();
    let template = state.notes[at].template_id.clone().unwrap_or_else(|| "general-sync".to_owned());
    buttons(ui, |ui| {
        look::pick(ui, p, ("look-meet-call-template", id), "Template for this call", template_name(view, &template), 190.0, |ui| {
            if let Some(template_id) = template_list(ui, view, &template) {
                state.notes[at].template_id = Some(template_id.clone());
                state.template_changed_note_id = Some(id);
                actions.push(UiAction::MeetingSetTemplate { note_id: id, template_id });
            }
            if ui.selectable_label(false, "Add or delete templates").clicked() {
                state.part = MeetPart::Templates;
            }
        });
        let again = if empty {
            "Write the summary"
        } else if resummarize_label(&state.notes[at].summary) == "Retry summary" {
            "Try the summary again"
        } else {
            "Summarize again"
        };
        let tip = if !has_words { "There are no words to summarize" } else if free { "" } else { "Wait until the meeting that is running is done" };
        if look::button(ui, p, again, Kind::Plain, free && has_words, tip).clicked() {
            state.template_changed_note_id = None;
            actions.push(UiAction::MeetingResummarize(id));
        }
        if look::button(ui, p, "Copy summary", Kind::Plain, true, "").clicked() {
            actions.push(UiAction::CopyText(format_meeting_summary_copy(&state.notes[at]), "Copied summary"));
        }
    });
    if state.template_changed_note_id == Some(id) {
        ui.add_space(8.0);
        look::note(ui, p, &format!("You picked {}. Press the button beside it to use it on this call.", template_name(view, &template)));
    }
    ui.add_space(14.0);
    let note = &state.notes[at];
    if empty {
        look::note(ui, p, "No summary yet.");
    } else {
        text(ui, p, note.summary.trim());
    }
    let real: Vec<usize> = (0..note.action_items.len()).filter(|&i| !note.action_items[i].trim().is_empty()).collect();
    if real.is_empty() {
        return;
    }
    let done = real.iter().filter(|&&i| note.is_action_item_completed(i)).count();
    look::part(ui, p, &format!("Tasks, {done} of {} done", real.len()));
    for i in real {
        if look::tick(ui, p, note.is_action_item_completed(i), note.action_items[i].trim()) {
            actions.push(UiAction::MeetingToggleActionItem { note_id: id, item_index: i });
        }
    }
    ui.add_space(8.0);
    if look::button(ui, p, "Copy tasks", Kind::Plain, true, "").clicked() {
        actions.push(UiAction::CopyText(format_meeting_action_items_copy(note), "Copied action items"));
    }
}

fn my_notes(ui: &mut Ui, p: &Palette, state: &mut MeetingUiState, at: usize, actions: &mut Vec<UiAction>) {
    let id = state.notes[at].id;
    let resp = look::lines(ui, p, Id::new(("meeting_my_notes", id)), &mut state.notes[at].my_notes, "My notes on this call", "Anything you want to remember", 8);
    if resp.changed() {
        // Notes typed on another call a moment ago are saved before these take their place.
        if let Some((note_id, my_notes, _)) = state.dirty_my_notes.take().filter(|d| d.0 != id) {
            actions.push(UiAction::MeetingSetMyNotes { note_id, my_notes });
        }
        state.dirty_my_notes = Some((id, state.notes[at].my_notes.clone(), std::time::Instant::now()));
    }
    let unsaved = state.dirty_my_notes.as_ref().is_some_and(|d| d.0 == id);
    if resp.lost_focus() && unsaved {
        state.dirty_my_notes = None;
        actions.push(UiAction::MeetingSetMyNotes { note_id: id, my_notes: state.notes[at].my_notes.clone() });
    }
    ui.add_space(8.0);
    look::note(ui, p, if unsaved { "Saving" } else { "Saved as you type. I use these in the summary and when you ask about this call." });
}

// ---- Asking ----

/// `call` is the open one. Without it the question goes to every call.
fn ask(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut MeetingUiState, call: Option<u64>, actions: &mut Vec<UiAction>) {
    let qa = view.meeting_qa;
    let all = call.is_none() || state.ask_all_meetings;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        let room = ui.available_width() - look::row_width(ui, &["Ask"]) - GAP - 1.0;
        let hint = if all { "Ask about any call" } else { "Ask about this call" };
        let typed = look::field(ui, p, Id::new(MEETING_ASK_INPUT_ID), &mut state.ask_input, "Your question", hint, room);
        let enter = typed.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let ready = !qa.running && !state.ask_input.trim().is_empty();
        let tip = if ready || qa.running { "" } else { "Type a question first" };
        if (look::button(ui, p, "Ask", Kind::Plain, ready, tip).clicked() || enter) && ready {
            state.closed_answer = None;
            actions.push(UiAction::MeetingAsk { meeting_id: call.filter(|_| !all), question: state.ask_input.trim().to_owned() });
        }
    });
    if call.is_some() && state.notes.len() > 1 {
        ui.add_space(4.0);
        if look::tick(ui, p, state.ask_all_meetings, "Search all my calls") {
            state.ask_all_meetings = !state.ask_all_meetings;
        }
    }
    if qa.running {
        ui.add_space(12.0);
        if look::working(ui, p, if qa.meeting_id.is_some() { "Looking through this call" } else { "Looking through your calls" }) {
            actions.push(UiAction::MeetingCancelAsk);
        }
    }
    if state.closed_answer == Some(qa.version) {
        return;
    }
    if let Some(error) = qa.error.as_deref() {
        boxed(ui, p, |ui| {
            ui.add(Label::new(RichText::new(error).size(14.5).color(p.rec)).wrap());
            ui.add_space(10.0);
            if look::button(ui, p, "Close", Kind::Plain, true, "").clicked() {
                state.closed_answer = Some(qa.version);
            }
        });
    }
    if !qa.answer.trim().is_empty() {
        boxed(ui, p, |ui| answer(ui, p, qa, state, actions));
    }
}

fn answer(ui: &mut Ui, p: &Palette, qa: &crate::engine::MeetingQaState, state: &mut MeetingUiState, actions: &mut Vec<UiAction>) {
    if !qa.question.trim().is_empty() {
        ui.add(Label::new(RichText::new(qa.question.trim()).font(look::semibold(15.5)).color(p.fg)).wrap());
        ui.add_space(2.0);
    }
    look::note(ui, p, if qa.used_llm { "Answered by the AI on this PC" } else { "The parts that match your words. No AI was used." });
    let notice = resolve_qa_review_notice(qa, &state.notes);
    if let Some(notice) = notice.as_deref() {
        ui.add_space(6.0);
        ui.add(Label::new(RichText::new(notice).font(look::semibold(14.0)).color(p.fg)).wrap());
    }
    ui.add_space(8.0);
    text(ui, p, answer_without_notice(&qa.answer, notice.as_deref()));
    ui.add_space(12.0);
    buttons(ui, |ui| {
        if let Some((id, secs)) = go_to(ui, p, &qa.answer).and_then(|secs| resolve_citation_jump(secs, qa.meeting_id, &qa.passages, &state.notes, state.selected_meeting_id)) {
            trigger_citation_jump(ui.ctx(), state, id, secs);
        }
        if look::button(ui, p, "Copy answer", Kind::Plain, true, "").clicked() {
            actions.push(UiAction::CopyText(format_qa_answer_copy(&qa.answer, notice.as_deref()), "Copied answer"));
        }
        if look::button(ui, p, "Close answer", Kind::Plain, true, "").clicked() {
            state.closed_answer = Some(qa.version);
        }
    });
}

/// A button for each moment the words point at, and the one that was pressed.
fn go_to(ui: &mut Ui, p: &Palette, words: &str) -> Option<u64> {
    let mut picked = None;
    for secs in meeting_qa::unique_cited_seconds(words) {
        if look::button(ui, p, &format!("Go to {}", meeting_qa::format_timestamp(secs)), Kind::Plain, true, "Read what was said then").clicked() {
            picked = Some(secs);
        }
    }
    picked
}

// ---- Making something ----

fn make(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut MeetingUiState, at: usize, actions: &mut Vec<UiAction>) {
    if look::head(ui, p, "What should I make?", PLAIN, &[("Back to the call", "Back to the call", Kind::Plain, true)])[0].clicked() {
        state.part = MeetPart::Calls;
    }
    ui.add_space(if ui.available_width() < 560.0 { 8.0 } else { 2.0 });
    look::note(ui, p, &format!("From {}. It's made on this PC.", name_of(&state.notes[at])));
    ui.add_space(10.0);
    let keys = look::row_width(ui, &["Make it"]);
    for (i, skill) in view.meeting_skills.iter().enumerate() {
        let small = if skill.multi_meeting { format!("{} Uses your recent calls too.", skill.description.trim()) } else { skill.description.trim().to_owned() };
        look::item(ui, p, i == 0, &skill.name, &small, keys, |ui| {
            if look::named_button(ui, p, "Make it", &format!("Make {}", skill.name), Kind::Plain, !state.skill_running, "").clicked() {
                state.part = MeetPart::Calls;
                state.compact_detail_open = true;
                actions.push(UiAction::MeetingRunSkill { note_id: state.notes[at].id, skill_id: skill.id.clone() });
            }
        });
    }
}

/// What was made from this call: being written, failed, or done.
fn made(ui: &mut Ui, p: &Palette, state: &mut MeetingUiState, at: usize, actions: &mut Vec<UiAction>) {
    let id = state.notes[at].id;
    if state.skill_note_id.is_some_and(|owner| owner != id) {
        return;
    }
    if state.skill_running {
        ui.add_space(12.0);
        let says = match state.skill_progress {
            Some((part, parts)) if part > 0 && parts > 1 => format!("Reading the call, part {part} of {parts}"),
            _ => "Making it".to_owned(),
        };
        if look::working(ui, p, &says) {
            actions.push(UiAction::MeetingCancelSkill);
        }
    }
    if let Some(error) = state.skill_error.clone() {
        boxed(ui, p, |ui| {
            ui.add(Label::new(RichText::new(&error).size(14.5).color(p.rec)).wrap());
            ui.add_space(10.0);
            buttons(ui, |ui| {
                open_ai_settings(ui, p, actions);
                if look::button(ui, p, "Close", Kind::Plain, true, "").clicked() {
                    state.skill_error = None;
                }
            });
        });
    }
    let Some((name, words)) = state.skill_output.clone() else { return };
    let incomplete = state.skill_source_incomplete || state.notes[at].incomplete;
    let unchecked = state.skill_source_unreviewed_speakers || meeting_qa::note_has_unreviewed_remote_speakers(&state.notes[at]);
    boxed(ui, p, |ui| {
        ui.add(Label::new(RichText::new(&name).font(look::semibold(15.5)).color(p.fg)).wrap());
        if let Some(notice) = meeting_qa::review_notice_for_flags(incomplete, unchecked) {
            ui.add_space(6.0);
            ui.add(Label::new(RichText::new(notice).font(look::semibold(14.0)).color(p.fg)).wrap());
        }
        ui.add_space(8.0);
        text(ui, p, &words);
        ui.add_space(12.0);
        buttons(ui, |ui| {
            if let Some(secs) = go_to(ui, p, &words) {
                trigger_citation_jump(ui.ctx(), state, id, secs);
            }
            let copy = reviewed_copy_for_flags(incomplete, unchecked, words.clone());
            if look::button(ui, p, "Copy", Kind::Plain, true, "").clicked() {
                actions.push(UiAction::CopyText(copy.clone(), "Copied skill output"));
            }
            if look::button(ui, p, "Send to Prompt Lab", Kind::Plain, true, "").clicked() {
                actions.push(UiAction::TransformSendToLab(copy));
            }
            if look::button(ui, p, "Close", Kind::Plain, true, "").clicked() {
                state.skill_output = None;
                state.skill_source_incomplete = false;
                state.skill_source_unreviewed_speakers = false;
            }
        });
    });
}

fn templates(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut MeetingUiState, actions: &mut Vec<UiAction>) {
    if look::head(ui, p, "Summary templates", PLAIN, &[("Back to Meet", "Back to Meet", Kind::Plain, true)])[0].clicked() {
        state.part = MeetPart::Calls;
    }
    ui.add_space(if ui.available_width() < 560.0 { 8.0 } else { 2.0 });
    look::note(ui, p, "A template says which parts a summary has.");
    ui.add_space(12.0);
    if state.custom_template_open {
        new_template(ui, p, state, actions);
    } else if look::button(ui, p, "New template", Kind::Main, true, "").clicked() {
        state.custom_template_open = true;
    }
    ui.add_space(10.0);
    let keys = look::row_width(ui, &["Delete"]);
    for (i, t) in view.meeting_templates.iter().enumerate() {
        let small = if t.builtin { t.description.trim().to_owned() } else { t.sections.join(", ") };
        look::item(ui, p, i == 0, &t.name, &small, if t.builtin { 0.0 } else { keys }, |ui| {
            if !t.builtin && look::named_button(ui, p, "Delete", &format!("Delete {}", t.name), Kind::Plain, true, "").clicked() {
                actions.push(UiAction::MeetingDeleteCustomTemplate(t.id.clone()));
            }
        });
    }
}

fn new_template(ui: &mut Ui, p: &Palette, state: &mut MeetingUiState, actions: &mut Vec<UiAction>) {
    let room = ui.available_width();
    look::field_name(ui, p, "Name", "");
    look::field(ui, p, Id::new("look-meet-template-name"), &mut state.custom_template_name, "Template name", "Sprint review", room);
    look::field_name(ui, p, "Parts, with commas between", "");
    look::field(ui, p, Id::new("look-meet-template-parts"), &mut state.custom_template_sections, "Parts, with commas between", "Wins, Blockers, Next steps", room);
    look::field_name(ui, p, "Anything else I should know?", "");
    look::lines(ui, p, Id::new(MEETING_TEMPLATE_INSTR_ID), &mut state.custom_template_instructions, "Instructions", "Keep it to half a page", 2);
    let (used, most) = (state.custom_template_instructions.chars().count(), meeting_qa::MAX_TEMPLATE_INSTRUCTIONS_CHARS);
    let long_name = state.custom_template_name.trim().chars().count() > meeting_qa::MAX_TEMPLATE_NAME_CHARS;
    let says = if long_name { format!("Keep the name under {} letters.", meeting_qa::MAX_TEMPLATE_NAME_CHARS + 1) } else { format!("{used} of {most} letters") };
    ui.add_space(6.0);
    ui.label(RichText::new(says).size(12.5).color(if long_name || used > most { p.rec } else { p.muted }));
    ui.add_space(10.0);
    let ready = !state.custom_template_name.trim().is_empty() && !long_name && used <= most;
    buttons(ui, |ui| {
        if look::button(ui, p, "Save template", Kind::Main, ready, if ready { "" } else { "Give it a name first" }).clicked() {
            actions.push(UiAction::MeetingAddCustomTemplate {
                name: state.custom_template_name.trim().to_owned(),
                sections: state.custom_template_sections.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect(),
                instructions: state.custom_template_instructions.trim().to_owned(),
            });
        }
        if look::button(ui, p, "Cancel", Kind::Plain, true, "").clicked() {
            state.custom_template_open = false;
        }
    });
    ui.add_space(8.0);
}

// ---- The transcript ----

fn transcript(ui: &mut Ui, p: &Palette, state: &mut MeetingUiState, at: usize, actions: &mut Vec<UiAction>) {
    let id = state.notes[at].id;
    let words = crate::file_import::label_copy(state.notes[at].incomplete, state.notes[at].effective_transcript());
    let turns = crate::meeting::coalesce_transcript_turns(&state.notes[at].segments);
    let jump = state.jump_to_timestamp_secs;
    let there = jump.and_then(|secs| find_best_turn_for_timestamp(&turns, secs));
    who_spoke(ui, p, state, at, &turns, there);
    buttons(ui, |ui| {
        if look::button(ui, p, "Copy transcript", Kind::Plain, !words.trim().is_empty(), "").clicked() {
            actions.push(UiAction::CopyText(words.clone(), "Copied transcript"));
        }
        if let Some(secs) = jump {
            if look::button(ui, p, &format!("Stop showing {}", meeting_qa::format_timestamp(secs)), Kind::Plain, true, "").clicked() {
                state.jump_to_timestamp_secs = None;
            }
        }
    });
    ui.add_space(12.0);
    if turns.is_empty() {
        match state.notes[at].transcript.trim() {
            "" => _ = look::note(ui, p, "There is no transcript for this call."),
            words => text(ui, p, words),
        }
        return;
    }
    let moved = Id::new(("meeting_jump_scrolled", id));
    let scroll_there = jump.is_some() && jump != ui.ctx().data(|d| d.get_temp::<Option<u64>>(moved).flatten());
    for (i, turn) in turns.iter().enumerate() {
        let here = there == Some(i);
        let back = ui.painter().add(Shape::Noop);
        let who = turn.display_label_with_names(&state.notes[at].speaker_names);
        let row = ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (time, _) = ui.allocate_exact_size(vec2(56.0, 30.0), Sense::hover());
            ui.painter().text(time.left_top() + vec2(8.0, 10.0), egui::Align2::LEFT_TOP, format_segment_ts(turn.start_ms), FontId::monospace(12.5), if here { p.fg } else { p.muted });
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                ui.add_space(7.0);
                let yours = turn.speaker == Speaker::Microphone;
                let says = if yours { format!("Rename {who}") } else { format!("Change speaker for this turn, {who}") };
                let name = ui.add(Label::new(RichText::new(&who).font(look::semibold(14.5)).color(if yours { p.accent } else { p.fg })).selectable(false).sense(Sense::click()));
                name.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &says));
                if name.hovered() || name.has_focus() {
                    ui.painter().hline(name.rect.x_range(), name.rect.bottom(), Stroke::new(if name.has_focus() { 2.0_f32 } else { 1.0 }, p.fg));
                }
                if name.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(if yours { "Rename" } else { "Not them? Change who this is" }).clicked() {
                    let open = state.speaker_picker == Some((id, i));
                    let base = turn.display_label();
                    state.speaker_picker = (!open).then_some((id, i));
                    state.renaming_speaker = (!open).then(|| (id, base.clone(), if who == base { String::new() } else { who.clone() }));
                }
                ui.add_space(2.0);
                text(ui, p, &turn.text);
                if state.speaker_picker == Some((id, i)) {
                    whose_voice(ui, p, state, at, turn, &who, actions);
                }
                ui.add_space(9.0);
            });
        });
        if here {
            ui.painter().set(back, Shape::rect_filled(row.response.rect, CornerRadius::same(10), p.surface));
        }
        if here && scroll_there {
            row.response.scroll_to_me(Some(Align::Center));
            ui.ctx().data_mut(|d| d.insert_temp(moved, jump));
        }
    }
}

/// Name a voice in the whole call, or say this one part was someone else.
fn whose_voice(ui: &mut Ui, p: &Palette, state: &mut MeetingUiState, at: usize, turn: &TranscriptTurn, who: &str, actions: &mut Vec<UiAction>) {
    let id = state.notes[at].id;
    let mut close = false;
    if let Some((_, base, name)) = state.renaming_speaker.as_mut() {
        look::field_name(ui, p, "This voice is", "");
        buttons(ui, |ui| {
            let typed = look::field(ui, p, Id::new(("look-meet-voice", id)), name, &format!("Name for {who}"), "Alex", ui.available_width().min(200.0));
            let enter = typed.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if look::button(ui, p, "Rename everywhere", Kind::Plain, true, "Leave the box empty to take the name off").clicked() || enter {
                actions.push(UiAction::MeetingRenameSpeaker { note_id: id, default_label: base.clone(), display_name: name.trim().to_owned() });
                close = true;
            }
        });
    } else {
        // Esc closed it.
        close = true;
    }
    if turn.speaker != Speaker::Microphone {
        look::field_name(ui, p, "Or change only this part to", "");
    } else {
        ui.add_space(8.0);
    }
    buttons(ui, |ui| {
        for target in [None, Some(1), Some(2), Some(3), Some(4)] {
            if turn.speaker == Speaker::Microphone || target == turn.speaker_id {
                continue;
            }
            let note = &state.notes[at];
            let base = target.map_or_else(|| "System".to_owned(), |n| format!("Speaker {n}"));
            let name = note.resolve_speaker_name(&base);
            let says = if name == base { base } else { format!("{name} ({base})") };
            if look::button(ui, p, &says, Kind::Plain, true, "").clicked() {
                actions.push(UiAction::MeetingChangeSpeaker(crate::meeting::SpeakerChange {
                    note_id: id,
                    original: turn.seg_indices.iter().map(|&i| (i, note.segments[i].clone())).collect(),
                    names: note.speaker_names.clone(),
                    target,
                }));
            }
        }
        close |= look::button(ui, p, "Cancel", Kind::Plain, true, "").clicked();
    });
    if close {
        state.speaker_picker = None;
        state.renaming_speaker = None;
    }
}

/// A bar for each voice shows when it spoke. Click one to read what was said then.
fn who_spoke(ui: &mut Ui, p: &Palette, state: &mut MeetingUiState, at: usize, turns: &[TranscriptTurn], there: Option<usize>) {
    if turns.len() < 2 {
        return;
    }
    let note = &state.notes[at];
    let end = |t: &TranscriptTurn| t.seg_indices.iter().map(|&i| note.segments[i].end_ms).max().unwrap_or(0).max(t.start_ms);
    let whole = turns.iter().map(end).max().unwrap_or(0).max(1) as f32;
    let mut voices: Vec<String> = Vec::new();
    for t in turns {
        let base = t.display_label();
        if !voices.contains(&base) {
            voices.push(base);
        }
    }
    let id = note.id;
    let mut jump = None;
    for base in &voices {
        let who = note.resolve_speaker_name(base);
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
        let name = look::fit(ui, &who, FontId::proportional(13.0), p.fg, 84.0);
        ui.painter().galley(pos2(rect.left(), rect.center().y - name.size().y * 0.5), name, p.fg);
        let track = Rect::from_min_max(pos2(rect.left() + 94.0, rect.center().y - 7.0), pos2(rect.right(), rect.center().y + 7.0));
        ui.painter().rect_filled(track, CornerRadius::same(4), p.surface);
        let x = |ms: u64| track.left() + track.width() * (ms as f32 / whole).min(1.0);
        let mine: Vec<(usize, Rect)> = turns
            .iter()
            .enumerate()
            .filter(|(_, t)| t.display_label() == *base)
            .map(|(i, t)| {
                let left = x(t.start_ms).min(track.right() - 3.0);
                (i, Rect::from_min_max(pos2(left, track.top()), pos2(x(end(t)).max(left + 3.0), track.bottom())))
            })
            .collect();
        let away = |bar: &Rect, x: f32| (bar.left() - x).max(x - bar.right()).max(0.0);
        let near = |x: f32| mine.iter().min_by(|a, b| away(&a.1, x).total_cmp(&away(&b.1, x))).map(|m| m.0);
        let pointed = resp.hover_pos().and_then(|at| near(at.x));
        for (i, bar) in &mine {
            let ink = if pointed == Some(*i) || there == Some(*i) { p.fg } else if base == "You" { p.accent } else { p.muted };
            ui.painter().rect_filled(*bar, CornerRadius::same(2), ink);
        }
        if resp.has_focus() {
            ui.painter().rect_stroke(rect, CornerRadius::same(4), Stroke::new(2.0_f32, p.fg), StrokeKind::Inside);
        }
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, format!("When {who} spoke, {}", plural(mine.len(), "time"))));
        let tip = pointed.map_or(String::new(), |i| format!("{who} at {}", format_segment_ts(turns[i].start_ms)));
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text_at_pointer(tip);
        if resp.clicked() {
            // From the keyboard, each press goes to the next time this voice spoke.
            let next = || mine.iter().map(|m| m.0).find(|i| there.is_none_or(|t| *i > t)).or(mine.first().map(|m| m.0));
            jump = resp.interact_pointer_pos().and_then(|at| near(at.x)).or_else(next).map(|i| turns[i].start_ms / 1000);
        }
    }
    ui.add_space(12.0);
    if let Some(secs) = jump {
        trigger_citation_jump(ui.ctx(), state, id, secs);
    }
}

// ---- While a call is running ----

fn live(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut MeetingUiState, actions: &mut Vec<UiAction>) {
    let past = format!("Past calls ({})", state.notes.len());
    let mut keys = Vec::new();
    if state.active && !state.confirm_discard {
        keys.push(("Stop and summarize", "Stop and summarize", Kind::Main, true));
    }
    if !state.confirm_discard {
        keys.push(("Cancel", if state.active { "Cancel this recording" } else { "Stop writing the summary. Your transcript is kept" }, Kind::Plain, true));
    }
    if !state.notes.is_empty() && !state.confirm_discard {
        keys.push((past.as_str(), "Look at past calls. This one keeps running", Kind::Plain, true));
    }
    let clock = format_timer(state.elapsed_secs);
    let (title, plain) = if state.active { (clock.as_str(), "Recording") } else { ("Writing your summary", PLAIN) };
    let top = ui.scope(|ui| look::head(ui, p, title, plain, &keys));
    view.tour_registry.track("meetings.record", &top.response);
    view.tour_registry.register("meetings.busy", top.response.rect);
    let hit = |label: &str| keys.iter().position(|k| k.0 == label).is_some_and(|i| top.inner[i].clicked());
    if hit("Stop and summarize") {
        actions.push(UiAction::MeetingStopAndSummarize);
    }
    if hit("Cancel") {
        if state.active {
            state.confirm_discard = true;
        } else {
            actions.push(UiAction::MeetingCancel);
        }
    }
    if hit(&past) {
        state.browse_archive_during_live = true;
        state.browsed_other_during_live = true;
    }
    if state.confirm_discard {
        ui.add_space(4.0);
        buttons(ui, |ui| {
            ui.label(RichText::new("Throw this recording away?").font(look::semibold(16.0)).color(p.fg));
            if look::button(ui, p, "Throw it away", Kind::Main, true, "").clicked() {
                state.confirm_discard = false;
                actions.push(UiAction::MeetingCancel);
            }
            if look::button(ui, p, "Keep recording", Kind::Plain, true, "").clicked() {
                state.confirm_discard = false;
            }
        });
    }
    ui.add_space(8.0);
    if state.active {
        levels(ui, p, state);
        ui.add_space(10.0);
        look::note(ui, p, if state.mic_muted_for_dictation {
            "You're dictating, so I leave your voice out of these notes right now."
        } else {
            "You can still dictate. I leave your voice out of these notes while you do."
        });
    } else {
        look::note(ui, p, "Everything that was said is kept. This can take a moment.");
    }
    status(ui, p, state, actions);
    ui.add_space(14.0);

    let w = ui.available_width();
    let wide = w >= 560.0;
    // What is left of the window, for one box or for two under each other.
    let left = ui.clip_rect().bottom() - ui.cursor().top() - 66.0;
    let tall = if wide { left.clamp(180.0, 460.0) } else { ((left - 60.0) * 0.5).clamp(120.0, 300.0) };
    if wide {
        let half = (w - 20.0) * 0.5;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 20.0;
            column(ui, half, tall, |ui| heard(ui, p, state, tall));
            column(ui, half, tall, |ui| your_notes(ui, p, state, tall, actions));
        });
    } else {
        your_notes(ui, p, state, tall, actions);
        ui.add_space(14.0);
        heard(ui, p, state, tall);
    }
}

/// Two thin bars: is your mic heard, and is the computer's sound?
fn levels(ui: &mut Ui, p: &Palette, state: &MeetingUiState) {
    let bar = |ui: &mut Ui, w: f32, name: &str, level: Option<f32>| {
        let (rect, resp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
        let says = if level.is_some() { name.to_owned() } else { format!("{name} is off") };
        let label = look::fit(ui, &says, FontId::proportional(13.0), p.muted, w * 0.6);
        let track = Rect::from_min_max(pos2(rect.left() + label.size().x + 10.0, rect.center().y - 2.0), pos2(rect.right(), rect.center().y + 2.0));
        ui.painter().galley(pos2(rect.left(), rect.center().y - label.size().y * 0.5), label, p.muted);
        let Some(level) = level else { return };
        ui.painter().rect_filled(track, CornerRadius::same(2), p.surface2);
        let on = (level * 4.2).clamp(0.0, 1.0);
        ui.painter().rect_filled(track.with_max_x(track.left() + track.width() * on), CornerRadius::same(2), p.accent);
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::ProgressIndicator, true, format!("{says}, {:.0} percent", on * 100.0)));
    };
    let w = ui.available_width();
    let system = state.include_system_audio.then_some(state.system_level);
    if w >= 460.0 {
        let half = (w - 24.0) * 0.5;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 24.0;
            bar(ui, half, "Your mic", Some(state.mic_level));
            bar(ui, half, "Computer sound", system);
        });
    } else {
        bar(ui, w, "Your mic", Some(state.mic_level));
        bar(ui, w, "Computer sound", system);
    }
}

fn small_title(ui: &mut Ui, p: &Palette, says: &str) {
    ui.label(RichText::new(says).font(look::semibold(16.0)).color(p.fg));
    ui.add_space(6.0);
}

fn your_notes(ui: &mut Ui, p: &Palette, state: &mut MeetingUiState, tall: f32, actions: &mut Vec<UiAction>) {
    small_title(ui, p, "Your notes");
    let (id, on) = (Id::new(MEETING_LIVE_NOTES_ID), state.active);
    look::pad(ui, p, id, tall, |ui| {
        let edit = TextEdit::multiline(&mut state.live_notes).id(id).interactive(on).font(FontId::proportional(15.0)).frame(false);
        let hint = RichText::new("Jot anything. It goes into the summary.").size(15.0).color(p.muted);
        if ui.add(edit.margin(Margin::symmetric(14, 12)).min_size(vec2(0.0, tall)).desired_width(f32::INFINITY).hint_text(hint)).changed() {
            actions.push(UiAction::MeetingSetLiveNotes(state.live_notes.clone()));
        }
    });
    look::name_it(ui, id, "Your notes");
}

fn heard(ui: &mut Ui, p: &Palette, state: &MeetingUiState, tall: f32) {
    small_title(ui, p, "Live transcript");
    Frame::default().fill(p.surface).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(14, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ScrollArea::vertical().id_salt("look-meet-heard").max_height(tall - 24.0).min_scrolled_height(tall - 24.0).auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
            if state.live_segments.is_empty() {
                look::note(ui, p, "Listening. The first words show up after about 25 seconds of talk.");
            }
            for seg in &state.live_segments {
                let who = match (seg.speaker, seg.speaker_id) {
                    (Speaker::Microphone, _) => "You".to_owned(),
                    (Speaker::SystemAudio, None) => "System".to_owned(),
                    (Speaker::SystemAudio, Some(n)) => format!("Speaker {n}"),
                };
                ui.label(RichText::new(format!("{who}, {}", format_segment_ts(seg.start_ms))).font(look::semibold(13.0)).color(p.muted));
                text(ui, p, seg.text.trim());
                ui.add_space(8.0);
            }
        });
    });
}
