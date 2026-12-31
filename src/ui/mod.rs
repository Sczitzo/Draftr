//! Pure-Rust native egui dashboard UI for Draftr (zero JS/HTML/CSS/WebView2).
//!
//! Modular split:
//! - `widgets`: shared visual primitives (border-inline frames, pill toggles, 3-band theme tiles, sparklines, icons, info banner card)
//! - `tour_overlay`: 4-rect cutout Spotlight tour overlay + floating callout card
//! - `dictate_lab`: Dictate page + Prompt Lab page
//! - `meetings_history`: Local Meeting Notetaker page + History & 4-week stats page
//! - `settings`: Direction A filterable split-pane Settings + interactive Hotkey Picker modal

pub mod dictate_lab;
pub mod feature_options;
pub(crate) mod first_launch;
pub(crate) mod first_lines;
pub mod help;
pub mod insights_view;
pub(crate) mod look_pages;
pub mod meetings_history;
pub(crate) mod meeting_approval;
pub(crate) mod permission_notice;
pub mod personalize;
pub mod presets;
pub mod report_modal;
pub(crate) mod transform_editor;
pub mod scratchpad_tasks;
pub mod settings;
pub(crate) mod style_picker;
pub mod tour_overlay;
pub mod widgets;

use crate::app::{Page, Snap};
use crate::app_tone::TonePreset;
use crate::call_detect::DetectedCall;
use crate::dictionary::DictionaryStore;
use crate::engine::{MeetingQaState, TransformRunState};
use crate::insights::InsightsSnapshot;
use crate::local_llm::LocalLlmStatus;
use crate::meeting::MeetingNote;
use crate::meeting_qa::{MeetingSkill, MeetingTemplate};
use crate::models::SavedBenchmarks;
use crate::scratchpad::{FolderScope, FolderStore, ScratchpadStore};
use crate::snippets::SnippetFormat;
use crate::storage::{
    Destination, Favorite, HistoryEntry, Hotkey, LocalAiBackend, PromptProvider, PromptTarget,
    Settings, SpeechChoice, Style,
};
use crate::style_profile::{AutoCleanupLevel, StyleCategory, StyleLevel, StyleProfileStore};
use crate::tasks::{TaskFilter, TaskPriority, TaskStore, UnifiedTask};
use crate::theme::{LayoutId, ThemeId};
use crate::tour::{MicQuizState, SetupChecklist, TourRegistry};
use crate::transforms::TransformStore;
use crate::vibe_code::VibeIndexStats;
use crate::voice_profile::{VoiceProfile, VoiceProfileCache};
use std::collections::{HashSet, VecDeque};

pub use feature_options::{FeatureOptionsUiState, FeatureWindow, HomeOptionsTab, LabOptionsTab};
pub use report_modal::ReportModalState;
#[cfg(test)]
pub use feature_options::SlimPrefsTab;

/// Shared egui widget IDs for multiline editors across Wave 4 screens so global shortcuts
/// (`Ctrl+B`, `Ctrl+K`, `Ctrl+Enter`, `Ctrl+1..9`) and in-app dictation routing stay guarded.
#[allow(dead_code)]
pub const SCRATCHPAD_BODY_ID: &str = "draftr-scratchpad-body";
pub const SCRATCHPAD_TITLE_ID: &str = "draftr-scratchpad-title";
pub const SCRATCHPAD_SEARCH_ID: &str = "draftr-scratchpad-search";
pub const SCRATCHPAD_FOLDER_INPUT_ID: &str = "draftr-scratchpad-folder-input";
pub const SCRATCHPAD_FOLDER_RENAME_ID: &str = "draftr-scratchpad-folder-rename";
pub const TASKS_QUICK_ADD_ID: &str = "draftr-tasks-quick-add";
pub const TASKS_DUE_INPUT_ID: &str = "draftr-tasks-due-input";
pub const TASKS_EDIT_TEXT_ID: &str = "draftr-tasks-edit-text";
pub const TASKS_EDIT_DUE_ID: &str = "draftr-tasks-edit-due";
pub const TASKS_SEARCH_ID: &str = "draftr-tasks-search";
#[allow(dead_code)]
pub const TRANSFORMS_INPUT_ID: &str = "draftr-transforms-input";
#[allow(dead_code)]
pub const STYLE_SAMPLE_ID: &str = "draftr-style-sample";
pub const TONE_COMPARISON_INPUT_ID: &str = "draftr-tone-comparison-input";
#[allow(dead_code)]
pub const MEETING_ASK_INPUT_ID: &str = "draftr-meeting-ask-input";
pub const SETTINGS_SEARCH_ID: &str = "draftr-settings-search";
pub const HELP_SEARCH_ID: &str = "draftr-help-search";
pub const HELP_FEEDBACK_INPUT_ID: &str = "draftr-help-feedback-input";
pub const HELP_FEEDBACK_CONTACT_ID: &str = "draftr-help-feedback-contact";
pub const REPORT_PROBLEM_NOTE_ID: &str = "draftr-report-problem-note";
pub const REPORT_PROBLEM_CONTACT_ID: &str = "draftr-report-problem-contact";
pub const TOUR_PRIMARY_BTN_ID: &str = "draftr-tour-primary-btn";
pub const VOICE_REC_CHANGE_BTN_ID: &str = "draftr-voice-rec-change-btn";
pub const AI_MODEL_CHANGE_BTN_ID: &str = "draftr-ai-model-change-btn";
pub const SCREEN_ASSISTANT_OPEN_BTN_ID: &str = "draftr-screen-assistant-open-btn";
pub const SCREEN_ASSISTANT_BACK_BTN_ID: &str = "draftr-screen-assistant-back-btn";

/// Clear native egui `TextEditState` (Undo/selection) for Rewrite text editors so Undo
/// never crosses draft boundaries.
pub fn clear_transforms_text_edit_state(ctx: &eframe::egui::Context) {
    ctx.data_mut(|data| {
        for id in [TRANSFORMS_INPUT_ID, transform_editor::INSTRUCTION] {
            data.remove::<eframe::egui::text_edit::TextEditState>(eframe::egui::Id::new(id));
        }
    });
}

/// Clear native egui `TextEditState` (Undo/selection) for Help feedback fields after send or Clear.
pub fn clear_help_feedback_text_edit_state(ctx: &eframe::egui::Context) {
    ctx.data_mut(|data| {
        for id in [HELP_FEEDBACK_INPUT_ID, HELP_FEEDBACK_CONTACT_ID] {
            data.remove::<eframe::egui::text_edit::TextEditState>(eframe::egui::Id::new(id));
        }
    });
}

/// Clear native egui `TextEditState` (Undo/selection) for the Report a problem modal fields.
pub fn clear_report_problem_text_edit_state(ctx: &eframe::egui::Context) {
    ctx.data_mut(|data| {
        for id in [REPORT_PROBLEM_NOTE_ID, REPORT_PROBLEM_CONTACT_ID] {
            data.remove::<eframe::egui::text_edit::TextEditState>(eframe::egui::Id::new(id));
        }
    });
}

/// RAII frame guard preventing `egui-0.31.1` from emitting an `accesskit::TreeUpdate` whose
/// `focus` points to a widget `Id` absent from `this_pass.accesskit_state.nodes` (which panics
/// `accesskit_consumer-0.26.0` at `src/tree.rs:34`). Any unrendered focus target is deferred by
/// one frame (max 1 retry per target so permanently unrendered widgets never cause a repaint loop).
pub struct AccessKitFocusGuard {
    ctx: eframe::egui::Context,
}

impl AccessKitFocusGuard {
    pub fn new(ctx: &eframe::egui::Context) -> Self {
        begin_accesskit_focus_frame(ctx);
        Self { ctx: ctx.clone() }
    }
}

impl Drop for AccessKitFocusGuard {
    fn drop(&mut self) {
        end_accesskit_focus_frame(&self.ctx);
    }
}

fn deferred_accesskit_focus_keys(ctx: &eframe::egui::Context) -> (eframe::egui::Id, eframe::egui::Id) {
    let vp = ctx.viewport_id();
    (
        eframe::egui::Id::new(("draftr_deferred_ak_focus", vp)),
        eframe::egui::Id::new(("draftr_applied_ak_focus", vp)),
    )
}

#[cfg(test)]
pub fn pending_deferred_accesskit_focus(ctx: &eframe::egui::Context) -> Option<eframe::egui::Id> {
    let (pending_key, _) = deferred_accesskit_focus_keys(ctx);
    ctx.data(|d| d.get_temp::<eframe::egui::Id>(pending_key))
}

pub fn begin_accesskit_focus_frame(ctx: &eframe::egui::Context) {
    let (pending_key, applied_key) = deferred_accesskit_focus_keys(ctx);
    let pending = ctx.data_mut(|d| {
        d.remove::<eframe::egui::Id>(applied_key);
        let id = d.get_temp::<eframe::egui::Id>(pending_key);
        d.remove::<eframe::egui::Id>(pending_key);
        id
    });
    if let Some(id) = pending {
        let esc_pressed = ctx.input(|i| i.key_pressed(eframe::egui::Key::Escape));
        if !esc_pressed && ctx.memory(|m| m.focused().is_none()) {
            ctx.data_mut(|d| d.insert_temp(applied_key, id));
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }
}

pub fn end_accesskit_focus_frame(ctx: &eframe::egui::Context) {
    let (pending_key, applied_key) = deferred_accesskit_focus_keys(ctx);
    let applied = ctx.data_mut(|d| {
        let id = d.get_temp::<eframe::egui::Id>(applied_key);
        d.remove::<eframe::egui::Id>(applied_key);
        id
    });
    let Some(fid) = ctx.memory(|m| m.focused()) else {
        return;
    };
    let missing_from_accesskit = ctx.viewport(|vp| {
        vp.this_pass
            .accesskit_state
            .as_ref()
            .is_some_and(|ak| !ak.nodes.contains_key(&fid))
    });
    if missing_from_accesskit {
        let newly_requested = !ctx.memory(|m| m.had_focus_last_frame(fid));
        ctx.memory_mut(|m| m.surrender_focus(fid));
        if newly_requested && applied != Some(fid) {
            ctx.data_mut(|d| d.insert_temp(pending_key, fid));
            ctx.request_repaint();
        }
    }
}

/// Returns `true` when Draftr's main window is visible on screen (neither hidden/parked to tray
/// nor minimized). Used to pause purely decorative animation timers without touching Lantern or
/// active audio/recording pipelines.
pub(crate) fn main_window_visible(ctx: &eframe::egui::Context) -> bool {
    !crate::winput::is_parked() && !ctx.input(|i| i.viewport().minimized.unwrap_or(false))
}
#[allow(dead_code)]
pub const MEETING_TEMPLATE_INSTR_ID: &str = "draftr-meeting-template-instr";
pub const MEETING_LIVE_NOTES_ID: &str = "draftr-meeting-live-notes";
pub const DICT_SNIPPET_EXPANSION_ID: &str = "draftr-dict-snippet-expansion";
pub const DICT_SEARCH_ID: &str = "draftr-dict-search";
pub const SNIPPET_SEARCH_ID: &str = "draftr-snippet-search";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SettingsSection {
    #[default]
    General,
    VoiceAi,
    Appearance,
    PromptLab,
    System,
    Integrations,
}

impl SettingsSection {
    pub const ALL: [Self; 6] = [
        Self::General,
        Self::VoiceAi,
        Self::Appearance,
        Self::PromptLab,
        Self::System,
        Self::Integrations,
    ];

    pub const DICTATION_ONLY: [Self; 4] = [
        Self::General,
        Self::VoiceAi,
        Self::Appearance,
        Self::System,
    ];

    pub fn visible_for(dictation_only: bool) -> &'static [Self] {
        if dictation_only {
            &Self::DICTATION_ONLY
        } else {
            &Self::ALL
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::VoiceAi => "Voice & AI",
            Self::Appearance => "Appearance",
            Self::PromptLab => "Prompt Lab",
            Self::System => "System",
            Self::Integrations => "Integrations",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim().to_ascii_lowercase().as_str() {
            "general" => Some(Self::General),
            "voice" | "voice-ai" | "voice_ai" | "ai" => Some(Self::VoiceAi),
            "appearance" | "themes" => Some(Self::Appearance),
            "lab" | "prompt" | "prompt-lab" | "prompt_lab" => Some(Self::PromptLab),
            "system" => Some(Self::System),
            "integrations" | "mcp" | "cli" => Some(Self::Integrations),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn keywords(self) -> &'static str {
        match self {
            Self::General => "general hotkey dictation clean paste mouse button command mode screen assistant gemini live vision screenshot speak tts voice zonos speed tone elevenlabs microphone destination preview floating card sound cues clipboard quiet whisper mode media pause resume audio playback music duck stacked messages app mode dictation only full workspace start minimized tray auto learn edits",
            Self::VoiceAi => "voice ai speech recognition engine parakeet whisper download model install built-in local llm llama server qwen vram unload idle ollama benchmark snippets voice triggers expansion templates cleanup gpu memory ai rewording keep words tighten",
            Self::Appearance => "appearance theme color scheme palette warm charcoal paper midnight sage contrast espresso nordic plum ocean obsidian mist blossom layout desk sidebar compact zoom capture exclude screen share lantern animation plotter letter word shape lissajous chladni spirograph lorenz phyllotaxis fourier ring",
            Self::PromptLab => "prompt lab target auto coding general writing checking provider claude openai gemini local",
            Self::System => "system shortcuts keyboard saved files clear drafts logs diagnostics version update updates release github auto report bug feedback crash",
            Self::Integrations => "integrations mcp model context protocol claude desktop cursor antigravity vscode cli command line deep links protocol hkcu vibe coding workspace symbols call auto detect zoom teams discord slack capture exclusion screen share toolbox plugins skills commands",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum HistoryGrouping {
    #[default]
    Day,
    App,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum InsightsTab {
    #[default]
    Overview,
    VoiceProfile,
    History,
}

impl InsightsTab {
    pub const ALL: [Self; 3] = [Self::Overview, Self::VoiceProfile, Self::History];

    pub fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::VoiceProfile => "Voice Profile",
            Self::History => "History",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VocabTriageUndoRecord {
    AddedTerm {
        entry_id: u64,
        term: String,
        was_dismissed: bool,
    },
    AcceptedSuggestion {
        entry_id: u64,
        suggestion: crate::dictionary::AutoLearnSuggestion,
    },
    DismissedTerm(String),
    DismissedSuggestion(crate::dictionary::AutoLearnSuggestion),
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct InsightsUiState {
    pub tab: InsightsTab,
    pub range_days: u32,
    pub selected_day: Option<String>,
    pub generating_narrative: bool,
    pub narrative_error: Option<String>,
    pub export_status: Option<String>,
    pub category_filter: Option<crate::insights::AppCategory>,
    pub show_all_kpis: bool,
    pub vocab_undo: Option<VocabTriageUndoRecord>,
    pub vocab_session_reviewed: usize,
    /// The part of Insights whose picture is being looked at, before it is saved.
    pub sharing: Option<InsightsTab>,
}

impl Default for InsightsUiState {
    fn default() -> Self {
        Self {
            tab: InsightsTab::Overview,
            range_days: 30,
            selected_day: None,
            generating_narrative: false,
            narrative_error: None,
            export_status: None,
            category_filter: None,
            show_all_kpis: false,
            vocab_undo: None,
            vocab_session_reviewed: 0,
            sharing: None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum ScratchpadUndoRecord {
    DeletedNote(crate::scratchpad::ScratchNote),
    RestoredVersion {
        note_id: u64,
        restored: Box<crate::scratchpad::ScratchNote>,
        previous_title: String,
        previous_body: String,
        previous_versions: Vec<crate::scratchpad::NoteVersion>,
        previous_updated_unix: u64,
    },
    DeletedFolder {
        folder: crate::scratchpad::Folder,
        note_ids: Vec<u64>,
        meeting_ids: Vec<u64>,
    },
}

#[derive(Clone, Debug)]
pub enum TasksUndoRecord {
    DeletedTask(crate::tasks::StandaloneTask),
    ClearedCompleted(Vec<crate::tasks::StandaloneTask>),
}

#[derive(Clone, Debug)]
pub struct ScratchpadDirtyEdit {
    pub note_id: u64,
    pub title: String,
    pub body: String,
    pub baseline: crate::scratchpad::ScratchNote,
    pub edited_at: std::time::Instant,
    pub retry_after: Option<std::time::Instant>,
    pub validation_failed: bool,
}

/// Which part of the new Notes page shows. Original has these in drawers and menus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotesPart {
    #[default]
    Notes,
    Folders,
    Versions,
    More,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct ScratchpadUiState {
    pub part: NotesPart,
    pub hide_list: bool,
    /// Where the folder being made or changed on the new page will show.
    pub folder_scope: crate::scratchpad::FolderScope,
    pub selected_note_id: Option<u64>,
    pub selected_folder_id: Option<String>,
    pub filter: String,
    pub new_folder_name: String,
    pub new_folder_color: u8,
    pub new_folder_shared: bool,
    pub show_folder_creator: bool,
    pub renaming_folder_id: Option<String>,
    pub rename_folder_name: String,
    pub show_versions: bool,
    pub compact_editor_open: bool,
    pub compact_layout_active: bool,
    pub editor_title: String,
    pub editor_body: String,
    pub dirty: bool,
    pub dirty_note: Option<ScratchpadDirtyEdit>,
    pub last_undo: Option<ScratchpadUndoRecord>,
    pub focus_search_requested: bool,
    pub focus_body_requested: bool,
    pub focus_rename_requested: bool,
    pub error: Option<String>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct TasksUiState {
    pub filter: TaskFilter,
    pub search: String,
    pub new_task_text: String,
    pub new_task_priority: TaskPriority,
    pub new_task_due: String,
    pub editing_task_id: Option<u64>,
    pub edit_session: u64,
    pub edit_text: String,
    pub edit_due: String,
    /// Picked in the new page's form. Original changes it on the row.
    pub edit_priority: TaskPriority,
    pub last_undo: Option<TasksUndoRecord>,
    pub focus_search_requested: bool,
    pub focus_edit_requested: bool,
    pub error: Option<String>,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct TransformsUiState {
    pub previous_draft: Option<u64>,
    pub selected_recipe_id: String,
    pub input_text: String,
    pub(crate) editor: transform_editor::TransformEditor,
    pub creating_custom: bool,
    pub editing_recipe: Option<String>,
    pub custom_name: String,
    pub custom_desc: String,
    pub custom_prompt: String,
    pub auto_apply_app_input: String,
    pub error: Option<String>,
    pub last_deleted_recipe: Option<crate::transforms::TransformRecipe>,
    pub recipe_form_version: u64,
}

impl TransformsUiState {
    pub fn recipe_form_open(&self) -> bool {
        self.creating_custom || self.editing_recipe.is_some()
    }

    pub fn begin_create_custom(&mut self) {
        self.close_recipe_form();
        self.creating_custom = true;
    }

    pub fn begin_edit_recipe(&mut self, recipe: &crate::transforms::TransformRecipe) {
        self.recipe_form_version = self.recipe_form_version.wrapping_add(1);
        self.creating_custom = false;
        self.editing_recipe = Some(recipe.id.clone());
        self.custom_name.clone_from(&recipe.name);
        self.custom_desc.clone_from(&recipe.description);
        self.custom_prompt.clone_from(&recipe.prompt);
        self.error = None;
    }

    pub fn close_recipe_form(&mut self) {
        self.recipe_form_version = self.recipe_form_version.wrapping_add(1);
        self.creating_custom = false;
        self.editing_recipe = None;
        self.custom_name.clear();
        self.custom_desc.clear();
        self.custom_prompt.clear();
        self.error = None;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DictionaryTab {
    #[default]
    Dictionary,
    Snippets,
}

impl DictionaryTab {
    #[allow(dead_code)]
    pub const ALL: [Self; 2] = [Self::Dictionary, Self::Snippets];

    pub fn label(self) -> &'static str {
        match self {
            Self::Dictionary => "Dictionary",
            Self::Snippets => "Snippets",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DictionarySort {
    #[default]
    StarredFirst,
    Newest,
    Alpha,
}

impl DictionarySort {
    pub const ALL: [Self; 3] = [Self::StarredFirst, Self::Newest, Self::Alpha];

    pub fn label(self) -> &'static str {
        match self {
            Self::StarredFirst => "Starred first",
            Self::Newest => "Newest",
            Self::Alpha => "A–Z",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DictionaryUndoRecord {
    RemovedEntry(crate::dictionary::DictionaryEntry),
    RemovedSnippet {
        index: usize,
        snippet: crate::snippets::Snippet,
    },
    DismissedSuggestion(crate::dictionary::AutoLearnSuggestion),
    DismissedPhraseSuggestion {
        fingerprint: String,
        label: String,
    },
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct DictionaryUiState {
    pub presets: presets::State,
    pub tab: DictionaryTab,
    pub dict_search: String,
    pub snippet_search: String,
    pub sort: DictionarySort,
    pub wrong_input: String,
    pub right_input: String,
    pub case_sensitive: bool,
    pub only_starred: bool,
    pub dict_composer_open: bool,
    pub show_all_suggestions: bool,
    pub cached_phrase_key: (usize, u64, usize, usize, usize),
    pub cached_phrase_suggestions: Vec<crate::snippets::LocalPhraseSuggestion>,
    pub error: Option<String>,
    pub editing_entry_id: Option<u64>,
    pub edit_wrong_input: String,
    pub edit_right_input: String,
    pub edit_case_sensitive: bool,
    pub snippet_composer_open: bool,
    pub snippet_trigger: String,
    pub snippet_expansion: String,
    pub snippet_category: String,
    pub snippet_format: SnippetFormat,
    pub editing_snippet_idx: Option<usize>,
    pub snippet_error: Option<String>,
    pub focus_dict_wrong: bool,
    pub focus_snippet_trigger: bool,
    pub scroll_to_snippet_form: bool,
    /// Set for each redraw: the last yes or no to a new word can be taken back.
    pub can_undo_answer: bool,
    pub scroll_to_word_form: bool,
    pub last_removed: Option<DictionaryUndoRecord>,
}

impl DictionaryUiState {
    pub fn clear_dict_form(&mut self) {
        self.wrong_input.clear();
        self.right_input.clear();
        self.case_sensitive = false;
        self.error = None;
        self.editing_entry_id = None;
        self.edit_wrong_input.clear();
        self.edit_right_input.clear();
        self.edit_case_sensitive = false;
    }

    pub fn clear_snippet_form(&mut self) {
        self.snippet_trigger.clear();
        self.snippet_expansion.clear();
        self.snippet_category.clear();
        self.snippet_format = SnippetFormat::Plain;
        self.editing_snippet_idx = None;
        self.snippet_error = None;
        self.scroll_to_snippet_form = false;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToneRuleSource {
    Style,
    History,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct StyleUiState {
    pub selected_category: StyleCategory,
    pub new_sample_text: String,
    pub error: Option<String>,
    pub preview_input: String,
    pub fine_tune_open: bool,
    pub samples_open: bool,
    pub preview_edit_open: bool,
    pub paste_open: bool,
    pub exception_app_input: String,
    pub exception_tone: TonePreset,
    pub exception_error: Option<String>,
    pub tone_comparison: ToneComparisonUiState,
    /// What brings back the sample or app that was just removed.
    pub removed: Option<UiAction>,
}

impl StyleUiState {
    pub fn select_category(&mut self, cat: StyleCategory) -> bool {
        if self.selected_category == cat {
            return false;
        }
        self.selected_category = cat;
        self.error = None;
        self.removed = None;
        self.paste_open = false;
        self.new_sample_text.clear();
        self.preview_edit_open = false;
        self.preview_input.clear();
        self.tone_comparison.clear_results();
        true
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct HelpUiState {
    pub search: String,
    pub active_topic: String,
    pub mcp_test_result: Option<Result<String, String>>,
    pub checklist_open: bool,
    pub feedback_draft: String,
    pub feedback_contact: String,
    pub feedback_sending: bool,
    pub feedback_status: Option<Result<String, String>>,
    pub focus_feedback_requested: bool,
    /// Only the new pages use it.
    pub page: help::page::PageState,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct CallBannerState {
    pub detected: Option<DetectedCall>,
    pub snoozed_until_label: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct LabAssessmentView {
    pub score: Option<f32>,
    pub prev_score: Option<f32>,
    pub summary: String,
    pub gaps: Vec<String>,
    pub gap_tiers: Vec<String>,
    pub criteria: Vec<(String, f32)>,
    pub by: String,
    pub evaluated_rev: Option<usize>,
    pub ready_as_written: bool,
    pub ceiling_reason: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ArchivedDraftItem {
    pub id: String,
    pub label: String,
    pub text: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HomeDrawer {
    #[default]
    None,
    VoiceTest,
    AudioFile,
}

#[derive(Clone, Debug, Default)]
pub struct KeptState {
    pub scroll_to_review: bool,
    pub unsaved: bool,
    pub ids: Vec<u64>,
    pub open: bool,
    pub selected: Vec<u64>,
    pub confirm: bool,
    pub expanded: Option<u64>,
    pub more: Option<u64>,
    pub copied: Option<(u64, std::time::Instant)>,
    pub notice_ids: Vec<u64>,
    pub clipboard_hidden_generation: Option<u64>,
    pub recovery_feedback: String,
}

pub fn kept_label(id: u64) -> String {
    const WORKSPACE: u64 = 1 << 63;
    if id & WORKSPACE != 0 {
        format!("W{}", id & !WORKSPACE)
    } else {
        format!("#{id}")
    }
}

#[derive(Clone, Debug, Default)]
pub struct DictateUiState {
    pub sandbox_text: String,
    pub voice_test: bool,
    pub recording_mode: crate::engine::RecordingMode,
    pub kept: KeptState,
    pub active_info_card_idx: usize,
    pub hands_free: bool,
    /// This computer has no speech model at all.
    pub speech_missing: bool,
    pub file_picker_open: bool,
    pub active_drawer: HomeDrawer,
    pub polishing_active: bool,
    pub live_clean_stream: String,
    /// Off when Windows animations are off, and in saved pictures.
    pub lively: bool,
    /// The words you just said, shown large on the new Home.
    pub landed: Option<dictate_lab::talk::Landed>,
    /// Your words have the place of the dashboard.
    pub talking: bool,
    /// What macOS allows. `None` on Windows.
    pub permissions: Option<crate::permissions::State>,
    /// Why the talk key is off on a Mac that allows it, for example a password field somewhere.
    pub key_trouble: String,
}

impl DictateUiState {
    /// macOS doesn't let Draftr use the microphone.
    pub fn mic_off(&self) -> bool {
        self.permissions.is_some_and(|s| s.mic_off())
    }

    /// macOS doesn't let Draftr notice the talk key or paste.
    pub fn keys_off(&self) -> bool {
        self.permissions.is_some_and(|s| !s.access.keys)
    }
}

#[derive(Clone, Debug)]
pub struct FloatingAnnotationState {
    pub quote: String,
    pub note: String,
    pub anchor_pos: [f32; 2],
    pub opened_frame: u64,
    pub needs_focus: bool,
}

#[derive(Clone, Debug)]
pub enum LabUndoRecord {
    DeletedArchived { title: String, draft_json: String },
    DismissedWorkspaceRetained { text: String, message: String },
    DismissedAppRetained { text: String, reason: String },
}

#[derive(Clone, Debug, Default)]
pub struct LabUiState {
    pub draft: String,
    pub prev_draft: Option<String>,
    pub show_diff: bool,
    pub draft_selection: Option<(usize, usize, String)>,
    pub right_drag_selection: Option<(usize, usize, bool)>,
    pub floating_annotation: Option<FloatingAnnotationState>,
    pub busy_label: String,
    pub stream_chars: usize,
    pub status_note: String,
    pub status_kind: String,
    pub status_retained: bool,
    pub unsaved_recovery: bool,
    pub error: Option<String>,
    pub saved_note: String,
    pub version_label: String,
    pub revisions: Vec<(usize, String)>,
    pub current_rev: usize,
    pub assessment: Option<LabAssessmentView>,
    pub assessment_stale: bool,
    pub score_breakdown_pinned: bool,
    pub show_models_popover: bool,
    pub show_more_menu: bool,
    pub show_library: bool,
    pub save_fav_open: bool,
    pub save_fav_name: String,
    pub last_removed_favorite: Option<(usize, Favorite)>,
    pub last_undo: Option<LabUndoRecord>,
    pub archived: Vec<ArchivedDraftItem>,
    pub selected_archived: String,
    pub show_archived: bool,
    pub show_recovery: bool,
    pub selected_gaps: HashSet<usize>,
    pub expanded_annotations: HashSet<usize>,
    pub gaps_signature: String,
    pub custom_annotations: Vec<String>,
    pub annotation_draft: String,
    pub project_folder: Option<String>,
    pub show_project_popover: bool,
    pub show_project_context_preview: bool,
    pub project_path_input: String,
    pub project_scanning: bool,
    pub project_error: Option<String>,
    pub project_preview: Option<crate::project_context::ProjectContextPreview>,
    pub toolbox_summary: Option<String>,
    pub toolbox_error: Option<String>,
}

impl LabUiState {
    /// The library or the project folder is open.
    pub fn panel_open(&self) -> bool {
        self.show_library || self.show_archived || self.show_recovery || self.show_project_popover
    }

    pub fn clear_draft_ephemeral(&mut self, clear_annotations: bool) {
        self.gaps_signature.clear();
        self.expanded_annotations.clear();
        self.floating_annotation = None;
        self.draft_selection = None;
        if clear_annotations {
            self.custom_annotations.clear();
            self.annotation_draft.clear();
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct MeetingUiState {
    pub active: bool,
    pub summarizing: bool,
    pub elapsed_secs: f32,
    pub include_system_audio: bool,
    pub status_text: String,
    pub notes: Vec<MeetingNote>,
    pub expanded_transcripts: HashSet<String>,
    pub filter: String,
    // Wave 4 upgrades: folders, templates, skills, Ask-a-Meeting drawer & speaker rename
    pub selected_folder_id: Option<String>,
    pub selected_template_id: String,
    pub selected_meeting_id: Option<u64>,
    pub ask_drawer_open: bool,
    pub ask_all_meetings: bool,
    pub ask_input: String,
    pub skill_output: Option<(String, String)>,
    pub skill_source_incomplete: bool,
    pub skill_source_unreviewed_speakers: bool,
    pub skill_running: bool,
    pub skill_progress: Option<(usize, usize)>,
    pub skill_note_id: Option<u64>,
    pub skill_error: Option<String>,
    pub last_deleted_note: Option<MeetingNote>,
    pub mic_level: f32,
    pub system_level: f32,
    pub mic_muted_for_dictation: bool,
    pub live_notes: String,
    pub live_segments: Vec<crate::meeting::TranscriptSegment>,
    pub live_transcript_open: bool,
    pub browse_archive_during_live: bool,
    pub browsed_other_during_live: bool,
    pub compact_detail_open: bool,
    pub hide_list: bool,
    pub ready_banner_note_id: Option<u64>,
    pub last_seen_completed_note_id: Option<u64>,
    pub dirty_my_notes: Option<(u64, String, std::time::Instant)>,
    pub renaming_title_id: Option<u64>,
    pub rename_title_buf: String,
    pub template_changed_note_id: Option<u64>,
    pub jump_to_timestamp_secs: Option<u64>,
    pub custom_template_open: bool,
    pub custom_template_name: String,
    pub custom_template_sections: String,
    pub custom_template_instructions: String,
    pub renaming_speaker: Option<(u64, String, String)>,
    pub speaker_picker: Option<(u64, usize)>,
    pub undo_speaker: Option<crate::meeting::SpeakerChange>,
    pub undo_speaker_rename: Option<(u64, String, Option<String>)>,
    /// What the new Meet page shows.
    pub part: MeetPart,
    /// Cancel was pressed while it would lose something, and is being asked about.
    pub confirm_discard: bool,
    /// Stopped, but the end of the call isn't written down yet.
    pub last_words: bool,
    /// The computer's sound was wanted, but could not be recorded.
    pub system_sound_failed: bool,
    /// The answer that was closed, by its version.
    pub closed_answer: Option<u64>,
    /// The side menu already names the microphone.
    pub mic_in_menu: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MeetPart {
    #[default]
    Calls,
    Templates,
    /// What Draftr can make from the open call.
    Make,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct HistoryStatsView {
    pub today: usize,
    pub week_count: usize,
    pub words_week: usize,
    pub minutes_week: f64,
    pub wpm: u64,
    pub latency: f64,
    pub trend_today: Vec<Option<usize>>,
    pub trend_words: Vec<Option<usize>>,
    pub trend_wpm: Vec<Option<u64>>,
    pub trend_latency: Vec<Option<f64>>,
    /// Today and the six days before it, oldest first.
    pub days: [DayStats; 7],
}

/// What you dictated on one calendar day. Commands, imported files and voice tests don't count.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DayStats {
    pub count: usize,
    pub words: usize,
    pub seconds: f64,
    /// Monday is 0.
    pub weekday: u8,
}

#[derive(Clone, Debug, Default)]
pub struct HistoryUiState {
    pub filter: String,
    pub grouping: HistoryGrouping,
    pub open_ids: HashSet<usize>,
    pub collapsed_groups: HashSet<String>,
    pub selected_group: Option<String>,
    pub jump_target: Option<String>,
    pub jump_frames: u8,
    pub display_limit: usize,
    pub last_filter: String,
    pub confirm_clear: bool,
    pub day_filter: Option<String>,
    pub category_filter: Option<crate::insights::AppCategory>,
    pub fixes_only: bool,
    /// Only on the new page.
    pub app_filter: Option<String>,
    pub drill_query: bool,
    pub cached_icon_map: std::sync::Arc<std::collections::HashMap<String, String>>,
    pub cached_icon_sig: (usize, u64, usize),
}

impl HistoryUiState {
    pub fn has_drill(&self) -> bool {
        self.day_filter.is_some()
            || self.category_filter.is_some()
            || self.fixes_only
            || (self.drill_query && !self.filter.trim().is_empty())
    }

    pub fn clear_drill(&mut self) {
        self.day_filter = None;
        self.category_filter = None;
        self.fixes_only = false;
        self.app_filter = None;
        if self.drill_query {
            self.filter.clear();
            self.drill_query = false;
        }
    }
}

#[derive(Clone, Debug)]
pub struct HotkeyModalState {
    pub open: bool,
    pub target: crate::settings_bridge::HotkeySlot,
    pub can_clear: bool,
    pub listening: bool,
    pub captured_value: String,
    pub captured_label: String,
    pub warning_level: String, // "", "clear", "warning", "blocked"
    pub warning_message: String,
    pub warning_acknowledged: bool,
    pub controller_mode: bool,
}

impl Default for HotkeyModalState {
    fn default() -> Self {
        Self {
            open: false,
            target: crate::settings_bridge::HotkeySlot::PlainDictation,
            can_clear: false,
            listening: false,
            captured_value: String::new(),
            captured_label: String::new(),
            warning_level: String::new(),
            warning_message: String::new(),
            warning_acknowledged: false,
            controller_mode: false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ThemeFilter {
    #[default]
    All,
    Dark,
    Light,
}

#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct SettingsUiState {
    /// Which part of the new Settings page is open. Classic pages and Original don't use it.
    pub page: settings::page::PageState,
    /// Refresh from the saved permission before rendering either settings layout.
    pub mcp_access_warning: Option<&'static str>,
    /// What macOS allows. `None` on Windows.
    pub permissions: Option<crate::permissions::State>,
    pub section: SettingsSection,
    pub filter: String,
    pub claude_model_input: String,
    pub claude_model_error: Option<String>,
    pub claude_custom_open: bool,
    pub openai_model_input: String,
    pub openai_model_error: Option<String>,
    pub openai_custom_open: bool,
    pub gemini_model_input: String,
    pub gemini_model_error: Option<String>,
    pub gemini_custom_open: bool,
    pub assistant_live_model_input: String,
    pub assistant_live_model_error: Option<String>,
    pub assistant_live_model_custom_open: bool,
    pub gemini_live_voices: Vec<crate::gemini_live::GeminiVoiceInfo>,
    pub gemini_live_voices_loading: bool,
    pub gemini_live_voices_loaded: bool,
    pub gemini_live_voices_error: Option<String>,
    pub gemini_live_voice_filter: String,
    pub gemini_live_custom_voice_open: bool,
    pub gemini_live_custom_voice_input: String,
    pub gemini_live_custom_voice_error: Option<String>,
    pub gemini_live_voice_verification: Option<(String, crate::gemini_live::LiveVoiceVerification)>,
    pub windows_voices: Vec<crate::tts::WindowsVoiceInfo>,
    pub windows_voices_loaded: bool,
    pub elevenlabs_voices: Vec<crate::tts::ElevenLabsVoiceInfo>,
    pub elevenlabs_voices_loaded: bool,
    pub elevenlabs_voices_loading: bool,
    pub elevenlabs_voices_error: Option<String>,
    pub elevenlabs_voice_filter: String,
    pub voice_preview_active: Option<String>,
    pub voice_preview_loading: bool,
    pub voice_preview_error: Option<String>,
    pub zonos_supervisor_status: crate::zonos::ZonosSupervisorStatus,
    pub zonos_local_voices: Vec<crate::zonos::ZonosVoiceOption>,
    pub zonos_url_input: String,
    pub zonos_url_error: Option<String>,
    pub zonos_status: Option<crate::tts::ZonosStatus>,
    pub zonos_checking: bool,
    pub zonos_paths_open: bool,
    pub confirm_clear_drafts: bool,
    pub confirm_clear_logs: bool,
    pub confirm_clear_history: bool,
    pub zonos_speed_draft: Option<f32>,
    pub diagnostics_summary: String,
    pub has_recent_crash: bool,
    pub recent_error_count: usize,
    // Wave 4 upgrades: Vibe Coding roots & Integrations MCP client config/handshake
    pub vibe_root_input: String,
    pub vibe_root_error: Option<String>,
    pub toolbox_path_input: String,
    pub toolbox_path_error: Option<String>,
    pub toolbox_stats: crate::toolbox::ToolboxStats,
    pub mcp_client_tab: String,
    pub mcp_client_copied: Option<String>,
    pub mcp_test_status: Option<Result<String, String>>,
    pub mcp_test_running: bool,
    pub deeplink_reg_state: crate::deeplink::ProtocolRegistrationState,
    pub cli_binary_present: Option<bool>,
    pub zoom_draft: Option<f32>,
    pub lantern_preview: crate::lantern_anim::VoiceAnimState,
    pub lantern_preview_t: f64,
    pub lantern_scroll_accum: f32,
    pub lantern_page_scroll_until: f64,
    pub lantern_wheel_suppress_until: f64,
    pub voice_modal: u8,
    pub voice_ai_tab: u8,
    pub models_refreshing: bool,
    pub style_ui: StyleUiState,
    pub screen_assistant_open: bool,
    pub compact_nav_open: bool,
    pub compact_search_open: bool,
    pub theme_filter: ThemeFilter,
    pub theme_deck_collapsed: bool,
    pub search_highlight_key: Option<String>,
    pub search_highlight_until: f64,
    pub search_scroll_to_key: Option<String>,
    pub search_scroll_align_top: bool,
    pub search_scroll_frames_left: u8,
    pub api_key_inputs: [String; 4],
    pub api_key_reveal: [bool; 4],
    pub api_key_editor_open: [bool; 4],
    pub api_key_status: Option<(String, bool)>,
    pub custom_ollama_model_input: String,
    pub custom_ollama_model_error: Option<String>,
    pub transcribe_upgrade_dismissed: bool,
}

impl SettingsUiState {
    pub fn clear_api_key_drafts(&mut self) {
        for input in &mut self.api_key_inputs {
            input.clear();
        }
        self.api_key_reveal = [false; 4];
        self.api_key_editor_open = [false; 4];
    }
}

#[derive(Clone, Debug, Default)]
pub struct ToneComparisonUiState {
    pub open: bool,
    pub source: String,
    pub rows: [Option<Result<crate::engine::TonePreview, String>>; StyleLevel::ALL.len()],
    pub running: bool,
    pub status: Option<String>,
}

impl ToneComparisonUiState {
    pub fn clear_results(&mut self) {
        self.rows.fill(None);
        self.running = false;
        self.status = None;
    }
}

#[derive(Clone, Debug, Default)]
pub struct ModelStatusSnapshot {
    pub active_speech_id: String,
    pub parakeet_installed: bool,
    pub transcribe_v060_ready: bool,
    pub transcribe_upgrade_available: bool,
    pub installed_whisper_ids: HashSet<String>,
    pub installed_speech_ids: HashSet<String>,
    pub install_active: bool,
    pub install_kind: String,
    pub install_target_id: String,
    pub install_stage: String,
    pub install_progress: f32,
    pub install_error: Option<String>,
    pub benchmark_active: bool,
    pub benchmark_target_kind: String,
    pub benchmark_target_id: String,
    pub benchmark_stage: String,
    pub benchmark_progress: f32,
    pub benchmark_error: Option<String>,
    pub saved_benchmarks: SavedBenchmarks,
}

/// Read-only view of app data passed to every UI screen.
#[allow(dead_code)]
pub struct UiView<'a> {
    pub page: Page,
    pub settings: &'a Settings,
    pub snap: &'a Snap,
    pub levels: &'a VecDeque<f32>,
    pub history: &'a [HistoryEntry],
    pub history_stats: &'a HistoryStatsView,
    pub favorites: &'a [Favorite],
    pub vocab_suggestions: &'a [String],
    pub models: &'a [String],
    pub ollama_available: bool,
    pub mics: &'a [String],
    pub model_status: &'a ModelStatusSnapshot,
    pub update_status: &'a crate::updater::UpdateSnapshot,
    pub api_keys_present: (bool, bool, bool), // (anthropic, openai, gemini)
    pub elevenlabs_key_present: bool,
    pub hotkey_display: &'a str,
    pub hotkey_parts: &'a [String],
    pub demo_recording: bool,
    pub demo_score_tooltip: bool,
    pub retained: &'a [(String, String)],
    pub clipboard_recovery: bool,
    pub assistant_reply: Option<&'a crate::engine::AssistantReply>,
    pub assistant_speaking: bool,
    /// A meeting is being recorded or transcribed.
    pub meeting_active: bool,
    /// Only the summary of the last meeting is still running. Dictation works.
    pub meeting_summarizing: bool,
    pub file_import: &'a crate::engine::FileImportSnapshot,
    pub toast: Option<&'a str>,
    pub time_secs: f64,

    // Wave 3/4 locked read-only stores, status snapshots & tour registry
    pub dictionary: &'a DictionaryStore,
    pub folders: &'a FolderStore,
    pub scratchpad: &'a ScratchpadStore,
    pub tasks_store: &'a TaskStore,
    pub unified_tasks: &'a [UnifiedTask],
    pub transforms: &'a TransformStore,
    pub transform_run: &'a TransformRunState,
    pub style_profile: &'a StyleProfileStore,
    pub insights_report: &'a InsightsSnapshot,
    pub voice_profile: &'a VoiceProfile,
    pub voice_profile_cache: &'a VoiceProfileCache,
    pub meeting_templates: &'a [MeetingTemplate],
    pub meeting_skills: &'a [MeetingSkill],
    pub meeting_qa: &'a MeetingQaState,
    pub local_llm_status: &'a LocalLlmStatus,
    pub installed_local_llm_ids: &'a HashSet<String>,
    pub vibe_stats: &'a VibeIndexStats,
    pub active_call: Option<&'a DetectedCall>,
    pub tour_registry: &'a TourRegistry,
    pub checklist: &'a SetupChecklist,
    pub mic_quiz: &'a MicQuizState,
    pub stacked_in_flight: usize,
    pub deeplink_os_registered: bool,
    pub feature_options_open: Option<FeatureWindow>,
    pub engine_popover_open: Option<FeatureWindow>,
}

/// Convenience holder for unit tests constructing `UiView` snapshots.
#[cfg(test)]
#[allow(dead_code)]
pub struct TestUiStores {
    pub dictionary: DictionaryStore,
    pub folders: FolderStore,
    pub scratchpad: ScratchpadStore,
    pub tasks_store: TaskStore,
    pub unified_tasks: Vec<UnifiedTask>,
    pub transforms: TransformStore,
    pub transform_run: TransformRunState,
    pub style_profile: StyleProfileStore,
    pub insights_report: InsightsSnapshot,
    pub voice_profile: VoiceProfile,
    pub voice_profile_cache: VoiceProfileCache,
    pub meeting_templates: Vec<MeetingTemplate>,
    pub meeting_skills: Vec<MeetingSkill>,
    pub meeting_qa: MeetingQaState,
    pub local_llm_status: LocalLlmStatus,
    pub installed_local_llm_ids: HashSet<String>,
    pub vibe_stats: VibeIndexStats,
    pub tour_registry: TourRegistry,
    pub checklist: SetupChecklist,
    pub mic_quiz: MicQuizState,
}

#[cfg(test)]
impl Default for TestUiStores {
    fn default() -> Self {
        Self {
            dictionary: DictionaryStore::default(),
            folders: FolderStore::default(),
            scratchpad: ScratchpadStore::default(),
            tasks_store: TaskStore::default(),
            unified_tasks: Vec::new(),
            transforms: TransformStore::default(),
            transform_run: TransformRunState::default(),
            style_profile: StyleProfileStore::default(),
            insights_report: InsightsSnapshot::default(),
            voice_profile: VoiceProfile::default(),
            voice_profile_cache: VoiceProfileCache::default(),
            meeting_templates: crate::meeting_qa::builtin_templates(),
            meeting_skills: crate::meeting_qa::builtin_skills(),
            meeting_qa: MeetingQaState::default(),
            local_llm_status: LocalLlmStatus {
                runtime_installed: false,
                running: false,
                model_id: None,
                cpu_fallback: false,
                in_flight: 0,
                idle_unload_secs: crate::local_llm::DEFAULT_IDLE_UNLOAD_SECS,
                last_error: None,
            },
            installed_local_llm_ids: HashSet::new(),
            vibe_stats: VibeIndexStats::default(),
            tour_registry: TourRegistry::new(),
            checklist: SetupChecklist::default(),
            mic_quiz: MicQuizState::default(),
        }
    }
}

#[cfg(test)]
struct TestUiViewDefaults {
    snap: Snap,
    levels: VecDeque<f32>,
    mics: Vec<String>,
    history_stats: HistoryStatsView,
    model_status: ModelStatusSnapshot,
    update_status: crate::updater::UpdateSnapshot,
    file_import: crate::engine::FileImportSnapshot,
}

#[cfg(test)]
fn test_view_defaults() -> &'static TestUiViewDefaults {
    static DEFAULTS: std::sync::OnceLock<TestUiViewDefaults> = std::sync::OnceLock::new();
    DEFAULTS.get_or_init(|| TestUiViewDefaults {
        snap: Snap {
            phase: crate::engine::Phase::Idle,
            started: None,
            generation: 0,
            anchor: 0,
            engine: crate::engine::EngineState::Ready("Parakeet".into()),
            status: String::new(),
            live_text: String::new(),
            live_note: String::new(),
            recording_error: String::new(),
            outcome: None,
        },
        levels: VecDeque::new(),
        mics: vec!["Default Microphone".into()],
        history_stats: HistoryStatsView::default(),
        model_status: ModelStatusSnapshot::default(),
        update_status: crate::updater::UpdateSnapshot::default(),
        file_import: crate::engine::FileImportSnapshot::default(),
    })
}

/// Construct a default `UiView` for unit tests; override fields with struct update syntax.
#[cfg(test)]
pub(crate) fn make_test_view<'a>(page: Page, settings: &'a Settings) -> UiView<'a> {
    let d = test_view_defaults();
    let stores = test_stores();
    UiView {
        page,
        settings,
        snap: &d.snap,
        levels: &d.levels,
        history: &[],
        history_stats: &d.history_stats,
        favorites: &[],
        vocab_suggestions: &[],
        models: &[],
        ollama_available: false,
        mics: &d.mics,
        model_status: &d.model_status,
        update_status: &d.update_status,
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
        meeting_summarizing: false,
        file_import: &d.file_import,
        toast: None,
        time_secs: 0.0,
        dictionary: &stores.dictionary,
        folders: &stores.folders,
        scratchpad: &stores.scratchpad,
        tasks_store: &stores.tasks_store,
        unified_tasks: &stores.unified_tasks,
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
        tour_registry: &stores.tour_registry,
        checklist: &stores.checklist,
        mic_quiz: &stores.mic_quiz,
        stacked_in_flight: 0,
        deeplink_os_registered: false,
        feature_options_open: None,
        engine_popover_open: None,
    }
}

#[cfg(test)]
pub(crate) fn test_default_mics() -> &'static [String] {
    static MICS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    MICS.get_or_init(|| vec!["Default Microphone".into()])
}

#[cfg(test)]
pub(crate) fn test_stores() -> &'static TestUiStores {
    static STORES: std::sync::OnceLock<TestUiStores> = std::sync::OnceLock::new();
    STORES.get_or_init(TestUiStores::default)
}

/// Tokenize a UI search/filter query into trimmed lowercase non-empty terms.
pub(crate) fn query_tokens(query: &str) -> Vec<String> {
    crate::storage::query_tokens(query)
}

/// Selectable spoken voice backend for text-based Screen Assistant replies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssistantTtsBackend {
    Windows,
    Zonos,
    ElevenLabs,
}

/// Actions emitted by UI screens and handled by `DraftrApp`.
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub enum UiAction {
    // Navigation & lifecycle
    GoPage(Page),
    OpenWriting,
    GoInsightsTab(InsightsTab),
    GoDictionaryTab(DictionaryTab),
    /// Shows the words that are kept because a paste failed.
    ReviewKept,
    /// Loads the speech engine again, unless it is busy.
    RestartListening,
    OpenSettingsSection(SettingsSection),
    OpenScreenAssistantSettings,
    OpenWritingPreferences,
    ToggleSidebarCollapsed,
    SetSidebarCollapsed(bool),
    JumpToMeeting {
        meeting_id: u64,
        timestamp_secs: Option<u64>,
    },
    JumpToScratchNote(u64),
    RequestQuit,
    #[cfg(windows)]
    RequestCodexLiveSetup(bool),
    CopyText(String, &'static str), // (text, toast label)
    RestoreClipboard,
    DiscardClipboard,
    DismissRetained(usize),
    CopyKept(u64),
    MoveKept(u64),
    RemoveKept(Vec<u64>),
    DismissStorageWarning(usize),

    // Guided Tour, Info Cards, Setup Checklist & Mic Quiz
    TourStart,
    TourNext,
    TourPrev,
    TourSkip,
    TourFinish,
    TourSpotlight(String),
    TourLoadLabSample,
    DismissInfoBanner(String),
    RestoreAllInfoBanners,
    ChecklistComplete(String),
    ChecklistSkip(String),
    ChecklistUndo(String),
    ChecklistDismiss,
    ChecklistRestore,
    ChecklistReset,
    ChecklistOpenItem(String),
    MicQuizOpen,
    MicQuizClose,
    MicQuizSelectMic(String),
    MicQuizStartNoiseFloor,
    MicQuizStartWhisperTest,
    MicQuizFinishWhisperTest,
    MicQuizApplyRecommendations,
    RefreshMics,
    /// Opens the speech part of the first launch again.
    SetUpSpeech,

    // Call Auto-Detect banner
    CallRecordNow,
    CallSnooze30m,
    CallDismiss,

    // Dictate & Screen Assistant
    OpenHotkeyPicker,
    OpenCleanHotkeyPicker,
    StartDictation,
    FinishDictation,
    CancelDictation,
    StartScreenAssistant,
    StopAssistantSpeech,
    ReplayAssistantSpeech,
    SendAssistantToLab,
    DismissAssistantReply,
    ClearDictateSandbox,
    ClearRecordingError,
    /// Have macOS ask for a permission.
    AskPermission(crate::permissions::Need),
    OpenPermissionSettings(crate::permissions::Need),
    ShowPermissionSteps,
    HidePermissionNotice,
    OpenAudioFilePicker,
    ImportAudioFile(std::path::PathBuf),
    CancelAudioFileImport,
    ClearAudioFileImport,
    CopyAudioImport,
    SendAudioImportToLab,
    SendAudioImportToTransforms,
    SendRecentToWriting(String),
    ReturnToDraft(u64),
    SaveAudioImportToMeetings,
    SaveAudioImportToScratchpad,
    AcceptVocabSuggestion(String),
    DismissVocabSuggestion(String),
    ClearDismissedVocab,

    // Prompt Lab
    LabDraftChanged(String),
    LabDraftBlurred,
    LabCancel,
    LabNewDraft,
    LabEngineer {
        selected_gaps: Vec<String>,
        note: String,
    },
    LabRewriteScratch,
    LabScoreDraft,
    LabSelectRevision(usize),
    LabPasteDraft,
    LabSaveFavorite(String),
    LabLoadFavorite(usize),
    LabDeleteFavorite(usize),
    LabUndoDeleteFavorite,
    LabRestoreArchived(String),
    LabDeleteArchived(String),
    LabLoadRetained(usize),
    LabUndo,
    LabDismissUndo,
    LabBrowseProjectFolder,
    LabSetProjectFolder(Option<String>),
    LabRefreshProjectFolder,
    LabToggleProjectContextPreview,
    LabClearRecentFolders,
    LabPreviewInputsChanged,

    // Meetings & Meeting Intelligence
    MeetingToggleSystemAudio(bool),
    MeetingStart,
    MeetingStopAndSummarize,
    MeetingCancel,
    MeetingDelete(String),
    MeetingUndoDelete,
    MeetingRenameTitle {
        note_id: u64,
        title: String,
    },
    MeetingSetMyNotes {
        note_id: u64,
        my_notes: String,
    },
    MeetingResummarize(u64),
    MeetingChangeSpeaker(crate::meeting::SpeakerChange),
    MeetingSetFolder {
        note_id: u64,
        folder_id: Option<String>,
    },
    MeetingSetTemplate {
        note_id: u64,
        template_id: String,
    },
    MeetingToggleActionItem {
        note_id: u64,
        item_index: usize,
    },
    MeetingRenameSpeaker {
        note_id: u64,
        default_label: String,
        display_name: String,
    },
    MeetingUndoSpeakerRename,
    MeetingRunSkill {
        note_id: u64,
        skill_id: String,
    },
    MeetingCancelSkill,
    MeetingAsk {
        meeting_id: Option<u64>,
        question: String,
    },
    MeetingCancelAsk,
    MeetingSetLiveNotes(String),
    MeetingAddCustomTemplate {
        name: String,
        sections: Vec<String>,
        instructions: String,
    },
    MeetingDeleteCustomTemplate(String),

    // Scratchpad & Folders
    FolderCreate {
        name: String,
        scope: FolderScope,
        color_slot: u8,
    },
    FolderRename {
        id: String,
        name: String,
    },
    FolderSetScope {
        id: String,
        scope: FolderScope,
    },
    FolderDelete(String),
    ScratchpadCreate {
        folder_id: Option<String>,
    },
    ScratchpadSelect(u64),
    ScratchpadUpdate {
        id: u64,
        title: String,
        body: String,
    },
    ScratchpadDelete(u64),
    ScratchpadTogglePin(u64),
    ScratchpadMoveFolder {
        id: u64,
        folder_id: Option<String>,
    },
    ScratchpadRestoreVersion {
        id: u64,
        version_index: usize,
    },
    ScratchpadSendToLab(u64),
    ScratchpadRunTransform {
        note_id: u64,
        recipe_id: String,
    },
    ScratchpadExportMarkdown(u64),
    ScratchpadCopyMarkdown(u64),
    ScratchpadStartDictation,
    ScratchpadInsertChecklist(u64),
    ScratchpadKeepDraft(u64),
    ScratchpadCompactBack,
    ScratchpadUndo,
    ScratchpadDismissUndo,

    // Unified Tasks
    OpenTasksFilter(TaskFilter),
    TaskAdd {
        text: String,
        priority: TaskPriority,
        due_date: Option<String>,
    },
    TaskUpdate {
        id: u64,
        text: String,
        due_date: Option<String>,
    },
    TaskToggle(String), // opaque task key from the current list
    TaskSetPriority {
        id: u64,
        priority: TaskPriority,
    },
    TaskSetDueDate {
        id: u64,
        due_date: Option<String>,
    },
    TaskDelete(u64),
    TasksClearCompleted,
    TasksUndo,
    TasksDismissUndo,

    // Insights, Voice Profile & History
    ClearHistory,
    VoiceProfileGenerateNarrative,
    VoiceProfileCancelNarrative,
    InsightsExportCardPng,
    InsightsSetCategoryFilter(Option<crate::insights::AppCategory>),
    InsightsSetWindowDays(u32),
    InsightsDrillHistory {
        day: Option<String>,
        category: Option<crate::insights::AppCategory>,
        fixes_only: bool,
        query: Option<String>,
    },
    GoSettingsSection(SettingsSection),
    /// Shows one setting on the new Settings page, by its id there.
    ShowSetting(&'static str),
    VocabTriageAccept(crate::insights::VocabTriageCandidate),
    VocabTriageDismiss(crate::insights::VocabTriageCandidate),
    VocabTriageUndo,

    // Transforms / Polish
    TransformRewrite {
        target: transform_editor::EditTarget,
        rewrite: transform_editor::Rewrite,
    },
    TransformCancel,
    TransformAddCustom {
        name: String,
        description: String,
        prompt: String,
    },
    TransformUpdateRecipe {
        id: String,
        name: String,
        description: String,
        prompt: String,
    },
    TransformResetBuiltin(String),
    TransformDeleteCustom(String),
    TransformUndoDelete,
    TransformDismissUndo,
    TransformToggleFavorite(String),
    TransformAddAutoApplyApp {
        recipe_id: String,
        app: String,
    },
    TransformRemoveAutoApplyApp {
        recipe_id: String,
        app: String,
    },
    TransformPasteOutput(String),
    TransformSendToLab(String),

    // Dictionary & Rich Snippets
    Preset(presets::Change),
    DictAddEntry {
        wrong: String,
        right: String,
        case_sensitive: bool,
    },
    DictUpdateEntry {
        id: u64,
        wrong: String,
        right: String,
        case_sensitive: bool,
    },
    DictRemoveEntry(u64),
    DictToggleStar(u64),
    DictAcceptSuggestion(u64),
    DictDismissSuggestion(u64),
    DictionaryUndoDelete,
    DictionaryDismissUndo,
    AddRichSnippet {
        trigger: String,
        expansion: String,
        category: String,
        format: SnippetFormat,
    },
    UpdateRichSnippet {
        index: usize,
        trigger: String,
        expansion: String,
        category: String,
        format: SnippetFormat,
        enabled: bool,
    },
    SetSnippetEnabled {
        index: usize,
        enabled: bool,
    },
    AcceptLocalPhraseSuggestion {
        trigger: String,
        expansion: String,
    },
    DismissLocalPhraseSuggestion {
        fingerprint: String,
        preview: String,
    },
    OpenSnippetLauncher,

    // Style & Writing Samples
    OpenStyleCategory(StyleCategory),
    RefreshStyleAiStatus,
    StyleSetLevel {
        category: StyleCategory,
        level: StyleLevel,
    },
    StartToneComparison { source: String },
    CancelToneComparison,
    StyleSetAutoCleanup {
        category: StyleCategory,
        level: AutoCleanupLevel,
    },
    StyleSetFlags {
        category: StyleCategory,
        lowercase_start: bool,
        drop_trailing_period: bool,
        keep_contractions: bool,
    },
    StyleAddSample {
        category: StyleCategory,
        text: String,
    },
    StyleRemoveSample(u64),
    StyleImportSampleFromHistory {
        category: StyleCategory,
        text: String,
    },

    // Settings
    SetCommandHotkey(Option<Hotkey>),
    SetAssistantHotkey(Option<Hotkey>),
    SetAssistantEngine {
        provider: PromptProvider,
        live_mode: bool,
    },
    SetAssistantLiveModel(String),
    FlushAssistantLiveModel,
    SetAssistantLiveVoice(String),
    SetAssistantWindowsVoice(String),
    SetAssistantElevenLabsVoice {
        id: String,
        name: String,
    },
    RefreshWindowsVoices,
    RefreshElevenLabsVoices,
    RefreshGeminiLiveVoices,
    PreviewGeminiLiveVoice(String),
    PreviewWindowsVoice {
        id: String,
        name: String,
    },
    PreviewElevenLabsVoice {
        id: String,
        name: String,
        preview_url: Option<String>,
    },
    StopVoicePreview,
    SetAssistantLocalModel(String),
    SetAssistantCaptureFullScreen(bool),
    SetAssistantLanternSeconds(u8),
    SetAssistantSpeakReply(bool),
    SetAssistantTtsBackend(AssistantTtsBackend),
    SetAssistantZonosUrl(String),
    SetAssistantZonosVoice(String),
    SetAssistantZonosStyle(crate::storage::ZonosVoiceStyle),
    SetAssistantZonosSpeed(f32),
    RefreshZonosStatus,
    PreviewZonosVoice,
    UnloadZonosNow,
    SetMicrophone(String),
    SetDestination(Destination),
    SetLivePreview(bool),
    SetFloatingCard(bool),
    SetLanternDodge(bool),
    SetSounds(bool),
    SetSoundPack(String),
    SetRestoreClipboard(bool),
    SetSmartTaps(bool),
    SetQuietMode(bool),
    SetAutoPauseMedia(bool),
    SetAutoResumeMedia(bool),
    SetSpeechEngine(SpeechChoice),
    SetSpeechLanguage(String),
    SetCleanup(bool),
    SetStyle(Style),
    SetLocalModel(String),
    RefreshModels,
    InstallSpeechModel(String),
    UpgradeTranscribeRuntime,
    InstallCleanupModel(String),
    SelectSpeechModel(String),
    /// Checks the model in use, and downloads it again if its file is damaged.
    RepairSpeechModel(String),
    CancelModelInstall,
    StartBenchmark,
    StartSpeechBenchmark(String),
    StartBuiltInBenchmark(String),
    StartOllamaBenchmark(String),
    CancelBenchmark,
    SetAutoAppTone(bool),
    AddAppToneRule {
        app: String,
        tone: TonePreset,
        source: ToneRuleSource,
    },
    UpdateAppToneRule { index: usize, tone: TonePreset },
    DeleteAppToneRule(usize),
    DeleteSnippet(usize),
    SetTheme(ThemeId),
    SetLook(crate::look_style::Look),
    SetLookShade(crate::look_style::LookShade),
    SetLookPages(crate::look_style::LookPages),
    SetLookSounds(bool),
    SetHighContrast(bool),
    SetLayout(LayoutId),
    SetZoom(f32),
    SetLanternStyle(crate::lantern_style::LanternStyle),
    SetPromptTarget(PromptTarget),
    SetPromptEngine(PromptProvider),
    SetPromptJudge(PromptProvider),
    SetEngineLocalModel(String),
    SetJudgeLocalModel(String),
    SetCloudEnabled(bool),
    SetClaudeModel(String),
    FlushClaudeModel,
    SetOpenAiModel(String),
    FlushOpenAiModel,
    SetGeminiModel(String),
    FlushGeminiModel,
    ClearDrafts,
    ClearLogs,
    CopyDiagnosticsReport,
    OpenBugReport,
    OpenCrashReport,
    OpenProblemReportLatest,
    OpenProblemReportForHistory(usize),
    OpenCrashProblemReport,
    SubmitProblemReport,
    CancelProblemReport,
    CloseProblemReport,
    CopyProblemReceipt,
    OpenFeatureFeedback,
    FocusHelpFeedback,
    SubmitHelpFeedback,
    CancelHelpFeedback,
    ClearHelpFeedback,
    DismissCrashBanner,
    CheckAppUpdates,
    InstallAppUpdate,
    CancelAppUpdate,
    ClearUpdateError,
    DismissAppUpdate(String),
    SetAutoCheckUpdates(bool),
    OpenWhatsNew,
    OpenUpdateLibrary,
    ShowReleaseFeature(&'static str, &'static crate::tour::TourStep),
    WhatsNewStartWalkthrough,
    OpenReleaseNotesUrl(String),

    // Local AI, Privacy & Integrations Settings
    SetLocalAiBackend(LocalAiBackend),
    SetLocalAiModelId(String),
    ActivateAiModel {
        backend: LocalAiBackend,
        model_id: String,
    },
    SetLocalAiIdleUnloadSecs(u64),
    InstallLocalLlm(String),
    UnloadLocalAiNow,
    StartOllama,
    SaveApiKeyEnv {
        var_name: String,
        value: String,
    },
    PasteApiKeyEnv {
        var_name: String,
    },
    RemoveApiKeyEnv(String),
    RefreshApiKeys,
    OpenApiKeysSettings,
    SetExcludeFromCapture(bool),
    SetCallAutoDetect(bool),
    SetVibeCodingEnabled(bool),
    AddVibeCodingRoot(String),
    BrowseVibeCodingRoot,
    RemoveVibeCodingRoot(usize),
    RefreshVibeIndex,
    SetToolboxEnabled(bool),
    SetToolboxFilePath(String),
    BrowseToolboxFile,
    CreateStarterToolboxFile,
    RefreshToolboxIndex,
    ClearToolboxFilePath,
    SetAutoLearnEdits(bool),
    SetMcpAllowWrites(bool),
    CopyMcpConfig(String),
    TestMcpHandshake,
    TestDeeplink(String),
    SetDeeplinkRegistered(bool),
    SetStackedMessages(bool),
    SetCreatorMode(bool),
    SetDictationOnly(bool),
    SetStartMinimizedToTray(bool),

    // Hotkey modal
    HotkeyModalCaptureKey(String),
    HotkeyModalBeginController,
    HotkeyModalApply(String),
    HotkeyModalClear,
    HotkeyModalCancel,

    // Per-window Feature Options & Shared Engine Quick-Switcher
    OpenFeatureOptions {
        window: FeatureWindow,
        home_tab: Option<HomeOptionsTab>,
        highlight: Option<&'static str>,
    },
    CloseFeatureOptions,
    ToggleEnginePopover(FeatureWindow),
    CloseEnginePopover,
    SetRewriteAiModelOverride(Option<String>),
    SetMeetingsAiModelOverride(Option<String>),
    StepLanternStyle(isize),
    JumpToFeatureSetting {
        window: FeatureWindow,
        home_tab: Option<HomeOptionsTab>,
        highlight: &'static str,
    },
}

pub(crate) fn assistant_capture_disclosure(live: bool) -> &'static str {
    if live {
        "Sends the picture and your voice only when you finish. Charges may apply."
    } else {
        "Sends the image and question text. Charges may apply."
    }
}

pub(crate) fn provider_warning(
    provider: PromptProvider,
    cloud_enabled: bool,
    api_keys_present: (bool, bool, bool),
) -> Option<(&'static str, bool)> {
    let has_key = match provider {
        PromptProvider::Local => return None,
        PromptProvider::Anthropic => api_keys_present.0,
        PromptProvider::OpenAi => api_keys_present.1,
        PromptProvider::Gemini => api_keys_present.2,
    };
    if !cloud_enabled {
        Some(("Paid cloud off", false))
    } else if !has_key {
        let msg = match provider {
            PromptProvider::Anthropic => "Missing ANTHROPIC_API_KEY",
            PromptProvider::OpenAi => "Missing OPENAI_API_KEY",
            PromptProvider::Gemini => "Missing GEMINI_API_KEY",
            PromptProvider::Local => unreachable!(),
        };
        Some((msg, true))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{make_test_view, provider_warning, query_tokens, SettingsSection};
    use crate::app::Page;
    use crate::storage::{PromptProvider, Settings};

    #[test]
    fn query_tokens_splits_trims_and_lowercases() {
        assert!(query_tokens("   \t\n  ").is_empty());
        assert_eq!(
            query_tokens("  Quick   JUMP\tShortcuts "),
            vec!["quick", "jump", "shortcuts"]
        );
        assert_eq!(query_tokens("CAFÉ  Ünicode"), vec!["café", "ünicode"]);
    }

    #[test]
    fn make_test_view_populates_defaults_for_page_and_settings() {
        let settings = Settings::default();
        let view = make_test_view(Page::Help, &settings);
        assert_eq!(view.page, Page::Help);
        assert_eq!(view.hotkey_display, "Right Ctrl");
        assert!(!view.ollama_available);
        assert_eq!(view.stacked_in_flight, 0);
    }

    #[test]
    fn provider_warning_flags_disabled_cloud_and_missing_env_keys() {
        assert_eq!(provider_warning(PromptProvider::Local, false, (false, false, false)), None);
        assert_eq!(
            provider_warning(PromptProvider::Anthropic, false, (true, false, false)),
            Some(("Paid cloud off", false))
        );
        assert_eq!(
            provider_warning(PromptProvider::Anthropic, true, (false, true, true)),
            Some(("Missing ANTHROPIC_API_KEY", true))
        );
        assert_eq!(
            provider_warning(PromptProvider::OpenAi, true, (false, false, true)),
            Some(("Missing OPENAI_API_KEY", true))
        );
        assert_eq!(
            provider_warning(PromptProvider::Gemini, true, (true, true, false)),
            Some(("Missing GEMINI_API_KEY", true))
        );
        assert_eq!(
            provider_warning(PromptProvider::Anthropic, true, (true, false, false)),
            None
        );
    }

    #[test]
    fn settings_section_includes_integrations_and_parses_keys() {
        assert_eq!(SettingsSection::ALL.len(), 6);
        assert_eq!(
            SettingsSection::DICTATION_ONLY,
            [
                SettingsSection::General,
                SettingsSection::VoiceAi,
                SettingsSection::Appearance,
                SettingsSection::System,
            ]
        );
        assert_eq!(SettingsSection::visible_for(true), &SettingsSection::DICTATION_ONLY);
        assert_eq!(SettingsSection::visible_for(false), &SettingsSection::ALL);
        assert_eq!(SettingsSection::from_key("integrations"), Some(SettingsSection::Integrations));
        assert_eq!(SettingsSection::from_key("voice-ai"), Some(SettingsSection::VoiceAi));
        assert_eq!(SettingsSection::from_key("prompt_lab"), Some(SettingsSection::PromptLab));
        assert_eq!(SettingsSection::from_key("mcp"), Some(SettingsSection::Integrations));
    }
}
