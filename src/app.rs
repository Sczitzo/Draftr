//! Pure-Rust native `egui` desktop shell for Draftr.
//!
//! Coordinates all 11 pages (`Home`, `Prompt Lab`, `Meetings`, `Scratchpad`, `Tasks`, `Insights`,
//! `Transforms`, `Dictionary & Snippets`, `Style`, `Settings`, `Help & Tour`), 3 layouts
//! (`Sidebar` collapsible icon ↔ label rail, `Writer's desk`, `Compact` 480×760), 18 WCAG AA
//! themes, Command Palette (`Ctrl+K`), Spotlight guided tour, `draftr://` deep links, native
//! floating Lantern pill, system tray close-to-tray lifecycle, and local screenshot/UI checks.

use crate::call_detect::DetectedCall;
use crate::cleanup;
use crate::deeplink::DeepLinkTarget;
use crate::dictionary::{DictSource, DictionaryStore};
use crate::engine::{
    Cmd, Core, EngineState, FileImportSnapshot, MeetingQaState, Phase, TransformRunState, UiEvent,
};
use crate::file_import;
use crate::insights::{self, InsightsSnapshot};
use crate::local_llm::{self, LocalLlmStatus};
use crate::zonos;
use crate::meeting::MeetingNote;
use crate::meeting_qa::{self, MeetingSkill, MeetingTemplate};
use crate::models::SavedBenchmarks;
use crate::project_context::{self, ProjectContextPreview, ProjectFolderIndex};
use crate::scratchpad::{self, FolderStore, ScratchpadStore};
use crate::storage::{
    self, Destination, Favorite, HistoryEntry, PromptProvider, Settings,
};
use crate::style_profile::{self, StyleLevel, StyleProfileStore};
use crate::tasks::{self, TaskStore, UnifiedTask};
use crate::theme::{self, blend, LayoutId, Palette, ThemeId};
use crate::tour::{
    MicQuizState, SetupChecklist, TourNavigation, TourRegistry, TourState, CHECKLIST_MILESTONES,
};
use crate::transforms::{self, TransformStore};
use crate::ui::{
    self, ArchivedDraftItem, CallBannerState, DictateUiState, DictionaryUiState,
    HelpUiState, HistoryStatsView, HistoryUiState, HotkeyModalState, InsightsTab, InsightsUiState,
    LabAssessmentView, LabUiState, MeetingUiState, ModelStatusSnapshot, ScratchpadUiState,
    SettingsSection, SettingsUiState, TasksUiState, TransformsUiState, UiAction,
    UiView,
};
use crate::vibe_code::VibeIndexStats;
use crate::voice_profile::{self, VoiceProfile, VoiceProfileCache};
use crate::workspace::StageKind;
use crate::{audio, automation, deeplink, lantern, models, updater, winput};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily,
    FontId, Frame, Key, Layout, Margin, Modifiers, RichText, Sense, Stroke, Ui, ViewportCommand,
};
use serde_json::{json, Value};
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct ToneComparisonJob {
    cancel: Arc<AtomicBool>,
    results: Receiver<(StyleLevel, Result<crate::engine::TonePreview, String>)>,
}

impl Drop for ToneComparisonJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Dictate,
    Lab,
    Meetings,
    Scratchpad,
    Tasks,
    Insights,
    Transforms,
    Dictionary,
    Style,
    Settings,
    Help,
}

impl Page {
    #[allow(dead_code)]
    pub const ALL: [Page; 10] = [
        Page::Dictate,
        Page::Lab,
        Page::Meetings,
        Page::Scratchpad,
        Page::Tasks,
        Page::Insights,
        Page::Transforms,
        Page::Dictionary,
        Page::Settings,
        Page::Help,
    ];

    // Shell lists use Lab for the Writing entry. The editors keep their own Page routes.
    pub const WORKSPACE_GROUP: [Page; 7] = [
        Page::Dictate,
        Page::Lab,
        Page::Meetings,
        Page::Scratchpad,
        Page::Tasks,
        Page::Insights,
        Page::Dictionary,
    ];

    pub const DESK_PRIMARY: [Page; 5] = [
        Page::Dictate,
        Page::Lab,
        Page::Meetings,
        Page::Insights,
        Page::Settings,
    ];

    pub const DESK_MORE: [Page; 4] = [
        Page::Scratchpad,
        Page::Tasks,
        Page::Dictionary,
        Page::Help,
    ];

    pub const COMPACT_DOCK: [Page; 4] = [
        Page::Dictate,
        Page::Lab,
        Page::Meetings,
        Page::Insights,
    ];

    pub const COMPACT_MORE: [Page; 5] = [
        Page::Scratchpad,
        Page::Tasks,
        Page::Dictionary,
        Page::Settings,
        Page::Help,
    ];

    pub const DICTATION_ONLY: [Page; 3] = [
        Page::Dictate,
        Page::Dictionary,
        Page::Settings,
    ];

    pub fn is_allowed_in_dictation_only(self) -> bool {
        Self::DICTATION_ONLY.contains(&self)
    }

    pub fn label(self) -> &'static str {
        match self {
            Page::Dictate => "Home",
            Page::Lab => "Prompt Lab",
            Page::Meetings => "Meetings",
            Page::Scratchpad => "Scratchpad",
            Page::Tasks => "Tasks",
            Page::Insights => "Insights",
            Page::Transforms => "Transforms",
            Page::Dictionary => "Dictionary & Snippets",
            Page::Style => "Writing preferences",
            Page::Settings => "Settings",
            Page::Help => "Help & Tour",
        }
    }

    fn is_writing_tool(self) -> bool {
        matches!(self, Page::Lab | Page::Transforms)
    }

    fn shell_label(self) -> &'static str {
        match self {
            Page::Lab => "Writing",
            Page::Dictionary => "Dictionary",
            other => other.label(),
        }
    }

    fn shell_selected(self, current: Page) -> bool {
        self == current || (self == Page::Lab && current.is_writing_tool())
    }

    fn shell_action(self) -> UiAction {
        if self == Page::Lab {
            UiAction::OpenWriting
        } else {
            UiAction::GoPage(self)
        }
    }

    pub fn shortcut_hint(self) -> Option<&'static str> {
        match self {
            Page::Dictate => Some("Ctrl+1"),
            Page::Lab => Some("Ctrl+2"),
            Page::Meetings => Some("Ctrl+3"),
            Page::Scratchpad => Some("Ctrl+4"),
            Page::Tasks => Some("Ctrl+5"),
            Page::Insights => Some("Ctrl+6"),
            Page::Transforms => Some("Ctrl+7"),
            Page::Dictionary => Some("Ctrl+8"),
            Page::Style => Some("Ctrl+9"),
            Page::Settings | Page::Help => None,
        }
    }

    pub fn tour_target_id(self) -> &'static str {
        match self {
            Page::Dictate => "nav.home",
            Page::Lab => "nav.writing",
            Page::Meetings => "nav.meetings",
            Page::Scratchpad => "nav.scratchpad",
            Page::Tasks => "nav.tasks",
            Page::Insights => "nav.insights",
            Page::Transforms => "nav.transforms",
            Page::Dictionary => "nav.dictionary",
            Page::Style => "nav.style",
            Page::Settings => "nav.settings",
            Page::Help => "nav.help",
        }
    }

    pub fn from_key(k: &str) -> Option<Page> {
        Self::from_key_with_tab(k).map(|(p, _)| p)
    }

    /// Parse a CLI `--page` or `draftr://page/<key>` segment into `(Page, optional InsightsTab)`.
    /// Preserves backward compatibility for `"history"` -> `(Page::Insights, Some(InsightsTab::History))`.
    pub fn from_key_with_tab(k: &str) -> Option<(Page, Option<InsightsTab>)> {
        match k.trim().to_ascii_lowercase().as_str() {
            "dictate" | "home" => Some((Page::Dictate, None)),
            "lab" | "prompt" | "promptlab" | "workspace" => Some((Page::Lab, None)),
            "meetings" | "meeting" => Some((Page::Meetings, None)),
            "scratchpad" | "notes" | "note" => Some((Page::Scratchpad, None)),
            "tasks" | "task" => Some((Page::Tasks, None)),
            "insights" | "profile" => Some((Page::Insights, None)),
            "history" => Some((Page::Insights, Some(InsightsTab::History))),
            "transforms" | "transform" | "polish" => Some((Page::Transforms, None)),
            "dictionary" | "dict" | "snippets" => Some((Page::Dictionary, None)),
            "style" => Some((Page::Style, None)),
            "settings" => Some((Page::Settings, None)),
            "help" | "tour" => Some((Page::Help, None)),
            _ => None,
        }
    }

    pub fn from_key_with_tabs(
        k: &str,
    ) -> Option<(Page, Option<InsightsTab>, Option<ui::DictionaryTab>)> {
        match k.trim().to_ascii_lowercase().as_str() {
            "dictionary" | "dict" => Some((Page::Dictionary, None, Some(ui::DictionaryTab::Dictionary))),
            "snippets" => Some((Page::Dictionary, None, Some(ui::DictionaryTab::Snippets))),
            _ => Self::from_key_with_tab(k).map(|(p, it)| (p, it, None)),
        }
    }
}

#[derive(Default)]
pub struct LaunchOptions {
    pub ui_check: Option<PathBuf>,
    pub hardware_trial: Option<PathBuf>,
    pub screenshot: Option<PathBuf>,
    pub theme: Option<ThemeId>,
    pub layout: Option<LayoutId>,
    pub page: Option<Page>,
    pub dictionary_tab: Option<ui::DictionaryTab>,
    pub settings_section: Option<String>,
    pub demo_recording: bool,
    pub demo_lantern: bool,
    pub demo_score_tooltip: bool,
    pub launch_target: Option<winput::Target>,
    pub is_fresh_install: bool,
    pub dictation_only: Option<bool>,
    pub opened_by_deeplink: bool,
    pub after_update: bool,
}

#[derive(Clone)]
pub struct Snap {
    pub phase: Phase,
    pub started: Option<Instant>,
    pub generation: u64,
    pub anchor: isize,
    pub engine: EngineState,
    pub status: String,
    pub live_text: String,
    pub live_note: String,
    pub recording_error: String,
    pub outcome: Option<String>,
}

const DEMO_LIVE: &str = "Okay so for the release notes I want three short sections, what changed, what got faster, and what people should try first. Keep it friendly and";
const METER_LEN: usize = 220;
const RAIL_H: f32 = 60.0;
const EDIT_DEBOUNCE_IDLE: Duration = Duration::from_millis(400);
const EDIT_DEBOUNCE_MAX: Duration = Duration::from_millis(2000);
const LAB_METRICS_CAP: usize = 20;
const MAX_LAB_TEXT_BYTES: usize = 1_048_576;

#[derive(Clone, Copy, Debug)]
struct DebouncedEdit {
    first: Instant,
    last: Instant,
}

impl DebouncedEdit {
    fn new(now: Instant) -> Self {
        Self { first: now, last: now }
    }

    fn touch(&mut self, now: Instant) {
        self.last = now;
    }

    fn due(self, now: Instant) -> bool {
        now.saturating_duration_since(self.last) >= EDIT_DEBOUNCE_IDLE
            || now.saturating_duration_since(self.first) >= EDIT_DEBOUNCE_MAX
    }
}

struct ActiveLabJob {
    id: u64,
    stage: StageKind,
    provider: PromptProvider,
    model: String,
    started_at: Instant,
    cancel: Arc<AtomicBool>,
    stream_chars: Arc<AtomicUsize>,
    json_output: bool,
}

#[derive(Clone, Debug)]
struct LabStageMetric {
    stage: &'static str,
    provider: &'static str,
    model: String,
    latency_ms: u64,
    outcome: &'static str,
    status: &'static str,
}

struct CachedDiskModels {
    speech_dir: String,
    installed_whisper_ids: HashSet<String>,
    parakeet_installed: bool,
    saved_benchmarks: SavedBenchmarks,
    model_storage: models::ModelStorageSummary,
    was_busy: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RetainedSource {
    App(usize),
    Workspace(u64),
}

pub(crate) fn is_missed_delivery_outcome(outcome: &str) -> bool {
    matches!(
        outcome.trim(),
        "Open Draftr to recover text" | "Check the original app first"
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum FocusedDraftrField {
    #[default]
    None,
    DictateSandbox,
    LabDraft,
    LabAnnotationNote,
    LabFloatingAnnotation,
    ScratchpadEditor,
    TransformDraft(u64),
    TransformInstruction(u64),
    TransformRecipePrompt(u64),
    HistorySearch,
    MeetingsSearch,
}

struct ScratchpadTransform {
    note_id: u64,
    recipe_id: String,
    recipe_prompt: String,
    note_text: String,
    draft_id: u64,
    draft_text: String,
}

#[derive(Clone)]
enum PCmd {
    Go(Page),
    GoInsightsTab(InsightsTab),
    GoDictionaryTab(ui::DictionaryTab),
    SettingsSection(SettingsSection),
    Theme(ThemeId),
    Layout(LayoutId),
    ToggleSidebar,
    ToggleCleanup,
    ToggleQuietMode,
    ToggleDictationOnly,
    ToggleDestination,
    ToggleExcludeFromCapture,
    UnloadLocalAi,
    StartTour,
    OpenMicQuiz,
    OpenAudioFile,
    Start,
    Finish,
    Cancel,
    StartAssistant,
    StopAssistantSpeech,
    PasteDraft,
    NewLabDraft,
    AttachLabProject,
    DetachLabProject,
    ToggleMeeting,
    ReloadEngine,
    CheckUpdates,
    OpenWhatsNew,
    ReportBug,
    ShareFeedback,
    CopyHistory(String),
    JumpMeeting(u64),
    LoadFavorite(usize),
}

#[derive(Default)]
struct CallDetectShared {
    enabled: bool,
    meeting_recording: bool,
    active_call: Option<DetectedCall>,
    snooze_requested: bool,
    dismiss_requested: bool,
}

const SIDEBAR_EXPANDED_W: f32 = 216.0;
const SIDEBAR_COLLAPSED_W: f32 = 60.0;
const SIDEBAR_AUTOCOLLAPSE_MIN_W: f32 = 906.0;

pub(crate) fn effective_sidebar_collapsed(saved_collapsed: bool, viewport_width: f32) -> bool {
    saved_collapsed || viewport_width < SIDEBAR_AUTOCOLLAPSE_MIN_W
}

pub(crate) fn effective_min_inner_size(
    layout: LayoutId,
    monitor_size: Option<egui::Vec2>,
) -> egui::Vec2 {
    let min = egui::Vec2::from(layout.min_inner_size());
    if let Some(ms) = monitor_size {
        if ms.x.is_finite() && ms.y.is_finite() && ms.x > 0.0 && ms.y > 0.0 {
            let max_x = (ms.x * 0.94).max(320.0).min(ms.x);
            let max_y = (ms.y * 0.90).max(320.0).min(ms.y);
            return vec2(min.x.min(max_x), min.y.min(max_y));
        }
    }
    min
}

pub(crate) fn layout_transition_viewport_cmds(
    prev: LayoutId,
    next: LayoutId,
    current_size: egui::Vec2,
    monitor_size: Option<egui::Vec2>,
) -> Vec<ViewportCommand> {
    let min_size = effective_min_inner_size(next, monitor_size);
    // Always emit MinInnerSize BEFORE InnerSize so Windows WM_GETMINMAXINFO allows shrinking
    // (e.g. Sidebar/Desk -> Compact) on the same frame.
    let mut cmds = vec![ViewportCommand::MinInnerSize(min_size)];
    if next == LayoutId::Compact {
        cmds.push(ViewportCommand::InnerSize(egui::Vec2::from(
            LayoutId::Compact.default_inner_size(),
        )));
    } else if prev == LayoutId::Compact {
        cmds.push(ViewportCommand::InnerSize(egui::Vec2::from(
            next.default_inner_size(),
        )));
    } else if current_size.x > 0.0
        && current_size.y > 0.0
        && (current_size.x < min_size.x || current_size.y < min_size.y)
    {
        cmds.push(ViewportCommand::InnerSize(vec2(
            current_size.x.max(min_size.x),
            current_size.y.max(min_size.y),
        )));
    }
    cmds
}

pub(crate) fn effective_app_min_inner_size(
    layout: LayoutId,
    dictation_only: bool,
    monitor_size: Option<egui::Vec2>,
) -> egui::Vec2 {
    let effective_layout = if dictation_only { LayoutId::Compact } else { layout };
    effective_min_inner_size(effective_layout, monitor_size)
}

pub(crate) fn effective_capture_exclusion(exclude_setting: bool, preview: bool) -> bool {
    !preview && exclude_setting
}

#[derive(Clone, Debug, Default)]
pub(crate) struct LocalModelsRefreshResult {
    pub(crate) runtime_installed: bool,
    pub(crate) installed_builtin_ids: HashSet<String>,
    pub(crate) ollama_models: Vec<String>,
    pub(crate) ollama_available: bool,
}

pub(crate) fn probe_local_models(ollama_url: &str) -> LocalModelsRefreshResult {
    // (a) Built-in local AI probe: invalidate 5 s runtime cache and inspect installed GGUF files only.
    // Never calls ensure_ready(), never downloads, and never spawns llama-server.
    local_llm::supervisor().invalidate_runtime_cache();
    let runtime_installed = local_llm::runtime_installed();
    let installed_builtin_ids: HashSet<String> = if runtime_installed {
        local_llm::LOCAL_LLM_CATALOG
            .iter()
            .filter(|e| local_llm::is_installed(e.id))
            .map(|e| e.id.to_owned())
            .collect()
    } else {
        HashSet::new()
    };

    // (b) Ollama loopback-only GET /api/tags, falling back to disk manifests with available=false.
    let (ollama_models, ollama_available) = match cleanup::ollama_models(ollama_url) {
        Ok(mut models) => {
            models.sort();
            models.dedup();
            (models, true)
        }
        Err(_) => {
            let mut disk = cleanup::installed_ollama_models_on_disk();
            disk.sort();
            disk.dedup();
            (disk, false)
        }
    };

    LocalModelsRefreshResult {
        runtime_installed,
        installed_builtin_ids,
        ollama_models,
        ollama_available,
    }
}

pub struct DraftrApp {
    core: Arc<Core>,
    rx: Receiver<UiEvent>,
    workspace: crate::workspace::Workspace,
    installer: Arc<models::InstallManager>,
    benchmarker: Arc<models::BenchmarkManager>,
    updater: Arc<updater::UpdateManager>,

    settings: Settings,
    saved: Settings,
    applied: Option<(ThemeId, u32)>,
    last_layout: LayoutId,
    last_min_size_key: Option<(LayoutId, bool, u32, Option<(i32, i32)>)>,
    page: Page,
    last_writing_page: Page,

    history: Vec<HistoryEntry>,
    favorites: Vec<Favorite>,
    retained: Vec<(String, String)>,
    retained_ids: Vec<u64>,
    next_retained_id: u64,
    workspace_retained: Vec<(u64, String, String)>,
    dictate_ui: DictateUiState,
    focused_draftr_field: FocusedDraftrField,
    show_how: bool,
    recent_open: bool,

    lab_ui: LabUiState,
    lab_edit_id: i64,
    lab_draft_dirty: Option<DebouncedEdit>,
    lab_draft_save_error: Option<String>,
    pending_claude_model: Option<(String, DebouncedEdit)>,
    active_lab_job: Option<ActiveLabJob>,
    #[cfg(test)]
    lab_test_dispatches: Option<Vec<(storage::PromptProvider, StageKind, bool)>>,
    lab_app_context: Option<String>,
    lab_metrics: VecDeque<LabStageMetric>,
    storage_warnings: Vec<String>,
    cached_vocab_suggestions: Option<Vec<String>>,
    cached_history_stats: Option<(String, HistoryStatsView)>,
    cached_disk_models: Option<CachedDiskModels>,
    cached_model_status: Option<ModelStatusSnapshot>,
    last_cleanup_install_run_id: u64,
    cached_api_keys: (bool, bool, bool),
    cached_elevenlabs_key: bool,
    assistant_reply: Option<crate::engine::AssistantReply>,
    was_window_focused: bool,
    cached_data_dir_label: String,
    cached_diagnostics_summary: Option<String>,
    pending_crash: Option<crate::diagnostics::PendingCrashReport>,
    diagnostics_disk_dirty: bool,
    file_import: FileImportSnapshot,
    last_file_import_ver: u64,
    file_picker_rx: Option<Receiver<Option<PathBuf>>>,
    toolbox_file_picker_rx: Option<Receiver<Option<PathBuf>>>,
    lab_folder_picker_rx: Option<(u64, Option<String>, Receiver<Option<PathBuf>>)>,
    lab_project_index: Option<ProjectFolderIndex>,
    lab_project_scan_gen: u64,
    meeting_ui: MeetingUiState,
    last_meeting_notes_ver: Option<u64>,
    history_ui: HistoryUiState,
    settings_ui: SettingsUiState,
    tone_comparison_job: Option<ToneComparisonJob>,
    hotkey_modal: HotkeyModalState,
    hotkey_lease: Option<(String, Instant)>,
    lease_count: u64,

    // Wave 3/4 stores, caches, shell overlays, tour & background monitors
    dictionary: DictionaryStore,
    folders: FolderStore,
    scratchpad: ScratchpadStore,
    tasks_store: TaskStore,
    unified_tasks: Vec<UnifiedTask>,
    transforms: TransformStore,
    scratchpad_transform: Option<ScratchpadTransform>,
    transform_run: TransformRunState,
    last_transform_run_ver: u64,
    style_profile: StyleProfileStore,
    style_profile_path: Option<PathBuf>,
    insights_report: InsightsSnapshot,
    insights_dirty: bool,
    voice_profile_dirty: bool,
    insights_computed_date: Option<String>,
    voice_profile: VoiceProfile,
    voice_profile_cache: VoiceProfileCache,
    meeting_templates: Vec<MeetingTemplate>,
    meeting_skills: Vec<MeetingSkill>,
    meeting_qa: MeetingQaState,
    local_llm_status: LocalLlmStatus,
    installed_local_llm_ids: HashSet<String>,
    vibe_stats: VibeIndexStats,
    deeplink_os_registered: bool,
    capture_excluded_applied: Option<bool>,
    insights_ui: InsightsUiState,
    scratchpad_ui: ScratchpadUiState,
    tasks_ui: TasksUiState,
    transforms_ui: TransformsUiState,
    dictionary_ui: DictionaryUiState,
    help_ui: HelpUiState,
    call_banner: CallBannerState,
    desk_more_open: bool,
    compact_more_open: bool,
    tour_state: TourState,
    tour_registry: TourRegistry,
    checklist: SetupChecklist,
    mic_quiz: MicQuizState,
    mic_quiz_monitor: Option<audio::MicLevelMonitor>,
    last_frame_time: Option<f64>,
    skill_rx: Option<Receiver<(String, Result<String, String>)>>,
    narrative_rx: Option<Receiver<Result<String, String>>>,
    call_detect_shared: Arc<Mutex<CallDetectShared>>,
    call_detect_stop: Arc<AtomicBool>,

    draft_change_stamp: u64,
    launch_target: Option<winput::Target>,
    palette_open: bool,
    palette_query: String,
    palette_selected: usize,
    palette_last_query: String,
    levels: VecDeque<f32>,
    models: Vec<String>,
    ollama_available: bool,
    models_refresh_rx: Option<Receiver<LocalModelsRefreshResult>>,
    models_refreshing: bool,
    was_voice_ai_open: bool,
    was_voice_modal_2_open: bool,
    mics: Vec<String>,

    ui_check: Option<PathBuf>,
    ui_check_step_idx: usize,
    screenshot: Option<PathBuf>,
    frames: u32,
    shot_requested: bool,
    toast: Option<(String, Instant)>,
    snap: Snap,
    snap_hands_free: bool,
    demo_recording: bool,
    demo_lantern: bool,
    demo_score_tooltip: bool,
    lantern: lantern::State,
    lantern_animation: bool,
    last_anim_check: Instant,
    last_frame_instant: Option<Instant>,
    prev_esc_down: bool,
    hwnd: isize,
    #[cfg(windows)]
    windows_icon: Option<crate::windows_icon::WindowIcon>,
    tray: Option<crate::tray::Tray>,
    quitting: bool,
    hide_test: Option<(Instant, u32)>,
    show_mode_picker: bool,
    show_whats_new: bool,
    whats_new_slide: usize,
    pending_start_hidden: bool,
}

impl DraftrApp {
    pub fn new(cc: &eframe::CreationContext<'_>, mut settings: Settings, opts: LaunchOptions) -> Self {
        install_fonts(&cc.egui_ctx);
        let preview = opts.screenshot.is_some() || opts.ui_check.is_some();
        if opts.screenshot.is_some() {
            settings.theme = ThemeId::ClassicBlueprint;
            settings.layout = LayoutId::Desk;
        }
        if let Some(t) = opts.theme {
            settings.theme = t;
        }
        if let Some(l) = opts.layout {
            settings.layout = l;
        }
        if let Some(v) = opts.dictation_only {
            settings.dictation_only = v;
        }
        if preview {
            settings.zoom = 1.0;
            if settings.snippets.is_empty() {
                settings.snippets = vec![
                    crate::snippets::Snippet {
                        trigger: "my email".into(),
                        expansion: "alex@draftr.app".into(),
                        category: "Contact".into(),
                        format: crate::snippets::SnippetFormat::Plain,
                        enabled: true,
                        use_count: 5,
                        created_unix: 1_732_500_000,
                    },
                    crate::snippets::Snippet {
                        trigger: "standup".into(),
                        expansion: "**Today:** {{date_long}}\n- Shipped Dictionary & Snippets".into(),
                        category: "Work".into(),
                        format: crate::snippets::SnippetFormat::RichHtml,
                        enabled: true,
                        use_count: 2,
                        created_unix: 1_732_600_000,
                    },
                ];
            }
        }

        let profile = opts
            .ui_check
            .clone()
            .or_else(|| opts.screenshot.as_ref().map(|f| f.with_extension("profile")))
            .unwrap_or_else(storage::data_dir);

        let (core, rx) = Core::new(settings.clone(), preview);
        core.set_ctx(cc.egui_ctx.clone());
        if opts.screenshot.is_some() && opts.demo_recording {
            let mut live = core.shared.lock().unwrap();
            live.phase = Phase::Recording;
            live.rec_gen += 1;
            live.started = Some(Instant::now());
            live.live_text = DEMO_LIVE.into();
            core.level.store(0.08_f32.to_bits(), Ordering::Relaxed);
        }
        if !preview {
            winput::spawn_hotkey_thread(core.clone());
        }
        theme::apply(&cc.egui_ctx, &settings.theme.palette(), settings.zoom);

        let hwnd: isize = {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            cc.window_handle()
                .ok()
                .and_then(|h| match h.as_raw() {
                    RawWindowHandle::Win32(w) => Some(w.hwnd.get()),
                    _ => None,
                })
                .unwrap_or(0)
        };

        let workspace = crate::workspace::Workspace::load(&profile);
        let mut storage_warnings = Vec::new();
        if !preview {
            if let Some(w) = storage::take_settings_warning() {
                storage_warnings.push(w);
            }
            if let Some(w) = storage::take_history_error() {
                storage_warnings.push(w);
            }
        }
        let (mut favorites, fav_warning) = if preview {
            (Vec::new(), None)
        } else {
            storage::load_favorites_with_warning()
        };
        if let Some(w) = fav_warning {
            storage_warnings.push(w);
        }
        if !preview {
            let legacy = workspace.legacy_favorites();
            if let Err(e) = crate::workspace::migrate_legacy_favorites_once(
                &profile,
                &mut favorites,
                &legacy,
                workspace.is_read_only(),
                storage::save_favorites,
            ) {
                eprintln!("could not migrate legacy favorites: {e}");
            }
        }
        let tray = if preview {
            None
        } else {
            let ctx = cc.egui_ctx.clone();
            match crate::tray::Tray::new(&favorites, crate::mark::theme_accent(settings.theme), move || {
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }) {
                Ok(t) => Some(t),
                Err(e) => {
                    eprintln!("tray icon unavailable: {e}");
                    None
                }
            }
        };

        #[cfg(windows)]
        let windows_icon = (hwnd != 0 && !opts.demo_lantern).then(|| {
            let mut icon = crate::windows_icon::WindowIcon::new(
                hwnd,
                profile.join("theme-icons"),
                !preview && opts.hardware_trial.is_none(),
            );
            icon.apply(crate::mark::theme_accent(settings.theme));
            icon
        });

        let history = if preview {
            storage::set_app_icons_preview_mode(true);
            let (when, unix) = storage::now_stamp();
            vec![
                HistoryEntry {
                    when: "2026-11-24 14:15".into(),
                    unix: unix.saturating_sub(86400),
                    raw: "Ship the pure Rust release once all screenshots and unit tests pass.".into(),
                    cleaned: "Ship the pure Rust release once all screenshots and unit tests pass.".into(),
                    seconds: 4.2,
                    processing_secs: 0.4,
                    engine: "Parakeet".into(),
                    outcome: "paste confirmed".into(),
                    app_name: "VS Code".into(),
                    app_icon: None,
                    ..Default::default()
                },
                HistoryEntry {
                    when,
                    unix,
                    raw: "Let's meet at 3 PM to review the native Rust UI across all 18 themes.".into(),
                    cleaned: "Let's meet at 3 PM to review the native Rust UI across all 18 themes.".into(),
                    seconds: 3.8,
                    processing_secs: 0.3,
                    engine: "Parakeet".into(),
                    outcome: "paste confirmed".into(),
                    app_name: "Discord".into(),
                    app_icon: None,
                    ..Default::default()
                },
            ]
        } else {
            storage::load_history()
        };

        let mut settings_ui = SettingsUiState {
            claude_model_input: settings.claude_model.clone(),
            openai_model_input: settings.openai_model.clone(),
            gemini_model_input: settings.gemini_model.clone(),
            assistant_live_model_input: settings.assistant_live_model.clone(),
            gemini_live_custom_voice_input: settings.assistant_live_voice.clone(),
            zonos_url_input: settings.assistant_zonos_url.clone(),
            toolbox_path_input: settings.toolbox_file_path.clone(),
            mcp_client_tab: "claude-desktop".into(),
            ..Default::default()
        };
        if let Some(sec) = opts.settings_section.as_deref() {
            settings_ui.section = SettingsSection::from_key(sec).unwrap_or(SettingsSection::General);
        }

        let mut meeting_ui = MeetingUiState {
            include_system_audio: true,
            selected_template_id: "general-sync".into(),
            ..Default::default()
        };
        if preview {
            meeting_ui.notes = vec![MeetingNote {
                id: 1,
                ts: "2026-11-25 10:00".into(),
                title: "Weekly Product Sync (Sample)".into(),
                duration_secs: 185,
                loopback_used: true,
                summary: "Reviewed the pure-Rust migration checklist and verified local speech performance across all 18 WCAG AA themes.".into(),
                action_items: vec![
                    "Verify dark and light theme contrast in Meetings".into(),
                    "Run full offline verification suite before tagging".into(),
                ],
                transcript: "We reviewed the release checklist, verified local Parakeet latency, and confirmed zero WebView2 dependencies.".into(),
                segments: Vec::new(),
                ..Default::default()
            }];
        }

        let (mut dictionary, dict_warn) = if preview {
            let mut store = DictionaryStore::default();
            if let Ok(id) = store.add_entry("k8s", "Kubernetes", false, DictSource::Manual) {
                let _ = store.toggle_star(id);
            }
            let _ = store.add_entry("draftr", "Draftr", true, DictSource::AutoLearned);
            store.record_suggestion("parakeet", "Parakeet", "Slack", 1_732_700_000);
            store.record_suggestion("parakeet", "Parakeet", "Slack", 1_732_700_100);
            (store, None)
        } else {
            crate::dictionary::load()
        };
        if let Some(w) = dict_warn {
            storage_warnings.push(w);
        }
        let folders = if preview {
            FolderStore::default()
        } else {
            scratchpad::load_folders()
        };
        let scratchpad_store = if preview {
            ScratchpadStore::default()
        } else {
            scratchpad::load_scratchpad()
        };
        let tasks_store = if preview {
            TaskStore::default()
        } else {
            tasks::load_tasks()
        };
        let (transforms_store, transforms_warn) = if preview {
            (TransformStore::default(), None)
        } else {
            transforms::load_transforms_with_warning()
        };
        if let Some(w) = transforms_warn {
            storage_warnings.push(w);
        }
        let style_profile = if preview {
            StyleProfileStore::default()
        } else {
            style_profile::load_style_profile()
        };
        let voice_profile_cache = if preview {
            VoiceProfileCache::default()
        } else {
            voice_profile::load_cache()
        };
        let meeting_templates = if preview {
            meeting_qa::builtin_templates()
        } else {
            meeting_qa::all_templates()
        };
        let meeting_skills = if preview {
            meeting_qa::builtin_skills()
        } else {
            meeting_qa::all_skills()
        };
        let unified_tasks =
            tasks::aggregate_tasks(&tasks_store, &scratchpad_store.notes, &meeting_ui.notes);
        let checklist = if preview {
            SetupChecklist::from_settings(&settings)
        } else {
            let cl = reconcile_startup_stores_at(
                &mut dictionary,
                &mut settings,
                &core.dictionary_io,
                &crate::dictionary::dictionary_path(),
                &storage::data_dir().join("settings.json"),
            );
            *core.settings.lock().unwrap() = settings.clone();
            cl
        };
        let local_llm_status = local_llm::supervisor().status();
        zonos::supervisor().set_idle_unload_secs(settings.local_ai_idle_unload_secs);
        settings_ui.zonos_supervisor_status = zonos::supervisor().status();
        settings_ui.zonos_local_voices = if preview {
            Vec::new()
        } else {
            zonos::list_local_zonos_voices(
                &zonos::models_dir(),
                zonos::voices_dir_override().as_deref(),
            )
        };
        let installed_local_llm_ids: HashSet<String> = if preview {
            HashSet::new()
        } else {
            local_llm::LOCAL_LLM_CATALOG
                .iter()
                .filter(|e| local_llm::is_installed(e.id))
                .map(|e| e.id.to_owned())
                .collect()
        };
        let deeplink_os_registered = if preview {
            false
        } else {
            deeplink::is_protocol_registered()
        };
        let mut transforms_ui = TransformsUiState::default();
        if let Some(first) = transforms_store.recipes.first() {
            transforms_ui.selected_recipe_id = first.id.clone();
        }
        let mut scratchpad_ui = ScratchpadUiState::default();
        if let Some(first_note) = scratchpad_store.notes.first() {
            scratchpad_ui.selected_note_id = Some(first_note.id);
            scratchpad_ui.editor_title = first_note.title.clone();
            scratchpad_ui.editor_body = first_note.body.clone();
        }

        let layout = settings.layout;
        let lab_app_context = if preview {
            None
        } else {
            opts.launch_target
                .filter(|t| !t.is_ours())
                .and_then(winput::Target::app_name)
        };
        let cached_api_keys = compute_api_keys_present(preview);
        let cached_elevenlabs_key = if preview { false } else { crate::tts::has_elevenlabs_key() };

        let updater = Arc::new(updater::UpdateManager::new());
        updater.set_ctx(cc.egui_ctx.clone());
        if !preview && settings.auto_check_updates {
            updater.check_async(Duration::from_secs(3), true);
        }

        let call_detect_shared = Arc::new(Mutex::new(CallDetectShared {
            enabled: settings.effective_call_auto_detect(),
            meeting_recording: false,
            active_call: None,
            snooze_requested: false,
            dismiss_requested: false,
        }));
        let call_detect_stop = Arc::new(AtomicBool::new(false));
        if !preview {
            spawn_call_detect_thread(
                Arc::clone(&call_detect_shared),
                Arc::clone(&call_detect_stop),
                cc.egui_ctx.clone(),
            );
            #[cfg(windows)]
            win_ipc::install(hwnd, cc.egui_ctx.clone());
        }

        let mut lantern_state = lantern::State::default();
        lantern_state.set_style(settings.lantern_style);
        lantern_state.set_demo_mode(preview);
        lantern_state.set_exclude_from_capture(settings.exclude_from_capture);

        let show_mode_picker = opts.is_fresh_install
            && !settings.mode_chosen
            && !preview
            && opts.hardware_trial.is_none();
        if show_mode_picker {
            core.capture_paused.store(true, Ordering::Relaxed);
        }
        let show_whats_new = !preview
            && opts.hardware_trial.is_none()
            && !show_mode_picker
            && crate::release_notes::should_show_whats_new(
                opts.is_fresh_install,
                opts.after_update,
                &settings.last_seen_version,
                updater::CURRENT_VERSION,
            );
        if opts.is_fresh_install && !preview && settings.last_seen_version.is_empty() {
            settings.last_seen_version = updater::CURRENT_VERSION.to_owned();
        }
        let pending_start_hidden = !preview
            && opts.hardware_trial.is_none()
            && !show_mode_picker
            && !opts.after_update
            && settings.start_minimized_to_tray
            && tray.is_some()
            && !opts.opened_by_deeplink;

        let mut app = DraftrApp {
            core,
            rx,
            workspace,
            installer: Arc::new(models::InstallManager::new()),
            benchmarker: Arc::new(models::BenchmarkManager::new()),
            updater,
            saved: settings.clone(),
            applied: Some((settings.theme, settings.zoom.to_bits())),
            last_layout: layout,
            last_min_size_key: None,
            settings,
            page: if preview && opts.demo_score_tooltip {
                opts.page.unwrap_or(Page::Lab)
            } else {
                opts.page.unwrap_or(Page::Dictate)
            },
            last_writing_page: Page::Transforms,
            history,
            favorites,
            retained: Vec::new(),
            retained_ids: Vec::new(),
            next_retained_id: 1,
            workspace_retained: Vec::new(),
            dictate_ui: DictateUiState::default(),
            focused_draftr_field: FocusedDraftrField::None,
            show_how: false,
            recent_open: true,
            lab_ui: LabUiState::default(),
            lab_edit_id: 0,
            lab_draft_dirty: None,
            lab_draft_save_error: None,
            pending_claude_model: None,
            active_lab_job: None,
            #[cfg(test)]
            lab_test_dispatches: None,
            lab_app_context,
            lab_metrics: VecDeque::new(),
            storage_warnings,
            cached_vocab_suggestions: None,
            cached_history_stats: None,
            cached_disk_models: None,
            cached_model_status: None,
            last_cleanup_install_run_id: 0,
            cached_api_keys,
            cached_elevenlabs_key,
            assistant_reply: None,
            was_window_focused: true,
            cached_data_dir_label: if preview {
                "Preview profile".into()
            } else {
                redacted_data_dir_label(&storage::data_dir())
            },
            cached_diagnostics_summary: None,
            pending_crash: if preview {
                None
            } else {
                crate::diagnostics::load_unseen_crash(&storage::data_dir())
            },
            diagnostics_disk_dirty: !preview,
            file_import: FileImportSnapshot::default(),
            last_file_import_ver: 0,
            file_picker_rx: None,
            toolbox_file_picker_rx: None,
            lab_folder_picker_rx: None,
            lab_project_index: None,
            lab_project_scan_gen: 0,
            meeting_ui,
            last_meeting_notes_ver: None,
            history_ui: HistoryUiState::default(),
            settings_ui,
            tone_comparison_job: None,
            hotkey_modal: HotkeyModalState::default(),
            hotkey_lease: None,
            lease_count: 0,
            dictionary,
            folders,
            scratchpad: scratchpad_store,
            tasks_store,
            unified_tasks,
            transforms: transforms_store,
            scratchpad_transform: None,
            transform_run: TransformRunState::default(),
            last_transform_run_ver: 0,
            style_profile,
            style_profile_path: (!preview).then(|| profile.join(style_profile::STYLE_FILENAME)),
            insights_report: InsightsSnapshot::default(),
            insights_dirty: true,
            voice_profile_dirty: true,
            insights_computed_date: Some(current_date_key()),
            voice_profile: VoiceProfile::default(),
            voice_profile_cache,
            meeting_templates,
            meeting_skills,
            meeting_qa: MeetingQaState::default(),
            local_llm_status,
            installed_local_llm_ids,
            vibe_stats: VibeIndexStats::default(),
            deeplink_os_registered,
            capture_excluded_applied: None,
            insights_ui: InsightsUiState::default(),
            scratchpad_ui,
            tasks_ui: TasksUiState::default(),
            transforms_ui,
            dictionary_ui: DictionaryUiState::default(),
            help_ui: HelpUiState::default(),
            call_banner: CallBannerState::default(),
            desk_more_open: false,
            compact_more_open: false,
            tour_state: TourState::default(),
            tour_registry: TourRegistry::new(),
            checklist,
            mic_quiz: MicQuizState::default(),
            mic_quiz_monitor: None,
            last_frame_time: None,
            skill_rx: None,
            narrative_rx: None,
            call_detect_shared,
            call_detect_stop,
            draft_change_stamp: 0,
            launch_target: opts.launch_target,
            palette_open: false,
            palette_query: String::new(),
            palette_selected: 0,
            palette_last_query: String::new(),
            levels: VecDeque::from(vec![0.0; METER_LEN]),
            models: if preview {
                vec!["qwen3.5:2b".into(), "qwen2.5:7b".into()]
            } else {
                cleanup::installed_ollama_models_on_disk()
            },
            ollama_available: preview,
            models_refresh_rx: None,
            models_refreshing: false,
            was_voice_ai_open: false,
            was_voice_modal_2_open: false,
            mics: if preview { vec!["Default Microphone (Simulated)".into()] } else { audio::input_devices() },
            ui_check: opts.ui_check,
            ui_check_step_idx: 0,
            screenshot: opts.screenshot,
            frames: 0,
            shot_requested: false,
            toast: None,
            snap: Snap {
                phase: Phase::Idle,
                started: None,
                generation: 0,
                anchor: 0,
                engine: EngineState::Loading,
                status: String::new(),
                live_text: String::new(),
                live_note: String::new(),
                recording_error: String::new(),
                outcome: None,
            },
            snap_hands_free: false,
            demo_recording: preview && opts.demo_recording,
            demo_lantern: preview && opts.demo_lantern,
            demo_score_tooltip: preview && opts.demo_score_tooltip,
            lantern: lantern_state,
            lantern_animation: lantern::animations_enabled(),
            last_anim_check: Instant::now(),
            last_frame_instant: None,
            prev_esc_down: false,
            hwnd,
            #[cfg(windows)]
            windows_icon,
            tray,
            quitting: false,
            hide_test: None,
            show_mode_picker,
            show_whats_new,
            whats_new_slide: 0,
            pending_start_hidden,
        };
        app.apply_launch_navigation(
            opts.page,
            opts.dictionary_tab,
            opts.settings_section.as_deref(),
        );
        if app.page.is_writing_tool() {
            app.last_writing_page = app.page;
        }
        app.apply_capture_exclusion();
        app.refresh_insights_cache();
        app.sync_lab_ui();
        if app.demo_score_tooltip {
            app.seed_demo_score_tooltip();
        }
        if let Some(pending_uri) = automation::take_pending_deeplink() {
            if let Ok(target) = deeplink::parse_deeplink(&pending_uri) {
                app.handle_deeplink_target(target);
            }
        }
        app
    }

    fn apply_launch_navigation(
        &mut self,
        page: Option<Page>,
        dictionary_tab: Option<ui::DictionaryTab>,
        settings_section: Option<&str>,
    ) {
        if let Some(tab) = dictionary_tab {
            self.dictionary_ui.tab = tab;
        }
        if settings_section.is_some_and(|s| s.trim().eq_ignore_ascii_case("snippets"))
            && (page.is_none() || page == Some(Page::Settings))
        {
            self.page = Page::Dictionary;
            self.dictionary_ui.tab = ui::DictionaryTab::Snippets;
        }
        if self.settings.dictation_only {
            if !self.page.is_allowed_in_dictation_only() {
                self.page = Page::Dictate;
            }
            if !SettingsSection::DICTATION_ONLY.contains(&self.settings_ui.section) {
                self.settings_ui.section = SettingsSection::General;
            }
            self.settings_ui.screen_assistant_open = false;
            self.settings_ui.compact_nav_open = false;
        }
        if self.page == Page::Style {
            self.open_writing_preferences();
        }
    }

    fn seed_demo_score_tooltip(&mut self) {
        if !self.demo_score_tooltip {
            return;
        }
        self.lab_ui.draft = "Update the Draft card in src/ui/dictate_lab.rs so hovering the Score 8/10 pill explains how the score was calculated from the 6 criteria. Match theme colors and keep the tooltip compact using native egui 0.31 primitives.".into();
        self.lab_ui.saved_note = "Saved locally".into();
        self.lab_ui.version_label = "v2 of 2".into();
        self.lab_ui.assessment_stale = false;
        self.lab_ui.selected_gaps = std::iter::once(0).collect();
        self.lab_ui.assessment = Some(LabAssessmentView {
            score: Some(8.0),
            prev_score: Some(6.0),
            by: "Claude (Sonnet)".into(),
            summary: "Clear, actionable prompt with scoped file boundaries; add an explicit verification check.".into(),
            criteria: vec![
                ("clarity".into(), 4.0),
                ("constraints".into(), 4.0),
                ("context".into(), 4.0),
                ("format".into(), 4.0),
                ("success criteria".into(), 3.0),
                ("task".into(), 5.0),
            ],
            gaps: vec![
                "Define a verifiable success check (e.g., exact test command or expected output)".into(),
                "Specify whether existing files outside src/ui/ may be modified".into(),
            ],
        });
    }

    fn preview(&self) -> bool {
        self.core.preview
    }

    fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    fn apply_style_level(
        &mut self,
        category: style_profile::StyleCategory,
        level: style_profile::StyleLevel,
        persist: bool,
        save: impl FnOnce(&style_profile::StyleProfileStore) -> std::io::Result<()>,
    ) {
        let preset = style_profile::level_preset(level);
        let config = self.style_profile.config_for_mut(category);
        if config.level == level
            && (config.lowercase_start, config.drop_trailing_period, config.keep_contractions)
                == preset
        {
            return;
        }
        let previous = config.clone();
        let had_custom_switches = (
            previous.lowercase_start,
            previous.drop_trailing_period,
            previous.keep_contractions,
        ) != style_profile::level_preset(previous.level);
        config.level = level;
        (config.lowercase_start, config.drop_trailing_period, config.keep_contractions) = preset;
        if persist && save(&self.style_profile).is_err() {
            *self.style_profile.config_for_mut(category) = previous;
            self.toast("Could not save your dictation tone.");
            return;
        }
        if had_custom_switches {
            self.toast(format!(
                "{} preset applied — Fine-tune switches updated",
                level.label()
            ));
        }
    }

    fn refresh_local_models_async(&mut self) {
        if self.models_refresh_rx.is_some() {
            return;
        }
        let url = self.settings.ollama_url.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.models_refresh_rx = Some(rx);
        self.models_refreshing = true;
        if std::thread::Builder::new()
            .name("local-models-refresh".into())
            .spawn(move || {
                let res = probe_local_models(&url);
                let _ = tx.send(res);
            })
            .is_err()
        {
            self.models_refresh_rx = None;
            self.models_refreshing = false;
        }
    }

    fn poll_local_models_refresh(&mut self, ctx: &egui::Context) -> bool {
        let Some(rx) = &self.models_refresh_rx else {
            return false;
        };
        match rx.try_recv() {
            Ok(res) => {
                self.models_refresh_rx = None;
                self.models_refreshing = false;
                let mut st = local_llm::supervisor().status();
                st.runtime_installed = res.runtime_installed;
                self.local_llm_status = st;
                self.installed_local_llm_ids = res.installed_builtin_ids;
                self.models = res.ollama_models;
                self.ollama_available = res.ollama_available;
                self.invalidate_model_cache();
                self.cached_diagnostics_summary = None;
                true
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.models_refresh_rx = None;
                self.models_refreshing = false;
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(80));
                false
            }
        }
    }

    fn sync_voice_ai_auto_refresh_with(&mut self, on_trigger: impl FnOnce(&mut Self)) {
        let voice_ai_open =
            self.page == Page::Settings && self.settings_ui.section == SettingsSection::VoiceAi;
        let modal2_open = voice_ai_open && self.settings_ui.voice_modal == 2;
        let should_trigger =
            (!self.was_voice_ai_open && voice_ai_open) || (!self.was_voice_modal_2_open && modal2_open);
        self.was_voice_ai_open = voice_ai_open;
        self.was_voice_modal_2_open = modal2_open;
        if should_trigger {
            on_trigger(self);
        }
    }

    fn sync_voice_ai_auto_refresh(&mut self) {
        self.sync_voice_ai_auto_refresh_with(|app| {
            if !app.preview() {
                app.refresh_local_models_async();
            }
        });
    }

    fn assess_hotkey_for_slot(
        &self,
        slot: crate::settings_bridge::HotkeySlot,
        choice: &str,
    ) -> (&'static str, String) {
        if let Some(role) =
            crate::settings_bridge::hotkey_conflict_role(choice, &self.settings, slot)
        {
            return ("blocked", format!("Already used as the {role} hotkey."));
        }
        let (level, msg) = winput::check_hotkey_for_slot(&self.core, slot, choice);
        (level, msg.to_owned())
    }

    fn hotkey_display_parts(&self) -> (String, Vec<String>) {
        if let Some(reg) = self.settings.registered_hotkey.as_deref() {
            let label = winput::hotkey_label(reg);
            let parts: Vec<String> = if label.contains(" + ") {
                label
                    .split(" + ")
                    .map(|part| match part {
                        "Right Arrow" => "→".into(),
                        "Left Arrow" => "←".into(),
                        "Up Arrow" => "↑".into(),
                        "Down Arrow" => "↓".into(),
                        other => other.to_owned(),
                    })
                    .collect()
            } else {
                vec![label.clone()]
            };
            (label, parts)
        } else {
            let lbl = self.settings.hotkey.label().to_owned();
            (lbl.clone(), vec![lbl])
        }
    }

    fn sync_lab_ui(&mut self) {
        if self.demo_score_tooltip {
            return;
        }
        let Some(snap) = self.workspace.call("get_lab", &[]) else { return };
        if let Some(eid) = snap.get("edit_id").and_then(Value::as_i64) {
            self.lab_edit_id = eid;
        }
        if self.lab_draft_dirty.is_none()
            && self.lab_draft_save_error.is_none()
            && !self.workspace.is_read_only()
        {
            if let Some(text) = snap.get("text").and_then(Value::as_str) {
                if self.lab_ui.draft != text {
                    self.lab_ui.draft = text.to_owned();
                    self.lab_ui.floating_annotation = None;
                    self.lab_ui.draft_selection = None;
                }
            }
        }
        self.lab_ui.prev_draft = snap
            .get("prev_text")
            .and_then(Value::as_str)
            .map(str::to_owned);
        if self.lab_ui.prev_draft.is_none() {
            self.lab_ui.show_diff = false;
        }
        self.core.shared.lock().unwrap().active_draft =
            Some((self.workspace.context(), self.draft_change_stamp));

        self.lab_ui.saved_note = if self.lab_draft_dirty.is_some() {
            "Unsaved edits…".into()
        } else if self.lab_draft_save_error.is_some() {
            if snap.get("saved").and_then(Value::as_bool) == Some(false) {
                snap.get("save_error").and_then(Value::as_str).unwrap_or("Save failed").to_owned()
            } else {
                "Not saved locally".into()
            }
        } else if self.workspace.has_unsaved_recovery() {
            "Recovery pending".into()
        } else if snap.get("saved").and_then(Value::as_bool) == Some(false) {
            snap.get("save_error").and_then(Value::as_str).unwrap_or("Save failed").to_owned()
        } else {
            "Saved locally".into()
        };

        // Revisions ("revs" + "cur")
        self.lab_ui.revisions.clear();
        if let Some(arr) = snap.get("revs").and_then(Value::as_array) {
            for (idx, item) in arr.iter().enumerate() {
                let kind = item.get("kind").and_then(Value::as_str).unwrap_or("edit");
                let score_suffix = item
                    .get("score")
                    .and_then(Value::as_f64)
                    .map(|s| {
                        format!(
                            " ({}/10)",
                            crate::ui::dictate_lab::fmt_half(s as f32)
                        )
                    })
                    .unwrap_or_default();
                self.lab_ui.revisions.push((idx, format!("v{} · {kind}{score_suffix}", idx + 1)));
            }
        }
        self.lab_ui.current_rev = snap
            .get("cur")
            .and_then(Value::as_i64)
            .filter(|n| *n >= 0)
            .map(|n| n as usize)
            .unwrap_or_else(|| self.lab_ui.revisions.len().saturating_sub(1));
        self.lab_ui.version_label = if self.lab_ui.revisions.is_empty() {
            String::new()
        } else {
            format!("v{} of {}", self.lab_ui.current_rev + 1, self.lab_ui.revisions.len())
        };

        // Assessment + prev_score + stale + draft_pass message/kind/retained + error
        let mut assessment = snap.get("score").and_then(parse_assessment_view);
        if let Some(a) = assessment.as_mut() {
            a.prev_score = snap
                .get("prev_score")
                .and_then(Value::as_f64)
                .map(|n| ((n * 2.0).round() / 2.0) as f32);
        }
        let is_paste_ready = crate::ui::dictate_lab::is_paste_ready_assessment(assessment.as_ref());
        let next_sig = assessment
            .as_ref()
            .map(|a| {
                format!(
                    "{}|{}",
                    if is_paste_ready { "ready" } else { "work" },
                    a.gaps.join("\n")
                )
            })
            .unwrap_or_default();
        if next_sig != self.lab_ui.gaps_signature {
            self.lab_ui.gaps_signature = next_sig;
            self.lab_ui.expanded_annotations.clear();
            self.lab_ui.selected_gaps = match assessment.as_ref() {
                Some(a) if !is_paste_ready => (0..a.gaps.len()).collect(),
                _ => std::collections::HashSet::new(),
            };
        } else if let Some(a) = assessment.as_ref() {
            self.lab_ui.selected_gaps.retain(|&idx| idx < a.gaps.len());
        } else {
            self.lab_ui.selected_gaps.clear();
        }
        self.lab_ui.assessment = assessment;
        self.lab_ui.assessment_stale = self.lab_draft_dirty.is_some()
            || self.lab_draft_save_error.is_some()
            || snap.get("stale").and_then(Value::as_bool).unwrap_or(false);
        if let Some(dp) = snap.get("draft_pass").filter(|v| v.is_object()) {
            let msg = dp.get("message").and_then(Value::as_str).unwrap_or("");
            self.lab_ui.status_note = msg.to_owned();
            if msg.is_empty() {
                self.lab_ui.status_kind.clear();
                self.lab_ui.status_retained = false;
            } else {
                self.lab_ui.status_kind = dp
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or("applied")
                    .to_owned();
                self.lab_ui.status_retained =
                    dp.get("retained").and_then(Value::as_bool).unwrap_or(false);
            }
        } else {
            self.lab_ui.status_note.clear();
            self.lab_ui.status_kind.clear();
            self.lab_ui.status_retained = false;
        }
        if let Some(err) = snap.get("error").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            self.lab_ui.error = Some(err.to_owned());
        } else if let Some(err) = self.lab_draft_save_error.as_deref() {
            self.lab_ui.error = Some(err.to_owned());
        } else if !self.workspace.busy() {
            self.lab_ui.error = None;
        }

        let busy_str = snap.get("busy").and_then(Value::as_str).unwrap_or("");
        if !busy_str.is_empty() {
            if self.lab_ui.busy_label.is_empty() {
                self.lab_ui.busy_label = format!("Running {busy_str}…");
            }
        } else if !self.workspace.busy() {
            self.lab_ui.busy_label.clear();
            self.lab_ui.stream_chars = 0;
        }

        let next_folder = snap
            .get("project_folder")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        if self.lab_ui.project_folder != next_folder {
            self.lab_ui.project_folder = next_folder.clone();
            self.lab_ui.project_error = None;
            self.lab_ui.show_project_context_preview = false;
            if let Some(ref folder_path) = next_folder {
                let already_indexed = self
                    .lab_project_index
                    .as_ref()
                    .is_some_and(|idx| idx.matches_folder_path(folder_path));
                if !already_indexed {
                    self.lab_project_index = None;
                    self.lab_ui.project_preview = None;
                    self.start_lab_project_scan(folder_path);
                }
            } else {
                self.lab_project_scan_gen = self.lab_project_scan_gen.wrapping_add(1);
                self.lab_project_index = None;
                self.lab_ui.project_preview = None;
                self.lab_ui.project_scanning = false;
            }
        }
        self.refresh_lab_project_preview(true);

        // Workspace retained recovery entries
        self.workspace_retained.clear();
        if let Some(Value::Array(rows)) = self.workspace.call("get_retained", &[]) {
            for row in rows {
                if let (Some(id), Some(text), Some(msg)) = (
                    row.get("id").and_then(Value::as_u64),
                    row.get("text").and_then(Value::as_str),
                    row.get("message").and_then(Value::as_str),
                ) {
                    self.workspace_retained.push((id, text.to_owned(), msg.to_owned()));
                }
            }
        }

        // Archived drafts
        self.lab_ui.archived.clear();
        if let Some(Value::Array(rows)) = self.workspace.call("list_drafts", &[]) {
            for row in rows {
                if let (Some(id), Some(title)) = (
                    row.get("id").and_then(Value::as_str),
                    row.get("title").and_then(Value::as_str),
                ) {
                    self.lab_ui.archived.push(ArchivedDraftItem {
                        id: id.to_owned(),
                        label: title.to_owned(),
                        text: row
                            .get("text")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                    });
                }
            }
        }
    }

    fn start_lab_project_scan(&mut self, path: &str) {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return;
        }
        if project_context::is_disallowed_network_or_device_path(trimmed) {
            self.lab_project_index = None;
            self.lab_ui.project_preview = None;
            self.lab_ui.project_scanning = false;
            self.lab_ui.project_error =
                Some("Network and device paths are not supported for project folders.".into());
            return;
        }
        self.lab_project_scan_gen = self.lab_project_scan_gen.wrapping_add(1);
        let gen = self.lab_project_scan_gen;
        let p_buf = PathBuf::from(trimmed);
        if !p_buf.is_dir() {
            self.lab_project_index = None;
            self.lab_ui.project_preview = None;
            self.lab_ui.project_scanning = false;
            self.lab_ui.project_error = Some("That folder could not be found.".into());
            return;
        }
        self.lab_ui.project_scanning = true;
        self.lab_ui.project_error = None;
        let path_owned = trimmed.to_owned();
        let core = self.core.clone();
        let started = std::thread::Builder::new()
            .name("lab-project-scan".into())
            .spawn(move || {
                let result = ProjectFolderIndex::scan_folder(&p_buf);
                core.emit(UiEvent::LabProjectScanned {
                    path: path_owned,
                    generation: gen,
                    result,
                });
            });
        if started.is_err() {
            self.lab_ui.project_scanning = false;
            self.lab_ui.project_error = Some("Could not start folder scan.".into());
        }
    }

    fn collect_lab_preview_inputs(&self) -> (Vec<String>, String) {
        let mut gaps = Vec::new();
        if let Some(ref assess) = self.lab_ui.assessment {
            for (idx, g) in assess.gaps.iter().enumerate() {
                if self.lab_ui.selected_gaps.contains(&idx) {
                    gaps.push(g.clone());
                }
            }
        }
        let mut note_parts = self.lab_ui.custom_annotations.clone();
        let inline = self.lab_ui.annotation_draft.trim();
        if !inline.is_empty() {
            note_parts.push(inline.to_owned());
        }
        if let Some(ref floating) = self.lab_ui.floating_annotation {
            let formatted =
                crate::ui::dictate_lab::format_selection_annotation(&floating.quote, &floating.note);
            if !formatted.is_empty() {
                note_parts.push(formatted);
            }
        }
        (gaps, note_parts.join("\n"))
    }

    fn refresh_lab_project_preview(&mut self, read_fresh_excerpts: bool) {
        let Some(ref folder) = self.lab_ui.project_folder else {
            self.lab_ui.project_preview = None;
            return;
        };
        let Some(ref idx) = self.lab_project_index else {
            return;
        };
        if !idx.matches_folder_path(folder) {
            return;
        }
        let (gaps, note) = self.collect_lab_preview_inputs();
        let target = cleanup::resolve_prompt_target_with_project(
            self.settings.prompt_target,
            &self.lab_ui.draft,
            self.lab_app_context.as_deref(),
            idx.is_code_project,
        );
        let base_sys = cleanup::engineer_system_with_project_context(
            target,
            &self.settings.vocab,
            self.lab_app_context.as_deref(),
            true,
        );
        let base_overhead = gaps.iter().map(String::len).sum::<usize>() + note.len() + 800;
        let write_budget = cleanup::prompt_lab_context_char_budget(
            self.settings.prompt_engine,
            false,
            &base_sys,
            &self.lab_ui.draft,
            base_overhead,
        );
        let budget = if self.settings.prompt_engine == PromptProvider::Local
            && self.settings.prompt_judge != PromptProvider::Local
            && self.settings.cloud_enabled
        {
            let check_sys = cleanup::assess_system_with_project_context(
                target,
                &self.settings.vocab,
                self.lab_app_context.as_deref(),
                true,
            );
            let check_budget = cleanup::prompt_lab_context_char_budget(
                self.settings.prompt_judge,
                true,
                &check_sys,
                &self.lab_ui.draft,
                0,
            );
            write_budget.max(check_budget)
        } else {
            write_budget
        };
        let render = idx.build_for_draft(
            &self.lab_ui.draft,
            &gaps,
            &note,
            budget,
            read_fresh_excerpts && self.lab_ui.show_project_context_preview,
        );
        self.lab_ui.project_preview = Some(Self::make_project_preview(
            idx,
            &render,
            &self.settings,
        ));
    }

    fn effective_stage_dest(provider: PromptProvider, cloud_enabled: bool) -> String {
        if provider == PromptProvider::Local {
            "On-device".to_owned()
        } else if cloud_enabled {
            format!("Cloud · {}", provider.label())
        } else {
            format!("Cloud · {} (cloud off)", provider.label())
        }
    }

    fn make_project_preview(
        idx: &ProjectFolderIndex,
        render: &crate::project_context::ProjectContextRender,
        settings: &Settings,
    ) -> ProjectContextPreview {
        let write_dest = Self::effective_stage_dest(settings.prompt_engine, settings.cloud_enabled);
        let check_dest = Self::effective_stage_dest(settings.prompt_judge, settings.cloud_enabled);
        let budget_label = if write_dest == check_dest {
            format!("{write_dest} (~{} tokens)", render.estimated_tokens)
        } else {
            format!(
                "Write: {write_dest} · Check: {check_dest} (~{} tokens)",
                render.estimated_tokens
            )
        };
        ProjectContextPreview {
            project_name: idx.project_name.clone(),
            stack_tags: idx.stack_tags.clone(),
            commands: idx.commands.clone(),
            files_count: idx.files.len(),
            truncated: idx.truncated,
            is_code_project: idx.is_code_project,
            matched_files: render.matched_files.clone(),
            preview_body: render.body.clone(),
            estimated_tokens: render.estimated_tokens,
            budget_label,
        }
    }

    fn poll_toolbox_file_picker(&mut self, actions: &mut Vec<UiAction>) {
        if let Some(rx) = &self.toolbox_file_picker_rx {
            match rx.try_recv() {
                Ok(Some(path)) => {
                    self.toolbox_file_picker_rx = None;
                    actions.push(UiAction::SetToolboxFilePath(
                        path.to_string_lossy().into_owned(),
                    ));
                }
                Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.toolbox_file_picker_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    fn poll_lab_folder_picker(&mut self, actions: &mut Vec<UiAction>) {
        if let Some((origin_draft_id, origin_folder, rx)) = &self.lab_folder_picker_rx {
            match rx.try_recv() {
                Ok(Some(path)) => {
                    let origin_draft_id = *origin_draft_id;
                    let origin_folder = origin_folder.clone();
                    self.lab_folder_picker_rx = None;
                    if self.workspace.active_draft_id() != origin_draft_id {
                        self.toast("Ignored folder selection because you switched drafts.");
                    } else if self.lab_ui.project_folder != origin_folder {
                        self.toast("Ignored folder selection because the project folder already changed.");
                    } else if self.workspace.busy() || self.active_lab_job.is_some() {
                        self.toast("Wait for the active Prompt Lab pass to finish before changing the project folder.");
                    } else {
                        actions.push(UiAction::LabSetProjectFolder(Some(
                            path.to_string_lossy().into_owned(),
                        )));
                    }
                }
                Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.lab_folder_picker_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    fn cancel_lab_job_if_busy(&mut self) {
        if self.workspace.busy() || self.active_lab_job.is_some() {
            self.cancel_active_lab_job();
            self.draft_change_stamp = self.draft_change_stamp.wrapping_add(1);
            self.lab_ui.busy_label.clear();
            self.lab_ui.stream_chars = 0;
        }
    }

    fn build_lab_project_context_input(
        &mut self,
        draft: &str,
        gaps: &[String],
        note: &str,
        settings: &Settings,
        checking_only: bool,
    ) -> Result<Option<crate::workspace::ProjectContextInput>, String> {
        let tb_index = if settings.effective_toolbox() {
            Some(self.core.toolbox_index())
        } else {
            None
        }
        .filter(|tb| !tb.is_empty());

        let Some(folder) = self.lab_ui.project_folder.clone() else {
            let Some(tb) = tb_index else {
                return Ok(None);
            };
            let target = cleanup::resolve_prompt_target_with_project(
                settings.prompt_target,
                draft,
                self.lab_app_context.as_deref(),
                false,
            );
            let base_overhead = gaps.iter().map(String::len).sum::<usize>() + note.len() + 800;
            let writing_toolbox = if checking_only {
                None
            } else {
                let base_writing_sys = cleanup::engineer_system_with_contexts(
                    target,
                    &settings.vocab,
                    self.lab_app_context.as_deref(),
                    false,
                    true,
                );
                let writing_budget = cleanup::prompt_lab_context_char_budget(
                    settings.prompt_engine,
                    false,
                    &base_writing_sys,
                    draft,
                    base_overhead,
                )
                .min(crate::toolbox::MAX_TOOLBOX_PROMPT_CHARS);
                let body = tb.build_for_draft(draft, gaps, note, writing_budget);
                (!body.is_empty()).then_some(body)
            };
            let checking_toolbox = {
                let base_checking_sys = cleanup::assess_system_with_contexts(
                    target,
                    &settings.vocab,
                    self.lab_app_context.as_deref(),
                    false,
                    true,
                );
                let checking_budget = cleanup::prompt_lab_context_char_budget(
                    settings.prompt_judge,
                    true,
                    &base_checking_sys,
                    draft,
                    0,
                )
                .min(crate::toolbox::MAX_TOOLBOX_PROMPT_CHARS);
                let body = tb.build_for_draft(draft, gaps, note, checking_budget);
                (!body.is_empty()).then_some(body)
            };
            if writing_toolbox.is_none() && checking_toolbox.is_none() {
                return Ok(None);
            }
            return Ok(Some(crate::workspace::ProjectContextInput {
                writing_context: None,
                checking_context: None,
                is_code_project: false,
                writing_toolbox,
                checking_toolbox,
            }));
        };
        if self.lab_ui.project_scanning {
            return Err("Still scanning the attached project folder. Wait a moment or detach it before running.".into());
        }
        if let Some(err) = self.lab_ui.project_error.as_deref() {
            return Err(format!(
                "Attached project folder could not be read: {err} Refresh or detach it to continue."
            ));
        }
        let index_matches = self
            .lab_project_index
            .as_ref()
            .is_some_and(|idx| idx.matches_folder_path(&folder));
        if !index_matches {
            self.start_lab_project_scan(&folder);
            if let Some(err) = self.lab_ui.project_error.as_deref() {
                return Err(format!(
                    "Attached project folder could not be read: {err} Refresh or detach it to continue."
                ));
            }
            return Err("Scanning the attached project folder… try again once scanning finishes, or detach it.".into());
        }
        let Some(idx) = self.lab_project_index.as_ref() else {
            return Ok(None);
        };
        let target = cleanup::resolve_prompt_target_with_project(
            settings.prompt_target,
            draft,
            self.lab_app_context.as_deref(),
            idx.is_code_project,
        );
        let base_overhead = gaps.iter().map(String::len).sum::<usize>() + note.len() + 800;

        let has_tb = tb_index.is_some();
        let (writing_render, writing_toolbox) = if checking_only {
            (crate::project_context::ProjectContextRender::default(), None)
        } else {
            let base_writing_sys = cleanup::engineer_system_with_contexts(
                target,
                &settings.vocab,
                self.lab_app_context.as_deref(),
                true,
                has_tb,
            );
            let total_writing_budget = cleanup::prompt_lab_context_char_budget(
                settings.prompt_engine,
                false,
                &base_writing_sys,
                draft,
                base_overhead,
            );
            let w_tb = tb_index.as_ref().and_then(|tb| {
                let tb_cap = if settings.prompt_engine == PromptProvider::Local {
                    (total_writing_budget / 3).min(1_400)
                } else {
                    crate::toolbox::MAX_TOOLBOX_PROMPT_CHARS
                };
                let body = tb.build_for_draft(draft, gaps, note, tb_cap);
                (!body.is_empty()).then_some(body)
            });
            let proj_budget = total_writing_budget
                .saturating_sub(w_tb.as_ref().map_or(0, |s| s.chars().count()));
            (
                idx.build_for_draft(draft, gaps, note, proj_budget, true),
                w_tb,
            )
        };

        let base_checking_sys = cleanup::assess_system_with_contexts(
            target,
            &settings.vocab,
            self.lab_app_context.as_deref(),
            true,
            has_tb,
        );
        let total_checking_budget = cleanup::prompt_lab_context_char_budget(
            settings.prompt_judge,
            true,
            &base_checking_sys,
            draft,
            0,
        );
        let checking_toolbox = tb_index.as_ref().and_then(|tb| {
            let tb_cap = if settings.prompt_judge == PromptProvider::Local {
                (total_checking_budget / 3).min(1_400)
            } else {
                crate::toolbox::MAX_TOOLBOX_PROMPT_CHARS
            };
            let body = tb.build_for_draft(draft, gaps, note, tb_cap);
            (!body.is_empty()).then_some(body)
        });
        let proj_checking_budget = total_checking_budget
            .saturating_sub(checking_toolbox.as_ref().map_or(0, |s| s.chars().count()));
        let checking_render = if !checking_only
            && !writing_render.body.is_empty()
            && proj_checking_budget >= writing_render.body.chars().count()
        {
            writing_render.clone()
        } else if proj_checking_budget >= 250 {
            idx.build_for_draft(draft, gaps, note, proj_checking_budget, true)
        } else {
            crate::project_context::ProjectContextRender {
                is_code_project: idx.is_code_project,
                ..Default::default()
            }
        };

        let preview_render = if checking_only
            || (settings.prompt_engine == PromptProvider::Local
                && settings.prompt_judge != PromptProvider::Local
                && settings.cloud_enabled
                && checking_render.estimated_tokens > writing_render.estimated_tokens)
        {
            &checking_render
        } else {
            &writing_render
        };
        self.lab_ui.project_preview = Some(Self::make_project_preview(
            idx,
            preview_render,
            settings,
        ));

        Ok(Some(crate::workspace::ProjectContextInput {
            writing_context: (!writing_render.body.is_empty()).then_some(writing_render.body),
            checking_context: (!checking_render.body.is_empty()).then_some(checking_render.body),
            is_code_project: idx.is_code_project,
            writing_toolbox,
            checking_toolbox,
        }))
    }

    fn lab_save_failure_message(&mut self, text: &str) -> String {
        if text.len() > MAX_LAB_TEXT_BYTES {
            "Draft exceeds the 1 MiB limit and could not be saved locally.".to_owned()
        } else if self.workspace.is_read_only() {
            "Prompt Lab is read-only; edits stay in this session until recovery is resolved.".to_owned()
        } else {
            self.workspace
                .call("get_lab", &[])
                .and_then(|s| {
                    s.get("save_error")
                        .and_then(Value::as_str)
                        .filter(|err| !err.is_empty())
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| {
                    "Could not save draft locally; your unsaved edits remain in the editor.".to_owned()
                })
        }
    }

    fn save_lab_text(&mut self, text: &str) -> bool {
        self.lab_edit_id += 1;
        let ctx_id = self.workspace.context();
        let saved = self
            .workspace
            .call("set_text", &[json!(text), json!(ctx_id), json!(self.lab_edit_id)])
            == Some(json!(true));
        self.core.shared.lock().unwrap().active_draft = Some((ctx_id, self.draft_change_stamp));
        if saved {
            self.lab_draft_save_error = None;
        } else {
            let msg = self.lab_save_failure_message(text);
            self.lab_draft_save_error = Some(msg.clone());
            self.lab_ui.error = Some(msg);
        }
        saved
    }

    fn flush_lab_draft(&mut self) {
        if self.lab_draft_dirty.take().is_some() {
            let text = self.lab_ui.draft.clone();
            let _ = self.save_lab_text(&text);
            self.sync_lab_ui();
        }
    }

    fn flush_lab_edits(&mut self) {
        self.flush_lab_draft();
    }

    fn clear_lab_unsaved_guards(&mut self) {
        self.lab_draft_dirty = None;
        self.lab_draft_save_error = None;
    }

    fn flush_claude_model(&mut self) {
        if let Some((clean, _)) = self.pending_claude_model.take() {
            self.settings.claude_model = clean;
            self.settings_ui.claude_model_error = None;
        }
    }

    fn flush_all_debounced(&mut self) {
        self.flush_lab_edits();
        self.flush_claude_model();
    }

    fn maybe_flush_debounced(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        if self.lab_draft_dirty.is_some_and(|d| d.due(now)) {
            self.flush_lab_draft();
        }
        let claude_focused = ctx.memory(|m| m.has_focus(egui::Id::new("settings_claude_model")));
        if self
            .pending_claude_model
            .as_ref()
            .is_some_and(|(_, d)| !claude_focused || d.due(now))
        {
            self.flush_claude_model();
        }
        if self.lab_draft_dirty.is_some() || self.pending_claude_model.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn cancel_active_lab_job(&mut self) {
        if let Some(job) = self.active_lab_job.take() {
            job.cancel.store(true, Ordering::Release);
            self.workspace.cancel_local(job.id);
            self.record_lab_metric(&job, "canceled", "canceled");
        }
        self.lab_ui.busy_label.clear();
        self.lab_ui.stream_chars = 0;
    }

    fn record_lab_metric(&mut self, job: &ActiveLabJob, outcome: &'static str, status: &'static str) {
        let stage = match job.stage {
            StageKind::Engineer => "engineer",
            StageKind::Refine => "refine",
            StageKind::Rebuild => "rebuild",
            StageKind::Assess => "assess",
            #[allow(unreachable_patterns)]
            _ => "other",
        };
        if self.lab_metrics.len() >= LAB_METRICS_CAP {
            self.lab_metrics.pop_front();
        }
        self.lab_metrics.push_back(LabStageMetric {
            stage,
            provider: job.provider.id(),
            model: job.model.clone(),
            latency_ms: job.started_at.elapsed().as_millis() as u64,
            outcome,
            status,
        });
        self.cached_diagnostics_summary = None;
    }

    fn invalidate_vocab_cache(&mut self) {
        self.cached_vocab_suggestions = None;
    }

    fn invalidate_history_cache(&mut self) {
        self.cached_history_stats = None;
        self.insights_dirty = true;
        self.voice_profile_dirty = true;
    }

    fn invalidate_model_cache(&mut self) {
        self.cached_disk_models = None;
        self.cached_model_status = None;
        self.cached_diagnostics_summary = None;
        self.insights_dirty = true;
    }

    fn refresh_api_keys(&mut self) {
        let prev_gemini = self.cached_api_keys.2;
        self.cached_api_keys = compute_api_keys_present(self.preview());
        if self.cached_api_keys.2 && !prev_gemini {
            self.settings_ui.gemini_live_voices_error = None;
            self.settings_ui.gemini_live_voices_loaded = false;
        }
        let prev_el = self.cached_elevenlabs_key;
        self.cached_elevenlabs_key = if self.preview() {
            false
        } else {
            crate::tts::has_elevenlabs_key()
        };
        if self.cached_elevenlabs_key && !prev_el {
            self.settings_ui.elevenlabs_voices_error = None;
            self.settings_ui.elevenlabs_voices_loaded = false;
        }
    }

    fn refresh_windows_voices(&mut self) {
        self.settings_ui.windows_voices_loaded = true;
        if !self.preview() {
            self.settings_ui.windows_voices = crate::tts::list_windows_voices();
        }
    }

    fn refresh_elevenlabs_voices_async(&mut self) {
        if self.preview() || self.settings_ui.elevenlabs_voices_loading {
            return;
        }
        self.settings_ui.elevenlabs_voices_loading = true;
        self.settings_ui.elevenlabs_voices_error = None;
        let cloud_enabled = self.settings.cloud_enabled;
        let core = self.core.clone();
        if std::thread::Builder::new()
            .name("elevenlabs-voices".into())
            .spawn(move || {
                let res = crate::tts::fetch_elevenlabs_voices(cloud_enabled);
                core.emit(UiEvent::ElevenLabsVoicesLoaded(res));
            })
            .is_err()
        {
            self.settings_ui.elevenlabs_voices_loading = false;
            self.settings_ui.elevenlabs_voices_error =
                Some("Could not start ElevenLabs voice refresh thread.".into());
        }
    }

    fn refresh_gemini_live_voices_async(&mut self) {
        if self.preview() || self.settings_ui.gemini_live_voices_loading {
            return;
        }
        self.settings_ui.gemini_live_voices_loading = true;
        self.settings_ui.gemini_live_voices_error = None;
        let cloud_enabled = self.settings.cloud_enabled;
        let core = self.core.clone();
        if std::thread::Builder::new()
            .name("gemini-live-voices".into())
            .spawn(move || {
                let res = crate::gemini_live::fetch_extended_voices(cloud_enabled, None);
                core.emit(UiEvent::GeminiLiveVoicesLoaded(res));
            })
            .is_err()
        {
            self.settings_ui.gemini_live_voices_loading = false;
            self.settings_ui.gemini_live_voices_error =
                Some("Could not start Gemini voice refresh thread.".into());
        }
    }

    fn commit_zonos_url(&mut self, raw: String) -> bool {
        self.settings_ui.zonos_url_input = raw.clone();
        match crate::tts::validate_optional_zonos_url(&raw) {
            Ok(clean) => {
                self.settings_ui.zonos_url_error = None;
                if self.settings.assistant_zonos_url != clean {
                    let switched_to_custom =
                        self.settings.assistant_zonos_url.is_empty() && !clean.is_empty();
                    self.settings.assistant_zonos_url = clean;
                    self.settings_ui.zonos_status = None;
                    self.core.stop_tts();
                    if switched_to_custom && !self.preview() {
                        zonos::supervisor().request_unload();
                    }
                }
                true
            }
            Err(err) => {
                self.settings_ui.zonos_url_error = Some(err);
                false
            }
        }
    }

    fn refresh_zonos_status_async(&mut self) {
        let custom_url = self.settings.assistant_zonos_url.trim().to_owned();
        if !self.preview() {
            self.settings_ui.zonos_local_voices = zonos::list_local_zonos_voices(
                &zonos::models_dir(),
                zonos::voices_dir_override().as_deref(),
            );
        }
        if custom_url.is_empty() {
            zonos::supervisor().invalidate_asset_cache();
            self.settings_ui.zonos_supervisor_status = zonos::supervisor().status();
            self.settings_ui.zonos_status = None;
            self.settings_ui.zonos_checking = false;
            return;
        }
        if self.preview() || self.settings_ui.zonos_checking {
            return;
        }
        self.settings_ui.zonos_checking = true;
        let core = self.core.clone();
        let req_url = custom_url.clone();
        if std::thread::Builder::new()
            .name("zonos-probe".into())
            .spawn(move || {
                let status = crate::tts::probe_zonos_server(&req_url, None);
                core.emit(UiEvent::ZonosStatusLoaded {
                    url: req_url,
                    status,
                });
            })
            .is_err()
        {
            self.settings_ui.zonos_checking = false;
            self.settings_ui.zonos_status = Some(crate::tts::ZonosStatus {
                reachable: false,
                detail: "Could not start Zonos status check thread.".into(),
                ..Default::default()
            });
        }
    }

    fn send_text_to_transforms(
        &mut self,
        text: String,
        replace_reason: &str,
        toast_msg: &'static str,
    ) {
        let trimmed = text.trim().to_owned();
        if self.settings.dictation_only || trimmed.is_empty() {
            return;
        }
        if !self.transforms_ui.input_text.trim().is_empty() {
            self.retained.push((
                self.transforms_ui.input_text.clone(),
                replace_reason.to_owned(),
            ));
        }
        self.transforms_ui.editor.replace_draft();
        self.transforms_ui.input_text = trimmed;
        self.switch_page(Page::Transforms);
        self.toast(toast_msg);
    }

    fn send_text_to_lab(
        &mut self,
        text: String,
        success_toast: &'static str,
        read_only_msg: &'static str,
        save_err_msg: &'static str,
        archive_err_msg: &'static str,
    ) -> bool {
        let trimmed = text.trim().to_owned();
        if trimmed.is_empty() {
            return false;
        }
        if self.workspace.is_read_only() {
            self.workspace.retain(&trimmed, read_only_msg);
            self.lab_ui.show_recovery = true;
            self.sync_lab_ui();
            self.switch_page(Page::Lab);
            self.toast("Prompt Lab is read-only · saved to Recovery");
            return false;
        }
        self.cancel_active_lab_job();
        self.flush_lab_edits();
        if self.lab_draft_save_error.is_some() {
            self.workspace.retain(&trimmed, save_err_msg);
            self.lab_ui.show_recovery = true;
            self.sync_lab_ui();
            self.switch_page(Page::Lab);
            self.toast("Could not save current draft · saved to Recovery");
            return false;
        }
        if !self.lab_ui.draft.trim().is_empty()
            && self.workspace.call("new_draft", &[]) != Some(json!(true))
        {
            self.workspace.retain(&trimmed, archive_err_msg);
            self.lab_ui.show_recovery = true;
            self.sync_lab_ui();
            self.switch_page(Page::Lab);
            self.toast("Could not archive current draft · saved to Recovery");
            return false;
        }
        self.draft_change_stamp = self.draft_change_stamp.wrapping_add(1);
        self.lab_app_context = None;
        self.clear_lab_unsaved_guards();
        self.lab_ui.draft = trimmed.clone();
        self.lab_ui.gaps_signature.clear();
        self.lab_ui.custom_annotations.clear();
        self.lab_ui.annotation_draft.clear();
        self.lab_ui.expanded_annotations.clear();
        self.lab_ui.floating_annotation = None;
        self.lab_ui.draft_selection = None;
        let _ = self.save_lab_text(&trimmed);
        self.sync_lab_ui();
        self.switch_page(Page::Lab);
        self.toast(success_toast);
        true
    }

    fn push_storage_warning(&mut self, msg: String) {
        if !self.storage_warnings.contains(&msg) {
            self.storage_warnings.push(msg.clone());
            self.toast(msg);
        }
    }

    fn vocab_suggestions_cached(&mut self) -> &[String] {
        if self.cached_vocab_suggestions.is_none() {
            let fetch_limit = 8usize.saturating_add(self.dictionary.entries.len().min(32));
            let mut suggestions = storage::suggest_vocab(
                &self.history,
                &self.settings.vocab,
                &self.settings.vocab_dismissed,
                fetch_limit,
            );
            if !self.dictionary.entries.is_empty() {
                suggestions.retain(|term| {
                    let needle = term.trim().to_lowercase();
                    !self.dictionary.entries.iter().any(|e| {
                        let right = e.right.trim();
                        right.to_lowercase() == needle
                            || (right.contains([',', ';'])
                                && right
                                    .split([',', ';'])
                                    .any(|seg| seg.trim().to_lowercase() == needle))
                            || (!e.wrong.trim().is_empty()
                                && e.wrong.trim().to_lowercase() == needle)
                    })
                });
            }
            suggestions.truncate(8);
            self.cached_vocab_suggestions = Some(suggestions);
        }
        self.cached_vocab_suggestions.as_deref().unwrap_or(&[])
    }

    fn history_stats_cached(&mut self) -> &HistoryStatsView {
        let today = current_date_key();
        let needs_refresh = self
            .cached_history_stats
            .as_ref()
            .is_none_or(|(d, _)| *d != today);
        if needs_refresh {
            let stats = self.build_history_stats();
            self.cached_history_stats = Some((today, stats));
        }
        &self.cached_history_stats.as_ref().unwrap().1
    }

    fn apply_model_install_completion(&mut self, install: &serde_json::Value) {
        let run_id = install["run_id"].as_u64().unwrap_or(0);
        if install["done"].as_bool() != Some(true) || run_id == 0 || run_id == self.last_cleanup_install_run_id {
            return;
        }
        self.last_cleanup_install_run_id = run_id;
        self.cached_disk_models = None;
        self.cached_model_status = None;
        self.insights_dirty = true;
        match install["kind"].as_str() {
            Some("cleanup") => self.refresh_local_models_async(),
            Some("local_llm") => {
                self.refresh_local_llm_installed();
                self.cached_diagnostics_summary = None;
                if let Some(id) = install["id"].as_str() {
                    if self.preview() && local_llm::find_catalog_entry(id).is_some() {
                        self.installed_local_llm_ids.insert(id.to_owned());
                    }
                    if self.installed_local_llm_ids.contains(id) {
                        // Auto may stop using Ollama even when the saved Built-in selection is unchanged.
                        if self.settings.local_ai_backend != storage::LocalAiBackend::Ollama {
                            self.cancel_tone_comparison();
                        }
                        if !self.installed_local_llm_ids.contains(&self.settings.local_ai_model_id) {
                            self.settings.local_ai_model_id = id.to_owned();
                            self.persist();
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn model_status_cached(&mut self) -> &ModelStatusSnapshot {
        let install_active = self.installer.is_active();
        if !install_active {
            self.apply_model_install_completion(&self.installer.status());
        }
        let benchmark_active = self.benchmarker.is_active();
        let any_busy = install_active || benchmark_active;
        let speech_dir = if self.preview() {
            String::new()
        } else {
            models::speech_models_dir().to_string_lossy().into_owned()
        };
        let disk_stale = self.cached_disk_models.as_ref().is_none_or(|c| {
            c.speech_dir != speech_dir || (c.was_busy && !any_busy)
        });
        if disk_stale {
            if self.cached_disk_models.as_ref().is_some_and(|c| c.was_busy && !any_busy) {
                self.refresh_local_llm_installed();
            }
            let installed_whisper_ids = if self.preview() {
                HashSet::new()
            } else {
                models::installed_managed_whisper_models(&models::speech_models_dir())
                    .into_iter()
                    .map(|e| e.id.to_owned())
                    .collect()
            };
            let model_storage = models::measure_local_model_storage(&self.settings, self.preview());
            if self
                .cached_disk_models
                .as_ref()
                .is_none_or(|prev| prev.model_storage != model_storage)
            {
                self.insights_dirty = true;
            }
            self.cached_disk_models = Some(CachedDiskModels {
                speech_dir,
                installed_whisper_ids,
                parakeet_installed: self.preview() || models::parakeet_installed(&self.settings),
                saved_benchmarks: models::load_benchmarks(self.preview()),
                model_storage,
                was_busy: any_busy,
            });
            self.cached_model_status = None;
        } else if let Some(disk) = self.cached_disk_models.as_mut() {
            disk.was_busy = any_busy;
        }

        let active_id = models::active_speech_id(&self.settings);
        let needs_rebuild = any_busy
            || self.cached_model_status.as_ref().is_none_or(|s| {
                s.active_speech_id != active_id
                    || s.install_active != install_active
                    || s.benchmark_active != benchmark_active
            });
        if needs_rebuild {
            let disk = self.cached_disk_models.as_ref().unwrap();
            self.cached_model_status = Some(self.build_model_status(disk, active_id));
        }
        self.cached_model_status.as_ref().unwrap()
    }

    fn build_diagnostic_context(&self, include_disk_logs: bool) -> crate::diagnostics::DiagnosticContext {
        let engine_lbl = self.core.shared.lock().unwrap().engine_label();
        let formatting_lbl = if !self.settings.cleanup {
            "Off".into()
        } else if let Some(entry) =
            local_llm::active_builtin_model_entry(&self.settings, &self.installed_local_llm_ids)
        {
            format!("{} (Built-in AI)", entry.id)
        } else if matches!(
            self.settings.local_ai_backend,
            storage::LocalAiBackend::BuiltIn
        ) {
            "Built-in AI (not installed)".into()
        } else {
            format!("{} (Ollama)", self.settings.local_model)
        };
        let data_lbl = self.cached_data_dir_label.clone();
        let lab_line = self.lab_metrics.back().map(|last| {
            format!(
                "Prompt Lab: {} runs (last: {} via {}/{}, {}ms, {}, {})",
                self.lab_metrics.len(),
                last.stage,
                last.provider,
                last.model,
                last.latency_ms,
                last.outcome,
                last.status
            )
        });
        let (recent_events, latest_crash) = if include_disk_logs && !self.preview() {
            let dir = storage::data_dir();
            (
                crate::diagnostics::read_recent_events(&dir),
                crate::diagnostics::read_latest_crash(&dir),
            )
        } else {
            (Vec::new(), None)
        };
        crate::diagnostics::DiagnosticContext {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            os_label: crate::diagnostics::windows_os_label().to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
            speech_engine: engine_lbl,
            formatting_mode: formatting_lbl,
            theme_label: self.settings.theme.label().to_owned(),
            layout_label: self.settings.layout.label().to_owned(),
            data_dir_redacted: data_lbl,
            last_lab_summary: lab_line,
            recent_events,
            latest_crash,
        }
    }

    fn diagnostics_summary_cached(&mut self) -> &str {
        if self.cached_diagnostics_summary.is_none() {
            let summary = crate::diagnostics::format_compact_summary(&self.build_diagnostic_context(false));
            self.cached_diagnostics_summary = Some(summary);
        }
        self.cached_diagnostics_summary.as_deref().unwrap_or("")
    }

    fn refresh_diagnostics_disk_status(&mut self) {
        if !self.diagnostics_disk_dirty {
            return;
        }
        self.diagnostics_disk_dirty = false;
        if self.preview() {
            self.settings_ui.has_recent_crash = false;
            self.settings_ui.recent_error_count = 0;
            return;
        }
        let dir = storage::data_dir();
        self.settings_ui.has_recent_crash = crate::diagnostics::read_latest_crash(&dir).is_some();
        self.settings_ui.recent_error_count = crate::diagnostics::read_recent_events(&dir).len();
    }

    fn copy_diagnostics_report(&mut self, report: String) -> Result<(), &'static str> {
        if self.preview() {
            return Ok(());
        }
        if winput::clipboard_recovery_pending() {
            return Err("Resolve clipboard recovery before copying diagnostics.");
        }
        if arboard::Clipboard::new()
            .and_then(|mut c| c.set_text(report))
            .is_ok()
        {
            self.core.cue(audio::Cue::Copied);
            Ok(())
        } else {
            Err("Could not reach the clipboard.")
        }
    }

    fn handle_dropped_audio_files(&mut self, dropped_paths: Vec<PathBuf>, actions: &mut Vec<UiAction>) {
        let audio: Vec<PathBuf> = dropped_paths
            .into_iter()
            .filter(|p| file_import::is_supported_audio_path(p))
            .collect();
        if let Some(first) = audio.first().cloned() {
            if audio.len() > 1 {
                let name = first
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "audio file".into());
                self.toast(format!(
                    "Transcribing {name} — 1 file at a time ({} skipped).",
                    audio.len() - 1
                ));
            }
            actions.push(UiAction::ImportAudioFile(first));
        } else {
            self.toast(format!(
                "Drop a supported audio file ({}).",
                file_import::supported_extensions_display()
            ));
        }
    }

    fn sync_meetings_ui(&mut self) {
        if self.preview() {
            return;
        }
        let prev_ver = self.last_meeting_notes_ver;
        sync_meeting_ui_from_core(
            &mut self.meeting_ui,
            &mut self.last_meeting_notes_ver,
            &self.core,
        );
        if self.last_meeting_notes_ver != prev_ver {
            self.insights_dirty = true;
        }
    }

    fn build_history_stats(&self) -> HistoryStatsView {
        crate::dashboard_state::stats(&self.history)
    }

    fn build_model_status(&self, disk: &CachedDiskModels, active_speech_id: String) -> ModelStatusSnapshot {
        let inst = self.installer.status();
        let bench = self.benchmarker.status();
        ModelStatusSnapshot {
            active_speech_id,
            parakeet_installed: disk.parakeet_installed,
            installed_whisper_ids: disk.installed_whisper_ids.clone(),
            install_active: self.installer.is_active(),
            install_kind: inst["kind"].as_str().unwrap_or("").to_owned(),
            install_target_id: inst["id"].as_str().unwrap_or("").to_owned(),
            install_stage: inst["status"].as_str().unwrap_or("").to_owned(),
            install_progress: inst["percent"]
                .as_f64()
                .map(|p| (p / 100.0) as f32)
                .unwrap_or(0.0)
                .clamp(0.0, 1.0),
            install_error: inst["error"].as_str().filter(|s| !s.is_empty()).map(str::to_owned),
            benchmark_active: self.benchmarker.is_active(),
            benchmark_target_kind: bench["target_kind"].as_str().unwrap_or("").to_owned(),
            benchmark_target_id: bench["target_id"].as_str().unwrap_or("").to_owned(),
            benchmark_stage: bench["status"].as_str().unwrap_or("").to_owned(),
            benchmark_progress: bench["percent"]
                .as_f64()
                .map(|p| (p / 100.0) as f32)
                .unwrap_or(0.0)
                .clamp(0.0, 1.0),
            benchmark_error: bench["error"].as_str().filter(|s| !s.is_empty()).map(str::to_owned),
            saved_benchmarks: disk.saved_benchmarks.clone(),
        }
    }

    fn start_mic_quiz_monitor(&mut self) {
        self.mic_quiz_monitor = None;
        if self.preview() || cfg!(test) {
            return;
        }
        match audio::MicLevelMonitor::start(&self.mic_quiz.selected_mic) {
            Ok(mon) => {
                self.mic_quiz.error = None;
                self.mic_quiz_monitor = Some(mon);
            }
            Err(err) => {
                self.mic_quiz.sampling = false;
                self.mic_quiz.error = Some(err);
            }
        }
    }

    fn stop_mic_quiz_monitor(&mut self) {
        self.mic_quiz_monitor = None;
    }

    fn cancel_hotkey_modal(&mut self) {
        self.hotkey_lease = None;
        *self.core.controller_capture.lock().unwrap() = None;
        self.core.capture_paused.store(false, Ordering::Relaxed);
        self.hotkey_modal.open = false;
        self.hotkey_modal.controller_mode = false;
        self.hotkey_modal.listening = false;
    }

    fn start_benchmark_target(&mut self, target: models::BenchmarkTarget) {
        if self.core.engine_loading() || matches!(self.snap.engine, EngineState::Loading) {
            self.toast("Wait for the speech model to finish loading before running a benchmark.");
        } else if self.core.phase() != Phase::Idle
            || self.workspace.busy()
            || self.core.meeting_active()
            || self.core.file_import_active()
            || self.installer.is_active()
        {
            self.toast("Finish active dictation, meeting, audio import, model install, or Prompt Lab work first.");
        } else {
            let res = self.benchmarker.start_target(self.settings.clone(), target, self.preview());
            self.invalidate_model_cache();
            if res["ok"].as_bool() == Some(true) {
                self.core
                    .benchmark_active
                    .store(self.benchmarker.is_active(), Ordering::Relaxed);
            } else {
                self.toast(res["message"].as_str().unwrap_or("Could not start benchmark"));
            }
        }
    }

    fn run_workspace_stage(
        &mut self,
        request: crate::workspace::LocalRequest,
        settings: Settings,
        checking: bool,
        is_step_two: bool,
    ) -> bool {
        let (provider, model) = cleanup::resolved_prompt_route(&settings, checking);
        let id = request.id;
        let skip_preview_request = self.preview();
        #[cfg(test)]
        let skip_preview_request = skip_preview_request && self.lab_test_dispatches.is_none();
        if skip_preview_request {
            self.workspace.finish_local(
                id,
                Err("Sample mode skips AI model requests.".into()),
                "",
            );
            self.lab_ui.busy_label.clear();
            self.lab_ui.stream_chars = 0;
            self.sync_lab_ui();
            return false;
        }
        let core = self.core.clone();
        let draft_stamp = self.draft_change_stamp;
        self.lab_ui.busy_label = match request.stage {
            StageKind::Assess if is_step_two => {
                format!("Step 2/2 · Scoring readiness with {model}…")
            }
            StageKind::Assess => format!("Scoring readiness with {model}…"),
            StageKind::Refine => format!("Step 1/2 · Refining with {model}…"),
            StageKind::Engineer => format!("Step 1/2 · Engineering with {model}…"),
            StageKind::Rebuild => format!("Step 1/2 · Rewriting with {model}…"),
            #[allow(unreachable_patterns)]
            _ => format!("Writing with {model}…"),
        };
        self.lab_ui.stream_chars = 0;
        self.lab_ui.error = None;
        let cancel = Arc::new(AtomicBool::new(false));
        let stream_chars = Arc::new(AtomicUsize::new(0));
        self.active_lab_job = Some(ActiveLabJob {
            id,
            stage: request.stage,
            provider,
            model: model.clone(),
            started_at: Instant::now(),
            cancel: cancel.clone(),
            stream_chars: stream_chars.clone(),
            json_output: request.json_output,
        });
        #[cfg(test)]
        if let Some(dispatches) = self.lab_test_dispatches.as_mut() {
            dispatches.push((provider, request.stage, settings.cloud_enabled));
            return true;
        }
        let started = std::thread::Builder::new().name("prompt-lab".into()).spawn(move || {
            let mut last_repaint = Instant::now();
            let mut on_chunk = |chunk: &str| {
                if !cancel.load(Ordering::Acquire) {
                    stream_chars.fetch_add(chunk.chars().count(), Ordering::Relaxed);
                    if last_repaint.elapsed() >= Duration::from_millis(120) {
                        last_repaint = Instant::now();
                        core.repaint();
                    }
                }
            };
            let result = cleanup::run_prompt_stage_cancelable(
                provider,
                &model,
                &settings,
                &request.system,
                &request.user_prompt,
                request.json_output,
                || {
                    let allowed = core.settings.lock().unwrap().cloud_enabled;
                    if allowed {
                        if let Err(err) = storage::record_api_attempt() {
                            crate::diagnostics::error(&format!(
                                "Could not record cloud API attempt count ({:?}).",
                                err.kind()
                            ));
                        }
                    }
                    allowed
                },
                Some(&cancel),
                (!request.json_output).then_some(&mut on_chunk as &mut dyn FnMut(&str)),
            );
            core.emit(UiEvent::LocalSuggestion {
                id,
                result,
                model,
                draft_stamp,
            });
        });
        if started.is_err() {
            if let Some(job) = self.active_lab_job.take() {
                self.record_lab_metric(&job, "error", "spawn_failed");
            }
            self.workspace.finish_local(id, Err("Draftr could not start the request. Try again.".into()), "");
            self.lab_ui.busy_label.clear();
            self.lab_ui.stream_chars = 0;
            self.lab_ui.error = Some("Could not start Prompt Lab worker.".into());
            return false;
        }
        true
    }

    fn lab_stage_blocked_error(&self) -> Option<String> {
        if self.core.phase() != Phase::Idle {
            return Some("Finish the active recording first.".into());
        }
        if self.workspace.is_read_only() {
            return Some("Prompt Lab is read-only until draft recovery is resolved.".into());
        }
        if let Some(err) = self.lab_draft_save_error.as_ref() {
            return Some(err.clone());
        }
        None
    }

    fn trigger_lab_stage(&mut self, name: &str, args: &[Value]) {
        self.flush_all_debounced();
        if let Some(err) = self.lab_stage_blocked_error() {
            self.lab_ui.error = Some(err);
            return;
        }
        let settings = self.settings.clone();
        let checking = name == "feedback";
        let (_, model) = cleanup::resolved_prompt_route(&settings, checking);
        let draft_text = args
            .get(1)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| self.lab_ui.draft.clone());
        let project_ctx = match self.build_lab_project_context_input(&draft_text, &[], "", &settings, checking) {
            Ok(ctx) => ctx,
            Err(msg) => {
                self.lab_ui.error = Some(msg);
                return;
            }
        };
        let Some(request) = self.workspace.begin_local_with_project_context(
            name,
            args,
            &model,
            settings.prompt_target,
            &settings.vocab,
            self.lab_app_context.as_deref(),
            project_ctx.as_ref(),
        ) else {
            self.lab_ui.error = Some(
                self.lab_stage_blocked_error()
                    .unwrap_or_else(|| "Draft is empty or a Prompt Lab request is already running.".into()),
            );
            return;
        };
        if name == "rebuild" {
            self.lab_ui.floating_annotation = None;
            self.lab_ui.draft_selection = None;
        }
        if name != "feedback" {
            self.lab_ui.status_note.clear();
            self.lab_ui.status_kind.clear();
            self.lab_ui.status_retained = false;
        }
        self.run_workspace_stage(request, settings, checking, false);
    }

    fn apply_capture_exclusion(&mut self) {
        let preview = self.preview();
        let effective = effective_capture_exclusion(self.settings.exclude_from_capture, preview);
        self.lantern.set_demo_mode(preview);
        self.lantern
            .set_exclude_from_capture(self.settings.exclude_from_capture);
        if self.capture_excluded_applied != Some(effective) {
            if !preview && self.hwnd != 0 {
                let _ = winput::set_window_exclude_from_capture(self.hwnd, effective);
            }
            self.capture_excluded_applied = Some(effective);
        }
    }

    fn mutate_dictionary_at<R>(
        &mut self,
        disk_path: Option<&std::path::Path>,
        f: impl FnOnce(&mut DictionaryStore) -> Result<R, String>,
    ) -> Result<R, String> {
        if self.preview() && disk_path.is_none() {
            return f(&mut self.dictionary);
        }
        let outcome: Result<(DictionaryStore, R), (bool, String)> = (|| {
            let _io = self.core.dictionary_io.lock().unwrap_or_else(|e| e.into_inner());
            let _write_lock = if disk_path.is_none() {
                Some(storage::DataWriteLock::acquire().map_err(|e| (true, e))?)
            } else {
                None
            };
            let mut store = match disk_path {
                Some(path) => crate::dictionary::load_from_strict(path).map_err(|e| (true, e))?,
                None => crate::dictionary::load_from_strict(&crate::dictionary::dictionary_path())
                    .map_err(|e| (true, e))?,
            };
            let res = f(&mut store).map_err(|e| (false, e))?;
            match disk_path {
                Some(path) => crate::dictionary::save_to(path, &store),
                None => crate::dictionary::save(&store),
            }
            .map_err(|e| (true, format!("Could not save dictionary: {e}")))?;
            Ok((store, res))
        })();
        match outcome {
            Ok((store, res)) => {
                self.dictionary = store;
                Ok(res)
            }
            Err((is_storage_err, msg)) => {
                if is_storage_err {
                    self.push_storage_warning(msg.clone());
                }
                Err(msg)
            }
        }
    }

    fn try_mutate_dictionary<R>(
        &mut self,
        f: impl FnOnce(&mut DictionaryStore) -> Result<R, String>,
    ) -> Result<R, String> {
        self.mutate_dictionary_at(None, f)
    }

    fn sync_vocab_from_dictionary(&mut self, mark_voice_profile_dirty: bool) {
        self.settings.vocab = self
            .dictionary
            .to_vocab_csv_clamped(crate::settings_bridge::MAX_VOCAB);
        self.invalidate_vocab_cache();
        self.insights_dirty = true;
        if mark_voice_profile_dirty {
            self.voice_profile_dirty = true;
        }
        self.persist();
    }

    fn refresh_insights_cache(&mut self) {
        let today = current_date_key();
        let date_changed = self.insights_computed_date.as_deref() != Some(today.as_str());
        if !self.insights_dirty && !date_changed {
            return;
        }
        let dict_hits: u64 = self.dictionary.entries.iter().map(|e| u64::from(e.hits)).sum();
        let fixes_override = insights::FixesOverride {
            per_entry: Vec::new(),
            total_dictionary_hits: dict_hits,
        };
        let model_storage = self
            .cached_disk_models
            .as_ref()
            .map(|d| d.model_storage.clone())
            .unwrap_or_else(|| models::measure_local_model_storage(&self.settings, self.preview()));
        let window_days = (self.insights_ui.range_days > 0).then_some(self.insights_ui.range_days);
        self.insights_report = insights::compute_insights_now_with_options(
            &self.history,
            &self.meeting_ui.notes,
            Some(&fixes_override),
            insights::InsightsComputeOptions {
                category_filter: self.insights_ui.category_filter,
                window_days,
                dictionary: &self.dictionary.entries,
                snippets: &self.settings.snippets,
                dismissed_vocab: &self.settings.vocab_dismissed,
                known_vocab: &self.settings.vocab,
                suggestions: &self.dictionary.suggestions,
                model_storage,
                include_vocabulary: false,
            },
        );
        if self.voice_profile_dirty || date_changed {
            let dict_pairs: Vec<(String, String, u32)> = self
                .dictionary
                .entries
                .iter()
                .filter(|e| !e.wrong.trim().is_empty() && e.hits > 0)
                .map(|e| (e.wrong.clone(), e.right.clone(), e.hits))
                .collect();
            self.voice_profile = voice_profile::compute_voice_profile(&self.history, &dict_pairs);
            self.voice_profile_dirty = false;
        }
        if self.insights_report.triage_total_count == 0 {
            self.insights_ui.vocab_session_reviewed = 0;
        }
        self.insights_dirty = false;
        self.insights_computed_date = Some(today);
    }

    fn refresh_unified_tasks(&mut self) {
        self.unified_tasks = tasks::aggregate_tasks(
            &self.tasks_store,
            &self.scratchpad.notes,
            &self.meeting_ui.notes,
        );
    }

    fn refresh_local_llm_installed(&mut self) {
        self.local_llm_status = local_llm::supervisor().status();
        if !self.preview() {
            let next: HashSet<String> = local_llm::LOCAL_LLM_CATALOG
                .iter()
                .filter(|e| local_llm::is_installed(e.id))
                .map(|e| e.id.to_owned())
                .collect();
            if next != self.installed_local_llm_ids {
                self.installed_local_llm_ids = next;
                self.invalidate_model_cache();
            }
        }
    }

    fn sync_selected_scratchpad_editor(&mut self) {
        let selected = self.scratchpad_ui.selected_note_id.and_then(|id| self.scratchpad.get(id));
        if self.scratchpad_transform.as_ref().is_some_and(|pending| {
            selected.is_none_or(|note| note.id != pending.note_id)
        }) {
            self.scratchpad_transform = None;
        }
        if let Some(note) = selected {
            self.scratchpad_ui.editor_title = note.title.clone();
            self.scratchpad_ui.editor_body = note.body.clone();
            self.scratchpad_ui.dirty = false;
            return;
        }
        self.scratchpad_ui.selected_note_id = self.scratchpad.notes.first().map(|n| n.id);
        if let Some(note) = self.scratchpad.notes.first() {
            self.scratchpad_ui.editor_title = note.title.clone();
            self.scratchpad_ui.editor_body = note.body.clone();
        } else {
            self.scratchpad_ui.editor_title.clear();
            self.scratchpad_ui.editor_body.clear();
        }
        self.scratchpad_ui.dirty = false;
    }

    fn apply_tour_nav(&mut self, nav: TourNavigation) {
        if let Some(sec) = nav.settings_section {
            self.settings_ui.section = sec;
            self.settings_ui.filter.clear();
        }
        if let Some(pg) = nav.page {
            self.switch_page(pg);
        }
        if let Some(target) = nav.reveal_target {
            self.tour_registry.request_reveal(target);
        }
    }

    fn handle_deeplink_target(&mut self, target: DeepLinkTarget) {
        let clamp_toast = |app: &mut Self| {
            app.switch_page(Page::Dictate);
            app.toast("Switch to Full Workspace to open that view.");
        };
        match target {
            DeepLinkTarget::Page(name) => {
                let page_key = name.trim().to_ascii_lowercase();
                if page_key == "snippets" {
                    self.dictionary_ui.tab = ui::DictionaryTab::Snippets;
                } else if matches!(page_key.as_str(), "dictionary" | "dict") {
                    self.dictionary_ui.tab = ui::DictionaryTab::Dictionary;
                }
                if let Some((page, tab)) = Page::from_key_with_tab(&name) {
                    if self.settings.dictation_only && !page.is_allowed_in_dictation_only() {
                        clamp_toast(self);
                    } else {
                        if let Some(t) = tab {
                            self.insights_ui.tab = t;
                        }
                        self.switch_page(page);
                    }
                }
            }
            DeepLinkTarget::Settings(section) => {
                if section.trim().eq_ignore_ascii_case("snippets") {
                    self.dictionary_ui.tab = ui::DictionaryTab::Snippets;
                    self.switch_page(Page::Dictionary);
                    return;
                }
                if let Some(sec) = SettingsSection::from_key(&section) {
                    if self.settings.dictation_only && !SettingsSection::DICTATION_ONLY.contains(&sec) {
                        self.settings_ui.section = SettingsSection::General;
                        self.settings_ui.filter.clear();
                        self.switch_page(Page::Settings);
                        self.toast("Switch to Full Workspace to open that view.");
                        return;
                    }
                    self.settings_ui.section = sec;
                    self.settings_ui.filter.clear();
                }
                self.switch_page(Page::Settings);
            }
            DeepLinkTarget::Meeting(id_str) => {
                if self.settings.dictation_only {
                    clamp_toast(self);
                    return;
                }
                self.meeting_ui.filter.clear();
                if let Ok(id) = id_str.parse::<u64>() {
                    self.meeting_ui.selected_meeting_id = Some(id);
                    self.meeting_ui.expanded_transcripts.insert(id.to_string());
                } else {
                    self.meeting_ui.filter = id_str;
                }
                self.switch_page(Page::Meetings);
            }
            DeepLinkTarget::Note(id_str) => {
                if self.settings.dictation_only {
                    clamp_toast(self);
                    return;
                }
                if let Ok(id) = id_str.parse::<u64>() {
                    if self.scratchpad.get(id).is_some() {
                        self.scratchpad_ui.selected_note_id = Some(id);
                        self.sync_selected_scratchpad_editor();
                    }
                }
                self.switch_page(Page::Scratchpad);
            }
            DeepLinkTarget::TourStart => {
                if self.settings.dictation_only {
                    clamp_toast(self);
                    return;
                }
                let nav = self.tour_state.start_guided();
                self.apply_tour_nav(nav);
            }
            DeepLinkTarget::TourMicQuiz => {
                self.mic_quiz.open_with_mic(self.settings.microphone.clone());
                self.switch_page(Page::Dictate);
            }
            DeepLinkTarget::TourSpotlight(target_id) => {
                if self.settings.dictation_only {
                    clamp_toast(self);
                    return;
                }
                let nav = self.tour_state.spotlight_target(&target_id);
                self.apply_tour_nav(nav);
            }
            DeepLinkTarget::DictateStart => {
                self.core
                    .send(Cmd::Start { target: winput::capture_target(), hands_free: true });
            }
            DeepLinkTarget::DictateStop => {
                self.core.send(Cmd::Finish);
            }
        }
    }

    fn reload_external_stores(&mut self) {
        if self.preview() {
            return;
        }
        self.reload_external_stores_in(&storage::data_dir(), true);
    }

    fn reload_external_stores_in(&mut self, dir: &std::path::Path, reload_other_live_stores: bool) {
        let reloaded: Result<(DictionaryStore, Settings), String> = (|| {
            let _io = self.core.dictionary_io.lock().unwrap_or_else(|e| e.into_inner());
            let _write_lock = storage::DataWriteLock::acquire()?;
            let dict_path = dir.join("dictionary.json");
            let settings_path = dir.join("settings.json");
            let mut d = crate::dictionary::load_from_strict(&dict_path)?;
            let mut ext_settings = storage::load_settings_from_strict(&settings_path)?;
            if !d.migrated_vocab {
                let vocab_src = if !ext_settings.vocab.trim().is_empty() {
                    ext_settings.vocab.as_str()
                } else {
                    self.settings.vocab.as_str()
                };
                if !vocab_src.trim().is_empty()
                    && crate::dictionary::migrate_from_vocab_csv(&mut d, vocab_src) > 0
                {
                    crate::dictionary::save_to(&dict_path, &d)
                        .map_err(|e| format!("Could not save dictionary: {e}"))?;
                    ext_settings.vocab = d.to_vocab_csv_clamped(crate::storage::MAX_VOCAB_BYTES);
                }
            }
            Ok((d, ext_settings))
        })();

        let (dict, ext_settings) = match reloaded {
            Ok(pair) => pair,
            Err(msg) => {
                self.push_storage_warning(msg);
                return;
            }
        };

        self.dictionary = dict;
        self.settings.snippets = ext_settings.snippets.clone();
        self.settings.vocab = ext_settings.vocab.clone();
        self.settings.checklist_completed = ext_settings.checklist_completed.clone();

        self.saved.snippets = ext_settings.snippets.clone();
        self.saved.vocab = ext_settings.vocab.clone();
        self.saved.checklist_completed = ext_settings.checklist_completed.clone();

        {
            let mut core_settings = self.core.settings.lock().unwrap();
            core_settings.snippets = ext_settings.snippets;
            core_settings.vocab = ext_settings.vocab;
            core_settings.checklist_completed = ext_settings.checklist_completed;
        }

        self.checklist = SetupChecklist::from_settings(&self.settings);
        self.invalidate_vocab_cache();
        self.dictionary_ui.last_removed = None;
        self.insights_ui.vocab_undo = None;
        self.insights_ui.vocab_session_reviewed = 0;
        self.insights_dirty = true;

        if reload_other_live_stores {
            self.folders = scratchpad::load_folders();
            self.scratchpad = scratchpad::load_scratchpad();
            if !self.scratchpad_ui.dirty {
                self.sync_selected_scratchpad_editor();
            }
            self.tasks_store = tasks::load_tasks();
            self.transforms = transforms::load_transforms();
            self.style_profile = style_profile::load_style_profile();
            self.voice_profile_cache = voice_profile::load_cache();
            self.meeting_templates = meeting_qa::all_templates();
            self.meeting_skills = meeting_qa::all_skills();
            self.meeting_ui.notes = crate::meeting::load_meetings();
            self.history = storage::load_history();
            self.invalidate_history_cache();
            self.refresh_unified_tasks();
            self.refresh_insights_cache();
        }
    }

    fn open_writing_preferences(&mut self) {
        if self.settings.dictation_only {
            return;
        }
        if self.page != Page::Settings || self.settings_ui.section != SettingsSection::VoiceAi {
            self.cancel_tone_comparison();
        }
        self.settings_ui.filter.clear();
        self.settings_ui.section = SettingsSection::VoiceAi;
        self.switch_page(Page::Settings);
        self.tour_registry.request_reveal("settings.writing_preferences");
    }

    fn open_style_category(&mut self, category: style_profile::StyleCategory) {
        if self.settings.dictation_only {
            return;
        }
        if self.settings_ui.style_ui.select_category(category) {
            self.cancel_tone_comparison();
        }
        self.open_writing_preferences();
    }

    fn switch_page(&mut self, next: Page) {
        if self.settings.dictation_only && !Page::DICTATION_ONLY.contains(&next) {
            return;
        }
        if next == Page::Style {
            self.open_writing_preferences();
            return;
        }
        if next.is_writing_tool() {
            self.last_writing_page = next;
        }
        self.desk_more_open = false;
        self.compact_more_open = false;
        if self.page != next {
            if self.page == Page::Insights {
                self.insights_ui.vocab_session_reviewed = 0;
            }
            self.scratchpad_transform = None;
            self.settings_ui.voice_modal = 0;
            self.settings_ui.screen_assistant_open = false;
            self.settings_ui.compact_nav_open = false;
            self.settings_ui.style_ui.exception_error = None;
            self.settings_ui.style_ui.exception_app_input.clear();
            self.history_ui.confirm_clear = false;
            if next != Page::Insights {
                self.history_ui.clear_drill();
            }
            self.flush_all_debounced();
            if self.page == Page::Lab {
                self.lab_ui.floating_annotation = None;
                self.lab_ui.draft_selection = None;
            }
            if self.page == Page::Settings {
                if self.tone_comparison_visible()
                    || self.settings_ui.style_ui.tone_comparison.running
                {
                    self.cancel_tone_comparison();
                }
                if self.settings_ui.voice_preview_active.is_some() {
                    self.core.stop_tts();
                    self.settings_ui.voice_preview_active = None;
                    self.settings_ui.voice_preview_loading = false;
                }
                self.settings_ui.voice_preview_error = None;
            }
            if matches!(next, Page::Lab | Page::Settings) {
                self.refresh_api_keys();
            }
            if next == Page::Settings {
                self.invalidate_model_cache();
                self.refresh_local_llm_installed();
                let voice_ai_open = self.settings_ui.section == SettingsSection::VoiceAi;
                if !self.preview() && voice_ai_open {
                    self.refresh_local_models_async();
                }
                self.was_voice_ai_open = voice_ai_open;
                self.was_voice_modal_2_open = voice_ai_open && self.settings_ui.voice_modal == 2;
                self.diagnostics_disk_dirty = true;
            } else {
                self.was_voice_ai_open = false;
                self.was_voice_modal_2_open = false;
            }
            if next == Page::Help {
                self.diagnostics_disk_dirty = true;
            }
            if next == Page::Insights {
                self.refresh_insights_cache();
            }
            if next == Page::Tasks {
                self.refresh_unified_tasks();
            }
            self.page = next;
        }
    }

    fn set_dictation_only(&mut self, enabled: bool) {
        if enabled && (self.meeting_ui.active || self.meeting_ui.summarizing) {
            self.toast("Stop the active meeting recording before switching to Dictation Only.");
            return;
        }
        self.settings.dictation_only = enabled;
        self.settings.mode_chosen = true;
        if enabled {
            self.cancel_tone_comparison();
            self.tour_state.skip();
            self.tour_registry.clear_reveal();
            self.desk_more_open = false;
            self.compact_more_open = false;
            self.core.cancel_assistant_stream();
            self.assistant_reply = None;
            self.call_banner.detected = None;
            if let Ok(mut g) = self.call_detect_shared.try_lock() {
                g.enabled = false;
                g.active_call = None;
            }
            self.core.stop_tts();
            if !self.page.is_allowed_in_dictation_only() {
                self.switch_page(Page::Dictate);
            }
            if !SettingsSection::DICTATION_ONLY.contains(&self.settings_ui.section) {
                self.settings_ui.section = SettingsSection::General;
            }
            self.settings_ui.screen_assistant_open = false;
            self.settings_ui.compact_nav_open = false;
            self.settings_ui.style_ui.exception_error = None;
            self.settings_ui.style_ui.exception_app_input.clear();
        } else if let Ok(mut g) = self.call_detect_shared.try_lock() {
            g.enabled = self.settings.effective_call_auto_detect();
        }
        self.core.refresh_toolbox_index();
        self.last_min_size_key = None;
    }

    fn update_recipes<T>(
        &mut self,
        edit: impl FnOnce(&mut transforms::TransformStore) -> Result<T, String>,
    ) -> Result<T, String> {
        if self.preview() {
            return edit(&mut self.transforms);
        }
        let _io = self.core.transforms_io.lock().unwrap_or_else(|e| e.into_inner());
        let (fresh, result) = transforms::mutate_transforms(edit)?;
        self.transforms = fresh;
        Ok(result)
    }

    fn start_transform(
        &mut self,
        ctx: &egui::Context,
        target: ui::transform_editor::EditTarget,
        rewrite: ui::transform_editor::Rewrite,
    ) {
        use ui::transform_editor::Rewrite;
        if self.transforms_ui.input_text != target.draft {
            self.transforms_ui.editor.reject("Draft changed. Highlight the passage again.");
            return;
        }
        let Some(text) = target.draft.get(target.range.clone()).filter(|text| !text.trim().is_empty()) else {
            self.transforms_ui.editor.reject("Highlight some text to edit.");
            return;
        };
        if text.len() > crate::command_mode::MAX_SELECTION_BYTES {
            self.transforms_ui.editor.reject("Selection is too long to rewrite (limit 64,000 bytes).");
            return;
        }
        let (completion, label) = match rewrite {
            Rewrite::Recipe(id) => {
                let Some(recipe) = self.transforms.get(&id).cloned() else {
                    self.transforms_ui.editor.reject("Recipe not found. Choose another recipe.");
                    return;
                };
                let label = recipe.name.clone();
                (self.core.run_transform(recipe, text.to_owned()), label)
            }
            Rewrite::Instruction(instruction) => {
                if instruction.len() > crate::command_mode::MAX_SELECTION_BYTES {
                    self.transforms_ui.editor.reject("Instruction is too long (limit 64,000 bytes).");
                    return;
                }
                (
                    self.core.run_transform_instruction(instruction, text.to_owned()),
                    "custom edit".to_owned(),
                )
            }
        };
        self.transforms_ui.editor.start(target, completion, label);
        self.transform_run = self.core.transform_snapshot();
        ctx.request_repaint();
    }

    fn request_scratchpad_transform(&mut self, ctx: &egui::Context, note_id: u64, recipe_id: String) {
        if self.page != Page::Scratchpad || self.settings.dictation_only || self.scratchpad_transform.is_some() {
            return;
        }
        let Some(note) = self.scratchpad.get(note_id).filter(|note| !note.body.trim().is_empty()) else {
            self.toast("The Scratchpad note is empty or missing.");
            return;
        };
        let Some(recipe) = self.transforms.get(&recipe_id) else {
            self.toast("Recipe not found. Choose another recipe.");
            return;
        };
        ctx.memory_mut(|mem| mem.close_popup());
        if self.transforms_ui.input_text.is_empty() {
            self.launch_scratchpad_transform(ctx, recipe_id, note.body.clone());
            return;
        }
        self.scratchpad_transform = Some(ScratchpadTransform {
            note_id,
            recipe_id,
            recipe_prompt: recipe.prompt.clone(),
            note_text: note.body.clone(),
            draft_id: self.transforms_ui.editor.draft_id(),
            draft_text: self.transforms_ui.input_text.clone(),
        });
        ctx.request_repaint();
    }

    fn launch_scratchpad_transform(&mut self, ctx: &egui::Context, recipe_id: String, text: String) {
        use ui::transform_editor::{EditTarget, Rewrite};
        self.transforms_ui.selected_recipe_id.clone_from(&recipe_id);
        self.transforms_ui.editor.replace_draft();
        self.transforms_ui.input_text.clone_from(&text);
        self.switch_page(Page::Transforms);
        let target = EditTarget { range: 0..text.len(), draft: text };
        self.start_transform(ctx, target, Rewrite::Recipe(recipe_id));
    }

    fn confirm_scratchpad_transform(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.scratchpad_transform.take() else { return };
        if self.page != Page::Scratchpad || self.settings.dictation_only {
            return;
        }
        let same_note = self.scratchpad_ui.selected_note_id == Some(pending.note_id)
            && self.scratchpad.get(pending.note_id)
                .is_some_and(|note| note.body == pending.note_text);
        let same_recipe = self.transforms.get(&pending.recipe_id)
            .is_some_and(|recipe| recipe.prompt == pending.recipe_prompt);
        if !same_note || !same_recipe
            || self.transforms_ui.editor.draft_id() != pending.draft_id
            || self.transforms_ui.input_text != pending.draft_text
        {
            self.toast("The note, recipe, or Rewrite draft changed. Choose Run Transform again.");
            return;
        }
        self.launch_scratchpad_transform(ctx, pending.recipe_id, pending.note_text);
    }

    fn render_scratchpad_transform_confirmation(&mut self, ctx: &egui::Context, p: &Palette) {
        if self.scratchpad_transform.is_none() {
            return;
        }
        let modal = egui::Modal::new(egui::Id::new("scratchpad-transform-confirm"))
            .frame(
                Frame::default()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0_f32, p.line))
                    .corner_radius(8)
                    .inner_margin(Margin::same(16)),
            )
            .show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 48.0).min(328.0));
                ui.heading(RichText::new("Replace your Rewrite draft?").color(p.fg));
                ui.label(RichText::new(
                    "The recipe will run on a copy of this note. The original stays in Scratchpad.",
                ).color(p.muted));
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    let keep = ui::widgets::secondary_btn(ui, p, "Keep draft", true).clicked();
                    let replace = ui::widgets::danger_btn(ui, p, "Replace draft and run", true).clicked();
                    (keep, replace)
                }).inner
            });
        let (keep, replace) = modal.inner;
        if keep || modal.should_close() {
            self.scratchpad_transform = None;
        } else if replace {
            self.confirm_scratchpad_transform(ctx);
        }
    }

    fn cancel_tone_comparison(&mut self) {
        if let Some(job) = &self.tone_comparison_job {
            job.cancel.store(true, Ordering::Release);
        }
        let comparison = &mut self.settings_ui.style_ui.tone_comparison;
        comparison.clear_results();
        if self.tone_comparison_job.is_some() {
            comparison.status = Some("Stopping the previous comparison…".into());
        }
    }

    fn tone_comparison_visible(&self) -> bool {
        self.page == Page::Settings
            && ui::settings::writing_settings_visible(
                self.settings_ui.section,
                self.settings_ui.voice_modal,
                self.settings.dictation_only,
                &self.settings_ui.filter.trim().to_ascii_lowercase(),
            )
            && self.settings_ui.style_ui.tone_comparison.open
    }

    fn edit_writing_preferences(
        &mut self,
        edit: impl FnOnce(&mut StyleProfileStore) -> Result<(), String>,
    ) -> bool {
        let mut candidate = self.style_profile.clone();
        let result = edit(&mut candidate).and_then(|()| {
            if let Some(path) = &self.style_profile_path {
                style_profile::save_style_profile_to(path, &candidate)
                    .map_err(|_| "Could not save writing preferences. Try again.".to_owned())?;
            }
            Ok(())
        });
        self.settings_ui.style_ui.error = result.err();
        if self.settings_ui.style_ui.error.is_some() {
            return false;
        }
        self.style_profile = candidate;
        true
    }

    fn start_tone_comparison(&mut self, ctx: &egui::Context, source: String) {
        if !self.tone_comparison_visible() {
            return;
        }
        if self.tone_comparison_job.is_some() {
            if !self.settings_ui.style_ui.tone_comparison.running {
                self.settings_ui.style_ui.tone_comparison.status = Some("Stopping the previous comparison…".into());
            }
            return;
        }
        let source = source.trim();
        let comparison = &mut self.settings_ui.style_ui.tone_comparison;
        if source != comparison.source.trim() {
            return;
        }
        comparison.rows = Default::default();
        if source.is_empty() || source.chars().count() > crate::engine::TONE_COMPARISON_MAX_CHARS {
            comparison.status = Some(format!(
                "Enter between 1 and {} characters.",
                crate::engine::TONE_COMPARISON_MAX_CHARS,
            ));
            return;
        }
        if self.core.preview {
            comparison.status = Some("Tone comparison needs a running local model.".into());
            return;
        }

        let source = source.to_owned();
        let settings = self.settings.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let (tx, results) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        match std::thread::Builder::new().name("draftr-tone-preview".into()).spawn(move || {
            crate::engine::run_tone_comparison(&settings, &source, &worker_cancel, |level, result| {
                if tx.send((level, result)).is_ok() {
                    ctx.request_repaint();
                }
            });
            drop(tx);
            ctx.request_repaint();
        }) {
            Ok(_) => {
                comparison.running = true;
                comparison.status = Some("Preparing five previews…".into());
                self.tone_comparison_job = Some(ToneComparisonJob { cancel, results });
            }
            Err(_) => {
                comparison.status = Some("Could not start the comparison. Try again.".into());
            }
        }
    }

    fn poll_tone_comparison(&mut self) {
        let Some(job) = &self.tone_comparison_job else { return };
        let canceled = job.cancel.load(Ordering::Acquire);
        let comparison = &mut self.settings_ui.style_ui.tone_comparison;
        loop {
            match job.results.try_recv() {
                Ok(_) if canceled => {}
                Ok((level, result)) => {
                    if let Some(index) = StyleLevel::ALL.iter().position(|&item| item == level) {
                        comparison.rows[index] = Some(result);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if canceled {
                        comparison.clear_results();
                    } else {
                        let count = comparison.rows.iter().filter(|row| matches!(row, Some(Ok(_)))).count();
                        for row in &mut comparison.rows {
                            row.get_or_insert_with(|| Err("No result returned. Try again.".into()));
                        }
                        comparison.running = false;
                        comparison.status = Some(format!("{count} of 5 previews ready."));
                    }
                    self.tone_comparison_job = None;
                    self.local_llm_status = local_llm::supervisor().status();
                    break;
                }
            }
        }
    }

    fn copy_text_to_clipboard(&mut self, text: String, label: &str) {
        if text.is_empty() {
            return;
        }
        if self.preview() {
            self.toast(label);
        } else if winput::clipboard_recovery_pending() {
            self.toast("Resolve clipboard recovery before copying.");
        } else if arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).is_ok() {
            self.core.cue(audio::Cue::Copied);
            self.toast(label);
        } else {
            self.toast("Could not reach the clipboard.");
        }
    }

    fn handle_actions(&mut self, ctx: &egui::Context, actions: Vec<UiAction>) {
        for action in actions {
            match action {
                UiAction::GoPage(p) => self.switch_page(p),
                UiAction::OpenWriting => self.switch_page(self.last_writing_page),
                UiAction::OpenWritingPreferences => self.open_writing_preferences(),
                UiAction::OpenSettingsSection(section) => {
                    self.settings_ui.section = section;
                    self.settings_ui.voice_modal = 0;
                    self.settings_ui.screen_assistant_open = false;
                    self.settings_ui.compact_nav_open = false;
                    self.settings_ui.filter.clear();
                    self.switch_page(Page::Settings);
                }
                UiAction::RequestQuit => self.request_quit(ctx),
                UiAction::CopyText(text, label) => self.copy_text_to_clipboard(text, label),
                UiAction::RestoreClipboard => {
                    let res = winput::restore_delivery_clipboard(true);
                    self.toast(res["message"].as_str().unwrap_or("Clipboard restored"));
                }
                UiAction::DiscardClipboard => {
                    let res = winput::discard_delivery_clipboard(true);
                    self.toast(res["message"].as_str().unwrap_or("Kept current clipboard"));
                }
                UiAction::DismissRetained(idx) => {
                    if idx < self.retained.len() {
                        let (text, reason) = self.retained[idx].clone();
                        self.remove_retained_at(idx);
                        if self.page == Page::Lab || self.lab_ui.show_recovery {
                            self.lab_ui.last_undo = Some(crate::ui::LabUndoRecord::DismissedAppRetained {
                                text,
                                reason,
                            });
                        }
                    } else {
                        let ws_idx = idx - self.retained.len();
                        if let Some((id, text, message)) = self.workspace_retained.get(ws_idx).cloned() {
                            if self.workspace.call("dismiss_retained", &[json!(id)]) == Some(json!(true)) {
                                self.lab_ui.last_undo =
                                    Some(crate::ui::LabUndoRecord::DismissedWorkspaceRetained {
                                        text,
                                        message,
                                    });
                            }
                            self.sync_lab_ui();
                        }
                    }
                }
                UiAction::DismissStorageWarning(idx) => {
                    if idx < self.storage_warnings.len() {
                        self.storage_warnings.remove(idx);
                    }
                }

                // Dictate
                UiAction::OpenHotkeyPicker => {
                    if self.core.phase() != Phase::Idle {
                        self.toast("Finish the active recording before changing the hotkey.");
                        continue;
                    }
                    self.lease_count += 1;
                    let token = format!("capture-{}", self.lease_count);
                    self.hotkey_lease = Some((token, Instant::now() + Duration::from_secs(60)));
                    self.core.capture_paused.store(true, Ordering::Relaxed);
                    let (label, _) = self.hotkey_display_parts();
                    self.hotkey_modal = HotkeyModalState {
                        open: true,
                        target: crate::settings_bridge::HotkeySlot::PlainDictation,
                        can_clear: false,
                        listening: true,
                        captured_value: self
                            .settings
                            .registered_hotkey
                            .clone()
                            .unwrap_or_else(|| crate::settings_bridge::hotkey_id(self.settings.hotkey).into()),
                        captured_label: label,
                        warning_level: String::new(),
                        warning_message: String::new(),
                        controller_mode: false,
                    };
                }
                UiAction::OpenCleanHotkeyPicker => {
                    if self.core.phase() != Phase::Idle {
                        self.toast("Finish the active recording before changing the hotkey.");
                        continue;
                    }
                    self.lease_count += 1;
                    let token = format!("capture-{}", self.lease_count);
                    self.hotkey_lease = Some((token, Instant::now() + Duration::from_secs(60)));
                    self.core.capture_paused.store(true, Ordering::Relaxed);
                    let clean_raw = self
                        .settings
                        .clean_hotkey
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    let captured_value = clean_raw.unwrap_or_default().to_owned();
                    let captured_label = clean_raw.map_or_else(String::new, winput::hotkey_label);
                    self.hotkey_modal = HotkeyModalState {
                        open: true,
                        target: crate::settings_bridge::HotkeySlot::CleanDictation,
                        can_clear: clean_raw.is_some(),
                        listening: true,
                        captured_value,
                        captured_label,
                        warning_level: String::new(),
                        warning_message: String::new(),
                        controller_mode: false,
                    };
                }
                UiAction::StartDictation => {
                    self.dictate_ui.active_drawer = crate::ui::HomeDrawer::VoiceTest;
                    self.core
                        .set_in_app_dictation_kind(crate::engine::InAppDictationKind::HomeSandbox);
                    self.core.send(Cmd::Start { target: winput::capture_target(), hands_free: true });
                }
                UiAction::FinishDictation => self.core.send(Cmd::Finish),
                UiAction::CancelDictation => self.core.send(Cmd::Cancel),
                UiAction::StartScreenAssistant => {
                    self.core.send(Cmd::StartAssistant { target: winput::capture_target(), hands_free: true });
                }
                UiAction::StopAssistantSpeech => self.core.stop_tts(),
                UiAction::ReplayAssistantSpeech => {
                    if let Some(ans) = self
                        .assistant_reply
                        .as_ref()
                        .filter(|r| !r.streaming)
                        .map(|r| r.answer.clone())
                        .filter(|s| !s.trim().is_empty())
                    {
                        let is_live = self.settings.assistant_provider == PromptProvider::Gemini
                            && self.settings.assistant_live_mode;
                        let c = self.core.clone();
                        self.core.tts.speak(
                            &ans,
                            crate::tts::TtsVoiceOptions {
                                use_elevenlabs: self.settings.assistant_use_elevenlabs && !is_live,
                                use_zonos: self.settings.assistant_use_zonos && !is_live,
                                cloud_enabled: self.settings.cloud_enabled,
                                windows_voice: self.settings.assistant_windows_voice.clone(),
                                elevenlabs_voice: self.settings.assistant_elevenlabs_voice.clone(),
                                zonos_url: self.settings.assistant_zonos_url.clone(),
                                zonos_voice: self.settings.assistant_zonos_voice.clone(),
                                zonos_style: self.settings.assistant_zonos_style,
                                zonos_speed: self.settings.assistant_zonos_speed,
                                idle_unload_secs: self.settings.local_ai_idle_unload_secs,
                            },
                            move || c.repaint(),
                        );
                    }
                }
                UiAction::SendAssistantToLab => {
                    if let Some(ans) = self
                        .assistant_reply
                        .as_ref()
                        .filter(|r| !r.streaming)
                        .map(|r| r.answer.clone())
                        .filter(|s| !s.trim().is_empty())
                    {
                        let _ = self.send_text_to_lab(
                            ans,
                            "Sent Screen Assistant answer to Prompt Lab",
                            "Prompt Lab is read-only. Copy the Screen Assistant answer from recovery.",
                            "Could not save your current Prompt Lab draft; copy the Screen Assistant answer from recovery.",
                            "Could not archive your current Prompt Lab draft; copy the Screen Assistant answer from recovery.",
                        );
                    }
                }
                UiAction::DismissAssistantReply => {
                    self.core.cancel_assistant_stream();
                    self.assistant_reply = None;
                    if self.snap.outcome.as_deref() == Some("Screen Assistant") {
                        self.core.shared.lock().unwrap().outcome = None;
                    }
                }
                UiAction::ClearDictateSandbox => {
                    self.dictate_ui.sandbox_text.clear();
                }
                UiAction::ClearRecordingError => {
                    self.core.shared.lock().unwrap().recording_error.clear();
                    self.snap.recording_error.clear();
                }
                UiAction::OpenAudioFilePicker => {
                    if self.preview() {
                        self.toast("Audio file transcription disabled in preview mode");
                    } else if let Some(msg) = self.file_import_busy_reason() {
                        self.toast(msg);
                    } else if self.file_picker_rx.is_none() {
                        let (tx, rx) = std::sync::mpsc::sync_channel(1);
                        let repaint_ctx = ctx.clone();
                        let owner_hwnd = Some(self.hwnd)
                            .filter(|&h| h != 0)
                            .or_else(|| {
                                winput::capture_target()
                                    .filter(|t| t.is_ours())
                                    .map(|t| t.window())
                            });
                        match std::thread::Builder::new()
                            .name("file-picker".into())
                            .spawn(move || {
                                let picked = file_import::pick_audio_file_for_owner(owner_hwnd);
                                let _ = tx.send(picked);
                                repaint_ctx.request_repaint();
                            })
                        {
                            Ok(_) => self.file_picker_rx = Some(rx),
                            Err(e) => self.toast(format!("Could not open file picker: {e}")),
                        }
                    }
                }
                UiAction::ImportAudioFile(path) => {
                    if self.preview() {
                        self.toast("Audio file transcription disabled in preview mode");
                    } else if let Err(msg) = self.core.start_file_import(path) {
                        self.toast(msg);
                    } else {
                        if let Some(fi) = self.core.file_import_snapshot_if_changed(&mut self.last_file_import_ver) {
            self.file_import = fi;
        }
                        self.dictate_ui.active_drawer = crate::ui::HomeDrawer::AudioFile;
                        self.switch_page(Page::Dictate);
                    }
                }
                UiAction::CancelAudioFileImport => {
                    self.core.cancel_file_import();
                    if let Some(fi) = self.core.file_import_snapshot_if_changed(&mut self.last_file_import_ver) {
            self.file_import = fi;
        }
                }
                UiAction::ClearAudioFileImport => {
                    self.core.clear_file_import();
                    if let Some(fi) = self.core.file_import_snapshot_if_changed(&mut self.last_file_import_ver) {
            self.file_import = fi;
        }
                }
                UiAction::CopyAudioImport => {
                    let text = self.file_import.transcript.trim().to_owned();
                    self.copy_text_to_clipboard(text, "Copied transcript");
                }
                UiAction::SendAudioImportToLab => {
                    let text = self.file_import.transcript.clone();
                    let _ = self.send_text_to_lab(
                        text,
                        "Sent transcript to Prompt Lab",
                        "Prompt Lab is read-only. Copy your transcript from recovery.",
                        "Could not save your current Prompt Lab draft; copy the imported transcript from recovery.",
                        "Could not archive your current Prompt Lab draft; copy the imported transcript from recovery.",
                    );
                }
                UiAction::SendAudioImportToTransforms => {
                    let text = self.file_import.transcript.trim().to_owned();
                    self.send_text_to_transforms(
                        text,
                        "Replaced in Rewrite text by imported audio transcript.",
                        "Sent transcript to Rewrite text",
                    );
                }
                UiAction::SendRecentToWriting(text) => {
                    self.send_text_to_transforms(
                        text.trim().to_owned(),
                        "Replaced in Rewrite text by a recent dictation.",
                        "Sent dictation to Rewrite text",
                    );
                }
                UiAction::SaveAudioImportToMeetings => {
                    let text = self.file_import.transcript.trim().to_owned();
                    if !text.is_empty() {
                        let title = self.file_import.file_name.trim().to_owned();
                        let duration = self.file_import.duration_secs;
                        match self.core.save_transcript_as_meeting(title, text, duration) {
                            Ok(()) => {
                                self.sync_meetings_ui();
                                self.switch_page(Page::Meetings);
                                self.toast("Saved transcript to Meetings");
                            }
                            Err(msg) => self.toast(msg),
                        }
                    }
                }
                UiAction::SaveAudioImportToScratchpad => {
                    let text = self.file_import.transcript.trim().to_owned();
                    if !self.settings.dictation_only && !text.is_empty() {
                        let title = if self.file_import.file_name.trim().is_empty() {
                            "Imported audio transcript".to_owned()
                        } else {
                            self.file_import.file_name.trim().to_owned()
                        };
                        let now_unix = storage::now_unix();
                        let created_id = self
                            .scratchpad
                            .create_note(
                                &title,
                                &text,
                                self.scratchpad_ui.selected_folder_id.clone(),
                                "file_import",
                                now_unix,
                            )
                            .id;
                        self.scratchpad_ui.selected_note_id = Some(created_id);
                        self.scratchpad_transform = None;
                        self.scratchpad_ui.editor_title = title;
                        self.scratchpad_ui.editor_body = text;
                        self.scratchpad_ui.dirty = false;
                        self.scratchpad_ui.error = None;
                        if !self.preview() {
                            if let Err(e) = scratchpad::save_scratchpad(&self.scratchpad) {
                                self.scratchpad_ui.error = Some(format!("Could not save note: {e}"));
                            }
                        }
                        self.refresh_unified_tasks();
                        self.switch_page(Page::Scratchpad);
                        self.toast("Saved transcript to Scratchpad");
                    }
                }
                UiAction::AcceptVocabSuggestion(word) => {
                    match crate::settings_bridge::validate_vocab_word(&word).map(str::to_owned) {
                        Ok(clean) => {
                            let lower = clean.to_lowercase();
                            match self.try_mutate_dictionary(|store| {
                                store.add_entry("", &clean, false, DictSource::Manual)
                            }) {
                                Ok(_) => {
                                    self.settings
                                        .vocab_dismissed
                                        .retain(|w| w.to_lowercase() != lower);
                                    self.checklist.mark_done("dict_or_snippet");
                                    self.checklist.sync_to_settings(&mut self.settings);
                                    self.insights_ui.vocab_undo = None;
                                    self.insights_ui.vocab_session_reviewed = 0;
                                    self.sync_vocab_from_dictionary(true);
                                    self.toast(format!("Added “{clean}” to Dictionary"));
                                }
                                Err(msg) => self.toast(msg),
                            }
                        }
                        Err(msg) => self.toast(msg),
                    }
                }
                UiAction::DismissVocabSuggestion(word) => {
                    if let Err(msg) = crate::settings_bridge::dismiss_vocab_word(&mut self.settings, &word) {
                        self.toast(msg);
                    } else {
                        self.insights_ui.vocab_session_reviewed = 0;
                        self.invalidate_vocab_cache();
                        self.insights_dirty = true;
                        self.persist();
                    }
                }
                UiAction::ClearDismissedVocab => {
                    self.settings.vocab_dismissed.clear();
                    self.insights_ui.vocab_undo = None;
                    self.insights_ui.vocab_session_reviewed = 0;
                    self.invalidate_vocab_cache();
                    self.insights_dirty = true;
                    self.persist();
                    self.toast("Cleared dismissed vocabulary suggestions");
                }

                // Prompt Lab
                UiAction::LabDraftChanged(text) => {
                    self.draft_change_stamp = self.draft_change_stamp.wrapping_add(1);
                    self.cancel_active_lab_job();
                    let normalized = if text.contains('\r') {
                        text.replace("\r\n", "\n").replace('\r', "\n")
                    } else {
                        text
                    };
                    self.lab_ui.draft = normalized;
                    self.lab_ui.assessment_stale = true;
                    self.lab_ui.saved_note = "Unsaved edits…".into();
                    let now = Instant::now();
                    match &mut self.lab_draft_dirty {
                        Some(d) => d.touch(now),
                        slot => *slot = Some(DebouncedEdit::new(now)),
                    }
                    self.core.shared.lock().unwrap().active_draft =
                        Some((self.workspace.context(), self.draft_change_stamp));
                    if !self.lab_ui.show_project_context_preview {
                        self.refresh_lab_project_preview(false);
                    }
                }
                UiAction::LabDraftBlurred => {
                    self.flush_lab_draft();
                }
                UiAction::LabCancel => {
                    self.cancel_active_lab_job();
                    self.sync_lab_ui();
                }
                UiAction::LabNewDraft => {
                    self.cancel_active_lab_job();
                    self.flush_lab_edits();
                    self.clear_lab_unsaved_guards();
                    self.draft_change_stamp = self.draft_change_stamp.wrapping_add(1);
                    self.lab_app_context = None;
                    let _ = self.workspace.call("new_draft", &[]);
                    self.lab_ui.draft.clear();
                    self.lab_ui.clear_draft_ephemeral(true);
                    self.lab_ui.show_project_popover = false;
                    self.sync_lab_ui();
                }
                UiAction::LabEngineer {
                    selected_gaps,
                    note,
                } => {
                    self.flush_all_debounced();
                    if let Some(err) = self.lab_stage_blocked_error() {
                        self.lab_ui.error = Some(err);
                        continue;
                    }
                    let ctx_id = self.workspace.context();
                    let text = self.lab_ui.draft.clone();
                    let settings = self.settings.clone();
                    let model_name = cleanup::resolved_prompt_route(&settings, false).1;
                    let try_refine = self
                        .lab_ui
                        .assessment
                        .as_ref()
                        .and_then(|a| a.score)
                        .is_some()
                        && !self.lab_ui.assessment_stale;
                    if try_refine && selected_gaps.is_empty() && note.trim().is_empty() {
                        self.lab_ui.error =
                            Some("Check an annotation or add a note to refine.".into());
                        continue;
                    }
                    let app_ctx = self.lab_app_context.clone();
                    let project_ctx = match self.build_lab_project_context_input(
                        &text,
                        &selected_gaps,
                        &note,
                        &settings,
                        false,
                    ) {
                        Ok(ctx) => ctx,
                        Err(msg) => {
                            self.lab_ui.error = Some(msg);
                            continue;
                        }
                    };
                    let mut start_pass = |refine: bool| {
                        self.workspace.begin_local_with_project_context(
                            "draft_pass",
                            &[
                                json!(ctx_id),
                                json!(text),
                                json!(refine),
                                json!(selected_gaps),
                                json!(note),
                            ],
                            &model_name,
                            settings.prompt_target,
                            &settings.vocab,
                            app_ctx.as_deref(),
                            project_ctx.as_ref(),
                        )
                    };
                    let req = if try_refine {
                        start_pass(true).or_else(|| start_pass(false))
                    } else {
                        start_pass(false)
                    };
                    if let Some(request) = req {
                        self.lab_ui.floating_annotation = None;
                        self.lab_ui.draft_selection = None;
                        self.lab_ui.status_note.clear();
                        self.lab_ui.status_kind.clear();
                        self.lab_ui.status_retained = false;
                        self.run_workspace_stage(request, settings, false, false);
                    } else {
                        self.lab_ui.error = Some(
                            self.lab_stage_blocked_error().unwrap_or_else(|| {
                                "Draft is empty or a Prompt Lab request is already running.".into()
                            }),
                        );
                    }
                }
                UiAction::LabRewriteScratch => {
                    self.flush_lab_edits();
                    let ctx_id = self.workspace.context();
                    let text = self.lab_ui.draft.clone();
                    self.trigger_lab_stage("rebuild", &[json!(ctx_id), json!(text)]);
                }
                UiAction::LabScoreDraft => {
                    self.flush_lab_edits();
                    let ctx_id = self.workspace.context();
                    let text = self.lab_ui.draft.clone();
                    self.trigger_lab_stage("feedback", &[json!(ctx_id), json!(text)]);
                }
                UiAction::LabSelectRevision(idx) => {
                    self.cancel_active_lab_job();
                    self.flush_lab_edits();
                    self.draft_change_stamp = self.draft_change_stamp.wrapping_add(1);
                    if self.workspace.call("select_rev", &[json!(idx as u64)]) == Some(json!(true)) {
                        self.lab_draft_dirty = None;
                        self.lab_draft_save_error = None;
                        self.lab_ui.clear_draft_ephemeral(false);
                    }
                    self.sync_lab_ui();
                }
                UiAction::LabPasteDraft => self.paste_draft(ctx),
                UiAction::LabSaveFavorite(name) => {
                    self.flush_lab_edits();
                    let (when, _) = storage::now_stamp();
                    let preview = self.preview();
                    match save_favorite_with(
                        &mut self.favorites,
                        &name,
                        &self.lab_ui.draft,
                        when,
                        preview,
                        storage::save_favorites,
                    ) {
                        Ok(Some(updated)) => {
                            self.lab_ui.save_fav_open = false;
                            self.lab_ui.save_fav_name.clear();
                            self.toast(if updated { "Updated favorite" } else { "Saved favorite" });
                        }
                        Ok(None) => {
                            self.toast("The draft is empty");
                        }
                        Err(msg) => {
                            self.toast(msg);
                        }
                    }
                }
                UiAction::LabLoadFavorite(idx) => {
                    self.cancel_active_lab_job();
                    self.flush_lab_edits();
                    if let Some(f) = self.favorites.get_mut(idx) {
                        let prev_uses = f.uses;
                        f.uses = f.uses.saturating_add(1);
                        let text = f.text.clone();
                        if !self.preview() {
                            if let Err(e) = storage::save_favorites(&self.favorites) {
                                if let Some(f) = self.favorites.get_mut(idx) {
                                    f.uses = prev_uses;
                                }
                                self.push_storage_warning(format!("Could not save favorite use count: {e}"));
                            }
                        }
                        if !self.lab_ui.draft.trim().is_empty() {
                            let _ = self.workspace.call("new_draft", &[]);
                        }
                        self.draft_change_stamp = self.draft_change_stamp.wrapping_add(1);
                        self.lab_app_context = None;
                        self.clear_lab_unsaved_guards();
                        self.lab_ui.draft = text.clone();
                        self.lab_ui.clear_draft_ephemeral(true);
                        let _ = self.save_lab_text(&text);
                        self.sync_lab_ui();
                        if self.workspace.is_read_only() {
                            self.lab_ui.draft = text;
                        }
                        self.lab_ui.show_library = false;
                        self.toast("Loaded favorite");
                    }
                }
                UiAction::LabDeleteFavorite(idx) => {
                    let removed_fav = self.favorites.get(idx).cloned();
                    let preview = self.preview();
                    match delete_favorite_with(
                        &mut self.favorites,
                        idx,
                        preview,
                        storage::save_favorites,
                    ) {
                        Ok(true) => {
                            self.lab_ui.last_removed_favorite = removed_fav.map(|f| (idx, f));
                            self.toast("Removed favorite");
                        }
                        Ok(false) => {}
                        Err(msg) => self.toast(msg),
                    }
                }
                UiAction::LabUndoDeleteFavorite => {
                    if let Some((idx, fav)) = self.lab_ui.last_removed_favorite.take() {
                        let mut candidate = self.favorites.clone();
                        let pos = idx.min(candidate.len());
                        candidate.insert(pos, fav.clone());
                        let save_res = if self.preview() {
                            Ok(())
                        } else {
                            storage::save_favorites(&candidate)
                        };
                        match save_res {
                            Ok(()) => {
                                self.favorites = candidate;
                                self.toast("Restored favorite");
                            }
                            Err(e) => {
                                self.lab_ui.last_removed_favorite = Some((idx, fav));
                                self.toast(format!("Could not restore favorite: {e}"));
                            }
                        }
                    }
                }
                UiAction::LabRestoreArchived(id) => {
                    self.cancel_active_lab_job();
                    self.flush_lab_edits();
                    self.draft_change_stamp = self.draft_change_stamp.wrapping_add(1);
                    self.lab_app_context = None;
                    if self.workspace.call("restore_draft", &[json!(id)]) == Some(json!(true)) {
                        self.clear_lab_unsaved_guards();
                        self.lab_ui.clear_draft_ephemeral(true);
                    }
                    self.sync_lab_ui();
                    self.toast("Restored draft");
                }
                UiAction::LabDeleteArchived(id) => {
                    self.flush_lab_edits();
                    let exported = self.workspace.export_archived_draft(&id);
                    let title = self
                        .lab_ui
                        .archived
                        .iter()
                        .find(|item| item.id == id)
                        .map(|item| item.label.clone())
                        .unwrap_or_else(|| "archived draft".into());
                    if self.workspace.call("delete_draft", &[json!(id), json!("DELETE")])
                        == Some(json!(true))
                    {
                        if let Some(draft_json) = exported {
                            self.lab_ui.last_undo =
                                Some(crate::ui::LabUndoRecord::DeletedArchived { title, draft_json });
                        }
                        self.toast("Deleted archived draft");
                    }
                    self.sync_lab_ui();
                }
                UiAction::LabLoadRetained(idx) => {
                    self.cancel_active_lab_job();
                    self.flush_lab_edits();
                    if idx < self.retained.len() {
                        if self.workspace.is_read_only() {
                            let cur_draft = self.lab_ui.draft.clone();
                            let msg = self.lab_save_failure_message(&cur_draft);
                            self.sync_lab_ui();
                            self.lab_ui.error = Some(msg);
                        } else if self.lab_draft_save_error.is_some()
                            || (!self.lab_ui.draft.trim().is_empty()
                                && self.workspace.call("new_draft", &[]) != Some(json!(true)))
                        {
                            self.sync_lab_ui();
                            self.lab_ui.error = Some(
                                "Could not archive the current draft before loading recovery."
                                    .into(),
                            );
                        } else {
                            let (text, _) = self.retained[idx].clone();
                            if self.save_lab_text(&text) {
                                self.draft_change_stamp = self.draft_change_stamp.wrapping_add(1);
                                self.lab_app_context = None;
                                self.clear_lab_unsaved_guards();
                                self.lab_ui.draft = text;
                                self.lab_ui.clear_draft_ephemeral(true);
                                self.remove_retained_at(idx);
                                self.sync_lab_ui();
                                self.lab_ui.show_recovery = false;
                                self.lab_ui.status_note = "Loaded recovery text into draft.".into();
                                self.lab_ui.status_kind = "applied".into();
                                self.lab_ui.status_retained = false;
                            } else {
                                let save_err = self.lab_ui.error.clone();
                                self.sync_lab_ui();
                                if self.lab_ui.error.is_none() {
                                    self.lab_ui.error = save_err;
                                }
                            }
                        }
                    } else {
                        let ws_idx = idx - self.retained.len();
                        if let Some((id, ws_text, _)) = self.workspace_retained.get(ws_idx).cloned() {
                            if self.workspace.call("load_retained", &[json!(id)]) == Some(json!(true)) {
                                self.draft_change_stamp = self.draft_change_stamp.wrapping_add(1);
                                self.lab_app_context = None;
                                self.clear_lab_unsaved_guards();
                                self.lab_ui.clear_draft_ephemeral(true);
                                self.lab_ui.show_recovery = false;
                                self.sync_lab_ui();
                                self.lab_ui.status_note = "Loaded recovery text into draft.".into();
                                self.lab_ui.status_kind = "applied".into();
                                self.lab_ui.status_retained = false;
                            } else {
                                let msg = self.lab_save_failure_message(&ws_text);
                                self.sync_lab_ui();
                                self.lab_ui.error = Some(msg);
                            }
                        }
                    }
                }
                UiAction::LabUndo => {
                    if let Some(record) = self.lab_ui.last_undo.take() {
                        match record {
                            crate::ui::LabUndoRecord::DeletedArchived { draft_json, .. } => {
                                if self.workspace.restore_exported_archived_draft(&draft_json) {
                                    self.sync_lab_ui();
                                    self.toast("Restored archived draft");
                                }
                            }
                            crate::ui::LabUndoRecord::DismissedWorkspaceRetained {
                                text,
                                message,
                            } => {
                                self.workspace.retain(&text, &message);
                                self.sync_lab_ui();
                                self.toast("Restored recovery item");
                            }
                            crate::ui::LabUndoRecord::DismissedAppRetained { text, reason } => {
                                self.retained.push((text, reason));
                                self.sync_lab_ui();
                                self.toast("Restored recovery item");
                            }
                        }
                    }
                }
                UiAction::LabDismissUndo => {
                    self.lab_ui.last_undo = None;
                }
                UiAction::LabBrowseProjectFolder => {
                    if self.preview() {
                        self.toast("Folder picker disabled in preview mode");
                    } else if self.workspace.busy() || self.active_lab_job.is_some() {
                        self.toast("Wait for the active Prompt Lab pass to finish or cancel it first.");
                    } else if self.lab_folder_picker_rx.is_none() {
                        let (tx, rx) = std::sync::mpsc::sync_channel(1);
                        let origin_draft_id = self.workspace.active_draft_id();
                        let origin_folder = self.lab_ui.project_folder.clone();
                        let repaint_ctx = ctx.clone();
                        match std::thread::Builder::new()
                            .name("lab-folder-picker".into())
                            .spawn(move || {
                                let picked = file_import::pick_folder(
                                    "Select project folder for Prompt Lab",
                                );
                                let _ = tx.send(picked);
                                repaint_ctx.request_repaint();
                            })
                        {
                            Ok(_) => {
                                self.lab_folder_picker_rx =
                                    Some((origin_draft_id, origin_folder, rx))
                            }
                            Err(e) => self.toast(format!("Could not open folder picker: {e}")),
                        }
                    }
                }
                UiAction::LabSetProjectFolder(opt_path) => {
                    let clean = opt_path
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned);
                    if let Some(ref raw_path) = clean {
                        if project_context::is_disallowed_network_or_device_path(raw_path) {
                            self.lab_ui.project_error = Some(
                                "Network and device paths are not supported for project folders."
                                    .into(),
                            );
                            continue;
                        }
                        let p = Path::new(raw_path);
                        if !p.is_dir() {
                            self.lab_ui.project_error =
                                Some("Folder not found on this computer.".into());
                            continue;
                        }
                        let display_path = std::fs::canonicalize(p)
                            .map(|c| project_context::normalize_display_path(&c))
                            .unwrap_or_else(|_| raw_path.clone());
                        if project_context::is_disallowed_network_or_device_path(&display_path) {
                            self.lab_ui.project_error = Some(
                                "Network and device paths are not supported for project folders."
                                    .into(),
                            );
                            continue;
                        }
                        self.cancel_lab_job_if_busy();
                        if self.workspace.call("set_project_folder", &[json!(display_path)])
                            == Some(json!(true))
                        {
                            self.settings.lab_recent_folders.retain(|existing| {
                                !existing.eq_ignore_ascii_case(&display_path)
                            });
                            self.settings.lab_recent_folders.insert(0, display_path.clone());
                            self.settings.lab_recent_folders.truncate(6);
                            if !self.preview() {
                                self.persist();
                            }
                            self.lab_ui.project_path_input.clear();
                            self.lab_ui.project_error = None;
                            self.lab_ui.show_project_popover = false;
                            self.sync_lab_ui();
                            let already_indexed = self
                                .lab_project_index
                                .as_ref()
                                .is_some_and(|idx| idx.matches_folder_path(&display_path));
                            if !self.lab_ui.project_scanning && !already_indexed {
                                self.start_lab_project_scan(&display_path);
                            }
                        } else {
                            self.lab_ui.project_error =
                                Some("Could not save project folder to this draft.".into());
                        }
                    } else {
                        self.cancel_lab_job_if_busy();
                        if self.workspace.call("set_project_folder", &[Value::Null]) == Some(json!(true))
                        {
                            self.lab_project_scan_gen = self.lab_project_scan_gen.wrapping_add(1);
                            self.lab_project_index = None;
                            self.lab_ui.project_folder = None;
                            self.lab_ui.project_preview = None;
                            self.lab_ui.project_error = None;
                            self.lab_ui.project_scanning = false;
                            self.lab_ui.show_project_context_preview = false;
                            self.sync_lab_ui();
                        } else {
                            self.lab_ui.project_error =
                                Some("Could not detach project folder from this draft.".into());
                            self.sync_lab_ui();
                        }
                    }
                }
                UiAction::LabRefreshProjectFolder => {
                    if let Some(path) = self.lab_ui.project_folder.clone() {
                        self.start_lab_project_scan(&path);
                    }
                }
                UiAction::LabToggleProjectContextPreview => {
                    self.lab_ui.show_project_context_preview =
                        !self.lab_ui.show_project_context_preview;
                    self.refresh_lab_project_preview(true);
                }
                UiAction::LabClearRecentFolders => {
                    self.settings.lab_recent_folders.clear();
                    if !self.preview() {
                        self.persist();
                    }
                }
                UiAction::LabPreviewInputsChanged => {
                    self.refresh_lab_project_preview(true);
                }

                // Meetings
                UiAction::MeetingToggleSystemAudio(on) => {
                    self.meeting_ui.include_system_audio = on;
                }
                UiAction::MeetingStart => {
                    if self.preview() {
                        self.toast("Meeting capture disabled in preview mode");
                    } else if self.benchmarker.is_active() || self.installer.is_active() {
                        self.toast("Wait for or cancel the active benchmark or model install before starting a meeting.");
                    } else {
                        self.core.set_active_meeting_template(
                            (!self.meeting_ui.selected_template_id.trim().is_empty())
                                .then(|| self.meeting_ui.selected_template_id.clone()),
                        );
                        match self.core.start_meeting_with_loopback(self.meeting_ui.include_system_audio) {
                            Ok(info) => {
                                self.meeting_ui.status_text = info
                                    .loopback_warning
                                    .unwrap_or_else(|| if info.loopback_active { "Recording mic + system audio…".into() } else { "Recording mic audio…".into() });
                            }
                            Err(msg) => self.toast(msg),
                        }
                    }
                }
                UiAction::MeetingStopAndSummarize => {
                    self.core.set_active_meeting_template(
                        (!self.meeting_ui.selected_template_id.trim().is_empty())
                            .then(|| self.meeting_ui.selected_template_id.clone()),
                    );
                    if let Err(msg) = self.core.stop_meeting() {
                        self.toast(msg);
                    }
                }
                UiAction::MeetingResummarize(id) => {
                    if let Some(note) = self.meeting_ui.notes.iter().find(|n| n.id == id) {
                        self.core.sync_meeting_note_meta(
                            id,
                            note.template_id.clone(),
                            Some(note.my_notes.clone()),
                        );
                    }
                    self.core
                        .benchmark_active
                        .store(self.benchmarker.is_active(), Ordering::Relaxed);
                    match self.core.resummarize_meeting(id) {
                        Ok(()) => {
                            self.sync_meetings_ui();
                            self.toast("Re-summarizing meeting…");
                        }
                        Err(msg) => self.toast(msg),
                    }
                }
                UiAction::MeetingCancel => {
                    let was_summarizing = self.meeting_ui.summarizing && !self.meeting_ui.active;
                    self.core.cancel_meeting();
                    self.sync_meetings_ui();
                    if was_summarizing {
                        self.toast("Canceled");
                    } else {
                        self.toast("Meeting recording canceled");
                    }
                }
                UiAction::MeetingDelete(id) => {
                    if let Ok(num) = id.parse::<u64>() {
                        if self.preview() {
                            self.meeting_ui.notes.retain(|n| n.id != num);
                            self.insights_dirty = true;
                        } else if self.core.delete_meeting(num) {
                            self.sync_meetings_ui();
                            self.toast("Deleted meeting note");
                        }
                    }
                }
                UiAction::MeetingCycleTurnSpeaker {
                    note_id,
                    seg_indices,
                } => {
                    if self.preview() {
                        if let Some(note) =
                            self.meeting_ui.notes.iter_mut().find(|n| n.id == note_id)
                        {
                            crate::meeting::cycle_note_turn_speaker(note, &seg_indices);
                        }
                    } else if self.core.cycle_meeting_turn_speaker(note_id, &seg_indices) {
                        self.sync_meetings_ui();
                    }
                }

                // History
                UiAction::ClearHistory => {
                    if self.core.phase() != Phase::Idle {
                        self.toast("Finish the current recording before clearing History.");
                    } else {
                        if !self.preview() {
                            if let Err(e) = storage::clear_history() {
                                self.toast(format!("Could not clear history: {e}"));
                                continue;
                            }
                        }
                        self.history.clear();
                        self.history_ui.confirm_clear = false;
                        self.history_ui.filter.clear();
                        self.history_ui.drill_query = false;
                        self.history_ui.clear_drill();
                        self.invalidate_history_cache();
                        self.invalidate_vocab_cache();
                        self.toast("History cleared");
                    }
                }

                // Settings
                UiAction::SetCommandHotkey(hk) => {
                    match crate::settings_bridge::validate_command_hotkey_choice(hk, &self.settings) {
                        Ok(clean) => self.settings.command_hotkey = clean,
                        Err(msg) => self.toast(msg),
                    }
                }
                UiAction::SetAssistantHotkey(hk) => {
                    match crate::settings_bridge::validate_assistant_hotkey_choice(hk, &self.settings) {
                        Ok(clean) => self.settings.assistant_hotkey = clean,
                        Err(msg) => self.toast(msg),
                    }
                }
                UiAction::SetAssistantEngine {
                    provider,
                    live_mode,
                } => {
                    self.settings.assistant_provider = provider;
                    self.settings.assistant_live_mode = live_mode;
                    self.settings_ui.voice_preview_error = None;
                    self.core.cancel_assistant_stream();
                    self.core.live.shutdown();
                    self.refresh_api_keys();
                }
                UiAction::SetAssistantLiveModel(m) => {
                    self.settings_ui.assistant_live_model_input = m.clone();
                    match crate::gemini_live::validate_live_model(&m) {
                        Ok(clean) => {
                            self.settings_ui.assistant_live_model_error = None;
                            if self.settings.assistant_live_model != clean {
                                self.settings.assistant_live_model = clean;
                                self.core.live.shutdown();
                            }
                        }
                        Err(err) => {
                            self.settings_ui.assistant_live_model_error = Some(err);
                        }
                    }
                }
                UiAction::SetAssistantLiveVoice(v) => {
                    match crate::gemini_live::validate_live_voice(&v) {
                        Ok(clean) => {
                            self.settings_ui.gemini_live_custom_voice_error = None;
                            self.settings_ui.gemini_live_custom_voice_input = clean.clone();
                            let is_builtin = clean.is_empty()
                                || crate::gemini_live::GEMINI_LIVE_VOICES
                                    .iter()
                                    .any(|(id, _)| id.eq_ignore_ascii_case(&clean));
                            let hint = if is_builtin {
                                String::new()
                            } else {
                                self.settings_ui
                                    .gemini_live_voices
                                    .iter()
                                    .find(|info| {
                                        if crate::gemini_live::is_opaque_voice_id(&clean) {
                                            info.id == clean
                                        } else {
                                            info.id.eq_ignore_ascii_case(&clean)
                                        }
                                    })
                                    .and_then(|info| {
                                        info.accent
                                            .as_deref()
                                            .or(info.language_code.as_deref())
                                    })
                                    .unwrap_or("")
                                    .to_owned()
                            };
                            if self.settings.assistant_live_voice != clean
                                || self.settings.assistant_live_voice_hint != hint
                            {
                                self.settings.assistant_live_voice = clean.clone();
                                self.settings.assistant_live_voice_hint = hint;
                                self.core.cancel_assistant_stream();
                                self.core.live.shutdown();
                            }
                            if is_builtin {
                                self.settings_ui.gemini_live_voice_verification = Some((
                                    clean,
                                    crate::gemini_live::LiveVoiceVerification::BuiltIn,
                                ));
                            } else if self.settings_ui.gemini_live_voices.iter().any(|info| {
                                if crate::gemini_live::is_opaque_voice_id(&clean) {
                                    info.id == clean
                                } else {
                                    info.id.eq_ignore_ascii_case(&clean)
                                }
                            }) {
                                self.settings_ui.gemini_live_voice_verification = Some((
                                    clean,
                                    crate::gemini_live::LiveVoiceVerification::VerifiedOnline,
                                ));
                            } else {
                                self.settings_ui.gemini_live_voice_verification = Some((
                                    clean.clone(),
                                    crate::gemini_live::LiveVoiceVerification::Unverified,
                                ));
                                if !self.preview() && self.settings.cloud_enabled {
                                    if let Some(api_key) = cleanup::provider_key(PromptProvider::Gemini) {
                                        let core = self.core.clone();
                                        let voice_check = clean.clone();
                                        let _ = std::thread::Builder::new()
                                            .name("gemini-voice-check".into())
                                            .spawn(move || {
                                                if let Ok(validated) =
                                                    crate::gemini_live::validate_live_voice_with_lookup(
                                                        &voice_check,
                                                        Some(crate::gemini_live::GEMINI_VOICES_API_URL),
                                                        Some(&api_key),
                                                    )
                                                {
                                                    core.emit(UiEvent::GeminiLiveVoiceVerified {
                                                        voice_id: voice_check,
                                                        verification: validated.verification,
                                                    });
                                                }
                                            });
                                    }
                                }
                            }
                        }
                        Err(err) => {
                            self.settings_ui.gemini_live_custom_voice_error = Some(err.clone());
                            self.toast(err);
                        }
                    }
                }
                UiAction::SetAssistantWindowsVoice(v) => {
                    match crate::tts::validate_windows_voice_id(&v) {
                        Ok(clean) => {
                            if self.settings.assistant_windows_voice != clean {
                                self.settings.assistant_windows_voice = clean;
                                self.core.stop_tts();
                            }
                        }
                        Err(err) => self.toast(err),
                    }
                }
                UiAction::SetAssistantElevenLabsVoice { id, name } => {
                    match crate::tts::validate_elevenlabs_voice_id(&id) {
                        Ok(clean) => {
                            let clean_name = crate::tts::sanitize_elevenlabs_voice_name(&name);
                            if self.settings.assistant_elevenlabs_voice != clean
                                || self.settings.assistant_elevenlabs_voice_name != clean_name
                            {
                                self.settings.assistant_elevenlabs_voice = clean;
                                self.settings.assistant_elevenlabs_voice_name = clean_name;
                                self.core.stop_tts();
                            }
                        }
                        Err(err) => self.toast(err),
                    }
                }
                UiAction::RefreshWindowsVoices => self.refresh_windows_voices(),
                UiAction::RefreshElevenLabsVoices => self.refresh_elevenlabs_voices_async(),
                UiAction::RefreshGeminiLiveVoices => self.refresh_gemini_live_voices_async(),
                UiAction::PreviewGeminiLiveVoice(voice) => {
                    self.core.live.stop_playback();
                    self.settings_ui.voice_preview_error = None;
                    if self.preview() {
                        continue;
                    }
                    if !self.settings.cloud_enabled {
                        self.core.stop_tts();
                        self.settings_ui.voice_preview_error =
                            Some("Turn on Paid cloud AI to preview Gemini Live voices.".into());
                        continue;
                    }
                    let Some(api_key) = cleanup::provider_key(PromptProvider::Gemini) else {
                        self.core.stop_tts();
                        self.settings_ui.voice_preview_error =
                            Some("Set GEMINI_API_KEY to preview Gemini Live voices.".into());
                        continue;
                    };
                    let model = self.settings.assistant_live_model.clone();
                    let c = self.core.clone();
                    self.core
                        .tts
                        .preview_gemini_live_voice(api_key, model, voice, move || c.repaint());
                }
                UiAction::PreviewWindowsVoice { id, name } => {
                    self.core.live.stop_playback();
                    self.settings_ui.voice_preview_error = None;
                    if !self.preview() {
                        let c = self.core.clone();
                        self.core
                            .tts
                            .preview_windows_voice(id, name, move || c.repaint());
                    }
                }
                UiAction::PreviewElevenLabsVoice {
                    id,
                    name,
                    preview_url,
                } => {
                    self.core.live.stop_playback();
                    self.settings_ui.voice_preview_error = None;
                    if !self.preview() {
                        let c = self.core.clone();
                        self.core.tts.preview_elevenlabs_voice(
                            id,
                            name,
                            preview_url,
                            self.settings.cloud_enabled,
                            move || c.repaint(),
                        );
                    }
                }
                UiAction::StopVoicePreview => {
                    self.settings_ui.voice_preview_error = None;
                    self.core.stop_tts();
                }
                UiAction::SetAssistantLocalModel(m) => {
                    self.settings.assistant_local_model = m;
                }
                UiAction::SetAssistantCaptureFullScreen(v) => {
                    self.settings.assistant_capture_full_screen = v;
                }
                UiAction::SetAssistantSpeakReply(v) => {
                    self.settings.assistant_speak_reply = v;
                    if !v {
                        self.core.stop_tts();
                        if !self.preview() {
                            zonos::supervisor().request_unload();
                        }
                    }
                }
                UiAction::SetAssistantTtsBackend(backend) => {
                    let (next_zonos, next_el) = match backend {
                        crate::ui::AssistantTtsBackend::Windows => (false, false),
                        crate::ui::AssistantTtsBackend::Zonos => (true, false),
                        crate::ui::AssistantTtsBackend::ElevenLabs => (false, true),
                    };
                    if self.settings.assistant_use_zonos != next_zonos
                        || self.settings.assistant_use_elevenlabs != next_el
                    {
                        self.core.stop_tts();
                        self.settings_ui.voice_preview_error = None;
                    }
                    self.settings.assistant_use_zonos = next_zonos;
                    self.settings.assistant_use_elevenlabs = next_el;
                    if !next_zonos && !self.preview() {
                        zonos::supervisor().request_unload();
                    }
                    if next_zonos {
                        if !self.preview() {
                            self.settings_ui.zonos_local_voices = zonos::list_local_zonos_voices(
                                &zonos::models_dir(),
                                zonos::voices_dir_override().as_deref(),
                            );
                        }
                        if !self.settings.assistant_zonos_url.trim().is_empty() {
                            self.refresh_zonos_status_async();
                        } else {
                            self.settings_ui.zonos_supervisor_status = zonos::supervisor().status();
                        }
                    } else if next_el {
                        self.refresh_api_keys();
                        if self.settings.cloud_enabled
                            && self.cached_elevenlabs_key
                            && !self.settings_ui.elevenlabs_voices_loaded
                        {
                            self.settings_ui.elevenlabs_voices_error = None;
                            self.refresh_elevenlabs_voices_async();
                        }
                    }
                }
                UiAction::SetAssistantZonosUrl(raw) => {
                    let _ = self.commit_zonos_url(raw);
                }
                UiAction::SetAssistantZonosVoice(voice) => {
                    let clean = voice.trim().to_owned();
                    if self.settings.assistant_zonos_voice != clean {
                        self.settings.assistant_zonos_voice = clean;
                        self.settings_ui.voice_preview_error = None;
                        if self.settings_ui.voice_preview_active.as_deref() == Some("zonos:stock") {
                            self.core.stop_tts();
                        }
                    }
                }
                UiAction::SetAssistantZonosStyle(style) => {
                    if self.settings.assistant_zonos_style != style {
                        self.settings.assistant_zonos_style = style;
                        self.settings_ui.voice_preview_error = None;
                        if self.settings_ui.voice_preview_active.as_deref() == Some("zonos:stock") {
                            self.core.stop_tts();
                        }
                    }
                }
                UiAction::SetAssistantZonosSpeed(speed) => {
                    let clamped = storage::clamp_zonos_speed(speed);
                    if (self.settings.assistant_zonos_speed - clamped).abs() > 1e-4 {
                        self.settings.assistant_zonos_speed = clamped;
                        self.settings_ui.voice_preview_error = None;
                        if self.settings_ui.voice_preview_active.as_deref() == Some("zonos:stock") {
                            self.core.stop_tts();
                        }
                    }
                }
                UiAction::RefreshZonosStatus => {
                    let pending = self.settings_ui.zonos_url_input.clone();
                    if self.commit_zonos_url(pending) {
                        self.refresh_zonos_status_async();
                    }
                }
                UiAction::PreviewZonosVoice => {
                    let pending = self.settings_ui.zonos_url_input.clone();
                    if !self.commit_zonos_url(pending) {
                        return;
                    }
                    self.core.live.stop_playback();
                    self.settings_ui.voice_preview_error = None;
                    if !self.preview() {
                        let url = self.settings.assistant_zonos_url.clone();
                        let voice = self.settings.assistant_zonos_voice.clone();
                        let style = self.settings.assistant_zonos_style;
                        let speed = self.settings.assistant_zonos_speed;
                        let idle = self.settings.local_ai_idle_unload_secs;
                        let c = self.core.clone();
                        self.core
                            .tts
                            .preview_zonos_voice(url, voice, style, speed, idle, move || c.repaint());
                    }
                }
                UiAction::UnloadZonosNow => {
                    self.core.stop_tts();
                    if !self.preview() {
                        zonos::supervisor().request_unload();
                    }
                    self.settings_ui.zonos_supervisor_status = zonos::supervisor().status();
                    self.toast("Zonos unloaded (0 MB VRAM)");
                }
                UiAction::SetMicrophone(mic) => self.settings.microphone = mic,
                UiAction::SetDestination(d) => self.settings.destination = d,
                UiAction::SetLivePreview(v) => self.settings.live_preview = v,
                UiAction::SetFloatingCard(v) => self.settings.floating_card = v,
                UiAction::SetSounds(v) => self.settings.sounds = v,
                UiAction::SetSoundPack(pack) => {
                    let normalized = pack.trim().to_ascii_lowercase();
                    if matches!(normalized.as_str(), "default" | "soft" | "crisp" | "minimal") {
                        self.settings.sound_pack = normalized;
                    }
                }
                UiAction::SetRestoreClipboard(v) => self.settings.restore_clipboard = v,
                UiAction::SetQuietMode(v) => self.settings.quiet_mode = v,
                UiAction::SetAutoPauseMedia(v) => self.settings.auto_pause_media = v,
                UiAction::SetAutoResumeMedia(v) => self.settings.auto_resume_media = v,
                UiAction::SetSpeechEngine(e) => {
                    if self.core.engine_loading() || matches!(self.snap.engine, EngineState::Loading) {
                        self.toast("Wait for the speech model to finish loading before switching the speech engine.");
                    } else if self.core.phase() != Phase::Idle
                        || self.core.meeting_active()
                        || self.core.file_import_active()
                        || self.benchmarker.is_active()
                    {
                        self.toast("Finish active dictation, meeting, audio import, or benchmark before switching the speech engine.");
                    } else {
                        self.settings.speech_engine = e;
                        self.persist();
                        self.invalidate_model_cache();
                        self.core.send(Cmd::ReloadEngine);
                    }
                }
                UiAction::SetSpeechLanguage(lang) => {
                    let normalized = storage::normalize_speech_language(&lang);
                    if self.settings.speech_language != normalized {
                        self.settings.speech_language = normalized.clone();
                        self.persist();
                    }
                    if self.core.file_import_active() {
                        self.toast("Speech language saved — applies after the current audio file finishes.");
                    }
                    self.core.send(Cmd::SetSpeechLanguage(normalized));
                }
                UiAction::SetCleanup(v) => {
                    self.settings.cleanup = v;
                    self.cached_diagnostics_summary = None;
                }
                UiAction::SetStyle(s) => self.settings.style = s,
                UiAction::SetLocalModel(m) => {
                    if self.settings.local_model != m {
                        self.cancel_tone_comparison();
                    }
                    self.settings.local_model = m;
                    self.invalidate_model_cache();
                }
                UiAction::RefreshModels => {
                    if !self.preview() {
                        self.refresh_local_models_async();
                    }
                    self.invalidate_model_cache();
                    self.toast("Refreshing local models…");
                }
                UiAction::InstallSpeechModel(id) => {
                    if self.core.meeting_active()
                        || self.core.file_import_active()
                        || self.benchmarker.is_active()
                    {
                        self.toast("Stop the active meeting, audio import, or benchmark before installing a speech model.");
                    } else {
                        let res = self.installer.start("speech", &id, self.settings.ollama_url.clone(), self.preview());
                        self.invalidate_model_cache();
                        if res["ok"].as_bool() != Some(true) {
                            self.toast(res["message"].as_str().unwrap_or("Could not start install"));
                        }
                    }
                }
                UiAction::InstallCleanupModel(id) => {
                    if self.core.meeting_active()
                        || self.core.file_import_active()
                        || self.benchmarker.is_active()
                    {
                        self.toast("Stop the active meeting, audio import, or benchmark before downloading an Ollama model.");
                    } else if !self.ollama_available && !self.preview() {
                        self.toast("Start Ollama first to download formatting models.");
                    } else {
                        let res = self.installer.start("cleanup", &id, self.settings.ollama_url.clone(), self.preview());
                        self.invalidate_model_cache();
                        if res["ok"].as_bool() != Some(true) {
                            self.toast(res["message"].as_str().unwrap_or("Could not start Ollama download"));
                        }
                    }
                }
                UiAction::SelectSpeechModel(id) => {
                    if self.core.engine_loading() || matches!(self.snap.engine, EngineState::Loading) {
                        self.toast("Wait for the speech model to finish loading before switching speech models.");
                    } else if self.core.phase() != Phase::Idle
                        || self.core.meeting_active()
                        || self.core.file_import_active()
                        || self.benchmarker.is_active()
                    {
                        self.toast("Finish active dictation, meeting, audio import, or benchmark before switching speech models.");
                    } else {
                        self.persist();
                        let ok = crate::settings_bridge::call(&self.core, "set_setting", &[json!("speech_model"), json!(id)])
                            == Some(json!(true));
                        if ok {
                            self.settings = self.core.settings.lock().unwrap().clone();
                            self.saved = self.settings.clone();
                            self.invalidate_vocab_cache();
                            self.invalidate_model_cache();
                            self.toast("Switched active speech model");
                        } else {
                            self.toast("Could not switch to that speech model.");
                        }
                    }
                }
                UiAction::CancelModelInstall => {
                    self.installer.cancel();
                    self.invalidate_model_cache();
                    self.toast("Install canceled");
                }
                UiAction::StartBenchmark => {
                    self.start_benchmark_target(models::BenchmarkTarget::AllWriting);
                }
                UiAction::StartSpeechBenchmark(id) => {
                    self.start_benchmark_target(models::BenchmarkTarget::Speech(id));
                }
                UiAction::StartBuiltInBenchmark(id) => {
                    self.start_benchmark_target(models::BenchmarkTarget::BuiltInWriting(id));
                }
                UiAction::StartOllamaBenchmark(id) => {
                    self.start_benchmark_target(models::BenchmarkTarget::OllamaWriting(id));
                }
                UiAction::CancelBenchmark => {
                    self.benchmarker.cancel();
                    self.invalidate_model_cache();
                    self.core
                        .benchmark_active
                        .store(self.benchmarker.is_active(), Ordering::Relaxed);
                    self.toast("Benchmark canceled");
                }
                UiAction::SetAutoAppTone(v) => self.settings.auto_app_tone = v,
                UiAction::AddAppToneRule { app, tone, source } => {
                    match crate::settings_bridge::upsert_app_tone_rule(
                        &mut self.settings.app_tone_rules,
                        &app,
                        tone,
                    ) {
                        Ok(()) => {
                            if source == crate::ui::ToneRuleSource::Style {
                                self.settings_ui.style_ui.exception_app_input.clear();
                                self.settings_ui.style_ui.exception_error = None;
                            }
                            self.toast(format!(
                                "{} -> {}",
                                app.trim(),
                                tone.ui_label()
                            ));
                        }
                        Err(e) => match source {
                            crate::ui::ToneRuleSource::Style => {
                                self.settings_ui.style_ui.exception_error = Some(e);
                            }
                            crate::ui::ToneRuleSource::History => self.toast(e),
                        },
                    }
                }
                UiAction::UpdateAppToneRule { index, tone } => {
                    if let Some(rule) = self.settings.app_tone_rules.get_mut(index) {
                        rule.tone = tone;
                        let app_name = rule.app.clone();
                        self.toast(format!(
                            "{app_name} -> {}",
                            tone.ui_label()
                        ));
                    }
                }
                UiAction::DeleteAppToneRule(idx) => {
                    if idx < self.settings.app_tone_rules.len() {
                        self.settings.app_tone_rules.remove(idx);
                    }
                }
                UiAction::DeleteSnippet(idx) => {
                    if idx < self.settings.snippets.len() {
                        let removed = self.settings.snippets.remove(idx);
                        self.dictionary_ui.last_removed = Some(
                            ui::DictionaryUndoRecord::RemovedSnippet {
                                index: idx,
                                snippet: removed,
                            },
                        );
                        self.insights_dirty = true;
                        if let Some(editing) = self.dictionary_ui.editing_snippet_idx {
                            if editing == idx {
                                self.dictionary_ui.clear_snippet_form();
                                self.dictionary_ui.snippet_composer_open = false;
                            } else if editing > idx {
                                self.dictionary_ui.editing_snippet_idx = Some(editing - 1);
                            }
                        }
                    }
                }
                UiAction::SetTheme(t) => self.settings.theme = t,
                UiAction::SetLayout(l) => self.settings.layout = l,
                UiAction::SetZoom(z) => {
                    let snapped = ((z.clamp(0.85, 1.60) * 20.0).round() / 20.0).clamp(0.85, 1.60);
                    self.settings.zoom = snapped;
                    self.settings_ui.zoom_draft = None;
                }
                UiAction::SetLanternStyle(style) => {
                    self.settings.lantern_style = style;
                    self.lantern.set_style(style);
                }
                UiAction::SetPromptTarget(t) => {
                    self.settings.prompt_target = t;
                    self.refresh_lab_project_preview(true);
                }
                UiAction::SetPromptEngine(p) => {
                    self.settings.prompt_engine = p;
                    self.refresh_lab_project_preview(true);
                }
                UiAction::SetPromptJudge(p) => {
                    self.settings.prompt_judge = p;
                    self.refresh_lab_project_preview(true);
                }
                UiAction::SetEngineLocalModel(m) => self.settings.engine_local_model = m,
                UiAction::SetJudgeLocalModel(m) => self.settings.judge_local_model = m,
                UiAction::SetCloudEnabled(v) => {
                    self.settings.cloud_enabled = v;
                    self.settings_ui.voice_preview_error = None;
                    if !v {
                        self.core.cancel_assistant_stream();
                        self.core.live.shutdown();
                    } else {
                        self.settings_ui.elevenlabs_voices_error = None;
                        self.settings_ui.gemini_live_voices_error = None;
                    }
                    self.refresh_lab_project_preview(true);
                }
                UiAction::SetClaudeModel(m) => {
                    self.settings_ui.claude_model_input = m.clone();
                    match storage::validate_claude_model(&m) {
                        Ok(clean) => {
                            self.settings_ui.claude_model_error = None;
                            let now = Instant::now();
                            match &mut self.pending_claude_model {
                                Some((val, deb)) => {
                                    *val = clean;
                                    deb.touch(now);
                                }
                                slot => *slot = Some((clean, DebouncedEdit::new(now))),
                            }
                        }
                        Err(err) => {
                            self.pending_claude_model = None;
                            self.settings_ui.claude_model_error = Some(err);
                        }
                    }
                }
                UiAction::FlushClaudeModel => {
                    self.flush_claude_model();
                }
                UiAction::SetOpenAiModel(m) => {
                    self.settings_ui.openai_model_input = m.clone();
                    match storage::validate_openai_model(&m) {
                        Ok(clean) => {
                            self.settings.openai_model = clean;
                            self.settings_ui.openai_model_error = None;
                        }
                        Err(err) => {
                            self.settings_ui.openai_model_error = Some(err);
                        }
                    }
                }
                UiAction::SetGeminiModel(m) => {
                    self.settings_ui.gemini_model_input = m.clone();
                    match storage::validate_gemini_model(&m) {
                        Ok(clean) => {
                            self.settings.gemini_model = clean;
                            self.settings_ui.gemini_model_error = None;
                        }
                        Err(err) => {
                            self.settings_ui.gemini_model_error = Some(err);
                        }
                    }
                }
                UiAction::ClearDrafts => {
                    self.cancel_active_lab_job();
                    self.clear_lab_unsaved_guards();
                    self.draft_change_stamp = self.draft_change_stamp.wrapping_add(1);
                    self.lab_app_context = None;
                    let res = self.workspace.call("clear_private_data", &[json!("workspace"), json!("DELETE")]);
                    if res.as_ref().and_then(|v| v.get("ok")).and_then(Value::as_bool) == Some(true) {
                        self.settings.lab_recent_folders.clear();
                        if !self.preview() {
                            self.persist();
                        }
                    }
                    self.lab_ui.draft.clear();
                    self.lab_ui.gaps_signature.clear();
                    self.lab_ui.custom_annotations.clear();
                    self.lab_ui.annotation_draft.clear();
                    self.lab_ui.expanded_annotations.clear();
                    self.lab_ui.floating_annotation = None;
                    self.lab_ui.draft_selection = None;
                    self.lab_ui.show_project_popover = false;
                    self.sync_lab_ui();
                    self.settings_ui.confirm_clear_drafts = false;
                    let msg = res
                        .as_ref()
                        .and_then(|v| v.get("message"))
                        .and_then(Value::as_str)
                        .unwrap_or("Drafts cleared");
                    self.toast(msg);
                }
                UiAction::ClearLogs => {
                    let clear_res = if self.preview() {
                        Ok(())
                    } else {
                        crate::settings_bridge::clear_log_files(&storage::data_dir())
                    };
                    self.pending_crash = None;
                    self.cached_diagnostics_summary = None;
                    self.diagnostics_disk_dirty = true;
                    self.settings_ui.confirm_clear_logs = false;
                    match clear_res {
                        Ok(()) => self.toast("App logs cleared"),
                        Err(err) => self.toast(err),
                    }
                }
                UiAction::CopyDiagnosticsReport => {
                    let report = crate::diagnostics::format_markdown_report(
                        &self.build_diagnostic_context(true),
                    );
                    match self.copy_diagnostics_report(report) {
                        Ok(()) => self.toast("Copied redacted diagnostics"),
                        Err(msg) => self.toast(msg),
                    }
                }
                UiAction::OpenBugReport | UiAction::OpenCrashReport => {
                    let is_crash = matches!(action, UiAction::OpenCrashReport);
                    if is_crash {
                        if let Some(crash) = self.pending_crash.take() {
                            if !self.preview() {
                                crate::diagnostics::mark_crash_seen(
                                    &storage::data_dir(),
                                    &crash.stamp,
                                );
                                self.diagnostics_disk_dirty = true;
                            }
                        }
                    }
                    let ctx_diag = self.build_diagnostic_context(true);
                    let kind = if is_crash {
                        crate::diagnostics::IssueKind::Crash
                    } else {
                        crate::diagnostics::IssueKind::Bug
                    };
                    let report = crate::diagnostics::format_markdown_report(&ctx_diag);
                    if self.preview() {
                        self.toast("Sample mode skips opening external links.");
                    } else {
                        let copy_res = self.copy_diagnostics_report(report);
                        let url = crate::diagnostics::build_github_issue_url(kind, &ctx_diag);
                        match crate::diagnostics::open_approved_github_url(&url) {
                            Ok(()) => match copy_res {
                                Ok(()) => self.toast(
                                    "Opened GitHub — redacted diagnostics copied to clipboard",
                                ),
                                Err(msg) => self.toast(format!("Opened GitHub ({msg})")),
                            },
                            Err(err) => self.toast(err),
                        }
                    }
                }
                UiAction::OpenFeatureFeedback => {
                    if self.preview() {
                        self.toast("Sample mode skips opening external links.");
                    } else {
                        let ctx_diag = self.build_diagnostic_context(false);
                        let url = crate::diagnostics::build_github_issue_url(
                            crate::diagnostics::IssueKind::Feature,
                            &ctx_diag,
                        );
                        match crate::diagnostics::open_approved_github_url(&url) {
                            Ok(()) => self.toast("Opened GitHub feedback form"),
                            Err(err) => self.toast(err),
                        }
                    }
                }
                UiAction::DismissCrashBanner => {
                    if let Some(crash) = self.pending_crash.take() {
                        if !self.preview() {
                            crate::diagnostics::mark_crash_seen(&storage::data_dir(), &crash.stamp);
                            self.diagnostics_disk_dirty = true;
                        }
                    }
                }
                UiAction::CheckAppUpdates => {
                    if self.preview() {
                        self.toast("Sample mode skips online update checks.");
                    } else {
                        self.updater.check_async(Duration::ZERO, false);
                    }
                }
                UiAction::InstallAppUpdate => {
                    if self.preview() {
                        self.toast("Sample mode cannot install updates.");
                    } else if let Err(msg) = self.can_safely_restart() {
                        self.toast(msg);
                    } else if let Err(err) = self.updater.start_download() {
                        self.toast(err);
                    }
                }
                UiAction::CancelAppUpdate => {
                    self.updater.cancel_or_postpone();
                    self.toast("Update canceled");
                }
                UiAction::DismissAppUpdate(ver) => {
                    self.updater.dismiss_banner(&ver);
                }
                UiAction::SetAutoCheckUpdates(v) => {
                    self.settings.auto_check_updates = v;
                }
                UiAction::OpenWhatsNew => {
                    self.whats_new_slide = 0;
                    self.show_whats_new = true;
                }
                UiAction::WhatsNewStartWalkthrough => {
                    self.dismiss_whats_new();
                    if !self.settings.dictation_only {
                        let ver = crate::release_notes::current().version;
                        if let Some(nav) = self.tour_state.start_release_tour(ver) {
                            self.apply_tour_nav(nav);
                        }
                    }
                }
                UiAction::OpenReleaseNotesUrl(ver) => {
                    if self.preview() {
                        self.toast("Sample mode skips opening external links.");
                    } else {
                        let url = crate::release_notes::release_url(&ver);
                        if let Err(err) = crate::diagnostics::open_approved_github_url(&url) {
                            self.toast(err);
                        }
                    }
                }

                // Hotkey modal
                UiAction::HotkeyModalCaptureKey(val) => {
                    let (level, msg) = self.assess_hotkey_for_slot(self.hotkey_modal.target, &val);
                    self.hotkey_modal.captured_value = val.clone();
                    self.hotkey_modal.captured_label = format_hotkey_label(&val);
                    self.hotkey_modal.warning_level = level.to_owned();
                    self.hotkey_modal.warning_message = msg;
                }
                UiAction::HotkeyModalBeginController => {
                    let connected = if self.preview() { [None; 4] } else { crate::controller::read() };
                    if connected.iter().all(Option::is_none) {
                        self.hotkey_modal.controller_mode = false;
                        self.hotkey_modal.listening = true;
                        self.hotkey_modal.warning_level = "blocked".into();
                        self.hotkey_modal.warning_message = "Connect an Xbox-compatible controller and try again.".into();
                    } else if let Some((token, _)) = &self.hotkey_lease {
                        *self.core.controller_capture.lock().unwrap() =
                            Some(crate::controller::Capture::new(token.clone(), connected));
                        self.hotkey_modal.controller_mode = true;
                        self.hotkey_modal.listening = false;
                        self.hotkey_modal.warning_level = "clear".into();
                        self.hotkey_modal.warning_message = "Press any button on your controller…".into();
                    }
                }
                UiAction::HotkeyModalApply(val) => {
                    let (level, msg) = self.assess_hotkey_for_slot(self.hotkey_modal.target, &val);
                    if level == "blocked" {
                        self.hotkey_modal.warning_level = level.to_owned();
                        self.hotkey_modal.warning_message = msg;
                        continue;
                    }
                    let target = self.hotkey_modal.target;
                    self.persist();
                    let saved = winput::save_hotkey_for_slot(&self.core, target, &val, true);
                    self.cancel_hotkey_modal();
                    if saved {
                        self.settings = self.core.settings.lock().unwrap().clone();
                        self.saved = self.settings.clone();
                        let prefix = match target {
                            crate::settings_bridge::HotkeySlot::CleanDictation => {
                                "Dictate, Clean & Paste hotkey set to"
                            }
                            _ => "Dictate & Paste hotkey set to",
                        };
                        self.toast(format!("{prefix} {}", format_hotkey_label(&val)));
                    } else {
                        self.toast("Could not save that hotkey.");
                    }
                }
                UiAction::HotkeyModalClear => {
                    if self.hotkey_modal.target == crate::settings_bridge::HotkeySlot::CleanDictation {
                        self.persist();
                        let cleared = winput::clear_clean_hotkey(&self.core);
                        self.cancel_hotkey_modal();
                        if cleared {
                            self.settings = self.core.settings.lock().unwrap().clone();
                            self.saved = self.settings.clone();
                            self.toast("Cleared Dictate, Clean & Paste hotkey");
                        } else {
                            self.toast("Could not clear that hotkey.");
                        }
                    }
                }
                UiAction::HotkeyModalCancel => {
                    self.cancel_hotkey_modal();
                }

                // Wave 3/4 Navigation
                UiAction::GoInsightsTab(tab) => {
                    if tab != InsightsTab::History {
                        self.history_ui.confirm_clear = false;
                        self.history_ui.clear_drill();
                    }
                    self.insights_ui.tab = tab;
                    self.switch_page(Page::Insights);
                }
                UiAction::GoDictionaryTab(tab) => {
                    self.dictionary_ui.tab = tab;
                    self.switch_page(Page::Dictionary);
                }
                UiAction::GoSettingsSection(section) => {
                    self.settings_ui.section = section;
                    self.settings_ui.voice_modal = 0;
                    self.settings_ui.screen_assistant_open = false;
                    self.settings_ui.compact_nav_open = false;
                    self.settings_ui.filter.clear();
                    self.switch_page(Page::Settings);
                }
                UiAction::ToggleSidebarCollapsed => self.toggle_sidebar(ctx),
                UiAction::SetSidebarCollapsed(collapsed) => self.settings.sidebar_collapsed = collapsed,
                UiAction::JumpToMeeting {
                    meeting_id,
                    timestamp_secs,
                } => {
                    self.meeting_ui.filter.clear();
                    self.meeting_ui.selected_meeting_id = Some(meeting_id);
                    self.meeting_ui.expanded_transcripts.insert(meeting_id.to_string());
                    self.meeting_ui.jump_to_timestamp_secs = timestamp_secs;
                    self.switch_page(Page::Meetings);
                }
                UiAction::JumpToScratchNote(note_id) => {
                    if self.scratchpad.get(note_id).is_some() {
                        self.scratchpad_ui.selected_note_id = Some(note_id);
                        self.sync_selected_scratchpad_editor();
                    }
                    self.switch_page(Page::Scratchpad);
                }

                // Guided Tour, Info Cards, Setup Checklist & Mic Quiz
                UiAction::TourStart => {
                    if !self.settings.dictation_only {
                        let nav = self.tour_state.start_guided();
                        self.apply_tour_nav(nav);
                    }
                }
                UiAction::TourNext => {
                    if let Some(nav) = self.tour_state.next() {
                        self.apply_tour_nav(nav);
                    }
                }
                UiAction::TourPrev => {
                    if let Some(nav) = self.tour_state.prev() {
                        self.apply_tour_nav(nav);
                    }
                }
                UiAction::TourSkip => {
                    self.tour_state.skip();
                    self.tour_registry.clear_reveal();
                }
                UiAction::TourFinish => {
                    self.tour_state.finish();
                    self.tour_registry.clear_reveal();
                }
                UiAction::TourSpotlight(target) => {
                    if !self.settings.dictation_only {
                        let nav = self.tour_state.spotlight_target(&target);
                        self.apply_tour_nav(nav);
                    }
                }
                UiAction::TourLoadLabSample => {
                    if !self.settings.dictation_only {
                        if !self.lab_ui.draft.trim().is_empty() {
                            self.toast("Keeping your current draft");
                        } else if self.workspace.is_read_only() {
                            let cur = self.lab_ui.draft.clone();
                            let msg = self.lab_save_failure_message(&cur);
                            self.lab_ui.error = Some(msg);
                        } else {
                            let sample = ui::dictate_lab::LAB_SAMPLE_PROMPT.to_owned();
                            self.draft_change_stamp = self.draft_change_stamp.wrapping_add(1);
                            self.lab_app_context = None;
                            self.clear_lab_unsaved_guards();
                            if self.save_lab_text(&sample) {
                                self.lab_ui.draft = sample;
                                self.lab_ui.clear_draft_ephemeral(true);
                                self.sync_lab_ui();
                                self.toast("Loaded sample prompt — try Engineer or Check");
                            }
                        }
                    }
                }
                UiAction::DismissInfoBanner(id) => {
                    if !self.settings.dismissed_banners.iter().any(|x| x == &id) {
                        self.settings.dismissed_banners.push(id);
                    }
                }
                UiAction::RestoreAllInfoBanners => {
                    self.settings.dismissed_banners.clear();
                    self.toast("Restored all Home tip cards");
                }
                UiAction::ChecklistComplete(id) => {
                    if self.checklist.mark_done(&id) {
                        self.checklist.sync_to_settings(&mut self.settings);
                    }
                }
                UiAction::ChecklistSkip(id) => {
                    if self.checklist.mark_skipped(&id) {
                        self.checklist.sync_to_settings(&mut self.settings);
                    }
                }
                UiAction::ChecklistUndo(id) => {
                    if self.checklist.undo(&id) {
                        self.checklist.sync_to_settings(&mut self.settings);
                    }
                }
                UiAction::ChecklistDismiss => {
                    self.checklist.dismiss();
                    self.checklist.sync_to_settings(&mut self.settings);
                }
                UiAction::ChecklistRestore => {
                    self.checklist.restore();
                    self.checklist.sync_to_settings(&mut self.settings);
                }
                UiAction::ChecklistReset => {
                    for milestone in CHECKLIST_MILESTONES {
                        self.checklist.undo(milestone.id);
                    }
                    self.checklist.restore();
                    self.checklist.sync_to_settings(&mut self.settings);
                    self.persist();
                }
                UiAction::ChecklistOpenItem(id) => {
                    if id == "mic_quiz" {
                        self.mic_quiz.open_with_mic(self.settings.microphone.clone());
                        self.switch_page(Page::Dictate);
                    } else if let Some(m) = CHECKLIST_MILESTONES.iter().find(|m| m.id == id) {
                        if let Some(sec) = m.settings_section {
                            self.settings_ui.section = sec;
                            self.settings_ui.filter.clear();
                        }
                        self.switch_page(m.page);
                        if let Some(target) = m.spotlight_target {
                            let nav = self.tour_state.spotlight_target(target);
                            self.apply_tour_nav(nav);
                        }
                    }
                }
                UiAction::MicQuizOpen => {
                    self.mic_quiz.open_with_mic(self.settings.microphone.clone());
                }
                UiAction::MicQuizClose => {
                    self.mic_quiz.close();
                    self.stop_mic_quiz_monitor();
                }
                UiAction::MicQuizSelectMic(mic) => {
                    self.mic_quiz.selected_mic = mic;
                    self.mic_quiz.error = None;
                    if self.mic_quiz.sampling {
                        self.start_mic_quiz_monitor();
                    }
                }
                UiAction::MicQuizStartNoiseFloor => {
                    self.mic_quiz.begin_noise_floor();
                    self.start_mic_quiz_monitor();
                }
                UiAction::MicQuizStartWhisperTest => {
                    self.mic_quiz.begin_whisper_test();
                    self.start_mic_quiz_monitor();
                }
                UiAction::MicQuizFinishWhisperTest => {
                    self.mic_quiz.finish_whisper_test();
                    self.stop_mic_quiz_monitor();
                }
                UiAction::MicQuizApplyRecommendations => {
                    self.settings.microphone = self.mic_quiz.selected_mic.clone();
                    self.settings.quiet_mode = self.mic_quiz.recommended_quiet_mode;
                    self.mic_quiz.applied = true;
                    self.mic_quiz.close();
                    self.stop_mic_quiz_monitor();
                    self.checklist.mark_done("mic_quiz");
                    self.checklist.sync_to_settings(&mut self.settings);
                    self.toast(if self.settings.quiet_mode {
                        "Applied mic & Quiet Mode ON"
                    } else {
                        "Applied mic & standard dictation mode"
                    });
                }

                // Call Auto-Detect
                UiAction::CallRecordNow => {
                    if let Ok(mut g) = self.call_detect_shared.lock() {
                        g.dismiss_requested = true;
                        g.active_call = None;
                    }
                    self.call_banner.detected = None;
                    self.switch_page(Page::Meetings);
                    self.handle_actions(ctx, vec![UiAction::MeetingStart]);
                }
                UiAction::CallSnooze30m => {
                    if let Ok(mut g) = self.call_detect_shared.lock() {
                        g.snooze_requested = true;
                        g.active_call = None;
                    }
                    self.call_banner.detected = None;
                    self.call_banner.snoozed_until_label = Some("Snoozed 30m".into());
                    self.toast("Call auto-detect snoozed for 30 minutes");
                }
                UiAction::CallDismiss => {
                    if let Ok(mut g) = self.call_detect_shared.lock() {
                        g.dismiss_requested = true;
                        g.active_call = None;
                    }
                    self.call_banner.detected = None;
                }

                // Meetings Upgrades
                UiAction::MeetingSetFolder { note_id, folder_id } => {
                    if let Some(note) = self.meeting_ui.notes.iter_mut().find(|n| n.id == note_id) {
                        note.folder_id = folder_id;
                        if !self.preview() {
                            if let Err(e) = crate::meeting::save_meetings(&self.meeting_ui.notes) {
                                self.push_storage_warning(format!("Could not save meeting folder: {e}"));
                            }
                        }
                    }
                }
                UiAction::MeetingSetTemplate {
                    note_id,
                    template_id,
                } => {
                    self.core
                        .sync_meeting_note_meta(note_id, Some(template_id.clone()), None);
                    if let Some(note) = self.meeting_ui.notes.iter_mut().find(|n| n.id == note_id) {
                        note.template_id = Some(template_id);
                        if !self.preview() {
                            if let Err(e) = crate::meeting::save_meetings(&self.meeting_ui.notes) {
                                self.push_storage_warning(format!("Could not save meeting template: {e}"));
                            }
                        }
                    }
                }
                UiAction::MeetingToggleActionItem {
                    note_id,
                    item_index,
                } => {
                    if let Some(note) = self.meeting_ui.notes.iter_mut().find(|n| n.id == note_id) {
                        let _ = note.toggle_action_item(item_index);
                        if !self.preview() {
                            let _ = crate::meeting::save_meetings(&self.meeting_ui.notes);
                        }
                        self.refresh_unified_tasks();
                    }
                }
                UiAction::MeetingRenameSpeaker {
                    note_id,
                    default_label,
                    display_name,
                } => {
                    if let Some(note) = self.meeting_ui.notes.iter_mut().find(|n| n.id == note_id) {
                        let clean = display_name.trim().to_owned();
                        if clean.is_empty() {
                            note.speaker_names.remove(&default_label);
                        } else {
                            note.speaker_names.insert(default_label, clean);
                        }
                        if !self.preview() {
                            let _ = crate::meeting::save_meetings(&self.meeting_ui.notes);
                        }
                    }
                    self.meeting_ui.renaming_speaker = None;
                }
                UiAction::MeetingRunSkill { note_id, skill_id } => {
                    let note = self
                        .meeting_ui
                        .notes
                        .iter()
                        .find(|n| n.id == note_id)
                        .cloned();
                    let skill = self
                        .meeting_skills
                        .iter()
                        .find(|s| s.id == skill_id)
                        .cloned();
                    if let (Some(note), Some(skill)) = (note, skill) {
                        if self.preview() {
                            self.meeting_ui.skill_output = Some((
                                skill.name,
                                format!("Preview output for {} on \"{}\".", skill.id, note.title),
                            ));
                        } else {
                            let prompt = meeting_qa::build_skill_prompt(&skill, &note);
                            let settings = self.settings.clone();
                            let skill_name = skill.name.clone();
                            let (tx, rx) = std::sync::mpsc::sync_channel(1);
                            let repaint_ctx = ctx.clone();
                            self.meeting_ui.skill_running = true;
                            self.skill_rx = Some(rx);
                            let _ = std::thread::Builder::new()
                                .name("meeting-skill".into())
                                .spawn(move || {
                                    let res = run_local_text_prompt(
                                        &settings,
                                        &prompt.system,
                                        &prompt.user,
                                        900,
                                        Duration::from_secs(45),
                                    )
                                    .or_else(|_| {
                                        Ok(format!(
                                            "{}\n\n(Built-in local AI is not installed yet — showing meeting summary excerpt:\n{})",
                                            skill_name, note.summary
                                        ))
                                    });
                                    let _ = tx.send((skill_name, res));
                                    repaint_ctx.request_repaint();
                                });
                        }
                    }
                }
                UiAction::MeetingAsk {
                    meeting_id,
                    question,
                } => {
                    let q = question.trim().to_owned();
                    if !q.is_empty() {
                        self.core.ask_meeting(meeting_id, q);
                        self.meeting_qa = self.core.meeting_qa_snapshot();
                    }
                }
                UiAction::MeetingAddCustomTemplate {
                    name,
                    sections,
                    instructions,
                } => {
                    let clean_name = name.trim().to_owned();
                    if !clean_name.is_empty() {
                        let mut custom = if self.preview() {
                            Vec::new()
                        } else {
                            meeting_qa::load_custom_templates()
                        };
                        let id = format!(
                            "custom-{}",
                            clean_name
                                .to_ascii_lowercase()
                                .chars()
                                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                                .collect::<String>()
                                .trim_matches('-')
                        );
                        custom.push(MeetingTemplate {
                            id: if id == "custom-" {
                                format!("custom-{}", storage::now_stamp().1)
                            } else {
                                id
                            },
                            name: clean_name,
                            description: "Custom summary template".into(),
                            sections,
                            instructions: instructions.trim().to_owned(),
                            builtin: false,
                        });
                        if !self.preview() {
                            let _ = meeting_qa::save_custom_templates(&custom);
                            self.meeting_templates = meeting_qa::all_templates();
                        } else {
                            let mut all = meeting_qa::builtin_templates();
                            all.extend(custom);
                            self.meeting_templates = all;
                        }
                        self.meeting_ui.custom_template_open = false;
                        self.meeting_ui.custom_template_name.clear();
                        self.meeting_ui.custom_template_sections.clear();
                        self.meeting_ui.custom_template_instructions.clear();
                        self.toast("Saved custom meeting template");
                    }
                }
                UiAction::MeetingDeleteCustomTemplate(id) => {
                    if !self.preview() {
                        let mut custom = meeting_qa::load_custom_templates();
                        custom.retain(|t| t.id != id);
                        let _ = meeting_qa::save_custom_templates(&custom);
                        self.meeting_templates = meeting_qa::all_templates();
                    } else {
                        self.meeting_templates.retain(|t| t.id != id || t.builtin);
                    }
                }

                // Scratchpad & Folders
                UiAction::FolderCreate {
                    name,
                    scope,
                    color_slot,
                } => match self.folders.create_folder(&name, scope, color_slot) {
                    Ok(folder) => {
                        let label = folder.name.clone();
                        if !self.preview() {
                            if let Err(e) = scratchpad::save_folders(&self.folders) {
                                self.push_storage_warning(format!("Could not save folders: {e}"));
                            }
                        }
                        self.scratchpad_ui.new_folder_name.clear();
                        self.scratchpad_ui.show_folder_creator = false;
                        self.scratchpad_ui.error = None;
                        self.toast(format!("Created folder “{label}”"));
                    }
                    Err(e) => {
                        self.scratchpad_ui.error = Some(e);
                    }
                },
                UiAction::FolderRename { id, name } => {
                    match self.folders.rename_folder(&id, &name) {
                        Ok(()) => {
                            if !self.preview() {
                                let _ = scratchpad::save_folders(&self.folders);
                            }
                            self.scratchpad_ui.error = None;
                        }
                        Err(e) => self.scratchpad_ui.error = Some(e),
                    }
                }
                UiAction::FolderDelete(id) => {
                    if self.folders.delete_folder(&id) {
                        self.scratchpad.unassign_folder(&id);
                        if self.scratchpad_ui.selected_folder_id.as_deref() == Some(id.as_str()) {
                            self.scratchpad_ui.selected_folder_id = None;
                        }
                        if self.meeting_ui.selected_folder_id.as_deref() == Some(id.as_str()) {
                            self.meeting_ui.selected_folder_id = None;
                        }
                        let mut meetings_changed = false;
                        for note in &mut self.meeting_ui.notes {
                            if note.folder_id.as_deref() == Some(id.as_str()) {
                                note.folder_id = None;
                                meetings_changed = true;
                            }
                        }
                        if !self.preview() {
                            let _ = scratchpad::save_folders(&self.folders);
                            let _ = scratchpad::save_scratchpad(&self.scratchpad);
                            if meetings_changed {
                                let _ = crate::meeting::save_meetings(&self.meeting_ui.notes);
                            }
                        }
                    }
                }
                UiAction::ScratchpadCreate { folder_id } => {
                    let now_unix = storage::now_unix();
                    let note = self
                        .scratchpad
                        .create_note("", "", folder_id, "manual", now_unix);
                    let id = note.id;
                    if !self.preview() {
                        let _ = scratchpad::save_scratchpad(&self.scratchpad);
                    }
                    self.scratchpad_ui.selected_note_id = Some(id);
                    self.sync_selected_scratchpad_editor();
                    self.refresh_unified_tasks();
                }
                UiAction::ScratchpadSelect(id) => {
                    if self.scratchpad.get(id).is_some() {
                        self.scratchpad_ui.selected_note_id = Some(id);
                        self.sync_selected_scratchpad_editor();
                    }
                }
                UiAction::ScratchpadUpdate { id, title, body } => {
                    let now_unix = storage::now_unix();
                    if self.scratchpad.update_note(id, &title, &body, None, now_unix) {
                        if !self.preview() {
                            let _ = scratchpad::save_scratchpad(&self.scratchpad);
                        }
                        self.scratchpad_ui.dirty = false;
                        self.refresh_unified_tasks();
                    }
                }
                UiAction::ScratchpadDelete(id) => {
                    if self.scratchpad.delete_note(id) {
                        if !self.preview() {
                            let _ = scratchpad::save_scratchpad(&self.scratchpad);
                        }
                        if self.scratchpad_ui.selected_note_id == Some(id) {
                            self.scratchpad_ui.selected_note_id = None;
                            self.sync_selected_scratchpad_editor();
                        }
                        self.refresh_unified_tasks();
                    }
                }
                UiAction::ScratchpadTogglePin(id) => {
                    if self.scratchpad.toggle_pin(id).is_some() && !self.preview() {
                        let _ = scratchpad::save_scratchpad(&self.scratchpad);
                    }
                }
                UiAction::ScratchpadMoveFolder { id, folder_id } => {
                    if self.scratchpad.move_to_folder(id, folder_id) && !self.preview() {
                        let _ = scratchpad::save_scratchpad(&self.scratchpad);
                    }
                }
                UiAction::ScratchpadRestoreVersion { id, version_index } => {
                    let now_unix = storage::now_unix();
                    if self.scratchpad.restore_version(id, version_index, now_unix) {
                        if !self.preview() {
                            let _ = scratchpad::save_scratchpad(&self.scratchpad);
                        }
                        self.sync_selected_scratchpad_editor();
                        self.refresh_unified_tasks();
                        self.toast("Restored note snapshot");
                    }
                }
                UiAction::ScratchpadSendToLab(id) => {
                    if let Some(note) = self.scratchpad.get(id).cloned() {
                        let _ = self.send_text_to_lab(
                            note.body,
                            "Sent Scratchpad note to Prompt Lab",
                            "Prompt Lab is read-only. Copy the note instead.",
                            "Could not save your current Prompt Lab draft.",
                            "Could not archive your current Prompt Lab draft.",
                        );
                    }
                }
                UiAction::ScratchpadRunTransform { note_id, recipe_id } => {
                    self.request_scratchpad_transform(ctx, note_id, recipe_id);
                }
                UiAction::ScratchpadExportMarkdown(id) => {
                    if let Some(note) = self.scratchpad.get(id) {
                        let folder_name = note
                            .folder_id
                            .as_deref()
                            .and_then(|fid| self.folders.find(fid))
                            .map(|f| f.name.as_str());
                        let md = scratchpad::export_markdown(note, folder_name);
                        self.handle_actions(
                            ctx,
                            vec![UiAction::CopyText(md, "Copied Markdown note")],
                        );
                    }
                }

                // Unified Tasks
                UiAction::TaskAdd {
                    text,
                    priority,
                    due_date,
                } => {
                    let now_unix = storage::now_unix();
                    match self.tasks_store.add_task(&text, priority, due_date, now_unix) {
                        Ok(_) => {
                            if !self.preview() {
                                let _ = tasks::save_tasks(&self.tasks_store);
                            }
                            self.tasks_ui.new_task_text.clear();
                            self.tasks_ui.new_task_due.clear();
                            self.tasks_ui.error = None;
                            self.refresh_unified_tasks();
                        }
                        Err(e) => self.tasks_ui.error = Some(e),
                    }
                }
                UiAction::TaskToggle(key) => {
                    let now_unix = storage::now_unix();
                    if tasks::toggle_task_by_key(
                        &key,
                        &mut self.tasks_store,
                        &mut self.scratchpad,
                        &mut self.meeting_ui.notes,
                        now_unix,
                    )
                    .is_some()
                    {
                        if !self.preview() {
                            if key.starts_with("manual:") {
                                let _ = tasks::save_tasks(&self.tasks_store);
                            } else if key.starts_with("scratch:") {
                                let _ = scratchpad::save_scratchpad(&self.scratchpad);
                                self.sync_selected_scratchpad_editor();
                            } else if key.starts_with("meeting:") {
                                let _ = crate::meeting::save_meetings(&self.meeting_ui.notes);
                            }
                        }
                        self.refresh_unified_tasks();
                    }
                }
                UiAction::TaskSetPriority { id, priority } => {
                    if self.tasks_store.set_priority(id, priority) {
                        if !self.preview() {
                            let _ = tasks::save_tasks(&self.tasks_store);
                        }
                        self.refresh_unified_tasks();
                    }
                }
                UiAction::TaskSetDueDate { id, due_date } => {
                    if self.tasks_store.set_due_date(id, due_date) {
                        if !self.preview() {
                            let _ = tasks::save_tasks(&self.tasks_store);
                        }
                        self.refresh_unified_tasks();
                    }
                }
                UiAction::TaskDelete(id) => {
                    if self.tasks_store.delete_standalone(id) {
                        if !self.preview() {
                            let _ = tasks::save_tasks(&self.tasks_store);
                        }
                        self.refresh_unified_tasks();
                    }
                }

                // Insights & Voice Profile
                UiAction::VoiceProfileGenerateNarrative => {
                    self.refresh_insights_cache();
                    if self.preview() {
                        self.voice_profile_cache.narrative =
                            "Sample Voice Profile narrative: crisp, structured dictation with strong technical cadence."
                                .into();
                        self.toast("Generated Voice Profile narrative");
                    } else {
                        let (sys, usr) = voice_profile::build_narrative_prompt(&self.voice_profile);
                        let settings = self.settings.clone();
                        let (tx, rx) = std::sync::mpsc::sync_channel(1);
                        let repaint_ctx = ctx.clone();
                        self.insights_ui.generating_narrative = true;
                        self.insights_ui.narrative_error = None;
                        self.narrative_rx = Some(rx);
                        let _ = std::thread::Builder::new()
                            .name("voice-profile-narrative".into())
                            .spawn(move || {
                                let res = run_local_text_prompt(
                                    &settings,
                                    &sys,
                                    &usr,
                                    260,
                                    Duration::from_secs(30),
                                );
                                let _ = tx.send(res);
                                repaint_ctx.request_repaint();
                            });
                    }
                }
                UiAction::InsightsExportCardPng => {
                    self.refresh_insights_cache();
                    match insights::render_insights_card_png(
                        &self.insights_report,
                        &self.voice_profile,
                    ) {
                        Ok(bytes) => {
                            if self.preview() {
                                self.insights_ui.export_status =
                                    Some(format!("Preview card ready ({} bytes)", bytes.len()));
                                self.toast("Rendered blueprint share card");
                            } else {
                                let dest = storage::data_dir().join("insights-card.png");
                                match storage::atomic_write(&dest, &bytes) {
                                    Ok(()) => {
                                        let label = redacted_data_dir_label(&dest);
                                        self.insights_ui.export_status =
                                            Some(format!("Saved to {label}"));
                                        self.toast(format!("Saved share card to {label}"));
                                    }
                                    Err(e) => {
                                        self.insights_ui.export_status =
                                            Some(format!("Could not save PNG: {e}"));
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            self.insights_ui.export_status = Some(e);
                        }
                    }
                }
                UiAction::InsightsSetCategoryFilter(cat) => {
                    if self.insights_ui.category_filter != cat {
                        self.insights_ui.category_filter = cat;
                        self.insights_ui.vocab_undo = None;
                        self.insights_ui.vocab_session_reviewed = 0;
                        self.insights_dirty = true;
                    }
                }
                UiAction::InsightsSetWindowDays(days) => {
                    let norm = match days {
                        7 => 7,
                        0 => 0,
                        _ => 30,
                    };
                    if self.insights_ui.range_days != norm {
                        self.insights_ui.range_days = norm;
                        self.insights_ui.vocab_undo = None;
                        self.insights_ui.vocab_session_reviewed = 0;
                        self.insights_dirty = true;
                    }
                }
                UiAction::InsightsDrillHistory {
                    day,
                    category,
                    fixes_only,
                    query,
                } => {
                    if let Some(d) = day.as_deref() {
                        self.history_ui.collapsed_groups.remove(d);
                    } else {
                        self.history_ui.collapsed_groups.clear();
                    }
                    self.history_ui.day_filter = day;
                    self.history_ui.category_filter = category;
                    self.history_ui.fixes_only = fixes_only;
                    self.history_ui.filter = query.unwrap_or_default();
                    self.history_ui.drill_query = !self.history_ui.filter.trim().is_empty();
                    self.history_ui.display_limit = 0;
                    self.history_ui.selected_group = None;
                    self.history_ui.jump_target = None;
                    self.insights_ui.tab = InsightsTab::History;
                    self.switch_page(Page::Insights);
                }
                UiAction::VocabTriageAccept(cand) => {
                    if let Some(sugg_id) = cand.suggestion_id {
                        match self.try_mutate_dictionary(|store| {
                            let cloned = store
                                .suggestions
                                .iter()
                                .find(|s| s.id == sugg_id)
                                .cloned();
                            let entry_id = store.accept_suggestion(sugg_id)?;
                            Ok((entry_id, cloned))
                        }) {
                            Ok((entry_id, cloned)) => {
                                let term_lower = cand.term.to_lowercase();
                                self.settings
                                    .vocab_dismissed
                                    .retain(|w| w.to_lowercase() != term_lower);
                                self.insights_ui.vocab_undo = cloned.map(|suggestion| {
                                    crate::ui::VocabTriageUndoRecord::AcceptedSuggestion {
                                        entry_id,
                                        suggestion,
                                    }
                                });
                                self.insights_ui.vocab_session_reviewed =
                                    self.insights_ui.vocab_session_reviewed.saturating_add(1);
                                self.checklist.mark_done("dict_or_snippet");
                                self.checklist.sync_to_settings(&mut self.settings);
                                self.sync_vocab_from_dictionary(true);
                                self.toast(format!("Added “{}” to Dictionary", cand.term));
                            }
                            Err(msg) => {
                                self.insights_dirty = true;
                                self.toast(msg);
                            }
                        }
                    } else {
                        match self.try_mutate_dictionary(|store| {
                            store.add_entry("", &cand.term, false, DictSource::Manual)
                        }) {
                            Ok(entry_id) => {
                                let term_lower = cand.term.to_lowercase();
                                let before_len = self.settings.vocab_dismissed.len();
                                self.settings
                                    .vocab_dismissed
                                    .retain(|w| w.to_lowercase() != term_lower);
                                let was_dismissed = self.settings.vocab_dismissed.len() < before_len;
                                self.insights_ui.vocab_undo = Some(
                                    crate::ui::VocabTriageUndoRecord::AddedTerm {
                                        entry_id,
                                        term: cand.term.clone(),
                                        was_dismissed,
                                    },
                                );
                                self.insights_ui.vocab_session_reviewed =
                                    self.insights_ui.vocab_session_reviewed.saturating_add(1);
                                self.checklist.mark_done("dict_or_snippet");
                                self.checklist.sync_to_settings(&mut self.settings);
                                self.sync_vocab_from_dictionary(true);
                                self.toast(format!("Added “{}” to Dictionary", cand.term));
                            }
                            Err(msg) => self.toast(msg),
                        }
                    }
                }
                UiAction::VocabTriageDismiss(cand) => {
                    if let Some(sugg_id) = cand.suggestion_id {
                        match self.try_mutate_dictionary(|store| {
                            let cloned = store
                                .suggestions
                                .iter()
                                .find(|s| s.id == sugg_id)
                                .cloned();
                            if store.dismiss_suggestion(sugg_id) {
                                Ok(cloned)
                            } else {
                                Err("Learned suggestion is no longer pending.".into())
                            }
                        }) {
                            Ok(cloned) => {
                                self.insights_ui.vocab_undo =
                                    cloned.map(crate::ui::VocabTriageUndoRecord::DismissedSuggestion);
                                self.insights_ui.vocab_session_reviewed =
                                    self.insights_ui.vocab_session_reviewed.saturating_add(1);
                                self.insights_dirty = true;
                            }
                            Err(msg) => {
                                self.insights_dirty = true;
                                self.toast(msg);
                            }
                        }
                    } else {
                        match crate::settings_bridge::dismiss_vocab_word(&mut self.settings, &cand.term) {
                            Ok(changed) => {
                                if changed {
                                    self.insights_ui.vocab_undo =
                                        Some(crate::ui::VocabTriageUndoRecord::DismissedTerm(cand.term));
                                    self.insights_ui.vocab_session_reviewed =
                                        self.insights_ui.vocab_session_reviewed.saturating_add(1);
                                }
                                self.invalidate_vocab_cache();
                                self.insights_dirty = true;
                                self.persist();
                            }
                            Err(msg) => self.toast(msg),
                        }
                    }
                }
                UiAction::VocabTriageUndo => {
                    if let Some(rec) = self.insights_ui.vocab_undo.take() {
                        match rec {
                            crate::ui::VocabTriageUndoRecord::AddedTerm {
                                entry_id,
                                term,
                                was_dismissed,
                            } => {
                                if self.try_mutate_dictionary(|store| {
                                    store.remove_entry(entry_id);
                                    Ok(())
                                }).is_ok() {
                                    if was_dismissed {
                                        let _ = crate::settings_bridge::dismiss_vocab_word(
                                            &mut self.settings,
                                            &term,
                                        );
                                    }
                                    self.insights_ui.vocab_session_reviewed =
                                        self.insights_ui.vocab_session_reviewed.saturating_sub(1);
                                    self.sync_vocab_from_dictionary(true);
                                    self.toast(format!("Undid adding “{term}”"));
                                }
                            }
                            crate::ui::VocabTriageUndoRecord::AcceptedSuggestion {
                                entry_id,
                                suggestion,
                            } => {
                                if self.try_mutate_dictionary(|store| {
                                    store.remove_entry(entry_id);
                                    if !store.suggestions.iter().any(|s| s.id == suggestion.id) {
                                        store.suggestions.push(suggestion);
                                    }
                                    Ok(())
                                }).is_ok() {
                                    self.insights_ui.vocab_session_reviewed =
                                        self.insights_ui.vocab_session_reviewed.saturating_sub(1);
                                    self.sync_vocab_from_dictionary(true);
                                    self.toast("Restored learned suggestion");
                                }
                            }
                            crate::ui::VocabTriageUndoRecord::DismissedTerm(term) => {
                                let term_lower = term.to_lowercase();
                                self.settings
                                    .vocab_dismissed
                                    .retain(|w| w.to_lowercase() != term_lower);
                                self.insights_ui.vocab_session_reviewed =
                                    self.insights_ui.vocab_session_reviewed.saturating_sub(1);
                                self.invalidate_vocab_cache();
                                self.insights_dirty = true;
                                self.persist();
                                self.toast(format!("Restored “{term}”"));
                            }
                            crate::ui::VocabTriageUndoRecord::DismissedSuggestion(suggestion) => {
                                if self.try_mutate_dictionary(|store| {
                                    if !store.suggestions.iter().any(|s| s.id == suggestion.id) {
                                        store.suggestions.push(suggestion);
                                    }
                                    Ok(())
                                }).is_ok() {
                                    self.insights_ui.vocab_session_reviewed =
                                        self.insights_ui.vocab_session_reviewed.saturating_sub(1);
                                    self.insights_dirty = true;
                                    self.toast("Restored learned suggestion");
                                }
                            }
                        }
                    }
                }

                // Transforms / Polish
                UiAction::TransformRewrite { target, rewrite } => self.start_transform(ctx, target, rewrite),
                UiAction::TransformCancel => {
                    self.core.cancel_transform();
                    self.transforms_ui.editor.cancel_pending();
                    self.transform_run = self.core.transform_snapshot();
                }
                UiAction::TransformAddCustom { name, description, prompt } => {
                    match self.update_recipes(|store| store.add_custom(&name, &description, &prompt).map(|recipe| recipe.id.clone())) {
                        Ok(id) => {
                            self.transforms_ui.selected_recipe_id = id;
                            self.transforms_ui.close_recipe_form();
                            self.toast("Saved custom Transform recipe");
                        }
                        Err(e) => self.transforms_ui.error = Some(e),
                    }
                }
                UiAction::TransformUpdateRecipe { id, name, description, prompt } => {
                    match self.update_recipes(|store| store.edit_recipe(&id, &name, &description, &prompt)) {
                        Ok(()) => {
                            self.transforms_ui.close_recipe_form();
                            self.toast("Saved Transform recipe");
                        }
                        Err(e) => self.transforms_ui.error = Some(e),
                    }
                }
                UiAction::TransformResetBuiltin(id) => {
                    match self.update_recipes(|store| store.reset_builtin(&id)) {
                        Ok(()) => {
                            self.transforms_ui.error = None;
                            self.toast("Reset recipe to default");
                        }
                        Err(e) => self.transforms_ui.error = Some(e),
                    }
                }
                UiAction::TransformDeleteCustom(id) => {
                    let deleted = self
                        .transforms
                        .recipes
                        .iter()
                        .find(|r| r.id == id && !r.builtin)
                        .cloned();
                    match self.update_recipes(|store| {
                        store.delete_custom(&id).then_some(()).ok_or_else(|| "Custom recipe not found.".into())
                    }) {
                        Ok(()) => {
                            self.transforms_ui.last_deleted_recipe = deleted;
                            self.transforms_ui.error = None;
                            if self.transforms_ui.selected_recipe_id == id {
                                self.transforms_ui.selected_recipe_id.clear();
                            }
                        }
                        Err(e) => self.transforms_ui.error = Some(e),
                    }
                }
                UiAction::TransformUndoDelete => {
                    if let Some(recipe) = self.transforms_ui.last_deleted_recipe.take() {
                        let restore_id = recipe.id.clone();
                        match self.update_recipes(|store| store.restore_custom(recipe.clone())) {
                            Ok(()) => {
                                self.transforms_ui.selected_recipe_id = restore_id;
                                self.transforms_ui.error = None;
                                self.toast("Restored custom Transform recipe");
                            }
                            Err(e) => {
                                self.transforms_ui.last_deleted_recipe = Some(recipe);
                                self.transforms_ui.error = Some(e);
                            }
                        }
                    }
                }
                UiAction::TransformDismissUndo => {
                    self.transforms_ui.last_deleted_recipe = None;
                }
                UiAction::TransformToggleFavorite(id) => {
                    self.transforms_ui.error = self.update_recipes(|store| {
                        store.toggle_favorite(&id).map(|_| ()).ok_or_else(|| "Recipe not found.".into())
                    }).err();
                }
                UiAction::TransformAddAutoApplyApp { recipe_id, app } => {
                    match self.update_recipes(|store| store.add_auto_apply_app(&recipe_id, &app)) {
                        Ok(()) => {
                            self.transforms_ui.auto_apply_app_input.clear();
                            self.transforms_ui.error = None;
                        }
                        Err(e) => self.transforms_ui.error = Some(e),
                    }
                }
                UiAction::TransformRemoveAutoApplyApp { recipe_id, app } => {
                    self.transforms_ui.error = self.update_recipes(|store| {
                        let recipe = store.get_mut(&recipe_id).ok_or("Recipe not found.")?;
                        recipe.auto_apply_apps.retain(|a| !a.eq_ignore_ascii_case(&app));
                        Ok(())
                    }).err();
                }
                UiAction::TransformPasteOutput(text) => {
                    let trimmed = text.trim().to_owned();
                    if !trimmed.is_empty() {
                        let fg_target = winput::capture_target();
                        let last_target = self.core.shared.lock().unwrap().last_target;
                        if let Some(target) =
                            resolve_paste_target(fg_target, last_target, self.launch_target)
                        {
                            if !self.preview() && self.core.queue_draft_delivery(trimmed.clone(), target) {
                                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                                continue;
                            }
                        }
                        self.handle_actions(
                            ctx,
                            vec![UiAction::CopyText(trimmed, "Copied transformed output")],
                        );
                    }
                }
                UiAction::TransformSendToLab(text) => {
                    let _ = self.send_text_to_lab(
                        text,
                        "Sent transformed text to Prompt Lab",
                        "Prompt Lab is read-only. Copy the text instead.",
                        "Could not save your current Prompt Lab draft.",
                        "Could not archive your current Prompt Lab draft.",
                    );
                }

                // Dictionary & Rich Snippets
                UiAction::DictAddEntry {
                    wrong,
                    right,
                    case_sensitive,
                } => match self.try_mutate_dictionary(|store| {
                    store.add_entry(&wrong, &right, case_sensitive, DictSource::Manual)
                }) {
                    Ok(_) => {
                        self.dictionary_ui.clear_dict_form();
                        let right_lower = right.trim().to_lowercase();
                        self.settings
                            .vocab_dismissed
                            .retain(|w| w.trim().to_lowercase() != right_lower);
                        self.checklist.mark_done("dict_or_snippet");
                        self.checklist.sync_to_settings(&mut self.settings);
                        self.insights_ui.vocab_undo = None;
                        self.insights_ui.vocab_session_reviewed = 0;
                        self.sync_vocab_from_dictionary(true);
                        self.toast("Added to Dictionary");
                    }
                    Err(e) => self.dictionary_ui.error = Some(e),
                },
                UiAction::DictUpdateEntry {
                    id,
                    wrong,
                    right,
                    case_sensitive,
                } => match self.try_mutate_dictionary(|store| {
                    store.update_entry(id, &wrong, &right, case_sensitive)
                }) {
                    Ok(()) => {
                        self.dictionary_ui.clear_dict_form();
                        let right_lower = right.trim().to_lowercase();
                        self.settings
                            .vocab_dismissed
                            .retain(|w| w.trim().to_lowercase() != right_lower);
                        self.insights_ui.vocab_undo = None;
                        self.insights_ui.vocab_session_reviewed = 0;
                        self.invalidate_vocab_cache();
                        self.sync_vocab_from_dictionary(true);
                        self.toast("Rule updated");
                    }
                    Err(e) => self.dictionary_ui.error = Some(e),
                },
                UiAction::DictRemoveEntry(id) => {
                    if let Ok(Some(removed)) = self.try_mutate_dictionary(|store| {
                        let cloned = store.entries.iter().find(|e| e.id == id).cloned();
                        if store.remove_entry(id) {
                            Ok(cloned)
                        } else {
                            Err(String::new())
                        }
                    }) {
                        self.dictionary_ui.last_removed =
                            Some(ui::DictionaryUndoRecord::RemovedEntry(removed));
                        if self.dictionary_ui.editing_entry_id == Some(id) {
                            self.dictionary_ui.editing_entry_id = None;
                            self.dictionary_ui.edit_wrong_input.clear();
                            self.dictionary_ui.edit_right_input.clear();
                            self.dictionary_ui.edit_case_sensitive = false;
                            self.dictionary_ui.error = None;
                        }
                        self.insights_ui.vocab_undo = None;
                        self.insights_ui.vocab_session_reviewed = 0;
                        self.sync_vocab_from_dictionary(true);
                    }
                }
                UiAction::DictToggleStar(id) => {
                    let _ = self.try_mutate_dictionary(|store| {
                        if store.toggle_star(id).is_some() {
                            Ok(())
                        } else {
                            Err(String::new())
                        }
                    });
                }
                UiAction::DictAcceptSuggestion(id) => {
                    match self.try_mutate_dictionary(|store| {
                        let right = store
                            .suggestions
                            .iter()
                            .find(|s| s.id == id)
                            .map(|s| s.right.clone())
                            .unwrap_or_default();
                        store.accept_suggestion(id).map(|_| right)
                    }) {
                        Ok(right) => {
                            let right_lower = right.trim().to_lowercase();
                            if !right_lower.is_empty() {
                                self.settings
                                    .vocab_dismissed
                                    .retain(|w| w.trim().to_lowercase() != right_lower);
                            }
                            self.dictionary_ui.error = None;
                            self.insights_ui.vocab_undo = None;
                            self.insights_ui.vocab_session_reviewed = 0;
                            self.checklist.mark_done("dict_or_snippet");
                            self.checklist.sync_to_settings(&mut self.settings);
                            self.sync_vocab_from_dictionary(true);
                            self.toast("Added learned correction to Dictionary");
                        }
                        Err(msg) => {
                            self.dictionary_ui.error = Some(msg.clone());
                            self.toast(msg);
                        }
                    }
                }
                UiAction::DictDismissSuggestion(id) => {
                    if let Ok(Some(suggestion)) = self.try_mutate_dictionary(|store| {
                        let cloned = store.suggestions.iter().find(|s| s.id == id).cloned();
                        if store.dismiss_suggestion(id) {
                            Ok(cloned)
                        } else {
                            Err(String::new())
                        }
                    }) {
                        self.dictionary_ui.last_removed =
                            Some(ui::DictionaryUndoRecord::DismissedSuggestion(suggestion));
                        self.insights_ui.vocab_undo = None;
                        self.insights_ui.vocab_session_reviewed = 0;
                        self.insights_dirty = true;
                    }
                }
                UiAction::DictionaryUndoDelete => {
                    if let Some(rec) = self.dictionary_ui.last_removed.take() {
                        match rec {
                            ui::DictionaryUndoRecord::RemovedEntry(entry) => {
                                let right_lower = entry.right.trim().to_lowercase();
                                match self.try_mutate_dictionary(|store| {
                                    let new_id = store.add_entry(
                                        &entry.wrong,
                                        &entry.right,
                                        entry.case_sensitive,
                                        entry.source,
                                    )?;
                                    if let Some((idx, slot)) =
                                        store.entries.iter().enumerate().find(|(_, e)| e.id == new_id).map(|(i, _)| (i, i))
                                    {
                                        let id_conflict = store.entries[..idx]
                                            .iter()
                                            .chain(store.entries[idx + 1..].iter())
                                            .any(|e| e.id == entry.id);
                                        let mut restored = entry;
                                        if id_conflict {
                                            restored.id = new_id;
                                        } else {
                                            store.next_id =
                                                store.next_id.max(restored.id.saturating_add(1)).max(1);
                                        }
                                        store.entries[slot] = restored;
                                    }
                                    Ok(())
                                }) {
                                    Ok(()) => {
                                        if !right_lower.is_empty() {
                                            self.settings
                                                .vocab_dismissed
                                                .retain(|w| w.trim().to_lowercase() != right_lower);
                                        }
                                        self.dictionary_ui.error = None;
                                        self.insights_ui.vocab_undo = None;
                                        self.insights_ui.vocab_session_reviewed = 0;
                                        self.invalidate_vocab_cache();
                                        self.sync_vocab_from_dictionary(true);
                                        self.toast("Rule restored");
                                    }
                                    Err(msg) => {
                                        self.dictionary_ui.error = Some(msg.clone());
                                        self.toast(msg);
                                    }
                                }
                            }
                            ui::DictionaryUndoRecord::RemovedSnippet { index, snippet } => {
                                if self
                                    .settings
                                    .snippets
                                    .iter()
                                    .any(|s| crate::snippets::triggers_equal(&s.trigger, &snippet.trigger))
                                {
                                    let msg = format!(
                                        "A snippet for “{}” already exists.",
                                        snippet.trigger
                                    );
                                    self.dictionary_ui.snippet_error = Some(msg.clone());
                                    self.toast(msg);
                                } else if self.settings.snippets.len() >= crate::snippets::MAX_SNIPPETS {
                                    let msg = format!(
                                        "You can save up to {} snippets.",
                                        crate::snippets::MAX_SNIPPETS
                                    );
                                    self.dictionary_ui.snippet_error = Some(msg.clone());
                                    self.toast(msg);
                                } else {
                                    let insert_idx = index.min(self.settings.snippets.len());
                                    self.settings.snippets.insert(insert_idx, snippet);
                                    if let Some(editing) = self.dictionary_ui.editing_snippet_idx {
                                        if editing >= insert_idx {
                                            self.dictionary_ui.editing_snippet_idx =
                                                Some(editing + 1);
                                        }
                                    }
                                    self.dictionary_ui.snippet_error = None;
                                    self.insights_dirty = true;
                                    self.toast("Snippet restored");
                                }
                            }
                            ui::DictionaryUndoRecord::DismissedSuggestion(suggestion) => {
                                match self.try_mutate_dictionary(|store| {
                                    store.restore_dismissed_suggestion(suggestion);
                                    Ok(())
                                }) {
                                    Ok(()) => {
                                        self.insights_ui.vocab_undo = None;
                                        self.insights_ui.vocab_session_reviewed = 0;
                                        self.insights_dirty = true;
                                        self.toast("Learned suggestion restored");
                                    }
                                    Err(msg) => self.toast(msg),
                                }
                            }
                        }
                    }
                }
                UiAction::DictionaryDismissUndo => {
                    self.dictionary_ui.last_removed = None;
                }
                UiAction::AddRichSnippet {
                    trigger,
                    expansion,
                    category,
                    format,
                } => match crate::snippets::add_snippet(
                    &mut self.settings.snippets,
                    &trigger,
                    &expansion,
                    &category,
                    format,
                ) {
                    Ok(()) => {
                        self.insights_dirty = true;
                        self.dictionary_ui.clear_snippet_form();
                        self.dictionary_ui.snippet_composer_open = false;
                        self.checklist.mark_done("dict_or_snippet");
                        self.checklist.sync_to_settings(&mut self.settings);
                        self.toast("Snippet added");
                    }
                    Err(e) => self.dictionary_ui.snippet_error = Some(e),
                },
                UiAction::UpdateRichSnippet {
                    index,
                    trigger,
                    expansion,
                    category,
                    format,
                    enabled,
                } => match crate::snippets::validate_snippet_category(&category).and_then(|cat| {
                    update_snippet_at(&mut self.settings.snippets, index, &trigger, &expansion)
                        .map(|()| cat)
                }) {
                    Ok(cat) => {
                        if let Some(snip) = self.settings.snippets.get_mut(index) {
                            snip.category = cat;
                            snip.format = format;
                            snip.enabled = enabled;
                        }
                        self.insights_dirty = true;
                        self.dictionary_ui.clear_snippet_form();
                        self.dictionary_ui.snippet_composer_open = false;
                        self.toast("Snippet updated");
                    }
                    Err(e) => self.dictionary_ui.snippet_error = Some(e),
                },
                UiAction::SetSnippetEnabled { index, enabled } => {
                    if let Some(snip) = self.settings.snippets.get_mut(index) {
                        snip.enabled = enabled;
                        self.insights_dirty = true;
                    }
                }

                // Style & Writing Samples
                UiAction::OpenStyleCategory(category) => self.open_style_category(category),
                UiAction::RefreshStyleAiStatus => {
                    self.refresh_local_llm_installed();
                    if !self.preview() {
                        self.refresh_local_models_async();
                    }
                }
                UiAction::StartToneComparison { source } => self.start_tone_comparison(ctx, source),
                UiAction::CancelToneComparison => self.cancel_tone_comparison(),
                UiAction::StyleSetLevel { category, level } => {
                    let path = self.style_profile_path.clone();
                    let persist = !self.preview() || path.is_some();
                    self.apply_style_level(category, level, persist, |store| {
                        if let Some(path) = path.as_deref() {
                            style_profile::save_style_profile_to(path, store)
                        } else {
                            style_profile::save_style_profile(store)
                        }
                    });
                }
                UiAction::StyleSetAutoCleanup { category, level } => {
                    self.edit_writing_preferences(|store| {
                        store.config_for_mut(category).auto_cleanup = level;
                        Ok(())
                    });
                }
                UiAction::StyleSetFlags {
                    category,
                    lowercase_start,
                    drop_trailing_period,
                    keep_contractions,
                } => {
                    self.edit_writing_preferences(|store| {
                        let cfg = store.config_for_mut(category);
                        cfg.lowercase_start = lowercase_start;
                        cfg.drop_trailing_period = drop_trailing_period;
                        cfg.keep_contractions = keep_contractions;
                        cfg.normalize_forced_flags();
                        Ok(())
                    });
                }
                UiAction::StyleAddSample { category, text }
                | UiAction::StyleImportSampleFromHistory { category, text } => {
                    let now_unix = storage::now_unix();
                    if self.edit_writing_preferences(|store| {
                        store.add_sample(category, &text, now_unix)?;
                        Ok(())
                    }) {
                        let draft = &mut self.settings_ui.style_ui.new_sample_text;
                        if *draft == text {
                            draft.clear();
                        }
                        self.settings_ui.style_ui.paste_open = false;
                        self.settings_ui.style_ui.error = None;
                        self.toast("Added writing sample");
                    }
                }
                UiAction::StyleRemoveSample(id) => {
                    if self.style_profile.samples.iter().any(|sample| sample.id == id) {
                        self.edit_writing_preferences(|store| {
                            store.remove_sample(id);
                            Ok(())
                        });
                    }
                }

                // Local AI, Privacy & Integrations Settings
                UiAction::SetLocalAiBackend(b) => {
                    if self.settings.local_ai_backend != b {
                        self.cancel_tone_comparison();
                    }
                    self.settings.local_ai_backend = b;
                    if b == storage::LocalAiBackend::Ollama {
                        self.unload_running_local_ai();
                    }
                    self.refresh_local_llm_installed();
                    self.invalidate_model_cache();
                    if !self.preview() && b != storage::LocalAiBackend::BuiltIn {
                        self.refresh_local_models_async();
                    }
                }
                UiAction::SetLocalAiModelId(id) => {
                    if self.settings.local_ai_model_id != id {
                        self.cancel_tone_comparison();
                        self.unload_running_local_ai();
                    }
                    self.settings.local_ai_model_id = id;
                    self.refresh_local_llm_installed();
                    self.invalidate_model_cache();
                }
                UiAction::ActivateAiModel { backend, model_id } => {
                    let previous_model = if backend == storage::LocalAiBackend::Ollama {
                        &self.settings.local_model
                    } else {
                        &self.settings.local_ai_model_id
                    };
                    if self.settings.local_ai_backend != backend || previous_model != &model_id {
                        self.cancel_tone_comparison();
                    }
                    let switching_from_builtin = backend == storage::LocalAiBackend::Ollama
                        || self.settings.local_ai_model_id != model_id;
                    if switching_from_builtin {
                        self.unload_running_local_ai();
                    }
                    self.settings.local_ai_backend = backend;
                    if backend == storage::LocalAiBackend::Ollama {
                        self.settings.local_model = model_id.clone();
                        if !self.preview() {
                            self.refresh_local_models_async();
                        }
                    } else {
                        self.settings.local_ai_model_id = model_id.clone();
                    }
                    self.refresh_local_llm_installed();
                    self.invalidate_model_cache();
                    self.toast(format!("Active AI model: {model_id}"));
                }
                UiAction::SetLocalAiIdleUnloadSecs(secs) => {
                    let clamped = secs.clamp(30, 3600);
                    self.settings.local_ai_idle_unload_secs = clamped;
                    local_llm::supervisor().set_idle_unload_secs(clamped);
                    zonos::supervisor().set_idle_unload_secs(clamped);
                    self.local_llm_status = local_llm::supervisor().status();
                    self.settings_ui.zonos_supervisor_status = zonos::supervisor().status();
                }
                UiAction::InstallLocalLlm(model_id) => {
                    if self.core.meeting_active()
                        || self.core.file_import_active()
                        || self.benchmarker.is_active()
                    {
                        self.toast("Stop the active meeting, audio import, or benchmark before installing a Built-in AI model.");
                    } else {
                        let res = self.installer.start(
                            "local_llm",
                            &model_id,
                            self.settings.ollama_url.clone(),
                            self.preview(),
                        );
                        if !res["ok"].as_bool().unwrap_or(false) {
                            if let Some(msg) = res["message"].as_str() {
                                self.toast(msg);
                            }
                        } else {
                            self.checklist.mark_done("local_ai");
                            self.checklist.sync_to_settings(&mut self.settings);
                        }
                        self.invalidate_model_cache();
                    }
                }
                UiAction::UnloadLocalAiNow => {
                    self.cancel_tone_comparison();
                    self.unload_running_local_ai();
                    self.toast("Local AI unloaded (0 MB VRAM)");
                }
                UiAction::SetExcludeFromCapture(v) => {
                    self.settings.exclude_from_capture = v;
                    self.apply_capture_exclusion();
                    self.toast(if v {
                        "Hidden from screen share (Draftr + Lantern)"
                    } else {
                        "Visible in screen share"
                    });
                }
                UiAction::SetCallAutoDetect(v) => {
                    self.settings.call_auto_detect = v;
                    let effective = self.settings.effective_call_auto_detect();
                    if let Ok(mut g) = self.call_detect_shared.lock() {
                        g.enabled = effective;
                        if !effective {
                            g.active_call = None;
                        }
                    }
                    if !effective {
                        self.call_banner.detected = None;
                    }
                }
                UiAction::SetVibeCodingEnabled(v) => {
                    self.settings.vibe_coding_enabled = v;
                    if v {
                        self.core.refresh_vibe_index();
                    }
                }
                UiAction::AddVibeCodingRoot(path) => {
                    let clean = path.trim().to_owned();
                    if clean.is_empty() {
                        self.settings_ui.vibe_root_error = Some("Enter a workspace folder path.".into());
                    } else if self
                        .settings
                        .vibe_coding_roots
                        .iter()
                        .any(|r| r.eq_ignore_ascii_case(&clean))
                    {
                        self.settings_ui.vibe_root_error = Some("That folder is already listed.".into());
                    } else {
                        self.settings.vibe_coding_roots.push(clean);
                        self.settings_ui.vibe_root_input.clear();
                        self.settings_ui.vibe_root_error = None;
                        self.persist();
                        self.core.refresh_vibe_index();
                        self.toast("Workspace folder added for Vibe Coding");
                    }
                }
                UiAction::RemoveVibeCodingRoot(idx) => {
                    if idx < self.settings.vibe_coding_roots.len() {
                        self.settings.vibe_coding_roots.remove(idx);
                        self.persist();
                        self.core.refresh_vibe_index();
                    }
                }
                UiAction::RefreshVibeIndex => {
                    self.persist();
                    self.core.refresh_vibe_index();
                    self.toast("Refreshing workspace file & symbol index…");
                }
                UiAction::SetToolboxEnabled(v) => {
                    self.settings.toolbox_enabled = v;
                    self.persist();
                    self.core.refresh_toolbox_index();
                }
                UiAction::SetToolboxFilePath(raw_path) => {
                    let clean = raw_path.trim().to_owned();
                    if clean.is_empty() {
                        self.settings_ui.toolbox_path_error =
                            Some("Enter a Toolbox file path (e.g. toolbox.md).".into());
                    } else {
                        let probe = crate::toolbox::ToolboxIndex::load_from_str_path(&clean);
                        if let Some(err) = probe.stats().error {
                            self.settings_ui.toolbox_path_error = Some(err);
                        } else {
                            self.settings.toolbox_file_path = clean.clone();
                            self.settings_ui.toolbox_path_input = clean;
                            self.settings_ui.toolbox_path_error = None;
                            self.persist();
                            self.core.refresh_toolbox_index();
                            self.toast("Toolbox file saved and loaded");
                        }
                    }
                }
                UiAction::BrowseToolboxFile => {
                    if self.preview() {
                        self.toast("File picker disabled in preview mode");
                    } else if self.toolbox_file_picker_rx.is_none() {
                        let (tx, rx) = std::sync::mpsc::sync_channel(1);
                        let repaint_ctx = ctx.clone();
                        let owner_hwnd = Some(self.hwnd).filter(|&h| h != 0);
                        match std::thread::Builder::new()
                            .name("toolbox-file-picker".into())
                            .spawn(move || {
                                let picked = file_import::pick_text_file_for_owner(owner_hwnd);
                                let _ = tx.send(picked);
                                repaint_ctx.request_repaint();
                            })
                        {
                            Ok(_) => self.toolbox_file_picker_rx = Some(rx),
                            Err(e) => self.toast(format!("Could not open file picker: {e}")),
                        }
                    }
                }
                UiAction::CreateStarterToolboxFile => {
                    if self.preview() {
                        self.toast("Starter file disabled in preview mode");
                    } else {
                        let path = crate::toolbox::starter_toolbox_path();
                        match crate::toolbox::write_starter_toolbox_if_missing(&path) {
                            Ok(created) => {
                                let path_str = path.to_string_lossy().into_owned();
                                self.settings.toolbox_file_path = path_str.clone();
                                self.settings_ui.toolbox_path_input = path_str;
                                self.settings_ui.toolbox_path_error = None;
                                self.persist();
                                self.core.refresh_toolbox_index();
                                self.toast(if created {
                                    "Created starter toolbox.md and loaded it"
                                } else {
                                    "Loaded existing toolbox.md"
                                });
                            }
                            Err(err) => {
                                self.settings_ui.toolbox_path_error = Some(err);
                            }
                        }
                    }
                }
                UiAction::RefreshToolboxIndex => {
                    self.settings_ui.toolbox_path_error = None;
                    self.settings_ui.toolbox_path_input = self.settings.toolbox_file_path.clone();
                    self.persist();
                    self.core.refresh_toolbox_index();
                    self.toast("Reloading Toolbox file…");
                }
                UiAction::ClearToolboxFilePath => {
                    self.settings.toolbox_file_path.clear();
                    self.settings_ui.toolbox_path_input.clear();
                    self.settings_ui.toolbox_path_error = None;
                    self.persist();
                    self.core.refresh_toolbox_index();
                }
                UiAction::SetAutoLearnEdits(v) => {
                    self.settings.auto_learn_edits = v;
                }
                UiAction::SetMcpAllowWrites(v) => {
                    self.settings.mcp_allow_writes = v;
                }
                UiAction::CopyMcpConfig(client) => {
                    let exe = std::env::current_exe()
                        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files\Draftr\Draftr.exe"));
                    let json_cfg = automation::mcp_client_config_json(&client, &exe);
                    self.handle_actions(
                        ctx,
                        vec![UiAction::CopyText(json_cfg, "Copied MCP JSON config")],
                    );
                }
                UiAction::TestMcpHandshake => {
                    let test_ctx = automation::AutomationContext::for_dir(
                        storage::data_dir(),
                        Some(self.settings.mcp_allow_writes),
                    );
                    let init_req = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#;
                    let list_req = r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#;
                    let init_ok = crate::mcp::handle_message(init_req, &test_ctx)
                        .and_then(|v| v.get("result").and_then(|r| r.get("serverInfo")).cloned())
                        .is_some();
                    let tool_count = crate::mcp::handle_message(list_req, &test_ctx)
                        .and_then(|v| {
                            v.get("result")
                                .and_then(|r| r.get("tools"))
                                .and_then(|t| t.as_array())
                                .map(Vec::len)
                        })
                        .unwrap_or(0);
                    let result: Result<String, String> = if init_ok && tool_count > 0 {
                        Ok(format!("MCP handshake OK ({tool_count} tools ready)"))
                    } else {
                        Err("MCP handshake did not return expected tools.".into())
                    };
                    let toast_msg = match &result {
                        Ok(m) => m.clone(),
                        Err(e) => e.clone(),
                    };
                    self.settings_ui.mcp_test_status = Some(result.clone());
                    self.help_ui.mcp_test_result = Some(result);
                    self.toast(toast_msg);
                }
                UiAction::SetDeeplinkRegistered(enable) => {
                    if self.preview() {
                        self.settings.deeplink_registered = enable;
                        self.deeplink_os_registered = enable;
                        self.toast(if enable {
                            "Deep links enabled (preview)"
                        } else {
                            "Deep links disabled (preview)"
                        });
                    } else if enable {
                        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("Draftr.exe"));
                        match deeplink::register_protocol(&exe) {
                            Ok(()) => {
                                self.settings.deeplink_registered = true;
                                self.deeplink_os_registered = true;
                                self.toast("Registered draftr:// links for this user");
                            }
                            Err(e) => self.toast(e),
                        }
                    } else {
                        match deeplink::unregister_protocol() {
                            Ok(()) => {
                                self.settings.deeplink_registered = false;
                                self.deeplink_os_registered = false;
                                self.toast("Unregistered draftr:// links");
                            }
                            Err(e) => self.toast(e),
                        }
                    }
                }
                UiAction::SetStackedMessages(v) => {
                    self.settings.stacked_messages = v;
                }
                UiAction::SetCreatorMode(v) => {
                    self.settings.creator_mode = v;
                }
                UiAction::SetDictationOnly(v) => {
                    if v {
                        self.cancel_tone_comparison();
                    }
                    self.set_dictation_only(v);
                }
                UiAction::SetStartMinimizedToTray(v) => {
                    self.settings.start_minimized_to_tray = v;
                }
            }
        }
    }

    fn refresh_snap(&mut self) {
        let now = Instant::now();
        let frame_dt = self
            .last_frame_instant
            .replace(now)
            .map_or(Duration::ZERO, |prev| now.saturating_duration_since(prev))
            .min(Duration::from_secs(1));
        if !self.preview() && self.last_anim_check.elapsed() >= Duration::from_secs(2) {
            self.lantern_animation = lantern::animations_enabled();
            self.last_anim_check = now;
        }
        let hover_pause_outcome = self.lantern.is_hovered();
        let mut sh = self.core.shared.lock().unwrap();
        if hover_pause_outcome && sh.phase == Phase::Idle {
            if let Some((t, until)) = sh.outcome.as_mut() {
                if now < *until
                    && (is_missed_delivery_outcome(t)
                        || t == "Screen Assistant"
                        || t == "Copied · Press Ctrl+V")
                {
                    *until += frame_dt;
                }
            }
        }
        let outcome = match &sh.outcome {
            Some((t, until)) if now < *until => Some(t.clone()),
            _ => None,
        };
        self.snap_hands_free = sh.hands_free;
        let engine_changed = self.snap.engine != sh.engine;
        self.snap = Snap {
            phase: sh.phase,
            started: sh.started,
            generation: sh.rec_gen,
            anchor: sh.last_target.map_or(0, winput::Target::window),
            engine: sh.engine.clone(),
            status: sh.status.clone(),
            live_text: sh.live_text.clone(),
            live_note: sh.live_note.clone(),
            recording_error: sh.recording_error.clone(),
            outcome,
        };
        drop(sh);
        if engine_changed {
            self.cached_diagnostics_summary = None;
        }
        if let Some(fi) = self.core.file_import_snapshot_if_changed(&mut self.last_file_import_ver) {
            self.file_import = fi;
        }
        if let Some(job) = &self.active_lab_job {
            if !job.json_output {
                self.lab_ui.stream_chars = job.stream_chars.load(Ordering::Relaxed);
            }
        }
        if !self.preview() {
            if let Some(err) = storage::take_history_error() {
                self.push_storage_warning(err);
            }
        }
        if self.demo_recording {
            self.snap.phase = Phase::Recording;
            self.snap.started = Some(
                Instant::now()
                    .checked_sub(Duration::from_secs(14))
                    .unwrap_or_else(Instant::now),
            );
            self.snap.live_text = DEMO_LIVE.to_owned();
        }
        // Expire stale hotkey capture lease if left open past 60 s
        if let Some((_, expires)) = &self.hotkey_lease {
            if Instant::now() >= *expires {
                self.cancel_hotkey_modal();
                self.toast("Hotkey capture timed out — original hotkey restored.");
            }
        }
        // Poll controller capture while hotkey modal is open
        if self.hotkey_modal.open && self.hotkey_modal.controller_mode {
            let picked = self
                .core
                .controller_capture
                .lock()
                .unwrap()
                .as_ref()
                .and_then(|c| c.picked.map(str::to_owned));
            if let Some(binding) = picked {
                self.hotkey_modal.controller_mode = false;
                let (level, msg) = self.assess_hotkey_for_slot(self.hotkey_modal.target, &binding);
                self.hotkey_modal.captured_value = binding.clone();
                self.hotkey_modal.captured_label = format_hotkey_label(&binding);
                self.hotkey_modal.warning_level = level.to_owned();
                self.hotkey_modal.warning_message = msg;
            }
        }
    }

    fn drain_events(&mut self) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                UiEvent::History(e) => {
                    self.history.push(e);
                    self.invalidate_history_cache();
                    self.invalidate_vocab_cache();
                }
                UiEvent::Retained { text, reason } => self.retained.push((text, reason)),
                UiEvent::HomeSandbox(t) => {
                    let trimmed = t.trim();
                    if !trimmed.is_empty() {
                        self.dictate_ui.active_drawer = crate::ui::HomeDrawer::VoiceTest;
                        append_block_text(&mut self.dictate_ui.sandbox_text, trimmed);
                    }
                }
                UiEvent::ToWorkspace {
                    text: t,
                    draft,
                    app_label,
                    target_is_ours,
                } => {
                    if target_is_ours && self.route_focused_in_app_dictation(&t) {
                        continue;
                    }
                    if target_is_ours
                        && self.settings.destination != Destination::Workspace
                        && self.focused_draftr_field != FocusedDraftrField::LabDraft
                        && !self.is_lab_draft_dictation_target()
                    {
                        let copied = !self.core.preview
                            && !crate::winput::clipboard_recovery_pending()
                            && crate::winput::copy_for_manual_paste(
                                &t,
                                None,
                                self.settings.restore_clipboard,
                            );
                        let outcome = if copied {
                            self.toast("Copied · Press Ctrl+V");
                            "copied to clipboard"
                        } else {
                            self.retained.push((
                                t,
                                "The original destination lost focus. Copy your text here.".into(),
                            ));
                            "kept in Draftr"
                        };
                        if let Some(last) = self.history.last_mut() {
                            if last.outcome == "added to Prompt Lab" {
                                last.outcome = outcome.to_owned();
                                if !self.core.preview {
                                    crate::storage::update_latest_history_outcome_async(
                                        last.clone(),
                                        outcome.to_owned(),
                                    );
                                }
                                self.invalidate_history_cache();
                            }
                        }
                        continue;
                    }
                    self.cancel_lab_job_if_busy();
                    self.flush_lab_edits();
                    if self.workspace.is_read_only() {
                        self.workspace.retain(
                            &t,
                            "Prompt Lab is read-only. Copy your dictation from recovery.",
                        );
                    } else if let Some((context, _)) =
                        draft.filter(|(_, stamp)| *stamp == self.draft_change_stamp)
                    {
                        if self.workspace.accept_dictation(&t, context) && app_label.is_some() {
                            self.lab_app_context = app_label;
                        }
                    } else {
                        self.workspace.retain(
                            &t,
                            "The active draft changed while dictating. Copy your dictation into the draft you want.",
                        );
                    }
                    self.sync_lab_ui();
                }
                UiEvent::LocalSuggestion { id, result, model, draft_stamp } => {
                    self.invalidate_history_cache();
                    let finished_job = if self.active_lab_job.as_ref().is_some_and(|j| j.id == id) {
                        self.active_lab_job.take()
                    } else {
                        None
                    };
                    let Some(job) = finished_job else {
                        self.workspace.cancel_local(id);
                        continue;
                    };
                    self.lab_ui.stream_chars = 0;
                    if draft_stamp != self.draft_change_stamp {
                        self.record_lab_metric(&job, "stale", "stale");
                        self.workspace.cancel_local(id);
                        self.lab_ui.busy_label.clear();
                        self.sync_lab_ui();
                        continue;
                    }
                    match &result {
                        Ok(_) => self.record_lab_metric(&job, "ok", "ok"),
                        Err(err) if err == "Request canceled." => {
                            self.record_lab_metric(&job, "canceled", "canceled");
                            self.workspace.cancel_local(id);
                            self.lab_ui.busy_label.clear();
                            self.sync_lab_ui();
                            continue;
                        }
                        Err(err) => {
                            self.record_lab_metric(&job, "error", classify_lab_error(err));
                        }
                    }
                    let prev_ctx = self.workspace.context();
                    if let Some(mut request) = self.workspace.finish_local(id, result, &model) {
                        self.flush_claude_model();
                        let live_settings = self.settings.clone();
                        if live_settings.prompt_judge == PromptProvider::Local {
                            cleanup::fit_local_assess_request(
                                &mut request.system,
                                &mut request.user_prompt,
                            );
                        }
                        self.run_workspace_stage(request, live_settings, true, true);
                    } else if self.workspace.context() != prev_ctx {
                        self.draft_change_stamp = self.draft_change_stamp.wrapping_add(1);
                        self.lab_draft_dirty = None;
                        self.lab_draft_save_error = None;
                        self.lab_ui.custom_annotations.clear();
                        self.lab_ui.annotation_draft.clear();
                        self.lab_ui.expanded_annotations.clear();
                    }
                    self.sync_lab_ui();
                }
                UiEvent::Models { models, available } => {
                    self.ollama_available = available;
                    self.models = models;
                    self.invalidate_model_cache();
                }
                UiEvent::AssistantReply(reply) => {
                    if !reply.streaming || self.snap.phase != Phase::Idle {
                        self.assistant_reply = Some(reply);
                    }
                }
                UiEvent::ElevenLabsVoicesLoaded(res) => {
                    self.settings_ui.elevenlabs_voices_loading = false;
                    match res {
                        Ok(voices) => {
                            self.settings_ui.elevenlabs_voices_loaded = true;
                            self.settings_ui.elevenlabs_voices_error = None;
                            if !self.settings.assistant_elevenlabs_voice.is_empty() {
                                if let Some(found) = voices.iter().find(|v| {
                                    v.voice_id == self.settings.assistant_elevenlabs_voice
                                }) {
                                    self.settings.assistant_elevenlabs_voice_name =
                                        found.name.clone();
                                }
                            }
                            self.settings_ui.elevenlabs_voices = voices;
                        }
                        Err(err) => {
                            self.settings_ui.elevenlabs_voices_error = Some(err);
                        }
                    }
                }
                UiEvent::GeminiLiveVoicesLoaded(res) => {
                    self.settings_ui.gemini_live_voices_loading = false;
                    match res {
                        Ok(voices) => {
                            self.settings_ui.gemini_live_voices_loaded = true;
                            self.settings_ui.gemini_live_voices_error = None;
                            let cur = self.settings.assistant_live_voice.trim().to_owned();
                            if !cur.is_empty()
                                && !crate::gemini_live::GEMINI_LIVE_VOICES
                                    .iter()
                                    .any(|(id, _)| id.eq_ignore_ascii_case(&cur))
                            {
                                let matched = voices.iter().find(|v| {
                                    if crate::gemini_live::is_opaque_voice_id(&cur) {
                                        v.id == cur
                                    } else {
                                        v.id.eq_ignore_ascii_case(&cur)
                                    }
                                });
                                if let Some(info) = matched {
                                    if self.settings.assistant_live_voice_hint.trim().is_empty() {
                                        if let Some(hint) = info
                                            .accent
                                            .as_deref()
                                            .or(info.language_code.as_deref())
                                            .filter(|s| !s.trim().is_empty())
                                        {
                                            self.settings.assistant_live_voice_hint =
                                                hint.to_owned();
                                            self.core.live.shutdown();
                                        }
                                    }
                                }
                                self.settings_ui.gemini_live_voice_verification = Some((
                                    cur,
                                    if matched.is_some() {
                                        crate::gemini_live::LiveVoiceVerification::VerifiedOnline
                                    } else {
                                        crate::gemini_live::LiveVoiceVerification::Unverified
                                    },
                                ));
                            }
                            self.settings_ui.gemini_live_voices = voices;
                        }
                        Err(err) => {
                            self.settings_ui.gemini_live_voices_error = Some(err);
                        }
                    }
                }
                UiEvent::GeminiLiveVoiceVerified {
                    voice_id,
                    verification,
                } => {
                    if self.settings.assistant_live_voice == voice_id {
                        self.settings_ui.gemini_live_voice_verification =
                            Some((voice_id, verification));
                    }
                }
                UiEvent::ZonosStatusLoaded { url, status } => {
                    self.settings_ui.zonos_checking = false;
                    if url == self.settings.assistant_zonos_url.trim() {
                        self.settings_ui.zonos_status = Some(status);
                    }
                }
                UiEvent::DictionaryUpdated => {
                    if !self.preview() {
                        let dict = {
                            let _io = self.core.dictionary_io.lock().unwrap_or_else(|e| e.into_inner());
                            crate::dictionary::load().0
                        };
                        self.dictionary = dict;
                        self.sync_vocab_from_dictionary(true);
                    } else {
                        self.insights_dirty = true;
                        self.voice_profile_dirty = true;
                    }
                }
                UiEvent::TransformsUpdated => {
                    if !self.preview() {
                        let _io = self.core.transforms_io.lock().unwrap_or_else(|e| e.into_inner());
                        self.transforms = transforms::load_transforms();
                    }
                }
                UiEvent::SnippetsUsed(triggers) => {
                    for trig in &triggers {
                        if let Some(sn) = self
                            .settings
                            .snippets
                            .iter_mut()
                            .find(|sn| crate::snippets::triggers_equal(&sn.trigger, trig))
                        {
                            sn.use_count = sn.use_count.saturating_add(1);
                        }
                        if let Some(sn) = self
                            .saved
                            .snippets
                            .iter_mut()
                            .find(|sn| crate::snippets::triggers_equal(&sn.trigger, trig))
                        {
                            sn.use_count = sn.use_count.saturating_add(1);
                        }
                    }
                    if !triggers.is_empty() {
                        self.insights_dirty = true;
                    }
                }
                UiEvent::LabProjectScanned {
                    path,
                    generation,
                    result,
                } => {
                    if generation == self.lab_project_scan_gen
                        && self.lab_ui.project_folder.as_deref() == Some(path.as_str())
                    {
                        self.lab_ui.project_scanning = false;
                        match result {
                            Ok(idx) => {
                                self.lab_project_index = Some(idx);
                                self.lab_ui.project_error = None;
                                if self.lab_ui.error.as_deref().is_some_and(|e| {
                                    e.starts_with("Still scanning the attached project folder")
                                        || e.starts_with("Scanning the attached project folder")
                                        || e.starts_with("Attached project folder could not be read")
                                }) {
                                    self.lab_ui.error = None;
                                }
                                self.refresh_lab_project_preview(true);
                            }
                            Err(err) => {
                                self.lab_project_index = None;
                                self.lab_ui.project_preview = None;
                                self.lab_ui.project_error = Some(err);
                            }
                        }
                    }
                }
            }
        }
    }

    fn tick_levels(&mut self) {
        let v = if self.snap.phase == Phase::Recording {
            (self.core.level() * 14.0).sqrt().clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.levels.pop_front();
        self.levels.push_back(v);
    }

    fn apply_settings(&mut self, ctx: &egui::Context) {
        let key = (self.settings.theme, self.settings.zoom.to_bits());
        if self.applied != Some(key) {
            theme::apply(ctx, &self.settings.theme.palette(), self.settings.zoom);
            if self.applied.map(|(theme, _)| theme) != Some(self.settings.theme) {
                ctx.send_viewport_cmd_to(
                    egui::ViewportId::ROOT,
                    ViewportCommand::Icon(Some(crate::mark::window_icon(self.settings.theme))),
                );
                #[cfg(windows)]
                if let Some(icon) = self.windows_icon.as_mut() {
                    icon.apply(crate::mark::theme_accent(self.settings.theme));
                }
            }
            self.applied = Some(key);
        }
        let layout = self.settings.layout;
        let dictation_only = self.settings.dictation_only;
        if !self.demo_lantern {
            let target_zoom = self.settings.zoom.clamp(0.75, 1.6);
            let zoom_settled = (ctx.zoom_factor() - target_zoom).abs() <= 1e-4;
            let monitor_size = ctx.input(|i| i.viewport().monitor_size);
            let mon_key = monitor_size
                .filter(|ms| ms.x.is_finite() && ms.y.is_finite() && ms.x > 0.0 && ms.y > 0.0)
                .map(|ms| (ms.x.round() as i32, ms.y.round() as i32));
            let min_key = (layout, dictation_only, ctx.pixels_per_point().to_bits(), mon_key);
            if layout != self.last_layout {
                let current_size = ctx.screen_rect().size();
                for cmd in layout_transition_viewport_cmds(
                    self.last_layout,
                    layout,
                    current_size,
                    monitor_size,
                ) {
                    ctx.send_viewport_cmd(cmd);
                }
                if dictation_only {
                    let min_size = effective_app_min_inner_size(layout, true, monitor_size);
                    ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(min_size));
                }
                self.last_layout = layout;
                self.last_min_size_key = zoom_settled.then_some(min_key);
            } else if zoom_settled && self.last_min_size_key != Some(min_key) {
                let min_size = effective_app_min_inner_size(layout, dictation_only, monitor_size);
                ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(min_size));
                self.last_min_size_key = Some(min_key);
            }
        } else if layout != self.last_layout {
            self.last_layout = layout;
        }
        self.apply_capture_exclusion();
    }

    fn persist(&mut self) {
        if self.settings != self.saved {
            if !self.preview() {
                let save_res = {
                    let _write_lock = match storage::DataWriteLock::acquire() {
                        Ok(lock) => lock,
                        Err(e) => {
                            self.push_storage_warning(format!("Could not save settings: {e}"));
                            return;
                        }
                    };
                    storage::save_settings_checked(&self.settings)
                };
                if let Err(e) = save_res {
                    self.push_storage_warning(format!("Could not save settings: {e}"));
                    return;
                }
            }
            self.storage_warnings
                .retain(|w| !w.starts_with("Could not save settings:"));
            *self.core.settings.lock().unwrap() = self.settings.clone();
            self.saved = self.settings.clone();
        }
    }

    fn is_non_draft_multiline_focused(ctx: &egui::Context) -> bool {
        ctx.memory(|m| {
            m.has_focus(egui::Id::new(crate::ui::dictate_lab::LAB_ANNOTATION_DRAFT_ID))
                || m.has_focus(egui::Id::new(crate::ui::dictate_lab::LAB_FLOATING_ANNOTATION_ID))
                || m.has_focus(egui::Id::new(crate::ui::dictate_lab::DICTATE_SANDBOX_ID))
                || m.has_focus(egui::Id::new(crate::ui::SCRATCHPAD_BODY_ID))
                || m.has_focus(egui::Id::new(crate::ui::TRANSFORMS_INPUT_ID))
                || m.has_focus(egui::Id::new(ui::transform_editor::RECIPE_PROMPT))
                || m.has_focus(egui::Id::new(ui::transform_editor::INSTRUCTION))
                || m.has_focus(egui::Id::new(crate::ui::STYLE_SAMPLE_ID))
                || m.has_focus(egui::Id::new(crate::ui::TONE_COMPARISON_INPUT_ID))
                || m.has_focus(egui::Id::new(crate::ui::MEETING_ASK_INPUT_ID))
                || m.has_focus(egui::Id::new(crate::ui::MEETING_TEMPLATE_INSTR_ID))
                || m.has_focus(egui::Id::new(crate::ui::DICT_SNIPPET_EXPANSION_ID))
        })
    }

    fn is_any_multiline_focused(ctx: &egui::Context) -> bool {
        Self::is_non_draft_multiline_focused(ctx)
            || ctx.memory(|m| m.has_focus(egui::Id::new(crate::ui::dictate_lab::LAB_DRAFT_ID)))
    }

    fn toggle_sidebar(&mut self, ctx: &egui::Context) {
        let size = ctx.screen_rect().size();
        if self.settings.layout == LayoutId::Sidebar && size.x < SIDEBAR_AUTOCOLLAPSE_MIN_W {
            self.settings.sidebar_collapsed = false;
            // Round up at fractional display scales to stay above the collapse threshold.
            let scale = ctx.pixels_per_point();
            let width = (SIDEBAR_AUTOCOLLAPSE_MIN_W * scale).ceil() / scale;
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(width, size.y)));
        } else {
            self.settings.sidebar_collapsed = !self.settings.sidebar_collapsed;
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.hotkey_modal.open || self.show_mode_picker || self.show_whats_new || self.scratchpad_transform.is_some() {
            return;
        }
        let full_ws = !self.settings.dictation_only;
        let c = Modifiers::COMMAND;
        let popup_open = ctx.memory(|m| m.any_popup_open());
        let has_lab_overlay = full_ws
            && self.page == Page::Lab
            && !popup_open
            && (self.lab_ui.floating_annotation.is_some()
                || self.lab_ui.save_fav_open
                || self.lab_ui.show_library
                || self.lab_ui.show_archived
                || self.lab_ui.show_recovery
                || self.lab_ui.show_more_menu
                || self.lab_ui.show_models_popover
                || self.lab_ui.show_project_popover
                || self.lab_ui.score_breakdown_pinned
                || self.lab_ui.show_diff);
        let voice_modal_open = self.page == Page::Settings
            && ((self.settings_ui.section == SettingsSection::VoiceAi
                && self.settings_ui.voice_modal != 0)
                || (self.settings_ui.section == SettingsSection::General
                    && self.settings_ui.screen_assistant_open
                    && !self.settings.dictation_only));
        let confirm_clear_open = full_ws && self.page == Page::Insights && self.history_ui.confirm_clear;
        let dict_overlay_open = self.page == Page::Dictionary
            && !popup_open
            && match self.dictionary_ui.tab {
                ui::DictionaryTab::Dictionary => self.dictionary_ui.editing_entry_id.is_some(),
                ui::DictionaryTab::Snippets => {
                    self.dictionary_ui.editing_snippet_idx.is_some()
                        || self.dictionary_ui.snippet_composer_open
                }
            };
        let compact_settings_nav_open =
            self.page == Page::Settings && self.settings_ui.compact_nav_open;
        let handles_esc = self.tour_state.active
            || self.mic_quiz.open
            || (voice_modal_open && !popup_open)
            || (compact_settings_nav_open && !popup_open)
            || self.desk_more_open
            || self.compact_more_open
            || self.palette_open
            || self.snap.phase == Phase::Recording
            || self.core.command_active()
            || (self.file_import.active && !popup_open)
            || self.core.tts_speaking()
            || confirm_clear_open
            || has_lab_overlay
            || (full_ws
                && self.page == Page::Lab
                && !popup_open
                && !self.lab_ui.busy_label.is_empty())
            || dict_overlay_open;
        let non_draft_multiline_focused = Self::is_non_draft_multiline_focused(ctx);
        let any_multiline_focused = Self::is_any_multiline_focused(ctx);
        let lab_singleline_focused = ctx.memory(|m| {
            m.has_focus(egui::Id::new(ui::dictate_lab::LAB_PROJECT_PATH_ID))
                || m.has_focus(egui::Id::new(ui::dictate_lab::LAB_SAVE_FAV_NAME_ID))
        });
        let any_text_input_focused = any_multiline_focused || lab_singleline_focused;
        let can_find = !self.tour_state.active
            && !self.mic_quiz.open
            && !self.palette_open
            && !voice_modal_open
            && (self.page == Page::Dictionary
                || (full_ws && matches!(self.page, Page::Insights | Page::Meetings)));
        let cmd_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        let ctrl_shift = Modifiers::CTRL | Modifiers::SHIFT;
        let overlay_open = self.tour_state.active
            || self.mic_quiz.open
            || voice_modal_open
            || self.desk_more_open
            || self.compact_more_open
            || self.palette_open
            || ctx.memory(|m| m.any_popup_open());
        let can_insights_tabs =
            full_ws && self.page == Page::Insights && !overlay_open && !any_multiline_focused;
        let can_vocab_triage = can_insights_tabs
            && self.insights_ui.tab == InsightsTab::Overview
            && !ctx.wants_keyboard_input();
        let (
            p1,
            p2,
            p3,
            p4,
            p5,
            p6,
            p7,
            p8,
            p9,
            ins_tab_1,
            ins_tab_2,
            ins_tab_3,
            vocab_yes,
            vocab_no,
            vocab_undo,
            toggle_sidebar,
            k,
            find,
            paste_shortcut,
            enter,
            t,
            l,
            esc,
        ) = ctx.input_mut(|i| {
            let nav_ok = !any_text_input_focused
                && !self.tour_state.active
                && !self.mic_quiz.open
                && !self.palette_open
                && !voice_modal_open;
            (
                nav_ok && i.consume_key(c, Key::Num1),
                nav_ok && i.consume_key(c, Key::Num2),
                nav_ok && i.consume_key(c, Key::Num3),
                nav_ok && full_ws && i.consume_key(c, Key::Num4),
                nav_ok && full_ws && i.consume_key(c, Key::Num5),
                nav_ok && full_ws && i.consume_key(c, Key::Num6),
                nav_ok && full_ws && i.consume_key(c, Key::Num7),
                nav_ok && full_ws && i.consume_key(c, Key::Num8),
                nav_ok && full_ws && i.consume_key(c, Key::Num9),
                can_insights_tabs && i.consume_key(Modifiers::ALT, Key::Num1),
                can_insights_tabs && i.consume_key(Modifiers::ALT, Key::Num2),
                can_insights_tabs && i.consume_key(Modifiers::ALT, Key::Num3),
                can_vocab_triage
                    && !self.insights_dirty
                    && !self.insights_report.triage_candidates.is_empty()
                    && i.consume_key(Modifiers::NONE, Key::Y),
                can_vocab_triage
                    && !self.insights_dirty
                    && !self.insights_report.triage_candidates.is_empty()
                    && i.consume_key(Modifiers::NONE, Key::N),
                can_vocab_triage
                    && self.insights_ui.vocab_undo.is_some()
                    && i.consume_key(Modifiers::NONE, Key::Z),
                full_ws
                    && !any_text_input_focused
                    && !self.tour_state.active
                    && !self.mic_quiz.open
                    && !self.palette_open
                    && !voice_modal_open
                    && i.consume_key(c, Key::B),
                !any_text_input_focused
                    && !self.tour_state.active
                    && !self.mic_quiz.open
                    && !voice_modal_open
                    && i.consume_key(c, Key::K),
                can_find && i.consume_key(c, Key::F),
                full_ws
                    && !self.tour_state.active
                    && !self.mic_quiz.open
                    && !self.palette_open
                    && !voice_modal_open
                    && !non_draft_multiline_focused
                    && !lab_singleline_focused
                    && (i.consume_key(cmd_shift, Key::Enter)
                        || i.consume_key(ctrl_shift, Key::Enter)),
                full_ws
                    && !self.tour_state.active
                    && !self.mic_quiz.open
                    && !self.palette_open
                    && !voice_modal_open
                    && !non_draft_multiline_focused
                    && !lab_singleline_focused
                    && (i.consume_key(c, Key::Enter) || i.consume_key(Modifiers::CTRL, Key::Enter)),
                !any_text_input_focused
                    && !self.tour_state.active
                    && !self.mic_quiz.open
                    && !self.palette_open
                    && !voice_modal_open
                    && i.consume_key(c, Key::T),
                full_ws
                    && !any_text_input_focused
                    && !self.tour_state.active
                    && !self.mic_quiz.open
                    && !self.palette_open
                    && !voice_modal_open
                    && i.consume_key(c, Key::L),
                handles_esc && i.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        if ins_tab_1 {
            self.handle_actions(ctx, vec![UiAction::GoInsightsTab(InsightsTab::Overview)]);
        }
        if ins_tab_2 {
            self.handle_actions(ctx, vec![UiAction::GoInsightsTab(InsightsTab::VoiceProfile)]);
        }
        if ins_tab_3 {
            self.handle_actions(ctx, vec![UiAction::GoInsightsTab(InsightsTab::History)]);
        }
        if vocab_yes {
            if let Some(cand) = self.insights_report.triage_candidates.first().cloned() {
                self.handle_actions(ctx, vec![UiAction::VocabTriageAccept(cand)]);
            }
        } else if vocab_no {
            if let Some(cand) = self.insights_report.triage_candidates.first().cloned() {
                self.handle_actions(ctx, vec![UiAction::VocabTriageDismiss(cand)]);
            }
        } else if vocab_undo {
            self.handle_actions(ctx, vec![UiAction::VocabTriageUndo]);
        }
        if p1 { self.switch_page(Page::Dictate); }
        if p2 {
            self.switch_page(if full_ws { Page::Lab } else { Page::Dictionary });
        }
        if p3 {
            self.switch_page(if full_ws { Page::Meetings } else { Page::Settings });
        }
        if full_ws {
            if p4 { self.switch_page(Page::Scratchpad); }
            if p5 { self.switch_page(Page::Tasks); }
            if p6 { self.switch_page(Page::Insights); }
            if p7 { self.switch_page(Page::Transforms); }
            if p8 { self.switch_page(Page::Dictionary); }
            if p9 { self.open_writing_preferences(); }
        }
        if toggle_sidebar {
            self.toggle_sidebar(ctx);
        }
        if k {
            self.palette_open = !self.palette_open;
            self.palette_query.clear();
            self.palette_selected = 0;
        }
        if find {
            let target_id = match self.page {
                Page::Insights => {
                    self.insights_ui.tab = InsightsTab::History;
                    Some(egui::Id::new(crate::ui::meetings_history::HISTORY_SEARCH_ID))
                }
                Page::Meetings => Some(egui::Id::new(crate::ui::meetings_history::MEETINGS_SEARCH_ID)),
                Page::Dictionary => Some(egui::Id::new(match self.dictionary_ui.tab {
                    ui::DictionaryTab::Dictionary => crate::ui::DICT_SEARCH_ID,
                    ui::DictionaryTab::Snippets => crate::ui::SNIPPET_SEARCH_ID,
                })),
                _ => None,
            };
            if let Some(id) = target_id {
                ctx.memory_mut(|m| m.request_focus(id));
            }
        }
        if paste_shortcut && self.page == Page::Lab {
            if self.lab_ui.busy_label.is_empty() && !self.workspace.busy() {
                self.paste_draft(ctx);
            }
        }
        if enter && self.page == Page::Lab {
            let busy = !self.lab_ui.busy_label.is_empty() || self.workspace.busy();
            let has_draft = !self.lab_ui.draft.trim().is_empty();
            if has_draft && !busy {
                let has_fresh_grade = self
                    .lab_ui
                    .assessment
                    .as_ref()
                    .and_then(|a| a.score)
                    .is_some()
                    && !self.lab_ui.assessment_stale;
                if !has_fresh_grade
                    || crate::ui::dictate_lab::has_actionable_refine_input(&self.lab_ui)
                {
                    let act = crate::ui::dictate_lab::collect_lab_engineer_action(&self.lab_ui);
                    self.handle_actions(ctx, vec![act]);
                } else {
                    self.toast("Check an annotation or add a note to refine");
                }
            }
        }
        if t { self.settings.theme = self.settings.theme.next(); }
        if l { self.settings.layout = self.settings.layout.next(); }
        if esc {
            if self.tour_state.active {
                self.tour_state.skip();
                self.tour_registry.clear_reveal();
            } else if self.mic_quiz.open {
                self.mic_quiz.close();
                self.stop_mic_quiz_monitor();
            } else if self.desk_more_open || self.compact_more_open {
                self.desk_more_open = false;
                self.compact_more_open = false;
            } else if self.palette_open {
                self.palette_open = false;
            } else if self.snap.phase == Phase::Recording || self.core.command_active() {
                self.core.send(Cmd::Cancel);
            } else if self.core.tts_speaking() {
                self.core.stop_tts();
            } else if has_lab_overlay {
                if self.lab_ui.floating_annotation.is_some() {
                    self.lab_ui.floating_annotation = None;
                    self.lab_ui.draft_selection = None;
                } else {
                    self.lab_ui.save_fav_open = false;
                    self.lab_ui.show_library = false;
                    self.lab_ui.show_archived = false;
                    self.lab_ui.show_recovery = false;
                    self.lab_ui.show_more_menu = false;
                    self.lab_ui.show_models_popover = false;
                    self.lab_ui.show_project_popover = false;
                    self.lab_ui.score_breakdown_pinned = false;
                    self.lab_ui.show_diff = false;
                }
            } else if full_ws && self.page == Page::Lab && !popup_open && !self.lab_ui.busy_label.is_empty() {
                self.cancel_active_lab_job();
                self.sync_lab_ui();
            } else if confirm_clear_open {
                self.history_ui.confirm_clear = false;
            } else if voice_modal_open && !popup_open {
                self.settings_ui.voice_modal = 0;
                self.settings_ui.screen_assistant_open = false;
            } else if compact_settings_nav_open && !popup_open {
                self.settings_ui.compact_nav_open = false;
            } else if self.file_import.active && !popup_open {
                self.core.cancel_file_import();
                if let Some(fi) = self.core.file_import_snapshot_if_changed(&mut self.last_file_import_ver) {
                    self.file_import = fi;
                }
            } else if dict_overlay_open {
                match self.dictionary_ui.tab {
                    ui::DictionaryTab::Dictionary => {
                        self.dictionary_ui.editing_entry_id = None;
                        self.dictionary_ui.edit_wrong_input.clear();
                        self.dictionary_ui.edit_right_input.clear();
                        self.dictionary_ui.edit_case_sensitive = false;
                        self.dictionary_ui.error = None;
                    }
                    ui::DictionaryTab::Snippets => {
                        self.dictionary_ui.clear_snippet_form();
                        self.dictionary_ui.snippet_composer_open = false;
                    }
                }
            }
        }
    }

    fn file_import_busy_reason(&self) -> Option<&'static str> {
        if self.file_import.active {
            Some("An audio file transcription is already running.")
        } else if self.snap.phase != Phase::Idle {
            Some("Finish the current dictation before transcribing an audio file.")
        } else if self.meeting_ui.active || self.meeting_ui.summarizing {
            Some("Finish the active meeting before transcribing an audio file.")
        } else if self.benchmarker.is_active() {
            Some("Finish the speech benchmark before transcribing an audio file.")
        } else if matches!(self.snap.engine, EngineState::Loading) {
            Some("Speech engine is still loading.")
        } else if matches!(self.snap.engine, EngineState::Unavailable(_)) {
            Some("Speech engine is offline — check Settings -> Voice & AI.")
        } else {
            None
        }
    }

    fn unload_running_local_ai(&mut self) {
        local_llm::supervisor().request_unload();
        self.local_llm_status = local_llm::supervisor().status();
    }

    fn paste_draft(&mut self, ctx: &egui::Context) {
        self.flush_lab_edits();
        let text = self.lab_ui.draft.trim().to_owned();
        if text.is_empty() {
            self.toast("The draft is empty");
            return;
        }
        if self.preview() || winput::clipboard_recovery_pending() {
            if !self.preview() {
                self.toast("Resolve clipboard recovery in Draftr before pasting.");
            }
            return;
        }
        let fg_target = winput::capture_target();
        let last_target = self.core.shared.lock().unwrap().last_target;
        let target = resolve_paste_target(fg_target, last_target, self.launch_target);
        if target.is_some_and(|target| self.core.queue_draft_delivery(text, target)) {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        } else {
            self.toast("Choose Copy and paste where you want the draft.");
        }
    }

    fn tray_step(&mut self, ctx: &egui::Context) {
        use crate::tray::{TrayAction, TrayState};
        if winput::take_show_request() {
            winput::show_window(self.hwnd);
        }
        let Some(tray) = self.tray.as_mut() else { return };
        for a in tray.poll() {
            if matches!(a, TrayAction::Open | TrayAction::Settings)
                || (matches!(a, TrayAction::PromptLab) && !self.settings.dictation_only)
            {
                winput::show_window(self.hwnd);
            }
            match a {
                TrayAction::Open => {}
                TrayAction::PromptLab => {
                    if !self.settings.dictation_only {
                        self.switch_page(Page::Lab);
                    }
                }
                TrayAction::Settings => self.switch_page(Page::Settings),
                TrayAction::CopyLastDictation => {
                    if !self.preview() && winput::clipboard_recovery_pending() {
                        winput::show_window(self.hwnd);
                        self.core.cue(audio::Cue::Error);
                        self.toast("Resolve clipboard recovery in Draftr first");
                    } else if let Some(entry) = self.history.last() {
                        let text = entry.text().to_owned();
                        if !text.is_empty()
                            && arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).is_ok()
                        {
                            self.core.cue(audio::Cue::Copied);
                            self.toast("Copied last dictation");
                        } else {
                            winput::show_window(self.hwnd);
                            self.core.cue(audio::Cue::Error);
                            self.toast("Could not reach the clipboard.");
                        }
                    } else {
                        self.toast("No dictation history yet");
                    }
                }
                TrayAction::ToggleMeeting => {
                    if !self.settings.dictation_only {
                        let act = if self.meeting_ui.active {
                            UiAction::MeetingStopAndSummarize
                        } else {
                            UiAction::MeetingStart
                        };
                        self.handle_actions(ctx, vec![act]);
                    }
                }
                TrayAction::ToggleQuietMode => {
                    self.settings.quiet_mode = !self.settings.quiet_mode;
                    let on = self.settings.quiet_mode;
                    self.persist();
                    self.toast(if on { "Quiet mode enabled" } else { "Quiet mode disabled" });
                }
                TrayAction::UnloadLocalAi => {
                    self.handle_actions(ctx, vec![UiAction::UnloadLocalAiNow]);
                }
                TrayAction::ToggleExcludeFromCapture => {
                    let next = !self.settings.exclude_from_capture;
                    self.handle_actions(ctx, vec![UiAction::SetExcludeFromCapture(next)]);
                }
                TrayAction::CopyFavorite(i) => {
                    if self.settings.dictation_only {
                        continue;
                    }
                    if !self.preview() && winput::clipboard_recovery_pending() {
                        winput::show_window(self.hwnd);
                        self.core.cue(audio::Cue::Error);
                        self.toast("Resolve clipboard recovery in Draftr first");
                    } else if let Some(f) = self.favorites.get_mut(i) {
                        let ok = arboard::Clipboard::new().and_then(|mut c| c.set_text(f.text.clone())).is_ok();
                        if ok {
                            let prev_uses = f.uses;
                            f.uses = f.uses.saturating_add(1);
                            let name = f.name.clone();
                            if let Err(e) = storage::save_favorites(&self.favorites) {
                                if let Some(f) = self.favorites.get_mut(i) {
                                    f.uses = prev_uses;
                                }
                                eprintln!("could not save favorite use count: {e}");
                            }
                            self.core.cue(audio::Cue::Copied);
                            self.toast(format!("Copied “{name}”"));
                        } else {
                            winput::show_window(self.hwnd);
                            self.core.cue(audio::Cue::Error);
                            self.toast("Could not reach the clipboard.");
                        }
                    }
                }
                TrayAction::Quit => {
                    if winput::is_parked() {
                        winput::show_window(self.hwnd);
                    }
                    self.request_quit(ctx);
                }
            }
        }
        let state = match (&self.snap.engine, self.snap.phase) {
            (_, Phase::Recording) => TrayState::Recording,
            (_, Phase::Working) => TrayState::Working,
            (EngineState::Ready(_), Phase::Idle) => TrayState::Idle,
            _ => TrayState::Loading,
        };
        let base_status = match (&self.snap.engine, self.snap.phase) {
            (_, Phase::Recording) => "listening",
            (_, Phase::Working) => "working",
            (EngineState::Loading, _) => "loading",
            (EngineState::Unavailable(_), _) => "no speech engine",
            (EngineState::Ready(_), _) => "ready",
        };
        let mut status_parts = vec![base_status.to_owned()];
        if self.meeting_ui.active {
            status_parts.push("Meeting recording".into());
        } else if self.meeting_ui.summarizing {
            status_parts.push("Summarizing meeting".into());
        }
        if self.settings.quiet_mode {
            status_parts.push("Quiet".into());
        }
        let kept_count = self.retained.len() + self.workspace_retained.len();
        if kept_count > 0 {
            status_parts.push(format!("{kept_count} kept"));
        }
        let status = status_parts.join(" · ");
        if let Some(t) = self.tray.as_mut() {
            t.sync(
                state,
                crate::mark::theme_accent(self.settings.theme),
                &status,
                &self.favorites,
                !self.history.is_empty(),
                self.meeting_ui.active,
                self.meeting_ui.summarizing,
                self.settings.quiet_mode,
                self.local_llm_status.running,
                self.settings.exclude_from_capture,
                self.settings.dictation_only,
            );
        }
        if let Ok(path) = std::env::var("DRAFTR_HIDE_TEST") {
            match self.hide_test {
                None => self.hide_test = Some((Instant::now(), 0)),
                Some((at, n)) => {
                    if at.elapsed() > Duration::from_millis(800) {
                        winput::hide_window(self.hwnd);
                        self.hide_test = Some((at, n + 1));
                    }
                    if at.elapsed() > Duration::from_millis(3800) {
                        let _ = std::fs::write(
                            &path,
                            format!("frames_while_hidden={} visible={}\n", n + 1, winput::window_visible(self.hwnd)),
                        );
                        std::process::exit(0);
                    }
                }
            }
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    fn request_quit(&mut self, ctx: &egui::Context) {
        if let Err(message) = self.quit_app(ctx) {
            self.toast(message);
        }
    }

    fn close_step(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) || self.quitting || self.preview() {
            return;
        }
        ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        if should_hide_on_close(self.tray.is_some(), self.preview()) {
            self.flush_all_debounced();
            self.persist();
            if self.hotkey_modal.open || self.hotkey_lease.is_some() {
                self.cancel_hotkey_modal();
            }
            winput::hide_window(self.hwnd);
        } else {
            self.request_quit(ctx);
        }
    }

    fn can_safely_restart(&mut self) -> Result<(), &'static str> {
        self.flush_all_debounced();
        let phase = self.core.shared.lock().unwrap().phase;
        if phase == Phase::Recording {
            return Err("Finish or cancel the recording first.");
        }
        if self.core.meeting_active() {
            return Err("Stop or cancel the active meeting recording first.");
        }
        if self.core.file_import_active() {
            return Err("Wait for or cancel the active audio file transcription first.");
        }
        if self.core.engine_loading() {
            return Err("Wait for the speech engine to finish loading first.");
        }
        if self.core.speech_busy() {
            return Err("Draftr is still working. Wait for it to finish first.");
        }
        if self.installer.is_active() || self.benchmarker.is_active() {
            return Err("Wait for the active model install or benchmark to finish first.");
        }
        if phase == Phase::Working
            || self.workspace.busy()
            || self.core.draft_delivery_pending.load(Ordering::Acquire)
        {
            return Err("Draftr is still working. Wait for it to finish first.");
        }
        self.drain_events();
        if self.workspace.has_unsaved_recovery() || !self.retained.is_empty() {
            return Err("Copy or save your recovered text first.");
        }
        if !self.preview() && winput::clipboard_recovery_pending() {
            return Err("Clipboard recovery is pending. Resolve it first.");
        }
        Ok(())
    }

    fn apply_ready_update_step(&mut self, ctx: &egui::Context) {
        if self.quitting || self.preview() {
            return;
        }
        let Some((update, staged_path)) = self.updater.take_ready_update() else {
            return;
        };
        // Check readiness BEFORE touching capture_paused so an active recording's
        // hotkey thread is never disturbed while waiting to restart.
        if self.can_safely_restart().is_err() {
            return;
        }
        let was_paused = self.core.capture_paused.swap(true, Ordering::AcqRel);
        if self.can_safely_restart().is_err() {
            self.core.capture_paused.store(was_paused, Ordering::Release);
            return;
        }
        self.cancel_active_lab_job();
        self.flush_all_debounced();
        self.persist();
        storage::flush_history_updates();
        let current_exe = match std::env::current_exe() {
            Ok(p) => p,
            Err(e) => {
                self.core.capture_paused.store(was_paused, Ordering::Release);
                self.updater.set_error(format!("Could not locate Draftr executable: {e}"));
                return;
            }
        };
        self.core.shutdown_media_duck();
        self.core.try_shutdown_speech();
        match updater::swap_and_relaunch(
            &current_exe,
            &staged_path,
            &update,
            updater::CURRENT_VERSION,
            updater::UPDATE_PUBLIC_KEY_B64,
            true,
        ) {
            Ok(()) => {
                self.quitting = true;
                self.benchmarker.cancel();
                self.core
                    .benchmark_active
                    .store(self.benchmarker.is_active(), Ordering::Relaxed);
                self.installer.cancel();
                self.tray = None;
                winput::shutdown_clipboard();
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Err(err) => {
                self.core.capture_paused.store(was_paused, Ordering::Release);
                self.core.send(Cmd::ReloadEngine);
                self.updater.set_error(err);
            }
        }
    }

    fn quit_app(&mut self, ctx: &egui::Context) -> Result<(), &'static str> {
        let was_paused = self.core.capture_paused.swap(true, Ordering::AcqRel);
        let reject = |core: &Core, message: &'static str| -> Result<(), &'static str> {
            core.capture_paused.store(was_paused, Ordering::Release);
            Err(message)
        };
        let phase = self.core.shared.lock().unwrap().phase;
        if phase == Phase::Recording {
            return reject(&self.core, "Finish or cancel the recording, then close Draftr.");
        }
        if self.core.meeting_active() {
            return reject(&self.core, "Stop or cancel the active meeting recording, then close Draftr.");
        }
        if self.core.file_import_active() {
            return reject(&self.core, "Wait for or cancel the active audio file transcription, then close Draftr.");
        }
        if phase == Phase::Working
            || self.core.draft_delivery_pending.load(Ordering::Acquire)
        {
            return reject(&self.core, "Draftr is still working. Wait for it to finish, then close Draftr.");
        }
        self.cancel_active_lab_job();
        self.flush_all_debounced();
        self.persist();
        self.drain_events();
        if self.workspace.has_unsaved_recovery() || !self.retained.is_empty() {
            return reject(&self.core, "Copy or save your recovered text before closing Draftr.");
        }
        if !self.preview() && winput::clipboard_recovery_pending() {
            return reject(&self.core, "Clipboard recovery is pending. Open Draftr and resolve it before quitting.");
        }
        self.quitting = true;
        self.call_detect_stop.store(true, Ordering::Release);
        local_llm::supervisor().request_unload();
        self.benchmarker.cancel();
        self.core
            .benchmark_active
            .store(self.benchmarker.is_active(), Ordering::Relaxed);
        self.installer.cancel();
        self.updater.cancel_or_postpone();
        storage::flush_history_updates();
        winput::shutdown_clipboard();
        self.core.shutdown_media_duck();
        self.core.try_shutdown_speech();
        ctx.send_viewport_cmd(ViewportCommand::Close);
        Ok(())
    }

    // ---------------------------------------------------------------- layouts & chrome

    fn open_tasks_count(&self) -> usize {
        self.unified_tasks.iter().filter(|t| !t.done).count()
    }

    fn render_sidebar_nav_item(
        &self,
        ui: &mut Ui,
        p: &Palette,
        page: Page,
        collapsed: bool,
        open_tasks: usize,
        time_secs: f64,
        actions: &mut Vec<UiAction>,
    ) {
        let active = page.shell_selected(self.page);
        let icon = ui::widgets::page_icon(page);
        let label = page.shell_label();
        let tip = match (page, page.shortcut_hint()) {
            (Page::Lab, _) => "Writing (Ctrl+7 Rewrite text, Ctrl+2 Prompt Lab)".to_owned(),
            (_, Some(sc)) => format!("{} ({sc})", page.label()),
            (_, None) => page.label().to_owned(),
        };
        let resp = if collapsed {
            let avail_w = ui.available_width();
            let (row_rect, resp) = ui.allocate_exact_size(vec2(avail_w, 36.0), Sense::click());
            let tile_rect = egui::Rect::from_center_size(row_rect.center(), vec2(36.0, 36.0));
            let fill = if active {
                p.sidebar_active_fill()
            } else if resp.hovered() {
                if p.dark { p.surface } else { p.surface2 }
            } else {
                Color32::TRANSPARENT
            };
            if fill != Color32::TRANSPARENT {
                ui.painter().rect_filled(tile_rect, CornerRadius::same(8), fill);
            }
            if active {
                // Crisp 2.5px left accent bar
                let bar = egui::Rect::from_min_max(
                    pos2(tile_rect.left(), tile_rect.top() + 6.0),
                    pos2(tile_rect.left() + 2.5, tile_rect.bottom() - 6.0),
                );
                ui.painter().rect_filled(bar, CornerRadius::same(2), p.accent);
            }
            let icon_col = if active || resp.hovered() { p.fg } else { p.muted };
            let icon_r = egui::Rect::from_center_size(tile_rect.center(), vec2(16.0, 16.0));
            ui::widgets::draw_icon(ui.painter(), icon_r, icon, icon_col);
            // Status badges on Meetings (pulsing dot) and Tasks (open count dot)
            if page == Page::Meetings && (self.meeting_ui.active || self.meeting_ui.summarizing) {
                let tone = if self.meeting_ui.active { p.rec } else { p.amber };
                let alpha = if self.lantern_animation && self.meeting_ui.active {
                    0.55 + 0.45 * ((time_secs * 3.6).sin() as f32 * 0.5 + 0.5)
                } else {
                    1.0
                };
                ui.painter().circle_filled(
                    pos2(tile_rect.right() - 6.0, tile_rect.top() + 6.0),
                    3.5,
                    tone.gamma_multiply(alpha),
                );
            } else if page == Page::Tasks && open_tasks > 0 {
                ui.painter().circle_filled(
                    pos2(tile_rect.right() - 6.0, tile_rect.top() + 6.0),
                    3.5,
                    p.accent,
                );
            } else if page == Page::Dictionary && !self.dictionary.suggestions.is_empty() {
                ui.painter().circle_filled(
                    pos2(tile_rect.right() - 6.0, tile_rect.top() + 6.0),
                    3.5,
                    p.amber,
                );
            }
            if resp.has_focus() {
                ui.painter().rect_stroke(
                    tile_rect,
                    CornerRadius::same(8),
                    Stroke::new(2.0_f32, p.accent),
                    egui::StrokeKind::Inside,
                );
            }
            resp.on_hover_text(tip)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            let avail_w = ui.available_width();
            let (row_rect, resp) = ui.allocate_exact_size(vec2(avail_w, 32.0), Sense::click());
            let fill = if active {
                p.sidebar_active_fill()
            } else if resp.hovered() {
                if p.dark { p.surface } else { p.surface2 }
            } else {
                Color32::TRANSPARENT
            };
            if fill != Color32::TRANSPARENT {
                ui.painter().rect_filled(row_rect, CornerRadius::same(8), fill);
            }
            if active {
                let bar = egui::Rect::from_min_max(
                    pos2(row_rect.left(), row_rect.top() + 6.0),
                    pos2(row_rect.left() + 2.5, row_rect.bottom() - 6.0),
                );
                ui.painter().rect_filled(bar, CornerRadius::same(2), p.accent);
            }
            let icon_col = if active { p.accent } else if resp.hovered() { p.fg } else { p.muted };
            let text_col = if active || resp.hovered() { p.fg } else { p.muted };
            let icon_r = egui::Rect::from_center_size(
                pos2(row_rect.left() + 17.0, row_rect.center().y),
                vec2(15.0, 15.0),
            );
            ui::widgets::draw_icon(ui.painter(), icon_r, icon, icon_col);
            ui.painter().text(
                pos2(row_rect.left() + 33.0, row_rect.center().y),
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(13.2),
                text_col,
            );
            // Optional right-side indicator (Meetings rec dot or Tasks open count badge)
            if page == Page::Meetings && (self.meeting_ui.active || self.meeting_ui.summarizing) {
                let tone = if self.meeting_ui.active { p.rec } else { p.amber };
                let alpha = if self.lantern_animation && self.meeting_ui.active {
                    0.55 + 0.45 * ((time_secs * 3.6).sin() as f32 * 0.5 + 0.5)
                } else {
                    1.0
                };
                ui.painter().circle_filled(
                    pos2(row_rect.right() - 11.0, row_rect.center().y),
                    4.0,
                    tone.gamma_multiply(alpha),
                );
            } else if page == Page::Tasks && open_tasks > 0 {
                let count_str = if open_tasks > 99 { "99+".to_owned() } else { open_tasks.to_string() };
                let pill_w = if count_str.len() > 2 { 26.0 } else { 20.0 };
                let pill_r = egui::Rect::from_center_size(
                    pos2(row_rect.right() - pill_w * 0.5 - 6.0, row_rect.center().y),
                    vec2(pill_w, 17.0),
                );
                ui.painter().rect_filled(pill_r, CornerRadius::same(6), p.accent);
                ui.painter().text(
                    pill_r.center(),
                    Align2::CENTER_CENTER,
                    count_str,
                    FontId::proportional(10.5),
                    p.accent_fg,
                );
            } else if page == Page::Dictionary && !self.dictionary.suggestions.is_empty() {
                ui.painter().circle_filled(
                    pos2(row_rect.right() - 11.0, row_rect.center().y),
                    4.0,
                    p.amber,
                );
            }
            if resp.has_focus() {
                ui.painter().rect_stroke(
                    row_rect,
                    CornerRadius::same(8),
                    Stroke::new(2.0_f32, p.accent),
                    egui::StrokeKind::Inside,
                );
            }
            let r = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if page == Page::Dictionary || page.shortcut_hint().is_some() {
                r.on_hover_text(tip)
            } else {
                r
            }
        };
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, label));
        self.tour_registry.track(page.tour_target_id(), &resp);
        if resp.clicked() {
            actions.push(page.shell_action());
        }
    }

    fn render_sidebar_checklist_card(
        &self,
        ui: &mut Ui,
        p: &Palette,
        collapsed: bool,
        actions: &mut Vec<UiAction>,
    ) {
        if self.checklist.dismissed {
            return;
        }
        let done = self.checklist.completed_count();
        let total = self.checklist.total_count();
        let frac = self.checklist.progress_fraction();
        let next_item = self.checklist.next_pending();

        if collapsed {
            let label = format!("{done}/{total}");
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
            let pill = egui::Rect::from_center_size(r.center(), vec2(40.0, 24.0));
            ui.painter().rect_filled(pill, CornerRadius::same(7), p.info_banner_fill());
            ui.painter().rect_stroke(
                pill,
                CornerRadius::same(7),
                Stroke::new(1.0_f32, p.accent.gamma_multiply(0.65)),
                egui::StrokeKind::Inside,
            );
            ui.painter().text(
                pill.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(11.0),
                p.fg,
            );
            let resp = resp
                .on_hover_text(format!("Setup Checklist: {done}/{total} complete"))
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            self.tour_registry.track("sidebar.checklist", &resp);
            if resp.clicked() {
                if let Some(m) = next_item {
                    actions.push(UiAction::ChecklistOpenItem(m.id.to_owned()));
                } else {
                    actions.push(UiAction::GoPage(Page::Help));
                }
            }
        } else {
            let mut open_clicked = false;
            let mut dismiss_clicked = false;
            let frame_resp = ui::widgets::vframe(
                ui,
                Frame::default()
                    .fill(p.info_banner_fill())
                    .stroke(Stroke::new(1.0_f32, blend(p.line_soft(), p.accent, 0.45)))
                    .corner_radius(CornerRadius::same(9))
                    .inner_margin(Margin::symmetric(10, 8)),
                |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let title = if self.checklist.is_celebration() {
                            format!("Setup complete ({done}/{total})")
                        } else {
                            format!("Setup · {done}/{total}")
                        };
                        let lbl_resp = ui
                            .add(
                                egui::Label::new(
                                    RichText::new(title).size(12.0).strong().color(p.fg),
                                )
                                .sense(Sense::click()),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if lbl_resp.clicked() {
                            open_clicked = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (xr, xresp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                            ui::widgets::draw_close_x(
                                ui.painter(),
                                xr.shrink(2.0),
                                if xresp.hovered() { p.fg } else { p.muted },
                            );
                            if xresp
                                .on_hover_text("Dismiss setup checklist")
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                dismiss_clicked = true;
                            }
                        });
                    });
                    if let Some(next) = next_item {
                        let next_resp = ui
                            .add(
                                egui::Label::new(
                                    RichText::new(format!("Next: {}", next.title))
                                        .size(11.0)
                                        .color(p.muted),
                                )
                                .truncate()
                                .sense(Sense::click()),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if next_resp.clicked() {
                            open_clicked = true;
                        }
                    }
                    ui.add_space(4.0);
                    let (bar_r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
                    ui.painter()
                        .rect_filled(bar_r, CornerRadius::same(2), p.surface2);
                    if frac > 0.0 {
                        let fill_r = egui::Rect::from_min_size(
                            bar_r.min,
                            vec2((bar_r.width() * frac).max(4.0), bar_r.height()),
                        );
                        ui.painter()
                            .rect_filled(fill_r, CornerRadius::same(2), p.accent);
                    }
                },
            )
            .response;
            self.tour_registry.track("sidebar.checklist", &frame_resp);
            if dismiss_clicked {
                actions.push(UiAction::ChecklistDismiss);
            } else if open_clicked {
                if let Some(m) = next_item {
                    actions.push(UiAction::ChecklistOpenItem(m.id.to_owned()));
                } else {
                    actions.push(UiAction::GoPage(Page::Help));
                }
            }
        }
    }

    fn render_dictation_only_shell(&mut self, ctx: &egui::Context, p: &Palette) -> Vec<UiAction> {
        let mut actions = Vec::new();
        let win_w = ctx.screen_rect().width();
        let narrow = win_w < 560.0;
        let pad_x: i8 = if narrow { 12 } else if win_w < 680.0 { 16 } else { 24 };
        let mark_size = if narrow { 24.0 } else { 28.0 };
        let show_wordmark = win_w >= 660.0;
        let font_size = if narrow { 12.5 } else { 13.5 };
        let btn_pad_x = if narrow { 8.0 } else { 10.0 };
        let full_label = if win_w < 540.0 { "Full" } else { "Full Workspace" };

        egui::TopBottomPanel::top("dictation-only-rail")
            .exact_height(RAIL_H)
            .show_separator_line(false)
            .frame(Frame::default().fill(p.nav).inner_margin(Margin::symmetric(pad_x, 0)))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let pad = f32::from(pad_x);
                ui.painter().line_segment(
                    [pos2(rect.left() - pad, rect.bottom()), pos2(rect.right() + pad, rect.bottom())],
                    Stroke::new(1.0_f32, p.line_soft()),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if nav_pill_sized(ui, p, "Quit", false, false, font_size, btn_pad_x)
                        .on_hover_text("Quit Draftr completely")
                        .clicked()
                    {
                        actions.push(UiAction::RequestQuit);
                    }
                    ui.add_space(6.0);
                    let prev_pad = ui.spacing().button_padding;
                    ui.spacing_mut().button_padding = vec2(btn_pad_x, 5.0);
                    let full_btn = egui::Button::new(
                        RichText::new(full_label).size(font_size).color(p.muted),
                    )
                    .fill(Color32::TRANSPARENT)
                    .stroke(Stroke::new(1.0_f32, p.line_soft()))
                    .corner_radius(CornerRadius::same(7))
                    .min_size(vec2(0.0, 30.0));
                    let full_resp = ui
                        .add(full_btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Switch to Full Workspace (Prompt Lab, Meetings, Tasks & more)");
                    ui.spacing_mut().button_padding = prev_pad;
                    if full_resp.clicked() {
                        actions.push(UiAction::SetDictationOnly(false));
                    }
                    if win_w >= 760.0 {
                        ui.add_space(6.0);
                        let (status_lbl, status_col) = self.shell_status_badge(p);
                        ui::widgets::badge(ui, p, status_lbl, Some(status_col));
                    }
                    ui.add_space(8.0);
                    let left_w = ui.available_width().max(120.0);
                    ui.allocate_ui_with_layout(
                        vec2(left_w, RAIL_H),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.set_max_width(left_w);
                            ui.spacing_mut().item_spacing.x = if narrow { 6.0 } else { 8.0 };
                            ui::widgets::brand_mark(ui, p, mark_size);
                            if show_wordmark {
                                ui.add_space(2.0);
                                ui::widgets::brand_wordmark(ui, p, 18.5);
                            }
                            ui.add_space(if narrow { 4.0 } else { 10.0 });
                            Frame::default()
                                .fill(p.bg)
                                .stroke(Stroke::new(1.0_f32, p.line_soft()))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::same(3))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 2.0;
                                        for pg in Page::DICTATION_ONLY {
                                            let lbl = match pg {
                                                Page::Dictate => "Dictate",
                                                Page::Dictionary => "Dictionary",
                                                Page::Settings => "Settings",
                                                _ => pg.label(),
                                            };
                                            let resp = nav_pill_sized(
                                                ui,
                                                p,
                                                lbl,
                                                self.page == pg,
                                                false,
                                                font_size,
                                                if narrow { 7.0 } else { btn_pad_x },
                                            );
                                            if resp.clicked() {
                                                actions.push(UiAction::GoPage(pg));
                                            }
                                        }
                                    });
                                });
                        },
                    );
                });
            });

        let max_w = if narrow { 480.0 } else { 820.0 };
        let margin = if narrow {
            Margin::symmetric(14, 14)
        } else {
            Margin::symmetric(16, 16)
        };
        self.render_central(ctx, p, max_w, margin, &mut actions);
        actions
    }

    fn render_mode_picker_modal(&mut self, ctx: &egui::Context, p: &Palette) {
        if !self.show_mode_picker {
            return;
        }
        let esc_pressed = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, egui::Key::Escape));
        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("draftr_mode_picker_backdrop"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .interactable(true)
            .show(ctx, |ui| {
                let (bg_rect, _) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(bg_rect, CornerRadius::ZERO, p.spotlight_scrim());
            });

        let mut picked: Option<bool> = esc_pressed.then_some(false);
        let win_w = (screen.width() - 32.0).clamp(280.0, 640.0);
        let stacked = screen.width() < 560.0;
        let scroll_max_h = (screen.height() - 64.0).clamp(220.0, 520.0);

        egui::Window::new("Choose your workspace")
            .id(egui::Id::new("draftr_mode_picker_modal"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .default_width(640.0)
            .max_width(680.0)
            .default_height(380.0)
            .max_height(560.0)
            .frame(
                Frame::default()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.5_f32, p.accent))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::same(16)),
            )
            .show(ctx, |ui| {
                let inner_w = (win_w - 32.0).max(240.0);
                ui.set_width(inner_w);
                ui.set_max_width(inner_w);
                egui::ScrollArea::vertical()
                    .max_height(scroll_max_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.set_width(inner_w);
                        ui.horizontal(|ui| {
                            ui::widgets::brand_mark(ui, p, 24.0);
                            ui.add_space(6.0);
                            ui::widgets::page_title(ui, p, "Choose your Draftr mode");
                        });
                        ui.add_space(2.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new("Pick the experience that fits how you work today.")
                                    .size(12.5)
                                    .color(p.muted),
                            )
                            .wrap(),
                        );
                        ui.add_space(10.0);

                        let gap = 12.0;
                        let card_w = if stacked {
                            inner_w
                        } else {
                            ((inner_w - gap) * 0.5).floor().max(220.0)
                        };
                        let card_min_h = if stacked { 0.0 } else { 176.0 };

                        let draw_card = |ui: &mut Ui,
                                         dictation_only: bool,
                                         icon: ui::widgets::Icon,
                                         title: &str,
                                         desc: &str,
                                         bullets: &[&str],
                                         cta: &str,
                                         primary: bool,
                                         picked: &mut Option<bool>| {
                            Frame::default()
                                .fill(p.card_fill())
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if primary {
                                        blend(p.line, p.accent, 0.45)
                                    } else {
                                        p.line_soft()
                                    },
                                ))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::same(12))
                                .show(ui, |ui| {
                                    let body_w = (card_w - 24.0).max(160.0);
                                    ui.allocate_ui_with_layout(
                                        vec2(body_w, card_min_h),
                                        Layout::top_down(Align::Min),
                                        |ui| {
                                            ui.set_width(body_w);
                                            ui.set_max_width(body_w);
                                            ui.horizontal(|ui| {
                                                let (icon_r, _) =
                                                    ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                                                ui.painter().rect_filled(
                                                    icon_r,
                                                    CornerRadius::same(7),
                                                    blend(p.surface, p.accent, if p.dark { 0.20 } else { 0.14 }),
                                                );
                                                ui::widgets::draw_icon(
                                                    ui.painter(),
                                                    icon_r.shrink(5.5),
                                                    icon,
                                                    p.accent,
                                                );
                                                ui.add_space(6.0);
                                                ui.label(
                                                    RichText::new(title).size(15.0).strong().color(p.fg),
                                                );
                                            });
                                            ui.add_space(6.0);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(desc).size(12.2).color(p.muted),
                                                )
                                                .wrap(),
                                            );
                                            ui.add_space(8.0);
                                            for b in bullets {
                                                ui.horizontal_top(|ui| {
                                                    let (cr, _) = ui.allocate_exact_size(
                                                        vec2(14.0, 15.0),
                                                        Sense::hover(),
                                                    );
                                                    let icon_r = egui::Rect::from_center_size(
                                                        cr.center(),
                                                        vec2(10.5, 10.5),
                                                    );
                                                    ui::widgets::draw_icon(
                                                        ui.painter(),
                                                        icon_r,
                                                        ui::widgets::Icon::Check,
                                                        p.green,
                                                    );
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(*b).size(11.8).color(p.fg),
                                                        )
                                                        .wrap(),
                                                    );
                                                });
                                                ui.add_space(2.0);
                                            }
                                            ui.add_space(8.0);
                                            let btn = if primary {
                                                ui::widgets::primary_btn(ui, p, cta, true)
                                            } else {
                                                ui::widgets::secondary_btn(ui, p, cta, true)
                                            };
                                            if btn.clicked() {
                                                *picked = Some(dictation_only);
                                            }
                                        },
                                    );
                                });
                        };

                        let cards = [
                            (
                                true,
                                ui::widgets::Icon::Mic,
                                "Dictation Only",
                                "Fast, distraction-free voice-to-text into any app.",
                                [
                                    "Global hotkey dictation & live preview",
                                    "Dictionary, voice snippets & AI cleanup",
                                    "Clean 3-tab top bar with zero clutter",
                                ],
                                "Start in Dictation Only",
                                true,
                            ),
                            (
                                false,
                                ui::widgets::Icon::Lab,
                                "Full Workspace",
                                "All dictation, Prompt Lab, meetings, and productivity tools.",
                                [
                                    "Prompt Lab, Command Mode & Ask Screen",
                                    "Local Meeting notes, Scratchpad & Tasks",
                                    "Insights, Transforms, Style & Integrations",
                                ],
                                "Start in Full Workspace",
                                false,
                            ),
                        ];
                        let mut render_cards = |ui: &mut Ui| {
                            for (idx, (dictation_only, icon, title, desc, bullets, cta, primary)) in
                                cards.iter().enumerate()
                            {
                                if stacked && idx > 0 {
                                    ui.add_space(gap);
                                }
                                draw_card(
                                    ui,
                                    *dictation_only,
                                    *icon,
                                    title,
                                    desc,
                                    bullets,
                                    cta,
                                    *primary,
                                    &mut picked,
                                );
                            }
                        };
                        if stacked {
                            render_cards(ui);
                        } else {
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                render_cards(ui);
                            });
                        }

                        ui.add_space(8.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(
                                    "You can switch between modes anytime in one click without losing any data.",
                                )
                                .size(11.8)
                                .color(p.muted),
                            )
                            .wrap(),
                        );
                    });
            });

        if let Some(dictation_only) = picked {
            self.show_mode_picker = false;
            self.core.capture_paused.store(false, Ordering::Relaxed);
            self.set_dictation_only(dictation_only);
            self.persist();
        }
    }

    fn dismiss_whats_new(&mut self) {
        self.show_whats_new = false;
        self.settings.last_seen_version = updater::CURRENT_VERSION.to_owned();
        if !self.preview() {
            self.persist();
        }
    }

    fn paint_whats_new_visual(
        ui: &Ui,
        canvas: egui::Rect,
        p: &Palette,
        visual: crate::release_notes::HighlightVisual,
        anim_t: f32,
        version: &str,
    ) {
        use crate::release_notes::HighlightVisual;
        use eframe::egui::{pos2, vec2, Align2, Color32, CornerRadius, FontFamily, FontId, Rect, Stroke, StrokeKind};

        let painter = ui.painter().with_clip_rect(canvas);
        painter.rect_filled(canvas, CornerRadius::same(9), p.card_fill());
        painter.rect_stroke(
            canvas,
            CornerRadius::same(9),
            Stroke::new(1.0_f32, p.line_soft()),
            StrokeKind::Inside,
        );

        let semibold = FontFamily::Name("semibold".into());
        let inner = canvas.shrink2(vec2(14.0, 10.0));

        match visual {
            HighlightVisual::InsightsDrillDown => {
                let (b_fg, b_fill, b_stroke) = ui::widgets::badge_colors(p, Some(p.green), false);
                let b_font = FontId::new(10.0, semibold.clone());
                let b_galley = ui.fonts(|f| f.layout_no_wrap("+28%".into(), b_font.clone(), b_fg));
                let badge_w = (b_galley.size().x + 14.0).max(40.0);
                let badge_r = Rect::from_min_size(pos2(inner.right() - badge_w, inner.top() - 1.0), vec2(badge_w, 18.0));

                let hdr_font = FontId::new(10.0, semibold.clone());
                let full_hdr = "TOTAL WORDS · CLICK ANY BAR";
                let hdr_w = ui.fonts(|f| f.layout_no_wrap(full_hdr.into(), hdr_font.clone(), p.muted).size().x);
                let hdr_txt = if hdr_w <= (inner.width() - badge_w - 8.0) {
                    full_hdr
                } else {
                    "TOTAL WORDS"
                };
                painter.text(
                    inner.left_top(),
                    Align2::LEFT_TOP,
                    hdr_txt,
                    hdr_font,
                    p.muted,
                );
                painter.rect_filled(badge_r, CornerRadius::same(9), b_fill);
                painter.rect_stroke(badge_r, CornerRadius::same(9), b_stroke, StrokeKind::Inside);
                painter.text(badge_r.center(), Align2::CENTER_CENTER, "+28%", b_font, b_fg);

                // 7 bars with animated cursor clicking bar #4
                let bars_top = inner.top() + 26.0;
                let bars_bot = inner.bottom() - 28.0;
                let max_h = (bars_bot - bars_top).max(24.0);
                painter.line_segment(
                    [pos2(inner.left(), bars_bot), pos2(inner.right(), bars_bot)],
                    Stroke::new(1.0_f32, p.line_soft()),
                );
                let heights = [0.35_f32, 0.52, 0.28, 0.68, 0.94, 0.45, 0.60];
                let gap = 6.0_f32;
                let bw = ((inner.width() - gap * 6.0) / 7.0).max(8.0);
                let clicked_phase = (0.42..=0.80).contains(&anim_t);
                let mut target_pt = pos2(inner.center().x, bars_top + max_h * 0.4);
                for (i, &frac) in heights.iter().enumerate() {
                    let x0 = inner.left() + i as f32 * (bw + gap);
                    let bh = max_h * frac;
                    let br = Rect::from_min_max(pos2(x0, bars_bot - bh), pos2(x0 + bw, bars_bot));
                    let col = if i == 4 && clicked_phase {
                        p.fg
                    } else {
                        Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 205)
                    };
                    painter.rect_filled(br, CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 }, col);
                    if i == 4 {
                        target_pt = pos2(br.center().x, br.top() + bh * 0.35);
                    }
                }

                // Animated pointer
                let start_pt = pos2(inner.left() + bw * 1.5, bars_bot - 12.0);
                let move_t = (anim_t / 0.38).clamp(0.0, 1.0);
                let ease = move_t * move_t * (3.0 - 2.0 * move_t);
                let cur_pt = pos2(
                    start_pt.x + (target_pt.x - start_pt.x) * ease,
                    start_pt.y + (target_pt.y - start_pt.y) * ease,
                );
                let press_r = if (0.38..=0.50).contains(&anim_t) { 4.5 } else { 6.0 };
                painter.circle_filled(
                    cur_pt,
                    press_r + 3.5,
                    Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 70),
                );
                painter.circle_filled(cur_pt, press_r, p.accent);
                painter.circle_stroke(cur_pt, press_r, Stroke::new(1.5_f32, p.fg));

                // Animated History jump pill (AA contrast in both active and resting states)
                let (p_fg, p_fill, p_stroke) = if clicked_phase {
                    ui::widgets::badge_colors(p, Some(p.green), false)
                } else {
                    (p.muted, p.surface2, Stroke::new(1.0_f32, p.line))
                };
                let pill_font = FontId::new(10.8, semibold);
                let full_pill = "-> Opens History for that day";
                let pill_galley = ui.fonts(|f| f.layout_no_wrap(full_pill.into(), pill_font.clone(), p_fg));
                let pill_txt = if pill_galley.size().x + 16.0 <= inner.width() {
                    full_pill
                } else {
                    "-> History for day"
                };
                let pill_txt_w = ui.fonts(|f| f.layout_no_wrap(pill_txt.into(), pill_font.clone(), p_fg).size().x);
                let pill_w = (pill_txt_w + 16.0).min(inner.width());
                let pill_rect = Rect::from_min_size(pos2(inner.left(), inner.bottom() - 21.0), vec2(pill_w, 20.0));
                painter.rect_filled(pill_rect, CornerRadius::same(6), p_fill);
                painter.rect_stroke(pill_rect, CornerRadius::same(6), p_stroke, StrokeKind::Inside);
                painter.text(
                    pos2(pill_rect.left() + 8.0, pill_rect.center().y),
                    Align2::LEFT_CENTER,
                    pill_txt,
                    pill_font,
                    p_fg,
                );
            }
            HighlightVisual::VocabTriage => {
                let hero_font = FontId::new(14.5, semibold.clone());
                let hero_txt = "wisper -> Whisper";
                let hero_w = ui.fonts(|f| f.layout_no_wrap(hero_txt.into(), hero_font.clone(), p.fg).size().x);
                let counter_w = ui.fonts(|f| f.layout_no_wrap("1/25".into(), FontId::monospace(11.0), p.faint).size().x);
                painter.text(inner.left_top(), Align2::LEFT_TOP, hero_txt, hero_font, p.fg);

                let (t_fg, t_fill, t_stroke) = ui::widgets::badge_colors(p, Some(p.accent), false);
                let t_font = FontId::new(10.0, semibold.clone());
                let t_w = ui.fonts(|f| f.layout_no_wrap("Correction".into(), t_font.clone(), t_fg).size().x) + 14.0;
                let tag_x = inner.left() + hero_w + 8.0;
                if tag_x + t_w <= inner.right() - counter_w - 8.0 {
                    let tag_r = Rect::from_min_size(pos2(tag_x, inner.top()), vec2(t_w, 18.0));
                    painter.rect_filled(tag_r, CornerRadius::same(9), t_fill);
                    painter.rect_stroke(tag_r, CornerRadius::same(9), t_stroke, StrokeKind::Inside);
                    painter.text(tag_r.center(), Align2::CENTER_CENTER, "Correction", t_font, t_fg);
                }
                painter.text(
                    inner.right_top(),
                    Align2::RIGHT_TOP,
                    "1/25",
                    FontId::monospace(11.0),
                    p.faint,
                );
                painter.text(
                    pos2(inner.left(), inner.top() + 26.0),
                    Align2::LEFT_TOP,
                    "Fixed 3x in Cursor · Dec 3",
                    FontId::new(11.2, FontFamily::Proportional),
                    p.muted,
                );

                // Action row with animated Y keycap press
                let row_y = inner.bottom() - 28.0;
                let y_pressed = (0.40..=0.72).contains(&anim_t);
                let add_r = Rect::from_min_size(pos2(inner.left(), row_y), vec2(44.0, 24.0));
                painter.rect_filled(add_r, CornerRadius::same(6), p.accent);
                painter.text(add_r.center(), Align2::CENTER_CENTER, "Add", FontId::new(11.2, semibold.clone()), p.accent_fg);

                let y_off = if y_pressed { 1.5 } else { 0.0 };
                let y_key = Rect::from_min_size(pos2(add_r.right() + 5.0, row_y + 1.0 + y_off), vec2(22.0, 22.0));
                painter.rect_filled(y_key, CornerRadius::same(5), if y_pressed { p.accent } else { p.surface2 });
                painter.rect_stroke(y_key, CornerRadius::same(5), Stroke::new(1.0_f32, if y_pressed { p.accent } else { p.line }), StrokeKind::Inside);
                painter.text(y_key.center(), Align2::CENTER_CENTER, "Y", FontId::monospace(10.5), if y_pressed { p.accent_fg } else { p.fg });

                let ign_r = Rect::from_min_size(pos2(y_key.right() + 8.0, row_y), vec2(54.0, 24.0));
                painter.rect_filled(ign_r, CornerRadius::same(6), p.surface2);
                painter.rect_stroke(ign_r, CornerRadius::same(6), Stroke::new(1.0_f32, p.line), StrokeKind::Inside);
                painter.text(ign_r.center(), Align2::CENTER_CENTER, "Ignore", FontId::new(11.0, semibold.clone()), p.fg);

                let n_key = Rect::from_min_size(pos2(ign_r.right() + 5.0, row_y + 1.0), vec2(22.0, 22.0));
                painter.rect_filled(n_key, CornerRadius::same(5), p.surface2);
                painter.rect_stroke(n_key, CornerRadius::same(5), Stroke::new(1.0_f32, p.line), StrokeKind::Inside);
                painter.text(n_key.center(), Align2::CENTER_CENTER, "N", FontId::monospace(10.5), p.muted);

                // Animated saved chip on right when space permits (AA contrast in both states)
                let saved_active = (0.48..=0.88).contains(&anim_t);
                let (s_fg, s_fill, s_stroke) = if saved_active {
                    ui::widgets::badge_colors(p, Some(p.green), false)
                } else {
                    (p.muted, p.surface2, Stroke::new(1.0_f32, p.line))
                };
                let s_font = FontId::new(10.0, semibold);
                let s_w = ui.fonts(|f| f.layout_no_wrap("Saved & synced".into(), s_font.clone(), s_fg).size().x) + 16.0;
                let saved_r = Rect::from_min_size(pos2(inner.right() - s_w, row_y + 2.0), vec2(s_w, 20.0));
                if saved_r.left() > n_key.right() + 6.0 {
                    painter.rect_filled(saved_r, CornerRadius::same(9), s_fill);
                    painter.rect_stroke(saved_r, CornerRadius::same(9), s_stroke, StrokeKind::Inside);
                    painter.text(saved_r.center(), Align2::CENTER_CENTER, "Saved & synced", s_font, s_fg);
                }
            }
            HighlightVisual::StorageAndContrast => {
                painter.text(
                    inner.left_top(),
                    Align2::LEFT_TOP,
                    "MODEL STORAGE",
                    FontId::new(10.5, semibold.clone()),
                    p.muted,
                );
                painter.text(
                    inner.right_top(),
                    Align2::RIGHT_TOP,
                    "5.2 GB",
                    FontId::new(13.5, semibold.clone()),
                    p.fg,
                );

                // Crisp 3-segment bar (outer=5, inner=1) with theme-aware sweep highlight
                let bar_r = Rect::from_min_size(pos2(inner.left(), inner.top() + 34.0), vec2(inner.width(), 11.0));
                painter.rect_filled(bar_r, CornerRadius::same(5), p.surface2);
                let gap = 2.0_f32;
                let usable = (bar_r.width() - gap * 2.0).max(12.0);
                let fracs = [(0.24_f32, p.accent, 0), (0.69, p.green, 1), (0.07, p.amber, 2)];
                let mut cur_x = bar_r.left();
                for (frac, col, idx) in fracs {
                    let w = if idx == 2 {
                        (bar_r.right() - cur_x).max(6.0)
                    } else {
                        (usable * frac).max(8.0)
                    };
                    let left_r = if idx == 0 { 5 } else { 1 };
                    let right_r = if idx == 2 { 5 } else { 1 };
                    let sr = Rect::from_min_size(pos2(cur_x, bar_r.top()), vec2(w, bar_r.height()));
                    painter.rect_filled(
                        sr,
                        CornerRadius { nw: left_r, ne: right_r, sw: left_r, se: right_r },
                        col,
                    );
                    cur_x += w + gap;
                }
                let sweep_x = bar_r.left() + (bar_r.width() - 36.0).max(0.0) * anim_t;
                let sweep_r = Rect::from_min_size(pos2(sweep_x, bar_r.top()), vec2(36.0_f32.min(bar_r.width()), bar_r.height()));
                painter.rect_filled(
                    sweep_r,
                    CornerRadius::same(4),
                    Color32::from_rgba_unmultiplied(p.fg.r(), p.fg.g(), p.fg.b(), if p.dark { 42 } else { 32 }),
                );

                // Measured legend row (never overflows inner.right() at high zoom)
                let leg_y = inner.bottom() - 16.0;
                let leg_font = FontId::new(11.0, FontFamily::Proportional);
                let mut lx = inner.left();
                for (lbl, col) in [("Speech", p.accent), ("Local AI", p.green), ("Runtimes", p.amber)] {
                    let gw = ui.fonts(|f| f.layout_no_wrap(lbl.into(), leg_font.clone(), p.muted).size().x);
                    if lx + 12.0 + gw > inner.right() + 1.0 {
                        break;
                    }
                    painter.circle_filled(pos2(lx + 4.0, leg_y), 3.5, col);
                    painter.text(
                        pos2(lx + 11.0, leg_y),
                        Align2::LEFT_CENTER,
                        lbl,
                        leg_font.clone(),
                        p.muted,
                    );
                    lx += 11.0 + gw + 14.0;
                }
            }
            HighlightVisual::Generic => {
                let icon_r = Rect::from_center_size(pos2(inner.center().x, inner.center().y - 12.0), vec2(26.0, 26.0));
                ui::widgets::draw_icon(&painter, icon_r, ui::widgets::Icon::Sparkle, p.accent);
                painter.text(
                    pos2(inner.center().x, inner.center().y + 18.0),
                    Align2::CENTER_CENTER,
                    format!("Draftr v{version}"),
                    FontId::new(13.5, semibold),
                    p.fg,
                );
            }
            HighlightVisual::PromptLabFooterAndAi => {
                // Header strip: Built-in AI badge + right status label
                let badge_txt = "Built-in · Qwen 2.5";
                let b_font = FontId::new(10.0, semibold.clone());
                let (b_fg, b_fill, b_stroke) = ui::widgets::badge_colors(p, Some(p.green), false);
                let bw = (ui.fonts(|f| f.layout_no_wrap(badge_txt.into(), b_font.clone(), b_fg).size().x) + 14.0)
                    .min(inner.width() * 0.68);
                let b_rect = Rect::from_min_size(inner.left_top(), vec2(bw, 18.0));
                painter.rect_filled(b_rect, CornerRadius::same(9), b_fill);
                painter.rect_stroke(b_rect, CornerRadius::same(9), b_stroke, StrokeKind::Inside);
                painter.text(b_rect.center(), Align2::CENTER_CENTER, badge_txt, b_font, b_fg);

                if inner.width() >= 250.0 {
                    painter.text(
                        pos2(inner.right(), inner.top() + 9.0),
                        Align2::RIGHT_CENTER,
                        "Pinned footer",
                        FontId::new(10.0, semibold.clone()),
                        p.muted,
                    );
                }

                // Scrollable middle cards drifting behind a rock-steady pinned footer
                let scroll_top = inner.top() + 24.0;
                let footer_h = 30.0_f32;
                let footer_top = inner.bottom() - footer_h;
                let scroll_clip = Rect::from_min_max(
                    pos2(inner.left(), scroll_top),
                    pos2(inner.right(), footer_top - 4.0),
                );
                let scroll_p = ui.painter().with_clip_rect(scroll_clip);
                let phase = ((anim_t * 2.0 * std::f32::consts::PI).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
                let scroll_off = phase * 16.0;
                let c1 = Rect::from_min_size(
                    pos2(inner.left(), scroll_top + 2.0 - scroll_off),
                    vec2(inner.width(), 24.0),
                );
                let c2 = Rect::from_min_size(
                    pos2(inner.left(), c1.bottom() + 6.0),
                    vec2(inner.width(), 24.0),
                );
                for (r, lbl) in [(c1, "Draft · Ask for 3 crisp bullets"), (c2, "Annotations · 2 checked")] {
                    scroll_p.rect_filled(r, CornerRadius::same(5), p.surface2);
                    scroll_p.rect_stroke(r, CornerRadius::same(5), Stroke::new(1.0_f32, p.line_soft()), StrokeKind::Inside);
                    scroll_p.text(
                        pos2(r.left() + 8.0, r.center().y),
                        Align2::LEFT_CENTER,
                        lbl,
                        FontId::new(10.5, FontFamily::Proportional),
                        p.muted,
                    );
                }

                // Pinned bottom bar (stays fixed & unclipped while content scrolls above)
                let bar_r = Rect::from_min_max(pos2(inner.left(), footer_top), inner.max);
                painter.rect_filled(bar_r, CornerRadius::same(6), p.nav);
                painter.line_segment(
                    [bar_r.left_top(), bar_r.right_top()],
                    Stroke::new(1.0_f32, p.line),
                );
                let eng_r = Rect::from_min_size(pos2(bar_r.left() + 6.0, bar_r.center().y - 11.0), vec2(74.0, 22.0));
                painter.rect_filled(eng_r, CornerRadius::same(6), p.accent);
                painter.text(eng_r.center(), Align2::CENTER_CENTER, "Engineer", FontId::new(10.8, semibold.clone()), p.accent_fg);

                let more_r = Rect::from_min_size(pos2(bar_r.right() - 32.0, bar_r.center().y - 11.0), vec2(26.0, 22.0));
                painter.rect_filled(more_r, CornerRadius::same(6), p.surface2);
                painter.rect_stroke(more_r, CornerRadius::same(6), Stroke::new(1.0_f32, p.line), StrokeKind::Inside);
                ui::widgets::draw_icon(
                    &painter,
                    Rect::from_center_size(more_r.center(), vec2(12.0, 12.0)),
                    ui::widgets::Icon::More,
                    p.fg,
                );
            }
            HighlightVisual::PromptLabVoiceAndRecovery => {
                // Top row: hotkey dictation waveform sliding into Draft
                let draft_box = Rect::from_min_size(inner.left_top(), vec2(inner.width(), 44.0));
                painter.rect_filled(draft_box, CornerRadius::same(7), p.surface2);
                painter.rect_stroke(
                    draft_box,
                    CornerRadius::same(7),
                    Stroke::new(1.0_f32, p.accent),
                    StrokeKind::Inside,
                );
                let wave_t = anim_t * std::f32::consts::TAU;
                for i in 0..5 {
                    let bx = draft_box.left() + 10.0 + i as f32 * 5.0;
                    let amp = 4.0 + 7.0 * (0.5 + 0.5 * (wave_t + i as f32 * 0.9).sin());
                    painter.rect_filled(
                        Rect::from_center_size(pos2(bx, draft_box.center().y), vec2(3.0, amp)),
                        CornerRadius::same(1),
                        p.accent,
                    );
                }
                let enter_t = (anim_t / 0.45).clamp(0.0, 1.0);
                let ease_out = 1.0 - (1.0 - enter_t).powi(3);
                let txt_x = draft_box.left() + 42.0 + (1.0 - ease_out) * 14.0;
                painter.text(
                    pos2(txt_x, draft_box.center().y),
                    Align2::LEFT_CENTER,
                    "Voice -> Draft automatically",
                    FontId::new(11.2, semibold.clone()),
                    p.fg,
                );

                // Bottom row: Recovery "Load into draft" + Undo banner appearance
                let rec_r = Rect::from_min_max(pos2(inner.left(), draft_box.bottom() + 10.0), inner.max);
                painter.rect_filled(rec_r, CornerRadius::same(7), p.surface);
                painter.rect_stroke(rec_r, CornerRadius::same(7), Stroke::new(1.0_f32, p.line_soft()), StrokeKind::Inside);

                let load_r = Rect::from_min_size(pos2(rec_r.left() + 8.0, rec_r.center().y - 11.0), vec2(106.0, 22.0));
                let click_phase = (0.45..=0.82).contains(&anim_t);
                painter.rect_filled(load_r, CornerRadius::same(6), if click_phase { p.accent } else { p.surface2 });
                painter.rect_stroke(load_r, CornerRadius::same(6), Stroke::new(1.0_f32, p.line), StrokeKind::Inside);
                painter.text(
                    load_r.center(),
                    Align2::CENTER_CENTER,
                    "Load into draft",
                    FontId::new(10.5, semibold.clone()),
                    if click_phase { p.accent_fg } else { p.fg },
                );

                let (u_fg, u_fill, u_stroke) = ui::widgets::badge_colors(
                    p,
                    Some(if click_phase { p.amber } else { p.green }),
                    false,
                );
                let u_lbl = if click_phase { "1-step Undo" } else { "Recovery safe" };
                let u_font = FontId::new(10.0, semibold);
                let uw = (ui.fonts(|f| f.layout_no_wrap(u_lbl.into(), u_font.clone(), u_fg).size().x) + 14.0)
                    .min((rec_r.right() - load_r.right() - 14.0).max(40.0));
                if uw >= 52.0 {
                    let ur = Rect::from_min_size(pos2(rec_r.right() - uw - 8.0, rec_r.center().y - 10.0), vec2(uw, 20.0));
                    painter.rect_filled(ur, CornerRadius::same(9), u_fill);
                    painter.rect_stroke(ur, CornerRadius::same(9), u_stroke, StrokeKind::Inside);
                    painter.text(ur.center(), Align2::CENTER_CENTER, u_lbl, u_font, u_fg);
                }
            }
            HighlightVisual::PromptLabFocusAndSafety => {
                // Top row: Esc cancels active pass cleanly
                let esc_pressed = (0.40..=0.78).contains(&anim_t);
                let pass_r = Rect::from_min_size(inner.left_top(), vec2(inner.width(), 44.0));
                painter.rect_filled(pass_r, CornerRadius::same(7), p.surface2);
                painter.rect_stroke(pass_r, CornerRadius::same(7), Stroke::new(1.0_f32, p.line_soft()), StrokeKind::Inside);

                let key_y = pass_r.center().y - 11.0 + if esc_pressed { 1.5 } else { 0.0 };
                let esc_r = Rect::from_min_size(pos2(pass_r.left() + 8.0, key_y), vec2(34.0, 22.0));
                painter.rect_filled(esc_r, CornerRadius::same(5), if esc_pressed { p.accent } else { p.surface });
                painter.rect_stroke(esc_r, CornerRadius::same(5), Stroke::new(1.0_f32, p.line), StrokeKind::Inside);
                painter.text(
                    esc_r.center(),
                    Align2::CENTER_CENTER,
                    "Esc",
                    FontId::monospace(10.5),
                    if esc_pressed { p.accent_fg } else { p.fg },
                );

                let (s_col, s_txt) = if esc_pressed {
                    (p.green, "Canceled cleanly")
                } else {
                    (p.amber, "Working · shortcuts safe")
                };
                painter.text(
                    pos2(esc_r.right() + 10.0, pass_r.center().y),
                    Align2::LEFT_CENTER,
                    s_txt,
                    FontId::new(11.0, semibold.clone()),
                    Palette::ensure_text_aa(s_col, p.surface2, p.fg),
                );

                // Bottom row: folder & secret redaction badges
                let sec_r = Rect::from_min_max(pos2(inner.left(), pass_r.bottom() + 10.0), inner.max);
                painter.rect_filled(sec_r, CornerRadius::same(7), p.surface);
                painter.rect_stroke(sec_r, CornerRadius::same(7), Stroke::new(1.0_f32, p.line_soft()), StrokeKind::Inside);
                let mut bx = sec_r.left() + 8.0;
                for (lbl, tint) in [("[REDACTED]", p.accent), ("No symlinks", p.green), ("No UNC", p.amber)] {
                    let b_font = FontId::new(10.0, semibold.clone());
                    let (fg, f, st) = ui::widgets::badge_colors(p, Some(tint), false);
                    let bw = ui.fonts(|ft| ft.layout_no_wrap(lbl.into(), b_font.clone(), fg).size().x) + 14.0;
                    if bx + bw > sec_r.right() - 6.0 {
                        break;
                    }
                    let br = Rect::from_min_size(pos2(bx, sec_r.center().y - 10.0), vec2(bw, 20.0));
                    painter.rect_filled(br, CornerRadius::same(9), f);
                    painter.rect_stroke(br, CornerRadius::same(9), st, StrokeKind::Inside);
                    painter.text(br.center(), Align2::CENTER_CENTER, lbl, b_font, fg);
                    bx += bw + 6.0;
                }
            }
            HighlightVisual::SettingsCompactHeaderAndSearch => {
                // Top: slim Compact 48px bar with Settings title + Search + Menu buttons
                let bar_r = Rect::from_min_size(inner.left_top(), vec2(inner.width(), 34.0));
                painter.rect_filled(bar_r, CornerRadius::same(7), p.surface2);
                painter.rect_stroke(
                    bar_r,
                    CornerRadius::same(7),
                    Stroke::new(1.0_f32, p.line_soft()),
                    StrokeKind::Inside,
                );
                painter.text(
                    pos2(bar_r.left() + 10.0, bar_r.center().y),
                    Align2::LEFT_CENTER,
                    "Settings · 48px",
                    FontId::new(11.2, semibold.clone()),
                    p.fg,
                );
                let search_pulse = (0.35..=0.80).contains(&anim_t);
                let menu_r = Rect::from_min_size(pos2(bar_r.right() - 28.0, bar_r.center().y - 10.0), vec2(20.0, 20.0));
                let search_r = Rect::from_min_size(pos2(menu_r.left() - 24.0, bar_r.center().y - 10.0), vec2(20.0, 20.0));
                for (btn_r, ic, active) in [
                    (search_r, ui::widgets::Icon::Search, search_pulse),
                    (menu_r, ui::widgets::Icon::Menu, false),
                ] {
                    painter.rect_filled(btn_r, CornerRadius::same(5), if active { p.accent } else { p.surface });
                    painter.rect_stroke(btn_r, CornerRadius::same(5), Stroke::new(1.0_f32, p.line), StrokeKind::Inside);
                    ui::widgets::draw_icon(
                        &painter,
                        Rect::from_center_size(btn_r.center(), vec2(11.0, 11.0)),
                        ic,
                        if active { p.accent_fg } else { p.fg },
                    );
                }

                // Bottom: 1-click search jump row
                let jump_r = Rect::from_min_max(pos2(inner.left(), bar_r.bottom() + 10.0), inner.max);
                painter.rect_filled(jump_r, CornerRadius::same(7), p.surface);
                painter.rect_stroke(
                    jump_r,
                    CornerRadius::same(7),
                    Stroke::new(1.0_f32, if search_pulse { p.accent } else { p.line_soft() }),
                    StrokeKind::Inside,
                );
                let (j_fg, j_fill, j_stroke) = ui::widgets::badge_colors(p, Some(p.accent), false);
                let pill_lbl = "Jump: Voice & AI";
                let j_font = FontId::new(10.0, semibold);
                let jw = (ui.fonts(|f| f.layout_no_wrap(pill_lbl.into(), j_font.clone(), j_fg).size().x) + 14.0)
                    .min(jump_r.width() * 0.56);
                let pr = Rect::from_min_size(pos2(jump_r.right() - jw - 8.0, jump_r.center().y - 10.0), vec2(jw, 20.0));
                painter.rect_filled(pr, CornerRadius::same(9), j_fill);
                painter.rect_stroke(pr, CornerRadius::same(9), j_stroke, StrokeKind::Inside);
                painter.text(pr.center(), Align2::CENTER_CENTER, pill_lbl, j_font, j_fg);

                painter.text(
                    pos2(jump_r.left() + 10.0, jump_r.center().y),
                    Align2::LEFT_CENTER,
                    "vram",
                    FontId::monospace(10.8),
                    p.fg,
                );
            }
            HighlightVisual::SettingsInPageDrillDowns => {
                // Top: breadcrumb bar with back arrow
                let bc_r = Rect::from_min_size(inner.left_top(), vec2(inner.width(), 32.0));
                painter.rect_filled(bc_r, CornerRadius::same(7), p.surface2);
                painter.rect_stroke(
                    bc_r,
                    CornerRadius::same(7),
                    Stroke::new(1.0_f32, p.line_soft()),
                    StrokeKind::Inside,
                );
                let back_r = Rect::from_min_size(pos2(bc_r.left() + 8.0, bc_r.center().y - 9.0), vec2(18.0, 18.0));
                painter.rect_filled(back_r, CornerRadius::same(4), p.surface);
                ui::widgets::draw_icon(
                    &painter,
                    Rect::from_center_size(back_r.center(), vec2(10.0, 10.0)),
                    ui::widgets::Icon::ArrowLeft,
                    p.fg,
                );
                painter.text(
                    pos2(back_r.right() + 8.0, bc_r.center().y),
                    Align2::LEFT_CENTER,
                    "Voice & AI / AI models",
                    FontId::new(11.0, semibold.clone()),
                    p.fg,
                );

                // Bottom: inline drill-down selector strip with animated active highlight
                let body_r = Rect::from_min_max(pos2(inner.left(), bc_r.bottom() + 10.0), inner.max);
                painter.rect_filled(body_r, CornerRadius::same(7), p.surface);
                painter.rect_stroke(body_r, CornerRadius::same(7), Stroke::new(1.0_f32, p.line_soft()), StrokeKind::Inside);

                let sel_second = (0.50..=0.92).contains(&anim_t);
                let half_w = ((body_r.width() - 22.0) * 0.5).max(60.0);
                for (idx, (lbl, active)) in [
                    ("Qwen 2.5", !sel_second),
                    ("Parakeet 0.6B", sel_second),
                ]
                .into_iter()
                .enumerate()
                {
                    let x = body_r.left() + 8.0 + idx as f32 * (half_w + 6.0);
                    let row_r = Rect::from_min_size(pos2(x, body_r.center().y - 13.0), vec2(half_w, 26.0));
                    let (fg, fill, stroke) = ui::widgets::badge_colors(
                        p,
                        if active { Some(p.accent) } else { None },
                        false,
                    );
                    painter.rect_filled(row_r, CornerRadius::same(6), if active { fill } else { p.surface2 });
                    painter.rect_stroke(row_r, CornerRadius::same(6), stroke, StrokeKind::Inside);
                    painter.text(
                        row_r.center(),
                        Align2::CENTER_CENTER,
                        lbl,
                        FontId::new(10.3, semibold.clone()),
                        if active { fg } else { p.fg },
                    );
                }
            }
            HighlightVisual::SettingsShaderJewels => {
                // Top: symbol-first All / Dark / Light filter strip
                let flt_r = Rect::from_min_size(inner.left_top(), vec2(inner.width(), 28.0));
                let active_flt = ((anim_t * 3.0) as usize) % 3;
                let mut fx = flt_r.left();
                for (i, ic) in [
                    ui::widgets::Icon::HalfCircle,
                    ui::widgets::Icon::Moon,
                    ui::widgets::Icon::Sun,
                ]
                .into_iter()
                .enumerate()
                {
                    let br = Rect::from_min_size(pos2(fx, flt_r.top() + 3.0), vec2(22.0, 22.0));
                    let sel = i == active_flt;
                    painter.rect_filled(br, CornerRadius::same(6), if sel { p.accent } else { p.surface2 });
                    painter.rect_stroke(br, CornerRadius::same(6), Stroke::new(1.0_f32, if sel { p.accent } else { p.line }), StrokeKind::Inside);
                    ui::widgets::draw_icon(
                        &painter,
                        Rect::from_center_size(br.center(), vec2(11.0, 11.0)),
                        ic,
                        if sel { p.accent_fg } else { p.fg },
                    );
                    fx += 28.0;
                }
                painter.text(
                    pos2(flt_r.right(), flt_r.center().y),
                    Align2::RIGHT_CENTER,
                    "18 Shader Jewels",
                    FontId::new(10.5, semibold),
                    p.muted,
                );

                // Bottom: interactive Shader Jewel preview row
                let themes = [
                    crate::theme::ThemeId::ClassicBlueprint,
                    crate::theme::ThemeId::Obsidian,
                    crate::theme::ThemeId::WarmCharcoal,
                    crate::theme::ThemeId::BlueprintPaper,
                    crate::theme::ThemeId::Paper,
                ];
                let active_jewel = ((anim_t * themes.len() as f32) as usize) % themes.len();
                let jewel_top = flt_r.bottom() + 10.0;
                let jewel_s = ((inner.bottom() - jewel_top).min(38.0)).max(24.0);
                let gap = 8.0;
                let max_count = ((inner.width() + gap) / (jewel_s + gap)).floor().max(1.0) as usize;
                let shown = themes.len().min(max_count);
                let total_w = shown as f32 * jewel_s + (shown.saturating_sub(1)) as f32 * gap;
                let mut jx = inner.center().x - total_w * 0.5;
                for (idx, &th) in themes.iter().take(shown).enumerate() {
                    let jr = Rect::from_min_size(pos2(jx, jewel_top), vec2(jewel_s, jewel_s));
                    ui::widgets::paint_shader_jewel(
                        &painter,
                        jr,
                        th,
                        idx == active_jewel % shown,
                        false,
                        p,
                    );
                    jx += jewel_s + gap;
                }
            }
        }
    }

    fn render_whats_new_modal(
        &mut self,
        ctx: &egui::Context,
        p: &Palette,
        actions: &mut Vec<UiAction>,
    ) {
        if !self.show_whats_new {
            return;
        }
        let entry = crate::release_notes::current();
        let slide_count = entry.highlights.len().max(1);
        if self.whats_new_slide >= slide_count {
            self.whats_new_slide = 0;
        }

        let (esc_pressed, left_pressed, right_pressed) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, egui::Key::Escape),
                i.consume_key(Modifiers::NONE, egui::Key::ArrowLeft),
                i.consume_key(Modifiers::NONE, egui::Key::ArrowRight),
            )
        });
        if slide_count > 1 {
            if left_pressed {
                self.whats_new_slide = (self.whats_new_slide + slide_count - 1) % slide_count;
            } else if right_pressed {
                self.whats_new_slide = (self.whats_new_slide + 1) % slide_count;
            }
        }
        let mut dismiss = esc_pressed;

        let anim_t = if self.lantern_animation {
            ctx.request_repaint_after(Duration::from_millis(33));
            ((ctx.input(|i| i.time) as f32) % 3.2) / 3.2
        } else {
            0.55
        };

        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("draftr_whats_new_backdrop"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .interactable(true)
            .show(ctx, |ui| {
                let (bg_rect, bg_resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter()
                    .rect_filled(bg_rect, CornerRadius::ZERO, p.spotlight_scrim());
                if bg_resp.clicked() {
                    dismiss = true;
                }
            });

        let show_walkthrough = !self.settings.dictation_only
            && crate::release_notes::has_release_walkthrough(entry.version);
        let win_w = (screen.width() - 32.0).clamp(280.0, 520.0);
        let footer_reserve = if show_walkthrough && win_w < 460.0 {
            212.0
        } else {
            165.0
        };
        let scroll_max_h = (screen.height() - footer_reserve).clamp(115.0, 390.0);
        let spotlight = crate::release_notes::spotlight_for(entry.version, self.whats_new_slide);
        let item = &entry.highlights[self.whats_new_slide];
        let cta_label_opt: Option<&str> = match spotlight.target {
            crate::release_notes::HighlightTarget::None => None,
            crate::release_notes::HighlightTarget::InsightsOverview if self.settings.dictation_only => None,
            crate::release_notes::HighlightTarget::PromptLab if self.settings.dictation_only => None,
            crate::release_notes::HighlightTarget::InsightsVocabulary if self.settings.dictation_only => {
                Some("Open Dictionary")
            }
            _ => Some(spotlight.cta_label),
        };

        egui::Window::new("What's new in Draftr")
            .id(egui::Id::new("draftr_whats_new_modal"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .default_width(500.0)
            .max_width(540.0)
            .default_height(430.0)
            .max_height((screen.height() - 24.0).clamp(280.0, 560.0))
            .frame(
                Frame::default()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.5_f32, p.accent))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::same(16)),
            )
            .show(ctx, |ui| {
                let inner_w = (win_w - 32.0).max(240.0);
                ui.set_width(inner_w);
                ui.set_max_width(inner_w);

                // Header row (pinned above ScrollArea, no Frame inside right_to_left)
                ui.horizontal(|ui| {
                    let (ic_r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                    ui::widgets::draw_icon(
                        ui.painter(),
                        ic_r,
                        ui::widgets::Icon::Sparkle,
                        p.accent,
                    );
                    ui.label(
                        RichText::new("What's new in Draftr")
                            .size(18.0)
                            .strong()
                            .color(p.fg),
                    );
                    ui::widgets::badge(
                        ui,
                        p,
                        &format!("v{}", entry.version),
                        Some(p.accent),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (xr, xresp) =
                            ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                        ui::widgets::draw_close_x(
                            ui.painter(),
                            xr,
                            if xresp.hovered() { p.fg } else { p.muted },
                        );
                        if xresp
                            .on_hover_text("Close")
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            dismiss = true;
                        }
                    });
                });

                ui.add_space(10.0);

                // Scrollable middle: visual stage + plain-English copy + carousel controls
                egui::ScrollArea::vertical()
                    .max_height(scroll_max_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.set_width(inner_w);
                        Frame::default()
                            .fill(p.bg)
                            .stroke(Stroke::new(1.0_f32, p.line))
                            .corner_radius(CornerRadius::same(11))
                            .inner_margin(Margin::same(12))
                            .show(ui, |ui| {
                                let stage_w = (inner_w - 26.0).max(180.0);
                                ui.set_width(stage_w);
                                let (canvas, _) = ui.allocate_exact_size(vec2(stage_w, 138.0), Sense::hover());
                                Self::paint_whats_new_visual(
                                    ui,
                                    canvas,
                                    p,
                                    spotlight.visual,
                                    anim_t,
                                    entry.version,
                                );
                                ui.add_space(10.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(item.title)
                                            .size(14.5)
                                            .strong()
                                            .color(p.fg),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(4.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(item.detail)
                                            .size(12.2)
                                            .color(p.muted),
                                    )
                                    .wrap(),
                                );
                            });

                        ui.add_space(10.0);

                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                            if slide_count > 1 {
                                if ui::widgets::secondary_btn(ui, p, "Prev", true)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    self.whats_new_slide = (self.whats_new_slide + slide_count - 1) % slide_count;
                                }
                                for idx in 0..slide_count {
                                    let active = idx == self.whats_new_slide;
                                    let dot_w = if active { 20.0 } else { 8.0 };
                                    let (dr, dresp) = ui.allocate_exact_size(vec2(dot_w, 18.0), Sense::click());
                                    let pill_r = egui::Rect::from_center_size(dr.center(), vec2(dot_w, 7.0));
                                    ui.painter().rect_filled(
                                        pill_r,
                                        CornerRadius::same(4),
                                        if active { p.accent } else { p.line },
                                    );
                                    if dresp
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        self.whats_new_slide = idx;
                                    }
                                }
                                if ui::widgets::secondary_btn(ui, p, "Next", true)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    self.whats_new_slide = (self.whats_new_slide + 1) % slide_count;
                                }
                            }
                            if let Some(cta_lbl) = cta_label_opt {
                                if ui::widgets::secondary_btn(ui, p, cta_lbl, true)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    match spotlight.target {
                                        crate::release_notes::HighlightTarget::InsightsOverview => {
                                            actions.push(UiAction::GoInsightsTab(InsightsTab::Overview));
                                            actions.push(UiAction::GoPage(Page::Insights));
                                        }
                                        crate::release_notes::HighlightTarget::InsightsVocabulary => {
                                            if self.settings.dictation_only {
                                                actions.push(UiAction::GoDictionaryTab(ui::DictionaryTab::Dictionary));
                                            } else {
                                                self.insights_ui.show_all_kpis = false;
                                                actions.push(UiAction::GoInsightsTab(InsightsTab::Overview));
                                                actions.push(UiAction::GoPage(Page::Insights));
                                            }
                                        }
                                        crate::release_notes::HighlightTarget::SettingsAppearance => {
                                            actions.push(UiAction::GoSettingsSection(SettingsSection::Appearance));
                                        }
                                        crate::release_notes::HighlightTarget::SettingsGeneral => {
                                            actions.push(UiAction::GoSettingsSection(SettingsSection::General));
                                        }
                                        crate::release_notes::HighlightTarget::SettingsVoiceAi => {
                                            actions.push(UiAction::GoSettingsSection(SettingsSection::VoiceAi));
                                        }
                                        crate::release_notes::HighlightTarget::PromptLab => {
                                            actions.push(UiAction::GoPage(Page::Lab));
                                        }
                                        crate::release_notes::HighlightTarget::None => {}
                                    }
                                    dismiss = true;
                                }
                            }
                        });
                    });

                ui.add_space(10.0);
                ui::widgets::hline_soft(ui, p);
                ui.add_space(8.0);

                // Pinned bottom footer row
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    if ui::widgets::ghost_btn(ui, p, "Full notes on GitHub", true).clicked() {
                        actions.push(UiAction::OpenReleaseNotesUrl(entry.version.to_owned()));
                    }
                    if inner_w >= 430.0 {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            if show_walkthrough {
                                if ui::widgets::primary_btn(ui, p, "Walk me through it", true).clicked() {
                                    actions.push(UiAction::WhatsNewStartWalkthrough);
                                    dismiss = true;
                                }
                                if ui::widgets::secondary_btn(ui, p, "Got it", true).clicked() {
                                    dismiss = true;
                                }
                            } else if ui::widgets::primary_btn(ui, p, "Got it", true).clicked() {
                                dismiss = true;
                            }
                        });
                    } else {
                        if show_walkthrough
                            && ui::widgets::primary_btn(ui, p, "Walk me through it", true).clicked()
                        {
                            actions.push(UiAction::WhatsNewStartWalkthrough);
                            dismiss = true;
                        }
                        if if show_walkthrough {
                            ui::widgets::secondary_btn(ui, p, "Got it", true)
                        } else {
                            ui::widgets::primary_btn(ui, p, "Got it", true)
                        }
                        .clicked()
                        {
                            dismiss = true;
                        }
                    }
                });
            });

        if dismiss {
            self.dismiss_whats_new();
        }
    }

    fn shell_status_badge(&self, p: &Palette) -> (&'static str, Color32) {
        if self.snap.phase == Phase::Recording || self.demo_recording {
            ("Listening", p.rec)
        } else if self.snap.phase == Phase::Working {
            ("Working", p.amber)
        } else if self.file_import.active {
            ("Transcribing", p.accent)
        } else {
            match &self.snap.engine {
                EngineState::Loading => ("Loading", p.amber),
                EngineState::Unavailable(_) => ("Offline", p.rec),
                EngineState::Ready(_) => ("Ready", p.green),
            }
        }
    }

    fn render_shell(&mut self, ctx: &egui::Context, p: &Palette) -> Vec<UiAction> {
        self.dictate_ui.hands_free = self.snap_hands_free;
        self.dictate_ui.file_picker_open = self.file_picker_rx.is_some();
        if self.settings.dictation_only {
            return self.render_dictation_only_shell(ctx, p);
        }
        let mut actions = Vec::new();
        let time_secs = ctx.input(|i| i.time);
        match self.settings.layout {
            LayoutId::Desk => {
                let win_w = ctx.screen_rect().width();
                let nav = desk_nav_metrics(win_w);
                let mut more_anchor_rect: Option<egui::Rect> = None;
                egui::TopBottomPanel::top("rail")
                    .exact_height(RAIL_H)
                    .show_separator_line(false)
                    .frame(Frame::default().fill(p.nav).inner_margin(Margin::symmetric(nav.pad_x, 0)))
                    .show(ctx, |ui| {
                        let rect = ui.max_rect();
                        let pad = f32::from(nav.pad_x);
                        ui.painter().line_segment(
                            [pos2(rect.left() - pad, rect.bottom()), pos2(rect.right() + pad, rect.bottom())],
                            Stroke::new(1.0_f32, p.line_soft()),
                        );
                        // Claim Quit on the right FIRST so nav pills can never overlap it at any width or zoom.
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if nav_pill_sized(ui, p, "Quit", false, false, nav.font_size, nav.btn_pad_x)
                                .on_hover_text("Quit Draftr completely")
                                .clicked()
                            {
                                actions.push(UiAction::RequestQuit);
                            }
                            if self.meeting_ui.active || self.meeting_ui.summarizing {
                                ui.add_space(6.0);
                                self.render_live_meeting_pill_rtl(ui, p, nav.show_wordmark, &mut actions);
                            } else if win_w >= 820.0 {
                                ui.add_space(6.0);
                                let (status_lbl, status_col) = self.shell_status_badge(p);
                                ui::widgets::badge(ui, p, status_lbl, Some(status_col));
                            }
                            ui.add_space(8.0);
                            let left_w = ui.available_width().max(120.0);
                            ui.allocate_ui_with_layout(
                                vec2(left_w, RAIL_H),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.set_max_width(left_w);
                                    egui::ScrollArea::horizontal()
                                        .id_salt("desk_nav_scroll")
                                        .auto_shrink([false, false])
                                        .scroll_bar_visibility(
                                            egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                                        )
                                        .show(ui, |ui| {
                                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                                ui.spacing_mut().item_spacing.x = nav.item_gap;
                                                ui::widgets::brand_mark(ui, p, nav.mark_size);
                                                if nav.show_wordmark {
                                                    ui.add_space(4.0);
                                                    ui::widgets::brand_wordmark(ui, p, 19.0);
                                                }
                                                ui.add_space(nav.brand_gap);
                                                Frame::default()
                                                    .fill(p.bg)
                                                    .stroke(Stroke::new(1.0_f32, p.line_soft()))
                                                    .corner_radius(CornerRadius::same(10))
                                                    .inner_margin(Margin::same(3))
                                                    .show(ui, |ui| {
                                                        ui.horizontal(|ui| {
                                                            ui.spacing_mut().item_spacing.x = 2.0;
                                                            for pg in Page::DESK_PRIMARY {
                                                                let label = pg.shell_label();
                                                                let active = pg.shell_selected(self.page);
                                                                let resp = nav_pill_sized(
                                                                    ui,
                                                                    p,
                                                                    label,
                                                                    active,
                                                                    false,
                                                                    nav.font_size,
                                                                    nav.btn_pad_x,
                                                                );
                                                                resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, label));
                                                                self.tour_registry.track(pg.tour_target_id(), &resp);
                                                                if resp.clicked() {
                                                                    actions.push(pg.shell_action());
                                                                }
                                                            }
                                                            // Crisp `More` dropdown pill with Painter chevron (zero Unicode tofu)
                                                            let more_active =
                                                                self.desk_more_open || Page::DESK_MORE.contains(&self.page);
                                                            let more_resp = desk_more_pill(
                                                                ui,
                                                                p,
                                                                more_active,
                                                                !self.dictionary.suggestions.is_empty(),
                                                                nav.font_size,
                                                                nav.btn_pad_x,
                                                            );
                                                            more_anchor_rect = Some(more_resp.rect);
                                                            if more_resp.clicked() {
                                                                self.desk_more_open = !self.desk_more_open;
                                                            }
                                                        });
                                                    });
                                            });
                                        });
                                },
                            );
                        });
                    });

                if self.desk_more_open {
                    let anchor = more_anchor_rect
                        .map(|r| pos2((r.left() - 40.0).max(12.0), r.bottom() + 6.0))
                        .unwrap_or_else(|| pos2(360.0, RAIL_H + 6.0));
                    let open_tasks = self.open_tasks_count();
                    egui::Area::new(egui::Id::new("desk-more-popover"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(anchor)
                        .constrain(true)
                        .show(ctx, |ui| {
                            Frame::default()
                                .fill(p.surface)
                                .stroke(Stroke::new(1.0_f32, p.accent.gamma_multiply(0.7)))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::same(8))
                                .shadow(egui::epaint::Shadow {
                                    offset: [0, 6],
                                    blur: 14,
                                    spread: 0,
                                    color: Color32::from_black_alpha(if p.dark { 110 } else { 36 }),
                                })
                                .show(ui, |ui| {
                                    ui.set_width(210.0);
                                    ui.spacing_mut().item_spacing.y = 3.0;
                                    for pg in Page::DESK_MORE {
                                        let active = self.page == pg;
                                        let (r, resp) =
                                            ui.allocate_exact_size(vec2(210.0, 32.0), Sense::click());
                                        let fill = if active {
                                            p.sidebar_active_fill()
                                        } else if resp.hovered() {
                                            p.surface2
                                        } else {
                                            Color32::TRANSPARENT
                                        };
                                        if fill != Color32::TRANSPARENT {
                                            ui.painter().rect_filled(r, CornerRadius::same(7), fill);
                                        }
                                        let icon_r = egui::Rect::from_center_size(
                                            pos2(r.left() + 16.0, r.center().y),
                                            vec2(15.0, 15.0),
                                        );
                                        ui::widgets::draw_icon(
                                            ui.painter(),
                                            icon_r,
                                            ui::widgets::page_icon(pg),
                                            if active { p.accent } else { p.muted },
                                        );
                                        ui.painter().text(
                                            pos2(r.left() + 32.0, r.center().y),
                                            Align2::LEFT_CENTER,
                                            pg.label(),
                                            FontId::proportional(13.0),
                                            if active || resp.hovered() { p.fg } else { p.muted },
                                        );
                                        if pg == Page::Tasks && open_tasks > 0 {
                                            ui.painter().text(
                                                pos2(r.right() - 10.0, r.center().y),
                                                Align2::RIGHT_CENTER,
                                                open_tasks.to_string(),
                                                FontId::proportional(11.5),
                                                p.accent,
                                            );
                                        } else if pg == Page::Dictionary
                                            && !self.dictionary.suggestions.is_empty()
                                        {
                                            ui.painter().circle_filled(
                                                pos2(r.right() - 12.0, r.center().y),
                                                3.5,
                                                p.amber,
                                            );
                                        }
                                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                            self.desk_more_open = false;
                                            actions.push(UiAction::GoPage(pg));
                                        }
                                    }
                                });
                        });
                }

                self.render_central(ctx, p, 920.0, Margin::symmetric(28, 20), &mut actions);
            }
            LayoutId::Sidebar => {
                let win_w = ctx.screen_rect().width();
                let effective_collapsed =
                    effective_sidebar_collapsed(self.settings.sidebar_collapsed, win_w);
                let target_w = if effective_collapsed {
                    SIDEBAR_COLLAPSED_W
                } else {
                    SIDEBAR_EXPANDED_W
                };
                let rail_w = if self.lantern_animation {
                    ctx.animate_value_with_time(
                        egui::Id::new("draftr_sidebar_width"),
                        target_w,
                        0.14,
                    )
                } else {
                    target_w
                };
                let draw_collapsed = rail_w < 120.0;
                let pad_x: i8 = if draw_collapsed { 8 } else { 12 };
                let open_tasks = self.open_tasks_count();

                egui::SidePanel::left("sidebar-rail")
                    .exact_width(rail_w)
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(Frame::default().fill(p.nav).inner_margin(Margin::symmetric(pad_x, 12)))
                    .show(ctx, |ui| {
                        let rect = ui.max_rect();
                        ui.painter().line_segment(
                            [
                                pos2(rect.right() + f32::from(pad_x), rect.top() - 12.0),
                                pos2(rect.right() + f32::from(pad_x), rect.bottom() + 12.0),
                            ],
                            Stroke::new(1.0_f32, p.line_soft()),
                        );

                        // 1. Header (Collapsed: centered Expand button; Expanded: Draftr mark + wordmark + Collapse button)
                        if draw_collapsed {
                            let (row_rect, btn_resp) =
                                ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
                            let tile_rect =
                                egui::Rect::from_center_size(row_rect.center(), vec2(36.0, 36.0));
                            if btn_resp.hovered() {
                                ui.painter().rect_filled(
                                    tile_rect,
                                    CornerRadius::same(8),
                                    if p.dark { p.surface } else { p.surface2 },
                                );
                            }
                            ui::widgets::draw_icon(
                                ui.painter(),
                                egui::Rect::from_center_size(tile_rect.center(), vec2(16.0, 16.0)),
                                ui::widgets::Icon::CollapseRight,
                                if btn_resp.hovered() { p.fg } else { p.muted },
                            );
                            if btn_resp
                                .on_hover_text("Expand sidebar (Ctrl+B)")
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                actions.push(UiAction::ToggleSidebarCollapsed);
                            }
                        } else {
                            ui.horizontal(|ui| {
                                ui.set_height(36.0);
                                ui::widgets::brand_mark(ui, p, 26.0);
                                ui.add_space(4.0);
                                ui::widgets::brand_wordmark(ui, p, 18.5);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let (btn_r, btn_resp) =
                                        ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                                    if btn_resp.hovered() {
                                        ui.painter().rect_filled(
                                            btn_r,
                                            CornerRadius::same(6),
                                            if p.dark { p.surface } else { p.surface2 },
                                        );
                                    }
                                    ui::widgets::draw_icon(
                                        ui.painter(),
                                        btn_r.shrink(5.0),
                                        ui::widgets::Icon::CollapseLeft,
                                        if btn_resp.hovered() { p.fg } else { p.muted },
                                    );
                                    if btn_resp
                                        .on_hover_text("Collapse sidebar (Ctrl+B)")
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        actions.push(UiAction::ToggleSidebarCollapsed);
                                    }
                                });
                            });
                        }

                        ui.add_space(8.0);
                        ui::widgets::hline_soft(ui, p);
                        ui.add_space(6.0);

                        // Top utility card: Live Meeting status or Setup Checklist (kept away from bottom Quit corner)
                        let has_top_utility =
                            self.meeting_ui.active || self.meeting_ui.summarizing || !self.checklist.dismissed;
                        if self.meeting_ui.active || self.meeting_ui.summarizing {
                            if draw_collapsed {
                                let tone = if self.meeting_ui.active { p.rec } else { p.amber };
                                let (r, resp) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 28.0),
                                    Sense::click(),
                                );
                                let pill = egui::Rect::from_center_size(r.center(), vec2(36.0, 24.0));
                                ui.painter().rect_filled(
                                    pill,
                                    CornerRadius::same(7),
                                    blend(p.surface, tone, 0.18),
                                );
                                ui.painter().circle_filled(pill.center(), 4.5, tone);
                                if resp
                                    .on_hover_text("Live meeting in progress — open Meetings")
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    actions.push(UiAction::GoPage(Page::Meetings));
                                }
                            } else {
                                self.render_live_meeting_sidebar_card(ui, p, &mut actions);
                            }
                        } else {
                            self.render_sidebar_checklist_card(
                                ui,
                                p,
                                draw_collapsed,
                                &mut actions,
                            );
                        }
                        if has_top_utility {
                            ui.add_space(8.0);
                        }

                        // Reserve footer height cleanly so middle nav never overlaps pinned footer
                        let footer_h = if draw_collapsed { 118.0 } else { 114.0 };
                        let mid_h = (ui.available_height() - footer_h).max(110.0);

                        // 2. Scrollable workspace navigation
                        egui::ScrollArea::vertical()
                            .id_salt("sidebar_nav_scroll")
                            .max_height(mid_h)
                            .auto_shrink([false, false])
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                            )
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 3.0;
                                if !draw_collapsed {
                                    ui.add_space(2.0);
                                    ui.label(
                                        RichText::new("WORKSPACE")
                                            .size(10.5)
                                            .strong()
                                            .color(p.faint),
                                    );
                                    ui.add_space(2.0);
                                }
                                for pg in Page::WORKSPACE_GROUP {
                                    self.render_sidebar_nav_item(
                                        ui,
                                        p,
                                        pg,
                                        draw_collapsed,
                                        open_tasks,
                                        time_secs,
                                        &mut actions,
                                    );
                                }

                            });

                        // 3. Pinned bottom utility region: Setup Checklist / Live Meeting + Settings + Help + Quit
                        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;

                            // Quit row
                            let quit_resp = if draw_collapsed {
                                let (r, resp) =
                                    ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
                                let tile = egui::Rect::from_center_size(r.center(), vec2(36.0, 34.0));
                                if resp.hovered() {
                                    ui.painter().rect_filled(
                                        tile,
                                        CornerRadius::same(8),
                                        if p.dark { p.surface } else { p.surface2 },
                                    );
                                }
                                ui::widgets::draw_icon(
                                    ui.painter(),
                                    egui::Rect::from_center_size(tile.center(), vec2(15.0, 15.0)),
                                    ui::widgets::Icon::Power,
                                    if resp.hovered() { p.fg } else { p.muted },
                                );
                                resp.on_hover_text("Quit Draftr completely")
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                            } else {
                                let (r, resp) =
                                    ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                                if resp.hovered() {
                                    ui.painter().rect_filled(
                                        r,
                                        CornerRadius::same(8),
                                        if p.dark { p.surface } else { p.surface2 },
                                    );
                                }
                                ui::widgets::draw_icon(
                                    ui.painter(),
                                    egui::Rect::from_center_size(
                                        pos2(r.left() + 17.0, r.center().y),
                                        vec2(15.0, 15.0),
                                    ),
                                    ui::widgets::Icon::Power,
                                    if resp.hovered() { p.fg } else { p.muted },
                                );
                                ui.painter().text(
                                    pos2(r.left() + 33.0, r.center().y),
                                    Align2::LEFT_CENTER,
                                    "Quit",
                                    FontId::proportional(13.0),
                                    if resp.hovered() { p.fg } else { p.muted },
                                );
                                resp.on_hover_text("Quit Draftr completely")
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                            };
                            if quit_resp.clicked() {
                                actions.push(UiAction::RequestQuit);
                            }

                            self.render_sidebar_nav_item(
                                ui,
                                p,
                                Page::Help,
                                draw_collapsed,
                                open_tasks,
                                time_secs,
                                &mut actions,
                            );
                            self.render_sidebar_nav_item(
                                ui,
                                p,
                                Page::Settings,
                                draw_collapsed,
                                open_tasks,
                                time_secs,
                                &mut actions,
                            );
                            ui.add_space(4.0);
                            ui::widgets::hline_soft(ui, p);
                            ui.add_space(4.0);
                        });
                    });

                self.render_central(ctx, p, 920.0, Margin::symmetric(28, 22), &mut actions);
            }
            LayoutId::Compact => {
                egui::TopBottomPanel::top("compact-rail")
                    .exact_height(48.0)
                    .show_separator_line(false)
                    .frame(Frame::default().fill(p.nav).inner_margin(Margin::symmetric(12, 0)))
                    .show(ctx, |ui| {
                        let rect = ui.max_rect();
                        ui.painter().line_segment(
                            [pos2(rect.left() - 12.0, rect.bottom()), pos2(rect.right() + 12.0, rect.bottom())],
                            Stroke::new(1.0_f32, p.line_soft()),
                        );
                        ui.horizontal(|ui| {
                            ui.set_height(48.0);
                            ui::widgets::brand_mark(ui, p, 24.0);
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(if self.page.is_writing_tool() { "Writing" } else { self.page.label() })
                                    .font(FontId::new(15.5, FontFamily::Name("humanist".into())))
                                    .strong()
                                    .color(p.fg),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if nav_pill_sized(ui, p, "Quit", false, false, 12.5, 8.0)
                                    .on_hover_text("Quit Draftr completely")
                                    .clicked()
                                {
                                    actions.push(UiAction::RequestQuit);
                                }
                                if self.meeting_ui.active || self.meeting_ui.summarizing {
                                    ui.add_space(6.0);
                                    self.render_live_meeting_pill_rtl(ui, p, false, &mut actions);
                                } else {
                                    let (status_lbl, status_col) = self.shell_status_badge(p);
                                    if !(self.page == Page::Dictate && status_lbl == "Ready") {
                                        ui.add_space(6.0);
                                        ui::widgets::badge(ui, p, status_lbl, Some(status_col));
                                    }
                                }
                            });
                        });
                    });

                egui::TopBottomPanel::bottom("compact-dock")
                    .exact_height(56.0)
                    .show_separator_line(false)
                    .frame(Frame::default().fill(p.nav).inner_margin(Margin::symmetric(6, 5)))
                    .show(ctx, |ui| {
                        let rect = ui.max_rect();
                        ui.painter().line_segment(
                            [pos2(rect.left() - 6.0, rect.top() - 5.0), pos2(rect.right() + 6.0, rect.top() - 5.0)],
                            Stroke::new(1.0_f32, p.line_soft()),
                        );
                        let avail_w = ui.available_width();
                        // Exact 5-column bottom dock: Home | Writing | Meet | Insights | More
                        let col_w = (avail_w / 5.0).floor().max(52.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for pg in Page::COMPACT_DOCK {
                                let short = match pg {
                                    Page::Dictate => "Home",
                                    Page::Meetings => "Meet",
                                    Page::Insights => "Insights",
                                    _ => pg.shell_label(),
                                };
                                let active = pg.shell_selected(self.page) && !self.compact_more_open;
                                let resp = compact_dock_tile(
                                    ui,
                                    p,
                                    col_w,
                                    short,
                                    ui::widgets::page_icon(pg),
                                    active,
                                    false,
                                );
                                self.tour_registry.track(pg.tour_target_id(), &resp);
                                if resp.clicked() {
                                    self.compact_more_open = false;
                                    actions.push(pg.shell_action());
                                }
                            }
                            let more_active =
                                self.compact_more_open || Page::COMPACT_MORE.contains(&self.page);
                            let more_resp = compact_dock_tile(
                                ui,
                                p,
                                col_w,
                                "More",
                                ui::widgets::Icon::More,
                                more_active,
                                !self.dictionary.suggestions.is_empty(),
                            );
                            if more_resp.clicked() {
                                self.compact_more_open = !self.compact_more_open;
                            }
                        });
                    });

                if self.compact_more_open {
                    let screen = ctx.screen_rect();
                    let sheet_w = (screen.width() - 20.0).clamp(240.0, 460.0);
                    let open_tasks = self.open_tasks_count();
                    egui::Area::new(egui::Id::new("compact-more-sheet"))
                        .order(egui::Order::Foreground)
                        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -64.0))
                        .constrain(true)
                        .show(ctx, |ui| {
                            Frame::default()
                                .fill(p.surface)
                                .stroke(Stroke::new(1.2_f32, p.accent.gamma_multiply(0.75)))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::symmetric(12, 10))
                                .shadow(egui::epaint::Shadow {
                                    offset: [0, -4],
                                    blur: 16,
                                    spread: 0,
                                    color: Color32::from_black_alpha(if p.dark { 130 } else { 42 }),
                                })
                                .show(ui, |ui| {
                                    ui.set_width(sheet_w - 24.0);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new("More destinations")
                                                .size(12.5)
                                                .strong()
                                                .color(p.muted),
                                        );
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            let (xr, xresp) =
                                                ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                                            ui::widgets::draw_close_x(
                                                ui.painter(),
                                                xr,
                                                if xresp.hovered() { p.fg } else { p.muted },
                                            );
                                            if xresp
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .clicked()
                                            {
                                                self.compact_more_open = false;
                                            }
                                        });
                                    });
                                    ui.add_space(6.0);
                                    ui.spacing_mut().item_spacing.y = 4.0;
                                    for pg in Page::COMPACT_MORE {
                                        let active = self.page == pg;
                                        let (r, resp) = ui.allocate_exact_size(
                                            vec2(ui.available_width(), 34.0),
                                            Sense::click(),
                                        );
                                        let fill = if active {
                                            p.sidebar_active_fill()
                                        } else if resp.hovered() {
                                            p.surface2
                                        } else {
                                            Color32::TRANSPARENT
                                        };
                                        if fill != Color32::TRANSPARENT {
                                            ui.painter().rect_filled(r, CornerRadius::same(8), fill);
                                        }
                                        let icon_r = egui::Rect::from_center_size(
                                            pos2(r.left() + 16.0, r.center().y),
                                            vec2(15.0, 15.0),
                                        );
                                        ui::widgets::draw_icon(
                                            ui.painter(),
                                            icon_r,
                                            ui::widgets::page_icon(pg),
                                            if active { p.accent } else { p.muted },
                                        );
                                        ui.painter().text(
                                            pos2(r.left() + 34.0, r.center().y),
                                            Align2::LEFT_CENTER,
                                            pg.label(),
                                            FontId::proportional(13.5),
                                            if active || resp.hovered() { p.fg } else { p.muted },
                                        );
                                        if pg == Page::Tasks && open_tasks > 0 {
                                            ui.painter().text(
                                                pos2(r.right() - 10.0, r.center().y),
                                                Align2::RIGHT_CENTER,
                                                open_tasks.to_string(),
                                                FontId::proportional(11.5),
                                                p.accent,
                                            );
                                        } else if pg == Page::Dictionary
                                            && !self.dictionary.suggestions.is_empty()
                                        {
                                            ui.painter().circle_filled(
                                                pos2(r.right() - 12.0, r.center().y),
                                                3.5,
                                                p.amber,
                                            );
                                        }
                                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                            self.compact_more_open = false;
                                            actions.push(UiAction::GoPage(pg));
                                        }
                                    }
                                });
                        });
                }

                self.render_central(ctx, p, 480.0, Margin::symmetric(14, 14), &mut actions);
            }
        }
        if self.tour_registry.take_just_revealed()
            && !self.lantern_animation
            && self.tour_state.active
        {
            ctx.request_repaint();
        }
        actions
    }

    fn ensure_view_caches(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.focused);
        if focused && !self.was_window_focused {
            self.refresh_api_keys();
        }
        self.was_window_focused = focused;

        let _ = self.vocab_suggestions_cached();
        let _ = self.history_stats_cached();
        let _ = self.model_status_cached();
        self.refresh_insights_cache();
        self.local_llm_status = local_llm::supervisor().status();
        self.settings_ui.zonos_supervisor_status = zonos::supervisor().status();
        self.vibe_stats = self.core.vibe_index_stats();
        if self.settings.effective_toolbox() {
            let tb_stats = self.core.toolbox_stats();
            self.settings_ui.toolbox_stats = tb_stats.clone();
            self.lab_ui.toolbox_error = tb_stats.error.clone();
            self.lab_ui.toolbox_summary = if tb_stats.error.is_none() && tb_stats.chars_count > 0 {
                Some(if tb_stats.commands_count > 0 {
                    format!("{} cmds", tb_stats.commands_count)
                } else {
                    "Loaded".to_owned()
                })
            } else {
                None
            };
        } else {
            self.settings_ui.toolbox_stats = crate::toolbox::ToolboxStats::default();
            self.lab_ui.toolbox_summary = None;
            self.lab_ui.toolbox_error = None;
        }
        self.settings_ui.diagnostics_summary = self.diagnostics_summary_cached().to_owned();
        self.refresh_diagnostics_disk_status();

        let pv = self.core.tts.preview_status();
        self.settings_ui.voice_preview_active = pv.active_key;
        self.settings_ui.voice_preview_loading = pv.loading;
        if let Some(err) = pv.error {
            self.settings_ui.voice_preview_error = Some(err);
            self.core.tts.clear_preview_error();
        }
        if self.page == Page::Settings
            && self.settings_ui.section == SettingsSection::General
            && !self.preview()
        {
            if !self.settings_ui.windows_voices_loaded {
                self.refresh_windows_voices();
            }
            if self.settings.assistant_use_zonos
                && !self.settings.assistant_zonos_url.trim().is_empty()
                && self.settings_ui.zonos_status.is_none()
                && !self.settings_ui.zonos_checking
            {
                self.refresh_zonos_status_async();
            } else if self.settings.assistant_use_elevenlabs
                && self.settings.cloud_enabled
                && self.cached_elevenlabs_key
                && !self.settings_ui.elevenlabs_voices_loaded
                && !self.settings_ui.elevenlabs_voices_loading
                && self.settings_ui.elevenlabs_voices_error.is_none()
            {
                self.refresh_elevenlabs_voices_async();
            }
        }
    }

    fn render_central(&mut self, ctx: &egui::Context, p: &Palette, max_w: f32, margin: Margin, actions: &mut Vec<UiAction>) {
        // Prepare cached snapshots for view
        self.ensure_view_caches(ctx);
        let (hotkey_display, hotkey_parts) = self.hotkey_display_parts();
        let vocab_suggestions = self.cached_vocab_suggestions.as_deref().unwrap_or(&[]);
        let history_stats = &self.cached_history_stats.as_ref().unwrap().1;
        let model_status = self.cached_model_status.as_ref().unwrap();
        let update_status = self.updater.snapshot();
        let api_keys_present = self.cached_api_keys;

        let show_update_banner = !self.preview() && self.snap.phase != Phase::Recording;
        let toast_owned = self.toast.as_ref().map(|(s, _)| s.clone());
        let time_secs = ctx.input(|i| i.time);
        let mut combined_retained: Vec<(String, String)> = self.retained.clone();
        for (_, text, msg) in &self.workspace_retained {
            combined_retained.push((text.clone(), msg.clone()));
        }

        let view = UiView {
            page: self.page,
            settings: &self.settings,
            snap: &self.snap,
            levels: &self.levels,
            history: &self.history,
            history_stats,
            favorites: &self.favorites,
            vocab_suggestions,
            models: &self.models,
            ollama_available: self.ollama_available,
            mics: &self.mics,
            model_status,
            update_status: &update_status,
            api_keys_present,
            elevenlabs_key_present: self.cached_elevenlabs_key,
            hotkey_display: &hotkey_display,
            hotkey_parts: &hotkey_parts,
            demo_recording: self.demo_recording,
            demo_score_tooltip: self.demo_score_tooltip,
            retained: &combined_retained,
            clipboard_recovery: !self.preview() && winput::clipboard_recovery_pending(),
            assistant_reply: self.assistant_reply.as_ref(),
            assistant_speaking: self.core.tts_speaking(),
            meeting_active: self.meeting_ui.active || self.meeting_ui.summarizing,
            file_import: &self.file_import,
            toast: toast_owned.as_deref(),
            time_secs,
            dictionary: &self.dictionary,
            folders: &self.folders,
            scratchpad: &self.scratchpad,
            tasks_store: &self.tasks_store,
            unified_tasks: &self.unified_tasks,
            transforms: &self.transforms,
            transform_run: &self.transform_run,
            style_profile: &self.style_profile,
            insights_report: &self.insights_report,
            voice_profile: &self.voice_profile,
            voice_profile_cache: &self.voice_profile_cache,
            meeting_templates: &self.meeting_templates,
            meeting_skills: &self.meeting_skills,
            meeting_qa: &self.meeting_qa,
            local_llm_status: &self.local_llm_status,
            installed_local_llm_ids: &self.installed_local_llm_ids,
            vibe_stats: &self.vibe_stats,
            active_call: self.call_banner.detected.as_ref(),
            tour_registry: &self.tour_registry,
            checklist: &self.checklist,
            mic_quiz: &self.mic_quiz,
            stacked_in_flight: self.core.stacked_in_flight(),
            deeplink_os_registered: self.deeplink_os_registered,
        };

        let lab_content_w = if self.settings.layout == LayoutId::Sidebar {
            let w = ctx.screen_rect().width();
            let rail_w = if effective_sidebar_collapsed(self.settings.sidebar_collapsed, w) {
                SIDEBAR_COLLAPSED_W
            } else {
                SIDEBAR_EXPANDED_W
            };
            (w - rail_w - f32::from(margin.left + margin.right) - 14.0).max(220.0)
        } else {
            (ctx.screen_rect().width() - f32::from(margin.left + margin.right) - 14.0).max(220.0)
        };
        let pin_lab_footer = self.page == Page::Lab
            && ui::dictate_lab::use_pinned_lab_footer(self.settings.layout, lab_content_w);
        if pin_lab_footer {
            let footer_h =
                ui::dictate_lab::compact_footer_min_height(&self.lab_ui, &view);
            let footer_margin = Margin {
                left: margin.left,
                right: margin.right,
                top: 10,
                bottom: 12,
            };
            egui::TopBottomPanel::bottom("lab-compact-footer")
                .resizable(false)
                .min_height(footer_h)
                .show_separator_line(false)
                .frame(Frame::default().fill(p.nav).inner_margin(footer_margin))
                .show(ctx, |ui| {
                    let rect = ui.max_rect();
                    ui.painter().line_segment(
                        [
                            pos2(rect.left() - footer_margin.left as f32, rect.top() - 10.0),
                            pos2(rect.right() + footer_margin.right as f32, rect.top() - 10.0),
                        ],
                        Stroke::new(1.0_f32, p.line_soft()),
                    );
                    let inner_avail = ui.available_width().max(220.0);
                    let w = inner_avail.min(max_w);
                    let pad = ((inner_avail - w) * 0.5).max(0.0);
                    ui.horizontal(|ui| {
                        if pad > 0.0 {
                            ui.add_space(pad);
                        }
                        ui.allocate_ui_with_layout(
                            vec2(w, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(w);
                                ui.set_max_width(w);
                                ui::dictate_lab::render_lab_compact_footer(
                                    ui,
                                    p,
                                    &view,
                                    &mut self.lab_ui,
                                    actions,
                                );
                            },
                        );
                    });
                });
        }

        egui::CentralPanel::default()
            .frame(Frame::default().fill(p.bg).inner_margin(margin))
            .show(ctx, |ui| {
                let r = ui.max_rect();
                let grid_rect = egui::Rect::from_min_max(
                    pos2(r.left() - f32::from(margin.left), r.top() - f32::from(margin.top)),
                    pos2(r.right() + f32::from(margin.right), r.bottom() + f32::from(margin.bottom)),
                );
                ui::widgets::paint_canvas_grid(
                    &ui.painter().with_clip_rect(grid_rect),
                    grid_rect,
                    p,
                );
                let mut scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
                if self.page.is_writing_tool() {
                    let inner_avail = (ui.available_width() - 14.0).max(220.0);
                    let width = inner_avail.min(max_w);
                    let pad = (inner_avail - width) * 0.5;
                    ui.horizontal(|ui| {
                        if pad > 0.0 {
                            ui.add_space(pad);
                        }
                        ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
                            ui.set_width(width);
                            ui.set_max_width(width);
                            let compact_writing =
                                self.settings.layout == LayoutId::Compact || width < 460.0;
                            let tab_items = [
                                (ui::widgets::Icon::Edit, "Rewrite text", "Rewrite text (Ctrl+7)"),
                                (ui::widgets::Icon::Lab, "Prompt Lab", "Prompt Lab (Ctrl+2)"),
                            ];
                            let selected_tab = usize::from(self.page == Page::Lab);
                            let (clicked_tab, tabs_resp) = if !compact_writing {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 12.0;
                                    ui::widgets::page_title(ui, p, "Writing");
                                    ui::widgets::icon_tab_switch(
                                        ui,
                                        p,
                                        "writing_mode_tabs",
                                        &tab_items,
                                        selected_tab,
                                        false,
                                    )
                                })
                                .inner
                            } else {
                                ui::widgets::page_title(ui, p, "Writing");
                                ui.add_space(6.0);
                                ui::widgets::icon_tab_switch(
                                    ui,
                                    p,
                                    "writing_mode_tabs",
                                    &tab_items,
                                    selected_tab,
                                    true,
                                )
                            };
                            self.tour_registry.track("writing.tabs", &tabs_resp);
                            if let Some(idx) = clicked_tab {
                                actions.push(UiAction::GoPage(if idx == 1 {
                                    Page::Lab
                                } else {
                                    Page::Transforms
                                }));
                            }
                            ui.add_space(6.0);
                            if self.page == Page::Transforms {
                                let ai_label = ui::personalize::rewrite_model_label(
                                    view.settings,
                                    view.local_llm_status,
                                    view.installed_local_llm_ids,
                                    view.ollama_available.then_some(view.models),
                                );
                                let (cmd_label, cmd_tint) = view
                                    .settings
                                    .command_hotkey
                                    .map_or_else(
                                        || ("Command Mode: Off · Set key".to_owned(), Some(p.amber)),
                                        |hk| (format!("Command Mode · {}", hk.label()), Some(p.accent)),
                                    );
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                                    let ai_btn = ui::widgets::clickable_dropdown_chip(
                                        ui,
                                        p,
                                        ui::widgets::Icon::Sparkle,
                                        &ai_label,
                                        width,
                                    )
                                    .on_hover_text(format!(
                                        "{ai_label}\nClick to open Voice & AI settings"
                                    ));
                                    if ai_btn.clicked() {
                                        actions.push(UiAction::GoSettingsSection(
                                            SettingsSection::VoiceAi,
                                        ));
                                    }
                                    let cmd_chip = ui::widgets::clickable_badge(
                                        ui, p, &cmd_label, cmd_tint,
                                    )
                                    .on_hover_text(
                                        "Edit highlighted text in any app with your voice. Click to set or change the hotkey.",
                                    );
                                    cmd_chip.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::WidgetType::Button,
                                            true,
                                            &cmd_label,
                                        )
                                    });
                                    if cmd_chip.clicked() {
                                        actions.push(UiAction::GoSettingsSection(
                                            SettingsSection::General,
                                        ));
                                    }
                                });
                                self.transforms_ui.editor.render_controls(
                                    ui,
                                    p,
                                    &view,
                                    &mut self.transforms_ui.input_text,
                                    actions,
                                );
                            }
                        });
                    });
                    ui.add_space(8.0);
                    scroll = scroll.id_salt(self.page.label());
                }
                scroll.show(ui, |ui| {
                    // Reserve a clean 14px right gutter so the vertical scrollbar never overlaps cards
                    let inner_avail = (ui.available_width() - 14.0).max(220.0);
                    let w = inner_avail.min(max_w);
                    let pad = ((inner_avail - w) * 0.5).max(0.0);
                    ui.horizontal(|ui| {
                        if pad > 0.0 {
                            ui.add_space(pad);
                        }
                        ui.allocate_ui_with_layout(vec2(w, 0.0), Layout::top_down(Align::Min), |ui| {
                            ui.set_width(w);
                            ui.set_max_width(w);
                            if show_update_banner {
                                render_update_banner(ui, p, &update_status, actions);
                                if let Some(crash) = self.pending_crash.as_ref() {
                                    render_crash_recovery_banner(ui, p, crash, actions);
                                }
                            }
                            if !self.storage_warnings.is_empty() {
                                render_storage_warning_banners(ui, p, &self.storage_warnings, actions);
                            }
                            if !self.settings.dictation_only && self.page != Page::Dictate {
                                if let Some(call) = self.call_banner.detected.as_ref() {
                                    ui::dictate_lab::render_active_call_banner(ui, p, call, actions);
                                }
                            }
                            match self.page {
                                Page::Dictate => ui::dictate_lab::render_dictate(
                                    ui,
                                    p,
                                    &view,
                                    &mut self.dictate_ui,
                                    &mut self.show_how,
                                    &mut self.recent_open,
                                    actions,
                                ),
                                Page::Lab => ui::dictate_lab::render_lab_with_footer_mode(
                                    ui,
                                    p,
                                    &view,
                                    &mut self.lab_ui,
                                    pin_lab_footer,
                                    actions,
                                ),
                                Page::Meetings => ui::meetings_history::render_meetings(
                                    ui, p, &view, &mut self.meeting_ui, actions,
                                ),
                                Page::Scratchpad => ui::scratchpad_tasks::render_scratchpad(
                                    ui,
                                    p,
                                    &view,
                                    &mut self.scratchpad_ui,
                                    actions,
                                ),
                                Page::Tasks => ui::scratchpad_tasks::render_tasks(
                                    ui,
                                    p,
                                    &view,
                                    &mut self.tasks_ui,
                                    actions,
                                ),
                                Page::Insights => ui::insights_view::render_insights(
                                    ui,
                                    p,
                                    &view,
                                    &mut self.insights_ui,
                                    &mut self.history_ui,
                                    actions,
                                ),
                                Page::Transforms => ui::personalize::render_transforms(
                                    ui,
                                    p,
                                    &view,
                                    &mut self.transforms_ui,
                                    actions,
                                ),
                                Page::Dictionary => ui::personalize::render_dictionary_and_snippets(
                                    ui,
                                    p,
                                    &view,
                                    &mut self.dictionary_ui,
                                    actions,
                                ),
                                Page::Settings | Page::Style => ui::settings::render_settings(
                                    ui, p, &view, &mut self.settings_ui, actions,
                                ),
                                Page::Help => ui::help::render_help(
                                    ui,
                                    p,
                                    &view,
                                    &mut self.help_ui,
                                    actions,
                                ),
                            }
                        });
                    });
                });
            });

        // Always call render_hotkey_modal so closing restores focus to hotkey_modal_opener_id.
        ui::settings::render_hotkey_modal(ctx, p, &mut self.hotkey_modal, actions);

        if self.mic_quiz.open {
            ui::dictate_lab::render_mic_quiz_modal(ctx, p, &view, actions);
        }

        if self.tour_state.active {
            let can_load_lab_sample = !self.settings.dictation_only
                && self.lab_ui.draft.trim().is_empty()
                && !self.workspace.is_read_only();
            ui::tour_overlay::render_tour_overlay(
                ctx,
                p,
                &self.tour_state,
                &self.tour_registry,
                self.lantern_animation,
                can_load_lab_sample,
                actions,
            );
        }

        self.render_mode_picker_modal(ctx, p);
        self.render_whats_new_modal(ctx, p, actions);

        // Toast pill at bottom-right
        if let Some(msg) = toast_owned.as_deref() {
            let max_w = (ctx.screen_rect().width() - 36.0).clamp(180.0, 420.0);
            egui::Area::new(egui::Id::new("draftr-toast"))
                .order(egui::Order::Foreground)
                .anchor(Align2::RIGHT_BOTTOM, vec2(-18.0, -16.0))
                .constrain(true)
                .show(ctx, |ui| {
                    Frame::default()
                        .fill(p.surface2)
                        .stroke(Stroke::new(1.0_f32, p.accent))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(14, 9))
                        .show(ui, |ui| {
                            let text_w = ui.fonts(|f| {
                                f.layout_no_wrap(
                                    msg.to_owned(),
                                    FontId::proportional(13.0),
                                    p.fg,
                                )
                                .size()
                                .x
                            });
                            let box_w = (text_w + 2.0).min(max_w - 28.0);
                            ui.set_width(box_w);
                            ui.add(
                                egui::Label::new(RichText::new(msg).size(13.0).color(p.fg)).wrap(),
                            );
                        });
                });
        }
    }

    fn is_lab_draft_dictation_target(&self) -> bool {
        !self.settings.dictation_only
            && self.page == Page::Lab
            && self.focused_draftr_field == FocusedDraftrField::None
            && self.lab_ui.floating_annotation.is_none()
            && !self.lab_ui.show_models_popover
            && !self.lab_ui.show_project_popover
            && !self.lab_ui.save_fav_open
    }

    fn update_focused_draftr_field(&mut self, ctx: &egui::Context) {
        if self.snap.phase != Phase::Idle {
            return;
        }
        if self.palette_open
            || self.hotkey_modal.open
            || !ctx.input(|i| i.focused)
        {
            self.focused_draftr_field = FocusedDraftrField::None;
            self.core.set_in_app_dictation_target(false);
            return;
        }
        let focused = ctx.memory(|m| m.focused());
        let Some(fid) = focused else {
            self.focused_draftr_field = FocusedDraftrField::None;
            let kind = if self.page == Page::Dictate {
                crate::engine::InAppDictationKind::HomeSandbox
            } else if (self.page == Page::Scratchpad && self.scratchpad_ui.selected_note_id.is_some())
                || (self.page == Page::Lab && self.lab_ui.floating_annotation.is_some())
                || self.is_lab_draft_dictation_target()
            {
                crate::engine::InAppDictationKind::OtherInApp
            } else {
                crate::engine::InAppDictationKind::None
            };
            self.core.set_in_app_dictation_kind(kind);
            return;
        };
        let next = if fid == egui::Id::new(ui::dictate_lab::DICTATE_SANDBOX_ID) {
            FocusedDraftrField::DictateSandbox
        } else if fid == egui::Id::new(ui::dictate_lab::LAB_DRAFT_ID) {
            FocusedDraftrField::LabDraft
        } else if fid == egui::Id::new(ui::dictate_lab::LAB_ANNOTATION_DRAFT_ID) {
            FocusedDraftrField::LabAnnotationNote
        } else if fid == egui::Id::new(ui::dictate_lab::LAB_FLOATING_ANNOTATION_ID) {
            FocusedDraftrField::LabFloatingAnnotation
        } else if fid == egui::Id::new(ui::SCRATCHPAD_BODY_ID) {
            FocusedDraftrField::ScratchpadEditor
        } else if self.page == Page::Transforms && fid == egui::Id::new(ui::TRANSFORMS_INPUT_ID) {
            FocusedDraftrField::TransformDraft(self.transforms_ui.editor.draft_id())
        } else if self.page == Page::Transforms && fid == egui::Id::new(ui::transform_editor::INSTRUCTION) {
            self.transforms_ui.editor.instruction_id()
                .map_or(FocusedDraftrField::None, FocusedDraftrField::TransformInstruction)
        } else if self.page == Page::Transforms
            && self.transforms_ui.editor.manage_recipes
            && self.transforms_ui.recipe_form_open()
            && fid == egui::Id::new(ui::transform_editor::RECIPE_PROMPT)
        {
            FocusedDraftrField::TransformRecipePrompt(self.transforms_ui.recipe_form_version)
        } else if fid == egui::Id::new(ui::meetings_history::HISTORY_SEARCH_ID) {
            FocusedDraftrField::HistorySearch
        } else if fid == egui::Id::new(ui::meetings_history::MEETINGS_SEARCH_ID) {
            FocusedDraftrField::MeetingsSearch
        } else {
            FocusedDraftrField::None
        };
        self.focused_draftr_field = next;
        let kind = if next == FocusedDraftrField::DictateSandbox
            || (next == FocusedDraftrField::None && self.page == Page::Dictate)
        {
            crate::engine::InAppDictationKind::HomeSandbox
        } else if next != FocusedDraftrField::None
            || (self.page == Page::Scratchpad && self.scratchpad_ui.selected_note_id.is_some())
            || (self.page == Page::Lab && self.lab_ui.floating_annotation.is_some())
            || (self.is_lab_draft_dictation_target() && !ctx.wants_keyboard_input())
        {
            crate::engine::InAppDictationKind::OtherInApp
        } else {
            crate::engine::InAppDictationKind::None
        };
        self.core.set_in_app_dictation_kind(kind);
    }

    fn route_focused_in_app_dictation(&mut self, text: &str) -> bool {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return false;
        }
        match self.focused_draftr_field {
            FocusedDraftrField::TransformDraft(id) => {
                if self.page == Page::Transforms && self.transforms_ui.editor.draft_id() == id {
                    append_block_text(&mut self.transforms_ui.input_text, trimmed);
                } else {
                    self.retained.push((trimmed.to_owned(), "Transforms closed before dictation finished.".into()));
                }
                return true;
            }
            FocusedDraftrField::TransformInstruction(id) => {
                if self.page == Page::Transforms && self.transforms_ui.editor.instruction_id() == Some(id) {
                    append_inline_text(&mut self.transforms_ui.editor.instruction_text, trimmed);
                } else {
                    self.retained.push((trimmed.to_owned(), "The edit instruction closed before dictation finished.".into()));
                }
                return true;
            }
            FocusedDraftrField::TransformRecipePrompt(version) => {
                if self.page == Page::Transforms
                    && self.transforms_ui.editor.manage_recipes
                    && self.transforms_ui.recipe_form_open()
                    && self.transforms_ui.recipe_form_version == version
                {
                    append_block_text(&mut self.transforms_ui.custom_prompt, trimmed);
                } else {
                    self.retained.push((trimmed.to_owned(), "The recipe prompt closed before dictation finished.".into()));
                }
                return true;
            }
            FocusedDraftrField::LabFloatingAnnotation => {
                if let Some(ref mut floating) = self.lab_ui.floating_annotation {
                    append_inline_text(&mut floating.note, trimmed);
                } else {
                    self.retained.push((
                        trimmed.to_owned(),
                        "The annotation box closed before dictation finished. Copy your note here.".into(),
                    ));
                }
                return true;
            }
            FocusedDraftrField::LabAnnotationNote => {
                append_inline_text(&mut self.lab_ui.annotation_draft, trimmed);
                return true;
            }
            FocusedDraftrField::DictateSandbox => {
                self.dictate_ui.active_drawer = crate::ui::HomeDrawer::VoiceTest;
                append_block_text(&mut self.dictate_ui.sandbox_text, trimmed);
                return true;
            }
            FocusedDraftrField::ScratchpadEditor => {
                let now_unix = storage::now_unix();
                let note_id = if let Some(id) = self.scratchpad_ui.selected_note_id {
                    id
                } else {
                    let created = self.scratchpad.create_note(
                        "",
                        "",
                        self.scratchpad_ui.selected_folder_id.clone(),
                        "voice",
                        now_unix,
                    );
                    let id = created.id;
                    self.scratchpad_ui.selected_note_id = Some(id);
                    id
                };
                append_block_text(&mut self.scratchpad_ui.editor_body, trimmed);
                let title = self.scratchpad_ui.editor_title.clone();
                let body = self.scratchpad_ui.editor_body.clone();
                let _ = self.scratchpad.update_note(note_id, &title, &body, None, now_unix);
                if !self.preview() {
                    let _ = scratchpad::save_scratchpad(&self.scratchpad);
                }
                self.scratchpad_ui.dirty = false;
                self.refresh_unified_tasks();
                return true;
            }
            FocusedDraftrField::HistorySearch => {
                append_inline_text(&mut self.history_ui.filter, trimmed);
                return true;
            }
            FocusedDraftrField::MeetingsSearch => {
                append_inline_text(&mut self.meeting_ui.filter, trimmed);
                return true;
            }
            FocusedDraftrField::LabDraft => return false,
            FocusedDraftrField::None => {
                if self.page == Page::Dictate {
                    self.dictate_ui.active_drawer = crate::ui::HomeDrawer::VoiceTest;
                    append_block_text(&mut self.dictate_ui.sandbox_text, trimmed);
                    return true;
                }
                if self.page == Page::Scratchpad {
                    if let Some(note_id) = self.scratchpad_ui.selected_note_id {
                        append_block_text(&mut self.scratchpad_ui.editor_body, trimmed);
                        let now_unix = storage::now_unix();
                        let title = self.scratchpad_ui.editor_title.clone();
                        let body = self.scratchpad_ui.editor_body.clone();
                        let _ = self
                            .scratchpad
                            .update_note(note_id, &title, &body, None, now_unix);
                        if !self.preview() {
                            let _ = scratchpad::save_scratchpad(&self.scratchpad);
                        }
                        self.refresh_unified_tasks();
                        return true;
                    }
                }
                if self.page == Page::Lab {
                    if let Some(ref mut floating) = self.lab_ui.floating_annotation {
                        append_inline_text(&mut floating.note, trimmed);
                        return true;
                    }
                }
            }
        }
        false
    }

    fn build_palette_commands(&self) -> Vec<(&'static str, String, PCmd)> {
        let dict_only = self.settings.dictation_only;
        let mut cmds: Vec<(&'static str, String, PCmd)> = vec![
            ("Go", "Home (Dictate)".into(), PCmd::Go(Page::Dictate)),
        ];
        if !dict_only {
            cmds.push(("Go", "Prompt Lab".into(), PCmd::Go(Page::Lab)));
            cmds.push(("Go", "Meetings".into(), PCmd::Go(Page::Meetings)));
            cmds.push(("Go", "Scratchpad".into(), PCmd::Go(Page::Scratchpad)));
            cmds.push(("Go", "Tasks".into(), PCmd::Go(Page::Tasks)));
            cmds.push(("Go", "Insights".into(), PCmd::Go(Page::Insights)));
            cmds.push(("Go", "History (Insights)".into(), PCmd::GoInsightsTab(InsightsTab::History)));
            cmds.push(("Go", "Voice Profile (Insights)".into(), PCmd::GoInsightsTab(InsightsTab::VoiceProfile)));
            cmds.push(("Go", "Rewrite text (Transforms)".into(), PCmd::Go(Page::Transforms)));
        }
        cmds.push(("Go", "Dictionary & Snippets".into(), PCmd::Go(Page::Dictionary)));
        cmds.push(("Go", "Voice Snippets (Dictionary)".into(), PCmd::GoDictionaryTab(ui::DictionaryTab::Snippets)));
        if !dict_only {
            cmds.push(("Go", "Writing preferences (samples, formatting, cleanup)".into(), PCmd::Go(Page::Style)));
        }
        cmds.push(("Go", "Settings".into(), PCmd::Go(Page::Settings)));
        if !dict_only {
            cmds.push(("Go", "Help & Tour".into(), PCmd::Go(Page::Help)));
        }

        cmds.push((
            "Action",
            if dict_only {
                "Switch to Full Workspace".into()
            } else {
                "Switch to Dictation Only mode".into()
            },
            PCmd::ToggleDictationOnly,
        ));
        if !dict_only {
            cmds.push(("Action", "Start Guided Tour".into(), PCmd::StartTour));
        }
        cmds.push(("Action", "Open Mic / Quiet-Room Quiz".into(), PCmd::OpenMicQuiz));
        cmds.push(("Action", "Transcribe audio file…".into(), PCmd::OpenAudioFile));
        if !dict_only {
            cmds.push(("Action", "Toggle Sidebar Collapse (Ctrl+B)".into(), PCmd::ToggleSidebar));
        }
        cmds.push(("Action", "Unload local AI (free VRAM)".into(), PCmd::UnloadLocalAi));
        cmds.push(("Action", "Toggle Hide from screen share".into(), PCmd::ToggleExcludeFromCapture));
        if !dict_only {
            cmds.push(("Action", "New Prompt Lab draft".into(), PCmd::NewLabDraft));
            cmds.push((
                "Action",
                "Attach project folder in Prompt Lab".into(),
                PCmd::AttachLabProject,
            ));
            if self.lab_ui.project_folder.is_some() {
                cmds.push((
                    "Action",
                    "Detach project folder in Prompt Lab".into(),
                    PCmd::DetachLabProject,
                ));
            }
            cmds.push((
                "Action",
                if self.meeting_ui.active {
                    "Stop & summarize meeting".into()
                } else {
                    "Start meeting notes".into()
                },
                PCmd::ToggleMeeting,
            ));
        }
        cmds.push(("Action", "Start dictation".into(), PCmd::Start));
        if !dict_only {
            cmds.push(("Action", "Ask Screen Assistant".into(), PCmd::StartAssistant));
        }
        cmds.push(("Action", "Finish recording".into(), PCmd::Finish));
        cmds.push(("Action", "Cancel recording".into(), PCmd::Cancel));
        if !dict_only {
            cmds.push(("Action", "Paste draft into last app".into(), PCmd::PasteDraft));
        }
        cmds.push(("Action", "Toggle AI formatting".into(), PCmd::ToggleCleanup));
        cmds.push(("Action", "Toggle Quiet / whisper mode".into(), PCmd::ToggleQuietMode));
        if !dict_only {
            cmds.push(("Action", "Switch dictation destination".into(), PCmd::ToggleDestination));
        }
        cmds.push(("Action", "Reload speech engine".into(), PCmd::ReloadEngine));
        cmds.push(("Action", "Check for updates".into(), PCmd::CheckUpdates));
        cmds.push(("Action", "What's new in Draftr".into(), PCmd::OpenWhatsNew));
        cmds.push(("Action", "Report a bug".into(), PCmd::ReportBug));
        cmds.push(("Action", "Share feedback".into(), PCmd::ShareFeedback));
        if !dict_only && self.core.tts_speaking() {
            cmds.push((
                "Action",
                "Stop Screen Assistant speech".into(),
                PCmd::StopAssistantSpeech,
            ));
        }
        for &sec in SettingsSection::visible_for(dict_only) {
            cmds.push((
                "Settings",
                format!("Settings · {}", sec.label()),
                PCmd::SettingsSection(sec),
            ));
        }
        if !dict_only {
            for (idx, fav) in self.favorites.iter().enumerate() {
                cmds.push(("Favorite", fav.name.clone(), PCmd::LoadFavorite(idx)));
            }
            for note in &self.meeting_ui.notes {
                let title = if note.title.trim().is_empty() {
                    "Untitled meeting"
                } else {
                    note.title.trim()
                };
                cmds.push((
                    "Meeting",
                    format!("{title} — {}", palette_clip(&note.summary, 48)),
                    PCmd::JumpMeeting(note.id),
                ));
            }
        }
        for entry in self.history.iter().rev().take(40) {
            let app = entry.app_name.trim();
            let prefix = if app.is_empty() {
                String::new()
            } else {
                format!("{app}: ")
            };
            let text = entry.text();
            if !text.trim().is_empty() {
                cmds.push((
                    "History",
                    format!("{prefix}{}", palette_clip(text, 56)),
                    PCmd::CopyHistory(text.to_owned()),
                ));
            }
        }
        for t in ThemeId::ALL {
            cmds.push(("Theme", t.label().into(), PCmd::Theme(t)));
        }
        if !dict_only {
            for l in LayoutId::ALL {
                cmds.push(("Layout", l.label().into(), PCmd::Layout(l)));
            }
        }
        cmds
    }

    fn command_palette(&mut self, ctx: &egui::Context, p: &Palette) {
        if self.palette_query != self.palette_last_query {
            self.palette_last_query = self.palette_query.clone();
            self.palette_selected = 0;
        }
        let cmds = self.build_palette_commands();

        let tokens = ui::query_tokens(&self.palette_query);
        let filtered: Vec<_> = cmds
            .into_iter()
            .filter(|(k, name, _)| {
                if tokens.is_empty() {
                    return true;
                }
                let hay = format!("{} {}", k.to_lowercase(), name.to_lowercase());
                tokens.iter().all(|tok| hay.contains(tok))
            })
            .take(16)
            .collect();

        if filtered.is_empty() {
            self.palette_selected = 0;
        } else if self.palette_selected >= filtered.len() {
            self.palette_selected = filtered.len() - 1;
        }

        let (down_pressed, up_pressed, enter_pressed) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::Enter),
            )
        });
        if !filtered.is_empty() {
            if down_pressed {
                self.palette_selected = (self.palette_selected + 1) % filtered.len();
            }
            if up_pressed {
                self.palette_selected = if self.palette_selected == 0 {
                    filtered.len() - 1
                } else {
                    self.palette_selected - 1
                };
            }
        }

        let mut picked: Option<PCmd> = None;
        let palette_w = (ctx.screen_rect().width() - 36.0).clamp(260.0, 480.0);
        let pointer_moved = ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO);
        egui::Window::new("Command Palette")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, vec2(0.0, 72.0))
            .default_width(palette_w)
            .min_width(palette_w)
            .max_width(palette_w)
            .frame(
                Frame::default()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.2_f32, p.accent))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(12)),
            )
            .show(ctx, |ui| {
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.palette_query)
                        .desired_width(f32::INFINITY)
                        .hint_text("Jump to anything: pages, history, meetings, favorites, settings…"),
                );
                edit.request_focus();
                if enter_pressed {
                    if let Some((_, _, c)) = filtered.get(self.palette_selected) {
                        picked = Some(c.clone());
                    }
                }
                ui.add_space(6.0);
                if filtered.is_empty() {
                    ui.label(RichText::new("No matching commands or items").size(12.5).color(p.muted));
                } else {
                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        for (row_idx, (kind, label, cmd)) in filtered.iter().enumerate() {
                            let selected = row_idx == self.palette_selected;
                            let fill = if selected {
                                blend(p.surface, p.accent, 0.16)
                            } else {
                                Color32::TRANSPARENT
                            };
                            let stroke = if selected {
                                Stroke::new(1.0_f32, p.accent.gamma_multiply(0.55))
                            } else {
                                Stroke::NONE
                            };
                            ui.push_id(row_idx, |ui| {
                                let resp = ui.add(
                                    egui::Button::new(
                                        RichText::new(format!("{kind:<8}  {label}"))
                                            .size(13.0)
                                            .color(p.fg),
                                    )
                                    .fill(fill)
                                    .stroke(stroke)
                                    .corner_radius(CornerRadius::same(7))
                                    .min_size(vec2(ui.available_width(), 28.0)),
                                );
                                if selected && (down_pressed || up_pressed) {
                                    resp.scroll_to_me(Some(Align::Center));
                                }
                                if pointer_moved && resp.hovered() {
                                    self.palette_selected = row_idx;
                                }
                                if resp.clicked() {
                                    picked = Some(cmd.clone());
                                }
                            });
                        }
                    });
                }
            });

        if let Some(cmd) = picked {
            self.palette_open = false;
            self.run_palette_cmd(ctx, cmd);
        }
    }

    fn run_palette_cmd(&mut self, ctx: &egui::Context, cmd: PCmd) {
            match cmd {
                PCmd::Go(pg) => self.switch_page(pg),
                PCmd::GoInsightsTab(tab) => {
                    self.handle_actions(ctx, vec![UiAction::GoInsightsTab(tab)]);
                }
                PCmd::GoDictionaryTab(tab) => {
                    self.handle_actions(ctx, vec![UiAction::GoDictionaryTab(tab)]);
                }
                PCmd::SettingsSection(sec) => {
                    self.handle_actions(ctx, vec![UiAction::OpenSettingsSection(sec)]);
                }
                PCmd::Theme(t) => self.settings.theme = t,
                PCmd::Layout(l) => self.settings.layout = l,
                PCmd::ToggleSidebar => self.toggle_sidebar(ctx),
                PCmd::ToggleCleanup => self.settings.cleanup = !self.settings.cleanup,
                PCmd::ToggleQuietMode => self.settings.quiet_mode = !self.settings.quiet_mode,
                PCmd::ToggleDictationOnly => self.set_dictation_only(!self.settings.dictation_only),
                PCmd::ToggleDestination => {
                    self.settings.destination = match self.settings.destination {
                        Destination::LastApp => Destination::Workspace,
                        Destination::Workspace => Destination::LastApp,
                    };
                }
                PCmd::ToggleExcludeFromCapture => {
                    let next = !self.settings.exclude_from_capture;
                    self.handle_actions(ctx, vec![UiAction::SetExcludeFromCapture(next)]);
                }
                PCmd::UnloadLocalAi => {
                    self.handle_actions(ctx, vec![UiAction::UnloadLocalAiNow]);
                }
                PCmd::StartTour => {
                    self.handle_actions(ctx, vec![UiAction::TourStart]);
                }
                PCmd::OpenMicQuiz => {
                    self.handle_actions(ctx, vec![UiAction::MicQuizOpen]);
                }
                PCmd::OpenAudioFile => {
                    self.handle_actions(ctx, vec![UiAction::OpenAudioFilePicker]);
                }
                PCmd::Start => self.core.send(Cmd::Start { target: winput::capture_target(), hands_free: true }),
                PCmd::StartAssistant => self.core.send(Cmd::StartAssistant { target: winput::capture_target(), hands_free: true }),
                PCmd::StopAssistantSpeech => self.core.stop_tts(),
                PCmd::Finish => self.core.send(Cmd::Finish),
                PCmd::Cancel => self.core.send(Cmd::Cancel),
                PCmd::PasteDraft => self.paste_draft(ctx),
                PCmd::NewLabDraft => {
                    self.switch_page(Page::Lab);
                    self.handle_actions(ctx, vec![UiAction::LabNewDraft]);
                }
                PCmd::AttachLabProject => {
                    self.switch_page(Page::Lab);
                    self.lab_ui.show_models_popover = false;
                    self.lab_ui.show_project_popover = true;
                }
                PCmd::DetachLabProject => {
                    self.switch_page(Page::Lab);
                    self.handle_actions(ctx, vec![UiAction::LabSetProjectFolder(None)]);
                }
                PCmd::ToggleMeeting => {
                    let act = if self.meeting_ui.active {
                        UiAction::MeetingStopAndSummarize
                    } else {
                        UiAction::MeetingStart
                    };
                    self.handle_actions(ctx, vec![act]);
                }
                PCmd::ReloadEngine => {
                    if self.core.engine_loading() || matches!(self.snap.engine, EngineState::Loading) {
                        self.toast("The speech model is already loading.");
                    } else if self.core.phase() != Phase::Idle
                        || self.core.meeting_active()
                        || self.core.file_import_active()
                        || self.benchmarker.is_active()
                    {
                        self.toast("Finish active dictation, meeting, audio import, or benchmark before reloading the speech engine.");
                    } else {
                        self.core.send(Cmd::ReloadEngine);
                    }
                }
                PCmd::CheckUpdates => {
                    if self.preview() {
                        self.toast("Sample mode skips online update checks.");
                    } else {
                        self.switch_page(Page::Settings);
                        self.settings_ui.section = SettingsSection::System;
                        self.updater.check_async(Duration::ZERO, false);
                    }
                }
                PCmd::OpenWhatsNew => {
                    self.whats_new_slide = 0;
                    self.show_whats_new = true;
                }
                PCmd::ReportBug => {
                    self.handle_actions(ctx, vec![UiAction::OpenBugReport]);
                }
                PCmd::ShareFeedback => {
                    self.handle_actions(ctx, vec![UiAction::OpenFeatureFeedback]);
                }
                PCmd::CopyHistory(text) => {
                    self.handle_actions(ctx, vec![UiAction::CopyText(text, "Copied from History")]);
                }
                PCmd::JumpMeeting(id) => {
                    self.meeting_ui.filter.clear();
                    self.meeting_ui.expanded_transcripts.insert(id.to_string());
                    self.switch_page(Page::Meetings);
                }
                PCmd::LoadFavorite(idx) => {
                    self.switch_page(Page::Lab);
                    self.handle_actions(ctx, vec![UiAction::LabLoadFavorite(idx)]);
                }
            }
    }

    fn render_live_meeting_pill_rtl(
        &self,
        ui: &mut Ui,
        p: &Palette,
        show_prefix: bool,
        actions: &mut Vec<UiAction>,
    ) {
        let summarizing = self.meeting_ui.summarizing && !self.meeting_ui.active;
        let tone = if summarizing { p.amber } else { p.rec };
        let secs = self.meeting_ui.elapsed_secs.max(0.0).floor() as u64;
        let timer = format!("{}:{:02}", secs / 60, secs % 60);
        ui.spacing_mut().item_spacing.x = 5.0;
        if summarizing {
            let status_btn = egui::Button::new(RichText::new("Summarizing…").size(11.5).color(p.amber))
                .fill(blend(p.surface, p.amber, 0.14))
                .stroke(Stroke::new(1.0_f32, p.amber.gamma_multiply(0.55)))
                .corner_radius(CornerRadius::same(7))
                .min_size(vec2(0.0, 26.0));
            if ui
                .add(status_btn)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Open Meetings")
                .clicked()
            {
                actions.push(UiAction::GoPage(Page::Meetings));
            }
        } else {
            let stop_btn = egui::Button::new(RichText::new("Stop").size(11.5).strong().color(p.fg))
                .fill(blend(p.surface, p.rec, 0.20))
                .stroke(Stroke::new(1.0_f32, p.rec.gamma_multiply(0.65)))
                .corner_radius(CornerRadius::same(7))
                .min_size(vec2(0.0, 26.0));
            if ui
                .add(stop_btn)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Stop recording and summarize meeting")
                .clicked()
            {
                actions.push(UiAction::MeetingStopAndSummarize);
            }

            let lbl_text = if show_prefix {
                format!("Meeting {timer}")
            } else {
                timer
            };
            let time_btn = egui::Button::new(
                RichText::new(lbl_text)
                    .font(FontId::monospace(12.0))
                    .strong()
                    .color(tone),
            )
            .fill(blend(p.surface, tone, 0.10))
            .stroke(Stroke::new(1.0_f32, tone.gamma_multiply(0.45)))
            .corner_radius(CornerRadius::same(7))
            .min_size(vec2(0.0, 26.0));
            if ui
                .add(time_btn)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Open live meeting note")
                .clicked()
            {
                actions.push(UiAction::GoPage(Page::Meetings));
            }

            let (dot_rect, dot_resp) = ui.allocate_exact_size(vec2(20.0, 26.0), Sense::click());
            let t = ui.ctx().input(|i| i.time);
            let alpha = 0.55 + 0.45 * ((t * 3.6).sin() as f32 * 0.5 + 0.5);
            ui.painter()
                .circle_filled(dot_rect.center(), 4.0, tone.gamma_multiply(alpha));
            if dot_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Open live meeting note")
                .clicked()
            {
                actions.push(UiAction::GoPage(Page::Meetings));
            }
        }
    }

    fn render_live_meeting_sidebar_card(
        &self,
        ui: &mut Ui,
        p: &Palette,
        actions: &mut Vec<UiAction>,
    ) {
        let summarizing = self.meeting_ui.summarizing && !self.meeting_ui.active;
        let tone = if summarizing { p.amber } else { p.rec };
        let secs = self.meeting_ui.elapsed_secs.max(0.0).floor() as u64;
        let timer = format!("{}:{:02}", secs / 60, secs % 60);
        ui::widgets::vframe(
            ui,
            Frame::default()
                .fill(blend(p.surface, tone, 0.12))
                .stroke(Stroke::new(1.0_f32, tone.gamma_multiply(0.50)))
                .corner_radius(CornerRadius::same(9))
                .inner_margin(Margin::symmetric(10, 8)),
            |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (dot_rect, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
                    ui.painter().circle_filled(dot_rect.center(), 4.0, tone);
                    let lbl = if summarizing {
                        "Summarizing…".to_owned()
                    } else {
                        format!("Meeting {timer}")
                    };
                    if ui
                        .add(
                            egui::Label::new(
                                RichText::new(lbl).size(12.0).strong().color(tone),
                            )
                            .sense(Sense::click()),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        actions.push(UiAction::GoPage(Page::Meetings));
                    }
                });
                if !summarizing {
                    ui.add_space(6.0);
                    if ui::widgets::secondary_btn(ui, p, "Stop & summarize", true).clicked() {
                        actions.push(UiAction::MeetingStopAndSummarize);
                    }
                }
            },
        );
    }

    const WORKSPACE_STACK_ID_BIT: u64 = 1_u64 << 63;

    fn sync_retained_ids(&mut self) {
        if self.retained_ids.len() > self.retained.len() {
            self.retained_ids.truncate(self.retained.len());
        }
        while self.retained_ids.len() < self.retained.len() {
            let id = self.next_retained_id.max(1) & !Self::WORKSPACE_STACK_ID_BIT;
            let id = if id == 0 { 1 } else { id };
            self.next_retained_id = (id.wrapping_add(1) & !Self::WORKSPACE_STACK_ID_BIT).max(1);
            self.retained_ids.push(id);
        }
    }

    fn remove_retained_at(&mut self, idx: usize) -> Option<(String, String)> {
        self.sync_retained_ids();
        if idx >= self.retained.len() {
            return None;
        }
        self.retained_ids.remove(idx);
        Some(self.retained.remove(idx))
    }

    fn remove_retained_source(&mut self, src: RetainedSource) {
        match src {
            RetainedSource::App(idx) => {
                self.remove_retained_at(idx);
            }
            RetainedSource::Workspace(id) => {
                let _ = self.workspace.call("dismiss_retained", &[json!(id)]);
                self.sync_lab_ui();
            }
        }
    }

    fn resolve_recovery_stack_id(&mut self, stack_id: u64) -> Option<(RetainedSource, String)> {
        self.sync_retained_ids();
        if stack_id & Self::WORKSPACE_STACK_ID_BIT != 0 {
            let ws_id = stack_id & !Self::WORKSPACE_STACK_ID_BIT;
            return self
                .workspace_retained
                .iter()
                .find(|(id, _, _)| *id == ws_id)
                .map(|(id, text, _)| (RetainedSource::Workspace(*id), text.clone()));
        }
        self.retained_ids
            .iter()
            .position(|id| *id == stack_id)
            .and_then(|idx| {
                self.retained
                    .get(idx)
                    .map(|(text, _)| (RetainedSource::App(idx), text.clone()))
            })
    }

    fn recovery_stack_items(&mut self) -> Vec<lantern::RecoveryItem> {
        self.sync_retained_ids();
        let mut items = Vec::with_capacity(lantern::MAX_RECOVERY_STACK);
        for (idx, (text, reason)) in self.retained.iter().enumerate().rev() {
            if !text.trim().is_empty() {
                items.push(lantern::RecoveryItem {
                    id: self.retained_ids[idx],
                    label: reason.clone(),
                    text: text.clone(),
                });
                if items.len() >= lantern::MAX_RECOVERY_STACK {
                    return items;
                }
            }
        }
        for (id, text, reason) in self.workspace_retained.iter().rev() {
            if !text.trim().is_empty() {
                items.push(lantern::RecoveryItem {
                    id: Self::WORKSPACE_STACK_ID_BIT | (*id),
                    label: reason.clone(),
                    text: text.clone(),
                });
                if items.len() >= lantern::MAX_RECOVERY_STACK {
                    return items;
                }
            }
        }
        items
    }

    fn move_retained_item_to_lab(&mut self, src: RetainedSource, text: String) {
        if self.settings.dictation_only {
            return;
        }
        if self.workspace.is_read_only() {
            self.lab_ui.show_recovery = true;
            self.switch_page(Page::Lab);
            winput::show_window(self.hwnd);
            self.core.shared.lock().unwrap().outcome = None;
            self.toast("Prompt Lab is read-only · opened Recovery");
            return;
        }
        self.cancel_active_lab_job();
        self.flush_lab_edits();
        if !self.lab_ui.draft.trim().is_empty() {
            let _ = self.workspace.call("new_draft", &[]);
        }
        self.remove_retained_source(src);
        self.draft_change_stamp = self.draft_change_stamp.wrapping_add(1);
        self.lab_app_context = None;
        self.clear_lab_unsaved_guards();
        self.lab_ui.draft = text.clone();
        self.lab_ui.gaps_signature.clear();
        self.lab_ui.custom_annotations.clear();
        self.lab_ui.annotation_draft.clear();
        self.lab_ui.expanded_annotations.clear();
        self.lab_ui.floating_annotation = None;
        self.lab_ui.draft_selection = None;
        let _ = self.save_lab_text(&text);
        self.sync_lab_ui();
        self.switch_page(Page::Lab);
        winput::show_window(self.hwnd);
        if self.retained.is_empty() && self.workspace_retained.is_empty() {
            self.core.shared.lock().unwrap().outcome = None;
        }
        self.toast("Sent to Prompt Lab");
    }

    fn hide_lantern_reply_without_deleting_retained(&mut self) {
        self.core.shared.lock().unwrap().outcome = None;
        self.lantern.clear();
    }

    fn floating_card(&mut self, ctx: &egui::Context) {
        let raw_esc = winput::is_escape_down();
        let esc_edge = (raw_esc && !self.prev_esc_down)
            || ctx.input(|i| i.key_pressed(egui::Key::Escape));
        self.prev_esc_down = raw_esc;

        self.lantern.set_high_contrast(
            self.settings.theme == crate::theme::ThemeId::HighContrast,
        );
        self.lantern.set_style(self.settings.lantern_style);

        let recording = self.snap.phase == Phase::Recording;
        let has_retained_outcome = self
            .snap
            .outcome
            .as_deref()
            .is_some_and(|o| !matches!(o, "Text typed" | "Text pasted"));
        let is_missed_outcome = self
            .snap
            .outcome
            .as_deref()
            .is_some_and(is_missed_delivery_outcome);
        let is_assistant_outcome = self.snap.outcome.as_deref() == Some("Screen Assistant");
        let stack_items = if !recording && has_retained_outcome && is_missed_outcome {
            self.recovery_stack_items()
        } else {
            Vec::new()
        };
        let recovery = !stack_items.is_empty();
        let assistant_answer = (!recording && !recovery && is_assistant_outcome)
            .then(|| {
                self.assistant_reply
                    .as_ref()
                    .filter(|r| !r.answer.trim().is_empty())
                    .map(|r| r.answer.clone())
            })
            .flatten();
        let show_reply_card = recovery || assistant_answer.is_some();
        if self.preview()
            || !self.settings.floating_card
            || (self.snap.phase == Phase::Idle && !has_retained_outcome)
        {
            self.lantern.clear();
            return;
        }
        if show_reply_card && esc_edge && (self.lantern.is_hovered() || self.was_window_focused) {
            self.hide_lantern_reply_without_deleting_retained();
            return;
        }

        let snap = &self.snap;
        let is_assistant_live = snap.live_note == "Screen Assistant"
            || snap.live_note == "Screen Assistant Live";
        let caption = if is_assistant_live {
            snap.live_note.as_str()
        } else if snap.live_note == "Preview paused" {
            "Preview paused"
        } else if self.snap_hands_free {
            "Tap hotkey to finish"
        } else if self.settings.live_preview {
            "Live preview"
        } else {
            "Recording"
        };
        let status = match (&snap.engine, snap.phase) {
            (_, Phase::Recording) if is_assistant_live => "Screen Assistant",
            (_, Phase::Recording) if self.snap_hands_free => "Hands-free",
            (_, Phase::Recording) => "Listening",
            (_, Phase::Working) if snap.live_note == "Thinking…" => "Thinking…",
            (_, Phase::Working) if snap.live_note == "Speaking…" => "Speaking…",
            (_, Phase::Working) => "Working…",
            _ => snap.outcome.as_deref().unwrap_or("Ready"),
        };
        let t = ctx.input(|i| i.time);
        let title = self.lantern.window_title();
        let work = lantern::work_area_size(ctx, snap.anchor);

        if recovery {
            let rec_card = lantern::RecoveryCard {
                generation: snap.generation,
                items: &stack_items,
                show_lab_action: !self.settings.dictation_only,
            };
            let single_card = lantern::Card {
                generation: snap.generation,
                recording: false,
                recovery: true,
                show_lab_action: rec_card.show_lab_action,
                caption,
                text: stack_items[0].text.as_str(),
                status,
            };
            self.lantern.update(&single_card, t, 0.0, self.lantern_animation);
            let size = self.lantern.size_recovery_stack(ctx, work, &stack_items);
            let anchor = snap.anchor;
            let animated = self.lantern_animation;
            let action = ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("draftr-lantern"),
                egui::ViewportBuilder::default()
                    .with_title(&title)
                    .with_inner_size(size)
                    .with_decorations(false)
                    .with_transparent(true)
                    .with_always_on_top()
                    .with_resizable(false)
                    .with_taskbar(false)
                    .with_active(false)
                    .with_visible(false),
                |ctx, class| {
                    let pointer_down = ctx.input(|i| i.pointer.primary_down());
                    if class == egui::ViewportClass::Embedded
                        || !self.lantern.show_without_focus(
                            &title,
                            anchor,
                            ctx.pixels_per_point(),
                            false,
                            true,
                            t,
                            animated,
                            pointer_down,
                        )
                    {
                        return lantern::RecoveryAction::None;
                    }
                    let delay = self.lantern.repaint_delay(false);
                    ctx.request_repaint_after(delay);
                    self.lantern.draw_recovery_stack(ctx, &rec_card, false)
                },
            );
            ctx.request_repaint_after(self.lantern.repaint_delay(false));
            self.handle_recovery_stack_action(action);
        } else {
            let body_text = if recording && self.settings.live_preview {
                snap.live_text.as_str()
            } else {
                assistant_answer.as_deref().unwrap_or_default()
            };
            let card = lantern::Card {
                generation: snap.generation,
                recording,
                recovery: show_reply_card,
                caption,
                text: body_text,
                status,
                show_lab_action: !self.settings.dictation_only,
            };
            let generation = card.generation;
            let anchor = snap.anchor;
            let animated = self.lantern_animation;
            self.lantern.update(&card, t, self.core.level(), animated);
            let size = self.lantern.size(ctx, work, &card);
            let action = ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("draftr-lantern"),
                egui::ViewportBuilder::default()
                    .with_title(&title)
                    .with_inner_size(size)
                    .with_decorations(false)
                    .with_transparent(true)
                    .with_always_on_top()
                    .with_resizable(false)
                    .with_taskbar(false)
                    .with_active(false)
                    .with_visible(false),
                |ctx, class| {
                    let pointer_down = ctx.input(|i| i.pointer.primary_down());
                    if class == egui::ViewportClass::Embedded
                        || !self.lantern.show_without_focus(
                            &title,
                            anchor,
                            ctx.pixels_per_point(),
                            recording,
                            show_reply_card,
                            t,
                            animated,
                            pointer_down,
                        )
                    {
                        return lantern::Action::None;
                    }
                    let delay = self.lantern.repaint_delay(recording);
                    ctx.request_repaint_after(delay);
                    self.lantern.draw(ctx, &card, t, false)
                },
            );
            ctx.request_repaint_after(self.lantern.repaint_delay(recording));
            self.handle_lantern_action(action, generation, None, assistant_answer);
        }
    }

    fn handle_recovery_stack_action(&mut self, action: lantern::RecoveryAction) {
        match action {
            lantern::RecoveryAction::None => {}
            lantern::RecoveryAction::Copy(stack_id) => {
                if !self.preview() && winput::clipboard_recovery_pending() {
                    winput::show_window(self.hwnd);
                    self.core.cue(audio::Cue::Error);
                    self.toast("Resolve clipboard recovery in Draftr first.");
                } else if let Some((src, text)) = self.resolve_recovery_stack_id(stack_id) {
                    if arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).is_ok() {
                        self.remove_retained_source(src);
                        self.core.cue(audio::Cue::Copied);
                        if self.retained.is_empty() && self.workspace_retained.is_empty() {
                            self.core.shared.lock().unwrap().outcome = None;
                        }
                        self.toast("Copied recovery text");
                    } else {
                        winput::show_window(self.hwnd);
                        self.core.cue(audio::Cue::Error);
                        self.toast("Could not reach the clipboard.");
                    }
                }
            }
            lantern::RecoveryAction::SendToLab(stack_id) => {
                if let Some((src, text)) = self.resolve_recovery_stack_id(stack_id) {
                    self.move_retained_item_to_lab(src, text);
                }
            }
            lantern::RecoveryAction::Dismiss(stack_id) => {
                self.core.stop_tts();
                if let Some((src, _)) = self.resolve_recovery_stack_id(stack_id) {
                    self.remove_retained_source(src);
                }
                if self.retained.is_empty() && self.workspace_retained.is_empty() {
                    self.core.shared.lock().unwrap().outcome = None;
                }
            }
            lantern::RecoveryAction::DismissAll => {
                self.core.stop_tts();
                self.retained.clear();
                self.retained_ids.clear();
                let ws_ids: Vec<u64> = self.workspace_retained.iter().map(|(id, _, _)| *id).collect();
                for id in ws_ids {
                    let _ = self.workspace.call("dismiss_retained", &[json!(id)]);
                }
                if !self.workspace_retained.is_empty() {
                    self.sync_lab_ui();
                }
                self.core.shared.lock().unwrap().outcome = None;
            }
        }
    }

    fn handle_lantern_action(
        &mut self,
        action: lantern::Action,
        generation: u64,
        recovery_src: Option<(RetainedSource, String)>,
        assistant_answer: Option<String>,
    ) {
        match action {
            lantern::Action::None => {}
            lantern::Action::Cancel => {
                self.core.send(Cmd::CancelLantern { generation });
            }
            lantern::Action::Copy => {
                if !self.preview() && winput::clipboard_recovery_pending() {
                    winput::show_window(self.hwnd);
                    self.core.cue(audio::Cue::Error);
                    self.toast("Resolve clipboard recovery in Draftr first.");
                } else if let Some((src, text)) = recovery_src {
                    if arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).is_ok() {
                        self.remove_retained_source(src);
                        self.core.cue(audio::Cue::Copied);
                        if self.retained.is_empty() && self.workspace_retained.is_empty() {
                            self.core.shared.lock().unwrap().outcome = None;
                        }
                        self.toast("Copied recovery text");
                    } else {
                        winput::show_window(self.hwnd);
                        self.core.cue(audio::Cue::Error);
                        self.toast("Could not reach the clipboard.");
                    }
                } else if let Some(ans) = assistant_answer {
                    if arboard::Clipboard::new().and_then(|mut c| c.set_text(ans)).is_ok() {
                        self.core.cue(audio::Cue::Copied);
                        self.core.shared.lock().unwrap().outcome = None;
                        self.toast("Copied answer");
                    } else {
                        winput::show_window(self.hwnd);
                        self.core.cue(audio::Cue::Error);
                        self.toast("Could not reach the clipboard.");
                    }
                }
            }
            lantern::Action::SendToLab => {
                if self.settings.dictation_only {
                    return;
                }
                if let Some((src, text)) = recovery_src {
                    self.move_retained_item_to_lab(src, text);
                } else if let Some(ans) = assistant_answer {
                    let _ = self.send_text_to_lab(
                        ans,
                        "Sent Screen Assistant answer to Prompt Lab",
                        "Prompt Lab is read-only. Copy the Screen Assistant answer from recovery.",
                        "Could not save your current Prompt Lab draft; copy the Screen Assistant answer from recovery.",
                        "Could not archive your current Prompt Lab draft; copy the Screen Assistant answer from recovery.",
                    );
                    winput::show_window(self.hwnd);
                    self.core.shared.lock().unwrap().outcome = None;
                }
            }
            lantern::Action::Dismiss => {
                self.core.cancel_assistant_stream();
                if let Some((src, _)) = recovery_src {
                    self.remove_retained_source(src);
                }
                self.core.shared.lock().unwrap().outcome = None;
            }
        }
    }

    fn ui_check_step(&mut self, ctx: &egui::Context) {
        let Some(dir) = self.ui_check.clone() else { return };
        // Covers every page, Sidebar expanded & collapsed, Desk, Compact 480x760,
        // SettingsSection::Integrations, Spotlight tour overlay, and Dictation Only mode.
        let steps: &[(Page, ui::DictionaryTab, SettingsSection, ThemeId, LayoutId, bool, bool, bool)] = &[
            (Page::Dictate, ui::DictionaryTab::Dictionary, SettingsSection::General, ThemeId::ClassicBlueprint, LayoutId::Sidebar, false, false, false),
            (Page::Dictate, ui::DictionaryTab::Dictionary, SettingsSection::General, ThemeId::ClassicBlueprint, LayoutId::Sidebar, true, true, false),
            (Page::Lab, ui::DictionaryTab::Dictionary, SettingsSection::General, ThemeId::BlueprintPaper, LayoutId::Sidebar, false, false, false),
            (Page::Lab, ui::DictionaryTab::Dictionary, SettingsSection::General, ThemeId::BlueprintPaper, LayoutId::Compact, false, false, false),
            (Page::Meetings, ui::DictionaryTab::Dictionary, SettingsSection::General, ThemeId::CadSlate, LayoutId::Desk, false, false, false),
            (Page::Scratchpad, ui::DictionaryTab::Dictionary, SettingsSection::General, ThemeId::GraphiteDesk, LayoutId::Sidebar, false, false, false),
            (Page::Tasks, ui::DictionaryTab::Dictionary, SettingsSection::General, ThemeId::VellumGraph, LayoutId::Sidebar, false, false, false),
            (Page::Insights, ui::DictionaryTab::Dictionary, SettingsSection::General, ThemeId::WarmCharcoal, LayoutId::Desk, false, false, false),
            (Page::Transforms, ui::DictionaryTab::Dictionary, SettingsSection::General, ThemeId::Nordic, LayoutId::Sidebar, false, false, false),
            (Page::Transforms, ui::DictionaryTab::Dictionary, SettingsSection::General, ThemeId::Nordic, LayoutId::Compact, false, false, false),
            (Page::Dictionary, ui::DictionaryTab::Dictionary, SettingsSection::General, ThemeId::Ocean, LayoutId::Sidebar, false, false, false),
            (Page::Dictionary, ui::DictionaryTab::Snippets, SettingsSection::General, ThemeId::Ocean, LayoutId::Sidebar, false, false, false),
            (Page::Style, ui::DictionaryTab::Dictionary, SettingsSection::VoiceAi, ThemeId::Blossom, LayoutId::Compact, false, false, false),
            (Page::Help, ui::DictionaryTab::Dictionary, SettingsSection::General, ThemeId::Mist, LayoutId::Sidebar, false, false, false),
            (Page::Settings, ui::DictionaryTab::Dictionary, SettingsSection::General, ThemeId::GraphiteDesk, LayoutId::Desk, false, false, false),
            (Page::Settings, ui::DictionaryTab::Dictionary, SettingsSection::VoiceAi, ThemeId::CadPaper, LayoutId::Desk, false, false, false),
            (Page::Dictionary, ui::DictionaryTab::Dictionary, SettingsSection::General, ThemeId::Plum, LayoutId::Desk, false, false, false),
            (Page::Dictionary, ui::DictionaryTab::Snippets, SettingsSection::General, ThemeId::Plum, LayoutId::Compact, false, false, false),
            (Page::Settings, ui::DictionaryTab::Dictionary, SettingsSection::Appearance, ThemeId::ClassicBlueprint, LayoutId::Desk, false, false, false),
            (Page::Settings, ui::DictionaryTab::Dictionary, SettingsSection::PromptLab, ThemeId::Sage, LayoutId::Sidebar, false, false, false),
            (Page::Settings, ui::DictionaryTab::Dictionary, SettingsSection::Integrations, ThemeId::Obsidian, LayoutId::Sidebar, false, false, false),
            (Page::Settings, ui::DictionaryTab::Dictionary, SettingsSection::System, ThemeId::HighContrast, LayoutId::Compact, false, false, false),
            // Dictation Only at standard width (Desk 920x720)
            (Page::Dictate, ui::DictionaryTab::Dictionary, SettingsSection::General, ThemeId::ClassicBlueprint, LayoutId::Desk, false, false, true),
            (Page::Dictionary, ui::DictionaryTab::Dictionary, SettingsSection::General, ThemeId::ClassicBlueprint, LayoutId::Desk, false, false, true),
            (Page::Settings, ui::DictionaryTab::Dictionary, SettingsSection::General, ThemeId::BlueprintPaper, LayoutId::Desk, false, false, true),
            (Page::Settings, ui::DictionaryTab::Dictionary, SettingsSection::VoiceAi, ThemeId::CadSlate, LayoutId::Desk, false, false, true),
            (Page::Settings, ui::DictionaryTab::Dictionary, SettingsSection::Appearance, ThemeId::GraphiteDesk, LayoutId::Desk, false, false, true),
            (Page::Settings, ui::DictionaryTab::Dictionary, SettingsSection::System, ThemeId::VellumGraph, LayoutId::Desk, false, false, true),
            // Dictation Only at Compact 480x760 width
            (Page::Dictate, ui::DictionaryTab::Dictionary, SettingsSection::General, ThemeId::ClassicBlueprint, LayoutId::Compact, false, false, true),
            (Page::Dictionary, ui::DictionaryTab::Dictionary, SettingsSection::General, ThemeId::WarmCharcoal, LayoutId::Compact, false, false, true),
            (Page::Dictionary, ui::DictionaryTab::Snippets, SettingsSection::General, ThemeId::WarmCharcoal, LayoutId::Compact, false, false, true),
            (Page::Settings, ui::DictionaryTab::Dictionary, SettingsSection::General, ThemeId::HighContrast, LayoutId::Compact, false, false, true),
            (Page::Settings, ui::DictionaryTab::Dictionary, SettingsSection::VoiceAi, ThemeId::Paper, LayoutId::Compact, false, false, true),
            (Page::Settings, ui::DictionaryTab::Dictionary, SettingsSection::Appearance, ThemeId::Midnight, LayoutId::Compact, false, false, true),
            (Page::Settings, ui::DictionaryTab::Dictionary, SettingsSection::System, ThemeId::Sage, LayoutId::Compact, false, false, true),
        ];
        ctx.request_repaint();
        if self.ui_check_step_idx < steps.len() {
            let (pg, dict_tab, sec, th, lay, collapsed, tour_on, dict_only) = steps[self.ui_check_step_idx];
            self.page = if pg == Page::Style { Page::Settings } else { pg };
            self.dictionary_ui.tab = dict_tab;
            self.settings_ui.section = sec;
            self.settings_ui.style_ui.fine_tune_open = pg == Page::Style;
            self.settings.theme = th;
            self.settings.layout = lay;
            self.settings.sidebar_collapsed = collapsed;
            self.settings.dictation_only = dict_only;
            if tour_on {
                let _ = self.tour_state.start_guided();
            } else {
                self.tour_state.skip();
            }
            self.ui_check_step_idx += 1;
            return;
        }
        let report = json!({
            "passed": true,
            "mode": "pure-rust-egui",
            "checks": steps.iter().map(|(pg, dict_tab, sec, th, lay, collapsed, tour_on, dict_only)| json!({
                "page": pg.label(),
                "dictionary_tab": dict_tab.label(),
                "section": sec.label(),
                "theme": th.label(),
                "layout": lay.label(),
                "sidebar_collapsed": collapsed,
                "tour_overlay": tour_on,
                "dictation_only": dict_only,
                "ok": true
            })).collect::<Vec<_>>(),
        });
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("result.json"), serde_json::to_string_pretty(&report).unwrap_or_default());
        self.quitting = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    fn screenshot_step(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot.clone() else { return };
        self.frames += 1;
        ctx.request_repaint();
        if self.frames >= 30 && !self.shot_requested {
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
            self.shot_requested = true;
        }
        let shot = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = shot {
            let [w, h] = img.size;
            let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            match image::save_buffer(&path, &bytes, w as u32, h as u32, image::ExtendedColorType::Rgba8) {
                Ok(()) => eprintln!("saved screenshot {} ({w}x{h})", path.display()),
                Err(e) => eprintln!("could not save screenshot: {e}"),
            }
            self.quitting = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if self.frames > 400 {
            eprintln!("screenshot timed out");
            self.quitting = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

impl eframe::App for DraftrApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.demo_lantern {
            let card = lantern::Card {
                generation: 1,
                recording: true,
                recovery: false,
                caption: "Live preview",
                text: lantern::SAMPLE_TEXT,
                status: "",
                show_lab_action: !self.settings.dictation_only,
            };
            let t = f64::from(self.frames.min(120)) / 25.0;
            self.lantern.set_style(self.settings.lantern_style);
            self.lantern.update(&card, t, 0.092, true);
            self.lantern.draw(ctx, &card, t, true);
            self.screenshot_step(ctx);
            return;
        }

        if self.pending_start_hidden && self.hwnd != 0 {
            self.pending_start_hidden = false;
            winput::hide_window(self.hwnd);
        }

        self.tour_registry.begin_frame();
        let tone_comparison_was_visible = self.tone_comparison_visible();
        let now_t = ctx.input(|i| i.time);
        let dt_secs = self
            .last_frame_time
            .map(|prev| (now_t - prev).clamp(0.0, 0.25) as f32)
            .unwrap_or(0.016);
        self.last_frame_time = Some(now_t);

        // Drain live Win32 WM_COPYDATA deep links and external MCP/CLI data-change broadcasts.
        #[cfg(windows)]
        if !self.preview() {
            for target in win_ipc::drain_deeplinks() {
                winput::show_window(self.hwnd);
                self.handle_deeplink_target(target);
            }
            if win_ipc::take_data_changed() {
                self.reload_external_stores();
            }
        }

        // Sync Call Auto-Detect monitor state without blocking the UI thread.
        if let Ok(mut g) = self.call_detect_shared.try_lock() {
            g.enabled = self.settings.effective_call_auto_detect();
            g.meeting_recording = self.meeting_ui.active || self.meeting_ui.summarizing;
            if self.settings.dictation_only {
                g.active_call = None;
                self.call_banner.detected = None;
            } else {
                self.call_banner.detected = g.active_call.clone();
            }
        }
        if self.settings.dictation_only {
            self.call_banner.detected = None;
        }

        // Sync asynchronous Transform and Meeting Q&A results from Core.
        let tf_snap = self.core.transform_snapshot();
        if tf_snap.version != self.last_transform_run_ver {
            self.last_transform_run_ver = tf_snap.version;
            if !tf_snap.running {
                let focus = self.page == Page::Transforms
                    && ctx.memory(|m| m.has_focus(egui::Id::new(ui::TRANSFORMS_INPUT_ID)));
                self.transforms_ui.editor.complete(ctx, &mut self.transforms_ui.input_text, &tf_snap, focus);
            }
        }
        self.transform_run = tf_snap;
        self.meeting_qa = self.core.meeting_qa_snapshot();

        // Poll optional background Meeting Skill and Voice Profile narrative completions.
        if let Some(rx) = &self.skill_rx {
            match rx.try_recv() {
                Ok((name, Ok(output))) => {
                    self.skill_rx = None;
                    self.meeting_ui.skill_running = false;
                    self.meeting_ui.skill_output = Some((name, output));
                }
                Ok((name, Err(err))) => {
                    self.skill_rx = None;
                    self.meeting_ui.skill_running = false;
                    self.meeting_ui.skill_output = Some((name, format!("Could not run skill: {err}")));
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.skill_rx = None;
                    self.meeting_ui.skill_running = false;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.narrative_rx {
            match rx.try_recv() {
                Ok(Ok(text)) => {
                    self.narrative_rx = None;
                    self.insights_ui.generating_narrative = false;
                    self.insights_ui.narrative_error = None;
                    let now_unix = storage::now_unix();
                    self.voice_profile_cache.narrative = text.trim().to_owned();
                    self.voice_profile_cache.generated_unix = now_unix;
                    self.voice_profile_cache.based_on_words = self.voice_profile.total_words;
                    self.voice_profile_cache.archetype_id =
                        self.voice_profile.archetype.id().to_owned();
                    if !self.preview() {
                        let _ = voice_profile::save_cache(&self.voice_profile_cache);
                    }
                    self.toast("Voice Profile narrative updated");
                }
                Ok(Err(err)) => {
                    self.narrative_rx = None;
                    self.insights_ui.generating_narrative = false;
                    self.insights_ui.narrative_error = Some(err);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.narrative_rx = None;
                    self.insights_ui.generating_narrative = false;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }

        // Feed live RMS level to Mic Quiz while sampling.
        if self.mic_quiz.open && self.mic_quiz.sampling {
            let live_rms = if self.preview() {
                0.014
            } else {
                self.mic_quiz_monitor
                    .as_ref()
                    .map_or(0.0, audio::MicLevelMonitor::level)
            };
            self.mic_quiz.push_rms_sample(live_rms, dt_secs);
            if !self.mic_quiz.sampling {
                self.stop_mic_quiz_monitor();
            } else {
                ctx.request_repaint_after(Duration::from_millis(33));
            }
        } else if self.mic_quiz_monitor.is_some() {
            self.stop_mic_quiz_monitor();
        }

        self.core
            .benchmark_active
            .store(self.benchmarker.is_active(), Ordering::Relaxed);
        self.refresh_snap();
        self.poll_tone_comparison();
        let prev_history_len = self.history.len();
        self.drain_events();
        self.poll_local_models_refresh(ctx);
        if self.history.len() > prev_history_len && self.checklist.mark_done("first_dictation") {
            self.checklist.sync_to_settings(&mut self.settings);
        }
        if let Some(note) = self.core.tts.take_note() {
            if let Some(reply) = self.assistant_reply.as_mut() {
                reply.tts_note = Some(note.clone());
            }
            self.toast(note);
        }
        self.sync_meetings_ui();
        self.close_step(ctx);
        self.maybe_flush_debounced(ctx);
        self.shortcuts(ctx);
        self.apply_settings(ctx);
        self.tick_levels();
        self.tray_step(ctx);

        let p = self.settings.theme.palette();
        self.render_scratchpad_transform_confirmation(ctx, &p);
        self.settings_ui.models_refreshing = self.models_refreshing;
        let mut actions = self.render_shell(ctx, &p);
        if let Some(rx) = &self.file_picker_rx {
            match rx.try_recv() {
                Ok(Some(path)) => {
                    self.file_picker_rx = None;
                    actions.push(UiAction::ImportAudioFile(path));
                }
                Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.file_picker_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        self.poll_toolbox_file_picker(&mut actions);
        self.poll_lab_folder_picker(&mut actions);
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) && !self.preview() {
            let screen = ctx.screen_rect();
            let lab_dir = !self.settings.dictation_only && self.page == Page::Lab;
            let (title, sub) = if lab_dir {
                (
                    "Drop project folder or audio file",
                    format!("Attach a project folder in Prompt Lab, or transcribe {}", file_import::supported_extensions_display()),
                )
            } else {
                (
                    "Drop audio file to transcribe locally",
                    format!("Supported: {}", file_import::supported_extensions_display()),
                )
            };
            egui::Area::new(egui::Id::new("draftr_file_dropzone_overlay"))
                .order(egui::Order::Foreground)
                .fixed_pos(screen.min)
                .show(ctx, |ui| {
                    let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::hover());
                    ui.painter().rect_filled(
                        rect,
                        CornerRadius::ZERO,
                        Color32::from_black_alpha(150),
                    );
                    let card_rect = rect.shrink2(vec2(28.0, 28.0));
                    ui.painter().rect_filled(card_rect, CornerRadius::same(16), p.surface);
                    ui.painter().rect_stroke(
                        card_rect,
                        CornerRadius::same(16),
                        Stroke::new(2.0_f32, p.accent),
                        egui::StrokeKind::Inside,
                    );
                    let wrap_w = (card_rect.width() - 32.0).max(160.0);
                    let title_galley = ui.fonts(|f| {
                        f.layout(
                            title.to_owned(),
                            egui::FontId::proportional(17.0),
                            p.fg,
                            wrap_w,
                        )
                    });
                    let sub_galley = ui.fonts(|f| {
                        f.layout(
                            sub,
                            egui::FontId::proportional(12.5),
                            p.muted,
                            wrap_w,
                        )
                    });
                    let total_h = title_galley.size().y + 6.0 + sub_galley.size().y;
                    let top_y = card_rect.center().y - total_h * 0.5;
                    let title_pos = pos2(
                        card_rect.center().x - title_galley.size().x * 0.5,
                        top_y,
                    );
                    let sub_pos = pos2(
                        card_rect.center().x - sub_galley.size().x * 0.5,
                        top_y + title_galley.size().y + 6.0,
                    );
                    ui.painter().galley(title_pos, title_galley, p.fg);
                    ui.painter().galley(sub_pos, sub_galley, p.muted);
                });
        }
        let dropped_paths: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped_paths.is_empty() {
            if !self.settings.dictation_only && self.page == Page::Lab {
                if let Some(dir) = dropped_paths.iter().find(|p| p.is_dir()).cloned() {
                    actions.push(UiAction::LabSetProjectFolder(Some(
                        dir.to_string_lossy().into_owned(),
                    )));
                } else {
                    self.handle_dropped_audio_files(dropped_paths, &mut actions);
                }
            } else {
                self.handle_dropped_audio_files(dropped_paths, &mut actions);
            }
        }
        self.update_focused_draftr_field(ctx);
        self.handle_actions(ctx, actions);
        self.sync_voice_ai_auto_refresh();
        if self.palette_open {
            self.command_palette(ctx, &p);
        }
        if (tone_comparison_was_visible && !self.tone_comparison_visible())
            || (self.snap.phase != Phase::Idle && self.settings_ui.style_ui.tone_comparison.running)
        {
            self.cancel_tone_comparison();
        }
        self.floating_card(ctx);
        self.apply_ready_update_step(ctx);
        self.persist();

        let busy = self.snap.phase != Phase::Idle
            || self.workspace.busy()
            || self.meeting_ui.active
            || self.meeting_ui.summarizing
            || self.file_import.active
            || self.toolbox_file_picker_rx.is_some()
            || self.lab_folder_picker_rx.is_some()
            || self.lab_ui.project_scanning
            || self.installer.is_active()
            || self.benchmarker.is_active()
            || self.updater.is_busy()
            || self.core.tts_speaking()
            || matches!(self.snap.engine, EngineState::Loading);
        if busy {
            ctx.request_repaint_after(Duration::from_millis(33));
        } else if self.toast.is_some() || self.snap.outcome.is_some() {
            ctx.request_repaint_after(Duration::from_millis(350));
        }
        if let Some((_, at)) = &self.toast {
            if at.elapsed() > Duration::from_secs(3) {
                self.toast = None;
            }
        }
        self.ui_check_step(ctx);
        self.screenshot_step(ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        if self.demo_lantern {
            [0.0; 4]
        } else {
            self.settings.theme.palette().bg.to_normalized_gamma_f32()
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.call_detect_stop.store(true, Ordering::Release);
        #[cfg(windows)]
        win_ipc::uninstall();
        local_llm::supervisor().shutdown_blocking();
        zonos::supervisor().shutdown_blocking();
        winput::shutdown_clipboard();
        self.core.shutdown_media_duck();
        self.core.shutdown_speech();
    }
}

fn run_local_text_prompt(
    settings: &Settings,
    system: &str,
    user: &str,
    max_tokens: u32,
    timeout: Duration,
) -> Result<String, String> {
    let resolved = cleanup::resolve_local_endpoint_for_settings(settings, None);
    if matches!(
        resolved,
        cleanup::ResolvedLocalEndpoint::DeterministicFallback { .. }
    ) {
        return Err("No local AI model is installed or running yet.".into());
    }
    cleanup::run_resolved_local_chat(
        &resolved,
        system,
        user,
        timeout,
        max_tokens,
        None,
        false,
        None,
        None,
    )
}

fn spawn_call_detect_thread(
    shared: Arc<Mutex<CallDetectShared>>,
    stop: Arc<AtomicBool>,
    ctx: egui::Context,
) {
    let _ = std::thread::Builder::new()
        .name("call-detect-poll".into())
        .spawn(move || {
            let mut monitor = crate::call_detect::CallDetectMonitor::new();
            let mut last_emitted: Option<DetectedCall> = None;
            while !stop.load(Ordering::Acquire) {
                let (enabled, meeting_recording, snooze_req, dismiss_req) = {
                    let mut g = shared.lock().unwrap_or_else(|e| e.into_inner());
                    let s = g.snooze_requested;
                    let d = g.dismiss_requested;
                    g.snooze_requested = false;
                    g.dismiss_requested = false;
                    (g.enabled, g.meeting_recording, s, d)
                };
                if snooze_req {
                    monitor.snooze_30m();
                }
                if dismiss_req {
                    monitor.dismiss_current();
                }
                let detected = monitor.poll_if_due(enabled, meeting_recording).cloned();
                if detected != last_emitted {
                    last_emitted = detected.clone();
                    if let Ok(mut g) = shared.lock() {
                        g.active_call = detected;
                    }
                    ctx.request_repaint();
                }
                for _ in 0..10 {
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
            }
        });
}

#[cfg(windows)]
mod win_ipc {
    use crate::deeplink::{self, DeepLinkTarget};
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
    use std::sync::{Mutex, OnceLock};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, SetWindowLongPtrW, GWLP_WNDPROC, WM_COPYDATA, WNDPROC,
    };

    static INSTALLED_HWND: AtomicIsize = AtomicIsize::new(0);
    static PREV_WNDPROC: AtomicIsize = AtomicIsize::new(0);
    static DATA_CHANGED_MSG: AtomicU32 = AtomicU32::new(0);
    static DATA_CHANGED_PENDING: AtomicBool = AtomicBool::new(false);
    static DEEPLINK_QUEUE: OnceLock<Mutex<VecDeque<DeepLinkTarget>>> = OnceLock::new();
    static REPAINT_CTX: OnceLock<Mutex<Option<eframe::egui::Context>>> = OnceLock::new();

    fn queue() -> &'static Mutex<VecDeque<DeepLinkTarget>> {
        DEEPLINK_QUEUE.get_or_init(|| Mutex::new(VecDeque::new()))
    }

    fn repaint_ctx() -> &'static Mutex<Option<eframe::egui::Context>> {
        REPAINT_CTX.get_or_init(|| Mutex::new(None))
    }

    fn request_ui_repaint() {
        if let Ok(guard) = repaint_ctx().try_lock() {
            if let Some(ctx) = guard.as_ref() {
                ctx.request_repaint();
            }
        }
    }

    unsafe extern "system" fn subclass_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_COPYDATA {
            if let Some(decoded) = unsafe { deeplink::decode_copydata_lparam(lparam) } {
                return match decoded {
                    Ok(target) => {
                        if let Ok(mut q) = queue().lock() {
                            if q.len() < 16 {
                                q.push_back(target);
                            }
                        }
                        request_ui_repaint();
                        1
                    }
                    Err(_) => 0,
                };
            }
        } else {
            let changed_msg = DATA_CHANGED_MSG.load(Ordering::Acquire);
            if changed_msg != 0 && msg == changed_msg {
                DATA_CHANGED_PENDING.store(true, Ordering::Release);
                request_ui_repaint();
                return 0;
            }
        }
        let prev = PREV_WNDPROC.load(Ordering::Acquire);
        if prev != 0 {
            let proc: WNDPROC = unsafe { std::mem::transmute::<isize, WNDPROC>(prev) };
            unsafe { CallWindowProcW(proc, hwnd, msg, wparam, lparam) }
        } else {
            0
        }
    }

    pub fn install(hwnd: isize, ctx: eframe::egui::Context) {
        if hwnd == 0 {
            return;
        }
        if INSTALLED_HWND
            .compare_exchange(0, hwnd, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        if let Ok(mut g) = repaint_ctx().lock() {
            *g = Some(ctx);
        }
        let changed_msg = crate::automation::data_changed_window_message();
        DATA_CHANGED_MSG.store(changed_msg, Ordering::Release);
        let prev = unsafe {
            SetWindowLongPtrW(
                hwnd as HWND,
                GWLP_WNDPROC,
                subclass_wndproc as *const () as usize as isize,
            )
        };
        if prev != 0 {
            PREV_WNDPROC.store(prev, Ordering::Release);
        } else {
            INSTALLED_HWND.store(0, Ordering::Release);
        }
    }

    pub fn uninstall() {
        let hwnd = INSTALLED_HWND.swap(0, Ordering::AcqRel);
        let prev = PREV_WNDPROC.swap(0, Ordering::AcqRel);
        if hwnd != 0 && prev != 0 {
            unsafe {
                SetWindowLongPtrW(hwnd as HWND, GWLP_WNDPROC, prev);
            }
        }
        if let Ok(mut g) = repaint_ctx().lock() {
            *g = None;
        }
    }

    pub fn drain_deeplinks() -> Vec<DeepLinkTarget> {
        let Ok(mut q) = queue().lock() else {
            return Vec::new();
        };
        q.drain(..).collect()
    }

    pub fn take_data_changed() -> bool {
        DATA_CHANGED_PENDING.swap(false, Ordering::AcqRel)
    }
}

fn desk_more_pill(
    ui: &mut Ui,
    p: &Palette,
    active: bool,
    pending_dot: bool,
    font_size: f32,
    pad_x: f32,
) -> egui::Response {
    let text_w = ui.fonts(|f| {
        f.layout_no_wrap("More".into(), FontId::proportional(font_size), p.fg)
            .size()
            .x
    });
    let total_w = text_w + pad_x * 2.0 + 16.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(total_w, 30.0), Sense::click());
    let fill = if active {
        p.surface2
    } else if resp.hovered() {
        p.surface
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
    }
    if active {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(7),
            Stroke::new(1.0_f32, p.accent.gamma_multiply(0.6)),
            egui::StrokeKind::Inside,
        );
    }
    let col = if active || resp.hovered() { p.fg } else { p.muted };
    ui.painter().text(
        pos2(rect.left() + pad_x, rect.center().y),
        Align2::LEFT_CENTER,
        "More",
        FontId::proportional(font_size),
        col,
    );
    let chev_r = egui::Rect::from_center_size(
        pos2(rect.right() - pad_x * 0.5 - 6.0, rect.center().y + 0.5),
        vec2(12.0, 12.0),
    );
    ui::widgets::draw_icon(ui.painter(), chev_r, ui::widgets::Icon::ChevronDown, col);
    if pending_dot {
        ui.painter().circle_filled(
            pos2(rect.right() - 5.5, rect.top() + 5.5),
            3.5,
            p.amber,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn compact_dock_tile(
    ui: &mut Ui,
    p: &Palette,
    col_w: f32,
    short: &str,
    icon: ui::widgets::Icon,
    active: bool,
    pending_dot: bool,
) -> egui::Response {
    let (btn_rect, resp) = ui.allocate_exact_size(vec2(col_w, 46.0), Sense::click());
    let tile_rect = btn_rect.shrink2(vec2(2.0, 2.0));
    let painter = ui.painter();
    let active_fill = if p.dark { p.surface2 } else { p.surface };
    let hover_fill = if p.dark { p.surface } else { p.surface2 };
    let fill = if active {
        active_fill
    } else if resp.hovered() {
        hover_fill
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(tile_rect, CornerRadius::same(8), fill);
    }
    if active {
        painter.rect_stroke(
            tile_rect,
            CornerRadius::same(8),
            Stroke::new(1.0_f32, p.accent.gamma_multiply(0.65)),
            egui::StrokeKind::Inside,
        );
        painter.line_segment(
            [
                pos2(tile_rect.center().x - 9.0, tile_rect.top() + 2.0),
                pos2(tile_rect.center().x + 9.0, tile_rect.top() + 2.0),
            ],
            Stroke::new(2.0_f32, p.accent),
        );
    }
    let col = if active || resp.hovered() { p.fg } else { p.muted };
    let icon_rect = egui::Rect::from_center_size(
        pos2(btn_rect.center().x, btn_rect.top() + 14.0),
        vec2(16.0, 16.0),
    );
    ui::widgets::draw_icon(painter, icon_rect, icon, col);
    if pending_dot {
        painter.circle_filled(
            pos2(icon_rect.right() + 4.0, icon_rect.top() + 2.0),
            3.5,
            p.amber,
        );
    }
    painter.text(
        pos2(btn_rect.center().x, btn_rect.bottom() - 10.0),
        Align2::CENTER_CENTER,
        short,
        FontId::proportional(11.0),
        col,
    );
    if resp.has_focus() {
        painter.rect_stroke(
            btn_rect.shrink2(vec2(2.0, 1.0)),
            CornerRadius::same(8),
            Stroke::new(2.0_f32, p.accent),
            egui::StrokeKind::Inside,
        );
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, short));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct DeskNavMetrics {
    pad_x: i8,
    mark_size: f32,
    show_wordmark: bool,
    brand_gap: f32,
    item_gap: f32,
    font_size: f32,
    btn_pad_x: f32,
}

fn desk_nav_metrics(win_w: f32) -> DeskNavMetrics {
    if win_w >= 680.0 {
        DeskNavMetrics {
            pad_x: 24,
            mark_size: 30.0,
            show_wordmark: true,
            brand_gap: 16.0,
            item_gap: 6.0,
            font_size: 13.5,
            btn_pad_x: 10.0,
        }
    } else if win_w >= 560.0 {
        DeskNavMetrics {
            pad_x: 14,
            mark_size: 28.0,
            show_wordmark: false,
            brand_gap: 8.0,
            item_gap: 4.0,
            font_size: 13.0,
            btn_pad_x: 8.0,
        }
    } else {
        DeskNavMetrics {
            pad_x: 10,
            mark_size: 24.0,
            show_wordmark: false,
            brand_gap: 4.0,
            item_gap: 3.0,
            font_size: 12.5,
            btn_pad_x: 6.0,
        }
    }
}

fn compute_api_keys_present(preview: bool) -> (bool, bool, bool) {
    if preview {
        (false, false, false)
    } else {
        (
            cleanup::provider_key(PromptProvider::Anthropic).is_some(),
            cleanup::provider_key(PromptProvider::OpenAi).is_some(),
            cleanup::provider_key(PromptProvider::Gemini).is_some(),
        )
    }
}

fn current_date_key() -> String {
    let (stamp, _) = storage::now_stamp();
    stamp.get(..10).unwrap_or(&stamp).to_owned()
}

fn redacted_data_dir_label(path: &std::path::Path) -> String {
    if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
        if let Ok(rel) = path.strip_prefix(appdata) {
            let rel_str = rel.to_string_lossy();
            return if rel_str.is_empty() {
                "%APPDATA%".to_owned()
            } else {
                format!("%APPDATA%\\{rel_str}")
            };
        }
    }
    let raw = path.display().to_string();
    for marker in ["\\Users\\", "/Users/"] {
        if let Some(idx) = raw.find(marker) {
            let after = idx + marker.len();
            let sep = if marker.starts_with('\\') { '\\' } else { '/' };
            if let Some(rest_idx) = raw[after..].find(sep) {
                return format!("{}{}<user>{}", &raw[..idx], marker, &raw[after + rest_idx..]);
            }
        }
    }
    raw
}

fn classify_lab_error(err: &str) -> &'static str {
    let lower = err.to_ascii_lowercase();
    if lower.contains("canceled") {
        "canceled"
    } else if lower.contains("too long") || lower.contains("timed out") || lower.contains("timeout") {
        "timeout"
    } else if lower.contains("api key") || lower.contains("unauthorized") || lower.contains("401") || lower.contains("403") {
        "auth"
    } else if lower.contains("429") || lower.contains("rate limit") {
        "rate_limit"
    } else if lower.contains("allow paid cloud") {
        "cloud_disabled"
    } else if lower.contains("ollama") {
        "ollama_offline"
    } else if lower.contains("output limit") || lower.contains("incomplete") {
        "max_tokens"
    } else if lower.contains("nothing") || lower.contains("empty") {
        "empty"
    } else {
        "error"
    }
}

fn resolve_paste_target(
    foreground: Option<winput::Target>,
    last_target: Option<winput::Target>,
    launch_target: Option<winput::Target>,
) -> Option<winput::Target> {
    foreground
        .filter(|t| !t.is_ours())
        .or_else(|| last_target.filter(|t| !t.is_ours()))
        .or_else(|| launch_target.filter(|t| !t.is_ours()))
}

fn render_storage_warning_banners(
    ui: &mut Ui,
    p: &Palette,
    warnings: &[String],
    actions: &mut Vec<UiAction>,
) {
    for (idx, msg) in warnings.iter().enumerate() {
        Frame::default()
            .fill(blend(p.surface, p.amber, 0.10))
            .stroke(Stroke::new(1.0_f32, blend(p.surface, p.amber, 0.55)))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui::widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                            actions.push(UiAction::DismissStorageWarning(idx));
                        }
                        let text_w = (ui.available_width() - 8.0).max(120.0);
                        ui.allocate_ui_with_layout(
                            vec2(text_w, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(text_w);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(msg).size(12.5).color(p.amber),
                                    )
                                    .wrap(),
                                );
                            },
                        );
                    });
                });
            });
        ui.add_space(8.0);
    }
}

fn render_crash_recovery_banner(
    ui: &mut Ui,
    p: &Palette,
    crash: &crate::diagnostics::PendingCrashReport,
    actions: &mut Vec<UiAction>,
) {
    let narrow = ui.available_width() < 460.0;
    let summary = if crash.source.is_empty() || crash.source == "unknown" {
        "Draftr closed unexpectedly during your previous session.".to_owned()
    } else {
        format!(
            "Draftr closed unexpectedly during your previous session ({}).",
            crash.source
        )
    };
    Frame::default()
        .fill(blend(p.surface, p.amber, 0.10))
        .stroke(Stroke::new(1.0_f32, blend(p.surface, p.amber, 0.55)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if narrow {
                ui.add(egui::Label::new(RichText::new(summary).size(12.5).strong().color(p.fg)).wrap());
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if ui::widgets::primary_btn(ui, p, "Report crash", true).clicked() {
                        actions.push(UiAction::OpenCrashReport);
                    }
                    if ui::widgets::secondary_btn(ui, p, "Copy report", true).clicked() {
                        actions.push(UiAction::CopyDiagnosticsReport);
                    }
                    if ui::widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                        actions.push(UiAction::DismissCrashBanner);
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui::widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                            actions.push(UiAction::DismissCrashBanner);
                        }
                        if ui::widgets::secondary_btn(ui, p, "Copy report", true).clicked() {
                            actions.push(UiAction::CopyDiagnosticsReport);
                        }
                        if ui::widgets::primary_btn(ui, p, "Report crash", true).clicked() {
                            actions.push(UiAction::OpenCrashReport);
                        }
                        let text_w = (ui.available_width() - 8.0).max(120.0);
                        ui.allocate_ui_with_layout(
                            vec2(text_w, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(text_w);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(summary).size(12.5).strong().color(p.fg),
                                    )
                                    .wrap(),
                                );
                            },
                        );
                    });
                });
            }
        });
    ui.add_space(10.0);
}

fn render_update_banner(
    ui: &mut Ui,
    p: &Palette,
    status: &updater::UpdateSnapshot,
    actions: &mut Vec<UiAction>,
) {
    use crate::updater::UpdatePhase;
    let narrow = ui.available_width() < 460.0;
    match &status.phase {
        UpdatePhase::Available(u) => {
            if status.dismissed_version.as_deref() == Some(u.version.as_str()) {
                return;
            }
            Frame::default()
                .fill(blend(p.surface, p.accent, 0.10))
                .stroke(Stroke::new(1.0_f32, p.accent.gamma_multiply(0.65)))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let summary = if u.notes.is_empty() {
                        format!("Draftr v{} is available.", u.version)
                    } else {
                        format!("Draftr v{} is available — {}", u.version, u.notes)
                    };
                    if narrow {
                        ui.add(egui::Label::new(RichText::new(summary).size(12.5).strong().color(p.fg)).wrap());
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            if ui::widgets::primary_btn(ui, p, "Update & restart", true).clicked() {
                                actions.push(UiAction::InstallAppUpdate);
                            }
                            if ui::widgets::ghost_btn(ui, p, "Later", true).clicked() {
                                actions.push(UiAction::DismissAppUpdate(u.version.clone()));
                            }
                        });
                    } else {
                        ui.horizontal(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui::widgets::ghost_btn(ui, p, "Later", true).clicked() {
                                    actions.push(UiAction::DismissAppUpdate(u.version.clone()));
                                }
                                if ui::widgets::primary_btn(ui, p, "Update & restart", true).clicked() {
                                    actions.push(UiAction::InstallAppUpdate);
                                }
                                let text_w = (ui.available_width() - 8.0).max(120.0);
                                ui.allocate_ui_with_layout(
                                    vec2(text_w, 0.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_width(text_w);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(summary).size(12.5).strong().color(p.fg),
                                            )
                                            .wrap(),
                                        );
                                    },
                                );
                            });
                        });
                    }
                });
            ui.add_space(10.0);
        }
        UpdatePhase::Downloading {
            update,
            downloaded,
            total,
        } => {
            let frac = if *total > 0 {
                (*downloaded as f32 / *total as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let title = format!("Downloading Draftr v{}… ({:.0}%)", update.version, frac * 100.0);
            Frame::default()
                .fill(blend(p.surface, p.accent, 0.08))
                .stroke(Stroke::new(1.0_f32, p.accent.gamma_multiply(0.55)))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if narrow {
                        ui.add(egui::Label::new(RichText::new(title).size(12.5).strong().color(p.fg)).wrap());
                        ui.add_space(4.0);
                        ui.add(egui::ProgressBar::new(frac).desired_height(5.0).fill(p.accent));
                        ui.add_space(6.0);
                        if ui::widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                            actions.push(UiAction::CancelAppUpdate);
                        }
                    } else {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(title).size(12.5).strong().color(p.fg));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui::widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                                    actions.push(UiAction::CancelAppUpdate);
                                }
                            });
                        });
                        ui.add_space(4.0);
                        ui.add(egui::ProgressBar::new(frac).desired_height(5.0).fill(p.accent));
                    }
                });
            ui.add_space(10.0);
        }
        UpdatePhase::ReadyToApply { update, .. } => {
            let msg = format!(
                "Draftr v{} is verified and ready — waiting for current work to finish before restarting.",
                update.version
            );
            Frame::default()
                .fill(blend(p.surface, p.accent, 0.10))
                .stroke(Stroke::new(1.0_f32, p.accent.gamma_multiply(0.65)))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if narrow {
                        ui.add(egui::Label::new(RichText::new(msg).size(12.5).strong().color(p.fg)).wrap());
                        ui.add_space(6.0);
                        if ui::widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                            actions.push(UiAction::CancelAppUpdate);
                        }
                    } else {
                        ui.horizontal(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui::widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                                    actions.push(UiAction::CancelAppUpdate);
                                }
                                let text_w = (ui.available_width() - 8.0).max(120.0);
                                ui.allocate_ui_with_layout(
                                    vec2(text_w, 0.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_width(text_w);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(msg).size(12.5).strong().color(p.fg),
                                            )
                                            .wrap(),
                                        );
                                    },
                                );
                            });
                        });
                    }
                });
            ui.add_space(10.0);
        }
        _ => {}
    }
}

fn nav_pill_sized(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    active: bool,
    full_width: bool,
    font_size: f32,
    pad_x: f32,
) -> egui::Response {
    let fill = if active { p.surface } else { Color32::TRANSPARENT };
    let stroke = if active { Stroke::new(1.0_f32, p.line_soft()) } else { Stroke::NONE };
    let fg = if active { p.fg } else { p.muted };
    let min_w = if full_width { ui.available_width() } else { 0.0 };
    let prev_pad = ui.spacing().button_padding;
    ui.spacing_mut().button_padding = vec2(pad_x, 5.0);
    let b = egui::Button::new(RichText::new(label).size(font_size).color(fg))
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(7))
        .min_size(vec2(min_w, 30.0));
    let resp = ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand);
    ui.spacing_mut().button_padding = prev_pad;
    if active {
        let top_col = Color32::from_white_alpha(if p.dark { 22 } else { 170 });
        ui.painter().line_segment(
            [pos2(resp.rect.left() + 7.0, resp.rect.top() + 0.75), pos2(resp.rect.right() - 7.0, resp.rect.top() + 0.75)],
            Stroke::new(1.0_f32, top_col),
        );
    }
    resp
}

fn parse_assessment_view(val: &Value) -> Option<LabAssessmentView> {
    let snap_half = |n: f64| ((n * 2.0).round() / 2.0) as f32;
    let score = val
        .get("score")
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite() && *n >= 0.0)
        .map(snap_half);
    let gaps: Vec<String> = val
        .get("gaps")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    let mut criteria = Vec::new();
    if let Some(obj) = val.get("criteria").and_then(Value::as_object) {
        for (k, v) in obj {
            if let Some(n) = v.as_f64().filter(|n| n.is_finite() && *n >= 0.0) {
                criteria.push((k.replace('_', " "), snap_half(n)));
            }
        }
    }
    let summary = val
        .get("summary")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| val.get("note").and_then(Value::as_str))
        .unwrap_or("")
        .to_owned();
    let by = val.get("by").and_then(Value::as_str).unwrap_or("").to_owned();
    if score.is_none() && gaps.is_empty() && criteria.is_empty() {
        return None;
    }
    Some(LabAssessmentView {
        score,
        prev_score: None,
        summary,
        gaps,
        criteria,
        by,
    })
}

fn append_block_text(buf: &mut String, incoming: &str) {
    let clean = incoming.trim();
    if clean.is_empty() {
        return;
    }
    if buf.trim().is_empty() {
        *buf = clean.to_owned();
    } else {
        let sep = if buf.ends_with('\n') { "" } else { "\n\n" };
        buf.push_str(sep);
        buf.push_str(clean);
    }
}

fn append_inline_text(buf: &mut String, incoming: &str) {
    let clean = incoming.trim();
    if clean.is_empty() {
        return;
    }
    if buf.trim().is_empty() {
        *buf = clean.to_owned();
    } else {
        if !buf.ends_with(char::is_whitespace) {
            buf.push(' ');
        }
        buf.push_str(clean);
    }
}

fn palette_clip(text: &str, max_chars: usize) -> String {
    let single = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.chars().count() <= max_chars {
        single
    } else {
        let mut out: String = single.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

pub(crate) fn reconcile_startup_stores_at(
    dictionary: &mut DictionaryStore,
    settings: &mut Settings,
    dictionary_io: &std::sync::Mutex<()>,
    dict_path: &std::path::Path,
    settings_path: &std::path::Path,
) -> SetupChecklist {
    if !dictionary.migrated_vocab {
        let was_migrated = dictionary.migrated_vocab;
        let added = crate::dictionary::migrate_from_vocab_csv(dictionary, &settings.vocab);
        if added > 0 || !was_migrated {
            let _io = dictionary_io.lock().unwrap_or_else(|e| e.into_inner());
            if let Ok(_write_lock) = storage::DataWriteLock::acquire() {
                let _ = crate::dictionary::save_to(dict_path, dictionary);
            }
        }
    }
    let mut checklist = SetupChecklist::from_settings(settings);
    let before_vocab = settings.vocab.clone();
    let before_completed = settings.checklist_completed.clone();
    let before_skipped = settings.checklist_skipped.clone();

    let synced_vocab = dictionary.to_vocab_csv_clamped(crate::storage::MAX_VOCAB_BYTES);
    if settings.vocab != synced_vocab {
        settings.vocab = synced_vocab;
    }
    if !dictionary.entries.is_empty() || !settings.snippets.is_empty() {
        checklist.mark_done("dict_or_snippet");
        checklist.sync_to_settings(settings);
    }
    if settings.vocab != before_vocab
        || settings.checklist_completed != before_completed
        || settings.checklist_skipped != before_skipped
    {
        if let Ok(_write_lock) = storage::DataWriteLock::acquire() {
            if let Ok(bytes) = serde_json::to_vec_pretty(settings) {
                let _ = storage::atomic_write(settings_path, &bytes);
            }
        }
    }
    checklist
}

pub(crate) fn update_snippet_at(
    snippets: &mut [crate::snippets::Snippet],
    index: usize,
    trigger: &str,
    expansion: &str,
) -> Result<(), String> {
    if index >= snippets.len() {
        return Err("That snippet no longer exists.".into());
    }
    let mut updated = crate::snippets::validate_snippet(trigger, expansion)?;
    if snippets
        .iter()
        .enumerate()
        .any(|(i, existing)| i != index && crate::snippets::triggers_equal(&existing.trigger, &updated.trigger))
    {
        return Err(format!("A snippet named “{}” already exists.", updated.trigger));
    }
    updated.created_unix = snippets[index].created_unix;
    updated.use_count = snippets[index].use_count;
    snippets[index] = updated;
    Ok(())
}

fn format_hotkey_label(val: &str) -> String {
    winput::hotkey_label(val)
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let dir = PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into())).join("Fonts");
    let read = |names: &[&str]| names.iter().find_map(|n| std::fs::read(dir.join(n)).ok());
    let base: Vec<String> = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut prop = base.clone();
    if let Some(b) = read(&["segoeui.ttf", "SegUIVar.ttf"]) {
        fonts.font_data.insert("ui".into(), Arc::new(FontData::from_owned(b)));
        prop.insert(0, "ui".into());
    }
    let mut semi = prop.clone();
    if let Some(b) = read(&["seguisb.ttf", "segoeuib.ttf"]) {
        fonts.font_data.insert("ui-semibold".into(), Arc::new(FontData::from_owned(b)));
        semi.insert(0, "ui-semibold".into());
    }
    let mut humanist = semi.clone();
    if let Some(b) = read(&["seguisb.ttf", "Candarab.ttf", "Candara.ttf"]) {
        fonts.font_data.insert("humanist".into(), Arc::new(FontData::from_owned(b)));
        humanist.insert(0, "humanist".into());
    }
    let mut serif = prop.clone();
    if let Some(b) = read(&["georgia.ttf", "cambria.ttc", "times.ttf"]) {
        fonts.font_data.insert("serif".into(), Arc::new(FontData::from_owned(b)));
        serif.insert(0, "serif".into());
    }
    let mut transcript = prop.clone();
    if let Some(b) = read(&["segoeui.ttf", "Candara.ttf"]) {
        fonts.font_data.insert("lantern-transcript".into(), Arc::new(FontData::from_owned(b)));
        transcript.insert(0, "lantern-transcript".into());
    }
    let mut brand = humanist.clone();
    fonts.font_data.insert(
        "sora-semibold".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Sora-SemiBold.ttf"
        ))),
    );
    brand.insert(0, "sora-semibold".into());
    fonts.families.insert(FontFamily::Name("lantern-transcript".into()), transcript);
    fonts.families.insert(FontFamily::Proportional, prop);
    fonts.families.insert(FontFamily::Name("semibold".into()), semi);
    fonts.families.insert(FontFamily::Name("humanist".into()), humanist);
    fonts.families.insert(FontFamily::Name("brand".into()), brand);
    fonts.families.insert(FontFamily::Name("serif".into()), serif);
    ctx.set_fonts(fonts);
}

fn sync_meeting_ui_from_core(
    meeting_ui: &mut MeetingUiState,
    last_notes_ver: &mut Option<u64>,
    core: &Core,
) {
    let snap = core.meeting_typed_snapshot(*last_notes_ver);
    meeting_ui.active = snap.active;
    meeting_ui.summarizing = snap.transcribing;
    meeting_ui.elapsed_secs = snap.elapsed_secs;
    if !snap.status.is_empty() {
        meeting_ui.status_text = snap.status;
    } else if !snap.loopback_warning.is_empty() {
        meeting_ui.status_text = snap.loopback_warning;
    } else if !meeting_ui.active && !meeting_ui.summarizing {
        meeting_ui.status_text.clear();
    }
    if let Some(notes) = snap.notes {
        meeting_ui.notes = notes;
        *last_notes_ver = Some(snap.notes_ver);
    }
}

fn upsert_favorite(
    favorites: &mut Vec<Favorite>,
    name: &str,
    draft: &str,
    when: String,
) -> Option<bool> {
    let text = draft.trim().to_owned();
    if text.is_empty() {
        return None;
    }
    let label = if name.trim().is_empty() {
        text.split_whitespace().take(6).collect::<Vec<_>>().join(" ")
    } else {
        name.trim().to_owned()
    };
    if label.is_empty() {
        return None;
    }
    let norm = label.trim().to_ascii_lowercase();
    if let Some(existing) = favorites
        .iter_mut()
        .find(|f| f.name.trim().to_ascii_lowercase() == norm)
    {
        existing.name = label;
        existing.text = text;
        existing.when = when;
        Some(true)
    } else {
        favorites.insert(0, Favorite { name: label, text, when, uses: 0 });
        Some(false)
    }
}

fn save_favorite_with(
    favorites: &mut Vec<Favorite>,
    name: &str,
    draft: &str,
    when: String,
    preview: bool,
    save: impl FnOnce(&[Favorite]) -> std::io::Result<()>,
) -> Result<Option<bool>, String> {
    let mut candidate = favorites.clone();
    let Some(updated) = upsert_favorite(&mut candidate, name, draft, when) else {
        return Ok(None);
    };
    if !preview {
        save(&candidate).map_err(|e| format!("Could not save favorite: {e}"))?;
    }
    *favorites = candidate;
    Ok(Some(updated))
}

fn delete_favorite_with(
    favorites: &mut Vec<Favorite>,
    idx: usize,
    preview: bool,
    save: impl FnOnce(&[Favorite]) -> std::io::Result<()>,
) -> Result<bool, String> {
    if idx >= favorites.len() {
        return Ok(false);
    }
    let mut candidate = favorites.clone();
    candidate.remove(idx);
    if !preview {
        save(&candidate).map_err(|e| format!("Could not remove favorite: {e}"))?;
    }
    *favorites = candidate;
    Ok(true)
}

fn should_hide_on_close(has_tray: bool, preview: bool) -> bool {
    has_tray && !preview
}

#[cfg(test)]
mod close_policy_tests {
    use super::{
        delete_favorite_with, desk_nav_metrics, parse_assessment_view, save_favorite_with,
        should_hide_on_close, sync_meeting_ui_from_core, upsert_favorite,
    };
    use crate::engine::{Core, UiEvent};
    use crate::storage::{Favorite, Settings};
    use crate::ui::{MeetingUiState, SettingsSection};
    use serde_json::json;

    #[test]
    fn window_close_hides_to_tray_by_default_unless_preview_or_no_tray() {
        assert!(should_hide_on_close(true, false));
        assert!(!should_hide_on_close(false, false));
        assert!(!should_hide_on_close(true, true));
        assert!(!should_hide_on_close(false, true));
    }

    #[test]
    fn desk_nav_metrics_compacts_cleanly_at_narrow_widths() {
        let wide = desk_nav_metrics(920.0);
        assert!(wide.show_wordmark);

        let mid = desk_nav_metrics(620.0);
        assert!(!mid.show_wordmark);
        assert!(!mid.show_wordmark);

        let narrow = desk_nav_metrics(480.0);
        assert!(!narrow.show_wordmark);
        assert!(!narrow.show_wordmark);
        assert!(narrow.pad_x < wide.pad_x);
        assert!(narrow.btn_pad_x < wide.btn_pad_x);
    }

    #[test]
    fn parse_assessment_view_accepts_float_scores_and_criteria() {
        let raw = json!({
            "score": 8.5,
            "criteria": {
                "clarity": 4.5,
                "constraints": 3.5
            },
            "gaps": ["Add output format"],
            "note": "Strong start",
            "by": "qwen3.5:2b"
        });
        let parsed = parse_assessment_view(&raw).expect("float assessment should parse");
        assert_eq!(parsed.score, Some(8.5));
        assert_eq!(parsed.gaps, vec!["Add output format"]);
        assert_eq!(parsed.summary, "Strong start");
        assert_eq!(parsed.by, "qwen3.5:2b");
        assert!(parsed.criteria.iter().any(|(k, v)| k == "clarity" && *v == 4.5));
        assert!(parsed.criteria.iter().any(|(k, v)| k == "constraints" && *v == 3.5));
    }

    #[test]
    fn sync_meeting_ui_uses_typed_snapshot_and_updates_notes_only_on_version_change() {
        let (core, _) = Core::new(Settings::default(), true);
        let mut ui = MeetingUiState::default();
        let mut last_ver = None;

        // First sync fetches the initial notes and records notes_ver = 0.
        sync_meeting_ui_from_core(&mut ui, &mut last_ver, &core);
        assert_eq!(last_ver, Some(0));
        assert_eq!(ui.notes.len(), 1);
        let sample_id = ui.notes[0].id;

        // Mutating local ui.notes without changing core.notes_ver proves a second sync
        // skips re-cloning / overwriting notes when the version matches.
        ui.notes[0].title = "Sentinel".into();
        sync_meeting_ui_from_core(&mut ui, &mut last_ver, &core);
        assert_eq!(last_ver, Some(0));
        assert_eq!(ui.notes[0].title, "Sentinel");

        // Deleting a note bumps notes_ver and refreshes ui.notes.
        assert!(core.delete_meeting(sample_id));
        sync_meeting_ui_from_core(&mut ui, &mut last_ver, &core);
        assert_eq!(last_ver, Some(1));
        assert!(ui.notes.is_empty());

        // Canceling during summarization clears summarizing + meeting_active cleanly.
        {
            let mut m = core.meeting.lock().unwrap();
            m.transcribing = true;
            m.status = "Summarizing…".into();
        }
        sync_meeting_ui_from_core(&mut ui, &mut last_ver, &core);
        assert!(ui.summarizing);
        assert!(core.meeting_active());

        core.cancel_meeting();
        sync_meeting_ui_from_core(&mut ui, &mut last_ver, &core);
        assert!(!ui.summarizing);
        assert!(!core.meeting_active());
        assert_eq!(ui.status_text, "Summarization canceled.");
    }

    #[test]
    fn upsert_favorite_deduplicates_normalized_name_and_rejects_empty_draft() {
        let mut favs = vec![Favorite {
            name: "Daily Standup".into(),
            text: "Old template".into(),
            when: "2026-11-24 09:00".into(),
            uses: 7,
        }];
        assert_eq!(upsert_favorite(&mut favs, "New", "   ", "2026-11-25 10:00".into()), None);
        assert_eq!(favs.len(), 1);

        // Updating with different casing / surrounding spaces updates in place and keeps `uses`.
        assert_eq!(
            upsert_favorite(
                &mut favs,
                "  daily standup  ",
                "Updated standup template",
                "2026-11-25 10:05".into()
            ),
            Some(true)
        );
        assert_eq!(favs.len(), 1);
        assert_eq!(favs[0].name, "daily standup");
        assert_eq!(favs[0].text, "Updated standup template");
        assert_eq!(favs[0].uses, 7);

        // Distinct name inserts at front with uses = 0.
        assert_eq!(
            upsert_favorite(&mut favs, "Bug Triage", "Repro steps", "2026-11-25 10:10".into()),
            Some(false)
        );
        assert_eq!(favs.len(), 2);
        assert_eq!(favs[0].name, "Bug Triage");
    }

    #[test]
    fn save_and_delete_favorite_preserve_state_on_disk_error() {
        let mut favs = vec![Favorite {
            name: "Standup".into(),
            text: "Original text".into(),
            when: "2026-11-24 09:00".into(),
            uses: 3,
        }];

        // Save error leaves favorites unchanged and returns Err (not success).
        let err = save_favorite_with(
            &mut favs,
            "Standup",
            "Updated text",
            "2026-11-25 10:00".into(),
            false,
            |_| Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "disk full")),
        )
        .unwrap_err();
        assert!(err.contains("Could not save favorite"));
        assert!(err.contains("disk full"));
        assert_eq!(favs.len(), 1);
        assert_eq!(favs[0].text, "Original text");

        // Save success commits the update.
        let updated = save_favorite_with(
            &mut favs,
            "Standup",
            "Updated text",
            "2026-11-25 10:01".into(),
            false,
            |cand| {
                assert_eq!(cand[0].text, "Updated text");
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(updated, Some(true));
        assert_eq!(favs[0].text, "Updated text");

        // Delete error leaves favorites unchanged and returns Err.
        let del_err = delete_favorite_with(&mut favs, 0, false, |_| {
            Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "read-only"))
        })
        .unwrap_err();
        assert!(del_err.contains("read-only"));
        assert_eq!(favs.len(), 1);

        // Delete success removes the item.
        let removed = delete_favorite_with(&mut favs, 0, false, |cand| {
            assert!(cand.is_empty());
            Ok(())
        })
        .unwrap();
        assert!(removed);
        assert!(favs.is_empty());
    }

    #[test]
    fn models_event_carries_reachability_even_with_zero_models() {
        let mut ollama_available = false;
        let mut models = Vec::new();
        let apply = |avail: &mut bool, list: &mut Vec<String>, ev: UiEvent| {
            if let UiEvent::Models { models: m, available } = ev {
                *avail = available;
                *list = m;
            }
        };

        // Reachable Ollama with 0 installed models must preserve available=true.
        apply(
            &mut ollama_available,
            &mut models,
            UiEvent::Models {
                models: Vec::new(),
                available: true,
            },
        );
        assert!(ollama_available);
        assert!(models.is_empty());

        // Reachable with installed models populates list and keeps available=true.
        apply(
            &mut ollama_available,
            &mut models,
            UiEvent::Models {
                models: vec!["qwen3.5:2b".into()],
                available: true,
            },
        );
        assert!(ollama_available);
        assert_eq!(models, vec!["qwen3.5:2b"]);

        // Unreachable Ollama sets available=false and clears models.
        apply(
            &mut ollama_available,
            &mut models,
            UiEvent::Models {
                models: Vec::new(),
                available: false,
            },
        );
        assert!(!ollama_available);
        assert!(models.is_empty());

        // Dead learned preferences keyword removed from Prompt Lab settings section.
        assert!(!SettingsSection::PromptLab.keywords().contains("learned"));
    }

    fn test_profile(label: &str) -> std::path::PathBuf {
        let suffix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "draftr-app-test-{label}-{}-{suffix}",
            std::process::id()
        ));
        std::fs::create_dir(&path).unwrap();
        path
    }

    fn remove_test_profile(path: &std::path::Path) {
        let _ = std::fs::remove_file(path.join("workspace.json"));
        let _ = std::fs::remove_dir(path);
    }

    fn make_test_app(profile: &std::path::Path) -> super::DraftrApp {
        make_test_app_on_page(profile, super::Page::Lab)
    }

    fn make_test_app_on_page(profile: &std::path::Path, page: super::Page) -> super::DraftrApp {
        let settings = Settings::default();
        let settings_ui = crate::ui::SettingsUiState {
            claude_model_input: settings.claude_model.clone(),
            openai_model_input: settings.openai_model.clone(),
            gemini_model_input: settings.gemini_model.clone(),
            assistant_live_model_input: settings.assistant_live_model.clone(),
            gemini_live_custom_voice_input: settings.assistant_live_voice.clone(),
            zonos_url_input: settings.assistant_zonos_url.clone(),
            toolbox_path_input: settings.toolbox_file_path.clone(),
            ..Default::default()
        };
        let (core, rx) = Core::new(settings.clone(), true);
        let workspace = crate::workspace::Workspace::load(profile);
        let mut app = super::DraftrApp {
            core,
            rx,
            workspace,
            installer: std::sync::Arc::new(crate::models::InstallManager::new()),
            benchmarker: std::sync::Arc::new(crate::models::BenchmarkManager::new()),
            updater: std::sync::Arc::new(crate::updater::UpdateManager::new()),
            saved: settings.clone(),
            applied: None,
            last_layout: settings.layout,
            last_min_size_key: None,
            settings,
            page,
            last_writing_page: if page.is_writing_tool() { page } else { super::Page::Transforms },
            history: Vec::new(),
            favorites: Vec::new(),
            retained: Vec::new(),
            retained_ids: Vec::new(),
            next_retained_id: 1,
            workspace_retained: Vec::new(),
            dictate_ui: crate::ui::DictateUiState::default(),
            focused_draftr_field: super::FocusedDraftrField::None,
            show_how: false,
            recent_open: true,
            lab_ui: crate::ui::LabUiState::default(),
            lab_edit_id: 0,
            lab_draft_dirty: None,
            lab_draft_save_error: None,
            pending_claude_model: None,
            active_lab_job: None,
            lab_test_dispatches: None,
            lab_app_context: None,
            lab_metrics: std::collections::VecDeque::new(),
            storage_warnings: Vec::new(),
            cached_vocab_suggestions: None,
            cached_history_stats: None,
            cached_disk_models: None,
            cached_model_status: None,
            last_cleanup_install_run_id: 0,
            cached_api_keys: (false, false, false),
            cached_elevenlabs_key: false,
            assistant_reply: None,
            was_window_focused: true,
            cached_data_dir_label: "Preview profile".into(),
            cached_diagnostics_summary: None,
            pending_crash: None,
            diagnostics_disk_dirty: false,
            file_import: crate::engine::FileImportSnapshot::default(),
            last_file_import_ver: 0,
            file_picker_rx: None,
            toolbox_file_picker_rx: None,
            lab_folder_picker_rx: None,
            lab_project_index: None,
            lab_project_scan_gen: 0,
            meeting_ui: MeetingUiState::default(),
            last_meeting_notes_ver: None,
            history_ui: crate::ui::HistoryUiState::default(),
            settings_ui,
            tone_comparison_job: None,
            hotkey_modal: crate::ui::HotkeyModalState::default(),
            hotkey_lease: None,
            lease_count: 0,
            dictionary: crate::dictionary::DictionaryStore::default(),
            folders: crate::scratchpad::FolderStore::default(),
            scratchpad: crate::scratchpad::ScratchpadStore::default(),
            tasks_store: crate::tasks::TaskStore::default(),
            unified_tasks: Vec::new(),
            transforms: crate::transforms::TransformStore::default(),
            scratchpad_transform: None,
            transform_run: crate::engine::TransformRunState::default(),
            last_transform_run_ver: 0,
            style_profile: crate::style_profile::StyleProfileStore::default(),
            style_profile_path: None,
            insights_report: crate::insights::InsightsSnapshot::default(),
            insights_dirty: true,
            voice_profile_dirty: true,
            insights_computed_date: Some(super::current_date_key()),
            voice_profile: crate::voice_profile::VoiceProfile::default(),
            voice_profile_cache: crate::voice_profile::VoiceProfileCache::default(),
            meeting_templates: crate::meeting_qa::builtin_templates(),
            meeting_skills: crate::meeting_qa::builtin_skills(),
            meeting_qa: crate::engine::MeetingQaState::default(),
            local_llm_status: crate::local_llm::supervisor().status(),
            installed_local_llm_ids: std::collections::HashSet::new(),
            vibe_stats: crate::vibe_code::VibeIndexStats::default(),
            deeplink_os_registered: false,
            capture_excluded_applied: None,
            insights_ui: crate::ui::InsightsUiState::default(),
            scratchpad_ui: crate::ui::ScratchpadUiState::default(),
            tasks_ui: crate::ui::TasksUiState::default(),
            transforms_ui: crate::ui::TransformsUiState::default(),
            dictionary_ui: crate::ui::DictionaryUiState::default(),
            help_ui: crate::ui::HelpUiState::default(),
            call_banner: crate::ui::CallBannerState::default(),
            desk_more_open: false,
            compact_more_open: false,
            tour_state: crate::tour::TourState::default(),
            tour_registry: crate::tour::TourRegistry::new(),
            checklist: crate::tour::SetupChecklist::default(),
            mic_quiz: crate::tour::MicQuizState::default(),
            mic_quiz_monitor: None,
            last_frame_time: None,
            skill_rx: None,
            narrative_rx: None,
            call_detect_shared: std::sync::Arc::new(std::sync::Mutex::new(
                super::CallDetectShared::default(),
            )),
            call_detect_stop: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            draft_change_stamp: 0,
            launch_target: None,
            palette_open: false,
            palette_query: String::new(),
            palette_selected: 0,
            palette_last_query: String::new(),
            levels: std::collections::VecDeque::new(),
            models: Vec::new(),
            ollama_available: false,
            models_refresh_rx: None,
            models_refreshing: false,
            was_voice_ai_open: false,
            was_voice_modal_2_open: false,
            mics: Vec::new(),
            ui_check: None,
            ui_check_step_idx: 0,
            screenshot: None,
            frames: 0,
            shot_requested: false,
            toast: None,
            snap: super::Snap {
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
            snap_hands_free: false,
            demo_recording: false,
            demo_lantern: false,
            demo_score_tooltip: false,
            lantern: crate::lantern::State::default(),
            lantern_animation: false,
            last_anim_check: std::time::Instant::now(),
            last_frame_instant: None,
            prev_esc_down: false,
            hwnd: 0,
            #[cfg(windows)]
            windows_icon: None,
            tray: None,
            quitting: false,
            hide_test: None,
            show_mode_picker: false,
            show_whats_new: false,
            whats_new_slide: 0,
            pending_start_hidden: false,
        };
        app.sync_lab_ui();
        app
    }

    #[test]
    fn debounced_draft_and_claude_model_flush_before_actions_and_on_blur() {
        let path = test_profile("debounce-flush");
        let mut app = make_test_app(&path);
        let ctx = eframe::egui::Context::default();

        // Typing sets dirty state without immediately committing to workspace.
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::LabDraftChanged("Hello debounced draft".into())],
        );
        assert!(app.lab_draft_dirty.is_some());
        assert_eq!(app.workspace.call("get_lab", &[]).unwrap()["text"], "");
        assert_eq!(app.lab_ui.saved_note, "Unsaved edits…");

        // Blur flushes draft to workspace and updates saved_note.
        app.handle_actions(&ctx, vec![crate::ui::UiAction::LabDraftBlurred]);
        assert!(app.lab_draft_dirty.is_none());
        assert_eq!(
            app.workspace.call("get_lab", &[]).unwrap()["text"],
            "Hello debounced draft"
        );
        assert_eq!(app.lab_ui.saved_note, "Saved locally");

        // Claude model validation rejects incomplete input and debounces valid input until flush.
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::SetClaudeModel("claude-".into())],
        );
        assert!(app.settings_ui.claude_model_error.is_some());
        assert!(app.pending_claude_model.is_none());

        let prev_model = app.settings.claude_model.clone();
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::SetClaudeModel("  claude-sonnet-4-5  ".into())],
        );
        assert!(app.settings_ui.claude_model_error.is_none());
        assert!(app.pending_claude_model.is_some());
        assert_eq!(app.settings.claude_model, prev_model);

        app.handle_actions(&ctx, vec![crate::ui::UiAction::FlushClaudeModel]);
        assert!(app.pending_claude_model.is_none());
        assert_eq!(app.settings.claude_model, "claude-sonnet-4-5");

        remove_test_profile(&path);
    }

    #[test]
    fn to_workspace_stamp_mismatch_and_read_only_route_to_recovery_without_splicing() {
        let path = test_profile("to-workspace-retain");
        let mut app = make_test_app(&path);
        let ctx = eframe::egui::Context::default();

        app.handle_actions(
            &ctx,
            vec![
                crate::ui::UiAction::LabDraftChanged("Base draft".into()),
                crate::ui::UiAction::LabDraftBlurred,
            ],
        );
        let captured = (app.workspace.context(), app.draft_change_stamp);

        // User edits again after dictation started -> stamp mismatches.
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::LabDraftChanged("Base draft edited".into())],
        );
        app.core.emit(UiEvent::ToWorkspace {
            text: "Late dictation".into(),
            draft: Some(captured),
            app_label: Some("VS Code".into()),
            target_is_ours: false,
        });
        app.drain_events();

        assert_eq!(app.lab_ui.draft, "Base draft edited");
        assert!(app.lab_app_context.is_none());
        assert_eq!(app.workspace_retained.len(), 1);
        assert_eq!(app.workspace_retained[0].1, "Late dictation");

        // Matching stamp accepts dictation and captures sanitized external app_label.
        let matching = (app.workspace.context(), app.draft_change_stamp);
        app.core.emit(UiEvent::ToWorkspace {
            text: "Appended dictation".into(),
            draft: Some(matching),
            app_label: Some("VS Code".into()),
            target_is_ours: false,
        });
        app.drain_events();
        assert_eq!(app.lab_ui.draft, "Base draft edited\n\nAppended dictation");
        assert_eq!(app.lab_app_context.as_deref(), Some("VS Code"));

        remove_test_profile(&path);

        // Read-only workspace must retain dictation rather than splicing into lab_ui.draft.
        let ro_path = test_profile("to-workspace-ro");
        std::fs::write(ro_path.join("workspace.json"), "{corrupt").unwrap();
        let mut ro_app = make_test_app(&ro_path);
        assert!(ro_app.workspace.is_read_only());
        ro_app.lab_ui.draft = "Unsaved local editor text".into();
        let ro_match = (ro_app.workspace.context(), ro_app.draft_change_stamp);
        ro_app.core.emit(UiEvent::ToWorkspace {
            text: "Dictation in read-only".into(),
            draft: Some(ro_match),
            app_label: None,
            target_is_ours: false,
        });
        ro_app.drain_events();
        assert_eq!(ro_app.lab_ui.draft, "Unsaved local editor text");
        assert_eq!(ro_app.workspace_retained.len(), 1);
        assert_eq!(ro_app.workspace_retained[0].1, "Dictation in read-only");
        remove_test_profile(&ro_path);
    }

    #[test]
    fn lab_actions_pass_checked_args_bump_stamps_and_respect_preview_guard() {
        let path = test_profile("actions-preview");
        let mut app = make_test_app(&path);
        let ctx = eframe::egui::Context::default();

        // Populate draft and verify `draft_pass`, `rebuild`, and `feedback` pass checked args
        // (in preview mode, begin_local succeeds and run_workspace_stage safely finishes without network).
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::LabDraftChanged("Draft v1".into())],
        );

        for action in [
            crate::ui::UiAction::LabEngineer {
                selected_gaps: vec!["Add explicit output format".into()],
                note: "Make it concise".into(),
            },
            crate::ui::UiAction::LabRewriteScratch,
            crate::ui::UiAction::LabScoreDraft,
        ] {
            app.handle_actions(&ctx, vec![action]);
            assert!(!app.workspace.busy(), "preview guard must clear active local job");
            assert!(app.lab_ui.busy_label.is_empty());
            assert_eq!(
                app.lab_ui.error.as_deref(),
                Some("Sample mode skips AI model requests.")
            );
        }

        // Verify LocalSuggestion failure keeps user custom notes intact.
        app.lab_ui.custom_annotations = vec!["Preserve Rust code fences.".into()];
        app.lab_ui.annotation_draft = "Keep under 200 words.".into();
        let err_id = 777;
        app.active_lab_job = Some(super::ActiveLabJob {
            id: err_id,
            stage: crate::workspace::StageKind::Engineer,
            provider: crate::storage::PromptProvider::Local,
            model: "qwen3.5:2b".into(),
            started_at: std::time::Instant::now(),
            cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            stream_chars: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            json_output: false,
        });
        app.core.emit(UiEvent::LocalSuggestion {
            id: err_id,
            result: Err("Model unavailable.".into()),
            model: "qwen3.5:2b".into(),
            draft_stamp: app.draft_change_stamp,
        });
        app.drain_events();
        assert_eq!(app.lab_ui.custom_annotations, vec!["Preserve Rust code fences."]);
        assert_eq!(app.lab_ui.annotation_draft, "Keep under 200 words.");

        // Create second revision and verify LabSelectRevision bumps draft_change_stamp & cancels active token.
        assert!(app.workspace.accept_dictation("More text", app.workspace.context()));
        app.sync_lab_ui();
        assert_eq!(app.lab_ui.revisions.len(), 2);

        let cancel_flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        app.active_lab_job = Some(super::ActiveLabJob {
            id: 999,
            stage: crate::workspace::StageKind::Assess,
            provider: crate::storage::PromptProvider::Local,
            model: "qwen3.5:2b".into(),
            started_at: std::time::Instant::now(),
            cancel: cancel_flag.clone(),
            stream_chars: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            json_output: true,
        });
        let stamp_before_rev = app.draft_change_stamp;
        app.handle_actions(&ctx, vec![crate::ui::UiAction::LabSelectRevision(0)]);
        assert_ne!(app.draft_change_stamp, stamp_before_rev);
        assert!(cancel_flag.load(std::sync::atomic::Ordering::Acquire));
        assert_eq!(app.lab_ui.draft, "Draft v1");

        // Archive current draft via LabNewDraft, then verify LabRestoreArchived bumps stamp and clears notes.
        app.handle_actions(&ctx, vec![crate::ui::UiAction::LabNewDraft]);
        assert!(app.lab_ui.custom_annotations.is_empty());
        assert!(app.lab_ui.annotation_draft.is_empty());
        let archived_id = app.lab_ui.archived[0].id.clone();
        app.lab_ui.custom_annotations = vec!["Temp note".into()];
        let stamp_before_restore = app.draft_change_stamp;
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::LabRestoreArchived(archived_id)],
        );
        assert_ne!(app.draft_change_stamp, stamp_before_restore);
        assert_eq!(app.lab_ui.draft, "Draft v1");
        assert!(app.lab_ui.custom_annotations.is_empty());

        remove_test_profile(&path);
    }

    #[test]
    fn paste_target_filters_ours_and_diagnostics_redacts_user_path() {
        let external = crate::winput::Target::fixture();
        assert_eq!(super::resolve_paste_target(None, None, Some(external)), Some(external));
        assert_eq!(super::resolve_paste_target(None, Some(external), None), Some(external));

        let redacted = super::redacted_data_dir_label(std::path::Path::new(
            r"C:\Users\alice\AppData\Roaming\Draftr",
        ));
        assert!(!redacted.contains("alice"), "path leaked username: {redacted}");

        assert_eq!(super::classify_lab_error("Request canceled."), "canceled");
        assert_eq!(
            super::classify_lab_error("The local model took too long."),
            "timeout"
        );
        assert_eq!(
            super::classify_lab_error("Gemini reached its output limit before finishing."),
            "max_tokens"
        );
    }

    #[test]
    fn save_lab_text_failure_preserves_unsaved_edits_and_surfaces_error() {
        let path = test_profile("save-failure-preserve");
        let mut app = make_test_app(&path);
        let ctx = eframe::egui::Context::default();

        // Seed a valid saved draft first.
        app.handle_actions(
            &ctx,
            vec![
                crate::ui::UiAction::LabDraftChanged("Saved base draft".into()),
                crate::ui::UiAction::LabDraftBlurred,
            ],
        );
        app.flush_lab_edits();
        assert_eq!(app.workspace.call("get_lab", &[]).unwrap()["text"], "Saved base draft");

        // Oversized (> 1 MiB) draft edit fails `set_text`, sets error, and is preserved across flush + sync_lab_ui.
        let oversized_draft = "x".repeat(super::MAX_LAB_TEXT_BYTES + 1);
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::LabDraftChanged(oversized_draft.clone())],
        );
        app.flush_lab_edits();
        app.sync_lab_ui();
        assert_eq!(app.lab_ui.draft, oversized_draft);
        assert_eq!(app.workspace.call("get_lab", &[]).unwrap()["text"], "Saved base draft");
        assert_ne!(app.lab_ui.saved_note, "Saved locally");
        assert!(app.lab_ui.assessment_stale);
        assert!(
            app.lab_ui
                .error
                .as_deref()
                .is_some_and(|e| e.contains("1 MiB")),
            "expected 1 MiB save error, got {:?}",
            app.lab_ui.error
        );

        // Stage actions block cleanly with the save-failure message until resolved.
        app.lab_ui.error = None;
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::LabEngineer {
                selected_gaps: Vec::new(),
                note: String::new(),
            }],
        );
        assert!(
            app.lab_ui
                .error
                .as_deref()
                .is_some_and(|e| e.contains("1 MiB"))
        );

        // Subsequent valid save clears the unsaved guard and error.
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::LabDraftChanged("Recovered valid draft".into())],
        );
        app.flush_lab_edits();
        app.sync_lab_ui();
        assert_eq!(app.lab_ui.draft, "Recovered valid draft");
        assert!(app.lab_draft_save_error.is_none());
        assert!(app.lab_ui.error.is_none());
        assert_eq!(app.lab_ui.saved_note, "Saved locally");

        // Explicit draft switch (`LabNewDraft`) clears a failed-save guard too.
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::LabDraftChanged(oversized_draft)],
        );
        app.flush_lab_edits();
        assert!(app.lab_draft_save_error.is_some());
        app.handle_actions(&ctx, vec![crate::ui::UiAction::LabNewDraft]);
        assert!(app.lab_draft_save_error.is_none());
        assert!(app.lab_ui.draft.is_empty());
        assert!(app.lab_ui.error.is_none());

        remove_test_profile(&path);
    }

    #[test]
    fn lab_engineer_and_trigger_lab_stage_surface_recording_and_read_only_errors() {
        let path = test_profile("stage-errors");
        let mut app = make_test_app(&path);
        let ctx = eframe::egui::Context::default();

        app.handle_actions(
            &ctx,
            vec![
                crate::ui::UiAction::LabDraftChanged("Prompt to improve".into()),
                crate::ui::UiAction::LabDraftBlurred,
            ],
        );
        app.flush_lab_edits();

        // Active recording blocks Prompt Lab stage requests cleanly.
        app.core.shared.lock().unwrap().phase = crate::engine::Phase::Recording;
        let expected_rec = "Finish the active recording first.";
        for action in [
            crate::ui::UiAction::LabEngineer {
                selected_gaps: Vec::new(),
                note: "Tighten tone".into(),
            },
            crate::ui::UiAction::LabRewriteScratch,
            crate::ui::UiAction::LabScoreDraft,
        ] {
            app.lab_ui.error = None;
            app.handle_actions(&ctx, vec![action]);
            assert_eq!(app.lab_ui.error.as_deref(), Some(expected_rec));
        }
        app.core.shared.lock().unwrap().phase = crate::engine::Phase::Idle;

        remove_test_profile(&path);

        // Read-only workspace surfaces explicit read-only error for LabEngineer and trigger_lab_stage.
        let ro_path = test_profile("stage-errors-ro");
        std::fs::write(ro_path.join("workspace.json"), "{corrupt").unwrap();
        let mut ro_app = make_test_app(&ro_path);
        assert!(ro_app.workspace.is_read_only());
        ro_app.lab_ui.draft = "Unsaved local draft".into();

        let expected_ro = "Prompt Lab is read-only until draft recovery is resolved.";
        for action in [
            crate::ui::UiAction::LabEngineer {
                selected_gaps: Vec::new(),
                note: "Make shorter".into(),
            },
            crate::ui::UiAction::LabRewriteScratch,
            crate::ui::UiAction::LabScoreDraft,
        ] {
            ro_app.lab_ui.error = None;
            ro_app.handle_actions(&ctx, vec![action]);
            assert_eq!(ro_app.lab_ui.error.as_deref(), Some(expected_ro));
        }
        ro_app
            .retained
            .push(("Recoverable prompt".into(), "test".into()));
        ro_app.lab_ui.error = None;
        ro_app.handle_actions(&ctx, vec![crate::ui::UiAction::LabLoadRetained(0)]);
        assert_eq!(
            ro_app.retained.len(),
            1,
            "failed recovery load in read-only workspace must preserve retained item"
        );
        assert_eq!(
            ro_app.lab_ui.error.as_deref(),
            Some("Prompt Lab is read-only; edits stay in this session until recovery is resolved.")
        );

        remove_test_profile(&ro_path);
    }

    #[test]
    fn claude_model_blur_frame_does_not_flicker_back_to_pre_debounce_value() {
        let path = test_profile("claude-blur-no-flicker");
        let mut app = make_test_app(&path);
        app.page = super::Page::Settings;
        app.settings_ui.section = crate::ui::SettingsSection::PromptLab;
        app.settings.claude_model = "claude-haiku-5-5".into();
        app.settings_ui.claude_model_input = "claude-sonnet-4-5".into();
        app.pending_claude_model = Some((
            "claude-sonnet-4-5".into(),
            super::DebouncedEdit::new(std::time::Instant::now()),
        ));

        let ctx = eframe::egui::Context::default();
        let mut fonts = eframe::egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&eframe::egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        fonts
            .families
            .insert(eframe::egui::FontFamily::Name("semibold".into()), prop.clone());
        fonts
            .families
            .insert(eframe::egui::FontFamily::Name("humanist".into()), prop.clone());
        fonts
            .families
            .insert(eframe::egui::FontFamily::Name("serif".into()), prop.clone());
        fonts.families.insert(
            eframe::egui::FontFamily::Name("lantern-transcript".into()),
            prop,
        );
        ctx.set_fonts(fonts.clone());
        let claude_id = eframe::egui::Id::new("settings_claude_model");
        let raw_input = eframe::egui::RawInput {
            screen_rect: Some(eframe::egui::Rect::from_min_size(
                eframe::egui::Pos2::ZERO,
                eframe::egui::vec2(1024.0, 768.0),
            )),
            ..Default::default()
        };
        let p = app.settings.theme.palette();
        let update_status = app.updater.snapshot();
        let view = crate::ui::UiView {
            snap: &app.snap,
            levels: &app.levels,
            history: &app.history,
            favorites: &app.favorites,
            models: &app.models,
            mics: &app.mics,
            update_status: &update_status,
            hotkey_display: "",
            ..crate::ui::make_test_view(super::Page::Settings, &app.settings)
        };
        // Frame 1: render with focus on `settings_claude_model` so `was_focused` is recorded.
        let _ = ctx.run(raw_input.clone(), |ctx| {
            ctx.memory_mut(|m| m.request_focus(claude_id));
            let mut actions = Vec::new();
            eframe::egui::CentralPanel::default().show(ctx, |ui| {
                crate::ui::settings::render_settings(ui, &p, &view, &mut app.settings_ui, &mut actions);
            });
            assert!(ctx.memory(|m| m.has_focus(claude_id)));
        });
        // Frame 2: surrender focus at the start of the blur frame and render before FlushClaudeModel runs.
        let _ = ctx.run(raw_input, |ctx| {
            ctx.memory_mut(|m| m.surrender_focus(claude_id));
            assert!(!ctx.memory(|m| m.has_focus(claude_id)));

            let mut actions = Vec::new();
            eframe::egui::CentralPanel::default().show(ctx, |ui| {
                crate::ui::settings::render_settings(ui, &p, &view, &mut app.settings_ui, &mut actions);
            });
            assert_eq!(app.settings_ui.claude_model_input, "claude-sonnet-4-5");
            assert!(
                actions
                    .iter()
                    .any(|a| matches!(a, crate::ui::UiAction::FlushClaudeModel)),
                "blur frame should still emit FlushClaudeModel"
            );
        });

        // Calling maybe_flush_debounced when unfocused also commits pending_claude_model immediately.
        app.maybe_flush_debounced(&ctx);
        assert!(app.pending_claude_model.is_none());
        assert_eq!(app.settings.claude_model, "claude-sonnet-4-5");

        remove_test_profile(&path);
    }

    #[test]
    fn ctrl_enter_in_annotation_draft_pins_note_without_pasting_and_resets_gaps_signature() {
        let path = test_profile("ctrl-enter-pin-note");
        let mut app = make_test_app(&path);
        app.page = super::Page::Lab;

        // Verify demo tooltip seed has ASCII "Saved locally" and 1 checked + 1 unchecked gap.
        app.demo_score_tooltip = true;
        app.seed_demo_score_tooltip();
        assert_eq!(app.lab_ui.saved_note, "Saved locally");
        assert_eq!(
            app.lab_ui.selected_gaps,
            std::iter::once(0usize).collect::<std::collections::HashSet<_>>()
        );
        app.demo_score_tooltip = false;

        // Uncheck gap 0, then clear via LabNewDraft: gaps_signature must clear so identical gaps re-select.
        let ctx = eframe::egui::Context::default();
        app.lab_ui.gaps_signature = "Gap A\nGap B".into();
        app.lab_ui.selected_gaps.remove(&0);
        app.handle_actions(&ctx, vec![crate::ui::UiAction::LabNewDraft]);
        assert!(app.lab_ui.gaps_signature.is_empty());

        // Set up a dirty draft (or empty draft) and focus `lab_annotation_draft`.
        app.lab_ui.draft = String::new();
        app.lab_ui.annotation_draft = "  Pin this review note  ".into();
        let mut fonts = eframe::egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&eframe::egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "serif", "lantern-transcript"] {
            fonts
                .families
                .insert(eframe::egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts.clone());

        let note_id = eframe::egui::Id::new(crate::ui::dictate_lab::LAB_ANNOTATION_DRAFT_ID);
        let screen = Some(eframe::egui::Rect::from_min_size(
            eframe::egui::Pos2::ZERO,
            eframe::egui::vec2(920.0, 760.0),
        ));

        // Frame 1: focus the inline note TextEdit.
        let _ = ctx.run(
            eframe::egui::RawInput {
                screen_rect: screen,
                ..Default::default()
            },
            |ctx| {
                ctx.memory_mut(|m| m.request_focus(note_id));
                let p = app.settings.theme.palette();
                let update_status = app.updater.snapshot();
                let view = crate::ui::UiView {
                    snap: &app.snap,
                    levels: &app.levels,
                    history: &app.history,
                    favorites: &app.favorites,
                    models: &app.models,
                    ollama_available: true,
                    mics: &app.mics,
                    update_status: &update_status,
                    hotkey_display: "",
                    ..crate::ui::make_test_view(super::Page::Lab, &app.settings)
                };
                let mut actions = Vec::new();
                eframe::egui::CentralPanel::default().show(ctx, |ui| {
                    crate::ui::dictate_lab::render_lab_with_footer_mode(ui, &p, &view, &mut app.lab_ui, false, &mut actions);
                });
                assert!(ctx.memory(|m| m.has_focus(note_id)));
            },
        );

        // Frame 2: send Ctrl+Enter through DraftrApp::shortcuts() + render_lab() in exact frame order.
        let _ = ctx.run(
            eframe::egui::RawInput {
                screen_rect: screen,
                modifiers: eframe::egui::Modifiers::COMMAND,
                events: vec![eframe::egui::Event::Key {
                    key: eframe::egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: eframe::egui::Modifiers::COMMAND,
                }],
                ..Default::default()
            },
            |ctx| {
                app.shortcuts(ctx);
                let p = app.settings.theme.palette();
                let update_status = app.updater.snapshot();
                let view = crate::ui::UiView {
                    snap: &app.snap,
                    levels: &app.levels,
                    history: &app.history,
                    favorites: &app.favorites,
                    models: &app.models,
                    ollama_available: true,
                    mics: &app.mics,
                    update_status: &update_status,
                    hotkey_display: "",
                    ..crate::ui::make_test_view(super::Page::Lab, &app.settings)
                };
                let mut actions = Vec::new();
                eframe::egui::CentralPanel::default().show(ctx, |ui| {
                    crate::ui::dictate_lab::render_lab_with_footer_mode(ui, &p, &view, &mut app.lab_ui, false, &mut actions);
                });
            },
        );

        assert!(
            app.toast.is_none(),
            "Ctrl+Enter in inline note must not trigger paste_draft toast: {:?}",
            app.toast
        );
        assert_eq!(
            app.lab_ui.custom_annotations,
            vec!["Pin this review note".to_owned()]
        );
        assert!(app.lab_ui.annotation_draft.is_empty());

        remove_test_profile(&path);
    }

    #[test]
    fn lab_shortcuts_escape_undo_and_summary_assessment_contract_work_end_to_end() {
        // 1. parse_assessment_view supports both "summary" (new contract) and "note" (legacy).
        let with_summary = json!({
            "score": 7.5,
            "criteria": { "clarity": 4.0 },
            "gaps": ["Tighten scope"],
            "summary": "Solid structure with one missing constraint.",
            "by": "gpt-5-mini"
        });
        let parsed = parse_assessment_view(&with_summary).expect("summary assessment");
        assert_eq!(parsed.score, Some(7.5));
        assert_eq!(parsed.summary, "Solid structure with one missing constraint.");

        let path = test_profile("lab-shortcuts-esc-undo");
        let mut app = make_test_app(&path);
        app.page = super::Page::Lab;
        let ctx = eframe::egui::Context::default();

        // 2. Favorite delete + LabUndoDeleteFavorite restores favorite at original index.
        app.favorites = vec![
            Favorite {
                name: "First".into(),
                text: "Prompt 1".into(),
                when: "10:00".into(),
                uses: 1,
            },
            Favorite {
                name: "Second".into(),
                text: "Prompt 2".into(),
                when: "10:05".into(),
                uses: 3,
            },
        ];
        app.handle_actions(&ctx, vec![crate::ui::UiAction::LabDeleteFavorite(0)]);
        assert_eq!(app.favorites.len(), 1);
        assert_eq!(app.favorites[0].name, "Second");
        assert!(app.lab_ui.last_removed_favorite.is_some());

        app.handle_actions(&ctx, vec![crate::ui::UiAction::LabUndoDeleteFavorite]);
        assert_eq!(app.favorites.len(), 2);
        assert_eq!(app.favorites[0].name, "First");
        assert!(app.lab_ui.last_removed_favorite.is_none());

        // 3. Escape dismisses open Prompt Lab panels/popovers and pinned score breakdown.
        app.lab_ui.save_fav_open = true;
        app.lab_ui.show_library = true;
        app.lab_ui.show_archived = true;
        app.lab_ui.show_more_menu = true;
        app.lab_ui.show_models_popover = true;
        app.lab_ui.show_project_popover = true;
        app.lab_ui.score_breakdown_pinned = true;
        let _ = ctx.run(
            eframe::egui::RawInput {
                events: vec![eframe::egui::Event::Key {
                    key: eframe::egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: eframe::egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                app.shortcuts(ctx);
            },
        );
        assert!(!app.lab_ui.save_fav_open);
        assert!(!app.lab_ui.show_library);
        assert!(!app.lab_ui.show_archived);
        assert!(!app.lab_ui.show_more_menu);
        assert!(!app.lab_ui.show_models_popover);
        assert!(!app.lab_ui.show_project_popover);
        assert!(!app.lab_ui.score_breakdown_pinned);

        // 3b. Attaching a real project folder updates draft state, recent folders, preview, and survives detach.
        let proj_dir = std::env::temp_dir().join(format!("draftr_app_proj_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&proj_dir);
        std::fs::create_dir_all(proj_dir.join("src")).unwrap();
        std::fs::write(
            proj_dir.join("Cargo.toml"),
            "[package]\nname = \"demo-proj\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(
            proj_dir.join("src/router.rs"),
            "pub fn route_prompt() {}\n",
        )
        .unwrap();

        app.handle_actions(
            &ctx,
            vec![
                crate::ui::UiAction::LabDraftChanged("Update route_prompt in src/router.rs".into()),
                crate::ui::UiAction::LabSetProjectFolder(Some(
                    proj_dir.to_string_lossy().into_owned(),
                )),
            ],
        );
        assert!(app.lab_ui.project_folder.is_some());
        assert!(!app.settings.lab_recent_folders.is_empty());
        assert!(app.lab_ui.project_error.is_none());

        // While scan is still running, build_lab_project_context_input fails closed (no UI-thread scan).
        app.lab_ui.project_scanning = true;
        assert!(app
            .build_lab_project_context_input(
                "Update route_prompt in src/router.rs",
                &[],
                "",
                &app.settings.clone(),
                false,
            )
            .is_err());

        // Once the background scan lands, preview populates and build_lab_project_context_input succeeds.
        let scanned_idx =
            crate::project_context::ProjectFolderIndex::scan_folder(&proj_dir).unwrap();
        let scanned_gen = app.lab_project_scan_gen;
        let scanned_path = app.lab_ui.project_folder.clone().unwrap();
        app.core.emit(crate::engine::UiEvent::LabProjectScanned {
            path: scanned_path,
            generation: scanned_gen,
            result: Ok(scanned_idx),
        });
        app.drain_events();
        assert!(!app.lab_ui.project_scanning);

        // First-click preview toggle immediately loads excerpts.
        app.handle_actions(&ctx, vec![crate::ui::UiAction::LabToggleProjectContextPreview]);
        assert!(app.lab_ui.show_project_context_preview);
        assert!(app
            .lab_ui
            .project_preview
            .as_ref()
            .is_some_and(|pr| pr.preview_body.contains("Excerpt:") && pr.preview_body.contains("route_prompt")));

        // Mixed Local-write + Cloud-check surfaces both destinations accurately.
        app.settings.cloud_enabled = true;
        app.handle_actions(
            &ctx,
            vec![
                crate::ui::UiAction::SetPromptEngine(crate::storage::PromptProvider::Local),
                crate::ui::UiAction::SetPromptJudge(crate::storage::PromptProvider::Anthropic),
            ],
        );
        assert!(app
            .lab_ui
            .project_preview
            .as_ref()
            .is_some_and(|pr| pr.budget_label.starts_with("Write: On-device · Check: Cloud · ")));

        // Delayed picker return for a different draft is ignored without replacing the attached folder.
        let (tx_stale, rx_stale) = std::sync::mpsc::sync_channel(1);
        tx_stale.send(Some(proj_dir.join("src"))).unwrap();
        app.lab_folder_picker_rx =
            Some((app.workspace.active_draft_id().wrapping_add(99), app.lab_ui.project_folder.clone(), rx_stale));
        let mut stale_actions = Vec::new();
        app.poll_lab_folder_picker(&mut stale_actions);
        assert!(stale_actions.is_empty());
        assert!(app.lab_folder_picker_rx.is_none());

        // Clear recent clears lab_recent_folders explicitly.
        app.handle_actions(&ctx, vec![crate::ui::UiAction::LabClearRecentFolders]);
        assert!(app.settings.lab_recent_folders.is_empty());

        // Build project context input for Engineer/Assess while folder is cleanly scanned.
        let built_ctx = app
            .build_lab_project_context_input(
                "Update route_prompt in src/router.rs",
                &[],
                "",
                &app.settings.clone(),
                false,
            )
            .expect("no blocking scan/error")
            .expect("project context builds");

        // Missing folder surfaces a clean error without detaching and blocks silent ungrounded runs.
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::LabSetProjectFolder(Some(
                r"Z:\definitely_missing_draftr_proj_999".into(),
            ))],
        );
        assert!(app.lab_ui.project_error.is_some());
        assert!(app
            .build_lab_project_context_input(
                "Update route_prompt in src/router.rs",
                &[],
                "",
                &app.settings.clone(),
                false,
            )
            .is_err());
        assert!(built_ctx.is_code_project);
        assert!(built_ctx
            .writing_context
            .as_deref()
            .is_some_and(|s| s.contains("src/router.rs")));
        assert!(built_ctx
            .checking_context
            .as_deref()
            .is_some_and(|s| s.contains("src/router.rs")));

        // Detaching mid-job cancels active_lab_job and bumps draft_change_stamp.
        let detach_cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        app.active_lab_job = Some(super::ActiveLabJob {
            id: 4242,
            stage: crate::workspace::StageKind::Engineer,
            provider: crate::storage::PromptProvider::Local,
            model: "qwen3:4b".into(),
            started_at: std::time::Instant::now(),
            cancel: detach_cancel.clone(),
            stream_chars: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            json_output: false,
        });
        let stamp_before_detach = app.draft_change_stamp;
        app.handle_actions(&ctx, vec![crate::ui::UiAction::LabSetProjectFolder(None)]);
        assert!(detach_cancel.load(std::sync::atomic::Ordering::Acquire));
        assert_ne!(app.draft_change_stamp, stamp_before_detach);
        assert!(app.active_lab_job.is_none());
        assert!(app.lab_ui.project_folder.is_none());
        assert!(app.lab_ui.project_preview.is_none());
        let _ = std::fs::remove_dir_all(&proj_dir);

        // 4. Ctrl+Enter in Draft triggers Engineer (preview mode safely records preview error instead of pasting).
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::LabDraftChanged(
                "Summarize the PR diff in 3 bullets.".into(),
            )],
        );
        app.lab_ui.error = None;
        let _ = ctx.run(
            eframe::egui::RawInput {
                modifiers: eframe::egui::Modifiers::COMMAND,
                events: vec![eframe::egui::Event::Key {
                    key: eframe::egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: eframe::egui::Modifiers::COMMAND,
                }],
                ..Default::default()
            },
            |ctx| {
                app.shortcuts(ctx);
            },
        );
        assert_eq!(
            app.lab_ui.error.as_deref(),
            Some("Sample mode skips AI model requests.")
        );

        // 5. Ctrl+Shift+Enter triggers Paste (shows empty-draft toast when draft is empty).
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::LabDraftChanged(String::new())],
        );
        app.toast = None;
        let cmd_shift = eframe::egui::Modifiers::COMMAND | eframe::egui::Modifiers::SHIFT;
        let _ = ctx.run(
            eframe::egui::RawInput {
                modifiers: cmd_shift,
                events: vec![eframe::egui::Event::Key {
                    key: eframe::egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: cmd_shift,
                }],
                ..Default::default()
            },
            |ctx| {
                app.shortcuts(ctx);
            },
        );
        assert_eq!(
            app.toast.as_ref().map(|(s, _)| s.as_str()),
            Some("The draft is empty")
        );

        // 6. OpenSettingsSection navigates directly to Settings -> Prompt Lab.
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::OpenSettingsSection(
                SettingsSection::PromptLab,
            )],
        );
        assert_eq!(app.page, super::Page::Settings);
        assert_eq!(app.settings_ui.section, SettingsSection::PromptLab);

        remove_test_profile(&path);
    }

    #[test]
    fn lab_toolbox_context_works_standalone_and_alongside_project_folder() {
        let profile = test_profile("lab-toolbox-ctx");
        let mut app = make_test_app_on_page(&profile, super::Page::Lab);
        let ctx = eframe::egui::Context::default();
        let tb_path = profile.join("toolbox.md");
        std::fs::write(
            &tb_path,
            "# Tools\n- `/grill-me` - Interactive interview\n- `/ponytail-review` - Hunt bloat\n",
        )
        .unwrap();

        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::SetToolboxFilePath(
                tb_path.to_string_lossy().into_owned(),
            )],
        );
        assert!(app.settings.effective_toolbox());
        assert_eq!(app.settings_ui.toolbox_path_error, None);

        let loaded = crate::toolbox::ToolboxIndex::load_from_path(&tb_path);
        app.core.set_toolbox_index_for_test(loaded);

        let standalone = app
            .build_lab_project_context_input(
                "Run grill me on my plan",
                &[],
                "",
                &app.settings.clone(),
                false,
            )
            .expect("no error")
            .expect("toolbox context builds standalone");
        assert!(standalone.writing_context.is_none());
        assert!(!standalone.is_code_project);
        assert!(standalone
            .writing_toolbox
            .as_deref()
            .is_some_and(|s| s.contains("/grill-me")));
        assert!(standalone
            .checking_toolbox
            .as_deref()
            .is_some_and(|s| s.contains("/grill-me")));

        // Combined: Toolbox remains active alongside an attached project folder.
        let proj_dir = profile.join("sample-proj");
        std::fs::create_dir_all(proj_dir.join("src")).unwrap();
        std::fs::write(proj_dir.join("Cargo.toml"), "[package]\nname = \"demo\"\n").unwrap();
        std::fs::write(proj_dir.join("src/main.rs"), "fn main() {}\n").unwrap();
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::LabSetProjectFolder(Some(
                proj_dir.to_string_lossy().into_owned(),
            ))],
        );
        let scanned_idx =
            crate::project_context::ProjectFolderIndex::scan_folder(&proj_dir).unwrap();
        let scanned_gen = app.lab_project_scan_gen;
        let scanned_path = app.lab_ui.project_folder.clone().unwrap();
        app.core.emit(crate::engine::UiEvent::LabProjectScanned {
            path: scanned_path,
            generation: scanned_gen,
            result: Ok(scanned_idx),
        });
        app.drain_events();
        let combined = app
            .build_lab_project_context_input(
                "Run grill me on src/main.rs",
                &[],
                "",
                &app.settings.clone(),
                false,
            )
            .expect("no error")
            .expect("combined context builds");
        assert!(combined.is_code_project);
        assert!(combined
            .writing_context
            .as_deref()
            .is_some_and(|s| s.contains("src/main.rs")));
        assert!(combined
            .writing_toolbox
            .as_deref()
            .is_some_and(|s| s.contains("/grill-me")));

        app.core.shutdown_media_duck();
        remove_test_profile(&profile);
    }

    #[test]
    fn floating_annotation_guards_ctrl_enter_closes_first_on_esc_and_routes_speech_safely() {
        let path = test_profile("floating-anno-guards");
        let mut app = make_test_app(&path);
        let ctx = eframe::egui::Context::default();

        app.handle_actions(
            &ctx,
            vec![
                crate::ui::UiAction::LabDraftChanged("Original Prompt v2".into()),
                crate::ui::UiAction::LabDraftBlurred,
            ],
        );
        app.lab_ui.assessment = Some(crate::ui::LabAssessmentView {
            score: Some(8.0),
            prev_score: Some(6.0),
            summary: "Good".into(),
            gaps: vec!["Add exact CLI flag".into()],
            criteria: vec![],
            by: "Claude".into(),
        });
        app.lab_ui.assessment_stale = false;
        app.lab_ui.show_library = true;
        app.lab_ui.floating_annotation = Some(crate::ui::FloatingAnnotationState {
            quote: "Original Prompt".into(),
            note: String::new(),
            anchor_pos: [100.0, 200.0],
            opened_frame: 1,
            needs_focus: true,
        });

        // Request focus on the floating annotation input, then press Ctrl+Enter:
        // global shortcuts() must NOT trigger Engineer/Refine!
        let note_id = eframe::egui::Id::new(crate::ui::dictate_lab::LAB_FLOATING_ANNOTATION_ID);
        let _ = ctx.run(Default::default(), |ctx| {
            eframe::egui::CentralPanel::default().show(ctx, |ui| {
                let mut tmp = String::new();
                let resp = ui.add(eframe::egui::TextEdit::multiline(&mut tmp).id(note_id));
                resp.request_focus();
            });
        });
        app.lab_ui.error = None;
        let _ = ctx.run(
            eframe::egui::RawInput {
                modifiers: eframe::egui::Modifiers::COMMAND,
                events: vec![eframe::egui::Event::Key {
                    key: eframe::egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: eframe::egui::Modifiers::COMMAND,
                }],
                ..Default::default()
            },
            |ctx| {
                app.shortcuts(ctx);
            },
        );
        assert!(
            app.lab_ui.error.is_none(),
            "Ctrl+Enter inside floating annotation box must not trigger Engineer/Refine"
        );

        // Focused voice routing while in LabFloatingAnnotation / LabAnnotationNote preserves Prompt Lab draft & score.
        app.focused_draftr_field = super::FocusedDraftrField::LabFloatingAnnotation;
        let matching = (app.workspace.context(), app.draft_change_stamp);
        app.core.emit(UiEvent::ToWorkspace {
            text: "Specify timeout".into(),
            draft: Some(matching),
            app_label: None,
            target_is_ours: true,
        });
        app.drain_events();
        assert_eq!(app.lab_ui.draft, "Original Prompt v2");
        assert_eq!(app.lab_ui.assessment.as_ref().unwrap().score, Some(8.0));
        assert_eq!(
            app.lab_ui.floating_annotation.as_ref().unwrap().note,
            "Specify timeout"
        );

        app.focused_draftr_field = super::FocusedDraftrField::LabAnnotationNote;
        app.core.emit(UiEvent::ToWorkspace {
            text: "Keep under 5 lines".into(),
            draft: Some(matching),
            app_label: None,
            target_is_ours: true,
        });
        app.drain_events();
        assert_eq!(app.lab_ui.draft, "Original Prompt v2");
        assert_eq!(app.lab_ui.annotation_draft, "Keep under 5 lines");

        // External dictation (target_is_ours: false) still appends into workspace draft even if focused_draftr_field was set.
        app.core.emit(UiEvent::ToWorkspace {
            text: "External thought".into(),
            draft: Some(matching),
            app_label: Some("VS Code".into()),
            target_is_ours: false,
        });
        app.drain_events();
        assert_eq!(app.lab_ui.draft, "Original Prompt v2\n\nExternal thought");

        // Esc closes floating_annotation FIRST before closing show_library.
        app.lab_ui.floating_annotation = Some(crate::ui::FloatingAnnotationState {
            quote: "x".into(),
            note: "y".into(),
            anchor_pos: [10.0, 20.0],
            opened_frame: 1,
            needs_focus: false,
        });
        let _ = ctx.run(
            eframe::egui::RawInput {
                events: vec![eframe::egui::Event::Key {
                    key: eframe::egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: eframe::egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                app.shortcuts(ctx);
            },
        );
        assert!(app.lab_ui.floating_annotation.is_none());
        assert!(app.lab_ui.show_library, "Esc should dismiss floating box first");

        remove_test_profile(&path);
    }

    #[test]
    fn unfocused_lab_dictation_routes_to_draft_and_detach_preserves_step2() {
        let path = test_profile("unfocused-lab-dictate");
        let mut app = make_test_app(&path);
        let ctx = eframe::egui::Context::default();
        app.page = super::Page::Lab;
        app.settings.destination = crate::storage::Destination::LastApp;
        app.focused_draftr_field = super::FocusedDraftrField::None;

        // With Page::Lab open and no blocking popover, unfocused window keeps OtherInApp target.
        let _ = ctx.run(eframe::egui::RawInput { focused: true, ..Default::default() }, |ctx| {
            app.update_focused_draftr_field(ctx);
        });
        assert!(
            app.is_lab_draft_dictation_target(),
            "unfocused Page::Lab should route hotkey dictation straight into Draft"
        );

        let matching = (app.workspace.context(), app.draft_change_stamp);
        app.core.emit(UiEvent::ToWorkspace {
            text: "Write a release checklist".into(),
            draft: Some(matching),
            app_label: None,
            target_is_ours: true,
        });
        app.drain_events();
        assert_eq!(app.lab_ui.draft, "Write a release checklist");

        // Detaching a project folder cancels busy Step 2 job and retains its rewrite.
        let repo_dir = test_profile("unfocused-lab-repo");
        assert!(app.workspace.call("set_project_folder", &[json!(repo_dir.to_string_lossy().to_string())]) == Some(json!(true)));
        let ctx1 = app.workspace.context();
        let req = app
            .workspace
            .begin_local(
                "draft_pass",
                &[json!(ctx1), json!("Write a release checklist"), json!(false)],
                "Writer",
                crate::storage::PromptTarget::Auto,
            )
            .unwrap();
        assert!(app.workspace.finish_local(req.id, Ok("Step 1 finished".into()), "Writer").is_some());
        app.handle_actions(&ctx, vec![crate::ui::UiAction::LabSetProjectFolder(None)]);
        assert!(
            app.workspace_retained
                .iter()
                .any(|(_, txt, _)| txt == "Step 1 finished"),
            "detaching folder must retain Step 2 rewrite"
        );

        remove_test_profile(&repo_dir);
        remove_test_profile(&path);
    }

    #[test]
    fn lab_esc_closes_diff_cancels_busy_and_singleline_inputs_block_shortcuts() {
        let path = test_profile("lab-esc-shortcuts");
        let mut app = make_test_app(&path);
        let ctx = eframe::egui::Context::default();
        app.page = super::Page::Lab;
        app.lab_ui.draft = "Sample draft".into();
        app.lab_ui.prev_draft = Some("Prev draft".into());
        app.lab_ui.show_diff = true;

        let press_key = |ctx: &eframe::egui::Context,
                         app: &mut super::DraftrApp,
                         key: eframe::egui::Key,
                         modifiers: eframe::egui::Modifiers| {
            let _ = ctx.run(
                eframe::egui::RawInput {
                    events: vec![eframe::egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                },
                |ctx| {
                    app.shortcuts(ctx);
                },
            );
        };

        // 1. Esc closes show_diff when open.
        press_key(&ctx, &mut app, eframe::egui::Key::Escape, eframe::egui::Modifiers::NONE);
        assert!(!app.lab_ui.show_diff, "Esc should close Changes diff view");

        // 2. Esc cancels active Prompt Lab job when no modal/overlay is open.
        let cancel_flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        app.active_lab_job = Some(super::ActiveLabJob {
            id: 99,
            stage: crate::workspace::StageKind::Engineer,
            provider: crate::storage::PromptProvider::Local,
            model: "qwen2.5-1.5b".into(),
            started_at: std::time::Instant::now(),
            cancel: cancel_flag.clone(),
            stream_chars: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            json_output: false,
        });
        app.lab_ui.busy_label = "Step 1/2 · Engineering…".into();
        press_key(&ctx, &mut app, eframe::egui::Key::Escape, eframe::egui::Modifiers::NONE);
        assert!(
            cancel_flag.load(std::sync::atomic::Ordering::Acquire) && app.active_lab_job.is_none(),
            "Esc should cancel an active Prompt Lab job"
        );

        // 3. Focused single-line project path input blocks Ctrl+B, Ctrl+T, Ctrl+L, Ctrl+1, Ctrl+Enter.
        let mut fonts = eframe::egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&eframe::egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "serif", "lantern-transcript"] {
            fonts
                .families
                .insert(eframe::egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts);
        app.settings.layout = crate::theme::LayoutId::Sidebar;
        app.lab_ui.show_project_popover = true;
        let path_id = eframe::egui::Id::new(crate::ui::dictate_lab::LAB_PROJECT_PATH_ID);
        let screen = Some(eframe::egui::Rect::from_min_size(
            eframe::egui::Pos2::ZERO,
            eframe::egui::vec2(920.0, 760.0),
        ));
        let run_lab_frame = |ctx: &eframe::egui::Context,
                             app: &mut super::DraftrApp,
                             key_ev: Option<(eframe::egui::Key, eframe::egui::Modifiers)>| {
            let events = key_ev
                .map(|(key, modifiers)| {
                    vec![eframe::egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }]
                })
                .unwrap_or_default();
            let _ = ctx.run(
                eframe::egui::RawInput {
                    screen_rect: screen,
                    events,
                    ..Default::default()
                },
                |ctx| {
                    app.shortcuts(ctx);
                    let p = app.settings.theme.palette();
                    let update_status = app.updater.snapshot();
                    let view = crate::ui::UiView {
                        snap: &app.snap,
                        levels: &app.levels,
                        history: &app.history,
                        favorites: &app.favorites,
                        models: &app.models,
                        ollama_available: true,
                        mics: &app.mics,
                        update_status: &update_status,
                        hotkey_display: "",
                        ..crate::ui::make_test_view(super::Page::Lab, &app.settings)
                    };
                    let mut actions = Vec::new();
                    eframe::egui::CentralPanel::default().show(ctx, |ui| {
                        crate::ui::dictate_lab::render_lab_with_footer_mode(
                            ui,
                            &p,
                            &view,
                            &mut app.lab_ui,
                            false,
                            &mut actions,
                        );
                    });
                },
            );
        };

        ctx.memory_mut(|m| m.request_focus(path_id));
        run_lab_frame(&ctx, &mut app, None);
        assert!(ctx.memory(|m| m.has_focus(path_id)));

        let was_collapsed = app.settings.sidebar_collapsed;
        let was_theme = app.settings.theme;
        for (key, mods) in [
            (eframe::egui::Key::B, eframe::egui::Modifiers::COMMAND),
            (eframe::egui::Key::T, eframe::egui::Modifiers::COMMAND),
            (eframe::egui::Key::L, eframe::egui::Modifiers::COMMAND),
            (eframe::egui::Key::Num1, eframe::egui::Modifiers::COMMAND),
            (eframe::egui::Key::Enter, eframe::egui::Modifiers::COMMAND),
        ] {
            run_lab_frame(&ctx, &mut app, Some((key, mods)));
        }
        assert_eq!(app.settings.sidebar_collapsed, was_collapsed);
        assert_eq!(app.settings.theme, was_theme);
        assert_eq!(app.settings.layout, crate::theme::LayoutId::Sidebar);
        assert_eq!(app.page, super::Page::Lab);
        assert!(app.lab_ui.error.is_none(), "Ctrl+Enter in path input must not run LabEngineer");

        remove_test_profile(&path);
    }

    #[test]
    fn missed_delivery_outcome_filter_and_snippet_in_place_rename() {
        assert!(super::is_missed_delivery_outcome("Open Draftr to recover text"));
        assert!(super::is_missed_delivery_outcome("Check the original app first"));
        assert!(!super::is_missed_delivery_outcome("Copied · Press Ctrl+V"));
        assert!(!super::is_missed_delivery_outcome("Review in Draftr"));
        assert!(!super::is_missed_delivery_outcome("Paste confirmed"));
        assert!(!super::is_missed_delivery_outcome("No speech heard"));

        let mut snippets = vec![
            crate::snippets::Snippet {
                trigger: "my email".into(),
                expansion: "a@example.com".into(),
                use_count: 7,
                created_unix: 1_795_900_000,
                ..Default::default()
            },
            crate::snippets::Snippet {
                trigger: "sign off".into(),
                expansion: "Best,\nCam".into(),
                ..Default::default()
            },
        ];
        // Renaming index 0 in-place updates without duplicating and preserves metadata.
        assert!(super::update_snippet_at(&mut snippets, 0, "work email", "cam@example.com").is_ok());
        assert_eq!(snippets.len(), 2);
        assert_eq!(snippets[0].trigger, "work email");
        assert_eq!(snippets[0].expansion, "cam@example.com");
        assert_eq!(snippets[0].use_count, 7);
        assert_eq!(snippets[0].created_unix, 1_795_900_000);

        // Rejects collision with index 1.
        assert!(super::update_snippet_at(&mut snippets, 0, "Sign Off", "dup").is_err());
        assert_eq!(snippets[0].trigger, "work email");
    }

    #[test]
    fn insights_filter_action_recomputes_snapshot_and_meeting_delete_invalidates() {
        let path = test_profile("insights-filter-action");
        let mut app = make_test_app(&path);
        let now_when = crate::storage::now_stamp().0;
        app.history = vec![
            crate::storage::HistoryEntry {
                when: now_when.clone(),
                raw: "rust parser code".into(),
                cleaned: "Rust parser code.".into(),
                seconds: 3.0,
                app_name: "Cursor".into(),
                ..Default::default()
            },
            crate::storage::HistoryEntry {
                when: now_when.clone(),
                raw: "team lunch chat".into(),
                cleaned: "Team lunch chat.".into(),
                seconds: 3.0,
                app_name: "Slack".into(),
                ..Default::default()
            },
        ];
        app.meeting_ui.notes = vec![crate::meeting::MeetingNote {
            id: 42,
            ts: now_when,
            duration_secs: 600,
            ..Default::default()
        }];
        app.insights_dirty = true;
        app.refresh_insights_cache();
        assert_eq!(app.insights_report.total_dictations, 2);
        assert_eq!(app.insights_report.meeting_count, 1);

        let ctx = eframe::egui::Context::default();
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::InsightsSetCategoryFilter(Some(
                crate::insights::AppCategory::CodeAndTerminal,
            ))],
        );
        assert!(app.insights_dirty, "filter action must dirty insights cache");
        app.refresh_insights_cache();
        assert_eq!(
            app.insights_report.active_filter,
            Some(crate::insights::AppCategory::CodeAndTerminal)
        );
        assert_eq!(app.insights_report.total_dictations, 1);

        app.handle_actions(&ctx, vec![crate::ui::UiAction::MeetingDelete("42".into())]);
        assert!(app.insights_dirty, "meeting delete must dirty insights cache");
        app.refresh_insights_cache();
        assert_eq!(app.insights_report.meeting_count, 0);

        remove_test_profile(&path);
    }

    #[test]
    fn compact_manage_recipes_edits_a_preset_and_a_custom_recipe() {
        use eframe::egui;
        let path = test_profile("compact-edit-recipes");
        let mut app = make_test_app(&path);
        app.page = super::Page::Transforms;
        app.settings.layout = crate::theme::LayoutId::Compact;
        let mut source = app.transforms.clone();
        let custom = source.add_custom("Project notes", "Summary", "Keep the deadlines.").unwrap().id.clone();
        let palette = app.settings.theme.palette();
        let ctx = eframe::egui::Context::default();
        super::install_fonts(&ctx);
        let frame = |app: &mut super::DraftrApp, events| ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(480.0, 760.0))),
                events,
                ..Default::default()
            }, |ctx| {
                let actions = app.render_shell(ctx, &palette);
                app.handle_actions(ctx, actions);
            }
        );
        let click = |app: &mut super::DraftrApp, name: &str| {
            let _ = frame(app, vec![]);
            let pos = frame(app, vec![]).shapes.iter().find_map(|clipped| {
                let egui::Shape::Text(text) = &clipped.shape else { return None };
                let rect = egui::Rect::from_min_size(text.pos, text.galley.size());
                (text.galley.text() == name && clipped.clip_rect.contains_rect(rect)).then(|| rect.center())
            }).unwrap_or_else(|| panic!("{name} must be visible in Compact"));
            for pressed in [true, false] {
                let _ = frame(app, vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton { pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE },
                ]);
            }
        };
        app.transforms = source;
        click(&mut app, "Manage recipes");
        for (id, name) in [("polish-clarify", "My polish"), (custom.as_str(), "Team notes")] {
            app.transforms_ui.selected_recipe_id = id.into();
            let stored_slot = app.transforms.get(id).unwrap().hotkey_slot;
            click(&mut app, "Edit recipe");
            assert_eq!(app.transforms_ui.editing_recipe.as_deref(), Some(id));
            assert!(!app.transforms_ui.custom_prompt.is_empty());
            app.transforms_ui.custom_name = name.into();
            app.transforms_ui.custom_prompt = "Preserve every number.".into();
            click(&mut app, "Save recipe");
            let recipe = app.transforms.get(id).unwrap();
            assert_eq!(recipe.name, name);
            assert_eq!(recipe.prompt, "Preserve every number.");
            assert_eq!(recipe.hotkey_slot, stored_slot);
            assert!(!app.transforms_ui.recipe_form_open());
        }
        remove_test_profile(&path);
    }

    #[test]
    fn transforms_banner_reveals_run_without_replacing_a_draft_or_running_it() {
        use eframe::egui::{self, Pos2};

        fn visible_text(output: &egui::FullOutput, label: &str) -> Option<Pos2> {
            output.shapes.iter().find_map(|clipped| {
                let egui::Shape::Text(text) = &clipped.shape else {
                    return None;
                };
                let bounds = egui::Rect::from_min_size(text.pos, text.galley.size());
                (text.galley.text() == label && clipped.clip_rect.contains_rect(bounds))
                    .then(|| bounds.center())
            })
        }

        let path = test_profile("transforms-banner");
        let mut app = make_test_app(&path);
        app.page = super::Page::Transforms;
        let draft = "Keep this draft.\n".repeat(140);
        for layout in [crate::theme::LayoutId::Sidebar, crate::theme::LayoutId::Compact] {
            app.settings.layout = layout;
            for theme in crate::theme::ThemeId::ALL {
                app.settings.theme = theme;
                let palette = theme.palette();
                for (input, label) in [("", "Try sample"), (draft.as_str(), "Go to your text")] {
                    let ctx = eframe::egui::Context::default();
                    super::install_fonts(&ctx);
                    app.transforms_ui = crate::ui::TransformsUiState {
                        input_text: input.to_owned(),
                        ..Default::default()
                    };
                    let frame = |ctx: &egui::Context, app: &mut super::DraftrApp, events| {
                        ctx.run(
                            egui::RawInput {
                                screen_rect: Some(egui::Rect::from_min_size(
                                    Pos2::ZERO,
                                    egui::Vec2::from(layout.default_inner_size()),
                                )),
                                events,
                                ..Default::default()
                            },
                            |ctx| {
                                let actions = app.render_shell(ctx, &palette);
                                assert!(!actions.iter().any(|action| matches!(
                                    action,
                                    crate::ui::UiAction::TransformRewrite { .. }
                                )));
                            },
                        )
                    };
                    frame(&ctx, &mut app, vec![]);
                    let before = frame(&ctx, &mut app, vec![]);
                    let pos = visible_text(&before, label).expect("banner action should be visible");
                    for pressed in [true, false] {
                        frame(&ctx, &mut app, vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                pressed,
                                button: egui::PointerButton::Primary,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ]);
                    }
                    assert!(ctx.memory(|m| m.has_focus(egui::Id::new(crate::ui::TRANSFORMS_INPUT_ID))));
                    if input.is_empty() {
                        assert!(app.transforms_ui.input_text == crate::ui::transform_editor::SAMPLE);
                    } else {
                        assert_eq!(app.transforms_ui.input_text, input);
                    }
                    let brought_into_view = (0..5).any(|_| {
                        let after = frame(&ctx, &mut app, vec![]);
                        visible_text(&after, "Edit selection").is_some()
                    });
                    assert!(brought_into_view, "{layout:?}/{theme:?}/{label}");

                    // A fresh viewport represents returning to the banner with an editor open.
                    app.transforms_ui.editor = Default::default();
                    app.transforms_ui.editor.manage_recipes = true;
                    app.transforms_ui.creating_custom = true;
                    app.transforms_ui.custom_prompt = "Keep these instructions.".into();
                    let ctx = eframe::egui::Context::default();
                    super::install_fonts(&ctx);
                    let custom = frame(&ctx, &mut app, vec![]);
                    assert!(visible_text(&custom, "Transform works anywhere you write").is_some());
                    assert!(visible_text(&custom, "Go to your text").is_none());
                    assert!(visible_text(&custom, "Try sample").is_none());
                    assert_eq!(app.transforms_ui.custom_prompt, "Keep these instructions.");
                }
            }
        }
        remove_test_profile(&path);
    }

    #[test]
    fn tone_comparison_rejects_stale_results_and_model_switches() {
        let profile = test_profile("tone-comparison-job");
        let mut app = make_test_app(&profile);
        let ctx = eframe::egui::Context::default();
        app.page = super::Page::Settings;
        app.settings_ui.section = crate::ui::SettingsSection::VoiceAi;

        let (send, results) = std::sync::mpsc::channel();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        app.tone_comparison_job = Some(super::ToneComparisonJob { cancel: cancel.clone(), results });
        app.settings_ui.style_ui.tone_comparison.running = true;
        send.send((
            crate::style_profile::StyleLevel::Formal,
            Ok(crate::engine::TonePreview { text: "Formal example.".into(), warning: None }),
        )).unwrap();
        app.poll_tone_comparison();
        assert!(app.settings_ui.style_ui.tone_comparison.running);
        assert!(matches!(&app.settings_ui.style_ui.tone_comparison.rows[3], Some(Ok(row)) if row.text == "Formal example."));

        app.handle_actions(&ctx, vec![crate::ui::UiAction::SetLocalModel("new-model".into())]);
        assert!(cancel.load(std::sync::atomic::Ordering::Acquire));
        assert!(!app.settings_ui.style_ui.tone_comparison.running);
        assert!(app.settings_ui.style_ui.tone_comparison.rows.iter().all(Option::is_none));
        send.send((crate::style_profile::StyleLevel::Formal, Err("stale".into()))).unwrap();
        app.poll_tone_comparison();
        assert!(app.tone_comparison_job.is_some());
        assert!(app.settings_ui.style_ui.tone_comparison.rows.iter().all(Option::is_none));
        drop(send);
        app.poll_tone_comparison();
        assert!(app.tone_comparison_job.is_none());
        remove_test_profile(&profile);
    }

    #[test]
    fn tone_comparison_cancels_when_a_saved_builtin_model_finishes_installing() {
        use crate::{engine::TonePreview, storage::LocalAiBackend};
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        let profile = test_profile("tone-comparison-install");
        let id = crate::local_llm::LOCAL_LLM_CATALOG[0].id;
        for backend in [LocalAiBackend::Auto, LocalAiBackend::Ollama] {
            let mut app = make_test_app_on_page(&profile, super::Page::Settings);
            app.settings_ui.section = SettingsSection::VoiceAi;
            app.settings.local_ai_backend = backend;
            app.settings.local_ai_model_id = id.into();
            app.installed_local_llm_ids.clear();
            let (send, results) = std::sync::mpsc::channel();
            let cancel = Arc::new(AtomicBool::new(false));
            app.tone_comparison_job = Some(super::ToneComparisonJob { cancel: cancel.clone(), results });
            app.settings_ui.style_ui.tone_comparison.running = true;
            app.settings_ui.style_ui.tone_comparison.source = "My original text.".into();
            app.settings_ui.style_ui.tone_comparison.rows[0] = Some(Ok(TonePreview {
                text: "Earlier Ollama preview.".into(),
                warning: None,
            }));

            app.apply_model_install_completion(&serde_json::json!({
                "run_id": 1, "done": true, "kind": "local_llm", "id": id,
            }));
            let still_using_ollama = backend == LocalAiBackend::Ollama;
            assert_eq!(cancel.load(Ordering::Acquire), !still_using_ollama);
            assert_eq!(app.settings_ui.style_ui.tone_comparison.rows[0].is_some(), still_using_ollama);
            assert_eq!(app.settings_ui.style_ui.tone_comparison.source, "My original text.");
            assert_eq!(app.settings.local_ai_model_id, id);
            drop(send);
        }
        remove_test_profile(&profile);
    }

    #[test]
    fn tone_comparison_cannot_start_when_hidden_by_settings_filter() {
        let profile = test_profile("tone-comparison-filter");
        let mut app = make_test_app_on_page(&profile, super::Page::Settings);
        app.settings_ui.section = SettingsSection::VoiceAi;
        app.settings_ui.style_ui.tone_comparison.open = true;
        app.settings_ui.style_ui.tone_comparison.source = "My original text.".into();
        app.settings_ui.filter = "  Writing Preferences  ".into();
        assert!(app.tone_comparison_visible());

        app.settings_ui.filter = "nothing matches this".into();
        assert!(!app.tone_comparison_visible());
        let ctx = eframe::egui::Context::default();
        app.start_tone_comparison(&ctx, "My original text.".into());
        assert!(app.tone_comparison_job.is_none());
        assert!(app.settings_ui.style_ui.tone_comparison.status.is_none());
        assert_eq!(app.settings_ui.style_ui.tone_comparison.source, "My original text.");
        remove_test_profile(&profile);
    }

    #[test]
    fn tactile_atelier_shell_and_pages_render_without_glitches() {
        fn collect_texts(shape: &eframe::egui::Shape, out: &mut Vec<(eframe::egui::Pos2, String)>) {
            match shape {
                eframe::egui::Shape::Text(t) => out.push((t.pos, t.galley.text().to_owned())),
                eframe::egui::Shape::Vec(items) => {
                    for item in items {
                        collect_texts(item, out);
                    }
                }
                _ => {}
            }
        }
        fn collect_text_boxes_and_circles(
            shape: &eframe::egui::Shape,
            texts: &mut Vec<(eframe::egui::Rect, String)>,
            circles: &mut Vec<eframe::egui::Pos2>,
        ) {
            match shape {
                eframe::egui::Shape::Text(t) => {
                    texts.push((
                        eframe::egui::Rect::from_min_size(t.pos, t.galley.size()),
                        t.galley.text().to_owned(),
                    ));
                }
                eframe::egui::Shape::Circle(c) => circles.push(c.center),
                eframe::egui::Shape::Vec(items) => {
                    for item in items {
                        collect_text_boxes_and_circles(item, texts, circles);
                    }
                }
                _ => {}
            }
        }

        let path = test_profile("tactile-atelier-shell");
        let mut app = make_test_app(&path);
        app.history.push(crate::storage::HistoryEntry {
            when: "2026-11-30 09:21".into(),
            unix: 1_796_059_260,
            raw: "test dictation".into(),
            cleaned: "Ship the native Rust UI across dark and light themes.".into(),
            seconds: 3.0,
            processing_secs: 0.4,
            engine: "parakeet".into(),
            outcome: "paste confirmed".into(),
            app_name: "Discord".into(),
            app_icon: None,
            kind: String::new(),
            ..Default::default()
        });
        app.meeting_ui.notes.push(crate::meeting::MeetingNote {
            id: 1,
            ts: "2026-11-25 10:00".into(),
            title: "Weekly Product Sync".into(),
            duration_secs: 185,
            loopback_used: true,
            transcript: "Checked layout and contrast.".into(),
            segments: Vec::new(),
            summary: "Verified layout across Desk and Compact.".into(),
            action_items: vec!["Check dark and light contrast".into()],
            ..Default::default()
        });

        let ctx = eframe::egui::Context::default();
        let mut fonts = eframe::egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&eframe::egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "brand", "serif", "lantern-transcript"] {
            fonts
                .families
                .insert(eframe::egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts.clone());

        for (layout, size) in [
            (crate::theme::LayoutId::Compact, eframe::egui::vec2(480.0, 760.0)),
            (crate::theme::LayoutId::Desk, eframe::egui::vec2(920.0, 760.0)),
            (crate::theme::LayoutId::Sidebar, eframe::egui::vec2(920.0, 720.0)),
        ] {
            app.settings.layout = layout;
            for theme in [
                crate::theme::ThemeId::ClassicBlueprint,
                crate::theme::ThemeId::WarmCharcoal,
                crate::theme::ThemeId::Paper,
            ] {
                app.settings.theme = theme;
                let p = theme.palette();
                for page in super::Page::ALL {
                    app.page = page;
                    if page == super::Page::Insights {
                        app.insights_ui.tab = crate::ui::InsightsTab::History;
                    }
                    let sections: &[crate::ui::SettingsSection] = if page == super::Page::Settings {
                        &crate::ui::SettingsSection::ALL
                    } else {
                        &[crate::ui::SettingsSection::General]
                    };
                    for &sec in sections {
                        app.settings_ui.section = sec;
                        let out = ctx.run(
                            eframe::egui::RawInput {
                                screen_rect: Some(eframe::egui::Rect::from_min_size(
                                    eframe::egui::Pos2::ZERO,
                                    size,
                                )),
                                ..Default::default()
                            },
                            |ctx| {
                                let _ = app.render_shell(ctx, &p);
                            },
                        );
                        let mut texts = Vec::new();
                        for clipped in &out.shapes {
                            collect_texts(&clipped.shape, &mut texts);
                        }
                        for (_, txt) in &texts {
                            assert!(
                                !txt.contains('\u{2713}') && !txt.contains('\u{25be}'),
                                "{layout:?}/{theme:?}/{page:?}/{sec:?}: found missing-glyph unicode in {txt:?}"
                            );
                        }
                        if layout == crate::theme::LayoutId::Compact {
                            for expected in ["Home", "Writing", "Meet", "Insights", "More"] {
                                assert!(
                                    texts.iter().any(|(pos, txt)| txt == expected && pos.y >= 700.0),
                                    "{theme:?}/{page:?}: Compact bottom dock missing '{expected}'"
                                );
                            }
                            if page == super::Page::Settings {
                                assert!(
                                    !texts.iter().any(|(pos, txt)| txt == "Settings" && pos.y > 55.0 && pos.y < 140.0),
                                    "{theme:?}: Compact Settings duplicated 'Settings' heading in body"
                                );
                            }
                        } else if sec == crate::ui::SettingsSection::General {
                            if page == super::Page::Meetings {
                                assert!(texts.iter().any(|(_, txt)| txt == "Meeting archive"));
                            }
                            if page == super::Page::Insights {
                                for kpi in ["Today", "This week", "Pace", "Avg speed"] {
                                    assert!(texts.iter().any(|(_, txt)| txt == kpi), "Missing KPI '{kpi}'");
                                }
                            }
                        }
                    }
                }
            }
        }

        // Option 1 layout & orientation regressions at default Sidebar 920x720.
        app.settings.layout = crate::theme::LayoutId::Sidebar;
        app.settings.sidebar_collapsed = false;
        app.settings.theme = crate::theme::ThemeId::ClassicBlueprint;
        app.checklist.dismissed = false;
        let p_bp = app.settings.theme.palette();
        let run_sidebar_page = |app: &mut super::DraftrApp,
                                pg: super::Page,
                                sec: crate::ui::SettingsSection| {
            app.page = pg;
            app.settings_ui.section = sec;
            // Run two frames so ScrollArea/Grid layout rects settle cleanly.
            let mut out = eframe::egui::FullOutput::default();
            for _ in 0..2 {
                app.tour_registry.begin_frame();
                out = ctx.run(
                    eframe::egui::RawInput {
                        screen_rect: Some(eframe::egui::Rect::from_min_size(
                            eframe::egui::Pos2::ZERO,
                            eframe::egui::vec2(920.0, 720.0),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        let _ = app.render_shell(ctx, &p_bp);
                    },
                );
            }
            let mut boxes = Vec::new();
            let mut circles = Vec::new();
            for c in &out.shapes {
                collect_text_boxes_and_circles(&c.shape, &mut boxes, &mut circles);
            }
            (boxes, circles)
        };

        // 1. Sidebar checklist renders top-to-bottom (Setup header above Next item)
        //    and Home Hero ("Ready when you are") renders ABOVE the Tip carousel.
        let (home_boxes, _) = run_sidebar_page(&mut app, super::Page::Dictate, crate::ui::SettingsSection::General);
        let setup_y = home_boxes
            .iter()
            .find(|(_, t)| t.starts_with("Setup"))
            .map(|(r, _)| r.top())
            .expect("Sidebar setup title must render");
        let next_y = home_boxes
            .iter()
            .find(|(_, t)| t.starts_with("Next:"))
            .map(|(r, _)| r.top())
            .expect("Sidebar setup next item must render");
        assert!(
            setup_y < next_y,
            "Sidebar checklist rendered upside down: setup_y={setup_y}, next_y={next_y}"
        );
        let workspace_y = home_boxes
            .iter()
            .find(|(_, t)| t == "WORKSPACE")
            .map(|(r, _)| r.top())
            .expect("Sidebar WORKSPACE section header must render");
        assert!(
            setup_y < workspace_y,
            "Sidebar setup card must render above WORKSPACE nav: setup_y={setup_y}, workspace_y={workspace_y}"
        );
        assert!(
            home_boxes.iter().any(|(_, t)| t == "Voice test"),
            "Home hero rail must render Voice test drawer trigger"
        );
        assert!(
            home_boxes.iter().any(|(_, t)| t == "Audio file"),
            "Home hero rail must render Audio file drawer trigger"
        );
        assert!(
            home_boxes.iter().any(|(_, t)| t == "Recent"),
            "Home must render Recent section"
        );
        assert!(
            !home_boxes.iter().any(|(_, t)| t == "Latest dictations"),
            "Home must not duplicate Latest dictations sub-label"
        );
        assert!(
            home_boxes
                .iter()
                .any(|(_, t)| t.contains("Ship the native Rust UI across dark and light themes.")),
            "Recent dictations must be expanded by default"
        );
        assert!(
            !home_boxes.iter().any(|(_, t)| t == "Dictionary & snippets"),
            "Home must no longer render static Dictionary & snippets card"
        );
        assert!(
            !home_boxes.iter().any(|(_, t)| t == "Open Dictionary"),
            "Suggested vocabulary strip must stay hidden when vocab_suggestions is empty"
        );
        let hero_y = home_boxes
            .iter()
            .find(|(_, t)| t == "Ready when you are")
            .map(|(r, _)| r.top())
            .expect("Home Hero title must render");
        let recent_y = home_boxes
            .iter()
            .find(|(_, t)| t == "Recent")
            .map(|(r, _)| r.top())
            .expect("Home Recent title must render");
        let tip_y = home_boxes
            .iter()
            .find(|(_, t)| t == "TIP")
            .map(|(r, _)| r.top())
            .expect("Home slim TIP footer must render");
        assert!(
            hero_y < recent_y && recent_y < tip_y,
            "Home hierarchy must place Hero < Recent < Tips: hero_y={hero_y}, recent_y={recent_y}, tip_y={tip_y}"
        );

        // 2. The one-page editor keeps its keyboard entry and recipe controls visible.
        let (tf_boxes, _) = run_sidebar_page(&mut app, super::Page::Transforms, crate::ui::SettingsSection::General);
        let toolbar = app.tour_registry.rect_of("transforms.grid")
            .expect("Transforms tour anchor must exist");
        assert!(toolbar.height() < 100.0, "Transforms controls should fit in a short toolbar");
        for label in ["Edit selection", "Manage recipes"] {
            assert!(tf_boxes.iter().any(|(rect, text)| text == label && toolbar.contains_rect(*rect)),
                "{label} should be visible in the Transforms toolbar");
        }

        // 4. Help feature cards wrap horizontally & search icon leads on the left.
        let (help_boxes, help_circles) = run_sidebar_page(&mut app, super::Page::Help, crate::ui::SettingsSection::General);
        let help_desc = help_boxes
            .iter()
            .find(|(_, t)| t.contains("Hold your hotkey"))
            .map(|(r, _)| *r)
            .expect("Help feature description must render");
        assert!(
            help_desc.width() > 80.0 && help_desc.height() < 120.0,
            "Help feature description collapsed: {help_desc:?}"
        );
        let help_hint = help_boxes
            .iter()
            .find(|(_, t)| t.contains("Search features"))
            .map(|(r, _)| *r)
            .expect("Help search hint must render");
        assert!(
            help_circles.iter().any(|c| c.y >= help_hint.top() - 8.0 && c.y <= help_hint.bottom() + 8.0 && c.x < help_hint.left()),
            "Help search icon must sit to the left of hint {help_hint:?}; circles={help_circles:?}"
        );

        // 5. Settings 6-tab rocker stays on 1 row at 920x720 Sidebar & filter icon sits left.
        assert_eq!(crate::ui::SettingsSection::ALL.len(), 6);
        let (set_boxes, set_circles) = run_sidebar_page(&mut app, super::Page::Settings, crate::ui::SettingsSection::General);
        let mut tab_ys = Vec::new();
        for sec in crate::ui::SettingsSection::ALL {
            let lbl = sec.label();
            let y = set_boxes
                .iter()
                .filter(|(r, t)| t == lbl && r.left() > 210.0 && r.top() < 180.0)
                .map(|(r, _)| r.center().y)
                .next()
                .unwrap_or_else(|| panic!("Settings tab '{lbl}' missing in rocker"));
            tab_ys.push(y);
        }
        let min_y = tab_ys.iter().copied().fold(f32::INFINITY, f32::min);
        let max_y = tab_ys.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(
            (max_y - min_y) <= 4.0,
            "Settings 6-tab rocker wrapped across multiple rows at 920x720 Sidebar: tab_ys={tab_ys:?}"
        );
        let set_hint = set_boxes
            .iter()
            .find(|(_, t)| t.contains("Filter settings"))
            .map(|(r, _)| *r)
            .expect("Settings filter hint must render");
        assert!(
            set_circles.iter().any(|c| c.y >= set_hint.top() - 8.0 && c.y <= set_hint.bottom() + 8.0 && c.x < set_hint.left()),
            "Settings filter search icon must sit to the left of hint {set_hint:?}; circles={set_circles:?}"
        );

        // 3. The Proof sheet, Explore-five-AI-rewrites drawer, and Level bar render under Voice & AI
        //    below Section 1, have no duplicate radios, and support keyboard selection.
        let style_ctx = eframe::egui::Context::default();
        style_ctx.set_fonts(fonts.clone());
        style_ctx.enable_accesskit();
        app.page = super::Page::Settings;
        app.settings_ui.section = crate::ui::SettingsSection::VoiceAi;
        app.settings_ui.style_ui.tone_comparison.open = true;
        app.tour_registry.request_reveal("settings.writing_preferences");
        let mut style_t = 0.0_f64;
        let mut style_out = eframe::egui::FullOutput::default();
        for _ in 0..8 {
            style_t += 0.1;
            app.tour_registry.begin_frame();
            style_out = style_ctx.run(
                eframe::egui::RawInput {
                    time: Some(style_t),
                    screen_rect: Some(eframe::egui::Rect::from_min_size(
                        eframe::egui::Pos2::ZERO,
                        eframe::egui::vec2(920.0, 720.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    let _ = app.render_shell(ctx, &p_bp);
                },
            );
        }
        let mut style_boxes = Vec::new();
        let mut style_circles = Vec::new();
        for c in &style_out.shapes {
            collect_text_boxes_and_circles(&c.shape, &mut style_boxes, &mut style_circles);
        }
        let style_cards = app
            .tour_registry
            .rect_of("settings.dictation_tone")
            .expect("Dictation tone group must exist");
        assert!(
            style_cards.width() > 300.0 && style_cards.height() > 180.0,
            "Style Proof sheet + level bar collapsed: {style_cards:?}"
        );
        assert!(
            style_boxes.iter().any(|(_, t)| t == "Explore five AI rewrites"),
            "Explore five AI rewrites drawer toggle must render"
        );
        let neutral_quote = style_boxes
            .iter()
            .filter(|(r, t)| t.contains("Sounds good, I'll follow up after lunch.") && style_cards.contains_rect(*r))
            .map(|(r, _)| *r)
            .next()
            .unwrap_or_else(|| {
                let matches: Vec<_> = style_boxes
                    .iter()
                    .filter(|(_, t)| t.contains("Sounds good"))
                    .collect();
                panic!("Selected Neutral deterministic preview must render inside drawer: style_cards={style_cards:?}, matches={matches:?}");
            });
        assert!(
            neutral_quote.width() > 60.0,
            "Neutral style preview collapsed to 1-char column: width={}",
            neutral_quote.width()
        );
        use eframe::egui::{Event, Id, Key, Modifiers};
        use crate::style_profile::{StyleCategory, StyleLevel};
        let seg_id = style_ctx
            .data(|d| d.get_temp::<Id>(Id::new("style_level_seg_id")))
            .expect("style_level_seg ID must be recorded");
        style_ctx.memory_mut(|memory| memory.request_focus(seg_id));
        for key in [Key::Tab, Key::ArrowRight] {
            style_t += 0.1;
            let events = if key == Key::Tab {
                vec![]
            } else {
                vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]
            };
            let out_kb = style_ctx.run(
                eframe::egui::RawInput {
                    time: Some(style_t),
                    screen_rect: Some(eframe::egui::Rect::from_min_size(
                        eframe::egui::Pos2::ZERO,
                        eframe::egui::vec2(920.0, 720.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    let actions = app.render_shell(ctx, &p_bp);
                    app.handle_actions(ctx, actions);
                },
            );
            if key == Key::Tab {
                assert!(style_ctx.memory(|memory| memory.has_focus(seg_id)));
                let radio_count = out_kb
                    .platform_output
                    .accesskit_update
                    .as_ref()
                    .map(|tree| {
                        tree.nodes
                            .iter()
                            .filter(|(_, n)| n.role() == eframe::egui::accesskit::Role::RadioButton)
                            .count()
                    })
                    .unwrap_or(0);
                assert_eq!(radio_count, 0, "Drawer must not expose duplicate RadioButton nodes");
            }
        }
        assert_eq!(
            app.style_profile.config_for(StyleCategory::Other).level,
            StyleLevel::Formal,
        );
        assert!(!app.style_profile.config_for(StyleCategory::Other).keep_contractions);
        // Tab moves from style_level_seg directly to the Fine-tune disclosure header Button (with focus ring), and Enter opens it.
        let mut fine_tune_focused_tree: Option<eframe::egui::accesskit::TreeUpdate> = None;
        for key in [Key::Tab, Key::Enter] {
            style_t += 0.1;
            let tab_out = style_ctx.run(
                eframe::egui::RawInput {
                    time: Some(style_t),
                    screen_rect: Some(eframe::egui::Rect::from_min_size(
                        eframe::egui::Pos2::ZERO,
                        eframe::egui::vec2(920.0, 720.0),
                    )),
                    events: vec![Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    }],
                    ..Default::default()
                },
                |ctx| {
                    let actions = app.render_shell(ctx, &p_bp);
                    app.handle_actions(ctx, actions);
                },
            );
            if key == Key::Tab {
                fine_tune_focused_tree = tab_out.platform_output.accesskit_update;
            }
        }
        if let Some(tree) = fine_tune_focused_tree {
            let focused_node = tree.nodes.iter().find(|(id, _)| *id == tree.focus);
            assert!(
                focused_node.is_some_and(|(_, n)| {
                    n.role() == eframe::egui::accesskit::Role::Button
                        && n.label() == Some("Fine-tune")
                }),
                "Single Tab from style_level_seg must focus the Fine-tune Button header directly, got focus={:?}",
                focused_node.map(|(_, n)| (n.role(), n.label()))
            );
        }
        assert!(app.settings_ui.style_ui.fine_tune_open, "Tab + Enter must toggle Fine-tune disclosure");
        app.settings_ui.style_ui.fine_tune_open = false;
        app.settings_ui.style_ui.tone_comparison.open = false;

        // With an open ComboBox popup in Voice Modal 1, DraftrApp::shortcuts() must not steal Esc to close Modal 1.
        app.page = super::Page::Settings;
        app.settings_ui.section = crate::ui::SettingsSection::VoiceAi;
        app.settings_ui.voice_modal = 1;
        style_ctx.memory_mut(|m| m.open_popup(Id::new("app_shortcuts_voice_popup")));
        let _ = style_ctx.run(
            eframe::egui::RawInput {
                events: vec![Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| app.shortcuts(ctx),
        );
        assert_eq!(
            app.settings_ui.voice_modal, 1,
            "app.shortcuts Esc must yield when a popup inside Voice modal is open"
        );
        style_ctx.memory_mut(|m| m.close_popup());
        app.settings_ui.voice_modal = 0;

        app.handle_deeplink_target(crate::deeplink::DeepLinkTarget::Settings("snippets".into()));
        assert_eq!(app.page, super::Page::Dictionary);
        assert_eq!(app.dictionary_ui.tab, crate::ui::DictionaryTab::Snippets);

        // 6. Prompt Lab renders title in Sidebar, On-device/Cloud runtime tag, and hides "Saved locally" at 0 words.
        app.lab_ui.draft.clear();
        app.lab_ui.saved_note = "Saved locally".into();
        let (lab_sb_boxes, _) = run_sidebar_page(&mut app, super::Page::Lab, crate::ui::SettingsSection::General);
        assert!(
            lab_sb_boxes.iter().any(|(r, t)| t == "Prompt Lab" && r.left() > 210.0 && r.top() < 120.0),
            "Prompt Lab page header must render in Sidebar layout"
        );
        assert!(
            lab_sb_boxes.iter().any(|(_, t)| t.starts_with("Models ·") && (t.ends_with("On-device") || t.ends_with("Cloud"))),
            "Models dropdown must include On-device or Cloud runtime tag"
        );
        assert!(
            !lab_sb_boxes.iter().any(|(_, t)| t == "Saved locally"),
            "Empty 0-word Prompt Lab must hide 'Saved locally' indicator"
        );

        // 7. Insights hides percentile comparisons when total_dictations < 5.
        let prev_insights = app.insights_report.clone();
        let prev_dirty = app.insights_dirty;
        app.insights_ui.tab = crate::ui::InsightsTab::Overview;
        app.insights_dirty = false;
        app.insights_report.total_dictations = 2;
        app.insights_report.personal_wpm_percentile = Some(100);
        app.insights_report.avg_wpm = 140.0;
        let (ins_boxes, _) = run_sidebar_page(&mut app, super::Page::Insights, crate::ui::SettingsSection::General);
        assert!(
            !ins_boxes.iter().any(|(_, t)| t.contains("Faster than")),
            "Insights must hide 'Faster than %' rank below 5 dictations"
        );
        assert!(
            ins_boxes.iter().any(|(_, t)| t.contains("2 of 5 sessions")),
            "Insights must show '2 of 5 sessions' threshold guidance"
        );
        app.insights_report = prev_insights;
        app.insights_dirty = prev_dirty;

        // Regression: Compact Prompt Lab open drawer + floating annotation clear compact dock + footer.
        app.settings.layout = crate::theme::LayoutId::Compact;
        app.settings.theme = crate::theme::ThemeId::WarmCharcoal;
        app.page = super::Page::Lab;
        app.lab_ui.draft = "Test prompt draft for compact drawer spacing".into();
        app.lab_ui.prev_draft = Some("Earlier revision".into());
        app.lab_ui.revisions = vec![(0, "v1".into()), (1, "v2 · Engineered".into())];
        app.lab_ui.current_rev = 1;
        app.lab_ui.show_more_menu = true;
        app.lab_ui.floating_annotation = Some(crate::ui::FloatingAnnotationState {
            quote: "compact drawer".into(),
            note: "Must stay above footer".into(),
            anchor_pos: [300.0, 720.0],
            opened_frame: 0,
            needs_focus: false,
        });
        let p_warm = app.settings.theme.palette();
        let mut lab_out = eframe::egui::FullOutput::default();
        for _ in 0..2 {
            lab_out = ctx.run(
                eframe::egui::RawInput {
                    screen_rect: Some(eframe::egui::Rect::from_min_size(
                        eframe::egui::Pos2::ZERO,
                        eframe::egui::vec2(480.0, 760.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    let _ = app.render_shell(ctx, &p_warm);
                },
            );
        }
        let mut lab_texts = Vec::new();
        for clipped in &lab_out.shapes {
            collect_texts(&clipped.shape, &mut lab_texts);
        }
        let drawer_item_y = lab_texts
            .iter()
            .find(|(_, txt)| txt == "Save favorite")
            .map(|(pos, _)| pos.y)
            .expect("Compact Lab More menu drawer item must render");
        assert!(
            drawer_item_y < 630.0,
            "Compact Lab drawer item y={drawer_item_y} overlaps lab-compact-footer / compact-dock"
        );
        let float_btn_y = lab_texts
            .iter()
            .find(|(_, txt)| txt == "Pin note")
            .map(|(pos, _)| pos.y)
            .expect("Floating annotation Pin note button must render");
        assert!(
            float_btn_y < 635.0,
            "Floating annotation Pin note y={float_btn_y} overlaps lab-compact-footer / compact-dock"
        );
        assert!(
            lab_texts.iter().any(|(_, txt)| txt == "Changes"),
            "Narrow Prompt Lab header must still show Changes toggle"
        );

        // Regression: Medium-width Meetings header renders audio source pill once (no duplication).
        app.settings.layout = crate::theme::LayoutId::Desk;
        app.page = super::Page::Meetings;
        let meet_out = ctx.run(
            eframe::egui::RawInput {
                screen_rect: Some(eframe::egui::Rect::from_min_size(
                    eframe::egui::Pos2::ZERO,
                    eframe::egui::vec2(510.0, 760.0),
                )),
                ..Default::default()
            },
            |ctx| {
                let _ = app.render_shell(ctx, &p_warm);
            },
        );
        let mut meet_texts = Vec::new();
        for clipped in &meet_out.shapes {
            collect_texts(&clipped.shape, &mut meet_texts);
        }
        let pill_count = meet_texts
            .iter()
            .filter(|(_, txt)| txt == "Mic + system audio" || txt == "Mic only")
            .count();
        assert_eq!(pill_count, 1, "Expected 1 audio source pill at medium width, got {pill_count}");

        // Regression: Dictate renders "Transcribe audio file" in Compact 480x760 both idle and with result.
        app.settings.layout = crate::theme::LayoutId::Compact;
        app.page = super::Page::Dictate;
        app.file_import = crate::engine::FileImportSnapshot {
            active: false,
            file_name: "standup.m4a".into(),
            progress: 1.0,
            status: "Done (42 s).".into(),
            transcript: "Reviewed the roadmap and agreed to test WAV and M4A import.".into(),
            error: None,
            duration_secs: 42,
        };
        let dict_out = ctx.run(
            eframe::egui::RawInput {
                screen_rect: Some(eframe::egui::Rect::from_min_size(
                    eframe::egui::Pos2::ZERO,
                    eframe::egui::vec2(480.0, 760.0),
                )),
                ..Default::default()
            },
            |ctx| {
                let _ = app.render_shell(ctx, &p_warm);
            },
        );
        let mut dict_texts = Vec::new();
        for clipped in &dict_out.shapes {
            collect_texts(&clipped.shape, &mut dict_texts);
        }
        assert!(
            dict_texts.iter().any(|(_, txt)| txt == "Transcribe audio file"),
            "Compact Dictate must render Transcribe audio file card"
        );
        assert!(
            dict_texts.iter().any(|(_, txt)| txt == "Send to Lab"),
            "Compact Dictate must render Send to Lab button for file transcript"
        );

        // SendAudioImportToLab archives existing Prompt Lab draft rather than overwriting it.
        app.handle_actions(
            &ctx,
            vec![
                crate::ui::UiAction::LabDraftChanged("Existing unsent draft".into()),
                crate::ui::UiAction::LabDraftBlurred,
                crate::ui::UiAction::SendAudioImportToLab,
            ],
        );
        assert_eq!(app.page, super::Page::Lab);
        assert_eq!(
            app.lab_ui.draft,
            "Reviewed the roadmap and agreed to test WAV and M4A import."
        );
        assert!(
            !app.lab_ui.archived.is_empty(),
            "Previous Lab draft must be archived before loading file transcript"
        );

        remove_test_profile(&path);
    }

    #[test]
    fn audio_import_lab_guards_and_settings_file_import_mutual_exclusion() {
        let path = test_profile("audio-import-guards");
        let mut app = make_test_app(&path);
        let ctx = eframe::egui::Context::default();

        // 1. CopyAudioImport works cleanly in preview without touching OS clipboard.
        app.file_import = crate::engine::FileImportSnapshot {
            transcript: "Preview imported transcript".into(),
            ..Default::default()
        };
        app.handle_actions(&ctx, vec![crate::ui::UiAction::CopyAudioImport]);
        assert!(
            app.toast
                .as_ref()
                .is_some_and(|(msg, _)| msg == "Copied transcript")
        );

        // 2. SendAudioImportToLab preserves draft when lab_draft_save_error is set.
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::LabDraftChanged("Keep this draft".into())],
        );
        app.flush_lab_edits();
        app.lab_draft_save_error = Some("Disk full".into());
        app.handle_actions(&ctx, vec![crate::ui::UiAction::SendAudioImportToLab]);
        assert_eq!(app.lab_ui.draft, "Keep this draft");
        assert!(app.lab_ui.show_recovery);
        let retained = app
            .workspace
            .call("get_retained", &[])
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default();
        assert!(retained
            .iter()
            .any(|item| item.get("text").and_then(|v| v.as_str()) == Some("Preview imported transcript")));
        app.lab_draft_save_error = None;
        app.lab_ui.show_recovery = false;

        // 3. SendAudioImportToLab preserves draft and retains imported text if new_draft fails.
        let ws_file = path.join("workspace.json");
        let _ = std::fs::remove_file(&ws_file);
        std::fs::create_dir_all(&ws_file).unwrap();
        app.handle_actions(&ctx, vec![crate::ui::UiAction::SendAudioImportToLab]);
        assert_eq!(app.lab_ui.draft, "Keep this draft");
        assert!(app.lab_ui.show_recovery);
        let _ = std::fs::remove_dir_all(&ws_file);

        // 4. Active file import blocks engine/model/benchmark/install actions in UI & omnibox.
        app.core.file_import.lock().unwrap().active = true;
        app.toast = None;
        let prev_engine = app.settings.speech_engine;
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::SetSpeechEngine(
                crate::storage::SpeechChoice::WhisperCli,
            )],
        );
        assert_eq!(app.settings.speech_engine, prev_engine);
        assert!(app
            .toast
            .as_ref()
            .is_some_and(|(m, _)| m.contains("audio import")));

        app.toast = None;
        app.handle_actions(&ctx, vec![crate::ui::UiAction::StartBenchmark]);
        assert!(app
            .toast
            .as_ref()
            .is_some_and(|(m, _)| m.contains("audio import")));

        app.toast = None;
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::InstallSpeechModel(
                "whisper-tiny".into(),
            )],
        );
        assert!(app
            .toast
            .as_ref()
            .is_some_and(|(m, _)| m.contains("audio import")));

        app.toast = None;
        app.run_palette_cmd(&ctx, super::PCmd::ReloadEngine);
        assert!(app
            .toast
            .as_ref()
            .is_some_and(|(m, _)| m.contains("audio import")));

        remove_test_profile(&path);
    }

    #[test]
    fn settings_media_pause_renders_compact_480x760_and_toggles_persist() {
        fn collect_texts(shape: &eframe::egui::Shape, out: &mut Vec<(eframe::egui::Pos2, String)>) {
            match shape {
                eframe::egui::Shape::Text(t) => out.push((t.pos, t.galley.text().to_owned())),
                eframe::egui::Shape::Vec(items) => {
                    for item in items {
                        collect_texts(item, out);
                    }
                }
                _ => {}
            }
        }

        let path = test_profile("media-pause-ui");
        let mut app = make_test_app(&path);
        let ctx = eframe::egui::Context::default();
        let mut fonts = eframe::egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&eframe::egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "serif", "lantern-transcript"] {
            fonts
                .families
                .insert(eframe::egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts.clone());

        // Verify defaults in app + core.settings.
        assert!(!app.settings.auto_pause_media);
        assert!(app.settings.auto_resume_media);

        // Render Settings with filter "media" -> 1-click Jump-to result opens General Behavior at 920x960 Desk.
        app.settings.layout = crate::theme::LayoutId::Desk;
        app.page = super::Page::Settings;
        app.settings_ui.section = crate::ui::SettingsSection::Appearance;
        app.settings_ui.filter = "media".into();

        let p = app.settings.theme.palette();
        let mut desk_out = eframe::egui::FullOutput::default();
        for _ in 0..2 {
            desk_out = ctx.run(
                eframe::egui::RawInput {
                    screen_rect: Some(eframe::egui::Rect::from_min_size(
                        eframe::egui::Pos2::ZERO,
                        eframe::egui::vec2(920.0, 960.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    let _ = app.render_shell(ctx, &p);
                },
            );
        }
        assert_eq!(
            app.settings_ui.section,
            crate::ui::SettingsSection::Appearance,
            "typing 'media' shows jump-to results without yanking tabs before clicking"
        );
        let mut pre_texts = Vec::new();
        for clipped in &desk_out.shapes {
            collect_texts(&clipped.shape, &mut pre_texts);
        }
        let jump_pos = pre_texts
            .iter()
            .find(|(_, txt)| txt == "App mode, startup & behavior")
            .map(|(pos, _)| *pos + eframe::egui::vec2(12.0, 6.0))
            .expect("Search jump-to list must show 'App mode, startup & behavior' for 'media'");
        for pressed in [true, false] {
            let _ = ctx.run(
                eframe::egui::RawInput {
                    screen_rect: Some(eframe::egui::Rect::from_min_size(
                        eframe::egui::Pos2::ZERO,
                        eframe::egui::vec2(920.0, 960.0),
                    )),
                    events: vec![
                        eframe::egui::Event::PointerMoved(jump_pos),
                        eframe::egui::Event::PointerButton {
                            pos: jump_pos,
                            button: eframe::egui::PointerButton::Primary,
                            pressed,
                            modifiers: eframe::egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    let _ = app.render_shell(ctx, &p);
                },
            );
        }
        desk_out = ctx.run(
            eframe::egui::RawInput {
                screen_rect: Some(eframe::egui::Rect::from_min_size(
                    eframe::egui::Pos2::ZERO,
                    eframe::egui::vec2(920.0, 960.0),
                )),
                ..Default::default()
            },
            |ctx| {
                let _ = app.render_shell(ctx, &p);
            },
        );
        assert_eq!(
            app.settings_ui.section,
            crate::ui::SettingsSection::General,
            "1-click jump on 'media' result must switch to SettingsSection::General"
        );
        let mut desk_texts = Vec::new();
        for clipped in &desk_out.shapes {
            collect_texts(&clipped.shape, &mut desk_texts);
        }
        assert!(
            desk_texts
                .iter()
                .any(|(_, txt)| txt == "Pause playing media while dictating"),
            "Desk General Settings must render 'Pause playing media while dictating'"
        );
        assert!(
            desk_texts
                .iter()
                .any(|(_, txt)| txt == "Auto-resume when recording stops"),
            "Desk General Settings must render 'Auto-resume when recording stops'"
        );

        // Render Settings -> General at 480x760 Compact and scroll through Behavior and Screen Assistant cards.
        app.settings.layout = crate::theme::LayoutId::Compact;
        let mut seen_texts = Vec::new();
        for frame_idx in 0..8 {
            let mut events = vec![eframe::egui::Event::PointerMoved(eframe::egui::pos2(240.0, 400.0))];
            if frame_idx >= 1 && frame_idx <= 4 {
                events.push(eframe::egui::Event::MouseWheel {
                    unit: eframe::egui::MouseWheelUnit::Point,
                    delta: eframe::egui::vec2(0.0, -300.0),
                    modifiers: eframe::egui::Modifiers::NONE,
                });
            }
            let out = ctx.run(
                eframe::egui::RawInput {
                    screen_rect: Some(eframe::egui::Rect::from_min_size(
                        eframe::egui::Pos2::ZERO,
                        eframe::egui::vec2(480.0, 760.0),
                    )),
                    time: Some(1.0 + frame_idx as f64 * 0.1),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    let _ = app.render_shell(ctx, &p);
                },
            );
            for clipped in &out.shapes {
                collect_texts(&clipped.shape, &mut seen_texts);
            }
        }
        let texts = seen_texts;
        for (_, txt) in &texts {
            assert!(
                !txt.contains('\u{2713}') && !txt.contains('\u{25be}'),
                "found missing-glyph unicode in {txt:?}"
            );
        }
        assert!(
            texts
                .iter()
                .any(|(pos, txt)| txt == "Pause playing media while dictating" && pos.x < 460.0 && pos.y < 700.0),
            "Compact 480x760 General Settings must render 'Pause playing media while dictating' cleanly"
        );
        assert!(
            texts
                .iter()
                .any(|(pos, txt)| txt == "Auto-resume when recording stops" && pos.x < 460.0 && pos.y < 700.0),
            "Compact 480x760 General Settings must render 'Auto-resume when recording stops' cleanly"
        );

        // Verify UI actions update both app.settings and core.settings via persist().
        app.handle_actions(
            &ctx,
            vec![
                crate::ui::UiAction::SetAutoPauseMedia(true),
                crate::ui::UiAction::SetAutoResumeMedia(false),
            ],
        );
        app.persist();
        assert!(app.settings.auto_pause_media);
        assert!(!app.settings.auto_resume_media);
        let core_s = app.core.settings.lock().unwrap().clone();
        assert!(core_s.auto_pause_media);
        assert!(!core_s.auto_resume_media);

        remove_test_profile(&path);
    }

    #[test]
    fn settings_behavior_toggles_align_right_and_omit_text_in_desk_and_compact() {
        fn collect_texts_and_slots(
            shape: &eframe::egui::Shape,
            texts: &mut Vec<(eframe::egui::Pos2, String)>,
            slots: &mut Vec<eframe::egui::Rect>,
        ) {
            match shape {
                eframe::egui::Shape::Text(t) => texts.push((t.pos, t.galley.text().to_owned())),
                eframe::egui::Shape::Rect(r) => {
                    if (r.rect.width() - crate::ui::widgets::TOGGLE_WIDTH).abs() < 0.5
                        && (r.rect.height() - 20.0).abs() < 0.5
                    {
                        slots.push(r.rect);
                    }
                }
                eframe::egui::Shape::Vec(items) => {
                    for item in items {
                        collect_texts_and_slots(item, texts, slots);
                    }
                }
                _ => {}
            }
        }

        let path = test_profile("behavior-toggle-layout");
        let mut app = make_test_app(&path);
        let ctx = eframe::egui::Context::default();
        let mut fonts = eframe::egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&eframe::egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "serif", "lantern-transcript"] {
            fonts
                .families
                .insert(eframe::egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts.clone());
        app.page = super::Page::Settings;
        app.settings_ui.section = crate::ui::SettingsSection::General;
        let p = app.settings.theme.palette();

        let mut sim_time = 0.0_f64;

        for (layout, size, label, scroll_steps) in [
            (crate::theme::LayoutId::Desk, eframe::egui::vec2(920.0, 960.0), "Desk 920x960", 1),
            (crate::theme::LayoutId::Compact, eframe::egui::vec2(480.0, 760.0), "Compact 480x760", 6),
        ] {
            app.settings.layout = layout;
            let behavior_titles = [
                "Live preview",
                "Floating card",
                "Sound cues",
                "Restore clipboard",
                "Quiet / whisper mode",
                "Pause playing media while dictating",
                "Auto-resume when recording stops",
            ];
            let mut seen_aligned = std::collections::HashMap::<&'static str, f32>::new();

            for frame in 0..=scroll_steps {
                let mut events = vec![eframe::egui::Event::PointerMoved(eframe::egui::pos2(
                    size.x * 0.65,
                    size.y * 0.5,
                ))];
                if frame >= 1 {
                    events.push(eframe::egui::Event::MouseWheel {
                        unit: eframe::egui::MouseWheelUnit::Point,
                        delta: eframe::egui::vec2(0.0, -160.0),
                        modifiers: eframe::egui::Modifiers::NONE,
                    });
                }
                let out = ctx.run(
                    eframe::egui::RawInput {
                        screen_rect: Some(eframe::egui::Rect::from_min_size(
                            eframe::egui::Pos2::ZERO,
                            size,
                        )),
                        time: Some(sim_time),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        let _ = app.render_shell(ctx, &p);
                    },
                );
                sim_time += 0.05;

                let mut texts = Vec::new();
                let mut slots = Vec::new();
                for clipped in &out.shapes {
                    collect_texts_and_slots(&clipped.shape, &mut texts, &mut slots);
                }

                for title in behavior_titles {
                    if let Some(title_pos) =
                        texts.iter().find_map(|(pos, txt)| (txt == title).then_some(*pos))
                    {
                        if let Some(slot) = slots.iter().find(|r| {
                            r.min.x > title_pos.x + 80.0 && (r.min.y - title_pos.y).abs() < 12.0
                        }) {
                            assert!(
                                slot.right() < size.x - 10.0,
                                "{label}: '{title}' toggle {slot:?} clipped past viewport {size:?}"
                            );
                            seen_aligned.entry(title).or_insert(slot.right());
                        }
                    }
                }

                for slot in &slots {
                    for (pos, txt) in &texts {
                        if slot.contains(*pos) {
                            assert!(
                                txt != "On" && txt != "Off",
                                "{label}: toggle slot {slot:?} must not contain '{txt}' text"
                            );
                        }
                    }
                }
            }

            for title in behavior_titles {
                assert!(
                    seen_aligned.contains_key(title),
                    "{label}: '{title}' never showed a right-aligned 42x20 toggle on the same row"
                );
            }
            let first_right = seen_aligned["Live preview"];
            for (title, right_edge) in &seen_aligned {
                assert!(
                    (right_edge - first_right).abs() < 1.5,
                    "{label}: '{title}' right edge {right_edge:.1} drifted from 'Live preview' {first_right:.1}"
                );
            }
        }

        // Also check PromptLab's "Allow paid cloud APIs" toggle + warning badge layout.
        app.settings.layout = crate::theme::LayoutId::Compact;
        app.settings_ui.section = crate::ui::SettingsSection::PromptLab;
        app.settings.cloud_enabled = false;
        app.settings.prompt_engine = crate::storage::PromptProvider::Anthropic;
        let mut cloud_verified = false;
        for frame in 0..=4 {
            let mut events = vec![eframe::egui::Event::PointerMoved(eframe::egui::pos2(240.0, 400.0))];
            if frame >= 1 {
                events.push(eframe::egui::Event::MouseWheel {
                    unit: eframe::egui::MouseWheelUnit::Point,
                    delta: eframe::egui::vec2(0.0, -240.0),
                    modifiers: eframe::egui::Modifiers::NONE,
                });
            }
            let out = ctx.run(
                eframe::egui::RawInput {
                    screen_rect: Some(eframe::egui::Rect::from_min_size(
                        eframe::egui::Pos2::ZERO,
                        eframe::egui::vec2(480.0, 760.0),
                    )),
                    time: Some(sim_time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    let _ = app.render_shell(ctx, &p);
                },
            );
            sim_time += 0.05;
            let mut texts = Vec::new();
            let mut slots = Vec::new();
            for clipped in &out.shapes {
                collect_texts_and_slots(&clipped.shape, &mut texts, &mut slots);
            }
            if let (Some(title_pos), Some(badge_pos)) = (
                texts.iter().find_map(|(pos, txt)| (txt == "Allow paid cloud APIs").then_some(*pos)),
                texts
                    .iter()
                    .find_map(|(pos, txt)| (txt == "Required for selected cloud AI").then_some(*pos)),
            ) {
                let aligned_slot = slots.iter().find(|r| {
                    r.min.x > title_pos.x + 80.0 && (r.min.y - title_pos.y).abs() < 12.0
                });
                assert!(
                    aligned_slot.is_some(),
                    "Compact PromptLab: 'Allow paid cloud APIs' must have a right-aligned 42x20 toggle"
                );
                assert!(
                    badge_pos.y > title_pos.y + 16.0,
                    "Compact PromptLab: warning badge {badge_pos:?} must sit below toggle title {title_pos:?}"
                );
                cloud_verified = true;
                break;
            }
        }
        assert!(cloud_verified, "Compact PromptLab: never observed 'Allow paid cloud APIs' + warning badge");

        remove_test_profile(&path);
    }

    #[test]
    fn screen_assistant_event_preserves_lab_and_sends_safely_when_requested() {
        let path = test_profile("screen-assistant-isolation");
        let mut app = make_test_app(&path);
        let ctx = eframe::egui::Context::default();

        app.lab_ui.draft = "Original Prompt Lab draft".into();
        let _ = app.save_lab_text("Original Prompt Lab draft");
        app.core.emit(crate::engine::UiEvent::AssistantReply(crate::engine::AssistantReply {
            question: "What is failing in the terminal?".into(),
            answer: "Port 8080 is already bound by another process.".into(),
            app_name: Some("Windows Terminal".into()),
            scope_label: "Active window".into(),
            provider_label: "Gemini (gemini-3.5-flash-lite)".into(),
            tts_note: None,
            error: None,
            streaming: false,
        }));
        app.drain_events();

        // Delivering an assistant reply must NEVER alter Prompt Lab or retained recovery.
        assert_eq!(app.lab_ui.draft, "Original Prompt Lab draft");
        assert!(app.retained.is_empty());
        assert_eq!(
            app.assistant_reply.as_ref().map(|r| r.answer.as_str()),
            Some("Port 8080 is already bound by another process.")
        );

        // Sending explicitly to Prompt Lab archives the old draft rather than overwriting it.
        app.handle_actions(&ctx, vec![crate::ui::UiAction::SendAssistantToLab]);
        assert_eq!(app.page, super::Page::Lab);
        assert_eq!(app.lab_ui.draft, "Port 8080 is already bound by another process.");
        assert!(
            app.lab_ui
                .archived
                .iter()
                .any(|item| item.text.contains("Original Prompt Lab draft")),
            "Previous Prompt Lab draft should be archived safely"
        );

        // Dismiss removes the Screen Assistant card cleanly.
        app.handle_actions(&ctx, vec![crate::ui::UiAction::DismissAssistantReply]);
        assert!(app.assistant_reply.is_none());

        // Lantern SendToLab/Dismiss on a Screen Assistant reply must never hijack unrelated `retained`.
        app.retained.push(("Unrelated missed dictation".into(), "Missed target".into()));
        app.handle_lantern_action(
            crate::lantern::Action::SendToLab,
            1,
            None,
            Some("New assistant answer".into()),
        );
        assert_eq!(app.lab_ui.draft, "New assistant answer");
        assert_eq!(app.retained.len(), 1);
        assert_eq!(app.retained[0].0, "Unrelated missed dictation");
        app.handle_lantern_action(
            crate::lantern::Action::Dismiss,
            1,
            None,
            Some("New assistant answer".into()),
        );
        assert_eq!(app.retained.len(), 1);

        remove_test_profile(&path);
    }

    #[test]
    fn legacy_style_opens_writing_preferences_from_cold_and_running_app() {
        use super::Page;
        use crate::{deeplink::parse_deeplink, ui::UiAction};
        use eframe::egui::{self, Event, Key, Modifiers};

        let profile = test_profile("legacy-style");
        let style_link = "draftr://page/style";
        for dictation_only in [false, true] {
            for entry in ["Ctrl+9", "direct", "action", "running link", "--page style", "pending link"] {
                let ctx = eframe::egui::Context::default();
                let mut app = make_test_app_on_page(&profile, Page::Dictate);
                app.settings.dictation_only = dictation_only;
                app.settings_ui.filter = "unrelated settings".into();
                match entry {
                    "Ctrl+9" => {
                        let _ = ctx.run(
                            egui::RawInput {
                                events: vec![Event::Key {
                                    key: Key::Num9,
                                    physical_key: None,
                                    pressed: true,
                                    repeat: false,
                                    modifiers: Modifiers::COMMAND,
                                }],
                                ..Default::default()
                            },
                            |ctx| app.shortcuts(ctx),
                        );
                    }
                    "direct" => app.handle_actions(&ctx, vec![UiAction::GoPage(Page::Style)]),
                    "action" => app.handle_actions(&ctx, vec![UiAction::OpenWritingPreferences]),
                    "running link" => app.handle_deeplink_target(parse_deeplink(style_link).unwrap()),
                    "--page style" | "pending link" => {
                        let page = Page::from_key("style").unwrap();
                        app.page = page;
                        app.apply_launch_navigation(Some(page), None, None);
                        if entry == "pending link" {
                            app.handle_deeplink_target(parse_deeplink(style_link).unwrap());
                        }
                    }
                    _ => unreachable!(),
                }
                assert_eq!(
                    app.page,
                    if dictation_only { Page::Dictate } else { Page::Settings },
                    "{entry}, Dictation Only = {dictation_only}",
                );
                assert_eq!(
                    app.tour_registry.requested_reveal(),
                    (!dictation_only).then_some("settings.writing_preferences"),
                    "{entry}",
                );
                if !dictation_only {
                    assert_eq!(app.settings_ui.section, SettingsSection::VoiceAi, "{entry}");
                    assert!(app.settings_ui.filter.is_empty(), "{entry}");
                }
            }
            let mut app = make_test_app_on_page(&profile, Page::Dictate);
            app.settings.dictation_only = dictation_only;
            app.tour_registry.clear_reveal();
            app.handle_deeplink_target(parse_deeplink("draftr://settings/voice-ai").unwrap());
            assert_eq!(app.page, Page::Settings);
            assert_eq!(app.settings_ui.section, SettingsSection::VoiceAi);
            assert!(app.tour_registry.requested_reveal().is_none());
            app.handle_deeplink_target(parse_deeplink("draftr://settings/snippets").unwrap());
            assert_eq!(app.page, Page::Dictionary);
            assert_eq!(app.dictionary_ui.tab, crate::ui::DictionaryTab::Snippets);
        }
        remove_test_profile(&profile);
    }

    #[test]
    fn writing_preferences_shares_context_and_fits_compact() {
        use super::Page;
        use crate::{style_profile::StyleCategory, ui::UiAction};
        use eframe::egui::{self, Event, Pos2, Rect, vec2};

        fn visible(output: &egui::FullOutput, label: &str) -> Vec<Rect> {
            output.shapes.iter().filter_map(|clipped| {
                let egui::Shape::Text(text) = &clipped.shape else { return None };
                let bounds = Rect::from_min_size(text.pos, text.galley.size());
                (clipped.clip_rect.contains_rect(bounds) && text.galley.text() == label).then_some(bounds)
            }).collect()
        }

        let profile = test_profile("writing-preferences-compact");
        let mut app = make_test_app_on_page(&profile, Page::Settings);
        app.settings.layout = crate::theme::LayoutId::Compact;
        app.settings_ui.section = SettingsSection::VoiceAi;
        let ctx = eframe::egui::Context::default();
        ctx.enable_accesskit();
        super::install_fonts(&ctx);
        let palette = app.settings.theme.palette();
        crate::theme::apply(&ctx, &palette, 1.0);
        let sample = "I’ll send the notes when the final check is complete.";
        app.style_profile.add_sample(StyleCategory::Other, sample, 42).unwrap();
        let frame = |app: &mut super::DraftrApp, events| {
            static TIME: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let t = TIME.fetch_add(1, std::sync::atomic::Ordering::Relaxed) as f64 * 0.1;
            ctx.run(
                egui::RawInput {
                    time: Some(t),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480.0, 760.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    let actions = app.render_shell(ctx, &palette);
                    assert!(!actions.iter().any(|a| matches!(a, UiAction::StartToneComparison { .. })));
                    app.handle_actions(ctx, actions);
                },
            )
        };
        let click = |app: &mut super::DraftrApp, pos| {
            frame(app, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(app, vec![Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
            frame(app, vec![])
        };
        let at = |output: &egui::FullOutput, label| visible(output, label).first().unwrap_or_else(|| {
            let positions: Vec<_> = output.shapes.iter().filter_map(|clipped| {
                let egui::Shape::Text(text) = &clipped.shape else { return None };
                Some((text.galley.text(), text.pos.y, clipped.clip_rect.bottom()))
            }).collect();
            panic!("{label} is outside the Compact view: {positions:?}")
        }).center();
        // Initial Voice & AI render puts Section 1 (Voice & AI core) at top above Writing preferences.
        let initial_out = frame(&mut app, vec![]);
        at(&initial_out, "Voice & AI");
        at(&initial_out, "Voice recognition");
        at(&initial_out, "In-app Dictate AI cleanup");

        // Trigger Writing preferences reveal (e.g., --page style / Ctrl+9 / History link) and settle Align::TOP scroll.
        app.tour_registry.request_reveal("settings.writing_preferences");
        let mut output = frame(&mut app, vec![]);
        for _ in 0..8 {
            output = frame(&mut app, vec![]);
        }
        let heading_rect = visible(&output, "Writing preferences")
            .into_iter()
            .next()
            .unwrap_or_else(|| {
                let wp: Vec<_> = output.shapes.iter().filter_map(|clipped| {
                    let egui::Shape::Text(text) = &clipped.shape else { return None };
                    text.galley.text().contains("Writing preferences").then(|| (text.pos, text.galley.size(), clipped.clip_rect))
                }).collect();
                panic!("Writing preferences heading must scroll to top of Compact view: wp={wp:?}, reveal={:?}", app.tour_registry.requested_reveal());
            });
        assert!(
            heading_rect.top() < 260.0,
            "Writing preferences heading should land near top on Align::TOP reveal, got {heading_rect:?}"
        );
        assert_eq!(visible(&output, "Other").len(), 1);
        assert!(visible(&output, "Explore five AI rewrites").len() == 1);
        assert!(!app.settings_ui.style_ui.fine_tune_open);
        assert!(!app.settings_ui.style_ui.samples_open);
        for label in [
            "Neutral",
            "Fine-tune",
            "Writing samples",
            "1 of 5",
        ] {
            at(&output, label);
        }

        // Open Fine-tune disclosure and switch Context from Other -> Email.
        let output = click(&mut app, at(&output, "Fine-tune"));
        assert!(app.settings_ui.style_ui.fine_tune_open);
        let output = click(&mut app, at(&output, "Other"));
        let output = click(&mut app, at(&output, "Email"));
        assert_eq!(app.settings_ui.style_ui.selected_category, StyleCategory::Email);
        assert_eq!(visible(&output, "Email").len(), 1);

        // Scroll Fine-tune's first row + toggle squarely into view, then click the stacked pill_toggle.
        frame(&mut app, vec![Event::PointerMoved(Pos2::new(240.0, 400.0))]);
        frame(
            &mut app,
            vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -360.0),
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let mut output = frame(&mut app, vec![]);
        for _ in 0..4 {
            output = frame(&mut app, vec![]);
        }
        let sub_rect = visible(&output, "\"sounds good\" instead of \"Sounds good\"")
            .into_iter()
            .next()
            .unwrap_or_else(|| {
                let _ = at(&output, "\"sounds good\" instead of \"Sounds good\"");
                unreachable!()
            });
        let checkboxes: Vec<_> = output
            .platform_output
            .accesskit_update
            .as_ref()
            .map(|tree| {
                tree.nodes
                    .iter()
                    .filter(|(_, n)| n.role() == egui::accesskit::Role::CheckBox)
                    .filter_map(|(id, n)| Some((*id, n.bounds()?)))
                    .collect()
            })
            .unwrap_or_default();
        let toggle_pos = checkboxes
            .iter()
            .find_map(|(_, b)| {
                (b.y0 >= f64::from(sub_rect.bottom()) && b.y0 <= f64::from(sub_rect.bottom()) + 60.0)
                    .then(|| Pos2::new(((b.x0 + b.x1) * 0.5) as f32, ((b.y0 + b.y1) * 0.5) as f32))
            })
            .unwrap_or_else(|| panic!("Lowercase first letter checkbox not found in {checkboxes:?} below {sub_rect:?}"));
        let old_other = app.style_profile.config_for(StyleCategory::Other);
        let old_email = app.style_profile.config_for(StyleCategory::Email);
        let output = click(&mut app, toggle_pos);
        assert_eq!(app.style_profile.config_for(StyleCategory::Other), old_other);
        assert_ne!(
            app.style_profile.config_for(StyleCategory::Email).lowercase_start,
            old_email.lowercase_start,
            "toggle click at {toggle_pos:?} (sub={sub_rect:?}, checkboxes={checkboxes:?}, clip={:?}) did not flip Email.lowercase_start",
            output.shapes.iter().map(|s| s.clip_rect).collect::<Vec<_>>()
        );

        let unsaved = "Keep this unfinished sample";
        app.settings_ui.style_ui.new_sample_text = unsaved.into();
        let _output = click(&mut app, at(&output, "Fine-tune"));
        assert!(!app.settings_ui.style_ui.fine_tune_open);
        assert_eq!(app.settings_ui.style_ui.new_sample_text, unsaved);
        assert!(app.style_profile.samples_for(StyleCategory::Email).is_empty());

        // Scroll back up to Context combo, switch to Other, open Writing samples disclosure,
        // and scroll to confirm sample + Dictionary link fit cleanly in Compact.
        frame(&mut app, vec![Event::PointerMoved(Pos2::new(240.0, 400.0))]);
        frame(
            &mut app,
            vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, 440.0),
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let output = frame(&mut app, vec![]);
        let output = click(&mut app, at(&output, "Email"));
        let output = click(&mut app, at(&output, "Other"));
        let _output = click(&mut app, at(&output, "Writing samples"));
        assert!(app.settings_ui.style_ui.samples_open);
        frame(&mut app, vec![Event::PointerMoved(Pos2::new(240.0, 400.0))]);
        frame(
            &mut app,
            vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -520.0),
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let output = frame(&mut app, vec![]);
        at(&output, sample);
        frame(
            &mut app,
            vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -260.0),
                modifiers: egui::Modifiers::NONE,
            }],
        );
        let output = frame(&mut app, vec![]);
        at(&output, "Dictionary & voice snippets");
        remove_test_profile(&profile);
    }

    #[test]
    fn writing_preferences_failed_saves_preserve_settings_and_sample_for_retry() {
        use crate::style_profile::{self, AutoCleanupLevel, StyleCategory};
        use crate::ui::UiAction;

        let profile = test_profile("writing-preferences-save");
        let mut app = make_test_app(&profile);
        let file = profile.join(style_profile::STYLE_FILENAME);
        let previous_file = profile.join("previous-style.json");
        app.style_profile_path = Some(file.clone());
        let category = StyleCategory::Email;
        let saved = app.style_profile.add_sample(category, "An existing sample.", 1).unwrap().id;
        let previous = app.style_profile.clone();
        style_profile::save_style_profile_to(&file, &previous).unwrap();
        std::fs::rename(&file, &previous_file).unwrap();
        std::fs::create_dir(&file).unwrap();
        let draft = "A sample to retry";
        app.settings_ui.style_ui.new_sample_text = draft.into();
        let ctx = eframe::egui::Context::default();
        for action in [
            UiAction::StyleSetFlags {
                category, lowercase_start: true, drop_trailing_period: true, keep_contractions: false,
            },
            UiAction::StyleSetAutoCleanup { category, level: AutoCleanupLevel::None },
            UiAction::StyleAddSample { category, text: draft.into() },
            UiAction::StyleImportSampleFromHistory { category, text: "A recent entry".into() },
            UiAction::StyleRemoveSample(saved),
        ] {
            app.handle_actions(&ctx, vec![action]);
            assert_eq!(app.style_profile, previous);
            assert_eq!(app.settings_ui.style_ui.new_sample_text, draft);
            assert!(app.settings_ui.style_ui.error.as_deref().unwrap().contains("Could not save"));
        }
        assert_eq!(style_profile::load_style_profile_from(&previous_file), previous);

        std::fs::remove_dir(&file).unwrap();
        std::fs::rename(&previous_file, &file).unwrap();
        app.handle_actions(&ctx, vec![UiAction::StyleAddSample { category, text: draft.into() }]);
        assert!(app.settings_ui.style_ui.new_sample_text.is_empty());
        assert!(app.settings_ui.style_ui.error.is_none());
        assert_eq!(app.style_profile.samples_for(category)[1].text, draft);
        assert_eq!(style_profile::load_style_profile_from(&file), app.style_profile);
        std::fs::remove_file(&file).unwrap();
        remove_test_profile(&profile);
    }

    #[test]
    fn wave3_page_routing_history_compat_and_deeplinks_work() {
        let path = test_profile("wave3-deeplinks");
        let mut app = make_test_app(&path);

        assert_eq!(
            super::Page::from_key_with_tab("history"),
            Some((super::Page::Insights, Some(crate::ui::InsightsTab::History)))
        );
        assert_eq!(super::Page::from_key("home"), Some(super::Page::Dictate));
        assert_eq!(super::Page::from_key("scratchpad"), Some(super::Page::Scratchpad));
        assert_eq!(super::Page::from_key("tasks"), Some(super::Page::Tasks));
        assert_eq!(super::Page::from_key("transforms"), Some(super::Page::Transforms));
        assert_eq!(super::Page::from_key("dictionary"), Some(super::Page::Dictionary));
        assert_eq!(super::Page::from_key("style"), Some(super::Page::Style));
        assert_eq!(super::Page::from_key("help"), Some(super::Page::Help));

        app.handle_deeplink_target(crate::deeplink::DeepLinkTarget::Page("history".into()));
        assert_eq!(app.page, super::Page::Insights);
        assert_eq!(app.insights_ui.tab, crate::ui::InsightsTab::History);

        app.handle_deeplink_target(crate::deeplink::DeepLinkTarget::Settings("integrations".into()));
        assert_eq!(app.page, super::Page::Settings);
        assert_eq!(app.settings_ui.section, SettingsSection::Integrations);

        app.handle_deeplink_target(crate::deeplink::DeepLinkTarget::Meeting("42".into()));
        assert_eq!(app.page, super::Page::Meetings);
        assert_eq!(app.meeting_ui.selected_meeting_id, Some(42));
        assert!(app.meeting_ui.expanded_transcripts.contains("42"));

        app.handle_deeplink_target(crate::deeplink::DeepLinkTarget::TourStart);
        assert!(app.tour_state.active);
        assert_eq!(app.page, super::Page::Dictate);
        assert_eq!(app.tour_registry.requested_reveal(), Some("dictate.puck"));

        app.handle_deeplink_target(crate::deeplink::DeepLinkTarget::TourMicQuiz);
        assert!(app.mic_quiz.open);

        app.handle_deeplink_target(crate::deeplink::DeepLinkTarget::TourSpotlight(
            "settings.local_ai".into(),
        ));
        assert!(app.tour_state.active);
        assert_eq!(app.page, super::Page::Settings);
        assert_eq!(app.settings_ui.section, SettingsSection::VoiceAi);

        for (alias, page, target) in [
            ("nav.lab", super::Page::Lab, "writing.tabs"),
            ("nav.transforms", super::Page::Transforms, "transforms.grid"),
            ("transforms-style", super::Page::Transforms, "transforms.grid"),
            ("nav.dictionary", super::Page::Dictionary, "dictionary.add"),
            ("dictionary-snippets", super::Page::Dictionary, "dictionary.add"),
            ("lab.editor", super::Page::Lab, "lab.editor"),
            ("nav.style", super::Page::Settings, "settings.writing_preferences"),
            ("style.cards", super::Page::Settings, "settings.writing_preferences"),
            ("settings.writing_preferences", super::Page::Settings, "settings.writing_preferences"),
        ] {
            app.handle_deeplink_target(crate::deeplink::DeepLinkTarget::TourSpotlight(alias.into()));
            assert_eq!(app.page, page, "{alias}");
            assert_eq!(app.tour_registry.requested_reveal(), Some(target), "{alias}");
            if target == "settings.writing_preferences" {
                assert_eq!(app.settings_ui.section, SettingsSection::VoiceAi, "{alias}");
            }
        }

        remove_test_profile(&path);
    }

    #[test]
    fn expanding_narrow_sidebar_requests_enough_width() {
        use crate::{theme::LayoutId, ui::UiAction};
        use eframe::egui::{self, Pos2, Rect, ViewportCommand, vec2};

        let path = test_profile("expand-narrow-sidebar");
        let mut app = make_test_app(&path);
        app.settings.layout = LayoutId::Sidebar;
        let ctx = eframe::egui::Context::default();

        for (width, was_collapsed, should_resize, should_collapse) in [
            (850.0, false, true, false),
            (850.0, true, true, false),
            (906.0, true, false, false),
            (960.0, false, false, true),
        ] {
            app.settings.sidebar_collapsed = was_collapsed;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 640.0))),
                    ..Default::default()
                },
                |ctx| app.handle_actions(ctx, vec![UiAction::ToggleSidebarCollapsed]),
            );
            let resize = output.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .iter()
                .find_map(|command| match command {
                    ViewportCommand::InnerSize(size) => Some(*size),
                    _ => None,
                });
            assert_eq!(resize, should_resize.then_some(vec2(906.0, 640.0)));
            assert_eq!(app.settings.sidebar_collapsed, should_collapse);
        }
        remove_test_profile(&path);
    }

    #[test]
    fn wave3_sidebar_autocollapse_and_multiline_shortcut_guards() {
        assert!(!super::effective_sidebar_collapsed(false, 920.0));
        assert!(!super::effective_sidebar_collapsed(false, 906.0));
        assert!(super::effective_sidebar_collapsed(false, 905.0));
        assert!(super::effective_sidebar_collapsed(false, 759.0));
        assert!(super::effective_sidebar_collapsed(true, 920.0));

        // Capture exclusion is explicitly bypassed in preview/screenshot/ui-check mode.
        assert!(!super::effective_capture_exclusion(true, true));
        assert!(super::effective_capture_exclusion(true, false));
        assert!(!super::effective_capture_exclusion(false, false));

        let path = test_profile("wave3-shortcut-guards");
        let mut app = make_test_app(&path);
        app.page = super::Page::Scratchpad;
        app.settings.sidebar_collapsed = false;
        let ctx = eframe::egui::Context::default();
        let mut fonts = eframe::egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&eframe::egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "brand", "serif", "lantern-transcript"] {
            fonts
                .families
                .insert(eframe::egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts.clone());
        let body_id = eframe::egui::Id::new(crate::ui::SCRATCHPAD_BODY_ID);

        // When multiline Scratchpad editor is focused, Ctrl+B, Ctrl+K, and Ctrl+1..9 MUST NOT fire.
        let _ = ctx.run(
            eframe::egui::RawInput {
                modifiers: eframe::egui::Modifiers::COMMAND,
                events: vec![
                    eframe::egui::Event::Key {
                        key: eframe::egui::Key::B,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: eframe::egui::Modifiers::COMMAND,
                    },
                    eframe::egui::Event::Key {
                        key: eframe::egui::Key::K,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: eframe::egui::Modifiers::COMMAND,
                    },
                    eframe::egui::Event::Key {
                        key: eframe::egui::Key::Num1,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: eframe::egui::Modifiers::COMMAND,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                ctx.memory_mut(|m| m.request_focus(body_id));
                app.shortcuts(ctx);
            },
        );
        assert!(!app.settings.sidebar_collapsed, "Ctrl+B must not fire in focused multiline editor");
        assert!(!app.palette_open, "Ctrl+K must not fire in focused multiline editor");
        assert_eq!(app.page, super::Page::Scratchpad, "Ctrl+1 must not fire in focused multiline editor");

        // When unfocused, Ctrl+B toggles sidebar_collapsed cleanly.
        let _ = ctx.run(
            eframe::egui::RawInput {
                modifiers: eframe::egui::Modifiers::COMMAND,
                events: vec![eframe::egui::Event::Key {
                    key: eframe::egui::Key::B,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: eframe::egui::Modifiers::COMMAND,
                }],
                ..Default::default()
            },
            |ctx| {
                ctx.memory_mut(|m| m.surrender_focus(body_id));
                app.shortcuts(ctx);
            },
        );
        assert!(app.settings.sidebar_collapsed, "Ctrl+B should toggle sidebar when unfocused");

        // Auto-collapse at narrow width (<760px) does not mutate settings.sidebar_collapsed.
        app.settings.sidebar_collapsed = false;
        app.settings.layout = crate::theme::LayoutId::Sidebar;
        let p = app.settings.theme.palette();
        let _ = ctx.run(
            eframe::egui::RawInput {
                screen_rect: Some(eframe::egui::Rect::from_min_size(
                    eframe::egui::Pos2::ZERO,
                    eframe::egui::vec2(700.0, 720.0),
                )),
                ..Default::default()
            },
            |ctx| {
                let _ = app.render_shell(ctx, &p);
            },
        );
        assert!(
            !app.settings.sidebar_collapsed,
            "narrow viewport auto-collapse must not mutate persisted sidebar_collapsed"
        );

        remove_test_profile(&path);
    }

    #[test]
    fn wave3_sidebar_collapsed_desk_more_compact_more_and_tour_render_cleanly() {
        let path = test_profile("wave3-shell-render");
        let mut app = make_test_app(&path);
        let ctx = eframe::egui::Context::default();
        let mut fonts = eframe::egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&eframe::egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "brand", "serif", "lantern-transcript"] {
            fonts
                .families
                .insert(eframe::egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts.clone());

        let p = app.settings.theme.palette();
        app.settings.layout = crate::theme::LayoutId::Sidebar;
        app.settings.sidebar_collapsed = true;
        let _ = app.tour_state.start_guided();
        let _ = ctx.run(
            eframe::egui::RawInput {
                screen_rect: Some(eframe::egui::Rect::from_min_size(
                    eframe::egui::Pos2::ZERO,
                    eframe::egui::vec2(920.0, 720.0),
                )),
                ..Default::default()
            },
            |ctx| {
                let _ = app.render_shell(ctx, &p);
            },
        );

        app.tour_state.skip();
        app.settings.layout = crate::theme::LayoutId::Desk;
        app.desk_more_open = true;
        let _ = ctx.run(
            eframe::egui::RawInput {
                screen_rect: Some(eframe::egui::Rect::from_min_size(
                    eframe::egui::Pos2::ZERO,
                    eframe::egui::vec2(920.0, 720.0),
                )),
                ..Default::default()
            },
            |ctx| {
                let _ = app.render_shell(ctx, &p);
            },
        );

        app.desk_more_open = false;
        app.settings.layout = crate::theme::LayoutId::Compact;
        app.compact_more_open = true;
        let _ = ctx.run(
            eframe::egui::RawInput {
                screen_rect: Some(eframe::egui::Rect::from_min_size(
                    eframe::egui::Pos2::ZERO,
                    eframe::egui::vec2(480.0, 760.0),
                )),
                ..Default::default()
            },
            |ctx| {
                let _ = app.render_shell(ctx, &p);
            },
        );

        remove_test_profile(&path);
    }

    #[test]
    fn crash_recovery_banner_renders_and_dismisses_cleanly_at_compact_and_desk() {
        let ctx = eframe::egui::Context::default();
        let mut fonts = eframe::egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&eframe::egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "brand", "serif", "lantern-transcript"] {
            fonts
                .families
                .insert(eframe::egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts.clone());
        let p = crate::theme::ThemeId::ClassicBlueprint.palette();
        let crash = crate::diagnostics::PendingCrashReport {
            stamp: "1700000001".into(),
            role: "ui".into(),
            source: "src\\app.rs:42:5".into(),
        };

        for (w, h) in [(440.0_f32, 400.0_f32), (820.0_f32, 400.0_f32)] {
            let mut actions = Vec::new();
            let out = ctx.run(
                eframe::egui::RawInput {
                    screen_rect: Some(eframe::egui::Rect::from_min_size(
                        eframe::egui::Pos2::ZERO,
                        eframe::egui::vec2(w, h),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    eframe::egui::CentralPanel::default().show(ctx, |ui| {
                        super::render_crash_recovery_banner(ui, &p, &crash, &mut actions);
                    });
                },
            );
            let mut texts = Vec::new();
            fn collect_banner_t(
                shape: &eframe::egui::epaint::Shape,
                out: &mut Vec<(String, eframe::egui::Rect)>,
            ) {
                match shape {
                    eframe::egui::epaint::Shape::Text(t) => out.push((
                        t.galley.text().to_owned(),
                        eframe::egui::Rect::from_min_size(t.pos, t.galley.size()),
                    )),
                    eframe::egui::epaint::Shape::Vec(v) => {
                        v.iter().for_each(|s| collect_banner_t(s, out))
                    }
                    _ => {}
                }
            }
            out.shapes
                .iter()
                .for_each(|c| collect_banner_t(&c.shape, &mut texts));
            let joined: String = texts
                .iter()
                .map(|(t, _)| t.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            assert!(joined.contains("Draftr closed unexpectedly"));
            assert!(joined.contains("Report crash"));
            assert!(joined.contains("Copy report"));
            assert!(joined.contains("Dismiss"));

            if w == 440.0 {
                let dismiss_pos = texts
                    .iter()
                    .find(|(t, _)| t == "Dismiss")
                    .map(|(_, r)| r.center())
                    .expect("Dismiss button should render");
                for events in [
                    vec![
                        eframe::egui::Event::PointerMoved(dismiss_pos),
                        eframe::egui::Event::PointerButton {
                            pos: dismiss_pos,
                            button: eframe::egui::PointerButton::Primary,
                            pressed: true,
                            modifiers: eframe::egui::Modifiers::NONE,
                        },
                    ],
                    vec![
                        eframe::egui::Event::PointerMoved(dismiss_pos),
                        eframe::egui::Event::PointerButton {
                            pos: dismiss_pos,
                            button: eframe::egui::PointerButton::Primary,
                            pressed: false,
                            modifiers: eframe::egui::Modifiers::NONE,
                        },
                    ],
                ] {
                    actions.clear();
                    let _ = ctx.run(
                        eframe::egui::RawInput {
                            screen_rect: Some(eframe::egui::Rect::from_min_size(
                                eframe::egui::Pos2::ZERO,
                                eframe::egui::vec2(w, h),
                            )),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            eframe::egui::CentralPanel::default().show(ctx, |ui| {
                                super::render_crash_recovery_banner(ui, &p, &crash, &mut actions);
                            });
                        },
                    );
                }
                assert!(
                    actions
                        .iter()
                        .any(|a| matches!(a, crate::ui::UiAction::DismissCrashBanner)),
                    "Clicking Dismiss must emit DismissCrashBanner, got {actions:?}"
                );
            }
        }
    }

    #[test]
    fn switching_local_ai_backend_and_installed_ids_updates_diagnostics_summary() {
        let path = test_profile("local-ai-backend-refresh");
        let mut app = make_test_app(&path);
        let ctx = eframe::egui::Context::default();

        app.settings.cleanup = true;
        app.settings.local_model = "qwen3.5:4b".into();
        app.installed_local_llm_ids.insert("qwen2.5-1.5b".into());
        app.installed_local_llm_ids.insert("qwen3-4b".into());
        app.settings.local_ai_model_id = "qwen2.5-1.5b".into();

        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::SetLocalAiBackend(
                crate::storage::LocalAiBackend::BuiltIn,
            )],
        );
        assert!(app
            .diagnostics_summary_cached()
            .contains("qwen2.5-1.5b (Built-in AI)"));

        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::SetLocalAiModelId("qwen3-4b".into())],
        );
        assert!(app
            .diagnostics_summary_cached()
            .contains("qwen3-4b (Built-in AI)"));

        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::SetTheme(crate::theme::ThemeId::VellumGraph)],
        );
        assert_eq!(app.build_diagnostic_context(false).theme_label, "Vellum graph");

        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::SetLayout(crate::theme::LayoutId::Compact)],
        );
        assert_eq!(app.build_diagnostic_context(false).layout_label, "Compact");

        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::SetLocalAiBackend(
                crate::storage::LocalAiBackend::Ollama,
            )],
        );
        assert!(app
            .diagnostics_summary_cached()
            .contains("qwen3.5:4b (Ollama)"));

        // ActivateAiModel preserves cleanup=false, AddAppToneRule/DeleteAppToneRule,
        // and voice_modal_open shortcut/Esc isolation.
        app.settings.cleanup = false;
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::ActivateAiModel {
                backend: crate::storage::LocalAiBackend::BuiltIn,
                model_id: "qwen2.5-1.5b".into(),
            }],
        );
        assert!(
            !app.settings.cleanup,
            "ActivateAiModel must not force dictation cleanup back on"
        );
        assert_eq!(app.settings.local_ai_backend, crate::storage::LocalAiBackend::BuiltIn);
        assert_eq!(app.settings.local_ai_model_id, "qwen2.5-1.5b");

        app.settings_ui.style_ui.exception_app_input = "Slack".into();
        app.settings_ui.style_ui.exception_error = Some("Previous error".into());
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::AddAppToneRule {
                app: "Slack".into(),
                tone: crate::app_tone::TonePreset::Casual,
                source: crate::ui::ToneRuleSource::Style,
            }],
        );
        assert!(app.settings_ui.style_ui.exception_app_input.is_empty());
        assert!(app.settings_ui.style_ui.exception_error.is_none());
        let slack_idx = app
            .settings
            .app_tone_rules
            .iter()
            .position(|r| r.app == "Slack")
            .expect("Slack rule must be added");
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::UpdateAppToneRule {
                index: slack_idx,
                tone: crate::app_tone::TonePreset::Polished,
            }],
        );
        assert_eq!(
            app.settings.app_tone_rules[slack_idx].tone,
            crate::app_tone::TonePreset::Polished
        );

        let delete_idx = app.settings.app_tone_rules.len().saturating_sub(1);
        app.handle_actions(&ctx, vec![crate::ui::UiAction::DeleteAppToneRule(delete_idx)]);

        // History add errors toast instead of overwriting Style's exception_error.
        app.settings_ui.style_ui.exception_app_input = "KeepMe".into();
        app.toast = None;
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::AddAppToneRule {
                app: "   ".into(),
                tone: crate::app_tone::TonePreset::Casual,
                source: crate::ui::ToneRuleSource::History,
            }],
        );
        assert_eq!(app.settings_ui.style_ui.exception_app_input, "KeepMe");
        assert!(app.settings_ui.style_ui.exception_error.is_none());
        assert!(app.toast.is_some());

        app.switch_page(crate::app::Page::Settings);
        app.settings_ui.section = crate::ui::SettingsSection::VoiceAi;
        app.settings_ui.voice_modal = 2;
        app.history_ui.confirm_clear = true;
        let _ = ctx.run(
            eframe::egui::RawInput {
                events: vec![
                    eframe::egui::Event::Key {
                        key: eframe::egui::Key::K,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: eframe::egui::Modifiers::COMMAND,
                    },
                    eframe::egui::Event::Key {
                        key: eframe::egui::Key::Num1,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: eframe::egui::Modifiers::COMMAND,
                    },
                ],
                ..Default::default()
            },
            |ctx| app.shortcuts(ctx),
        );
        assert!(!app.palette_open, "Ctrl+K must not open behind open Voice modal");
        assert_eq!(
            app.page,
            crate::app::Page::Settings,
            "Ctrl+1 must not switch pages while Voice modal is open"
        );
        let _ = ctx.run(
            eframe::egui::RawInput {
                events: vec![eframe::egui::Event::Key {
                    key: eframe::egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: eframe::egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| app.shortcuts(ctx),
        );
        assert_eq!(app.settings_ui.voice_modal, 0, "Esc must close Voice modal");
        assert!(
            app.history_ui.confirm_clear,
            "Stale Insights confirm_clear must not consume Esc inside Settings"
        );

        remove_test_profile(&path);
    }

    #[test]
    fn layout_min_inner_size_and_transition_commands() {
        use eframe::egui::{vec2, ViewportCommand};
        use crate::theme::LayoutId;

        assert_eq!(
            super::effective_min_inner_size(LayoutId::Desk, None),
            vec2(760.0, 560.0)
        );
        assert_eq!(
            super::effective_min_inner_size(LayoutId::Sidebar, Some(vec2(1920.0, 1080.0))),
            vec2(820.0, 560.0)
        );
        assert_eq!(
            super::effective_min_inner_size(LayoutId::Compact, Some(vec2(1920.0, 1080.0))),
            vec2(480.0, 560.0)
        );
        // Small zoomed monitor clamps min inner size safely inside monitor bounds with 10% height headroom.
        assert_eq!(
            super::effective_min_inner_size(LayoutId::Sidebar, Some(vec2(800.0, 450.0))),
            vec2(752.0, 405.0)
        );

        // Switching to Compact MUST emit MinInnerSize before InnerSize so shrinking works.
        let to_compact = super::layout_transition_viewport_cmds(
            LayoutId::Sidebar,
            LayoutId::Compact,
            vec2(960.0, 720.0),
            Some(vec2(1920.0, 1080.0)),
        );
        assert_eq!(
            to_compact,
            vec![
                ViewportCommand::MinInnerSize(vec2(480.0, 560.0)),
                ViewportCommand::InnerSize(vec2(480.0, 760.0)),
            ]
        );

        // Switching out of Compact restores target layout's default size after setting min size.
        let to_sidebar = super::layout_transition_viewport_cmds(
            LayoutId::Compact,
            LayoutId::Sidebar,
            vec2(480.0, 760.0),
            Some(vec2(1920.0, 1080.0)),
        );
        assert_eq!(
            to_sidebar,
            vec![
                ViewportCommand::MinInnerSize(vec2(820.0, 560.0)),
                ViewportCommand::InnerSize(vec2(960.0, 720.0)),
            ]
        );

        // Switching Desk (760px wide) -> Sidebar (820px min) grows width up to min_size.
        let desk_to_sidebar = super::layout_transition_viewport_cmds(
            LayoutId::Desk,
            LayoutId::Sidebar,
            vec2(760.0, 700.0),
            Some(vec2(1920.0, 1080.0)),
        );
        assert_eq!(
            desk_to_sidebar,
            vec![
                ViewportCommand::MinInnerSize(vec2(820.0, 560.0)),
                ViewportCommand::InnerSize(vec2(820.0, 700.0)),
            ]
        );

        // Switching Sidebar (960x720) -> Desk (760x560 min) updates min size without resizing.
        let sidebar_to_desk = super::layout_transition_viewport_cmds(
            LayoutId::Sidebar,
            LayoutId::Desk,
            vec2(960.0, 720.0),
            Some(vec2(1920.0, 1080.0)),
        );
        assert_eq!(
            sidebar_to_desk,
            vec![ViewportCommand::MinInnerSize(vec2(760.0, 560.0))]
        );
    }

    #[test]
    fn apply_settings_waits_for_zoom_to_settle_and_reclamps_on_monitor_change() {
        use eframe::egui::{self, vec2, ViewportCommand, ViewportId};
        use crate::theme::LayoutId;

        let path = test_profile("apply-settings-zoom-min-size");
        let mut app = make_test_app(&path);
        app.settings.layout = LayoutId::Sidebar;
        app.last_layout = LayoutId::Sidebar;
        app.settings.zoom = 1.0;

        let ctx = eframe::egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "brand", "serif", "lantern-transcript"] {
            fonts
                .families
                .insert(egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts.clone());
        let make_input = |mon: egui::Vec2| -> egui::RawInput {
            let mut raw = egui::RawInput::default();
            raw.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(960.0, 720.0)));
            raw.viewports.entry(ViewportId::ROOT).or_default().monitor_size = Some(mon);
            raw
        };
        let min_cmds = |out: &egui::FullOutput| -> Vec<egui::Vec2> {
            out.viewport_output
                .get(&ViewportId::ROOT)
                .map(|vo| {
                    vo.commands
                        .iter()
                        .filter_map(|c| match c {
                            ViewportCommand::MinInnerSize(s) => Some(*s),
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default()
        };

        // 1. Initial frame at zoom 1.0 on 1920x1080 emits [820, 560].
        let out = ctx.run(make_input(vec2(1920.0, 1080.0)), |ctx| app.apply_settings(ctx));
        assert_eq!(min_cmds(&out), vec![vec2(820.0, 560.0)]);

        // 2. Zoom changes 1.0 -> 1.60: frame N queues set_zoom_factor(1.60) (stale ctx.zoom_factor() == 1.0),
        //    so MinInnerSize MUST NOT be emitted on frame N.
        app.settings.zoom = 1.60;
        let out = ctx.run(make_input(vec2(1920.0, 1080.0)), |ctx| app.apply_settings(ctx));
        assert!(
            min_cmds(&out).is_empty(),
            "MinInnerSize must wait until ctx.zoom_factor() settles, got {:?}",
            min_cmds(&out)
        );

        // 3. Frame N+1: ctx.zoom_factor() is now 1.60; monitor_size reflects zoomed points (800x450),
        //    so MinInnerSize is emitted once and clamped to [752, 405].
        let out = ctx.run(make_input(vec2(800.0, 450.0)), |ctx| app.apply_settings(ctx));
        assert_eq!(min_cmds(&out), vec![vec2(752.0, 405.0)]);

        // 4. Reset zoom 1.60 -> 1.0: frame K waits while zoom_factor is still 1.60.
        app.settings.zoom = 1.0;
        let out = ctx.run(make_input(vec2(800.0, 450.0)), |ctx| app.apply_settings(ctx));
        assert!(
            min_cmds(&out).is_empty(),
            "Resetting zoom must not emit MinInnerSize under stale 1.6x zoom, got {:?}",
            min_cmds(&out)
        );

        // 5. Frame K+1: ctx.zoom_factor() is 1.0 on 1920x1080 -> restores [820, 560].
        let out = ctx.run(make_input(vec2(1920.0, 1080.0)), |ctx| app.apply_settings(ctx));
        assert_eq!(min_cmds(&out), vec![vec2(820.0, 560.0)]);

        // 6. Moving to a smaller monitor at unchanged zoom re-clamps automatically.
        let out = ctx.run(make_input(vec2(760.0, 500.0)), |ctx| app.apply_settings(ctx));
        assert_eq!(min_cmds(&out), vec![vec2(714.4, 450.0)]);

        remove_test_profile(&path);
    }

    #[test]
    fn dictation_only_mode_switch_clamping_active_meeting_guard_and_lossless_roundtrip() {
        use crate::storage::{Destination, Favorite, Hotkey};

        let path = test_profile("dictation-only-switch");
        let mut app = make_test_app(&path);
        app.page = super::Page::Lab;
        app.settings_ui.section = SettingsSection::PromptLab;
        app.settings_ui.voice_modal = 2;
        app.settings.destination = Destination::Workspace;
        app.settings.auto_app_tone = true;
        app.settings.call_auto_detect = true;
        app.settings.vibe_coding_enabled = true;
        app.settings.command_hotkey = Some(Hotkey::RightAlt);
        app.settings.assistant_hotkey = Some(Hotkey::Pause);
        app.favorites.push(Favorite {
            name: "Standup".into(),
            text: "Summary please".into(),
            when: "2026-12-01 09:00".into(),
            uses: 2,
        });
        app.meeting_ui.notes.push(crate::meeting::MeetingNote {
            id: 99,
            title: "Design Review".into(),
            ..Default::default()
        });
        app.lab_ui.draft = "Preserved Prompt Lab draft".into();
        let _ = app.tour_state.start_guided();
        app.desk_more_open = true;
        app.compact_more_open = true;
        app.assistant_reply = Some(crate::engine::AssistantReply {
            question: "q".into(),
            answer: "a".into(),
            app_name: None,
            scope_label: "Window".into(),
            provider_label: "Local".into(),
            tts_note: None,
            error: None,
            streaming: false,
        });
        app.call_banner.detected = Some(crate::call_detect::DetectedCall {
            app_name: "Zoom".into(),
            process_name: "Zoom.exe".into(),
            pid: 1234,
            window_title: Some("Zoom Meeting".into()),
        });

        // Guard: active or summarizing meeting blocks switching to Dictation Only.
        app.meeting_ui.active = true;
        app.set_dictation_only(true);
        assert!(!app.settings.dictation_only);
        assert_eq!(app.page, super::Page::Lab);
        assert_eq!(
            app.toast.as_ref().map(|(m, _)| m.as_str()),
            Some("Stop the active meeting recording before switching to Dictation Only.")
        );

        app.meeting_ui.active = false;
        app.meeting_ui.summarizing = true;
        app.toast = None;
        app.set_dictation_only(true);
        assert!(!app.settings.dictation_only);
        assert!(app.toast.is_some());

        // Switching to Dictation Only clamps hidden UI state and clears ephemeral overlays.
        app.meeting_ui.summarizing = false;
        app.set_dictation_only(true);
        assert!(app.settings.dictation_only);
        assert!(app.settings.mode_chosen);
        assert_eq!(app.page, super::Page::Dictate);
        assert_eq!(app.settings_ui.section, SettingsSection::General);
        assert_eq!(app.settings_ui.voice_modal, 0);
        assert!(!app.tour_state.active);
        assert!(!app.desk_more_open);
        assert!(!app.compact_more_open);
        assert!(app.assistant_reply.is_none());
        assert!(app.call_banner.detected.is_none());

        // Switching back to Full Workspace preserves every saved setting and dataset losslessly.
        app.set_dictation_only(false);
        assert!(!app.settings.dictation_only);
        assert!(app.settings.mode_chosen);
        assert_eq!(app.settings.destination, Destination::Workspace);
        assert!(app.settings.auto_app_tone);
        assert!(app.settings.call_auto_detect);
        assert!(app.settings.vibe_coding_enabled);
        assert_eq!(app.settings.command_hotkey, Some(Hotkey::RightAlt));
        assert_eq!(app.settings.assistant_hotkey, Some(Hotkey::Pause));
        assert_eq!(app.favorites.len(), 1);
        assert_eq!(app.meeting_ui.notes.len(), 1);
        assert_eq!(app.lab_ui.draft, "Preserved Prompt Lab draft");

        remove_test_profile(&path);
    }

    #[test]
    fn home_sandbox_dictation_survives_tab_switch_and_records_voice_test_outcome() {
        use super::{Page, UiEvent};
        let path = test_profile("home-sandbox-tab-switch");
        let mut app = make_test_app_on_page(&path, Page::Dictate);
        app.lab_ui.draft = "Keep Prompt Lab draft untouched".into();

        // Simulate user starting Home sandbox dictation, then switching to Settings while Working.
        app.switch_page(Page::Settings);
        app.core.emit(UiEvent::HomeSandbox("Mic check one two".into()));
        app.drain_events();

        assert_eq!(app.dictate_ui.sandbox_text, "Mic check one two");
        assert_eq!(app.lab_ui.draft, "Keep Prompt Lab draft untouched");
        remove_test_profile(&path);
    }

    #[test]
    fn mic_quiz_modal_blocks_global_shortcuts_and_esc_cancels_file_import() {
        use super::Page;
        use eframe::egui::{self, Event, Key, Modifiers};

        let path = test_profile("mic-quiz-shortcut-guard");
        let mut app = make_test_app_on_page(&path, Page::Dictate);
        let ctx = eframe::egui::Context::default();
        super::install_fonts(&ctx);

        let press = |app: &mut super::DraftrApp, key: Key, modifiers: Modifiers| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 720.0))),
                    events: vec![Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                },
                |ctx| app.shortcuts(ctx),
            );
        };

        app.mic_quiz.open = true;
        let theme_before = app.settings.theme;
        let layout_before = app.settings.layout;
        let sidebar_before = app.settings.sidebar_collapsed;
        press(&mut app, Key::Num2, Modifiers::COMMAND);
        press(&mut app, Key::K, Modifiers::COMMAND);
        press(&mut app, Key::B, Modifiers::COMMAND);
        press(&mut app, Key::T, Modifiers::COMMAND);
        press(&mut app, Key::L, Modifiers::COMMAND);
        assert_eq!(app.page, Page::Dictate, "Mic Quiz modal must block Ctrl+2 navigation");
        assert!(!app.palette_open, "Mic Quiz modal must block Ctrl+K palette");
        assert_eq!(app.settings.sidebar_collapsed, sidebar_before, "Mic Quiz modal must block Ctrl+B");
        assert_eq!(app.settings.theme, theme_before, "Mic Quiz modal must block Ctrl+T");
        assert_eq!(app.settings.layout, layout_before, "Mic Quiz modal must block Ctrl+L");
        app.mic_quiz.open = false;

        // Esc cancels an active audio file import.
        {
            let mut fi = app.core.file_import.lock().unwrap();
            fi.active = true;
            fi.status = "Transcribing sample.wav locally…".into();
        }
        app.file_import = app.core.file_import_snapshot();
        press(&mut app, Key::Escape, Modifiers::NONE);
        assert!(
            app.core.file_import.lock().unwrap().cancel.load(std::sync::atomic::Ordering::Acquire),
            "Esc must cancel active audio file import"
        );
        assert_eq!(app.file_import.status, "Canceling…");

        remove_test_profile(&path);
    }

    #[test]
    fn shell_status_badge_and_palette_audio_import_work_across_modes() {
        use super::{EngineState, Page, Phase, UiAction};
        let path = test_profile("shell-status-badge-palette");
        let mut app = make_test_app_on_page(&path, Page::Dictate);
        let ctx = eframe::egui::Context::default();
        let mut fonts = eframe::egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&eframe::egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "brand", "serif", "lantern-transcript"] {
            fonts
                .families
                .insert(eframe::egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts);
        let p = app.settings.theme.palette();

        assert_eq!(app.shell_status_badge(&p).0, "Ready");
        app.snap.engine = EngineState::Loading;
        assert_eq!(app.shell_status_badge(&p).0, "Loading");
        app.snap.engine = EngineState::Unavailable("missing".into());
        assert_eq!(app.shell_status_badge(&p).0, "Offline");
        app.snap.engine = EngineState::Ready("Parakeet".into());
        app.file_import.active = true;
        assert_eq!(app.shell_status_badge(&p).0, "Transcribing");
        app.snap.phase = Phase::Working;
        assert_eq!(app.shell_status_badge(&p).0, "Working");
        app.snap.phase = Phase::Recording;
        assert_eq!(app.shell_status_badge(&p).0, "Listening");
        app.snap.phase = Phase::Idle;
        app.file_import.active = false;

        // Command Palette includes "Transcribe audio file…" in both Full Workspace and Dictation Only.
        for dict_only in [false, true] {
            app.settings.dictation_only = dict_only;
            let cmds = app.build_palette_commands();
            assert!(
                cmds.iter().any(|(_, lbl, c)| matches!(c, super::PCmd::OpenAudioFile) && lbl.contains("audio file")),
                "dict_only={dict_only}: Command Palette must include Transcribe audio file…"
            );
        }

        // SendAudioImportToTransforms and SaveAudioImportToScratchpad transfer non-empty transcript cleanly.
        app.settings.dictation_only = false;
        app.file_import.file_name = "standup.wav".into();
        app.file_import.transcript = "Imported standup notes.".into();
        app.transforms_ui.input_text = "Old rewrite draft".into();
        app.handle_actions(&ctx, vec![UiAction::SendAudioImportToTransforms]);
        assert_eq!(app.page, Page::Transforms);
        assert_eq!(app.transforms_ui.input_text, "Imported standup notes.");
        assert!(app.retained.iter().any(|(t, _)| t == "Old rewrite draft"));

        app.handle_actions(&ctx, vec![UiAction::SaveAudioImportToScratchpad]);
        assert_eq!(app.page, Page::Scratchpad);
        assert_eq!(app.scratchpad_ui.editor_title, "standup.wav");
        assert_eq!(app.scratchpad_ui.editor_body, "Imported standup notes.");

        remove_test_profile(&path);
    }

    #[test]
    fn home_option1_drawers_recent_to_writing_and_compact_status_behave_cleanly() {
        use super::{EngineState, Page, Phase, UiAction, UiEvent};
        use crate::theme::LayoutId;
        use crate::ui::HomeDrawer;
        let path = test_profile("home-option1-behavior");
        let mut app = make_test_app_on_page(&path, Page::Dictate);
        let ctx = eframe::egui::Context::default();
        let mut fonts = eframe::egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&eframe::egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "brand", "serif", "lantern-transcript"] {
            fonts
                .families
                .insert(eframe::egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts);
        let p = app.settings.theme.palette();

        // Compact top bar suppresses duplicate "Ready" on Home, keeps active states on Home,
        // and keeps "Ready" on non-Home pages.
        fn collect_shape_texts(shape: &eframe::egui::Shape, out: &mut Vec<String>) {
            match shape {
                eframe::egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                eframe::egui::Shape::Vec(v) => v.iter().for_each(|x| collect_shape_texts(x, out)),
                _ => {}
            }
        }
        app.settings.layout = LayoutId::Compact;
        app.settings.dictation_only = false;
        let collect_compact_texts = |app: &mut super::DraftrApp| -> Vec<String> {
            let out = ctx.run(
                eframe::egui::RawInput {
                    screen_rect: Some(eframe::egui::Rect::from_min_size(
                        eframe::egui::Pos2::ZERO,
                        eframe::egui::vec2(480.0, 760.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    let _ = app.render_shell(ctx, &p);
                },
            );
            let mut texts = Vec::new();
            for c in &out.shapes {
                collect_shape_texts(&c.shape, &mut texts);
            }
            texts
        };

        let home_ready_texts = collect_compact_texts(&mut app);
        assert!(
            !home_ready_texts.iter().any(|t| t == "Ready"),
            "Compact Home top bar must omit duplicate Ready badge when idle: {home_ready_texts:?}"
        );
        app.snap.phase = Phase::Recording;
        let home_rec_texts = collect_compact_texts(&mut app);
        assert!(
            home_rec_texts.iter().any(|t| t == "Listening"),
            "Compact Home top bar must still show Listening when recording"
        );
        app.snap.phase = Phase::Idle;
        app.page = Page::Lab;
        let lab_ready_texts = collect_compact_texts(&mut app);
        assert!(
            lab_ready_texts.iter().any(|t| t == "Ready"),
            "Compact non-Home pages must still show Ready badge in top bar"
        );
        app.page = Page::Dictate;

        // Clicking StartDictation and receiving HomeSandbox open VoiceTest drawer automatically.
        assert_eq!(app.dictate_ui.active_drawer, HomeDrawer::None);
        app.handle_actions(&ctx, vec![UiAction::StartDictation]);
        assert_eq!(app.dictate_ui.active_drawer, HomeDrawer::VoiceTest);
        app.dictate_ui.active_drawer = HomeDrawer::None;
        app.core.emit(UiEvent::HomeSandbox("Fresh sandbox test".into()));
        app.drain_events();
        assert_eq!(app.dictate_ui.active_drawer, HomeDrawer::VoiceTest);
        assert!(app.dictate_ui.sandbox_text.contains("Fresh sandbox test"));

        // SendRecentToWriting transfers text to Transforms, retains non-empty draft, and respects dictation_only.
        app.transforms_ui.input_text = "Existing rewrite".into();
        app.handle_actions(&ctx, vec![UiAction::SendRecentToWriting("Dictated note".into())]);
        assert_eq!(app.page, Page::Transforms);
        assert_eq!(app.transforms_ui.input_text, "Dictated note");
        assert!(app.retained.iter().any(|(t, _)| t == "Existing rewrite"));

        app.settings.dictation_only = true;
        app.page = Page::Dictate;
        app.handle_actions(&ctx, vec![UiAction::SendRecentToWriting("Should ignore".into())]);
        assert_eq!(app.page, Page::Dictate);
        assert_eq!(app.transforms_ui.input_text, "Dictated note");

        app.snap.engine = EngineState::Ready("Parakeet".into());
        remove_test_profile(&path);
    }

    #[test]
    fn writing_navigation_never_submits_a_provider_request() {
        use super::{Page, UiAction};
        use crate::storage::PromptProvider;
        use crate::workspace::StageKind;
        use crate::style_profile::{AutoCleanupLevel, StyleCategory};
        use eframe::egui::{self, OutputCommand};
        use std::fs;

        let path = test_profile("writing-passive-provider");
        let mut app = make_test_app_on_page(&path, Page::Lab);
        let ctx = eframe::egui::Context::default();
        super::install_fonts(&ctx);
        app.settings.prompt_engine = PromptProvider::OpenAi;
        app.settings.prompt_judge = PromptProvider::OpenAi;
        app.lab_test_dispatches = Some(Vec::new());
        app.handle_actions(&ctx, vec![
            UiAction::LabDraftChanged("Archived fixture".into()),
            UiAction::LabNewDraft,
            UiAction::LabDraftChanged("Active fixture".into()),
        ]);
        assert!(app.workspace.retain("Recovered fixture", "Test fixture"));
        assert!(app.lab_draft_dirty.is_some());
        app.handle_actions(&ctx, vec![UiAction::GoPage(Page::Transforms)]);
        assert!(app.lab_draft_dirty.is_none(), "navigation flushes the existing pending Lab edit");
        app.sync_lab_ui();
        assert!(app.lab_ui.draft == "Active fixture");
        assert_eq!(app.lab_ui.archived.len(), 1);
        assert_eq!(app.workspace_retained.len(), 1);
        app.transforms_ui.input_text = "Session Rewrite fixture".into();
        app.transforms.add_custom("Fixture recipe", "Description", "Clarify this text").unwrap();
        app.dictionary.add_entry("sample typo", "sample term", false, crate::dictionary::DictSource::Manual).unwrap();
        app.settings.snippets.push(crate::snippets::Snippet {
            trigger: "fixture phrase".into(),
            expansion: "Fixture expansion".into(),
            ..Default::default()
        });
        let style = &mut app.style_profile.categories[0];
        style.lowercase_start = true;
        style.drop_trailing_period = true;
        style.keep_contractions = false;
        style.auto_cleanup = AutoCleanupLevel::Medium;
        app.style_profile.add_sample(StyleCategory::Email, "Fixture writing sample", 1).unwrap();
        app.history.push(crate::storage::HistoryEntry { raw: "Fixture history".into(), ..Default::default() });
        crate::transforms::save_transforms_to(&path.join("transforms.json"), &app.transforms).unwrap();
        crate::dictionary::save_to(&path.join("dictionary.json"), &app.dictionary).unwrap();
        crate::style_profile::save_style_profile_to(&path.join("style_profile.json"), &app.style_profile).unwrap();
        fs::write(path.join("settings.json"), serde_json::to_vec(&app.settings).unwrap()).unwrap();
        fs::write(path.join("history.jsonl"), serde_json::to_string(&app.history[0]).unwrap() + "\n").unwrap();
        let read_fixture_files = || {
            fs::read_dir(&path).unwrap().map(|entry| {
                let entry = entry.unwrap();
                (entry.file_name(), fs::read(entry.path()).unwrap())
            }).collect::<std::collections::BTreeMap<_, _>>()
        };
        let session_data = |app: &super::DraftrApp| serde_json::to_value((
            &app.transforms, &app.dictionary, &app.settings.snippets, &app.style_profile, &app.history,
        )).unwrap();
        let files = read_fixture_files();
        let session = session_data(&app);
        for cloud_enabled in [false, true] {
            app.settings.cloud_enabled = cloud_enabled;
            let out = ctx.run(egui::RawInput::default(), |ctx| {
                app.handle_actions(ctx, vec![
                    UiAction::OpenWriting,
                    UiAction::GoPage(Page::Lab),
                    UiAction::GoPage(Page::Transforms),
                    UiAction::OpenSettingsSection(crate::ui::SettingsSection::VoiceAi),
                    UiAction::OpenWritingPreferences,
                    UiAction::SetDictationOnly(true),
                    UiAction::OpenWriting,
                    UiAction::SetDictationOnly(false),
                    UiAction::OpenWriting,
                ]);
                app.handle_deeplink_target(crate::deeplink::DeepLinkTarget::Page("lab".into()));
                let palette = app.settings.theme.palette();
                let actions = app.render_shell(ctx, &palette);
                app.handle_actions(ctx, actions);
            });
            assert!(!out.platform_output.commands.iter().any(|command| {
                matches!(command, OutputCommand::CopyText(_) | OutputCommand::CopyImage(_))
            }));
            assert!(!app.workspace.busy());
            assert!(app.active_lab_job.is_none());
            assert!(app.lab_test_dispatches.as_ref().unwrap().is_empty(), "passive navigation must not dispatch AI work");
            assert_eq!(app.core.transform_snapshot().version, 0);
            assert!(read_fixture_files() == files, "passive navigation must not write to the profile");
            assert!(session_data(&app) == session, "passive navigation must preserve the fixture values");
            assert!(app.transforms_ui.input_text == "Session Rewrite fixture");
        }

        app.handle_actions(&ctx, vec![UiAction::LabScoreDraft]);
        assert_eq!(
            app.lab_test_dispatches.as_deref(),
            Some(&[(PromptProvider::OpenAi, StageKind::Assess, true)][..]),
            "the explicit Check dispatches one request to the configured provider with cloud enabled",
        );
        let job = app.active_lab_job.as_ref().unwrap();
        let (id, model) = (job.id, job.model.clone());
        let assessment = json!({
            "score": 8,
            "criteria": {"clarity": 5, "context": 4, "task": 4, "constraints": 3, "success_criteria": 4, "format": 4},
            "gaps": ["Add a verification step"]
        });
        app.handle_actions(&ctx, vec![UiAction::GoPage(Page::Transforms)]);
        assert!(app.workspace.busy(), "leaving Lab keeps its pending Check");
        app.core.emit(UiEvent::LocalSuggestion {
            id, result: Ok(assessment.to_string()), model, draft_stamp: app.draft_change_stamp,
        });
        app.drain_events();
        assert_eq!(app.lab_ui.assessment.as_ref().and_then(|score| score.score), Some(8.0));
        assert!(app.lab_ui.draft == "Active fixture");
        assert_eq!(app.lab_ui.archived.len(), 1);
        assert_eq!(app.workspace_retained.len(), 1);
        for name in files.keys().filter(|name| *name != "workspace.json") {
            fs::remove_file(path.join(name)).unwrap();
        }
        remove_test_profile(&path);
    }

    #[test]
    fn writing_routes_preserve_drafts_on_late_results() {
        use super::{FocusedDraftrField, Page, UiAction};
        use crate::transforms::{TransformResult, TransformTier};
        use crate::ui::transform_editor::{EditTarget, Rewrite};
        use eframe::egui::{self, Event, Key, Modifiers, Pos2, Rect, vec2};

        let path = test_profile("writing-late-results");
        let mut app = make_test_app_on_page(&path, Page::Lab);
        app.settings.layout = crate::theme::LayoutId::Compact;
        let ctx = eframe::egui::Context::default();
        super::install_fonts(&ctx);
        app.handle_actions(&ctx, vec![UiAction::LabDraftChanged("Lab draft".into()), UiAction::GoPage(Page::Transforms)]);
        let original = "Début | old | fin";
        app.transforms_ui.input_text = original.into();
        let recipe_id = app.transforms.recipes.first().unwrap().id.clone();
        let rewrite = |range| UiAction::TransformRewrite {
            target: EditTarget { draft: original.into(), range },
            rewrite: Rewrite::Recipe(recipe_id.clone()),
        };
        app.handle_actions(&ctx, vec![rewrite(2..5)]);
        assert_eq!(app.core.transform_snapshot().version, 0, "a split UTF-8 character must never reach Rewrite");
        let start = original.find("old").unwrap();
        let range = start..start + 3;
        app.handle_actions(&ctx, vec![rewrite(range.clone())]);
        let mut result = app.core.transform_snapshot();
        assert!(result.input == "old");
        result.result = Some(Ok(TransformResult {
            output: "new".into(),
            tier: TransformTier::Tier1Llm,
            note: None,
        }));
        app.handle_actions(&ctx, vec![UiAction::GoPage(Page::Lab)]);
        app.transforms_ui.editor.complete(&ctx, &mut app.transforms_ui.input_text, &result, false);
        assert!(app.transforms_ui.input_text == "Début | new | fin");
        assert!(app.lab_ui.draft == "Lab draft");
        app.handle_actions(&ctx, vec![UiAction::GoPage(Page::Transforms)]);
        ctx.memory_mut(|mem| mem.request_focus(egui::Id::new(crate::ui::TRANSFORMS_INPUT_ID)));
        let palette = app.settings.theme.palette();
        let _ = ctx.run(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480.0, 760.0))),
            modifiers: Modifiers::COMMAND,
            events: vec![Event::Key {
                key: Key::Z, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::COMMAND,
            }],
            ..Default::default()
        }, |ctx| {
            let _ = app.render_shell(ctx, &palette);
        });
        assert!(app.transforms_ui.input_text == original, "the real Undo action survives a tab switch");

        app.handle_actions(&ctx, vec![rewrite(range.clone())]);
        app.transforms_ui.editor.complete(&ctx, &mut app.transforms_ui.input_text, &result, false);
        assert!(app.transforms_ui.input_text == original, "an older completion cannot apply to a newer run");
        app.handle_actions(&ctx, vec![rewrite(range.clone())]);
        result.version = app.core.transform_snapshot().version;
        app.transforms_ui.input_text.push('!');
        app.transforms_ui.editor.complete(&ctx, &mut app.transforms_ui.input_text, &result, false);
        assert!(app.transforms_ui.input_text == "Début | old | fin!");
        app.transforms_ui.input_text = original.into();
        app.handle_actions(&ctx, vec![rewrite(range)]);
        result.version = app.core.transform_snapshot().version;
        app.transforms_ui.editor.replace_draft();
        app.transforms_ui.editor.complete(&ctx, &mut app.transforms_ui.input_text, &result, false);
        assert!(app.transforms_ui.input_text == original, "the previous draft's result cannot apply to its replacement");

        app.focused_draftr_field = FocusedDraftrField::TransformDraft(app.transforms_ui.editor.draft_id());
        app.core.emit(UiEvent::ToWorkspace {
            text: "Captured text".into(), draft: None, app_label: None, target_is_ours: true,
        });
        app.drain_events();
        assert!(app.transforms_ui.input_text.ends_with("Captured text"));
        app.handle_actions(&ctx, vec![UiAction::GoPage(Page::Lab)]);
        app.core.emit(UiEvent::ToWorkspace {
            text: "Late capture".into(), draft: None, app_label: None, target_is_ours: true,
        });
        app.drain_events();
        assert!(app.lab_ui.draft == "Lab draft");
        assert!(app.retained.iter().any(|(text, _)| text == "Late capture"));
        assert!(!app.transforms_ui.input_text.contains("Late capture"));
        remove_test_profile(&path);
    }

    #[test]
    fn writing_transfer_requires_intent_before_replacing_an_occupied_draft() {
        use super::{Page, UiAction};
        use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Rect, vec2};

        let path = test_profile("writing-scratchpad-transfer");
        let mut app = make_test_app_on_page(&path, Page::Scratchpad);
        app.settings.layout = crate::theme::LayoutId::Compact;
        let palette = app.settings.theme.palette();
        let ctx = eframe::egui::Context::default();
        app.transforms_ui.input_text = "Existing Rewrite draft".into();
        let note_id = app.scratchpad.create_note("Sample", "Copied note ✓", None, "manual", 1).id;
        let other_note = app.scratchpad.create_note("Another sample", "Another note", None, "manual", 1).id;
        app.handle_actions(&ctx, vec![UiAction::ScratchpadSelect(note_id)]);
        let recipe_id = app.transforms.recipes.first().unwrap().id.clone();
        let open = |app: &mut super::DraftrApp| {
            app.handle_actions(&ctx, vec![UiAction::ScratchpadRunTransform {
                note_id,
                recipe_id: recipe_id.clone(),
            }]);
        };
        let frame = |app: &mut super::DraftrApp, events| {
            ctx.run(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480.0, 760.0))),
                events,
                ..Default::default()
            }, |ctx| {
                app.shortcuts(ctx);
                app.render_scratchpad_transform_confirmation(ctx, &palette);
            })
        };
        let click_dialog = |app: &mut super::DraftrApp, label| {
            let _ = frame(app, vec![]);
            let out = frame(app, vec![]);
            let pos = out.shapes.iter().find_map(|shape| {
                let egui::Shape::Text(text) = &shape.shape else { return None };
                let rect = Rect::from_min_size(text.pos, text.galley.size());
                (text.galley.text() == label && shape.clip_rect.contains_rect(rect))
                    .then(|| rect.center())
            }).expect("the confirmation button is visible at Compact size");
            for pressed in [true, false] {
                let _ = frame(app, vec![Event::PointerMoved(pos), Event::PointerButton {
                    pos, pressed, button: PointerButton::Primary, modifiers: Modifiers::NONE,
                }]);
            }
        };

        open(&mut app);
        assert!(app.transforms_ui.input_text == "Existing Rewrite draft", "opening the handoff changed the existing draft");
        assert_eq!(app.page, Page::Scratchpad);
        assert_eq!(app.core.transform_snapshot().version, 0);
        click_dialog(&mut app, "Keep draft");
        assert!(app.scratchpad_transform.is_none());
        assert_eq!(app.core.transform_snapshot().version, 0);

        ctx.memory_mut(|mem| mem.open_popup(egui::Id::new("originating-recipe-popup")));
        open(&mut app);
        assert!(!ctx.memory(|mem| mem.any_popup_open()));
        let _ = frame(&mut app, vec![]);
        let _ = frame(&mut app, vec![Event::Key {
            key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE,
        }]);
        assert!(app.scratchpad_transform.is_none());

        open(&mut app);
        app.scratchpad.update_note(note_id, "Sample", "Changed after opening", None, 2);
        app.confirm_scratchpad_transform(&ctx);
        assert!(app.scratchpad.get(note_id).unwrap().body == "Changed after opening");
        app.scratchpad.update_note(note_id, "Sample", "Copied note ✓", None, 3);

        open(&mut app);
        app.handle_deeplink_target(crate::deeplink::DeepLinkTarget::Note(other_note.to_string()));
        assert!(app.scratchpad_transform.is_none(), "opening another note dismisses the confirmation");
        app.handle_deeplink_target(crate::deeplink::DeepLinkTarget::Note(note_id.to_string()));
        app.confirm_scratchpad_transform(&ctx);
        assert_eq!(app.core.transform_snapshot().version, 0, "returning to the original note cannot resume the old handoff");

        open(&mut app);
        app.transforms_ui.editor.replace_draft();
        app.confirm_scratchpad_transform(&ctx);
        assert_eq!(app.core.transform_snapshot().version, 0, "even identical text in a new draft is stale");
        open(&mut app);
        app.transforms_ui.input_text.push('!');
        app.confirm_scratchpad_transform(&ctx);
        assert!(app.transforms_ui.input_text == "Existing Rewrite draft!");

        open(&mut app);
        app.transforms.recipes.first_mut().unwrap().prompt.push('!');
        app.confirm_scratchpad_transform(&ctx);
        assert_eq!(app.core.transform_snapshot().version, 0);

        for action in [
            UiAction::GoPage(Page::Lab),
            UiAction::GoPage(Page::Dictate),
            UiAction::SetDictationOnly(true),
        ] {
            open(&mut app);
            app.handle_actions(&ctx, vec![action]);
            app.confirm_scratchpad_transform(&ctx);
            assert!(app.scratchpad_transform.is_none());
            assert_eq!(app.core.transform_snapshot().version, 0);
            app.set_dictation_only(false);
            app.switch_page(Page::Scratchpad);
        }

        open(&mut app);
        click_dialog(&mut app, "Replace draft and run");
        app.confirm_scratchpad_transform(&ctx);
        let run = app.core.transform_snapshot();
        assert_eq!(run.version, 2, "only one recipe was started");
        assert!(run.input == "Copied note ✓");
        assert_eq!(run.recipe_id, recipe_id);
        assert_eq!(app.page, Page::Transforms);
        assert!(app.transforms_ui.input_text == "Copied note ✓");
        assert!(app.scratchpad.get(note_id).unwrap().body == "Copied note ✓");

        app.switch_page(Page::Scratchpad);
        app.transforms_ui.input_text.clear();
        open(&mut app);
        assert!(app.scratchpad_transform.is_none());
        assert_eq!(app.core.transform_snapshot().version, 4, "an empty draft can load the note directly");
        remove_test_profile(&path);
    }

    #[test]
    fn writing_shell_opens_last_tool_but_direct_entries_open_exact_pages() {
        use super::{Page, UiAction};

        let path = test_profile("writing-shell-routes");
        let mut app = make_test_app_on_page(&path, Page::Dictate);
        let ctx = eframe::egui::Context::default();
        app.handle_actions(&ctx, vec![UiAction::OpenWriting]);
        assert_eq!(app.page, Page::Transforms, "a new session opens Rewrite text");
        assert!(Page::Lab.shell_selected(app.page));

        app.handle_actions(&ctx, vec![UiAction::GoPage(Page::Lab)]);
        assert_eq!(app.page, Page::Lab);
        assert!(Page::Lab.shell_selected(app.page));
        assert!(!Page::Lab.shell_selected(Page::Settings));
        app.lab_ui.draft = "A Prompt Lab draft".into();
        app.transforms_ui.input_text = "A Rewrite text draft".into();

        app.handle_actions(&ctx, vec![UiAction::GoPage(Page::Transforms)]);
        assert_eq!(app.page, Page::Transforms);
        app.handle_actions(&ctx, vec![UiAction::GoPage(Page::Settings), UiAction::OpenWriting]);
        assert_eq!(app.page, Page::Transforms);
        assert_eq!(app.lab_ui.draft, "A Prompt Lab draft");
        assert_eq!(app.transforms_ui.input_text, "A Rewrite text draft");

        app.handle_actions(&ctx, vec![UiAction::GoPage(Page::Lab), UiAction::GoPage(Page::Dictate)]);
        app.set_dictation_only(true);
        app.handle_actions(&ctx, vec![UiAction::OpenWriting]);
        assert_eq!(app.page, Page::Dictate);
        app.set_dictation_only(false);
        app.handle_actions(&ctx, vec![UiAction::OpenWriting]);
        assert_eq!(app.page, Page::Lab);

        remove_test_profile(&path);
    }

    #[test]
    fn writing_shell_compact_tab_switches_keep_edit_controls_visible() {
        use super::{Page, UiAction};
        use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, Rect, vec2};

        let path = test_profile("writing-shell-compact");
        let mut app = make_test_app_on_page(&path, Page::Dictate);
        app.settings.layout = crate::theme::LayoutId::Compact;
        let palette = app.settings.theme.palette();
        let ctx = eframe::egui::Context::default();
        ctx.enable_accesskit();
        super::install_fonts(&ctx);
        let frame = |app: &mut super::DraftrApp, events| {
            ctx.run(egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480.0, 760.0))),
                events,
                ..Default::default()
            }, |ctx| {
                app.tour_registry.begin_frame();
                let actions = app.render_shell(ctx, &palette);
                app.handle_actions(ctx, actions);
            })
        };
        let label_at = |out: &egui::FullOutput, label: &str| {
            out.shapes.iter().find_map(|clipped| {
                let egui::Shape::Text(text) = &clipped.shape else { return None };
                let rect = Rect::from_min_size(text.pos, text.galley.size());
                (text.galley.text() == label && clipped.clip_rect.contains_rect(rect)).then(|| rect.center())
            })
        };
        let click = |app: &mut super::DraftrApp, pos| {
            for pressed in [true, false] {
                let _ = frame(app, vec![Event::PointerMoved(pos), Event::PointerButton {
                    pos, pressed, button: PointerButton::Primary, modifiers: Modifiers::NONE,
                }]);
            }
        };
        let assert_tabs = |out: &egui::FullOutput, rewrite_selected: bool| {
            let tree = out.platform_output.accesskit_update.as_ref().unwrap();
            for (label, selected) in [("Rewrite text", rewrite_selected), ("Prompt Lab", !rewrite_selected)] {
                let toggled = if selected { egui::accesskit::Toggled::True } else { egui::accesskit::Toggled::False };
                assert!(tree.nodes.iter().any(|(_, node)| {
                    node.label() == Some(label) && node.toggled() == Some(toggled)
                }), "the accessibility tree exposes the tab name and selected state");
            }
        };

        let _ = frame(&mut app, vec![]);
        let dock = app.tour_registry.rect_of("nav.writing").unwrap().center();
        click(&mut app, dock);
        assert_eq!(app.page, Page::Transforms);

        let out = frame(&mut app, vec![]);
        assert_tabs(&out, true);
        click(&mut app, label_at(&out, "Try sample").expect("Try sample is visible"));
        let out = frame(&mut app, vec![]);
        click(&mut app, label_at(&out, "Edit selection").expect("Edit selection is visible"));
        let out = frame(&mut app, vec![]);
        assert!(label_at(&out, "All recipes").is_some(), "Edit selection opens the real recipe menu");

        app.transforms_ui.input_text = "A long draft.\n".repeat(200);
        let _ = frame(&mut app, vec![
            Event::PointerMoved(Pos2::new(230.0, 410.0)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -550.0),
                modifiers: Modifiers::NONE,
            },
        ]);
        let out = frame(&mut app, vec![]);
        assert!(label_at(&out, "Edit selection").is_some());
        click(&mut app, label_at(&out, "Prompt Lab").expect("Prompt Lab tab is visible"));
        assert_eq!(app.page, Page::Lab);
        let out = frame(&mut app, vec![]);
        assert_tabs(&out, false);
        assert!(label_at(&out, "Engineer").is_some_and(|pos| pos.y > 600.0), "the Lab footer stays visible");
        app.handle_actions(&ctx, vec![UiAction::GoPage(Page::Dictate)]);
        let _ = frame(&mut app, vec![]);
        click(&mut app, dock);
        assert_eq!(app.page, Page::Lab);

        remove_test_profile(&path);
    }

    #[test]
    fn writing_header_shows_title_recessed_icon_tabs_and_clickable_ai_chip() {
        use super::{Page, SettingsSection, UiAction};
        use crate::theme::LayoutId;
        use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Rect, Shape, vec2};

        fn has_stroked_rect_near(shapes: &[egui::epaint::ClippedShape], target: Rect) -> bool {
            fn walk(shape: &Shape, target: Rect) -> bool {
                match shape {
                    Shape::Rect(r) => {
                        r.stroke.width > 0.0
                            && (r.rect.left() - target.left()).abs() <= 1.0
                            && (r.rect.top() - target.top()).abs() <= 1.0
                            && (r.rect.right() - target.right()).abs() <= 1.0
                            && (r.rect.bottom() - target.bottom()).abs() <= 1.0
                    }
                    Shape::Vec(v) => v.iter().any(|s| walk(s, target)),
                    _ => false,
                }
            }
            shapes.iter().any(|c| walk(&c.shape, target))
        }

        fn has_stroked_chip_around(shapes: &[egui::epaint::ClippedShape], pt: Pos2, max_right: f32) -> bool {
            fn walk(shape: &Shape, pt: Pos2, max_right: f32) -> bool {
                match shape {
                    Shape::Rect(r) => {
                        r.stroke.width > 0.0
                            && r.rect.contains(pt)
                            && r.rect.height() >= 20.0
                            && r.rect.height() <= 32.0
                            && r.rect.right() <= max_right + 0.5
                    }
                    Shape::Vec(v) => v.iter().any(|s| walk(s, pt, max_right)),
                    _ => false,
                }
            }
            shapes.iter().any(|c| walk(&c.shape, pt, max_right))
        }

        fn text_rects(out: &egui::FullOutput, needle: &str, exact: bool) -> Vec<Rect> {
            fn walk(shape: &Shape, clip: Rect, needle: &str, exact: bool, found: &mut Vec<Rect>) {
                match shape {
                    Shape::Text(t) => {
                        let txt = t.galley.text();
                        let matches = if exact { txt == needle } else { txt.contains(needle) };
                        if matches {
                            let r = Rect::from_min_size(t.pos, t.galley.size());
                            if clip.intersects(r) {
                                found.push(r);
                            }
                        }
                    }
                    Shape::Vec(v) => {
                        for s in v {
                            walk(s, clip, needle, exact, found);
                        }
                    }
                    _ => {}
                }
            }
            let mut found = Vec::new();
            for c in &out.shapes {
                walk(&c.shape, c.clip_rect, needle, exact, &mut found);
            }
            found
        }

        for (layout, win_w) in [(LayoutId::Sidebar, 900.0_f32), (LayoutId::Compact, 480.0_f32)] {
            let path = test_profile(&format!("writing-opt1-{layout:?}"));
            let mut app = make_test_app_on_page(&path, Page::Transforms);
            app.settings.layout = layout;
            let palette = app.settings.theme.palette();
            let ctx = eframe::egui::Context::default();
            ctx.enable_accesskit();
            super::install_fonts(&ctx);

            let frame = |app: &mut super::DraftrApp, events| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(win_w, 760.0))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        app.tour_registry.begin_frame();
                        let actions = app.render_shell(ctx, &palette);
                        app.handle_actions(ctx, actions);
                    },
                )
            };
            let click = |app: &mut super::DraftrApp, pos| {
                for pressed in [true, false] {
                    let _ = frame(
                        app,
                        vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                pressed,
                                button: PointerButton::Primary,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                    );
                }
            };

            let out = frame(&mut app, vec![]);
            assert!(
                !text_rects(&out, "Writing", true).is_empty(),
                "{layout:?}: expected 'Writing' page title"
            );
            let track_rect = app
                .tour_registry
                .rect_of("writing.tabs")
                .expect("writing.tabs tour rect should be registered");
            assert!(
                has_stroked_rect_near(&out.shapes, track_rect),
                "{layout:?}: expected outer recessed switch track stroke around {track_rect:?}"
            );

            let tree = out.platform_output.accesskit_update.as_ref().unwrap();
            for (label, selected) in [("Rewrite text", true), ("Prompt Lab", false)] {
                let toggled = if selected {
                    egui::accesskit::Toggled::True
                } else {
                    egui::accesskit::Toggled::False
                };
                assert!(
                    tree.nodes.iter().any(|(_, n)| n.label() == Some(label) && n.toggled() == Some(toggled)),
                    "{layout:?}: missing AccessKit tab '{label}' selected={selected}"
                );
            }

            let ai_label = super::ui::personalize::rewrite_model_label(
                &app.settings,
                &app.local_llm_status,
                &app.installed_local_llm_ids,
                app.ollama_available.then_some(app.models.as_slice()),
            );
            let ai_rects = text_rects(&out, &ai_label, false);
            let ai_rect = ai_rects
                .first()
                .copied()
                .unwrap_or_else(|| panic!("{layout:?}: expected AI model chip text '{ai_label}'"));
            assert!(
                has_stroked_chip_around(&out.shapes, ai_rect.center(), win_w),
                "{layout:?}: expected stroked chip around AI model label at {ai_rect:?}"
            );
            click(&mut app, ai_rect.center());
            assert_eq!(app.page, Page::Settings, "{layout:?}: clicking AI chip opens Settings");
            assert_eq!(
                app.settings_ui.section,
                SettingsSection::VoiceAi,
                "{layout:?}: clicking AI chip opens Voice & AI"
            );

            app.handle_actions(&ctx, vec![UiAction::GoPage(Page::Transforms)]);
            let out = frame(&mut app, vec![]);
            let rw_pos = text_rects(&out, "Rewrite text", true)[0].center();
            let pl_pos = text_rects(&out, "Prompt Lab", true)[0].center();
            click(&mut app, pl_pos);
            assert_eq!(app.page, Page::Lab, "{layout:?}: clicking Prompt Lab tab switches to Lab");
            let out_lab = frame(&mut app, vec![]);
            assert!(
                !text_rects(&out_lab, "Writing", true).is_empty(),
                "{layout:?}: Prompt Lab view keeps 'Writing' page title"
            );
            assert_eq!(
                text_rects(&out_lab, "Prompt Lab", true).len(),
                1,
                "{layout:?}: Prompt Lab must appear once (tab only, no duplicate title)"
            );
            assert!(
                !text_rects(&out_lab, "Models", false).is_empty()
                    && !text_rects(&out_lab, "New draft", true).is_empty(),
                "{layout:?}: Prompt Lab header controls stay visible"
            );

            click(&mut app, rw_pos);
            assert_eq!(app.page, Page::Transforms, "{layout:?}: clicking Rewrite text tab switches back");
            let out = frame(&mut app, vec![]);
            let rw_node_id = out
                .platform_output
                .accesskit_update
                .as_ref()
                .unwrap()
                .nodes
                .iter()
                .find(|(_, n)| n.label() == Some("Rewrite text"))
                .map(|(nid, _)| *nid)
                .expect("AccessKit Rewrite text tab id");
            let mut tab_focused = false;
            for _ in 0..24 {
                let tab_out = frame(
                    &mut app,
                    vec![Event::Key {
                        key: Key::Tab,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    }],
                );
                if tab_out
                    .platform_output
                    .accesskit_update
                    .as_ref()
                    .map(|u| u.focus)
                    == Some(rw_node_id)
                {
                    tab_focused = true;
                    break;
                }
            }
            assert!(tab_focused, "{layout:?}: Rewrite text tab must be reachable via Tab key");
            let _ = frame(&mut app, vec![]);
            let _ = frame(
                &mut app,
                vec![Event::Key {
                    key: Key::ArrowRight,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
            );
            assert_eq!(app.page, Page::Lab, "{layout:?}: ArrowRight should switch to Prompt Lab");
            let _ = frame(
                &mut app,
                vec![Event::Key {
                    key: Key::ArrowLeft,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
            );
            assert_eq!(app.page, Page::Transforms, "{layout:?}: ArrowLeft should switch back to Rewrite text");

            remove_test_profile(&path);
        }
    }

    #[test]
    fn rewrite_text_discovery_chips_undo_reset_dictation_and_cancel_work() {
        use super::{FocusedDraftrField, Page, SettingsSection, UiAction};
        use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Rect, vec2};

        let path = test_profile("rewrite-discovery-undo-reset");
        let mut app = make_test_app_on_page(&path, Page::Transforms);
        app.settings.layout = crate::theme::LayoutId::Compact;
        app.settings.command_hotkey = None;
        let palette = app.settings.theme.palette();
        let ctx = eframe::egui::Context::default();
        super::install_fonts(&ctx);

        let frame = |app: &mut super::DraftrApp, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480.0, 760.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    app.tour_registry.begin_frame();
                    app.update_focused_draftr_field(ctx);
                    let actions = app.render_shell(ctx, &palette);
                    app.handle_actions(ctx, actions);
                },
            )
        };
        let label_at = |out: &egui::FullOutput, needle: &str| {
            out.shapes.iter().find_map(|clipped| {
                let egui::Shape::Text(text) = &clipped.shape else { return None };
                let rect = Rect::from_min_size(text.pos, text.galley.size());
                (text.galley.text().contains(needle) && clipped.clip_rect.contains_rect(rect))
                    .then(|| rect.center())
            })
        };
        let click = |app: &mut super::DraftrApp, pos| {
            for pressed in [true, false] {
                let _ = frame(
                    app,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            pressed,
                            button: PointerButton::Primary,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
            }
        };

        let out = frame(&mut app, vec![]);
        fn has_muted_placeholder(shape: &egui::Shape, needle: &str, muted: egui::Color32) -> bool {
            match shape {
                egui::Shape::Text(t) => {
                    t.galley.text().contains(needle)
                        && (t.override_text_color == Some(muted)
                            || t.galley
                                .job
                                .sections
                                .first()
                                .is_some_and(|s| s.format.color == muted))
                }
                egui::Shape::Vec(v) => v.iter().any(|s| has_muted_placeholder(s, needle, muted)),
                _ => false,
            }
        }
        let placeholder_muted = out.shapes.iter().any(|clipped| {
            has_muted_placeholder(
                &clipped.shape,
                "Paste text here or try the sample.",
                palette.muted,
            )
        });
        assert!(placeholder_muted, "empty Rewrite text placeholder should use muted color");
        let cmd_pos = label_at(&out, "Command Mode: Off · Set key")
            .expect("Command Mode chip should be visible in compact Rewrite text header");
        assert!(label_at(&out, "Dictate edit").is_some());
        click(&mut app, cmd_pos);
        assert_eq!(app.page, Page::Settings);
        assert_eq!(app.settings_ui.section, SettingsSection::General);

        app.handle_actions(&ctx, vec![UiAction::GoPage(Page::Transforms)]);
        let _ = frame(&mut app, vec![]);
        app.handle_actions(&ctx, vec![UiAction::GoSettingsSection(SettingsSection::VoiceAi)]);
        assert_eq!(app.page, Page::Settings);
        assert_eq!(app.settings_ui.section, SettingsSection::VoiceAi);

        app.handle_actions(&ctx, vec![UiAction::GoPage(Page::Transforms)]);
        app.handle_actions(
            &ctx,
            vec![UiAction::TransformAddCustom {
                name: "Undoable".into(),
                description: "Custom".into(),
                prompt: "Original custom prompt".into(),
            }],
        );
        let custom_id = app.transforms_ui.selected_recipe_id.clone();
        assert!(!custom_id.is_empty());
        app.handle_actions(&ctx, vec![UiAction::TransformDeleteCustom(custom_id.clone())]);
        assert!(app.transforms.get(&custom_id).is_none());
        assert!(app.transforms_ui.last_deleted_recipe.is_some());
        app.handle_actions(&ctx, vec![UiAction::TransformUndoDelete]);
        assert!(app.transforms.get(&custom_id).is_some());
        assert!(app.transforms_ui.last_deleted_recipe.is_none());

        app.handle_actions(
            &ctx,
            vec![UiAction::TransformUpdateRecipe {
                id: "make-concise".into(),
                name: "Make Concise".into(),
                description: "Edited".into(),
                prompt: "Temporary edit".into(),
            }],
        );
        assert!(app.transforms.get("make-concise").unwrap().is_definition_edited());
        app.handle_actions(&ctx, vec![UiAction::TransformResetBuiltin("make-concise".into())]);
        assert!(!app.transforms.get("make-concise").unwrap().is_definition_edited());

        app.transforms_ui.editor.manage_recipes = true;
        app.transforms_ui.begin_create_custom();
        let _ = frame(&mut app, vec![]);
        ctx.memory_mut(|m| m.request_focus(egui::Id::new(crate::ui::transform_editor::RECIPE_PROMPT)));
        let _ = frame(&mut app, vec![]);
        let expected_ver = app.transforms_ui.recipe_form_version;
        assert_eq!(app.focused_draftr_field, FocusedDraftrField::TransformRecipePrompt(expected_ver));
        assert!(app.route_focused_in_app_dictation("Make bullets concise."));
        assert!(app.transforms_ui.custom_prompt.contains("Make bullets concise."));

        // Opening another recipe form invalidates stale TransformRecipePrompt dictation.
        let recipe_clone = app.transforms.get("make-concise").unwrap().clone();
        app.transforms_ui.begin_edit_recipe(&recipe_clone);
        assert!(app.route_focused_in_app_dictation("Should go to retained."));
        assert!(!app.transforms_ui.custom_prompt.contains("Should go to retained."));
        assert!(app.retained.iter().any(|(text, _)| text == "Should go to retained."));

        // Open popups keep Esc when recipe form is open.
        let popup_id = egui::Id::new("preview-manage-recipe-popup");
        ctx.memory_mut(|m| m.open_popup(popup_id));
        let _ = frame(
            &mut app,
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(app.transforms_ui.recipe_form_open(), "Esc should not close recipe form while a popup is open");
        ctx.memory_mut(|m| m.close_popup());

        // Oversized selection and instruction are rejected before queueing a transform.
        let huge = "a".repeat(crate::command_mode::MAX_SELECTION_BYTES + 1);
        let run_ver_before = app.core.transform_snapshot().version;
        app.transforms_ui.input_text = huge.clone();
        app.handle_actions(
            &ctx,
            vec![UiAction::TransformRewrite {
                target: crate::ui::transform_editor::EditTarget {
                    draft: huge.clone(),
                    range: 0..huge.len(),
                },
                rewrite: crate::ui::transform_editor::Rewrite::Recipe("make-concise".into()),
            }],
        );
        assert_eq!(app.core.transform_snapshot().version, run_ver_before);

        app.transforms_ui.input_text = "Short sample paragraph.".into();
        app.handle_actions(
            &ctx,
            vec![UiAction::TransformRewrite {
                target: crate::ui::transform_editor::EditTarget {
                    draft: app.transforms_ui.input_text.clone(),
                    range: 0..5,
                },
                rewrite: crate::ui::transform_editor::Rewrite::Instruction(huge),
            }],
        );
        assert_eq!(app.core.transform_snapshot().version, run_ver_before);

        let target = crate::ui::transform_editor::EditTarget {
            draft: app.transforms_ui.input_text.clone(),
            range: 0..5,
        };
        app.transforms_ui.editor.start(target, 1, "Polish");
        let running_out = frame(&mut app, vec![]);
        assert!(label_at(&running_out, "Running Polish…").is_some());
        app.handle_actions(&ctx, vec![UiAction::TransformCancel]);
        let canceled_out = frame(&mut app, vec![]);
        assert!(label_at(&canceled_out, "Edit canceled.").is_some());
        let _ = frame(
            &mut app,
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(!app.transforms_ui.recipe_form_open());

        remove_test_profile(&path);
    }

    #[test]
    fn dictation_only_shortcuts_command_palette_and_deeplinks_are_scoped() {
        use eframe::egui::{self, Event, Key, Modifiers};

        let path = test_profile("dictation-only-guards");
        let mut app = make_test_app(&path);
        app.favorites.push(crate::storage::Favorite {
            name: "Fav 1".into(),
            text: "Text".into(),
            when: "2026-12-01 09:00".into(),
            uses: 0,
        });
        app.meeting_ui.notes.push(crate::meeting::MeetingNote {
            id: 7,
            title: "Standup".into(),
            summary: "Discussed shipping".into(),
            ..Default::default()
        });
        app.settings.dictation_only = true;
        app.page = super::Page::Dictate;

        let ctx = eframe::egui::Context::default();
        let press = |app: &mut super::DraftrApp, key: Key, modifiers: Modifiers| {
            let _ = ctx.run(
                egui::RawInput {
                    events: vec![Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                },
                |ctx| app.shortcuts(ctx),
            );
        };

        // Mode picker blocks all shortcuts.
        app.show_mode_picker = true;
        press(&mut app, Key::Num2, Modifiers::COMMAND);
        press(&mut app, Key::K, Modifiers::COMMAND);
        assert_eq!(app.page, super::Page::Dictate);
        assert!(!app.palette_open);

        // Ctrl+1..3 map to Dictate, Dictionary, Settings; Ctrl+4..9 & Ctrl+B are disabled.
        app.show_mode_picker = false;
        press(&mut app, Key::Num2, Modifiers::COMMAND);
        assert_eq!(app.page, super::Page::Dictionary);
        press(&mut app, Key::Num3, Modifiers::COMMAND);
        assert_eq!(app.page, super::Page::Settings);
        press(&mut app, Key::Num1, Modifiers::COMMAND);
        assert_eq!(app.page, super::Page::Dictate);

        for num in [Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9] {
            press(&mut app, num, Modifiers::COMMAND);
            assert_eq!(app.page, super::Page::Dictate, "{num:?} must be disabled in Dictation Only");
        }
        let collapsed_before = app.settings.sidebar_collapsed;
        press(&mut app, Key::B, Modifiers::COMMAND);
        assert_eq!(app.settings.sidebar_collapsed, collapsed_before);

        // Command palette omits hidden pages/sections/actions/favorites/meetings/layouts.
        let cmds = app.build_palette_commands();
        assert!(cmds.iter().any(|(_, _, c)| matches!(c, super::PCmd::ToggleDictationOnly)));
        assert!(cmds.iter().any(|(_, _, c)| matches!(c, super::PCmd::Go(super::Page::Dictate))));
        assert!(cmds.iter().any(|(_, _, c)| matches!(c, super::PCmd::Go(super::Page::Dictionary))));
        assert!(cmds.iter().any(|(_, _, c)| matches!(c, super::PCmd::Go(super::Page::Settings))));
        assert!(!cmds.iter().any(|(_, _, c)| matches!(
            c,
            super::PCmd::Go(super::Page::Lab | super::Page::Meetings | super::Page::Scratchpad | super::Page::Tasks | super::Page::Insights | super::Page::Transforms | super::Page::Style | super::Page::Help)
                | super::PCmd::GoInsightsTab(_)
                | super::PCmd::ToggleSidebar
                | super::PCmd::NewLabDraft
                | super::PCmd::ToggleMeeting
                | super::PCmd::StartAssistant
                | super::PCmd::PasteDraft
                | super::PCmd::ToggleDestination
                | super::PCmd::StartTour
                | super::PCmd::LoadFavorite(_)
                | super::PCmd::JumpMeeting(_)
                | super::PCmd::Layout(_)
                | super::PCmd::SettingsSection(SettingsSection::PromptLab | SettingsSection::Integrations)
        )));

        app.handle_actions(&ctx, vec![crate::ui::UiAction::OpenWriting]);
        assert_eq!(app.page, super::Page::Dictate);
        for tool in [super::Page::Lab, super::Page::Transforms] {
            app.handle_actions(&ctx, vec![crate::ui::UiAction::GoPage(tool)]);
            assert_eq!(app.page, super::Page::Dictate);
        }

        // Full Workspace palette restores hidden entries.
        app.settings.dictation_only = false;
        let full_cmds = app.build_palette_commands();
        assert!(full_cmds.iter().any(|(_, _, c)| matches!(c, super::PCmd::Go(super::Page::Lab))));
        assert!(full_cmds.iter().any(|(_, label, c)| {
            label.contains("Rewrite text") && matches!(c, super::PCmd::Go(super::Page::Transforms))
        }));
        assert!(full_cmds.iter().any(|(_, _, c)| matches!(c, super::PCmd::LoadFavorite(0))));
        assert!(full_cmds.iter().any(|(_, _, c)| matches!(c, super::PCmd::JumpMeeting(7))));
        assert!(full_cmds.iter().any(|(_, _, c)| matches!(c, super::PCmd::SettingsSection(SettingsSection::PromptLab))));

        // Deep links clamp hidden views in Dictation Only and allow valid ones.
        app.settings.dictation_only = true;
        for key in ["lab", "promptlab", "transforms", "polish"] {
            app.handle_deeplink_target(crate::deeplink::DeepLinkTarget::Page(key.into()));
            assert_eq!(app.page, super::Page::Dictate);
            assert_eq!(
                app.toast.as_ref().map(|(m, _)| m.as_str()),
                Some("Switch to Full Workspace to open that view.")
            );
        }

        app.toast = None;
        app.handle_deeplink_target(crate::deeplink::DeepLinkTarget::Settings("integrations".into()));
        assert_eq!(app.page, super::Page::Settings);
        assert_eq!(app.settings_ui.section, SettingsSection::General);
        assert_eq!(
            app.toast.as_ref().map(|(m, _)| m.as_str()),
            Some("Switch to Full Workspace to open that view.")
        );

        app.handle_deeplink_target(crate::deeplink::DeepLinkTarget::Meeting("7".into()));
        assert_eq!(app.page, super::Page::Dictate);
        app.handle_deeplink_target(crate::deeplink::DeepLinkTarget::TourStart);
        assert_eq!(app.page, super::Page::Dictate);
        assert!(!app.tour_state.active);

        app.handle_deeplink_target(crate::deeplink::DeepLinkTarget::Settings("snippets".into()));
        assert_eq!(app.page, super::Page::Dictionary);
        assert_eq!(app.dictionary_ui.tab, crate::ui::DictionaryTab::Snippets);

        remove_test_profile(&path);
    }

    #[test]
    fn dictation_only_first_run_picker_and_shell_render_cleanly() {
        use eframe::egui::{self, vec2, Pos2, Rect, ViewportCommand, ViewportId};

        fn gather_texts(shape: &egui::Shape, out: &mut Vec<(Pos2, String)>) {
            match shape {
                egui::Shape::Text(t) => out.push((t.pos, t.galley.text().to_owned())),
                egui::Shape::Vec(v) => {
                    for s in v {
                        gather_texts(s, out);
                    }
                }
                _ => {}
            }
        }

        let path = test_profile("dictation-only-picker-shell");
        let mut app = make_test_app(&path);
        let ctx = eframe::egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "brand", "serif", "lantern-transcript"] {
            fonts
                .families
                .insert(egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts.clone());

        let p = app.settings.theme.palette();

        // 1. First-run mode picker renders both cards at 920x720 (side-by-side) and 480x760 (stacked).
        app.show_mode_picker = true;
        for size in [vec2(920.0, 720.0), vec2(480.0, 760.0)] {
            let mut texts = Vec::new();
            for _ in 0..2 {
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                        ..Default::default()
                    },
                    |ctx| {
                        let _ = app.render_shell(ctx, &p);
                    },
                );
                texts.clear();
                for c in &out.shapes {
                    gather_texts(&c.shape, &mut texts);
                }
            }
            if size.x < 560.0 {
                // Scroll inside the 380px-tall modal ScrollArea so the second stacked card & footer render into view.
                let mut scrolled_texts = texts.clone();
                let mut sim_time = 1.0_f64;
                for frame in 0..5 {
                    let mut events = vec![egui::Event::PointerMoved(egui::pos2(240.0, 380.0))];
                    if frame < 3 {
                        events.push(egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: vec2(0.0, -240.0),
                            modifiers: egui::Modifiers::NONE,
                        });
                    }
                    let out = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                            time: Some(sim_time),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            let _ = app.render_shell(ctx, &p);
                        },
                    );
                    sim_time += 0.15;
                    for c in &out.shapes {
                        gather_texts(&c.shape, &mut scrolled_texts);
                    }
                }
                for expected in [
                    "Choose your Draftr mode",
                    "Dictation Only",
                    "Full Workspace",
                    "Start in Dictation Only",
                    "Start in Full Workspace",
                    "You can switch between modes anytime in one click without losing any data.",
                ] {
                    assert!(
                        scrolled_texts.iter().any(|(_, t)| t.contains(expected)),
                        "mode picker at {size:?} missing '{expected}'"
                    );
                }
                let d_y = scrolled_texts
                    .iter()
                    .find(|(_, t)| t == "Dictation Only")
                    .map(|(pos, _)| pos.y)
                    .unwrap();
                let f_y = scrolled_texts
                    .iter()
                    .find(|(_, t)| t == "Full Workspace")
                    .map(|(pos, _)| pos.y)
                    .unwrap();
                assert!(
                    f_y > d_y + 80.0,
                    "cards should stack vertically at {size:?}: d_y={d_y}, f_y={f_y}"
                );
                continue;
            }
            for expected in [
                "Choose your Draftr mode",
                "Dictation Only",
                "Full Workspace",
                "Start in Dictation Only",
                "Start in Full Workspace",
                "You can switch between modes anytime in one click without losing any data.",
            ] {
                assert!(
                    texts.iter().any(|(_, t)| t.contains(expected)),
                    "mode picker at {size:?} missing '{expected}'; got texts={texts:?}"
                );
            }
            for (_, txt) in &texts {
                assert!(
                    !txt.contains('\u{2713}') && !txt.contains('\u{25be}'),
                    "mode picker at {size:?} has tofu glyph in {txt:?}"
                );
            }
            let d_pos = texts
                .iter()
                .find(|(_, t)| t == "Start in Dictation Only")
                .map(|(pos, _)| *pos)
                .unwrap();
            let f_pos = texts
                .iter()
                .find(|(_, t)| t == "Start in Full Workspace")
                .map(|(pos, _)| *pos)
                .unwrap();
            assert!(
                (d_pos.y - f_pos.y).abs() < 40.0 && f_pos.x > d_pos.x + 120.0,
                "cards should sit side-by-side at {size:?}: d={d_pos:?}, f={f_pos:?}"
            );
        }

        // Clicking "Start in Dictation Only" selects Dictation Only and clears show_mode_picker.
        let mut click_pos = None;
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 720.0))),
                ..Default::default()
            },
            |ctx| {
                let _ = app.render_shell(ctx, &p);
            },
        );
        let mut texts = Vec::new();
        for c in &out.shapes {
            gather_texts(&c.shape, &mut texts);
        }
        if let Some((pos, _)) = texts.iter().find(|(_, t)| t == "Start in Dictation Only") {
            click_pos = Some(egui::pos2(pos.x + 16.0, pos.y + 6.0));
        }
        let cp = click_pos.expect("Start in Dictation Only CTA position");
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 720.0))),
                events: vec![
                    egui::Event::PointerMoved(cp),
                    egui::Event::PointerButton {
                        pos: cp,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: cp,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                let _ = app.render_shell(ctx, &p);
            },
        );
        assert!(!app.show_mode_picker);
        assert!(app.settings.dictation_only);
        assert!(app.settings.mode_chosen);

        // 2. Dictation Only shell renders cleanly at 920x720 and 480x760 Compact.
        for size in [vec2(920.0, 720.0), vec2(480.0, 760.0)] {
            app.page = super::Page::Dictate;
            let mut texts = Vec::new();
            for _ in 0..2 {
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                        ..Default::default()
                    },
                    |ctx| {
                        let _ = app.render_shell(ctx, &p);
                    },
                );
                texts.clear();
                for c in &out.shapes {
                    gather_texts(&c.shape, &mut texts);
                }
            }
            for expected in ["Dictate", "Dictionary", "Settings", "Quit"] {
                assert!(
                    texts.iter().any(|(pos, t)| t == expected && pos.y < 60.0 && pos.x >= 0.0 && pos.x < size.x),
                    "Dictation Only rail at {size:?} missing or overflowing '{expected}'"
                );
            }
            let full_lbl = if size.x < 540.0 { "Full" } else { "Full Workspace" };
            assert!(
                texts.iter().any(|(pos, t)| t == full_lbl && pos.y < 60.0 && pos.x < size.x),
                "Dictation Only rail at {size:?} missing '{full_lbl}'"
            );
            if size.x >= 760.0 {
                assert!(texts.iter().any(|(pos, t)| t == "Ready" && pos.y < 60.0));
            }
            for hidden in ["Prompt Lab", "Meetings", "Scratchpad", "Tasks", "Insights"] {
                assert!(
                    !texts.iter().any(|(pos, t)| t == hidden && pos.y < 60.0),
                    "Dictation Only rail at {size:?} leaked '{hidden}'"
                );
            }
            for (_, txt) in &texts {
                assert!(
                    !txt.contains('\u{2713}') && !txt.contains('\u{25be}'),
                    "Dictation Only shell at {size:?} has tofu glyph in {txt:?}"
                );
            }
        }

        // 3. apply_settings emits [480, 560] min size for Dictation Only even under Sidebar layout.
        app.settings.layout = crate::theme::LayoutId::Sidebar;
        app.last_layout = crate::theme::LayoutId::Sidebar;
        app.last_min_size_key = None;
        app.settings.dictation_only = true;
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 720.0))),
                viewports: [(
                    ViewportId::ROOT,
                    egui::ViewportInfo {
                        monitor_size: Some(vec2(1920.0, 1080.0)),
                        ..Default::default()
                    },
                )]
                .into_iter()
                .collect(),
                ..Default::default()
            },
            |ctx| app.apply_settings(ctx),
        );
        let mins: Vec<egui::Vec2> = out
            .viewport_output
            .get(&ViewportId::ROOT)
            .map(|vo| {
                vo.commands
                    .iter()
                    .filter_map(|c| match c {
                        ViewportCommand::MinInnerSize(s) => Some(*s),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(mins, vec![vec2(480.0, 560.0)]);

        remove_test_profile(&path);
    }

    #[test]
    fn whats_new_modal_renders_cleanly_at_desk_and_compact_and_dismisses_persisting_version() {
        use crate::ui::UiAction;
        use eframe::egui::{self, vec2, Pos2, Rect};

        fn gather_texts(shape: &egui::Shape, out: &mut Vec<(Pos2, String)>) {
            match shape {
                egui::Shape::Text(t) => out.push((t.pos, t.galley.text().to_owned())),
                egui::Shape::Vec(v) => {
                    for s in v {
                        gather_texts(s, out);
                    }
                }
                _ => {}
            }
        }

        let path = test_profile("whats-new-modal");
        let mut app = make_test_app(&path);
        app.show_whats_new = true;
        let ctx = eframe::egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "brand", "serif", "lantern-transcript"] {
            fonts
                .families
                .insert(egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts.clone());
        let p = app.settings.theme.palette();
        let entry = crate::release_notes::current();

        // 1. Renders cleanly at Desk (920x760), Compact (480x760), and zoomed min_inner_size (384x448)
        // with pinned footer CTAs above fold.
        for size in [vec2(920.0, 760.0), vec2(480.0, 760.0), vec2(384.0, 448.0)] {
            let mut texts = Vec::new();
            for _ in 0..2 {
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                        ..Default::default()
                    },
                    |ctx| {
                        let _ = app.render_shell(ctx, &p);
                    },
                );
                texts.clear();
                for c in &out.shapes {
                    gather_texts(&c.shape, &mut texts);
                }
            }
            for expected in [
                "What's new in Draftr",
                &format!("v{}", entry.version),
                entry.highlights[0].title,
                "Full notes on GitHub",
                "Walk me through it",
                "Got it",
            ] {
                let pos = texts
                    .iter()
                    .find(|(_, t)| t.contains(expected))
                    .map(|(pos, _)| *pos)
                    .unwrap_or_else(|| panic!("modal at {size:?} missing '{expected}'"));
                assert!(
                    pos.x <= size.x - 12.0 && pos.y <= size.y - 12.0,
                    "'{expected}' at {pos:?} overflowed {size:?}"
                );
            }
            for (_, t) in &texts {
                for ch in ['✓', '▾'] {
                    assert!(!t.contains(ch), "modal rendered missing-glyph char {ch:?} in {t:?}");
                }
            }
        }

        // 2. Clicking "Next" advances to Slide 1 and updates the CTA button; clicking "Try it in Insights"
        // jumps to Insights and dismisses; clicking "Got it" dismisses and persists version.
        let click_pos = |texts: &[(Pos2, String)], label: &str| -> Pos2 {
            texts
                .iter()
                .find(|(_, t)| t == label)
                .map(|(pos, _)| egui::pos2(pos.x + 12.0, pos.y + 6.0))
                .unwrap_or_else(|| panic!("missing CTA {label:?}"))
        };
        let click_at = |app: &mut super::DraftrApp, pos: Pos2| -> Vec<UiAction> {
            let mut emitted = Vec::new();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 760.0))),
                    events: vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            modifiers: egui::Modifiers::NONE,
                        },
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed: false,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    emitted = app.render_shell(ctx, &p);
                },
            );
            emitted
        };

        let mut texts = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                let _ = app.render_shell(ctx, &p);
            },
        );
        for c in &out.shapes {
            gather_texts(&c.shape, &mut texts);
        }
        let next_pos = click_pos(&texts, "Next");
        let _ = click_at(&mut app, next_pos);
        assert_eq!(app.whats_new_slide, 1);

        let mut texts_s1 = Vec::new();
        let out_s1 = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                let _ = app.render_shell(ctx, &p);
            },
        );
        for c in &out_s1.shapes {
            gather_texts(&c.shape, &mut texts_s1);
        }
        let s1_spot = crate::release_notes::spotlight_for(entry.version, 1);
        assert!(texts_s1.iter().any(|(_, t)| t.contains(entry.highlights[1].title)));
        assert!(texts_s1.iter().any(|(_, t)| t == s1_spot.cta_label));
        assert!(texts_s1.iter().any(|(_, t)| t == "Walk me through it"));

        // Jump via Slide 1 CTA dismisses & navigates to its target page
        let jump_pos = click_pos(&texts_s1, s1_spot.cta_label);
        let jump_actions = click_at(&mut app, jump_pos);
        assert!(!app.show_whats_new);
        assert_eq!(app.settings.last_seen_version, crate::updater::CURRENT_VERSION);
        assert!(jump_actions
            .iter()
            .any(|a| matches!(a, UiAction::GoSettingsSection(crate::ui::SettingsSection::VoiceAi))));

        // Reopen resets slide to 0, and clicking "Got it" dismisses cleanly.
        app.handle_actions(&ctx, vec![UiAction::OpenWhatsNew]);
        assert!(app.show_whats_new);
        assert_eq!(app.whats_new_slide, 0);

        let mut texts_s0 = Vec::new();
        let out_s0 = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                let _ = app.render_shell(ctx, &p);
            },
        );
        for c in &out_s0.shapes {
            gather_texts(&c.shape, &mut texts_s0);
        }
        let got_it = click_pos(&texts_s0, "Got it");
        let _ = click_at(&mut app, got_it);
        assert!(!app.show_whats_new);
        assert_eq!(app.settings.last_seen_version, crate::updater::CURRENT_VERSION);

        // 3. Reopening via UiAction::OpenWhatsNew works anytime; Dictation Only hides Prompt Lab CTAs and
        // walkthrough button while blocking Page::Insights/Page::Lab in switch_page.
        app.handle_actions(&ctx, vec![UiAction::OpenWhatsNew]);
        assert!(app.show_whats_new);
        app.set_dictation_only(true);
        app.switch_page(super::Page::Insights);
        assert_eq!(app.page, super::Page::Dictate, "Dictation Only must block Page::Insights");

        app.whats_new_slide = 0;
        let mut texts_do_s0 = Vec::new();
        let out_do_s0 = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                let _ = app.render_shell(ctx, &p);
            },
        );
        for c in &out_do_s0.shapes {
            gather_texts(&c.shape, &mut texts_do_s0);
        }
        assert!(
            !texts_do_s0.iter().any(|(_, t)| t == "Open Prompt Lab" || t == "Walk me through it"),
            "Dictation Only must hide Prompt Lab CTAs and walkthrough button"
        );

        // Mode Picker Esc defaults to Full Workspace and ChecklistReset clears all milestones atomically.
        app.show_mode_picker = true;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 760.0))),
                events: vec![egui::Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                let _ = app.render_shell(ctx, &p);
            },
        );
        assert!(!app.show_mode_picker);
        assert!(!app.settings.dictation_only);
        assert!(app.settings.mode_chosen);

        app.checklist.mark_done("first_dictation");
        app.checklist.dismiss();
        app.handle_actions(&ctx, vec![UiAction::ChecklistReset]);
        assert!(!app.checklist.dismissed);
        assert_eq!(app.checklist.completed_count(), 0);

        remove_test_profile(&path);
    }

    #[test]
    fn whats_new_walkthrough_and_tour_sample_prompt_never_clobber_existing_draft() {
        use crate::ui::UiAction;

        let path = test_profile("whats-new-walkthrough");
        let mut app = make_test_app(&path);
        let ctx = eframe::egui::Context::default();
        app.show_whats_new = true;
        app.page = super::Page::Dictate;

        app.handle_actions(&ctx, vec![UiAction::WhatsNewStartWalkthrough]);
        assert!(!app.show_whats_new);
        assert_eq!(app.settings.last_seen_version, crate::updater::CURRENT_VERSION);
        assert_eq!(app.page, super::Page::Settings);
        assert!(app.tour_state.active);
        assert_eq!(
            app.tour_state.active_card().unwrap().target_id,
            "settings.header"
        );

        // Prompt Lab walkthrough sample prompt also loads cleanly into empty Draft without clobbering.
        let nav_144 = app.tour_state.start_release_tour("1.14.4").unwrap();
        app.apply_tour_nav(nav_144);
        assert_eq!(app.page, super::Page::Lab);
        assert_eq!(
            app.tour_state.active_card().unwrap().target_id,
            "lab.models"
        );

        // Opt-in sample prompt loads into empty Draft cleanly without dismissing the tour.
        assert!(app.lab_ui.draft.is_empty());
        app.handle_actions(&ctx, vec![UiAction::TourLoadLabSample]);
        assert_eq!(app.lab_ui.draft, crate::ui::dictate_lab::LAB_SAMPLE_PROMPT);
        assert_eq!(
            app.workspace.call("get_lab", &[]).unwrap()["text"],
            crate::ui::dictate_lab::LAB_SAMPLE_PROMPT
        );
        assert!(app.tour_state.active);

        // Existing user draft is never overwritten.
        app.handle_actions(
            &ctx,
            vec![
                UiAction::LabDraftChanged("My real production prompt".into()),
                UiAction::LabDraftBlurred,
            ],
        );
        app.flush_lab_edits();
        app.handle_actions(&ctx, vec![UiAction::TourLoadLabSample]);
        assert_eq!(app.lab_ui.draft, "My real production prompt");

        remove_test_profile(&path);
    }

    #[test]
    fn t2_style_set_level_preset_reset_toast_and_forced_flags() {
        use crate::style_profile::{StyleCategory, StyleLevel};
        use crate::ui::UiAction;
        use eframe::egui;

        let path = test_profile("t2-style-level");
        let mut app = make_test_app(&path);
        let ctx = egui::Context::default();

        // Normal switch when switches are at default preset: sets Formal preset with NO toast.
        app.toast = None;
        app.handle_actions(
            &ctx,
            vec![UiAction::StyleSetLevel {
                category: StyleCategory::Other,
                level: StyleLevel::Formal,
            }],
        );
        let cfg = app.style_profile.config_for(StyleCategory::Other);
        assert_eq!(cfg.level, StyleLevel::Formal);
        assert!(!cfg.keep_contractions);
        assert!(!cfg.lowercase_start);
        assert!(!cfg.drop_trailing_period);
        assert!(app.toast.is_none(), "normal level switch must emit no toast");

        // Customize Fine-tune switches, then re-click Formal: must reset switches and emit quiet toast.
        app.handle_actions(
            &ctx,
            vec![UiAction::StyleSetFlags {
                category: StyleCategory::Other,
                lowercase_start: true,
                drop_trailing_period: true,
                keep_contractions: true,
            }],
        );
        app.toast = None;
        app.handle_actions(
            &ctx,
            vec![UiAction::StyleSetLevel {
                category: StyleCategory::Other,
                level: StyleLevel::Formal,
            }],
        );
        let cfg = app.style_profile.config_for(StyleCategory::Other);
        assert!(!cfg.lowercase_start && !cfg.drop_trailing_period && !cfg.keep_contractions);
        assert_eq!(
            app.toast.as_ref().map(|(m, _)| m.as_str()),
            Some("Formal preset applied — Fine-tune switches updated")
        );

        // Re-clicking Formal again when already at preset is a no-op with no toast.
        app.toast = None;
        app.handle_actions(
            &ctx,
            vec![UiAction::StyleSetLevel {
                category: StyleCategory::Other,
                level: StyleLevel::Formal,
            }],
        );
        assert!(app.toast.is_none());

        // StyleSetFlags enforces forced flags on Excited and VeryCasual.
        app.handle_actions(
            &ctx,
            vec![
                UiAction::StyleSetLevel {
                    category: StyleCategory::Other,
                    level: StyleLevel::Excited,
                },
                UiAction::StyleSetFlags {
                    category: StyleCategory::Other,
                    lowercase_start: false,
                    drop_trailing_period: true,
                    keep_contractions: true,
                },
            ],
        );
        assert!(!app.style_profile.config_for(StyleCategory::Other).drop_trailing_period);

        app.handle_actions(
            &ctx,
            vec![
                UiAction::StyleSetLevel {
                    category: StyleCategory::Other,
                    level: StyleLevel::VeryCasual,
                },
                UiAction::StyleSetFlags {
                    category: StyleCategory::Other,
                    lowercase_start: false,
                    drop_trailing_period: false,
                    keep_contractions: false,
                },
            ],
        );
        let vc = app.style_profile.config_for(StyleCategory::Other);
        assert!(vc.lowercase_start && vc.drop_trailing_period && !vc.keep_contractions);

        // Save error rolls back config and emits error toast (NOT preset toast).
        let before_err = app.style_profile.config_for(StyleCategory::Other);
        assert!(!before_err.keep_contractions); // customized relative to VeryCasual preset
        app.toast = None;
        app.apply_style_level(StyleCategory::Other, StyleLevel::Formal, true, |_| {
            Err(std::io::Error::other("disk full"))
        });
        assert_eq!(app.style_profile.config_for(StyleCategory::Other), before_err);
        assert_eq!(
            app.toast.as_ref().map(|(m, _)| m.as_str()),
            Some("Could not save your dictation tone.")
        );

        remove_test_profile(&path);
    }

    #[test]
    fn t6_style_open_category_compare_guards_and_paste_open_reset() {
        use crate::style_profile::StyleCategory;
        use crate::ui::{SettingsSection, UiAction};
        use eframe::egui;

        assert_eq!(super::Page::Style.label(), "Writing preferences");

        let path = test_profile("t6-style-handoff");
        let mut app = make_test_app(&path);
        let ctx = egui::Context::default();

        // OpenStyleCategory is a no-op when dictation_only == true.
        app.settings.dictation_only = true;
        app.page = super::Page::Dictate;
        app.handle_actions(&ctx, vec![UiAction::OpenStyleCategory(StyleCategory::Email)]);
        assert_eq!(app.page, super::Page::Dictate);
        assert_eq!(app.settings_ui.style_ui.selected_category, StyleCategory::Other);

        // Direct context switching inside Style preserves global App exceptions & Fine-tune open state
        // while clearing per-context inputs.
        app.settings_ui.style_ui.fine_tune_open = true;
        app.settings_ui.style_ui.exception_app_input = "Linear".into();
        app.settings_ui.style_ui.paste_open = true;
        app.settings_ui.style_ui.preview_edit_open = true;
        app.settings_ui.style_ui.preview_input = "temp".into();
        app.settings_ui.style_ui.new_sample_text = "draft sample".into();
        app.settings_ui.style_ui.error = Some("err".into());
        assert!(app.settings_ui.style_ui.select_category(StyleCategory::Email));
        assert!(!app.settings_ui.style_ui.paste_open);
        assert!(!app.settings_ui.style_ui.preview_edit_open);
        assert!(app.settings_ui.style_ui.preview_input.is_empty());
        assert!(app.settings_ui.style_ui.new_sample_text.is_empty());
        assert!(app.settings_ui.style_ui.error.is_none());
        assert!(app.settings_ui.style_ui.fine_tune_open);
        assert_eq!(app.settings_ui.style_ui.exception_app_input, "Linear");

        // When dictation_only == false, OpenStyleCategory routes to Settings › Voice & AI,
        // selects category, resets per-context UI state, and cancels any running comparison.
        app.settings.dictation_only = false;
        app.settings_ui.style_ui.paste_open = true;
        app.settings_ui.style_ui.preview_edit_open = true;
        app.settings_ui.style_ui.preview_input = "temp".into();
        app.settings_ui.style_ui.new_sample_text = "draft sample".into();
        app.settings_ui.style_ui.error = Some("err".into());
        let (_send, results) = std::sync::mpsc::channel();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        app.tone_comparison_job = Some(super::ToneComparisonJob {
            cancel: cancel.clone(),
            results,
        });
        app.settings_ui.style_ui.tone_comparison.running = true;

        app.handle_actions(
            &ctx,
            vec![UiAction::OpenStyleCategory(StyleCategory::WorkMessages)],
        );
        assert_eq!(app.page, super::Page::Settings);
        assert_eq!(app.settings_ui.section, SettingsSection::VoiceAi);
        assert_eq!(app.settings_ui.style_ui.selected_category, StyleCategory::WorkMessages);
        assert!(!app.settings_ui.style_ui.paste_open);
        assert!(!app.settings_ui.style_ui.preview_edit_open);
        assert!(app.settings_ui.style_ui.preview_input.is_empty());
        assert!(app.settings_ui.style_ui.new_sample_text.is_empty());
        assert!(app.settings_ui.style_ui.error.is_none());
        assert!(cancel.load(std::sync::atomic::Ordering::Acquire));

        // start_tone_comparison runs when tone_comparison.open == true under Voice & AI.
        app.tone_comparison_job = None;
        app.settings_ui.style_ui.tone_comparison.running = false;
        app.settings_ui.style_ui.tone_comparison.open = true;
        app.settings_ui.style_ui.tone_comparison.source = "Please check this update.".into();
        app.start_tone_comparison(&ctx, "Please check this update.".into());
        assert_eq!(
            app.settings_ui.style_ui.tone_comparison.status.as_deref(),
            Some("Tone comparison needs a running local model.")
        );

        // UnloadLocalAiNow cancels a running comparison.
        let (_send2, results2) = std::sync::mpsc::channel();
        let cancel2 = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        app.tone_comparison_job = Some(super::ToneComparisonJob {
            cancel: cancel2.clone(),
            results: results2,
        });
        app.settings_ui.style_ui.tone_comparison.running = true;
        app.handle_actions(&ctx, vec![UiAction::UnloadLocalAiNow]);
        assert!(cancel2.load(std::sync::atomic::Ordering::Acquire));
        assert!(!app.settings_ui.style_ui.tone_comparison.running);

        // SetLocalAiIdleUnloadSecs clamps to [30, 3600] and live-updates supervisor threshold.
        app.handle_actions(&ctx, vec![UiAction::SetLocalAiIdleUnloadSecs(5)]);
        assert_eq!(app.settings.local_ai_idle_unload_secs, 30);
        assert_eq!(app.local_llm_status.idle_unload_secs, 30);
        assert_eq!(crate::local_llm::supervisor().status().idle_unload_secs, 30);
        app.handle_actions(&ctx, vec![UiAction::SetLocalAiIdleUnloadSecs(9999)]);
        assert_eq!(app.settings.local_ai_idle_unload_secs, 3600);
        assert_eq!(app.local_llm_status.idle_unload_secs, 3600);
        assert_eq!(crate::local_llm::supervisor().status().idle_unload_secs, 3600);
        assert_eq!(crate::zonos::supervisor().status().idle_unload_secs, 3600);
        crate::local_llm::supervisor().set_idle_unload_secs(crate::local_llm::DEFAULT_IDLE_UNLOAD_SECS);
        crate::zonos::supervisor().set_idle_unload_secs(crate::zonos::DEFAULT_IDLE_UNLOAD_SECS);

        // Switching Screen Assistant voice backend updates assistant_use_zonos / assistant_use_elevenlabs mutually exclusively.
        app.handle_actions(&ctx, vec![UiAction::SetAssistantTtsBackend(crate::ui::AssistantTtsBackend::Zonos)]);
        assert!(app.settings.assistant_use_zonos);
        assert!(!app.settings.assistant_use_elevenlabs);
        app.handle_actions(&ctx, vec![UiAction::SetAssistantTtsBackend(crate::ui::AssistantTtsBackend::ElevenLabs)]);
        assert!(!app.settings.assistant_use_zonos);
        assert!(app.settings.assistant_use_elevenlabs);
        app.handle_actions(&ctx, vec![UiAction::SetAssistantTtsBackend(crate::ui::AssistantTtsBackend::Windows)]);
        assert!(!app.settings.assistant_use_zonos);
        assert!(!app.settings.assistant_use_elevenlabs);
        app.handle_actions(&ctx, vec![UiAction::SetAssistantZonosUrl("http://localhost:1931".into())]);
        assert_eq!(app.settings.assistant_zonos_url, "http://127.0.0.1:1931");
        assert!(app.settings_ui.zonos_url_error.is_none());
        app.handle_actions(&ctx, vec![UiAction::SetAssistantZonosUrl("https://bad.invalid:1931".into())]);
        assert!(app.settings_ui.zonos_url_error.is_some());
        assert_eq!(app.settings.assistant_zonos_url, "http://127.0.0.1:1931");

        app.handle_actions(
            &ctx,
            vec![
                UiAction::SetAssistantZonosVoice("  Savannah_en-American_F_1  ".into()),
                UiAction::SetAssistantZonosStyle(crate::storage::ZonosVoiceStyle::Upbeat),
                UiAction::SetAssistantZonosSpeed(1.88),
            ],
        );
        assert_eq!(app.settings.assistant_zonos_voice, "Savannah_en-American_F_1");
        assert_eq!(
            app.settings.assistant_zonos_style,
            crate::storage::ZonosVoiceStyle::Upbeat
        );
        assert_eq!(app.settings.assistant_zonos_speed, 1.40);
        app.handle_actions(&ctx, vec![UiAction::SetAssistantZonosSpeed(0.20)]);
        assert_eq!(app.settings.assistant_zonos_speed, 0.75);
        app.handle_actions(&ctx, vec![UiAction::SetAssistantZonosSpeed(1.0)]);
        assert_eq!(app.settings.assistant_zonos_speed, 1.0);

        // Pending custom URL commits cleanly on RefreshZonosStatus / PreviewZonosVoice and rejects invalid input.
        app.settings_ui.zonos_url_input = "https://bad.invalid:1932".into();
        app.handle_actions(&ctx, vec![UiAction::RefreshZonosStatus]);
        assert!(app.settings_ui.zonos_url_error.is_some());
        assert_eq!(app.settings.assistant_zonos_url, "http://127.0.0.1:1931");
        app.settings_ui.zonos_url_input = "http://localhost:1932".into();
        app.handle_actions(&ctx, vec![UiAction::PreviewZonosVoice]);
        assert!(app.settings_ui.zonos_url_error.is_none());
        assert_eq!(app.settings.assistant_zonos_url, "http://127.0.0.1:1932");
        app.handle_actions(&ctx, vec![UiAction::SetAssistantZonosUrl("http://127.0.0.1:1931".into())]);

        // Stale ZonosStatusLoaded events for a superseded URL are ignored cleanly.
        app.settings_ui.zonos_checking = true;
        app.settings_ui.zonos_status = None;
        app.core.emit(UiEvent::ZonosStatusLoaded {
            url: "http://127.0.0.1:1".into(),
            status: crate::tts::ZonosStatus {
                reachable: false,
                detail: "stale probe".into(),
                ..Default::default()
            },
        });
        app.drain_events();
        assert!(!app.settings_ui.zonos_checking);
        assert!(app.settings_ui.zonos_status.is_none());
        app.core.emit(UiEvent::ZonosStatusLoaded {
            url: "http://127.0.0.1:1931".into(),
            status: crate::tts::ZonosStatus {
                reachable: true,
                detail: "Ready (AmericanFemale)".into(),
                ..Default::default()
            },
        });
        app.drain_events();
        assert!(app.settings_ui.zonos_status.as_ref().is_some_and(|s| s.reachable));

        // StyleAddSample closes paste_open on success.
        app.settings_ui.style_ui.paste_open = true;
        app.handle_actions(
            &ctx,
            vec![UiAction::StyleAddSample {
                category: StyleCategory::WorkMessages,
                text: "Looks good, let's merge once CI passes.".into(),
            }],
        );
        assert!(!app.settings_ui.style_ui.paste_open);

        remove_test_profile(&path);
    }

    #[test]
    fn collapsed_sidebar_header_omits_brand_mark_and_centers_expand_button() {
        fn collect_textured_meshes(
            shape: &eframe::egui::Shape,
            out: &mut Vec<(eframe::egui::TextureId, eframe::egui::Rect)>,
        ) {
            match shape {
                eframe::egui::Shape::Mesh(m) => {
                    out.push((m.texture_id, m.calc_bounds()));
                }
                eframe::egui::Shape::Rect(r) => {
                    if let Some(brush) = r.brush.as_ref() {
                        out.push((brush.fill_texture_id, r.rect));
                    }
                }
                eframe::egui::Shape::Vec(v) => {
                    for s in v {
                        collect_textured_meshes(s, out);
                    }
                }
                _ => {}
            }
        }

        let path = test_profile("collapsed-sidebar-header");
        let mut app = make_test_app(&path);
        let ctx = eframe::egui::Context::default();
        let mut fonts = eframe::egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&eframe::egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "brand", "serif", "lantern-transcript"] {
            fonts
                .families
                .insert(eframe::egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts.clone());

        app.tour_state.skip();
        app.settings.layout = crate::theme::LayoutId::Sidebar;
        app.settings.sidebar_collapsed = true;
        app.lantern_animation = false;
        app.settings.theme = crate::theme::ThemeId::GraphiteDesk;
        let p = app.settings.theme.palette();

        let out_collapsed = ctx.run(
            eframe::egui::RawInput {
                screen_rect: Some(eframe::egui::Rect::from_min_size(
                    eframe::egui::Pos2::ZERO,
                    eframe::egui::vec2(920.0, 720.0),
                )),
                ..Default::default()
            },
            |ctx| {
                let _ = app.render_shell(ctx, &p);
            },
        );

        let mut collapsed_meshes = Vec::new();
        for c in &out_collapsed.shapes {
            collect_textured_meshes(&c.shape, &mut collapsed_meshes);
        }
        assert!(
            !collapsed_meshes.iter().any(|(_, r)| r.left() < super::SIDEBAR_COLLAPSED_W),
            "collapsed sidebar must not paint a textured brand_mark inside the rail: {collapsed_meshes:?}"
        );

        // Click the centered 36x36 header expand button at (30, 30) and assert ToggleSidebarCollapsed.
        let center = eframe::egui::pos2(30.0, 30.0);
        let mut actions = Vec::new();
        let _ = ctx.run(
            eframe::egui::RawInput {
                screen_rect: Some(eframe::egui::Rect::from_min_size(
                    eframe::egui::Pos2::ZERO,
                    eframe::egui::vec2(920.0, 720.0),
                )),
                events: vec![
                    eframe::egui::Event::PointerMoved(center),
                    eframe::egui::Event::PointerButton {
                        pos: center,
                        button: eframe::egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: eframe::egui::Modifiers::NONE,
                    },
                    eframe::egui::Event::PointerButton {
                        pos: center,
                        button: eframe::egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: eframe::egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                actions = app.render_shell(ctx, &p);
            },
        );
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, super::UiAction::ToggleSidebarCollapsed)),
            "clicking centered collapsed header expand tile must emit ToggleSidebarCollapsed; got {actions:?}"
        );

        // Expand sidebar and confirm brand_mark renders inside header with GraphiteDesk accent cached.
        app.settings.sidebar_collapsed = false;
        let out_expanded = ctx.run(
            eframe::egui::RawInput {
                screen_rect: Some(eframe::egui::Rect::from_min_size(
                    eframe::egui::Pos2::ZERO,
                    eframe::egui::vec2(920.0, 720.0),
                )),
                ..Default::default()
            },
            |ctx| {
                let _ = app.render_shell(ctx, &p);
            },
        );
        let (cached_accent, cached_tex) = ctx
            .data(|d| {
                d.get_temp::<([u8; 3], eframe::egui::TextureHandle)>(eframe::egui::Id::new(
                    "draftr_brand_mark_tex",
                ))
            })
            .expect("expanded sidebar should cache theme-tinted draftr_brand_mark_tex");
        assert_eq!(cached_accent, [0xf4, 0x83, 0x3b]);

        let mut expanded_meshes = Vec::new();
        for c in &out_expanded.shapes {
            collect_textured_meshes(&c.shape, &mut expanded_meshes);
        }
        assert!(
            expanded_meshes.iter().any(|(tid, r)| {
                *tid == cached_tex.id() && r.left() < super::SIDEBAR_EXPANDED_W && r.top() < 60.0
            }),
            "expanded sidebar header must paint the cached themed brand_mark texture: {expanded_meshes:?}"
        );

        remove_test_profile(&path);
    }

    #[test]
    fn vocab_triage_accept_dismiss_undo_and_drill_clear_round_trip() {
        use crate::dictionary::AutoLearnSuggestion;
        use crate::insights::VocabTriageCandidate;
        use crate::ui::{InsightsTab, UiAction};

        let path = test_profile("vocab-triage-round-trip");
        let mut app = make_test_app(&path);
        let ctx = eframe::egui::Context::default();
        app.dictionary.record_suggestion("wisper", "Whisper", "Cursor", 1_796_551_200);
        let sugg_id = app.dictionary.suggestions[0].id;

        let sugg_cand = VocabTriageCandidate {
            term: "Whisper".into(),
            wrong: Some("wisper".into()),
            suggestion_id: Some(sugg_id),
            category: Some(crate::insights::AppCategory::CodeAndTerminal),
            frequency: 1,
            first_used: "Dec 6, 2026".into(),
            is_correction: true,
        };
        app.insights_dirty = false;
        assert_eq!(app.insights_ui.vocab_session_reviewed, 0);
        app.handle_actions(&ctx, vec![UiAction::VocabTriageAccept(sugg_cand)]);
        assert_eq!(app.insights_ui.vocab_session_reviewed, 1);
        assert!(app.dictionary.entries.iter().any(|e| e.right == "Whisper" && e.wrong == "wisper"));
        assert!(app.dictionary.suggestions.is_empty());
        assert!(app.insights_dirty);

        app.handle_actions(&ctx, vec![UiAction::VocabTriageUndo]);
        assert_eq!(app.insights_ui.vocab_session_reviewed, 0);
        assert!(!app.dictionary.entries.iter().any(|e| e.right == "Whisper"));
        assert_eq!(app.dictionary.suggestions.len(), 1);
        assert_eq!(app.dictionary.suggestions[0].right, "Whisper");

        let spoken_cand = VocabTriageCandidate {
            term: "GraphiteDesk".into(),
            wrong: None,
            suggestion_id: None,
            category: Some(crate::insights::AppCategory::CodeAndTerminal),
            frequency: 2,
            first_used: "Dec 6, 2026".into(),
            is_correction: false,
        };
        app.handle_actions(&ctx, vec![UiAction::VocabTriageDismiss(spoken_cand)]);
        assert_eq!(app.insights_ui.vocab_session_reviewed, 1);
        assert!(app.settings.vocab_dismissed.iter().any(|w| w == "GraphiteDesk"));

        app.handle_actions(&ctx, vec![UiAction::VocabTriageUndo]);
        assert_eq!(app.insights_ui.vocab_session_reviewed, 0);
        assert!(!app.settings.vocab_dismissed.iter().any(|w| w == "GraphiteDesk"));

        // Verify filter/window/ClearDismissedVocab reset vocab_session_reviewed.
        let spoken_cand_2 = VocabTriageCandidate {
            term: "CUDA".into(),
            wrong: None,
            suggestion_id: None,
            category: Some(crate::insights::AppCategory::CodeAndTerminal),
            frequency: 2,
            first_used: "Dec 6, 2026".into(),
            is_correction: false,
        };
        app.handle_actions(&ctx, vec![UiAction::VocabTriageDismiss(spoken_cand_2.clone())]);
        assert_eq!(app.insights_ui.vocab_session_reviewed, 1);
        // Re-dismissing the same already-dismissed word is a no-op (no increment, no undo overwrite).
        app.insights_ui.vocab_undo = None;
        app.handle_actions(&ctx, vec![UiAction::VocabTriageDismiss(spoken_cand_2.clone())]);
        assert_eq!(app.insights_ui.vocab_session_reviewed, 1);
        assert!(app.insights_ui.vocab_undo.is_none());

        app.handle_actions(
            &ctx,
            vec![UiAction::InsightsSetCategoryFilter(Some(
                crate::insights::AppCategory::CodeAndTerminal,
            ))],
        );
        assert_eq!(app.insights_ui.vocab_session_reviewed, 0);
        assert!(app.insights_ui.vocab_undo.is_none());

        app.handle_actions(&ctx, vec![UiAction::VocabTriageAccept(spoken_cand_2)]);
        assert_eq!(app.insights_ui.vocab_session_reviewed, 1);
        assert!(app.insights_ui.vocab_undo.is_some());
        app.handle_actions(&ctx, vec![UiAction::InsightsSetWindowDays(7)]);
        assert_eq!(app.insights_ui.vocab_session_reviewed, 0);
        assert!(app.insights_ui.vocab_undo.is_none());

        // Leaving Page::Insights or calling AcceptVocabSuggestion resets vocab_session_reviewed.
        app.page = super::Page::Insights;
        app.insights_ui.vocab_session_reviewed = 3;
        app.switch_page(super::Page::Dictate);
        assert_eq!(app.insights_ui.vocab_session_reviewed, 0);

        app.insights_ui.vocab_session_reviewed = 2;
        app.handle_actions(&ctx, vec![UiAction::AcceptVocabSuggestion("DictateWord".into())]);
        assert_eq!(app.insights_ui.vocab_session_reviewed, 0);

        let spoken_cand_3 = VocabTriageCandidate {
            term: "TempReset".into(),
            wrong: None,
            suggestion_id: None,
            category: None,
            frequency: 2,
            first_used: "Dec 6, 2026".into(),
            is_correction: false,
        };
        app.handle_actions(&ctx, vec![UiAction::VocabTriageDismiss(spoken_cand_3)]);
        assert_eq!(app.insights_ui.vocab_session_reviewed, 1);
        app.handle_actions(&ctx, vec![UiAction::ClearDismissedVocab]);
        assert_eq!(app.insights_ui.vocab_session_reviewed, 0);

        let extra_sugg = AutoLearnSuggestion {
            id: 555,
            wrong: "draftr".into(),
            right: "Draftr".into(),
            app_name: "Cursor".into(),
            count: 2,
            last_unix: 1_796_551_200,
        };
        app.dictionary.suggestions.push(extra_sugg);

        app.handle_actions(
            &ctx,
            vec![UiAction::InsightsDrillHistory {
                day: Some("2026-12-01".into()),
                category: Some(crate::insights::AppCategory::CodeAndTerminal),
                fixes_only: true,
                query: None,
            }],
        );
        assert_eq!(app.page, super::Page::Insights);
        assert_eq!(app.insights_ui.tab, InsightsTab::History);
        assert!(app.history_ui.has_drill());

        app.handle_actions(&ctx, vec![UiAction::GoInsightsTab(InsightsTab::Overview)]);
        assert_eq!(app.insights_ui.tab, InsightsTab::Overview);
        assert!(!app.history_ui.has_drill());

        remove_test_profile(&path);
    }

    #[test]
    fn insights_red_team_persistence_ssot_shortcuts_and_drill_round_trip() {
        use crate::insights::{AppCategory, VocabTriageCandidate};
        use crate::ui::{InsightsTab, UiAction};
        use eframe::egui::{Event, Key, Modifiers, RawInput};

        let path = test_profile("insights-red-team");
        let mut app = make_test_app(&path);
        let ctx = eframe::egui::Context::default();

        // 1. Background dictionary write (hit + auto-learn suggestion) survives App dictionary mutation.
        let disk_dict_path = path.join("dictionary.json");
        let mut disk_store = crate::dictionary::DictionaryStore::default();
        let bg_id = disk_store
            .add_entry("teh", "the", false, crate::dictionary::DictSource::Manual)
            .unwrap();
        disk_store.record_hits(&[bg_id, bg_id]);
        disk_store.record_suggestion("githb", "GitHub", "Cursor", 1_796_551_200);
        crate::dictionary::save_to(&disk_dict_path, &disk_store).unwrap();
        app.mutate_dictionary_at(Some(&disk_dict_path), |store| {
            store.add_entry("", "GraphQL", false, crate::dictionary::DictSource::Manual)
        })
        .unwrap();
        assert_eq!(app.dictionary.entries.iter().find(|e| e.id == bg_id).unwrap().hits, 2);
        assert!(app.dictionary.entries.iter().any(|e| e.right == "GraphQL"));
        assert_eq!(app.dictionary.suggestions.len(), 1);
        let reloaded = crate::dictionary::load_from(&disk_dict_path).0;
        assert_eq!(reloaded.suggestions.len(), 1);

        // 2. AcceptVocabSuggestion routes into dictionary + settings.vocab and survives VocabTriageAccept/Undo.
        app.handle_actions(&ctx, vec![UiAction::AcceptVocabSuggestion("DictateWord".into())]);
        assert!(app.dictionary.entries.iter().any(|e| e.right == "DictateWord"));
        assert!(app.settings.vocab.contains("DictateWord"));

        let triage_cand = VocabTriageCandidate {
            term: "CUDA".into(),
            wrong: None,
            suggestion_id: None,
            category: Some(AppCategory::CodeAndTerminal),
            frequency: 3,
            first_used: "Dec 6, 2026".into(),
            is_correction: false,
        };
        app.handle_actions(&ctx, vec![UiAction::VocabTriageAccept(triage_cand)]);
        assert!(app.settings.vocab.contains("DictateWord"));
        assert!(app.settings.vocab.contains("CUDA"));
        app.handle_actions(&ctx, vec![UiAction::VocabTriageUndo]);
        assert!(app.settings.vocab.contains("DictateWord"));
        assert!(!app.settings.vocab.contains("CUDA"));

        // 3. InsightsSetWindowDays recomputes insights_report without touching voice_profile_dirty,
        // and Tour / insights_dirty guards block Y/N shortcuts.
        let (now_when, now_unix) = crate::storage::now_stamp();
        let old_unix = now_unix.saturating_sub(15 * 86_400);
        app.history = vec![
            crate::storage::HistoryEntry {
                when: now_when.clone(),
                unix: now_unix,
                raw: "today alpha beta gamma".into(),
                cleaned: "Today alpha beta gamma.".into(),
                seconds: 2.0,
                app_name: "Cursor".into(),
                ..Default::default()
            },
            crate::storage::HistoryEntry {
                when: "2000-01-01 12:00".into(),
                unix: old_unix,
                raw: "older delta epsilon zeta eta".into(),
                cleaned: "Older delta epsilon zeta eta.".into(),
                seconds: 2.0,
                app_name: "Cursor".into(),
                ..Default::default()
            },
        ];
        app.insights_ui.range_days = 30;
        app.insights_dirty = true;
        app.refresh_insights_cache();
        assert_eq!(app.insights_report.active_window_days, Some(30));
        assert_eq!(app.insights_report.total_words, 4);
        assert!(!app.voice_profile_dirty);

        app.handle_actions(&ctx, vec![UiAction::InsightsSetWindowDays(7)]);
        assert!(app.insights_dirty);
        assert!(!app.voice_profile_dirty, "window switch must not mark voice_profile_dirty");
        app.refresh_insights_cache();
        assert_eq!(app.insights_report.active_window_days, Some(7));

        // Guard Y while Tour is active.
        app.page = super::Page::Insights;
        app.insights_ui.tab = InsightsTab::Overview;
        app.insights_report.triage_candidates = vec![VocabTriageCandidate {
            term: "ShouldNotAdd".into(),
            ..Default::default()
        }];
        let _ = app.tour_state.start_guided();
        let _ = ctx.run(
            RawInput {
                events: vec![Event::Key {
                    key: Key::Y,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            |_| {},
        );
        app.shortcuts(&ctx);
        assert!(!app.dictionary.entries.iter().any(|e| e.right == "ShouldNotAdd"));
        app.tour_state.skip();

        // 4. "See uses" query drill shows in has_drill() & clears cleanly; day drill clears stale filter & expands group.
        app.handle_actions(
            &ctx,
            vec![UiAction::InsightsDrillHistory {
                day: None,
                category: None,
                fixes_only: false,
                query: Some("DictateWord".into()),
            }],
        );
        assert!(app.history_ui.has_drill());
        assert_eq!(app.history_ui.filter, "DictateWord");
        app.history_ui.clear_drill();
        assert!(!app.history_ui.has_drill());
        assert!(app.history_ui.filter.is_empty());

        app.history_ui.filter = "stale".into();
        app.history_ui.collapsed_groups.insert("2026-12-05".into());
        app.handle_actions(
            &ctx,
            vec![UiAction::InsightsDrillHistory {
                day: Some("2026-12-05".into()),
                category: None,
                fixes_only: false,
                query: None,
            }],
        );
        assert!(app.history_ui.filter.is_empty());
        assert!(!app.history_ui.collapsed_groups.contains("2026-12-05"));

        remove_test_profile(&path);
    }

    #[test]
    fn recovery_stack_namespacing_esc_hide_and_hotkey_labels() {
        let path = test_profile("recovery-stack-labels");
        let mut app = make_test_app(&path);

        // App & workspace retained IDs never collide, newest-first up to 3 items.
        app.retained.push(("App text one".into(), "Missed paste".into()));
        app.retained.push(("App text two".into(), String::new()));
        app.workspace_retained.push((1, "Workspace text".into(), "Lab recovery".into()));
        let items = app.recovery_stack_items();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].text, "App text two");
        assert_eq!(items[1].text, "App text one");
        assert_eq!(items[2].text, "Workspace text");
        assert_ne!(items[0].id, items[2].id);
        assert_eq!(items[2].id, super::DraftrApp::WORKSPACE_STACK_ID_BIT | 1);
        assert!(matches!(
            app.resolve_recovery_stack_id(items[2].id),
            Some((super::RetainedSource::Workspace(1), ref t)) if t == "Workspace text"
        ));

        // Esc hide clears visible outcome without deleting retained recovery items.
        app.core.shared.lock().unwrap().outcome = Some((
            "Open Draftr to recover text".into(),
            std::time::Instant::now() + std::time::Duration::from_secs(15),
        ));
        app.hide_lantern_reply_without_deleting_retained();
        assert!(app.core.shared.lock().unwrap().outcome.is_none());
        assert_eq!(app.retained.len(), 2);
        assert_eq!(app.workspace_retained.len(), 1);

        // Hotkey labels route through winput::hotkey_label for mouse, controller, and chords.
        assert_eq!(super::format_hotkey_label("mouse_back"), "Mouse Back");
        assert_eq!(super::format_hotkey_label("controller_dpad_up"), "Controller D-Pad Up");
        app.settings.registered_hotkey = Some("ctrl+arrow_right".into());
        assert_eq!(app.hotkey_display_parts(), ("Ctrl + Right Arrow".into(), vec!["Ctrl".into(), "→".into()]));
        app.settings.registered_hotkey = Some("mouse_forward".into());
        assert_eq!(app.hotkey_display_parts(), ("Mouse Forward".into(), vec!["Mouse Forward".into()]));

        remove_test_profile(&path);
    }

    #[test]
    fn reload_external_stores_picks_up_external_snippets_and_clears_undo() {
        use crate::dictionary::{DictSource, DictionaryStore};
        use crate::snippets::SnippetFormat;
        use crate::tour::MilestoneStatus;
        use crate::ui::VocabTriageUndoRecord;

        let path = test_profile("reload-external-stores");
        let mut app = make_test_app(&path);

        // Seed unrelated in-flight UI state + stale undo state.
        app.settings.quiet_mode = true;
        app.insights_ui.vocab_undo = Some(VocabTriageUndoRecord::DismissedTerm("TempTerm".into()));
        app.insights_ui.vocab_session_reviewed = 4;

        // Write external dictionary.json & settings.json with a new snippet, vocab, and checklist completion.
        let mut ext_dict = DictionaryStore {
            migrated_vocab: true,
            ..Default::default()
        };
        ext_dict
            .add_entry("draftrr", "Draftr", false, DictSource::Manual)
            .unwrap();
        crate::dictionary::save_to(&path.join("dictionary.json"), &ext_dict).unwrap();

        let mut ext_settings = Settings::default();
        crate::snippets::add_snippet(
            &mut ext_settings.snippets,
            "my sig",
            "Best, Cam",
            "Email",
            SnippetFormat::RichHtml,
        )
        .unwrap();
        ext_settings.vocab = "Draftr".into();
        ext_settings.checklist_completed.push("dict_or_snippet".into());
        ext_settings.quiet_mode = false;
        let bytes = serde_json::to_vec_pretty(&ext_settings).unwrap();
        crate::storage::atomic_write(&path.join("settings.json"), &bytes).unwrap();

        app.reload_external_stores_in(&path, false);

        assert_eq!(app.dictionary.entries.len(), 1);
        assert_eq!(app.dictionary.entries[0].right, "Draftr");
        assert_eq!(app.settings.snippets.len(), 1);
        assert_eq!(app.settings.snippets[0].trigger, "my sig");
        assert_eq!(app.saved.snippets.len(), 1);
        assert_eq!(app.core.settings.lock().unwrap().snippets.len(), 1);
        assert_eq!(app.settings.vocab, "Draftr");
        assert_eq!(app.saved.vocab, "Draftr");
        assert_eq!(app.core.settings.lock().unwrap().vocab, "Draftr");
        assert!(app
            .settings
            .checklist_completed
            .iter()
            .any(|k| k == "dict_or_snippet"));
        assert!(app
            .saved
            .checklist_completed
            .iter()
            .any(|k| k == "dict_or_snippet"));
        assert!(app
            .core
            .settings
            .lock()
            .unwrap()
            .checklist_completed
            .iter()
            .any(|k| k == "dict_or_snippet"));
        assert_eq!(app.checklist.status("dict_or_snippet"), MilestoneStatus::Done);
        // Unrelated in-flight UI settings stay intact.
        assert!(app.settings.quiet_mode);
        // Undo & session triage counters reset.
        assert!(app.insights_ui.vocab_undo.is_none());
        assert_eq!(app.insights_ui.vocab_session_reviewed, 0);

        // Corrupt settings.json must abort cleanly without wiping loaded stores or disk file.
        std::fs::write(path.join("settings.json"), "{corrupt settings").unwrap();
        let warn_before = app.storage_warnings.len();
        app.reload_external_stores_in(&path, false);
        assert!(app.storage_warnings.len() > warn_before);
        assert_eq!(app.settings.snippets.len(), 1);
        assert_eq!(app.dictionary.entries.len(), 1);
        assert_eq!(
            std::fs::read_to_string(path.join("settings.json")).unwrap(),
            "{corrupt settings"
        );

        let _ = std::fs::remove_file(path.join("dictionary.json"));
        let _ = std::fs::remove_file(path.join("settings.json"));
        remove_test_profile(&path);
    }

    #[test]
    fn startup_checklist_marks_dict_or_snippet_when_store_nonempty() {
        use crate::dictionary::{DictSource, DictionaryStore};
        use crate::snippets::SnippetFormat;
        use crate::tour::MilestoneStatus;

        let path = test_profile("startup-checklist-reconcile");
        let io_lock = std::sync::Mutex::new(());

        // 1. Empty store with migrated_vocab == false persists migrated_vocab = true and keeps dict_or_snippet pending.
        let dict_path_empty = path.join("dict-empty.json");
        let settings_path_empty = path.join("settings-empty.json");
        let mut dict_empty = DictionaryStore::default();
        let mut settings_empty = Settings::default();
        let cl_empty = super::reconcile_startup_stores_at(
            &mut dict_empty,
            &mut settings_empty,
            &io_lock,
            &dict_path_empty,
            &settings_path_empty,
        );
        assert!(dict_empty.migrated_vocab);
        let persisted_empty = crate::dictionary::load_from_strict(&dict_path_empty).unwrap();
        assert!(persisted_empty.migrated_vocab);
        assert_eq!(cl_empty.status("dict_or_snippet"), MilestoneStatus::Pending);

        // 2. Non-empty dictionary or snippets marks dict_or_snippet done and persists settings.json.
        let dict_path = path.join("dictionary.json");
        let settings_path = path.join("settings.json");
        let mut dict = DictionaryStore {
            migrated_vocab: true,
            ..Default::default()
        };
        dict.add_entry("teh", "the", false, DictSource::Manual).unwrap();
        let mut settings = Settings::default();
        let cl_dict = super::reconcile_startup_stores_at(
            &mut dict,
            &mut settings,
            &io_lock,
            &dict_path,
            &settings_path,
        );
        assert_eq!(cl_dict.status("dict_or_snippet"), MilestoneStatus::Done);
        assert!(settings
            .checklist_completed
            .iter()
            .any(|k| k == "dict_or_snippet"));
        let persisted_settings = crate::storage::load_settings_from_strict(&settings_path).unwrap();
        assert!(persisted_settings
            .checklist_completed
            .iter()
            .any(|k| k == "dict_or_snippet"));

        // 3. Non-empty snippets alone also marks dict_or_snippet done.
        let settings_path_snip = path.join("settings-snip.json");
        let mut empty_dict = DictionaryStore {
            migrated_vocab: true,
            ..Default::default()
        };
        let mut snip_settings = Settings::default();
        crate::snippets::add_snippet(
            &mut snip_settings.snippets,
            "standup",
            "Yesterday / Today / Blockers",
            "",
            SnippetFormat::Plain,
        )
        .unwrap();
        let cl_snip = super::reconcile_startup_stores_at(
            &mut empty_dict,
            &mut snip_settings,
            &io_lock,
            &path.join("dict-snip.json"),
            &settings_path_snip,
        );
        assert_eq!(cl_snip.status("dict_or_snippet"), MilestoneStatus::Done);

        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn snippets_used_event_updates_settings_saved_and_insights_dirty() {
        use crate::engine::UiEvent;
        use crate::snippets::SnippetFormat;

        let path = test_profile("snippets-used-event");
        let mut app = make_test_app(&path);
        crate::snippets::add_snippet(
            &mut app.settings.snippets,
            "my sig",
            "Best, Cam",
            "",
            SnippetFormat::Plain,
        )
        .unwrap();
        app.saved = app.settings.clone();
        app.insights_dirty = false;

        app.core.emit(UiEvent::SnippetsUsed(vec!["MY SIG".into()]));
        app.drain_events();

        assert_eq!(app.settings.snippets[0].use_count, 1);
        assert_eq!(app.saved.snippets[0].use_count, 1);
        assert!(app.insights_dirty);

        remove_test_profile(&path);
    }

    #[test]
    fn nav_places_dictionary_in_sidebar_desk_more_compact_more_and_ctrl_k_with_pending_dot() {
        use eframe::egui::{self, vec2, Pos2, Rect};

        fn count_amber_dots(shape: &egui::Shape, amber: egui::Color32) -> usize {
            match shape {
                egui::Shape::Circle(c) if c.fill == amber && c.radius >= 3.0 => 1,
                egui::Shape::Vec(v) => v.iter().map(|s| count_amber_dots(s, amber)).sum(),
                _ => 0,
            }
        }

        assert_eq!(
            super::Page::WORKSPACE_GROUP,
            [
                super::Page::Dictate,
                super::Page::Lab,
                super::Page::Meetings,
                super::Page::Scratchpad,
                super::Page::Tasks,
                super::Page::Insights,
                super::Page::Dictionary,
            ]
        );
        assert_eq!(
            super::Page::DESK_MORE,
            [
                super::Page::Scratchpad,
                super::Page::Tasks,
                super::Page::Dictionary,
                super::Page::Help,
            ]
        );
        assert_eq!(
            super::Page::COMPACT_MORE,
            [
                super::Page::Scratchpad,
                super::Page::Tasks,
                super::Page::Dictionary,
                super::Page::Settings,
                super::Page::Help,
            ]
        );

        let path = test_profile("nav-dict-pending-dot");
        let mut app = make_test_app(&path);
        for dict_only in [false, true] {
            app.settings.dictation_only = dict_only;
            let cmds = app.build_palette_commands();
            assert!(
                cmds.iter().any(|(_, label, c)| {
                    label == "Dictionary & Snippets"
                        && matches!(c, super::PCmd::Go(super::Page::Dictionary))
                }),
                "Missing Dictionary & Snippets command (dict_only={dict_only})"
            );
            assert!(
                cmds.iter().any(|(_, label, c)| {
                    label == "Voice Snippets (Dictionary)"
                        && matches!(
                            c,
                            super::PCmd::GoDictionaryTab(crate::ui::DictionaryTab::Snippets)
                        )
                }),
                "Missing Voice Snippets (Dictionary) command (dict_only={dict_only})"
            );
        }
        app.settings.dictation_only = false;

        let ctx = eframe::egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "brand", "serif", "lantern-transcript"] {
            fonts
                .families
                .insert(egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts);
        app.run_palette_cmd(&ctx, super::PCmd::GoDictionaryTab(crate::ui::DictionaryTab::Snippets));
        assert_eq!(app.page, super::Page::Dictionary);
        assert_eq!(app.dictionary_ui.tab, crate::ui::DictionaryTab::Snippets);

        let p = app.settings.theme.palette();
        app.page = super::Page::Dictate;

        let mut sim_time = 1.0_f64;
        let mut render_dots = |app: &mut super::DraftrApp, layout: crate::theme::LayoutId, size: egui::Vec2, collapsed: bool, desk_more: bool, compact_more: bool| -> usize {
            app.settings.layout = layout;
            app.settings.sidebar_collapsed = collapsed;
            app.desk_more_open = desk_more;
            app.compact_more_open = compact_more;
            let mut last_count = 0;
            for _ in 0..2 {
                sim_time += 1.0;
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                        time: Some(sim_time),
                        ..Default::default()
                    },
                    |ctx| {
                        let _ = app.render_shell(ctx, &p);
                    },
                );
                last_count = out
                    .shapes
                    .iter()
                    .map(|c| count_amber_dots(&c.shape, p.amber))
                    .sum();
            }
            last_count
        };

        // Without suggestions: baseline amber dot counts
        let base_sidebar = render_dots(&mut app, crate::theme::LayoutId::Sidebar, vec2(920.0, 720.0), false, false, false);
        let base_sidebar_col = render_dots(&mut app, crate::theme::LayoutId::Sidebar, vec2(920.0, 720.0), true, false, false);
        let base_desk = render_dots(&mut app, crate::theme::LayoutId::Desk, vec2(920.0, 720.0), false, true, false);
        let base_compact = render_dots(&mut app, crate::theme::LayoutId::Compact, vec2(480.0, 760.0), false, false, true);

        // Add one pending Auto-Learn suggestion
        app.dictionary.record_suggestion("k8s", "Kubernetes", "Slack", 1_700_000_000);
        let with_sidebar = render_dots(&mut app, crate::theme::LayoutId::Sidebar, vec2(920.0, 720.0), false, false, false);
        let with_sidebar_col = render_dots(&mut app, crate::theme::LayoutId::Sidebar, vec2(920.0, 720.0), true, false, false);
        let with_desk = render_dots(&mut app, crate::theme::LayoutId::Desk, vec2(920.0, 720.0), false, true, false);
        let with_compact = render_dots(&mut app, crate::theme::LayoutId::Compact, vec2(480.0, 760.0), false, false, true);

        assert_eq!(with_sidebar, base_sidebar + 1, "Expanded Sidebar must show +1 pending dot");
        assert_eq!(with_sidebar_col, base_sidebar_col + 1, "Collapsed Sidebar must show +1 pending dot");
        assert_eq!(with_desk, base_desk + 2, "Desk More pill + Desk More Dictionary row must show +2 pending dots");
        assert_eq!(with_compact, base_compact + 2, "Compact More tile + Compact More Dictionary row must show +2 pending dots");

        // Verify amber dot meets WCAG >= 3.0 UI contrast on nav and surface across all 18 themes.
        for th in crate::theme::ThemeId::ALL {
            let tp = th.palette();
            assert!(
                crate::theme::contrast_ratio(tp.amber, tp.nav) >= 3.0,
                "{}: amber dot vs nav contrast < 3.0",
                th.label()
            );
            assert!(
                crate::theme::contrast_ratio(tp.amber, tp.surface) >= 3.0,
                "{}: amber dot vs surface contrast < 3.0",
                th.label()
            );
        }

        remove_test_profile(&path);
    }

    #[test]
    fn ctrl_f_and_esc_work_on_dictionary_page() {
        use eframe::egui::{self, vec2, Event, Key, Modifiers, Pos2, Rect};

        let path = test_profile("dict-ctrl-f-esc");
        let mut app = make_test_app(&path);
        let ctx = eframe::egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "brand", "serif", "lantern-transcript"] {
            fonts
                .families
                .insert(egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts);
        let p = app.settings.theme.palette();

        // Ensure search boxes render so egui registers their IDs.
        app.dictionary.add_entry("teh", "the", false, crate::dictionary::DictSource::Manual).unwrap();
        crate::snippets::add_snippet(
            &mut app.settings.snippets,
            "my sig",
            "Best, Alex",
            "",
            crate::snippets::SnippetFormat::Plain,
        )
        .unwrap();

        for dict_only in [false, true] {
            app.settings.dictation_only = dict_only;
            app.page = super::Page::Dictionary;

            // Dictionary tab -> Ctrl+F focuses DICT_SEARCH_ID
            app.dictionary_ui.tab = crate::ui::DictionaryTab::Dictionary;
            ctx.memory_mut(|m| m.surrender_focus(egui::Id::new(crate::ui::DICT_SEARCH_ID)));
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 720.0))),
                    ..Default::default()
                },
                |ctx| {
                    let _ = app.render_shell(ctx, &p);
                },
            );
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 720.0))),
                    events: vec![Event::Key {
                        key: Key::F,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::COMMAND,
                    }],
                    ..Default::default()
                },
                |ctx| {
                    app.shortcuts(ctx);
                    let _ = app.render_shell(ctx, &p);
                },
            );
            assert!(
                ctx.memory(|m| m.has_focus(egui::Id::new(crate::ui::DICT_SEARCH_ID))),
                "Ctrl+F must focus DICT_SEARCH_ID (dict_only={dict_only})"
            );

            // Snippets tab -> Ctrl+F focuses SNIPPET_SEARCH_ID
            app.dictionary_ui.tab = crate::ui::DictionaryTab::Snippets;
            ctx.memory_mut(|m| m.surrender_focus(egui::Id::new(crate::ui::SNIPPET_SEARCH_ID)));
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 720.0))),
                    ..Default::default()
                },
                |ctx| {
                    let _ = app.render_shell(ctx, &p);
                },
            );
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 720.0))),
                    events: vec![Event::Key {
                        key: Key::F,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::COMMAND,
                    }],
                    ..Default::default()
                },
                |ctx| {
                    app.shortcuts(ctx);
                    let _ = app.render_shell(ctx, &p);
                },
            );
            assert!(
                ctx.memory(|m| m.has_focus(egui::Id::new(crate::ui::SNIPPET_SEARCH_ID))),
                "Ctrl+F must focus SNIPPET_SEARCH_ID (dict_only={dict_only})"
            );

            // Esc on Snippets tab closes snippet composer without being swallowed by hidden Dictionary edit state
            app.dictionary_ui.tab = crate::ui::DictionaryTab::Snippets;
            app.dictionary_ui.editing_entry_id = Some(1);
            app.dictionary_ui.edit_wrong_input = "w".into();
            app.dictionary_ui.edit_right_input = "r".into();
            app.dictionary_ui.error = Some("err".into());
            app.dictionary_ui.snippet_composer_open = true;
            app.dictionary_ui.editing_snippet_idx = Some(0);
            app.dictionary_ui.snippet_trigger = "t".into();
            app.dictionary_ui.snippet_expansion = "exp".into();
            let _ = ctx.run(
                egui::RawInput {
                    events: vec![Event::Key {
                        key: Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    }],
                    ..Default::default()
                },
                |ctx| app.shortcuts(ctx),
            );
            assert!(!app.dictionary_ui.snippet_composer_open);
            assert_eq!(app.dictionary_ui.editing_snippet_idx, None);
            assert!(app.dictionary_ui.snippet_trigger.is_empty());
            assert!(app.dictionary_ui.snippet_expansion.is_empty());
            assert_eq!(
                app.dictionary_ui.editing_entry_id,
                Some(1),
                "Snippets Esc must not be swallowed by or clear hidden Dictionary edit state"
            );

            // Esc on Dictionary tab cancels inline dictionary edit
            app.dictionary_ui.tab = crate::ui::DictionaryTab::Dictionary;
            let _ = ctx.run(
                egui::RawInput {
                    events: vec![Event::Key {
                        key: Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    }],
                    ..Default::default()
                },
                |ctx| app.shortcuts(ctx),
            );
            assert_eq!(app.dictionary_ui.editing_entry_id, None);
            assert!(app.dictionary_ui.edit_wrong_input.is_empty());
            assert!(app.dictionary_ui.edit_right_input.is_empty());
            assert!(app.dictionary_ui.error.is_none());
        }

        remove_test_profile(&path);
    }

    #[test]
    fn deeplink_snippets_and_dict_routes_open_dictionary_tabs() {
        let path = test_profile("deeplink-dict-snippets");
        let mut app = make_test_app(&path);

        for dict_only in [false, true] {
            app.settings.dictation_only = dict_only;
            app.handle_deeplink_target(crate::deeplink::DeepLinkTarget::Page("snippets".into()));
            assert_eq!(app.page, super::Page::Dictionary);
            assert_eq!(app.dictionary_ui.tab, crate::ui::DictionaryTab::Snippets);

            app.handle_deeplink_target(crate::deeplink::DeepLinkTarget::Page("dict".into()));
            assert_eq!(app.page, super::Page::Dictionary);
            assert_eq!(app.dictionary_ui.tab, crate::ui::DictionaryTab::Dictionary);

            app.handle_deeplink_target(crate::deeplink::DeepLinkTarget::Settings("snippets".into()));
            assert_eq!(app.page, super::Page::Dictionary);
            assert_eq!(app.dictionary_ui.tab, crate::ui::DictionaryTab::Snippets);

            // Launch CLI `--page snippets` & `--page dict` routing via Page::from_key_with_tabs + apply_launch_navigation.
            let (pg_s, _, tab_s) = super::Page::from_key_with_tabs("snippets").unwrap();
            app.page = pg_s;
            app.apply_launch_navigation(Some(pg_s), tab_s, None);
            assert_eq!(app.page, super::Page::Dictionary);
            assert_eq!(app.dictionary_ui.tab, crate::ui::DictionaryTab::Snippets);

            let (pg_d, _, tab_d) = super::Page::from_key_with_tabs("dict").unwrap();
            app.page = pg_d;
            app.apply_launch_navigation(Some(pg_d), tab_d, None);
            assert_eq!(app.page, super::Page::Dictionary);
            assert_eq!(app.dictionary_ui.tab, crate::ui::DictionaryTab::Dictionary);
        }

        remove_test_profile(&path);
    }

    #[test]
    fn home_vocab_suggestions_exclude_comma_dictionary_entries() {
        let path = test_profile("home-vocab-comma-exclude");
        let mut app = make_test_app(&path);
        app.history = vec![
            crate::storage::HistoryEntry {
                when: "2026-12-01 10:00".into(),
                unix: 1_733_047_200,
                raw: "We met Acme twice and checked Zephyr.".into(),
                cleaned: "We met Acme twice and checked Zephyr.".into(),
                kind: "dictation".into(),
                ..Default::default()
            },
            crate::storage::HistoryEntry {
                when: "2026-12-01 10:05".into(),
                unix: 1_733_047_500,
                raw: "Send updates to Acme and Zephyr.".into(),
                cleaned: "Send updates to Acme and Zephyr.".into(),
                kind: "dictation".into(),
                ..Default::default()
            },
        ];

        // Multi-clause dictionary entry omitted from settings.vocab by to_vocab_csv_clamped.
        app.dictionary
            .add_entry("", "Acme, Inc", false, crate::dictionary::DictSource::Manual)
            .unwrap();
        app.sync_vocab_from_dictionary(false);
        assert!(!app.settings.vocab.contains("Acme"));

        let suggestions = app.vocab_suggestions_cached().to_vec();
        assert!(
            !suggestions.iter().any(|s| s.eq_ignore_ascii_case("Acme")),
            "Comma dictionary entry clause 'Acme' must be excluded from suggestions: {suggestions:?}"
        );
        assert!(
            suggestions.iter().any(|s| s.eq_ignore_ascii_case("Zephyr")),
            "Unlisted proper noun 'Zephyr' should still be suggested: {suggestions:?}"
        );

        remove_test_profile(&path);
    }

    #[test]
    fn reduced_motion_tour_reveal_requests_one_extra_repaint() {
        use eframe::egui::{self, vec2, Pos2, Rect, ViewportId};

        let path = test_profile("reduced-motion-reveal-repaint");
        let mut app = make_test_app(&path);
        app.lantern_animation = false;
        let _ = app.tour_state.start_guided();
        app.page = super::Page::Dictionary;
        app.tour_registry.request_reveal("dictionary.add");

        let ctx = eframe::egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "brand", "serif", "lantern-transcript"] {
            fonts
                .families
                .insert(egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts);
        let p = app.settings.theme.palette();

        // Warm up initial egui layout frames with advancing simulation time before requesting reveal.
        let mut sim_time = 1.0_f64;
        let mut last_warmup_delay = std::time::Duration::ZERO;
        for _ in 0..4 {
            sim_time += 1.0;
            app.tour_registry.begin_frame();
            let out_w = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 720.0))),
                    time: Some(sim_time),
                    ..Default::default()
                },
                |ctx| {
                    let _ = app.render_shell(ctx, &p);
                },
            );
            last_warmup_delay = out_w
                .viewport_output
                .get(&ViewportId::ROOT)
                .map(|v| v.repaint_delay)
                .unwrap_or(std::time::Duration::ZERO);
        }
        assert_ne!(
            last_warmup_delay,
            std::time::Duration::ZERO,
            "Warmup frames must settle before testing reduced-motion reveal"
        );

        // Request reveal now that layout has settled.
        app.tour_registry.request_reveal("dictionary.add");

        // Frame 1: track_rect reveals target -> take_just_revealed schedules 1 immediate repaint.
        sim_time += 1.0;
        app.tour_registry.begin_frame();
        let out1 = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 720.0))),
                time: Some(sim_time),
                ..Default::default()
            },
            |ctx| {
                let _ = app.render_shell(ctx, &p);
            },
        );
        let delay1 = out1
            .viewport_output
            .get(&ViewportId::ROOT)
            .map(|v| v.repaint_delay)
            .unwrap_or(std::time::Duration::MAX);
        assert_eq!(
            delay1,
            std::time::Duration::ZERO,
            "Frame after reduced-motion reveal must request 1 immediate repaint"
        );
        assert!(!app.tour_registry.take_just_revealed());

        // Frame 2 & 3: just_revealed was consumed -> tour settles without a continuous zero-delay repaint loop.
        let mut settled_delay = std::time::Duration::ZERO;
        for _ in 0..2 {
            sim_time += 1.0;
            app.tour_registry.begin_frame();
            let out_next = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 720.0))),
                    time: Some(sim_time),
                    ..Default::default()
                },
                |ctx| {
                    let _ = app.render_shell(ctx, &p);
                },
            );
            settled_delay = out_next
                .viewport_output
                .get(&ViewportId::ROOT)
                .map(|v| v.repaint_delay)
                .unwrap_or(std::time::Duration::MAX);
        }
        assert_ne!(
            settled_delay,
            std::time::Duration::ZERO,
            "Reduced-motion tour reveal must settle without a continuous zero-delay repaint loop"
        );

        remove_test_profile(&path);
    }

    #[test]
    fn dictionary_actions_edit_undo_toggle_enabled_and_accept_error_sync_cleanly() {
        let path = test_profile("dict-actions-undo-sync");
        let mut app = make_test_app(&path);
        let ctx = eframe::egui::Context::default();

        // Add entry -> updates vocab_dismissed & insights_ui.vocab_undo/reviewed
        app.settings.vocab_dismissed = vec!["Kubernetes".into(), "OtherTerm".into()];
        app.insights_ui.vocab_session_reviewed = 3;
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::DictAddEntry {
                wrong: "k8s".into(),
                right: "Kubernetes".into(),
                case_sensitive: false,
            }],
        );
        assert_eq!(app.dictionary.entries.len(), 1);
        let entry_id = app.dictionary.entries[0].id;
        assert!(!app.settings.vocab_dismissed.iter().any(|w| w.eq_ignore_ascii_case("Kubernetes")));
        assert!(app.settings.vocab_dismissed.iter().any(|w| w == "OtherTerm"));
        assert_eq!(app.insights_ui.vocab_session_reviewed, 0);

        // Update entry inline -> clears dict form & updates entry
        app.dictionary_ui.editing_entry_id = Some(entry_id);
        app.dictionary_ui.edit_wrong_input = "k8s".into();
        app.dictionary_ui.edit_right_input = "K8sCluster".into();
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::DictUpdateEntry {
                id: entry_id,
                wrong: "k8s".into(),
                right: "K8sCluster".into(),
                case_sensitive: true,
            }],
        );
        assert_eq!(app.dictionary.entries[0].right, "K8sCluster");
        assert!(app.dictionary.entries[0].case_sensitive);
        assert_eq!(app.dictionary_ui.editing_entry_id, None);
        assert!(app.dictionary_ui.edit_wrong_input.is_empty());

        // Remove entry + Undo restores full metadata
        app.handle_actions(&ctx, vec![crate::ui::UiAction::DictRemoveEntry(entry_id)]);
        assert!(app.dictionary.entries.is_empty());
        assert!(matches!(
            app.dictionary_ui.last_removed,
            Some(crate::ui::DictionaryUndoRecord::RemovedEntry(_))
        ));
        app.handle_actions(&ctx, vec![crate::ui::UiAction::DictionaryUndoDelete]);
        assert_eq!(app.dictionary.entries.len(), 1);
        assert_eq!(app.dictionary.entries[0].id, entry_id);
        assert_eq!(app.dictionary.entries[0].right, "K8sCluster");
        assert!(app.dictionary.entries[0].case_sensitive);
        assert!(app.dictionary_ui.last_removed.is_none());

        // Pending suggestion dismiss + undo + accept error surfacing
        app.dictionary.record_suggestion("wisper", "Whisper", "Slack", 1_700_000_000);
        let sugg_id = app.dictionary.suggestions[0].id;
        app.handle_actions(&ctx, vec![crate::ui::UiAction::DictDismissSuggestion(sugg_id)]);
        assert!(app.dictionary.suggestions.is_empty());
        app.handle_actions(&ctx, vec![crate::ui::UiAction::DictionaryUndoDelete]);
        assert_eq!(app.dictionary.suggestions.len(), 1);

        // Accepting a missing suggestion surfaces error on dictionary_ui.error & toast
        app.handle_actions(&ctx, vec![crate::ui::UiAction::DictAcceptSuggestion(999_999)]);
        assert!(app.dictionary_ui.error.is_some());
        assert!(app.toast.is_some());

        // SetSnippetEnabled toggles enabled ONLY without altering editing_snippet_idx or form fields
        crate::snippets::add_snippet(
            &mut app.settings.snippets,
            "s1",
            "First",
            "",
            crate::snippets::SnippetFormat::Plain,
        )
        .unwrap();
        crate::snippets::add_snippet(
            &mut app.settings.snippets,
            "s2",
            "Second",
            "",
            crate::snippets::SnippetFormat::Plain,
        )
        .unwrap();
        app.dictionary_ui.editing_snippet_idx = Some(1);
        app.dictionary_ui.snippet_trigger = "edited".into();
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::SetSnippetEnabled {
                index: 0,
                enabled: false,
            }],
        );
        assert!(!app.settings.snippets[0].enabled);
        assert_eq!(app.dictionary_ui.editing_snippet_idx, Some(1));
        assert_eq!(app.dictionary_ui.snippet_trigger, "edited");

        // Deleting snippet 0 shifts editing_snippet_idx 1 -> 0 and stores RemovedSnippet; Undo shifts 0 -> 1
        app.handle_actions(&ctx, vec![crate::ui::UiAction::DeleteSnippet(0)]);
        assert_eq!(app.settings.snippets.len(), 1);
        assert_eq!(app.dictionary_ui.editing_snippet_idx, Some(0));
        app.handle_actions(&ctx, vec![crate::ui::UiAction::DictionaryUndoDelete]);
        assert_eq!(app.settings.snippets.len(), 2);
        assert_eq!(app.settings.snippets[0].trigger, "s1");
        assert_eq!(app.dictionary_ui.editing_snippet_idx, Some(1));

        remove_test_profile(&path);
    }

    #[test]
    fn clean_hotkey_modal_checks_conflicts_saves_persists_and_clears() {
        let path = test_profile("clean_hotkey_modal");
        let mut app = make_test_app_on_page(&path, super::Page::Settings);
        app.settings.hotkey = crate::storage::Hotkey::RightCtrl;
        app.settings.command_hotkey = Some(crate::storage::Hotkey::Pause);
        app.saved = app.settings.clone();
        *app.core.settings.lock().unwrap() = app.settings.clone();
        let ctx = eframe::egui::Context::default();

        // Open CleanDictation hotkey picker.
        app.handle_actions(&ctx, vec![crate::ui::UiAction::OpenCleanHotkeyPicker]);
        assert!(app.hotkey_modal.open);
        assert_eq!(
            app.hotkey_modal.target,
            crate::settings_bridge::HotkeySlot::CleanDictation
        );
        assert!(!app.hotkey_modal.can_clear);

        // Capturing primary hotkey (ctrl_r) is blocked and cannot apply.
        app.handle_actions(&ctx, vec![crate::ui::UiAction::HotkeyModalCaptureKey("ctrl_r".into())]);
        assert_eq!(app.hotkey_modal.warning_level, "blocked");
        assert!(app.hotkey_modal.warning_message.contains("Dictate & Paste"));
        app.handle_actions(&ctx, vec![crate::ui::UiAction::HotkeyModalApply("ctrl_r".into())]);
        assert_eq!(app.settings.clean_hotkey, None);
        assert!(app.hotkey_modal.open);

        // Capturing Command Mode hotkey (pause) is blocked.
        app.handle_actions(&ctx, vec![crate::ui::UiAction::HotkeyModalCaptureKey("pause".into())]);
        assert_eq!(app.hotkey_modal.warning_level, "blocked");
        assert!(app.hotkey_modal.warning_message.contains("Command Mode"));

        // Capturing a free combo succeeds and saves clean_hotkey without altering primary or command_hotkey.
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::HotkeyModalCaptureKey("ctrl+shift+f8".into())],
        );
        assert_eq!(app.hotkey_modal.warning_level, "clear");
        app.handle_actions(
            &ctx,
            vec![crate::ui::UiAction::HotkeyModalApply("ctrl+shift+f8".into())],
        );
        assert!(!app.hotkey_modal.open);
        assert_eq!(app.settings.clean_hotkey.as_deref(), Some("ctrl+shift+f8"));
        assert_eq!(app.settings.hotkey, crate::storage::Hotkey::RightCtrl);
        assert_eq!(app.settings.command_hotkey, Some(crate::storage::Hotkey::Pause));
        assert_eq!(
            app.core.settings.lock().unwrap().clean_hotkey.as_deref(),
            Some("ctrl+shift+f8")
        );

        // Re-opening shows can_clear=true and HotkeyModalClear clears clean_hotkey.
        app.handle_actions(&ctx, vec![crate::ui::UiAction::OpenCleanHotkeyPicker]);
        assert!(app.hotkey_modal.can_clear);
        app.handle_actions(&ctx, vec![crate::ui::UiAction::HotkeyModalClear]);
        assert!(!app.hotkey_modal.open);
        assert_eq!(app.settings.clean_hotkey, None);
        assert_eq!(app.core.settings.lock().unwrap().clean_hotkey, None);

        remove_test_profile(&path);
    }

    #[test]
    fn local_models_refresh_coalesces_auto_triggers_on_open_rejects_non_loopback_and_uses_tags_get_only() {
        let path = test_profile("models_refresh");
        let mut app = make_test_app_on_page(&path, super::Page::Settings);
        app.settings.local_ai_model_id = "qwen3-4b".into();
        app.settings.local_model = "missing-model:latest".into();
        app.settings.ollama_url = "https://evil.example.com:11434".into();
        app.settings_ui.section = crate::ui::SettingsSection::General;
        let ctx = eframe::egui::Context::default();

        // Non-loopback URL is rejected without network access and falls back to available=false.
        let non_loopback = super::probe_local_models("https://evil.example.com:11434");
        assert!(!non_loopback.ollama_available);
        let wrong_port = super::probe_local_models("http://127.0.0.1:11435");
        assert!(!wrong_port.ollama_available);

        // Auto-refresh triggers once when Voice & AI opens, coalesces duplicate calls, and once when Modal 2 opens.
        let mut trigger_count = 0usize;
        app.sync_voice_ai_auto_refresh_with(|app| {
            trigger_count += 1;
            app.models_refreshing = true;
        });
        assert_eq!(trigger_count, 0, "General section must not auto-refresh");

        app.settings_ui.section = crate::ui::SettingsSection::VoiceAi;
        app.sync_voice_ai_auto_refresh_with(|app| {
            trigger_count += 1;
            app.models_refreshing = true;
        });
        assert_eq!(trigger_count, 1, "Opening Voice & AI must auto-refresh once");
        app.sync_voice_ai_auto_refresh_with(|app| {
            trigger_count += 1;
            app.models_refreshing = true;
        });
        assert_eq!(trigger_count, 1, "Staying on Voice & AI must not re-trigger auto-refresh");

        // Complete refresh, then open Modal 2 -> auto-refreshes once more.
        app.models_refreshing = false;
        app.settings_ui.voice_modal = 2;
        app.sync_voice_ai_auto_refresh_with(|app| {
            trigger_count += 1;
            app.models_refreshing = true;
        });
        assert_eq!(trigger_count, 2, "Opening Modal 2 must auto-refresh once");

        // Coalescing: calling refresh_local_models_async while models_refresh_rx is Some does not replace the channel.
        let (tx, rx) = std::sync::mpsc::channel();
        app.models_refresh_rx = Some(rx);
        app.models_refreshing = true;
        app.refresh_local_models_async();
        assert!(app.models_refreshing);

        // Models appearing then disappearing via channel never mutates saved selections.
        let mut set1 = std::collections::HashSet::new();
        set1.insert("qwen2.5-1.5b".to_owned());
        tx.send(super::LocalModelsRefreshResult {
            runtime_installed: true,
            installed_builtin_ids: set1,
            ollama_models: vec!["qwen3.5:2b".into(), "qwen3.5:4b".into()],
            ollama_available: true,
        })
        .unwrap();
        assert!(app.poll_local_models_refresh(&ctx));
        assert!(!app.models_refreshing);
        assert!(app.ollama_available);
        assert_eq!(app.models, vec!["qwen3.5:2b", "qwen3.5:4b"]);
        assert!(app.installed_local_llm_ids.contains("qwen2.5-1.5b"));
        assert_eq!(app.settings.local_ai_model_id, "qwen3-4b");
        assert_eq!(app.settings.local_model, "missing-model:latest");

        let (tx2, rx2) = std::sync::mpsc::channel();
        app.models_refresh_rx = Some(rx2);
        app.models_refreshing = true;
        tx2.send(super::LocalModelsRefreshResult {
            runtime_installed: false,
            installed_builtin_ids: std::collections::HashSet::new(),
            ollama_models: Vec::new(),
            ollama_available: true,
        })
        .unwrap();
        assert!(app.poll_local_models_refresh(&ctx));
        assert!(app.models.is_empty());
        assert!(app.installed_local_llm_ids.is_empty());
        assert!(app.ollama_available);
        assert_eq!(app.settings.local_ai_model_id, "qwen3-4b");
        assert_eq!(app.settings.local_model, "missing-model:latest");

        // Wire-protocol check when 127.0.0.1:11434 is free: verify refresh ONLY sends GET /api/tags.
        if let Ok(listener) = std::net::TcpListener::bind("127.0.0.1:11434") {
            use std::io::{Read, Write};
            let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
            let reqs_clone = std::sync::Arc::clone(&requests);
            let server = std::thread::spawn(move || {
                for body in [
                    r#"{"models":[{"name":"qwen3.5:2b"}]}"#,
                    r#"{"models":[]}"#,
                ] {
                    if let Ok((mut stream, _)) = listener.accept() {
                        let mut buf = [0u8; 1024];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        let line = String::from_utf8_lossy(&buf[..n])
                            .lines()
                            .next()
                            .unwrap_or("")
                            .to_owned();
                        reqs_clone.lock().unwrap().push(line);
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = stream.write_all(resp.as_bytes());
                    }
                }
            });
            let r1 = super::probe_local_models("http://127.0.0.1:11434");
            assert!(r1.ollama_available);
            assert_eq!(r1.ollama_models, vec!["qwen3.5:2b"]);
            let r2 = super::probe_local_models("http://127.0.0.1:11434");
            assert!(r2.ollama_available);
            assert!(r2.ollama_models.is_empty());
            let _ = server.join();
            let recorded = requests.lock().unwrap();
            assert_eq!(recorded.len(), 2);
            for req in recorded.iter() {
                assert!(
                    req.starts_with("GET /api/tags "),
                    "Refresh must ONLY send GET /api/tags, got: {req}"
                );
            }
        }

        remove_test_profile(&path);
    }
}
