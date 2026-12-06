//! Pure-Rust native egui renderers for the Scratchpad and My Tasks workspace screens.

use crate::engine::Phase;
use crate::scratchpad::{
    extract_checklist_lines, Folder, FolderScope, ScratchNote, ScratchpadStore, FOLDER_COLOR_SLOTS,
};
use crate::tasks::{filter_tasks, TaskFilter, TaskPriority, TaskSource, UnifiedTask};
use crate::theme::{blend, Palette};
use crate::ui::widgets::{self, Icon};
use crate::ui::{ScratchpadUiState, TasksUiState, UiAction, UiView, SCRATCHPAD_BODY_ID};
use eframe::egui::{
    self, pos2, vec2, Align, Color32, CornerRadius, FontFamily, FontId, Frame, Id, Key, Label,
    Layout, Margin, Rect, Response, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui,
};

/// Sentinel `selected_folder_id` value representing the virtual "Pinned" Scratchpad filter.
pub const PINNED_FOLDER_FILTER: &str = "__pinned__";

const SCRATCHPAD_SEARCH_ID: &str = "draftr-scratchpad-search";
const TASKS_SEARCH_ID: &str = "draftr-tasks-search";
const TASKS_QUICK_ADD_ID: &str = "draftr-tasks-quick-add";

/// Live per-filter counts for the My Tasks filter chip strip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TaskFilterCounts {
    pub open: usize,
    pub done: usize,
    pub all: usize,
    pub meetings: usize,
    pub scratchpad: usize,
    pub manual: usize,
}

/// Filter Scratchpad notes by virtual `"__pinned__"` scope, optional folder ID, and search query.
pub fn filter_scratchpad_notes<'a>(
    store: &'a ScratchpadStore,
    selected_folder_id: Option<&str>,
    query: &str,
) -> Vec<&'a ScratchNote> {
    if selected_folder_id == Some(PINNED_FOLDER_FILTER) {
        store
            .sorted_notes(None, query)
            .into_iter()
            .filter(|n| n.pinned)
            .collect()
    } else {
        store.sorted_notes(selected_folder_id, query)
    }
}

/// Count words and Unicode scalar characters in a Scratchpad note body.
pub fn note_word_and_char_counts(text: &str) -> (usize, usize) {
    let words = text.split_whitespace().count();
    let chars = text.chars().count();
    (words, chars)
}

/// Filter unified tasks using `TaskFilter` and tokenized case-insensitive search.
pub fn filter_unified_tasks<'a>(
    tasks: &'a [UnifiedTask],
    filter: TaskFilter,
    query: &str,
) -> Vec<&'a UnifiedTask> {
    filter_tasks(tasks, filter, query)
}

/// Compute counts across every My Tasks filter chip.
pub fn task_filter_counts(tasks: &[UnifiedTask]) -> TaskFilterCounts {
    let mut counts = TaskFilterCounts {
        all: tasks.len(),
        ..Default::default()
    };
    for task in tasks {
        if task.done {
            counts.done += 1;
        } else {
            counts.open += 1;
        }
        match task.source {
            TaskSource::Meeting { .. } => counts.meetings += 1,
            TaskSource::Scratchpad { .. } => counts.scratchpad += 1,
            TaskSource::Manual => counts.manual += 1,
        }
    }
    counts
}

/// Short pill badge label for a task's origin source.
pub fn task_source_badge_label(source: &TaskSource) -> &'static str {
    match source {
        TaskSource::Meeting { .. } => "Meeting",
        TaskSource::Scratchpad { .. } => "Scratchpad",
        TaskSource::Manual => "Manual",
    }
}

/// Build the 1-click jump action for non-manual task sources.
pub fn task_jump_action(source: &TaskSource) -> Option<UiAction> {
    match *source {
        TaskSource::Meeting { meeting_id, .. } => Some(UiAction::JumpToMeeting {
            meeting_id,
            timestamp_secs: None,
        }),
        TaskSource::Scratchpad { note_id, .. } => Some(UiAction::JumpToScratchNote(note_id)),
        TaskSource::Manual => None,
    }
}

/// Render the local Scratchpad voice & text notes workspace screen.
pub fn render_scratchpad(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut ScratchpadUiState,
    actions: &mut Vec<UiAction>,
) {
    let avail_w = ui.available_width();
    let wide = avail_w >= 640.0;
    let effective_create_folder = state
        .selected_folder_id
        .as_deref()
        .filter(|fid| *fid != PINNED_FOLDER_FILTER)
        .map(str::to_owned);

    // Header row
    ui.horizontal(|ui| {
        widgets::page_title(ui, p, "Scratchpad");
        ui.add_space(6.0);
        let note_count = view.scratchpad.notes.len();
        let count_lbl = if note_count == 1 {
            "1 note".to_owned()
        } else {
            format!("{note_count} notes")
        };
        widgets::badge(ui, p, &count_lbl, None);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::primary_btn(ui, p, "+ New note", true).clicked() {
                actions.push(UiAction::ScratchpadCreate {
                    folder_id: effective_create_folder.clone(),
                });
            }
        });
    });
    ui.add_space(8.0);

    let folders = view.folders.folders_for_scope(FolderScope::Scratchpad);
    let filtered_notes =
        filter_scratchpad_notes(view.scratchpad, state.selected_folder_id.as_deref(), &state.filter);

    // Inline folder creator drawer when toggled
    if state.show_folder_creator {
        render_folder_creator_card(ui, p, state, actions);
        ui.add_space(8.0);
    }

    if wide {
        let gap = 12.0_f32;
        let left_w = (avail_w * 0.33).clamp(220.0, 268.0);
        let right_w = (avail_w - left_w - gap).max(320.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;

            // Left pane: folders, search, and notes list
            ui.allocate_ui_with_layout(
                vec2(left_w, 0.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(left_w);
                    ui.set_max_width(left_w);
                    widgets::elevated_card(ui, p, false, Margin::symmetric(12, 12), |ui| {
                        render_scratchpad_search(ui, p, state);
                        ui.add_space(8.0);
                        render_folder_filter_pills(ui, p, view, &folders, state, actions);
                        ui.add_space(8.0);
                        widgets::hline_soft(ui, p);
                        ui.add_space(8.0);
                        render_notes_vertical_list(ui, p, view, &filtered_notes, state, actions);
                    });
                },
            );

            // Right pane: rich note editor
            ui.allocate_ui_with_layout(
                vec2(right_w, 0.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(right_w);
                    ui.set_max_width(right_w);
                    render_scratchpad_editor_pane(
                        ui,
                        p,
                        view,
                        &folders,
                        state,
                        &effective_create_folder,
                        actions,
                    );
                },
            );
        });
    } else {
        // Compact (<640px): stacked folder pills + search + horizontal note selector strip, then editor
        widgets::elevated_card(ui, p, false, Margin::symmetric(12, 10), |ui| {
            render_scratchpad_search(ui, p, state);
            ui.add_space(6.0);
            render_folder_filter_pills(ui, p, view, &folders, state, actions);
            ui.add_space(8.0);
            render_notes_compact_strip(ui, p, view, &filtered_notes, state, actions);
        });
        ui.add_space(10.0);
        render_scratchpad_editor_pane(
            ui,
            p,
            view,
            &folders,
            state,
            &effective_create_folder,
            actions,
        );
    }
}

fn render_folder_creator_card(
    ui: &mut Ui,
    p: &Palette,
    state: &mut ScratchpadUiState,
    actions: &mut Vec<UiAction>,
) {
    widgets::elevated_card(ui, p, true, Margin::symmetric(14, 10), |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("New folder").size(13.0).strong().color(p.fg));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if close_icon_btn(ui, p, None, 24.0, "Cancel new folder").clicked() {
                    state.show_folder_creator = false;
                    state.error = None;
                }
            });
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            let input_w = (ui.available_width() - 210.0).clamp(140.0, 260.0);
            let resp = ui.add(
                TextEdit::singleline(&mut state.new_folder_name)
                    .desired_width(input_w)
                    .hint_text("Folder name (e.g. Engineering, Ideas)…"),
            );
            // Color slot picker dots using WCAG-AA p.folder_dot(slot)
            for slot in 0..FOLDER_COLOR_SLOTS {
                let selected = state.new_folder_color % FOLDER_COLOR_SLOTS == slot;
                let dot_col = p.folder_dot(slot);
                let (r, dot_resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                if selected {
                    ui.painter().circle_stroke(r.center(), 9.0, Stroke::new(1.8_f32, p.accent));
                }
                ui.painter().circle_filled(r.center(), 5.5, dot_col);
                if dot_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Choose folder color")
                    .clicked()
                {
                    state.new_folder_color = slot;
                }
            }
            let can_create = !state.new_folder_name.trim().is_empty();
            let submit = (resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                || widgets::primary_btn(ui, p, "Create", can_create).clicked();
            if submit && can_create {
                actions.push(UiAction::FolderCreate {
                    name: state.new_folder_name.clone(),
                    scope: FolderScope::Shared,
                    color_slot: state.new_folder_color % FOLDER_COLOR_SLOTS,
                });
            }
        });
        if let Some(err) = &state.error {
            ui.add_space(4.0);
            ui.label(RichText::new(err).size(12.0).color(p.rec));
        }
    });
}

fn render_scratchpad_search(ui: &mut Ui, p: &Palette, state: &mut ScratchpadUiState) {
    Frame::default()
        .fill(p.bg)
        .stroke(Stroke::new(1.0_f32, p.line_soft()))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (icon_r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                widgets::draw_icon(ui.painter(), icon_r, Icon::Search, p.faint);
                let clear_reserve = if state.filter.is_empty() { 4.0 } else { 24.0 };
                let input_w = (ui.available_width() - clear_reserve).max(60.0);
                ui.add(
                    TextEdit::singleline(&mut state.filter)
                        .id(Id::new(SCRATCHPAD_SEARCH_ID))
                        .hint_text("Search notes…")
                        .frame(false)
                        .desired_width(input_w),
                );
                if !state.filter.is_empty() && close_icon_btn(ui, p, None, 24.0, "Clear search").clicked() {
                    state.filter.clear();
                }
            });
        });
}

fn render_folder_filter_pills(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    folders: &[&Folder],
    state: &mut ScratchpadUiState,
    actions: &mut Vec<UiAction>,
) {
    let pinned_count = view.scratchpad.notes.iter().filter(|n| n.pinned).count();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
        if filter_chip(
            ui,
            p,
            "All",
            Some(view.scratchpad.notes.len()),
            None,
            state.selected_folder_id.is_none(),
        )
        .clicked()
        {
            state.selected_folder_id = None;
        }
        if filter_chip(
            ui,
            p,
            "Pinned",
            Some(pinned_count),
            None,
            state.selected_folder_id.as_deref() == Some(PINNED_FOLDER_FILTER),
        )
        .clicked()
        {
            state.selected_folder_id = Some(PINNED_FOLDER_FILTER.to_owned());
        }
        for folder in folders {
            let active = state.selected_folder_id.as_deref() == Some(folder.id.as_str());
            let count = view
                .scratchpad
                .notes
                .iter()
                .filter(|n| n.folder_id.as_deref() == Some(folder.id.as_str()))
                .count();
            let chip = filter_chip(
                ui,
                p,
                &folder.name,
                Some(count),
                Some(p.folder_dot(folder.color_slot)),
                active,
            );
            if chip.clicked() {
                state.selected_folder_id = Some(folder.id.clone());
            }
            chip.context_menu(|ui| {
                if ui.button("Delete folder").clicked() {
                    actions.push(UiAction::FolderDelete(folder.id.clone()));
                    ui.close_menu();
                }
            });
        }
        if filter_chip(ui, p, "+ Folder", None, None, state.show_folder_creator)
            .on_hover_text("Create a new folder")
            .clicked()
        {
            state.show_folder_creator = !state.show_folder_creator;
            state.error = None;
        }
    });
}

fn render_notes_vertical_list(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    notes: &[&ScratchNote],
    state: &mut ScratchpadUiState,
    actions: &mut Vec<UiAction>,
) {
    if notes.is_empty() {
        ui.add_space(6.0);
        ui.label(
            RichText::new(if view.scratchpad.notes.is_empty() {
                "No notes yet. Click + New note to start."
            } else {
                "No notes match this filter."
            })
            .size(12.5)
            .color(p.muted),
        );
        return;
    }

    ScrollArea::vertical()
        .id_salt("scratchpad_notes_list")
        .max_height(430.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for note in notes {
                let selected = state.selected_note_id == Some(note.id);
                let fill = if selected {
                    blend(p.surface, p.accent, if p.dark { 0.18 } else { 0.11 })
                } else {
                    p.bg
                };
                let stroke = if selected {
                    Stroke::new(1.2_f32, p.accent)
                } else {
                    Stroke::new(1.0_f32, p.line_soft())
                };
                let row_resp = Frame::default()
                    .fill(fill)
                    .stroke(stroke)
                    .corner_radius(CornerRadius::same(9))
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            if let Some(fid) = note.folder_id.as_deref() {
                                if let Some(folder) = view.folders.find(fid) {
                                    let (dr, _) = ui.allocate_exact_size(vec2(8.0, 14.0), Sense::hover());
                                    ui.painter()
                                        .circle_filled(dr.center(), 3.2, p.folder_dot(folder.color_slot));
                                }
                            }
                            if note.pinned {
                                let (pr, _) = ui.allocate_exact_size(vec2(13.0, 14.0), Sense::hover());
                                widgets::draw_icon(ui.painter(), pr, Icon::Pin, p.accent);
                            }
                            let title = clip_inline(
                                if note.title.trim().is_empty() {
                                    "Untitled note"
                                } else {
                                    note.title.trim()
                                },
                                28,
                            );
                            ui.label(
                                RichText::new(title)
                                    .size(13.0)
                                    .strong()
                                    .color(p.fg),
                            );
                        });
                        let preview = note_body_preview(&note.body, 64);
                        if !preview.is_empty() {
                            ui.add_space(2.0);
                            ui.add(
                                Label::new(RichText::new(preview).size(11.5).color(p.muted)).wrap(),
                            );
                        }
                        let checklist = extract_checklist_lines(&note.body);
                        if !checklist.is_empty() {
                            let done_cnt = checklist.iter().filter(|c| c.done).count();
                            ui.add_space(3.0);
                            ui.label(
                                RichText::new(format!("Tasks: {done_cnt}/{}", checklist.len()))
                                    .size(11.0)
                                    .color(p.faint),
                            );
                        }
                    })
                    .response;
                let click_resp = ui
                    .interact(row_resp.rect, Id::new(("scratch_note_row", note.id)), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if click_resp.clicked() {
                    actions.push(UiAction::ScratchpadSelect(note.id));
                }
            }
        });
}

fn render_notes_compact_strip(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    notes: &[&ScratchNote],
    state: &mut ScratchpadUiState,
    actions: &mut Vec<UiAction>,
) {
    if notes.is_empty() {
        ui.label(
            RichText::new(if view.scratchpad.notes.is_empty() {
                "No notes yet — tap + New note to begin."
            } else {
                "No notes match this filter."
            })
            .size(12.5)
            .color(p.muted),
        );
        return;
    }

    ScrollArea::horizontal()
        .id_salt("scratchpad_compact_note_strip")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for note in notes {
                    let selected = state.selected_note_id == Some(note.id);
                    let dot = note
                        .folder_id
                        .as_deref()
                        .and_then(|fid| view.folders.find(fid))
                        .map(|f| p.folder_dot(f.color_slot));
                    let title = clip_inline(
                        if note.title.trim().is_empty() {
                            "Untitled note"
                        } else {
                            note.title.trim()
                        },
                        22,
                    );
                    if filter_chip(ui, p, &title, None, dot, selected).clicked() {
                        actions.push(UiAction::ScratchpadSelect(note.id));
                    }
                }
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn render_scratchpad_editor_pane(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    folders: &[&Folder],
    state: &mut ScratchpadUiState,
    effective_create_folder: &Option<String>,
    actions: &mut Vec<UiAction>,
) {
    let selected_note = state
        .selected_note_id
        .and_then(|id| view.scratchpad.get(id));

    let Some(note) = selected_note else {
        let card_rect = widgets::elevated_card(ui, p, false, Margin::symmetric(18, 22), |ui| {
            ui.vertical_centered(|ui| {
                let (ir, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                widgets::draw_icon(ui.painter(), ir, Icon::Scratchpad, p.faint);
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Capture quick voice & text notes")
                        .size(15.5)
                        .strong()
                        .color(p.fg),
                );
                ui.add_space(4.0);
                ui.add(
                    Label::new(
                        RichText::new(
                            "Organize thoughts into folders, add checklist items that sync to My Tasks, and run Transforms anytime.",
                        )
                        .size(13.0)
                        .color(p.muted),
                    )
                    .wrap(),
                );
                ui.add_space(12.0);
                if widgets::primary_btn(ui, p, "+ Create First Note", true).clicked() {
                    actions.push(UiAction::ScratchpadCreate {
                        folder_id: effective_create_folder.clone(),
                    });
                }
            });
        });
        view.tour_registry.register("scratchpad.editor", card_rect);
        return;
    };

    let note_id = note.id;
    let is_recording = view.snap.phase == Phase::Recording;
    let body_focused = ui
        .ctx()
        .memory(|m| m.has_focus(Id::new(SCRATCHPAD_BODY_ID)));

    widgets::elevated_card(ui, p, body_focused, Margin::symmetric(16, 14), |ui| {
        // Editor top bar: Title + Pin toggle + Folder picker
        let narrow_editor = ui.available_width() < 430.0;
        let title_resp = if narrow_editor {
            let r = ui.add(
                TextEdit::singleline(&mut state.editor_title)
                    .desired_width(f32::INFINITY)
                    .font(FontId::new(16.0, FontFamily::Name("semibold".into())))
                    .hint_text("Note title"),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                render_editor_pin_and_folder(ui, p, note, folders, actions);
            });
            r
        } else {
            let mut title_r: Option<Response> = None;
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    render_editor_pin_and_folder(ui, p, note, folders, actions);
                    let title_w = (ui.available_width() - 8.0).max(120.0);
                    title_r = Some(
                        ui.add(
                            TextEdit::singleline(&mut state.editor_title)
                                .desired_width(title_w)
                                .font(FontId::new(16.0, FontFamily::Name("semibold".into())))
                                .hint_text("Note title"),
                        ),
                    );
                });
            });
            title_r.expect("title input rendered")
        };

        ui.add_space(6.0);

        // Live metadata & Version History toggle bar
        let (words, chars) = note_word_and_char_counts(&state.editor_body);
        let checklist_count = extract_checklist_lines(&state.editor_body).len();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
            ui.label(
                RichText::new(format!("{words} words · {chars} chars"))
                    .size(11.5)
                    .color(p.muted),
            );
            if checklist_count > 0 {
                widgets::badge(
                    ui,
                    p,
                    &format!("{checklist_count} checklist"),
                    Some(p.amber),
                );
            }
            if state.dirty {
                widgets::badge(ui, p, "Saving…", Some(p.accent));
            }
            let ver_label = format!("Version History ({})", note.versions.len());
            if widgets::disclosure_btn(
                ui,
                p,
                &ver_label,
                state.show_versions,
                12.0,
                true,
                if state.show_versions { p.accent } else { p.muted },
            )
            .clicked()
            {
                state.show_versions = !state.show_versions;
            }
        });

        ui.add_space(8.0);

        // Multiline Note Body (EXACT guarded ID: SCRATCHPAD_BODY_ID)
        let body_resp = ui.add(
            TextEdit::multiline(&mut state.editor_body)
                .id(Id::new(SCRATCHPAD_BODY_ID))
                .desired_width(f32::INFINITY)
                .desired_rows(11)
                .hint_text("Type or press Dictate here to capture notes… Add checklist items to sync with My Tasks."),
        );
        view.tour_registry.track("scratchpad.editor", &body_resp);

        if title_resp.changed() || body_resp.changed() {
            state.dirty = true;
            actions.push(UiAction::ScratchpadUpdate {
                id: note_id,
                title: state.editor_title.clone(),
                body: state.editor_body.clone(),
            });
        }

        // Collapsible Version History drawer
        if state.show_versions {
            ui.add_space(8.0);
            render_version_history_drawer(ui, p, note, actions);
        }

        ui.add_space(10.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        // Pinned action bar
        let has_body = !state.editor_body.trim().is_empty();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);

            if is_recording {
                if widgets::danger_btn(ui, p, "Stop dictation", true).clicked() {
                    actions.push(UiAction::FinishDictation);
                }
            } else if widgets::primary_btn(ui, p, "Dictate here", true)
                .on_hover_text("Start dictation and append straight into this note")
                .clicked()
            {
                ui.ctx().memory_mut(|m| m.request_focus(Id::new(SCRATCHPAD_BODY_ID)));
                actions.push(UiAction::StartDictation);
            }

            // Run Transform dropdown
            ui.add_enabled_ui(has_body && !view.transforms.recipes.is_empty(), |ui| {
                widgets::bounded_combo(
                    ui,
                    ("scratchpad_transform_menu", note_id),
                    "Run Transform",
                    None,
                    142.0,
                    |ui| {
                        for rec in &view.transforms.recipes {
                            if ui.selectable_label(false, &rec.name).clicked() {
                                actions.push(UiAction::ScratchpadRunTransform {
                                    note_id,
                                    recipe_id: rec.id.clone(),
                                });
                            }
                        }
                    },
                );
            });

            if widgets::secondary_btn(ui, p, "Copy", has_body).clicked() {
                actions.push(UiAction::CopyText(state.editor_body.clone(), "Copied note"));
            }
            if widgets::secondary_btn(ui, p, "Send to Prompt Lab", has_body).clicked() {
                actions.push(UiAction::ScratchpadSendToLab(note_id));
            }
            if widgets::secondary_btn(ui, p, "Export .md", true)
                .on_hover_text("Copy note formatted as Markdown")
                .clicked()
            {
                actions.push(UiAction::ScratchpadExportMarkdown(note_id));
            }
            if widgets::danger_btn(ui, p, "Delete", true).clicked() {
                actions.push(UiAction::ScratchpadDelete(note_id));
            }
        });
    });
}

fn render_editor_pin_and_folder(
    ui: &mut Ui,
    p: &Palette,
    note: &ScratchNote,
    folders: &[&Folder],
    actions: &mut Vec<UiAction>,
) {
    let current_folder_name = note
        .folder_id
        .as_deref()
        .and_then(|fid| folders.iter().find(|f| f.id == fid).map(|f| f.name.as_str()))
        .unwrap_or("No folder");

    widgets::bounded_combo(
        ui,
        ("scratchpad_note_folder", note.id),
        current_folder_name,
        Some(current_folder_name),
        126.0,
        |ui| {
            if ui
                .selectable_label(note.folder_id.is_none(), "No folder")
                .clicked()
                && note.folder_id.is_some()
            {
                actions.push(UiAction::ScratchpadMoveFolder {
                    id: note.id,
                    folder_id: None,
                });
            }
            for f in folders {
                let is_cur = note.folder_id.as_deref() == Some(f.id.as_str());
                if ui.selectable_label(is_cur, &f.name).clicked() && !is_cur {
                    actions.push(UiAction::ScratchpadMoveFolder {
                        id: note.id,
                        folder_id: Some(f.id.clone()),
                    });
                }
            }
        },
    );

    let pin_resp = icon_toggle_btn(
        ui,
        p,
        Icon::Pin,
        note.pinned,
        p.accent,
        if note.pinned { "Unpin note" } else { "Pin note to top" },
    );
    if pin_resp.clicked() {
        actions.push(UiAction::ScratchpadTogglePin(note.id));
    }
}

fn render_version_history_drawer(
    ui: &mut Ui,
    p: &Palette,
    note: &ScratchNote,
    actions: &mut Vec<UiAction>,
) {
    let preview_key = Id::new(("scratchpad_ver_preview_idx", note.id));
    let mut preview_idx = ui
        .ctx()
        .data(|d| d.get_temp::<Option<usize>>(preview_key).unwrap_or(None));

    Frame::default()
        .fill(p.bg)
        .stroke(Stroke::new(1.0_f32, p.line_soft()))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if note.versions.is_empty() {
                ui.label(
                    RichText::new(
                        "No snapshots yet. Major edits and Transforms automatically save restore points here.",
                    )
                    .size(12.0)
                    .color(p.muted),
                );
                return;
            }
            ScrollArea::vertical()
                .id_salt(("scratchpad_ver_scroll", note.id))
                .max_height(180.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for (idx, ver) in note.versions.iter().enumerate().rev() {
                        let is_previewed = preview_idx == Some(idx);
                        Frame::default()
                            .fill(p.surface)
                            .stroke(Stroke::new(
                                1.0_f32,
                                if is_previewed { p.accent } else { p.line_soft() },
                            ))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(10, 7))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                                    widgets::badge(ui, p, &format!("v{}", idx + 1), Some(p.accent));
                                    ui.label(
                                        RichText::new(if ver.reason.trim().is_empty() {
                                            "snapshot"
                                        } else {
                                            ver.reason.trim()
                                        })
                                        .size(12.0)
                                        .strong()
                                        .color(p.fg),
                                    );
                                    ui.label(
                                        RichText::new(format_unix_stamp(ver.saved_unix))
                                            .size(11.0)
                                            .color(p.faint),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if widgets::secondary_btn(ui, p, "Restore", true).clicked() {
                                            actions.push(UiAction::ScratchpadRestoreVersion {
                                                id: note.id,
                                                version_index: idx,
                                            });
                                        }
                                        if widgets::ghost_btn(
                                            ui,
                                            p,
                                            if is_previewed { "Hide" } else { "Preview" },
                                            true,
                                        )
                                        .clicked()
                                        {
                                            preview_idx = if is_previewed { None } else { Some(idx) };
                                        }
                                    });
                                });
                                if is_previewed {
                                    ui.add_space(6.0);
                                    widgets::hline_soft(ui, p);
                                    ui.add_space(4.0);
                                    if !ver.title.trim().is_empty() {
                                        ui.label(
                                            RichText::new(&ver.title)
                                                .size(12.5)
                                                .strong()
                                                .color(p.fg),
                                        );
                                    }
                                    ui.add(
                                        Label::new(
                                            RichText::new(&ver.body).size(12.0).color(p.muted),
                                        )
                                        .wrap(),
                                    );
                                } else {
                                    let snippet = note_body_preview(&ver.body, 88);
                                    if !snippet.is_empty() {
                                        ui.add_space(2.0);
                                        ui.add(
                                            Label::new(
                                                RichText::new(snippet).size(11.5).color(p.muted),
                                            )
                                            .wrap(),
                                        );
                                    }
                                }
                            });
                    }
                });
        });

    ui.ctx().data_mut(|d| d.insert_temp(preview_key, preview_idx));
}

/// Render the unified My Tasks hub aggregating Meetings + Scratchpad `- [ ]` + Manual tasks.
pub fn render_tasks(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut TasksUiState,
    actions: &mut Vec<UiAction>,
) {
    let counts = task_filter_counts(view.unified_tasks);

    // Header row
    ui.horizontal(|ui| {
        widgets::page_title_with_help(
            ui,
            p,
            "Tasks",
            Some("One hub for standalone todos, Meeting action items, and Scratchpad checklist items."),
        );
        ui.add_space(6.0);
        widgets::badge(
            ui,
            p,
            &format!("{} open", counts.open),
            if counts.open > 0 { Some(p.accent) } else { None },
        );
        if counts.done > 0 {
            widgets::badge(ui, p, &format!("{} done", counts.done), Some(p.green));
        }
    });
    ui.add_space(10.0);

    // Quick-add bar card
    widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        let narrow = ui.available_width() < 500.0;
        let can_add = !state.new_task_text.trim().is_empty();
        let mut submit = false;

        if narrow {
            let input_resp = ui.add(
                TextEdit::singleline(&mut state.new_task_text)
                    .id(Id::new(TASKS_QUICK_ADD_ID))
                    .desired_width(f32::INFINITY)
                    .hint_text("New task…"),
            );
            if input_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                submit = true;
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                render_priority_selector(ui, p, &mut state.new_task_priority);
                if widgets::primary_btn(ui, p, "Add", can_add).clicked() {
                    submit = true;
                }
            });
        } else {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let input_w = (ui.available_width() - 250.0).max(160.0);
                let input_resp = ui.add(
                    TextEdit::singleline(&mut state.new_task_text)
                        .id(Id::new(TASKS_QUICK_ADD_ID))
                        .desired_width(input_w)
                        .hint_text("New task…"),
                );
                if input_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    submit = true;
                }
                render_priority_selector(ui, p, &mut state.new_task_priority);
                if widgets::primary_btn(ui, p, "Add", can_add).clicked() {
                    submit = true;
                }
            });
        }

        if submit && can_add {
            let due = (!state.new_task_due.trim().is_empty()).then(|| state.new_task_due.clone());
            actions.push(UiAction::TaskAdd {
                text: state.new_task_text.clone(),
                priority: state.new_task_priority,
                due_date: due,
            });
        }

        if let Some(err) = &state.error {
            ui.add_space(4.0);
            ui.label(RichText::new(err).size(12.0).color(p.rec));
        }
    });

    ui.add_space(10.0);

    // Filter chips + Search box
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (flt, label, count) in [
            (TaskFilter::Open, "Open", counts.open),
            (TaskFilter::Done, "Done", counts.done),
            (TaskFilter::All, "All", counts.all),
            (TaskFilter::Meetings, "Meetings", counts.meetings),
            (TaskFilter::Scratchpad, "Scratchpad", counts.scratchpad),
            (TaskFilter::Manual, "Manual", counts.manual),
        ] {
            if filter_chip(ui, p, label, Some(count), None, state.filter == flt).clicked() {
                state.filter = flt;
            }
        }
    });
    ui.add_space(8.0);

    Frame::default()
        .fill(p.card_fill())
        .stroke(Stroke::new(1.0_f32, p.line_soft()))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                widgets::draw_icon(ui.painter(), ir, Icon::Search, p.faint);
                let clear_reserve = if state.search.is_empty() { 4.0 } else { 24.0 };
                let input_w = (ui.available_width() - clear_reserve).max(80.0);
                ui.add(
                    TextEdit::singleline(&mut state.search)
                        .id(Id::new(TASKS_SEARCH_ID))
                        .hint_text("Search tasks or sources…")
                        .frame(false)
                        .desired_width(input_w),
                );
                if !state.search.is_empty() && close_icon_btn(ui, p, None, 24.0, "Clear search").clicked() {
                    state.search.clear();
                }
            });
        });

    ui.add_space(10.0);

    // Filtered unified task list (registered as TourRegistry anchor "tasks.list")
    let visible_tasks = filter_unified_tasks(view.unified_tasks, state.filter, &state.search);
    let list_rect = widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        if visible_tasks.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(10.0);
                let (ir, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                widgets::draw_icon(ui.painter(), ir, Icon::Tasks, p.faint);
                ui.add_space(6.0);
                let empty_msg = if view.unified_tasks.is_empty() {
                    "No tasks yet. Add one above, record a Meeting, or add checklist items in Scratchpad."
                } else {
                    "No tasks match the current filter or search."
                };
                ui.add(Label::new(RichText::new(empty_msg).size(13.0).color(p.muted)).wrap());
                ui.add_space(10.0);
            });
            return;
        }

        let compact_rows = ui.available_width() < 470.0;
        for (idx, task) in visible_tasks.iter().enumerate() {
            if idx > 0 {
                ui.add_space(6.0);
                widgets::hline_soft(ui, p);
                ui.add_space(6.0);
            }
            render_task_row(ui, p, task, compact_rows, actions);
        }
    });
    view.tour_registry.register("tasks.list", list_rect);
}

fn render_priority_selector(ui: &mut Ui, p: &Palette, priority: &mut TaskPriority) {
    for lvl in TaskPriority::ALL {
        let dot = priority_color(p, lvl);
        if filter_chip(ui, p, lvl.label(), None, Some(dot), *priority == lvl).clicked() {
            *priority = lvl;
        }
    }
}

fn render_task_row(
    ui: &mut Ui,
    p: &Palette,
    task: &UnifiedTask,
    compact: bool,
    actions: &mut Vec<UiAction>,
) {
    let source_tint = match task.source {
        TaskSource::Meeting { .. } => Some(p.blue),
        TaskSource::Scratchpad { .. } => Some(p.amber),
        TaskSource::Manual => None,
    };
    let source_pill = task_source_badge_label(&task.source);
    let jump = task_jump_action(&task.source);

    ui.push_id(&task.key, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;

            // Custom egui::Painter checkbox
            if painter_checkbox(ui, p, task.done, &task.text).clicked() {
                actions.push(UiAction::TaskToggle(task.key.clone()));
            }

            // Priority dot (clickable cycler for Manual tasks)
            let prio_col = priority_color(p, task.priority);
            let (dot_r, dot_resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
            ui.painter().circle_filled(dot_r.center(), 4.0, prio_col);
            let prio_tip = if task.standalone_id.is_some() {
                format!("Priority: {} (click to cycle)", task.priority.label())
            } else {
                format!("Priority: {}", task.priority.label())
            };
            let dot_resp = dot_resp.on_hover_text(prio_tip);
            if let Some(standalone_id) = task.standalone_id {
                if dot_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    let next = match task.priority {
                        TaskPriority::Low => TaskPriority::Normal,
                        TaskPriority::Normal => TaskPriority::High,
                        TaskPriority::High => TaskPriority::Low,
                    };
                    actions.push(UiAction::TaskSetPriority {
                        id: standalone_id,
                        priority: next,
                    });
                }
            }

            // Text + meta + actions
            ui.vertical(|ui| {
                let mut rt = RichText::new(&task.text)
                    .size(13.5)
                    .color(if task.done { p.muted } else { p.fg });
                if task.done {
                    rt = rt.strikethrough();
                }

                if compact {
                    ui.add(Label::new(rt).wrap());
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                        widgets::badge(ui, p, source_pill, source_tint)
                            .on_hover_text(&task.source_label);
                        if let Some(due) = task.due_date.as_deref() {
                            widgets::badge(ui, p, due, None);
                        }
                        if let Some(jump_act) = jump {
                            if widgets::ghost_btn(ui, p, "Open source", true)
                                .on_hover_text(&task.source_label)
                                .clicked()
                            {
                                actions.push(jump_act);
                            }
                        } else if let Some(standalone_id) = task.standalone_id {
                            if close_icon_btn(ui, p, None, 24.0, "Delete task").clicked() {
                                actions.push(UiAction::TaskDelete(standalone_id));
                            }
                        }
                    });
                } else {
                    ui.horizontal_top(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if let Some(jump_act) = jump {
                                if widgets::secondary_btn(ui, p, "Open source", true)
                                    .on_hover_text(&task.source_label)
                                    .clicked()
                                {
                                    actions.push(jump_act);
                                }
                            } else if let Some(standalone_id) = task.standalone_id {
                                if close_icon_btn(ui, p, None, 24.0, "Delete task").clicked() {
                                    actions.push(UiAction::TaskDelete(standalone_id));
                                }
                            }
                            widgets::badge(ui, p, source_pill, source_tint)
                                .on_hover_text(&task.source_label);
                            if let Some(due) = task.due_date.as_deref() {
                                widgets::badge(ui, p, due, None);
                            }
                            let text_w = (ui.available_width() - 6.0).max(100.0);
                            ui.allocate_ui_with_layout(
                                vec2(text_w, 0.0),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(text_w);
                                    ui.add_space(2.0);
                                    ui.add(Label::new(rt).wrap());
                                },
                            );
                        });
                    });
                }
            });
        });
    });
}

fn priority_color(p: &Palette, priority: TaskPriority) -> Color32 {
    match priority {
        TaskPriority::High => p.rec,
        TaskPriority::Normal => p.accent,
        TaskPriority::Low => p.faint,
    }
}

/// Custom `egui::Painter` checkbox (zero Unicode checkmarks).
pub(crate) fn painter_checkbox(
    ui: &mut Ui,
    p: &Palette,
    checked: bool,
    a11y_label: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, checked, a11y_label)
    });
    let sq = Rect::from_center_size(rect.center(), vec2(17.0, 17.0));
    let fill = if checked {
        p.accent
    } else if resp.hovered() {
        p.surface2
    } else {
        p.bg
    };
    let stroke = if checked || resp.hovered() {
        Stroke::new(1.5_f32, p.accent)
    } else {
        Stroke::new(1.2_f32, p.line)
    };
    let painter = ui.painter();
    painter.rect_filled(sq, CornerRadius::same(4), fill);
    painter.rect_stroke(sq, CornerRadius::same(4), stroke, StrokeKind::Inside);
    if checked {
        widgets::draw_icon(painter, sq.shrink(2.0), Icon::Check, p.accent_fg);
    }
    if resp.has_focus() {
        painter.rect_stroke(
            sq.expand(2.5),
            CornerRadius::same(6),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(crate) fn filter_chip(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    count: Option<usize>,
    dot_color: Option<Color32>,
    active: bool,
) -> Response {
    let display = match count {
        Some(n) => format!("{label}  {n}"),
        None => label.to_owned(),
    };
    let font = if active {
        FontId::new(12.0, FontFamily::Name("semibold".into()))
    } else {
        FontId::proportional(12.0)
    };
    let fg = if active { p.fg } else { p.muted };
    let galley = ui.fonts(|f| f.layout_no_wrap(display, font, fg));
    let dot_w = if dot_color.is_some() { 13.0 } else { 0.0 };
    let pad_x = 10.0_f32;
    let total_w = pad_x * 2.0 + dot_w + galley.size().x;
    let total_h = (galley.size().y + 10.0).max(26.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(total_w, total_h), Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, enabled, active, label)
    });
    let fill = if active {
        blend(p.surface, p.accent, if p.dark { 0.20 } else { 0.12 })
    } else if resp.hovered() {
        p.surface2
    } else {
        p.surface
    };
    let stroke = if active {
        Stroke::new(1.25_f32, p.accent)
    } else if resp.hovered() {
        Stroke::new(1.0_f32, p.line)
    } else {
        Stroke::new(1.0_f32, p.line_soft())
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(8), fill);
    painter.rect_stroke(rect, CornerRadius::same(8), stroke, StrokeKind::Inside);
    let mut x = rect.left() + pad_x;
    if let Some(dc) = dot_color {
        painter.circle_filled(pos2(x + 4.0, rect.center().y), 3.6, dc);
        x += dot_w;
    }
    let text_col = if active || resp.hovered() { p.fg } else { p.muted };
    painter.galley(pos2(x, rect.center().y - galley.size().y * 0.5), galley, text_col);
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            CornerRadius::same(10),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(crate) fn icon_toggle_btn(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    active: bool,
    active_col: Color32,
    tooltip: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    let fill = if active {
        blend(p.surface, active_col, if p.dark { 0.20 } else { 0.12 })
    } else if resp.hovered() {
        p.surface2
    } else {
        p.surface
    };
    let stroke = if active {
        Stroke::new(1.1_f32, active_col)
    } else {
        Stroke::new(1.0_f32, p.line_soft())
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(7), fill);
    painter.rect_stroke(rect, CornerRadius::same(7), stroke, StrokeKind::Inside);
    let icon_col = if active {
        active_col
    } else if resp.hovered() {
        p.fg
    } else {
        p.muted
    };
    widgets::draw_icon(painter, rect.shrink(6.0), icon, icon_col);
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            CornerRadius::same(9),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }
    let enabled = ui.is_enabled();
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, active, tooltip)
    });
    resp
}

pub(crate) fn close_icon_btn(
    ui: &mut Ui,
    p: &Palette,
    id: Option<Id>,
    size: f32,
    tooltip: &str,
) -> Response {
    let (rect, resp) = match id {
        Some(id) => {
            let (_, rect) = ui.allocate_space(vec2(size, size));
            (rect, ui.interact(rect, id, Sense::click()))
        }
        None => ui.allocate_exact_size(vec2(size, size), Sense::click()),
    };
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), p.surface2);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(6),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Inside,
        );
    }
    widgets::draw_close_x(
        ui.painter(),
        if size > 24.0 { rect.shrink(2.0) } else { rect },
        if resp.hovered() { p.fg } else { p.muted },
    );
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tooltip));
    resp
}

fn clip_inline(text: &str, max_chars: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_chars {
        collapsed
    } else {
        let mut out: String = collapsed.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn note_body_preview(body: &str, max_chars: usize) -> String {
    let joined = body
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(2)
        .collect::<Vec<_>>()
        .join(" ");
    clip_inline(&joined, max_chars)
}

fn format_unix_stamp(unix_secs: u64) -> String {
    if unix_secs == 0 {
        return "Saved snapshot".to_owned();
    }
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    // Civil date from Unix days (Howard Hinnant algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02} {hour:02}:{min:02} UTC")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Page, Snap};
    use crate::engine::{EngineState, FileImportSnapshot, Phase};
    use crate::scratchpad::{FolderScope, FolderStore, ScratchpadStore};
    use crate::storage::Settings;
    use crate::tasks::{aggregate_tasks, TaskFilter, TaskPriority, TaskStore};
    use crate::theme::ThemeId;
    use crate::ui::{test_stores, HistoryStatsView, ModelStatusSnapshot};
    use crate::updater::UpdateSnapshot;
    use std::collections::VecDeque;

    fn sample_unified_tasks() -> Vec<UnifiedTask> {
        let mut store = TaskStore::default();
        store
            .add_task("Ship Wave 4 screens", TaskPriority::High, Some("2026-12-05".into()), 500)
            .unwrap();
        let done_id = store
            .add_task("Audit contrast tokens", TaskPriority::Low, None, 450)
            .unwrap()
            .id;
        store.toggle_standalone(done_id, 460);

        let mut scratch = ScratchpadStore::default();
        scratch.create_note(
            "Release Notes",
            "Draft:\n- [ ] Write scratchpad tests\n- [x] Verify compact layout",
            None,
            "manual",
            400,
        );

        let meetings = vec![crate::meeting::MeetingNote {
            id: 42,
            title: "Architecture Review".into(),
            action_items: vec!["Share UI benchmark screenshots".into()],
            ..Default::default()
        }];

        aggregate_tasks(&store, &scratch.notes, &meetings)
    }

    #[test]
    fn task_filter_matching_and_counts_cover_all_sources_and_queries() {
        let unified = sample_unified_tasks();
        let counts = task_filter_counts(&unified);
        assert_eq!(counts.all, 5);
        assert_eq!(counts.open, 3);
        assert_eq!(counts.done, 2);
        assert_eq!(counts.manual, 2);
        assert_eq!(counts.scratchpad, 2);
        assert_eq!(counts.meetings, 1);

        assert_eq!(filter_unified_tasks(&unified, TaskFilter::Open, "").len(), 3);
        assert_eq!(filter_unified_tasks(&unified, TaskFilter::Done, "").len(), 2);
        assert_eq!(filter_unified_tasks(&unified, TaskFilter::All, "").len(), 5);
        assert_eq!(filter_unified_tasks(&unified, TaskFilter::Meetings, "benchmark").len(), 1);
        assert_eq!(filter_unified_tasks(&unified, TaskFilter::Scratchpad, "tests").len(), 1);
        assert_eq!(filter_unified_tasks(&unified, TaskFilter::Manual, "wave 4").len(), 1);
        assert_eq!(filter_unified_tasks(&unified, TaskFilter::Meetings, "wave 4").len(), 0);

        // Jump action mapping
        assert!(matches!(
            task_jump_action(&TaskSource::Meeting { meeting_id: 42, item_index: 0 }),
            Some(UiAction::JumpToMeeting { meeting_id: 42, timestamp_secs: None })
        ));
        assert!(matches!(
            task_jump_action(&TaskSource::Scratchpad { note_id: 7, line_index: 1 }),
            Some(UiAction::JumpToScratchNote(7))
        ));
        assert!(task_jump_action(&TaskSource::Manual).is_none());
    }

    #[test]
    fn scratchpad_folder_and_pinned_filters_work() {
        let mut store = ScratchpadStore::default();
        let id1 = store
            .create_note("Standup", "Check latency numbers", Some("eng-1".into()), "voice", 100)
            .id;
        let _id2 = store
            .create_note("Ideas", "Add keyboard shortcut help", None, "manual", 200)
            .id;
        store.toggle_pin(id1);

        assert_eq!(filter_scratchpad_notes(&store, None, "").len(), 2);
        assert_eq!(
            filter_scratchpad_notes(&store, Some(PINNED_FOLDER_FILTER), "")
                .into_iter()
                .map(|n| n.id)
                .collect::<Vec<_>>(),
            vec![id1]
        );
        assert_eq!(filter_scratchpad_notes(&store, Some("eng-1"), "latency").len(), 1);
        assert_eq!(filter_scratchpad_notes(&store, Some("eng-1"), "shortcut").len(), 0);
        assert_eq!(note_word_and_char_counts("hello café\nworld"), (3, 16));
    }

    #[test]
    fn scratchpad_and_tasks_render_cleanly_at_wide_and_compact_and_register_tour_anchors() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "serif"] {
            fonts
                .families
                .insert(egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts);
        let p = ThemeId::ClassicBlueprint.palette();
        let settings = Settings::default();
        let snap = Snap {
            phase: Phase::Idle,
            started: None,
            generation: 0,
            anchor: 0,
            engine: EngineState::Ready("Parakeet".into()),
            status: "Ready".into(),
            live_text: String::new(),
            live_note: String::new(),
            recording_error: String::new(),
            outcome: None,
        };
        let levels = VecDeque::new();
        let history_stats = HistoryStatsView::default();
        let model_status = ModelStatusSnapshot::default();
        let update_status = UpdateSnapshot::default();
        let file_import = FileImportSnapshot::default();
        let stores = test_stores();
        let tour_registry = crate::tour::TourRegistry::new();

        let mut scratch_store = ScratchpadStore::default();
        let note_id = scratch_store
            .create_note("Sprint Plan", "Notes\n- [ ] Ship Wave 4", None, "manual", 1_700_000_000)
            .id;
        scratch_store.update_note(
            note_id,
            "Sprint Plan",
            "Notes updated with a lot of extra detail so a version snapshot is recorded automatically.",
            Some("major edit"),
            1_700_000_100,
        );
        let mut folders = FolderStore::default();
        let _ = folders.create_folder("Work", FolderScope::Shared, 1);
        let unified = sample_unified_tasks();

        let mut scratch_ui = ScratchpadUiState {
            selected_note_id: Some(note_id),
            editor_title: "Sprint Plan".into(),
            editor_body: scratch_store.get(note_id).unwrap().body.clone(),
            show_versions: true,
            ..Default::default()
        };
        let mut tasks_ui = TasksUiState::default();

        for width in [900.0_f32, 480.0_f32] {
            tour_registry.begin_frame();
            let mut actions = Vec::new();
            let view = UiView {
                page: Page::Scratchpad,
                settings: &settings,
                snap: &snap,
                levels: &levels,
                history: &[],
                history_stats: &history_stats,
                favorites: &[],
                vocab_suggestions: &[],
                models: &[],
                ollama_available: false,
                mics: &[],
                model_status: &model_status,
                update_status: &update_status,
                api_keys_present: (false, false, false),
                elevenlabs_key_present: false,
                hotkey_display: "Right Ctrl",
                hotkey_parts: &[],
                demo_recording: false,
                demo_score_tooltip: false,
                retained: &[],
                clipboard_recovery: false,
                assistant_reply: None,
                assistant_speaking: false,
                meeting_active: false,
                file_import: &file_import,
                toast: None,
                time_secs: 1.0,
                dictionary: &stores.dictionary,
                folders: &folders,
                scratchpad: &scratch_store,
                tasks_store: &stores.tasks_store,
                unified_tasks: &unified,
                transforms: &stores.transforms,
                transform_run: &stores.transform_run,
                style_profile: &stores.style_profile,
                insights_report: &stores.insights_report,
                voice_profile: &stores.voice_profile,
                voice_profile_cache: &stores.voice_profile_cache,
                meeting_templates: &stores.meeting_templates,
                meeting_skills: &stores.meeting_skills,
                meeting_qa: &stores.meeting_qa,
                local_llm_status: &stores.local_llm_status,
                installed_local_llm_ids: &stores.installed_local_llm_ids,
                vibe_stats: &stores.vibe_stats,
                active_call: None,
                tour_registry: &tour_registry,
                checklist: &stores.checklist,
                mic_quiz: &stores.mic_quiz,
                stacked_in_flight: 0,
                deeplink_os_registered: false,
            };

            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 760.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_scratchpad(ui, &p, &view, &mut scratch_ui, &mut actions);
                        render_tasks(ui, &p, &view, &mut tasks_ui, &mut actions);
                    });
                },
            );

            assert!(
                tour_registry.rect_of("scratchpad.editor").is_some(),
                "scratchpad.editor tour anchor missing at width={width}"
            );
            assert!(
                tour_registry.rect_of("tasks.list").is_some(),
                "tasks.list tour anchor missing at width={width}"
            );
        }
    }

    #[test]
    fn filter_chip_icon_toggle_pill_toggle_labeled_and_search_clear_expose_widget_info_and_focus_ring() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        if let Some(prop) = fonts.families.get(&egui::FontFamily::Proportional).cloned() {
            for fam in ["semibold", "humanist", "brand", "serif"] {
                fonts.families.insert(egui::FontFamily::Name(fam.into()), prop.clone());
            }
        }
        ctx.set_fonts(fonts);
        ctx.enable_accesskit();

        let p = ThemeId::ClassicBlueprint.palette();
        let mut query = "rust".to_owned();
        let mut toggle_on = true;
        let mut toggle_disabled = false;
        let mut chip_id = Id::NULL;
        let mut toggle_btn_id = Id::NULL;
        let mut pill_on_id = Id::NULL;

        let render_all = |ctx: &egui::Context,
                          query: &mut String,
                          toggle_on: &mut bool,
                          toggle_disabled: &mut bool,
                          chip_id: &mut Id,
                          toggle_btn_id: &mut Id,
                          pill_on_id: &mut Id,
                          events: Vec<egui::Event>| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(420.0, 260.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        *chip_id =
                            filter_chip(ui, &p, "Starred", Some(3), Some(p.amber), true).id;
                        *toggle_btn_id =
                            icon_toggle_btn(ui, &p, Icon::Pin, true, p.accent, "Unpin note").id;
                        *pill_on_id =
                            widgets::pill_toggle_labeled(ui, &p, toggle_on, "Auto-learn edits").id;
                        ui.add_enabled_ui(false, |ui| {
                            let _ = widgets::pill_toggle_labeled(
                                ui,
                                &p,
                                toggle_disabled,
                                "Disabled option",
                            );
                        });
                        widgets::search_box(
                            ui,
                            &p,
                            query,
                            "Search…",
                            Some("a11y_test_search"),
                            "Clear search",
                            Some(240.0),
                        );
                    });
                },
            )
        };

        let has_2px_accent_ring = |out: &egui::FullOutput| {
            fn walk(s: &egui::Shape, accent: Color32) -> bool {
                match s {
                    egui::Shape::Rect(r) => {
                        r.stroke.color == accent && (r.stroke.width - 2.0).abs() < 0.01
                    }
                    egui::Shape::Vec(v) => v.iter().any(|c| walk(c, accent)),
                    _ => false,
                }
            }
            out.shapes.iter().any(|c| walk(&c.shape, p.accent))
        };

        // Initial frame to obtain widget IDs.
        let _ = render_all(
            &ctx,
            &mut query,
            &mut toggle_on,
            &mut toggle_disabled,
            &mut chip_id,
            &mut toggle_btn_id,
            &mut pill_on_id,
            vec![],
        );

        // 1. Focus filter_chip -> AccessKit SelectableLabel/selected + 2px accent ring.
        ctx.memory_mut(|m| m.request_focus(chip_id));
        let out_chip = render_all(
            &ctx,
            &mut query,
            &mut toggle_on,
            &mut toggle_disabled,
            &mut chip_id,
            &mut toggle_btn_id,
            &mut pill_on_id,
            vec![],
        );
        let update = out_chip
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accesskit update");
        assert!(
            update.nodes.iter().any(|(_, n)| {
                n.label().is_some_and(|l| l.contains("Starred"))
                    && n.toggled() == Some(egui::accesskit::Toggled::True)
            }),
            "filter_chip must expose selected WidgetInfo"
        );
        assert!(
            update.nodes.iter().any(|(_, n)| {
                n.role() == egui::accesskit::Role::Button
                    && n.label() == Some("Unpin note")
                    && n.toggled() == Some(egui::accesskit::Toggled::True)
            }),
            "icon_toggle_btn must expose selected Button WidgetInfo"
        );
        assert!(
            update.nodes.iter().any(|(_, n)| {
                n.role() == egui::accesskit::Role::CheckBox
                    && n.label() == Some("Auto-learn edits")
                    && !n.is_disabled()
                    && n.toggled() == Some(egui::accesskit::Toggled::True)
            }),
            "pill_toggle_labeled must expose enabled checked Checkbox WidgetInfo"
        );
        assert!(
            update.nodes.iter().any(|(_, n)| {
                n.role() == egui::accesskit::Role::CheckBox
                    && n.label() == Some("Disabled option")
                    && n.is_disabled()
                    && n.toggled() == Some(egui::accesskit::Toggled::False)
            }),
            "pill_toggle_labeled must preserve disabled and unchecked state in WidgetInfo"
        );
        assert!(
            update.nodes.iter().any(|(_, n)| {
                n.role() == egui::accesskit::Role::Button && n.label() == Some("Clear search")
            }),
            "search_box clear button must expose Button WidgetInfo 'Clear search'"
        );
        assert!(
            has_2px_accent_ring(&out_chip),
            "focused filter_chip must paint 2px accent ring"
        );

        // 2. Focus icon_toggle_btn -> 2px accent focus ring.
        ctx.memory_mut(|m| m.request_focus(toggle_btn_id));
        let out_btn = render_all(
            &ctx,
            &mut query,
            &mut toggle_on,
            &mut toggle_disabled,
            &mut chip_id,
            &mut toggle_btn_id,
            &mut pill_on_id,
            vec![],
        );
        assert!(
            has_2px_accent_ring(&out_btn),
            "focused icon_toggle_btn must paint 2px accent ring"
        );

        // 3. Focus pill_toggle_labeled -> 2px accent focus ring.
        ctx.memory_mut(|m| m.request_focus(pill_on_id));
        let out_pill = render_all(
            &ctx,
            &mut query,
            &mut toggle_on,
            &mut toggle_disabled,
            &mut chip_id,
            &mut toggle_btn_id,
            &mut pill_on_id,
            vec![],
        );
        assert!(
            has_2px_accent_ring(&out_pill),
            "focused pill_toggle_labeled must paint 2px accent ring"
        );

        // 4. Focus search input then Tab to Clear search button -> 2px accent focus ring.
        ctx.memory_mut(|m| m.request_focus(Id::new("a11y_test_search")));
        let _ = render_all(
            &ctx,
            &mut query,
            &mut toggle_on,
            &mut toggle_disabled,
            &mut chip_id,
            &mut toggle_btn_id,
            &mut pill_on_id,
            vec![],
        );
        let out_clear = render_all(
            &ctx,
            &mut query,
            &mut toggle_on,
            &mut toggle_disabled,
            &mut chip_id,
            &mut toggle_btn_id,
            &mut pill_on_id,
            vec![egui::Event::Key {
                key: egui::Key::Tab,
                physical_key: Some(egui::Key::Tab),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(
            has_2px_accent_ring(&out_clear),
            "focused search_box clear button must paint 2px accent ring"
        );
    }
}
