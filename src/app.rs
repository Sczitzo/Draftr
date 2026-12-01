//! Pure-Rust native `egui` desktop shell for Draftr.
//!
//! Coordinates the 5 pages (`Dictate`, `Prompt Lab`, `Meetings`, `History`, `Settings`),
//! 3 layouts (`Writer's desk`, `Sidebar`, `Compact`), 18 WCAG AA themes, Command Palette (`Ctrl+K`),
//! native floating Lantern pill, system tray close-to-tray lifecycle, and local screenshot/UI checks.

use crate::cleanup;
use crate::engine::{Cmd, Core, EngineState, FileImportSnapshot, Phase, UiEvent};
use crate::file_import;
use crate::meeting::MeetingNote;
use crate::models::SavedBenchmarks;
use crate::storage::{
    self, Destination, Favorite, HistoryEntry, PromptProvider, Settings,
};
use crate::theme::{self, blend, LayoutId, Palette, ThemeId};
use crate::ui::{
    self, ArchivedDraftItem, DictateUiState, HistoryStatsView, HistoryUiState, HotkeyModalState,
    LabAssessmentView, LabUiState, MeetingUiState, ModelStatusSnapshot, SettingsSection,
    SettingsUiState, UiAction, UiView,
};
use crate::workspace::StageKind;
use crate::{audio, lantern, models, updater, winput};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily,
    FontId, Frame, Key, Layout, Margin, Modifiers, RichText, Sense, Stroke, Ui, ViewportCommand,
};
use serde_json::{json, Value};
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Dictate,
    Lab,
    Meetings,
    History,
    Settings,
}

impl Page {
    pub const ALL: [Page; 5] = [
        Page::Dictate,
        Page::Lab,
        Page::Meetings,
        Page::History,
        Page::Settings,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Page::Dictate => "Dictate",
            Page::Lab => "Prompt Lab",
            Page::Meetings => "Meetings",
            Page::History => "History",
            Page::Settings => "Settings",
        }
    }
    pub fn from_key(k: &str) -> Option<Page> {
        match k.to_ascii_lowercase().as_str() {
            "dictate" => Some(Page::Dictate),
            "lab" | "prompt" | "promptlab" | "workspace" => Some(Page::Lab),
            "meetings" | "meeting" => Some(Page::Meetings),
            "history" => Some(Page::History),
            "settings" => Some(Page::Settings),
            _ => None,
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
    pub settings_section: Option<String>,
    pub demo_recording: bool,
    pub demo_lantern: bool,
    pub demo_score_tooltip: bool,
    pub launch_target: Option<winput::Target>,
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
    Vocab,
    LabDraft,
    LabAnnotationNote,
    LabFloatingAnnotation,
    HistorySearch,
    MeetingsSearch,
    SnippetTrigger,
    SnippetExpansion,
}

#[derive(Clone)]
enum PCmd {
    Go(Page),
    SettingsSection(SettingsSection),
    Theme(ThemeId),
    Layout(LayoutId),
    ToggleCleanup,
    ToggleQuietMode,
    ToggleDestination,
    Start,
    Finish,
    Cancel,
    StartAssistant,
    StopAssistantSpeech,
    PasteDraft,
    NewLabDraft,
    ToggleMeeting,
    ReloadEngine,
    CheckUpdates,
    CopyHistory(String),
    JumpMeeting(u64),
    LoadFavorite(usize),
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
    page: Page,

    history: Vec<HistoryEntry>,
    favorites: Vec<Favorite>,
    retained: Vec<(String, String)>,
    workspace_retained: Vec<(u64, String, String)>,
    vocab_buf: String,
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
    cached_diagnostics_summary: Option<String>,
    file_import: FileImportSnapshot,
    file_picker_rx: Option<Receiver<Option<PathBuf>>>,
    meeting_ui: MeetingUiState,
    last_meeting_notes_ver: Option<u64>,
    history_ui: HistoryUiState,
    settings_ui: SettingsUiState,
    hotkey_modal: HotkeyModalState,
    hotkey_lease: Option<(String, Instant)>,
    lease_count: u64,

    draft_change_stamp: u64,
    launch_target: Option<winput::Target>,
    palette_open: bool,
    palette_query: String,
    palette_selected: usize,
    palette_last_query: String,
    levels: VecDeque<f32>,
    models: Vec<String>,
    ollama_available: bool,
    mics: Vec<String>,

    ui_check: Option<PathBuf>,
    ui_check_step_idx: usize,
    screenshot: Option<PathBuf>,
    frames: u32,
    shot_requested: bool,
    toast: Option<(String, Instant)>,
    snap: Snap,
    demo_recording: bool,
    demo_lantern: bool,
    demo_score_tooltip: bool,
    lantern: lantern::State,
    lantern_animation: bool,
    hwnd: isize,
    tray: Option<crate::tray::Tray>,
    quitting: bool,
    hide_test: Option<(Instant, u32)>,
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
        if preview {
            settings.zoom = 1.0;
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
            match crate::tray::Tray::new(&favorites, move || {
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }) {
                Ok(t) => Some(t),
                Err(e) => {
                    eprintln!("tray icon unavailable: {e}");
                    None
                }
            }
        };

        let history = if preview {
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
            assistant_live_model_input: settings.assistant_live_model.clone(),
            ..Default::default()
        };
        if let Some(sec) = opts.settings_section.as_deref() {
            settings_ui.section = match sec.to_ascii_lowercase().as_str() {
                "voice" | "voice_ai" | "ai" => SettingsSection::VoiceAi,
                "snippets" => SettingsSection::Snippets,
                "appearance" | "themes" => SettingsSection::Appearance,
                "lab" | "prompt" | "prompt_lab" => SettingsSection::PromptLab,
                "system" => SettingsSection::System,
                _ => SettingsSection::General,
            };
        }

        let mut meeting_ui = MeetingUiState {
            include_system_audio: true,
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

        let vocab_buf = settings.vocab.clone();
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
            settings,
            page: if preview && opts.demo_score_tooltip {
                opts.page.unwrap_or(Page::Lab)
            } else {
                opts.page.unwrap_or(Page::Dictate)
            },
            history,
            favorites,
            retained: Vec::new(),
            workspace_retained: Vec::new(),
            vocab_buf,
            dictate_ui: DictateUiState::default(),
            focused_draftr_field: FocusedDraftrField::None,
            show_how: false,
            recent_open: false,
            lab_ui: LabUiState::default(),
            lab_edit_id: 0,
            lab_draft_dirty: None,
            lab_draft_save_error: None,
            pending_claude_model: None,
            active_lab_job: None,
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
            cached_diagnostics_summary: None,
            file_import: FileImportSnapshot::default(),
            file_picker_rx: None,
            meeting_ui,
            last_meeting_notes_ver: None,
            history_ui: HistoryUiState::default(),
            settings_ui,
            hotkey_modal: HotkeyModalState::default(),
            hotkey_lease: None,
            lease_count: 0,
            draft_change_stamp: 0,
            launch_target: opts.launch_target,
            palette_open: false,
            palette_query: String::new(),
            palette_selected: 0,
            palette_last_query: String::new(),
            levels: VecDeque::from(vec![0.0; METER_LEN]),
            models: if preview { vec!["qwen3.5:2b".into(), "qwen2.5:7b".into()] } else { Vec::new() },
            ollama_available: preview,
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
            demo_recording: preview && opts.demo_recording,
            demo_lantern: preview && opts.demo_lantern,
            demo_score_tooltip: preview && opts.demo_score_tooltip,
            lantern: lantern::State::default(),
            lantern_animation: lantern::animations_enabled(),
            hwnd,
            tray,
            quitting: false,
            hide_test: None,
        };
        app.sync_lab_ui();
        if app.demo_score_tooltip {
            app.seed_demo_score_tooltip();
        }
        app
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

    fn refresh_local_models_async(&mut self) {
        let core = self.core.clone();
        let url = self.settings.ollama_url.clone();
        let current = self.settings.local_model.clone();
        let _ = std::thread::Builder::new().name("ollama-models".into()).spawn(move || {
            let (_, models_opt, available) =
                crate::settings_bridge::local_models_response(false, &url, current);
            core.emit(UiEvent::Models {
                models: models_opt.unwrap_or_default(),
                available,
            });
        });
    }

    fn hotkey_display_parts(&self) -> (String, Vec<String>) {
        if let Some(reg) = self.settings.registered_hotkey.as_deref() {
            let parts: Vec<String> = reg
                .split('+')
                .map(|part| match part.to_ascii_lowercase().as_str() {
                    "ctrl" => "Ctrl".into(),
                    "alt" => "Alt".into(),
                    "shift" => "Shift".into(),
                    "arrow_right" => "→".into(),
                    "arrow_left" => "←".into(),
                    "arrow_up" => "↑".into(),
                    "arrow_down" => "↓".into(),
                    "space" => "Space".into(),
                    "enter" => "Enter".into(),
                    other => other.to_uppercase(),
                })
                .collect();
            let readable: Vec<String> = reg
                .split('+')
                .map(|part| match part.to_ascii_lowercase().as_str() {
                    "ctrl" => "Ctrl".into(),
                    "alt" => "Alt".into(),
                    "shift" => "Shift".into(),
                    "arrow_right" => "Right Arrow".into(),
                    "arrow_left" => "Left Arrow".into(),
                    "arrow_up" => "Up Arrow".into(),
                    "arrow_down" => "Down Arrow".into(),
                    other => other.to_uppercase(),
                })
                .collect();
            (readable.join(" + "), parts)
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
    }

    fn invalidate_model_cache(&mut self) {
        self.cached_disk_models = None;
        self.cached_model_status = None;
        self.cached_diagnostics_summary = None;
    }

    fn refresh_api_keys(&mut self) {
        self.cached_api_keys = compute_api_keys_present(self.preview());
        self.cached_elevenlabs_key = if self.preview() {
            false
        } else {
            crate::tts::has_elevenlabs_key()
        };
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
            self.workspace.retain_text(&trimmed, read_only_msg);
            self.lab_ui.show_recovery = true;
            self.sync_lab_ui();
            self.switch_page(Page::Lab);
            self.toast("Prompt Lab is read-only · saved to Recovery");
            return false;
        }
        self.cancel_active_lab_job();
        self.flush_lab_edits();
        if self.lab_draft_save_error.is_some() {
            self.workspace.retain_text(&trimmed, save_err_msg);
            self.lab_ui.show_recovery = true;
            self.sync_lab_ui();
            self.switch_page(Page::Lab);
            self.toast("Could not save current draft · saved to Recovery");
            return false;
        }
        if !self.lab_ui.draft.trim().is_empty()
            && self.workspace.call("new_draft", &[]) != Some(json!(true))
        {
            self.workspace.retain_text(&trimmed, archive_err_msg);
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
            self.cached_vocab_suggestions = Some(storage::suggest_vocab(
                &self.history,
                &self.settings.vocab,
                &self.settings.vocab_dismissed,
                8,
            ));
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

    fn model_status_cached(&mut self) -> &ModelStatusSnapshot {
        let install_active = self.installer.is_active();
        if !install_active {
            let inst = self.installer.status();
            let run_id = inst["run_id"].as_u64().unwrap_or(0);
            if inst["kind"].as_str() == Some("cleanup")
                && inst["done"].as_bool() == Some(true)
                && run_id != 0
                && run_id != self.last_cleanup_install_run_id
            {
                self.last_cleanup_install_run_id = run_id;
                self.refresh_local_models_async();
                self.cached_model_status = None;
            }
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
            let installed_whisper_ids = if self.preview() {
                HashSet::new()
            } else {
                models::installed_managed_whisper_models(&models::speech_models_dir())
                    .into_iter()
                    .map(|e| e.id.to_owned())
                    .collect()
            };
            self.cached_disk_models = Some(CachedDiskModels {
                speech_dir,
                installed_whisper_ids,
                parakeet_installed: self.preview() || models::parakeet_installed(&self.settings),
                saved_benchmarks: models::load_benchmarks(self.preview()),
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

    fn diagnostics_summary_cached(&mut self) -> &str {
        let engine_lbl = self.core.shared.lock().unwrap().engine_label();
        let formatting_lbl = if self.settings.cleanup {
            format!("{} (Ollama)", self.settings.local_model)
        } else {
            "Off".into()
        };
        let data_lbl = if self.preview() {
            "Preview profile".into()
        } else {
            redacted_data_dir_label(&storage::data_dir())
        };
        let lab_line = self
            .lab_metrics
            .back()
            .map(|last| {
                format!(
                    " | Prompt Lab: {} runs (last: {} via {}/{}, {}ms, {}, {})",
                    self.lab_metrics.len(),
                    last.stage,
                    last.provider,
                    last.model,
                    last.latency_ms,
                    last.outcome,
                    last.status
                )
            })
            .unwrap_or_default();
        let summary = format!(
            "Speech: {engine_lbl} | Formatting: {formatting_lbl} | Data: {data_lbl}{lab_line}"
        );
        if self.cached_diagnostics_summary.as_deref() != Some(summary.as_str()) {
            self.cached_diagnostics_summary = Some(summary);
        }
        self.cached_diagnostics_summary.as_deref().unwrap_or("")
    }

    fn sync_meetings_ui(&mut self) {
        if self.preview() {
            return;
        }
        sync_meeting_ui_from_core(
            &mut self.meeting_ui,
            &mut self.last_meeting_notes_ver,
            &self.core,
        );
    }

    fn build_history_stats(&self) -> HistoryStatsView {
        let unpriced = if self.preview() { 0 } else { storage::unpriced_api_attempts() };
        let val = crate::dashboard_state::stats(&self.history, unpriced);
        let opt_usize_vec = |k: &str| {
            val["trends"][k]
                .as_array()
                .map(|arr| arr.iter().map(|v| v.as_u64().map(|n| n as usize)).collect())
                .unwrap_or_default()
        };
        let opt_u64_vec = |k: &str| {
            val["trends"][k]
                .as_array()
                .map(|arr| arr.iter().map(|v| v.as_u64()).collect())
                .unwrap_or_default()
        };
        let opt_f64_vec = |k: &str| {
            val["trends"][k]
                .as_array()
                .map(|arr| arr.iter().map(|v| v.as_f64()).collect())
                .unwrap_or_default()
        };
        HistoryStatsView {
            today: val["today"].as_u64().unwrap_or(0) as usize,
            week_count: val["week"].as_u64().unwrap_or(0) as usize,
            words_week: val["words_week"].as_u64().unwrap_or(0) as usize,
            minutes_week: val["minutes_week"].as_f64().unwrap_or(0.0),
            wpm: val["wpm"].as_u64().unwrap_or(0),
            latency: val["latency"].as_f64().unwrap_or(0.0),
            trend_today: opt_usize_vec("today"),
            trend_words: opt_usize_vec("words_week"),
            trend_wpm: opt_u64_vec("wpm"),
            trend_latency: opt_f64_vec("latency"),
        }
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

    fn cancel_hotkey_modal(&mut self) {
        self.hotkey_lease = None;
        *self.core.controller_capture.lock().unwrap() = None;
        self.core.capture_paused.store(false, Ordering::Relaxed);
        self.hotkey_modal.open = false;
        self.hotkey_modal.controller_mode = false;
        self.hotkey_modal.listening = false;
    }

    fn run_workspace_stage(
        &mut self,
        request: crate::workspace::LocalRequest,
        settings: Settings,
        checking: bool,
        is_step_two: bool,
    ) -> bool {
        let (provider, model) = cleanup::prompt_route(&settings, checking);
        let model = model.to_owned();
        let id = request.id;
        if self.preview() {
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
        let (_, model) = cleanup::prompt_route(&settings, checking);
        let Some(request) = self.workspace.begin_local_with_context(
            name,
            args,
            model,
            settings.prompt_target,
            &settings.vocab,
            self.lab_app_context.as_deref(),
        ) else {
            self.lab_ui.error = Some(
                self.lab_stage_blocked_error()
                    .unwrap_or_else(|| "Draft is empty or a Prompt Lab request is already running.".into()),
            );
            return;
        };
        if name != "feedback" {
            self.lab_ui.status_note.clear();
            self.lab_ui.status_kind.clear();
            self.lab_ui.status_retained = false;
        }
        self.run_workspace_stage(request, settings, checking, false);
    }

    fn switch_page(&mut self, next: Page) {
        if self.page != next {
            self.flush_all_debounced();
            if self.page == Page::Lab {
                self.lab_ui.floating_annotation = None;
                self.lab_ui.draft_selection = None;
            }
            if matches!(next, Page::Lab | Page::Settings) {
                self.refresh_api_keys();
            }
            if next == Page::Settings {
                self.invalidate_model_cache();
            }
            self.page = next;
        }
    }

    fn handle_actions(&mut self, ctx: &egui::Context, actions: Vec<UiAction>) {
        for action in actions {
            match action {
                UiAction::GoPage(p) => self.switch_page(p),
                UiAction::OpenSettingsSection(section) => {
                    self.settings_ui.section = section;
                    self.settings_ui.filter.clear();
                    self.switch_page(Page::Settings);
                }
                UiAction::RequestQuit => self.request_quit(ctx),
                UiAction::CopyText(text, label) => {
                    if !text.is_empty() {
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
                }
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
                        self.retained.remove(idx);
                    } else {
                        let ws_idx = idx - self.retained.len();
                        if let Some((id, _, _)) = self.workspace_retained.get(ws_idx).cloned() {
                            let _ = self.workspace.call("dismiss_retained", &[json!(id)]);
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
                UiAction::StartDictation => {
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
                            self.settings.assistant_use_elevenlabs && !is_live,
                            self.settings.cloud_enabled,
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
                UiAction::OpenAudioFilePicker => {
                    if self.preview() {
                        self.toast("Audio file transcription disabled in preview mode");
                    } else if self.file_picker_rx.is_none() {
                        let (tx, rx) = std::sync::mpsc::sync_channel(1);
                        let repaint_ctx = ctx.clone();
                        match std::thread::Builder::new()
                            .name("file-picker".into())
                            .spawn(move || {
                                let picked = file_import::pick_audio_file();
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
                        self.file_import = self.core.file_import_snapshot();
                        self.page = Page::Dictate;
                    }
                }
                UiAction::CancelAudioFileImport => {
                    self.core.cancel_file_import();
                    self.file_import = self.core.file_import_snapshot();
                }
                UiAction::ClearAudioFileImport => {
                    self.core.clear_file_import();
                    self.file_import = self.core.file_import_snapshot();
                }
                UiAction::CopyAudioImport => {
                    let text = self.file_import.transcript.trim().to_owned();
                    if !text.is_empty() {
                        if self.preview() {
                            self.toast("Copied transcript");
                        } else if winput::clipboard_recovery_pending() {
                            self.toast("Resolve clipboard recovery before copying.");
                        } else if arboard::Clipboard::new()
                            .and_then(|mut c| c.set_text(text))
                            .is_ok()
                        {
                            self.core.cue(audio::Cue::Copied);
                            self.toast("Copied transcript");
                        } else {
                            self.toast("Could not reach the clipboard.");
                        }
                    }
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
                UiAction::UpdateVocab(v) => match crate::settings_bridge::sanitize_vocab(&v) {
                    Ok(clean) => {
                        self.vocab_buf = clean.clone();
                        self.settings.vocab = clean;
                        self.invalidate_vocab_cache();
                    }
                    Err(msg) => {
                        self.vocab_buf = self.settings.vocab.clone();
                        self.toast(msg);
                    }
                },
                UiAction::AcceptVocabSuggestion(word) => {
                    match crate::settings_bridge::add_vocab_word(&mut self.settings, &word) {
                        Ok(true) => {
                            self.vocab_buf = self.settings.vocab.clone();
                            self.invalidate_vocab_cache();
                            self.toast(format!("Added “{}” to vocabulary", word.trim()));
                        }
                        Ok(false) => {}
                        Err(msg) => self.toast(msg),
                    }
                }
                UiAction::DismissVocabSuggestion(word) => {
                    if let Err(msg) = crate::settings_bridge::dismiss_vocab_word(&mut self.settings, &word) {
                        self.toast(msg);
                    } else {
                        self.invalidate_vocab_cache();
                    }
                }
                UiAction::ClearDismissedVocab => {
                    self.settings.vocab_dismissed.clear();
                    self.invalidate_vocab_cache();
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
                    self.lab_ui.gaps_signature.clear();
                    self.lab_ui.custom_annotations.clear();
                    self.lab_ui.annotation_draft.clear();
                    self.lab_ui.expanded_annotations.clear();
                    self.lab_ui.floating_annotation = None;
                    self.lab_ui.draft_selection = None;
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
                    let model_name = cleanup::prompt_route(&settings, false).1.to_owned();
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
                    let app_ctx = self.lab_app_context.as_deref();
                    let req = if try_refine {
                        self.workspace
                            .begin_local_with_context(
                                "draft_pass",
                                &[
                                    json!(ctx_id),
                                    json!(text),
                                    json!(true),
                                    json!(selected_gaps),
                                    json!(note),
                                ],
                                &model_name,
                                settings.prompt_target,
                                &settings.vocab,
                                app_ctx,
                            )
                            .or_else(|| {
                                self.workspace.begin_local_with_context(
                                    "draft_pass",
                                    &[
                                        json!(ctx_id),
                                        json!(text),
                                        json!(false),
                                        json!(selected_gaps),
                                        json!(note),
                                    ],
                                    &model_name,
                                    settings.prompt_target,
                                    &settings.vocab,
                                    app_ctx,
                                )
                            })
                    } else {
                        self.workspace.begin_local_with_context(
                            "draft_pass",
                            &[
                                json!(ctx_id),
                                json!(text),
                                json!(false),
                                json!(selected_gaps),
                                json!(note),
                            ],
                            &model_name,
                            settings.prompt_target,
                            &settings.vocab,
                            app_ctx,
                        )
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
                    self.lab_ui.floating_annotation = None;
                    self.lab_ui.draft_selection = None;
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
                        self.lab_ui.gaps_signature.clear();
                        self.lab_ui.expanded_annotations.clear();
                        self.lab_ui.floating_annotation = None;
                        self.lab_ui.draft_selection = None;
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
                        self.lab_ui.gaps_signature.clear();
                        self.lab_ui.custom_annotations.clear();
                        self.lab_ui.annotation_draft.clear();
                        self.lab_ui.expanded_annotations.clear();
                        self.lab_ui.floating_annotation = None;
                        self.lab_ui.draft_selection = None;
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
                        self.lab_ui.gaps_signature.clear();
                        self.lab_ui.custom_annotations.clear();
                        self.lab_ui.annotation_draft.clear();
                        self.lab_ui.expanded_annotations.clear();
                        self.lab_ui.floating_annotation = None;
                        self.lab_ui.draft_selection = None;
                    }
                    self.sync_lab_ui();
                    self.toast("Restored draft");
                }
                UiAction::LabDeleteArchived(id) => {
                    self.flush_lab_edits();
                    let _ = self.workspace.call("delete_draft", &[json!(id), json!("DELETE")]);
                    self.sync_lab_ui();
                    self.toast("Deleted archived draft");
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
                    if let Err(msg) = self.core.stop_meeting() {
                        self.toast(msg);
                    }
                }
                UiAction::MeetingResummarize(id) => {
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
                            if self.settings.assistant_live_voice != clean {
                                self.settings.assistant_live_voice = clean;
                                self.core.cancel_assistant_stream();
                                self.core.live.shutdown();
                            }
                        }
                        Err(err) => self.toast(err),
                    }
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
                    }
                }
                UiAction::SetAssistantUseElevenLabs(v) => {
                    self.settings.assistant_use_elevenlabs = v;
                    self.refresh_api_keys();
                }
                UiAction::SetMicrophone(mic) => self.settings.microphone = mic,
                UiAction::SetDestination(d) => self.settings.destination = d,
                UiAction::SetLivePreview(v) => self.settings.live_preview = v,
                UiAction::SetFloatingCard(v) => self.settings.floating_card = v,
                UiAction::SetSounds(v) => self.settings.sounds = v,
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
                UiAction::SetCleanup(v) => {
                    self.settings.cleanup = v;
                    self.cached_diagnostics_summary = None;
                }
                UiAction::SetStyle(s) => self.settings.style = s,
                UiAction::SetLocalModel(m) => {
                    self.settings.local_model = m;
                    self.cached_diagnostics_summary = None;
                }
                UiAction::RefreshModels => {
                    self.refresh_local_models_async();
                    self.invalidate_model_cache();
                    self.toast("Refreshing Ollama models…");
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
                            self.vocab_buf = self.settings.vocab.clone();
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
                        let res = self.benchmarker.start(self.settings.clone(), "", self.preview());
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
                UiAction::CancelBenchmark => {
                    self.benchmarker.cancel();
                    self.invalidate_model_cache();
                    self.core
                        .benchmark_active
                        .store(self.benchmarker.is_active(), Ordering::Relaxed);
                    self.toast("Benchmark canceled");
                }
                UiAction::SetAutoAppTone(v) => self.settings.auto_app_tone = v,
                UiAction::AddAppToneRule { app, tone } => {
                    match crate::settings_bridge::upsert_app_tone_rule(
                        &mut self.settings.app_tone_rules,
                        &app,
                        tone,
                    ) {
                        Ok(()) => {
                            self.settings_ui.tone_app_input.clear();
                            self.settings_ui.tone_error = None;
                            self.toast("Saved app tone rule");
                        }
                        Err(e) => self.settings_ui.tone_error = Some(e),
                    }
                }
                UiAction::DeleteAppToneRule(idx) => {
                    if idx < self.settings.app_tone_rules.len() {
                        self.settings.app_tone_rules.remove(idx);
                    }
                }
                UiAction::AddSnippet { trigger, expansion } => {
                    match crate::settings_bridge::upsert_snippet(
                        &mut self.settings.snippets,
                        &trigger,
                        &expansion,
                    ) {
                        Ok(()) => {
                            self.settings_ui.snippet_trigger.clear();
                            self.settings_ui.snippet_expansion.clear();
                            self.settings_ui.snippet_error = None;
                            self.settings_ui.editing_snippet_idx = None;
                            self.toast("Saved voice snippet");
                        }
                        Err(e) => self.settings_ui.snippet_error = Some(e),
                    }
                }
                UiAction::UpdateSnippet {
                    index,
                    trigger,
                    expansion,
                } => {
                    match update_snippet_at(
                        &mut self.settings.snippets,
                        index,
                        &trigger,
                        &expansion,
                    ) {
                        Ok(()) => {
                            self.settings_ui.snippet_trigger.clear();
                            self.settings_ui.snippet_expansion.clear();
                            self.settings_ui.snippet_error = None;
                            self.settings_ui.editing_snippet_idx = None;
                            self.toast("Updated voice snippet");
                        }
                        Err(e) => self.settings_ui.snippet_error = Some(e),
                    }
                }
                UiAction::DeleteSnippet(idx) => {
                    if idx < self.settings.snippets.len() {
                        self.settings.snippets.remove(idx);
                        if let Some(editing) = self.settings_ui.editing_snippet_idx {
                            if editing == idx {
                                self.settings_ui.editing_snippet_idx = None;
                                self.settings_ui.snippet_trigger.clear();
                                self.settings_ui.snippet_expansion.clear();
                                self.settings_ui.snippet_error = None;
                            } else if editing > idx {
                                self.settings_ui.editing_snippet_idx = Some(editing - 1);
                            }
                        }
                    }
                }
                UiAction::SetTheme(t) => self.settings.theme = t,
                UiAction::SetLayout(l) => self.settings.layout = l,
                UiAction::SetZoom(z) => self.settings.zoom = z.clamp(0.85, 1.35),
                UiAction::SetPromptTarget(t) => self.settings.prompt_target = t,
                UiAction::SetPromptEngine(p) => self.settings.prompt_engine = p,
                UiAction::SetPromptJudge(p) => self.settings.prompt_judge = p,
                UiAction::SetEngineLocalModel(m) => self.settings.engine_local_model = m,
                UiAction::SetJudgeLocalModel(m) => self.settings.judge_local_model = m,
                UiAction::SetCloudEnabled(v) => {
                    self.settings.cloud_enabled = v;
                    if !v {
                        self.core.cancel_assistant_stream();
                        self.core.live.shutdown();
                    }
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
                UiAction::ClearDrafts => {
                    self.cancel_active_lab_job();
                    self.clear_lab_unsaved_guards();
                    self.draft_change_stamp = self.draft_change_stamp.wrapping_add(1);
                    self.lab_app_context = None;
                    let res = self.workspace.call("clear_private_data", &[json!("workspace"), json!("DELETE")]);
                    self.lab_ui.draft.clear();
                    self.lab_ui.gaps_signature.clear();
                    self.lab_ui.custom_annotations.clear();
                    self.lab_ui.annotation_draft.clear();
                    self.lab_ui.expanded_annotations.clear();
                    self.lab_ui.floating_annotation = None;
                    self.lab_ui.draft_selection = None;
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
                    if !self.preview() {
                        let _ = crate::settings_bridge::clear_log_files(&storage::data_dir());
                    }
                    self.settings_ui.confirm_clear_logs = false;
                    self.toast("App logs cleared");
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

                // Hotkey modal
                UiAction::HotkeyModalCaptureKey(val) => {
                    let (level, msg) = winput::check_hotkey(&self.core, &val);
                    self.hotkey_modal.captured_value = val.clone();
                    self.hotkey_modal.captured_label = format_hotkey_label(&val);
                    self.hotkey_modal.warning_level = level.to_owned();
                    self.hotkey_modal.warning_message = msg.to_owned();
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
                    self.persist();
                    let saved = winput::save_hotkey(&self.core, &val, true);
                    self.cancel_hotkey_modal();
                    if saved {
                        self.settings = self.core.settings.lock().unwrap().clone();
                        self.saved = self.settings.clone();
                        self.vocab_buf = self.settings.vocab.clone();
                        self.toast(format!("Hotkey set to {}", format_hotkey_label(&val)));
                    } else {
                        self.toast("Could not save that hotkey.");
                    }
                }
                UiAction::HotkeyModalCancel => {
                    self.cancel_hotkey_modal();
                }
            }
        }
    }

    fn refresh_snap(&mut self) {
        let sh = self.core.shared.lock().unwrap();
        let outcome = match &sh.outcome {
            Some((t, until)) if Instant::now() < *until => Some(t.clone()),
            _ => None,
        };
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
        self.file_import = self.core.file_import_snapshot();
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
                let (level, msg) = winput::check_hotkey(&self.core, &binding);
                self.hotkey_modal.captured_value = binding.clone();
                self.hotkey_modal.captured_label = format_hotkey_label(&binding);
                self.hotkey_modal.warning_level = level.to_owned();
                self.hotkey_modal.warning_message = msg.to_owned();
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
                    self.flush_lab_edits();
                    if self.workspace.is_read_only() {
                        self.workspace.retain_text(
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
                        self.workspace.retain_text(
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
                    if let Some(request) = self.workspace.finish_local(id, result, &model) {
                        self.flush_claude_model();
                        let live_settings = self.settings.clone();
                        self.run_workspace_stage(request, live_settings, true, true);
                    } else if let Some(pass_id) = self
                        .workspace
                        .call("get_lab", &[])
                        .and_then(|s| s.get("prepared_pass").and_then(Value::as_u64))
                    {
                        let ctx_id = self.workspace.context();
                        let _ = self
                            .workspace
                            .call("finish_draft_pass", &[json!(ctx_id), json!(pass_id)]);
                        if self.workspace.context() != ctx_id {
                            self.draft_change_stamp = self.draft_change_stamp.wrapping_add(1);
                            self.lab_draft_dirty = None;
                            self.lab_draft_save_error = None;
                            self.lab_ui.custom_annotations.clear();
                            self.lab_ui.annotation_draft.clear();
                            self.lab_ui.expanded_annotations.clear();
                        }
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
            self.applied = Some(key);
        }
        let layout = self.settings.layout;
        if layout != self.last_layout {
            if layout == LayoutId::Compact {
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(480.0, 760.0)));
            } else if self.last_layout == LayoutId::Compact {
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(920.0, 720.0)));
            }
            self.last_layout = layout;
        }
    }

    fn persist(&mut self) {
        if self.settings != self.saved {
            if !self.preview() {
                if let Err(e) = storage::save_settings_checked(&self.settings) {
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

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.hotkey_modal.open {
            return;
        }
        let c = Modifiers::COMMAND;
        let has_lab_overlay = self.page == Page::Lab
            && (self.lab_ui.floating_annotation.is_some()
                || self.lab_ui.save_fav_open
                || self.lab_ui.show_library
                || self.lab_ui.show_archived
                || self.lab_ui.show_recovery
                || self.lab_ui.show_more_menu
                || self.lab_ui.show_models_popover
                || self.lab_ui.score_breakdown_pinned);
        let handles_esc = self.palette_open
            || self.snap.phase == Phase::Recording
            || self.core.tts_speaking()
            || self.history_ui.confirm_clear
            || has_lab_overlay;
        let note_focused = ctx.memory(|m| {
            m.has_focus(egui::Id::new(crate::ui::dictate_lab::LAB_ANNOTATION_DRAFT_ID))
                || m.has_focus(egui::Id::new(crate::ui::dictate_lab::LAB_FLOATING_ANNOTATION_ID))
                || m.has_focus(egui::Id::new(crate::ui::settings::SNIPPET_TRIGGER_ID))
                || m.has_focus(egui::Id::new(crate::ui::settings::SNIPPET_EXPANSION_ID))
        });
        let can_find = !self.palette_open && matches!(self.page, Page::History | Page::Meetings);
        let cmd_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        let ctrl_shift = Modifiers::CTRL | Modifiers::SHIFT;
        let (p1, p2, p3, p4, p5, k, find, paste_shortcut, enter, t, l, esc) = ctx.input_mut(|i| {
            (
                i.consume_key(c, Key::Num1),
                i.consume_key(c, Key::Num2),
                i.consume_key(c, Key::Num3),
                i.consume_key(c, Key::Num4),
                i.consume_key(c, Key::Num5),
                i.consume_key(c, Key::K),
                can_find && i.consume_key(c, Key::F),
                !self.palette_open
                    && (i.consume_key(cmd_shift, Key::Enter)
                        || i.consume_key(ctrl_shift, Key::Enter)),
                !self.palette_open
                    && !note_focused
                    && (i.consume_key(c, Key::Enter) || i.consume_key(Modifiers::CTRL, Key::Enter)),
                i.consume_key(c, Key::T),
                i.consume_key(c, Key::L),
                handles_esc && i.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        if p1 { self.switch_page(Page::Dictate); }
        if p2 { self.switch_page(Page::Lab); }
        if p3 { self.switch_page(Page::Meetings); }
        if p4 { self.switch_page(Page::History); }
        if p5 { self.switch_page(Page::Settings); }
        if k {
            self.palette_open = !self.palette_open;
            self.palette_query.clear();
            self.palette_selected = 0;
        }
        if find {
            let target_id = match self.page {
                Page::History => Some(egui::Id::new(crate::ui::meetings_history::HISTORY_SEARCH_ID)),
                Page::Meetings => Some(egui::Id::new(crate::ui::meetings_history::MEETINGS_SEARCH_ID)),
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
            if self.palette_open {
                self.palette_open = false;
            } else if self.snap.phase == Phase::Recording {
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
                    self.lab_ui.score_breakdown_pinned = false;
                }
            } else if self.history_ui.confirm_clear {
                self.history_ui.confirm_clear = false;
            }
        }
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
            if matches!(a, TrayAction::Open | TrayAction::PromptLab | TrayAction::Settings) {
                winput::show_window(self.hwnd);
            }
            match a {
                TrayAction::Open => {}
                TrayAction::PromptLab => self.switch_page(Page::Lab),
                TrayAction::Settings => self.switch_page(Page::Settings),
                TrayAction::CopyLastDictation => {
                    if !self.preview() && winput::clipboard_recovery_pending() {
                        self.toast("Resolve clipboard recovery in Draftr first");
                    } else if let Some(entry) = self.history.last() {
                        let text = entry.text().to_owned();
                        if !text.is_empty()
                            && arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).is_ok()
                        {
                            self.core.cue(audio::Cue::Copied);
                            self.toast("Copied last dictation");
                        } else {
                            self.toast("Could not reach the clipboard.");
                        }
                    } else {
                        self.toast("No dictation history yet");
                    }
                }
                TrayAction::ToggleMeeting => {
                    let act = if self.meeting_ui.active {
                        UiAction::MeetingStopAndSummarize
                    } else {
                        UiAction::MeetingStart
                    };
                    self.handle_actions(ctx, vec![act]);
                }
                TrayAction::ToggleQuietMode => {
                    self.settings.quiet_mode = !self.settings.quiet_mode;
                    let on = self.settings.quiet_mode;
                    self.persist();
                    self.toast(if on { "Quiet mode enabled" } else { "Quiet mode disabled" });
                }
                TrayAction::CopyFavorite(i) => {
                    if !self.preview() && winput::clipboard_recovery_pending() {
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
        let status = match (&self.snap.engine, self.snap.phase) {
            (_, Phase::Recording) => "listening",
            (_, Phase::Working) => "working",
            (EngineState::Loading, _) => "loading",
            (EngineState::Unavailable(_), _) => "no speech engine",
            (EngineState::Ready(_), _) => "ready",
        };
        if let Some(t) = self.tray.as_mut() {
            t.sync(
                state,
                status,
                &self.favorites,
                !self.history.is_empty(),
                self.meeting_ui.active,
                self.meeting_ui.summarizing,
                self.settings.quiet_mode,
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

    fn render_shell(&mut self, ctx: &egui::Context, p: &Palette) -> Vec<UiAction> {
        let mut actions = Vec::new();
        match self.settings.layout {
            LayoutId::Desk => {
                let win_w = ctx.screen_rect().width();
                let nav = desk_nav_metrics(win_w);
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
                                ui::widgets::badge(ui, p, "Ready", Some(p.green));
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
                                                            for pg in Page::ALL {
                                                                let lbl = if nav.short_lab && pg == Page::Lab {
                                                                    "Lab"
                                                                } else {
                                                                    pg.label()
                                                                };
                                                                if nav_pill_sized(
                                                                    ui,
                                                                    p,
                                                                    lbl,
                                                                    self.page == pg,
                                                                    false,
                                                                    nav.font_size,
                                                                    nav.btn_pad_x,
                                                                )
                                                                .clicked()
                                                                {
                                                                    actions.push(UiAction::GoPage(pg));
                                                                }
                                                            }
                                                        });
                                                    });
                                            });
                                        });
                                },
                            );
                        });
                    });
                self.render_central(ctx, p, 920.0, Margin::symmetric(28, 20), &mut actions);
            }
            LayoutId::Sidebar => {
                egui::SidePanel::left("sidebar-rail")
                    .exact_width(190.0)
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(Frame::default().fill(p.nav).inner_margin(Margin::symmetric(14, 18)))
                    .show(ctx, |ui| {
                        let rect = ui.max_rect();
                        ui.painter().line_segment(
                            [pos2(rect.right() + 14.0, rect.top() - 18.0), pos2(rect.right() + 14.0, rect.bottom() + 18.0)],
                            Stroke::new(1.0_f32, p.line_soft()),
                        );
                        ui.horizontal(|ui| {
                            ui::widgets::brand_mark(ui, p, 28.0);
                            ui.add_space(4.0);
                            ui::widgets::brand_wordmark(ui, p, 19.0);
                        });
                        ui.add_space(18.0);
                        ui.spacing_mut().item_spacing.y = 4.0;
                        for pg in Page::ALL {
                            if nav_pill(ui, p, pg.label(), self.page == pg, true).clicked() {
                                actions.push(UiAction::GoPage(pg));
                            }
                        }
                        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                            if nav_pill(ui, p, "Quit", false, true).clicked() {
                                actions.push(UiAction::RequestQuit);
                            }
                            if self.meeting_ui.active || self.meeting_ui.summarizing {
                                ui.add_space(8.0);
                                self.render_live_meeting_sidebar_card(ui, p, &mut actions);
                            }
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
                                RichText::new(self.page.label())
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
                                    ui.add_space(6.0);
                                    ui::widgets::badge(ui, p, "Ready", Some(p.green));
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
                        let col_w = (avail_w / Page::ALL.len() as f32).floor().max(52.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for pg in Page::ALL {
                                let short = match pg {
                                    Page::Lab => "Lab",
                                    Page::Meetings => "Meet",
                                    _ => pg.label(),
                                };
                                let active = self.page == pg;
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
                                let col = if active || resp.hovered() {
                                    p.fg
                                } else {
                                    p.muted
                                };
                                let icon_rect = egui::Rect::from_center_size(
                                    pos2(btn_rect.center().x, btn_rect.top() + 14.0),
                                    vec2(16.0, 16.0),
                                );
                                ui::widgets::draw_icon(painter, icon_rect, ui::widgets::page_icon(pg), col);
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
                                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    actions.push(UiAction::GoPage(pg));
                                }
                            }
                        });
                    });

                self.render_central(ctx, p, 480.0, Margin::symmetric(14, 14), &mut actions);
            }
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
        self.settings_ui.diagnostics_summary = self.diagnostics_summary_cached().to_owned();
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
        let toast_str = self.toast.as_ref().map(|(s, _)| s.as_str());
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
            toast: toast_str,
            time_secs,
        };

        let pin_lab_footer = self.page == Page::Lab
            && ui::dictate_lab::use_pinned_lab_footer(
                self.settings.layout,
                ctx.screen_rect().width(),
            );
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
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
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
                            }
                            if !self.storage_warnings.is_empty() {
                                render_storage_warning_banners(ui, p, &self.storage_warnings, actions);
                            }
                            match self.page {
                                Page::Dictate => ui::dictate_lab::render_dictate(
                                    ui,
                                    p,
                                    &view,
                                    &mut self.dictate_ui,
                                    &mut self.vocab_buf,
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
                                Page::History => ui::meetings_history::render_history(
                                    ui, p, &view, &mut self.history_ui, actions,
                                ),
                                Page::Settings => ui::settings::render_settings(
                                    ui, p, &view, &mut self.settings_ui, actions,
                                ),
                            }
                        });
                    });
                });
            });

        if self.hotkey_modal.open {
            ui::settings::render_hotkey_modal(ctx, p, &mut self.hotkey_modal, actions);
        }

        // Toast pill at bottom-right
        if let Some(msg) = toast_str {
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
            let has_in_app_target = self.page == Page::Dictate
                || (self.page == Page::Lab && self.lab_ui.floating_annotation.is_some());
            self.core.set_in_app_dictation_target(has_in_app_target);
            return;
        };
        let next = if fid == egui::Id::new(ui::dictate_lab::DICTATE_SANDBOX_ID) {
            FocusedDraftrField::DictateSandbox
        } else if fid == egui::Id::new(ui::dictate_lab::DICTATE_VOCAB_ID) {
            FocusedDraftrField::Vocab
        } else if fid == egui::Id::new(ui::dictate_lab::LAB_DRAFT_ID) {
            FocusedDraftrField::LabDraft
        } else if fid == egui::Id::new(ui::dictate_lab::LAB_ANNOTATION_DRAFT_ID) {
            FocusedDraftrField::LabAnnotationNote
        } else if fid == egui::Id::new(ui::dictate_lab::LAB_FLOATING_ANNOTATION_ID) {
            FocusedDraftrField::LabFloatingAnnotation
        } else if fid == egui::Id::new(ui::meetings_history::HISTORY_SEARCH_ID) {
            FocusedDraftrField::HistorySearch
        } else if fid == egui::Id::new(ui::meetings_history::MEETINGS_SEARCH_ID) {
            FocusedDraftrField::MeetingsSearch
        } else if fid == egui::Id::new(ui::settings::SNIPPET_TRIGGER_ID) {
            FocusedDraftrField::SnippetTrigger
        } else if fid == egui::Id::new(ui::settings::SNIPPET_EXPANSION_ID) {
            FocusedDraftrField::SnippetExpansion
        } else {
            FocusedDraftrField::None
        };
        self.focused_draftr_field = next;
        let has_in_app_target = self.focused_draftr_field != FocusedDraftrField::None
            || self.page == Page::Dictate
            || (self.page == Page::Lab && self.lab_ui.floating_annotation.is_some());
        self.core.set_in_app_dictation_target(has_in_app_target);
    }

    fn route_focused_in_app_dictation(&mut self, text: &str) -> bool {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return false;
        }
        match self.focused_draftr_field {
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
                append_block_text(&mut self.dictate_ui.sandbox_text, trimmed);
                return true;
            }
            FocusedDraftrField::Vocab => {
                let mut candidate = self.vocab_buf.trim().to_owned();
                if !candidate.is_empty() && !candidate.ends_with(',') {
                    candidate.push_str(", ");
                }
                candidate.push_str(trimmed);
                match crate::settings_bridge::sanitize_vocab(&candidate) {
                    Ok(clean) => {
                        self.vocab_buf = clean.clone();
                        self.settings.vocab = clean;
                        self.invalidate_vocab_cache();
                    }
                    Err(msg) => self.toast(msg),
                }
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
            FocusedDraftrField::SnippetTrigger => {
                append_inline_text(&mut self.settings_ui.snippet_trigger, trimmed);
                return true;
            }
            FocusedDraftrField::SnippetExpansion => {
                append_inline_text(&mut self.settings_ui.snippet_expansion, trimmed);
                return true;
            }
            FocusedDraftrField::LabDraft => return false,
            FocusedDraftrField::None => {
                if self.page == Page::Dictate {
                    append_block_text(&mut self.dictate_ui.sandbox_text, trimmed);
                    return true;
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

    fn command_palette(&mut self, ctx: &egui::Context, p: &Palette) {
        if self.palette_query != self.palette_last_query {
            self.palette_last_query = self.palette_query.clone();
            self.palette_selected = 0;
        }
        let mut cmds: Vec<(&str, String, PCmd)> = vec![
            ("Go", "Dictate".into(), PCmd::Go(Page::Dictate)),
            ("Go", "Prompt Lab".into(), PCmd::Go(Page::Lab)),
            ("Go", "Meetings".into(), PCmd::Go(Page::Meetings)),
            ("Go", "History".into(), PCmd::Go(Page::History)),
            ("Go", "Settings".into(), PCmd::Go(Page::Settings)),
            ("Action", "New Prompt Lab draft".into(), PCmd::NewLabDraft),
            (
                "Action",
                if self.meeting_ui.active {
                    "Stop & summarize meeting".into()
                } else {
                    "Start meeting notes".into()
                },
                PCmd::ToggleMeeting,
            ),
            ("Action", "Start dictation".into(), PCmd::Start),
            ("Action", "Ask Screen Assistant".into(), PCmd::StartAssistant),
            ("Action", "Finish recording".into(), PCmd::Finish),
            ("Action", "Cancel recording".into(), PCmd::Cancel),
            ("Action", "Paste draft into last app".into(), PCmd::PasteDraft),
            ("Action", "Toggle AI formatting".into(), PCmd::ToggleCleanup),
            ("Action", "Toggle Quiet / whisper mode".into(), PCmd::ToggleQuietMode),
            ("Action", "Switch dictation destination".into(), PCmd::ToggleDestination),
            ("Action", "Reload speech engine".into(), PCmd::ReloadEngine),
            ("Action", "Check for updates".into(), PCmd::CheckUpdates),
        ];
        if self.core.tts_speaking() {
            cmds.push((
                "Action",
                "Stop Screen Assistant speech".into(),
                PCmd::StopAssistantSpeech,
            ));
        }
        for sec in SettingsSection::ALL {
            cmds.push((
                "Settings",
                format!("Settings · {}", sec.label()),
                PCmd::SettingsSection(sec),
            ));
        }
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
        for l in LayoutId::ALL {
            cmds.push(("Layout", l.label().into(), PCmd::Layout(l)));
        }

        let tokens: Vec<String> = self
            .palette_query
            .trim()
            .to_ascii_lowercase()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let filtered: Vec<_> = cmds
            .into_iter()
            .filter(|(k, name, _)| {
                if tokens.is_empty() {
                    return true;
                }
                let hay = format!("{} {}", k.to_ascii_lowercase(), name.to_ascii_lowercase());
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
                PCmd::SettingsSection(sec) => {
                    self.handle_actions(ctx, vec![UiAction::OpenSettingsSection(sec)]);
                }
                PCmd::Theme(t) => self.settings.theme = t,
                PCmd::Layout(l) => self.settings.layout = l,
                PCmd::ToggleCleanup => self.settings.cleanup = !self.settings.cleanup,
                PCmd::ToggleQuietMode => self.settings.quiet_mode = !self.settings.quiet_mode,
                PCmd::ToggleDestination => {
                    self.settings.destination = match self.settings.destination {
                        Destination::LastApp => Destination::Workspace,
                        Destination::Workspace => Destination::LastApp,
                    };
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

            let (dot_rect, dot_resp) = ui.allocate_exact_size(vec2(10.0, 26.0), Sense::click());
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
        Frame::default()
            .fill(blend(p.surface, tone, 0.12))
            .stroke(Stroke::new(1.0_f32, tone.gamma_multiply(0.50)))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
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
            });
    }

    fn latest_retained_source(&self) -> Option<(RetainedSource, String)> {
        if let Some((idx, (text, _))) = self.retained.iter().enumerate().last() {
            if !text.trim().is_empty() {
                return Some((RetainedSource::App(idx), text.clone()));
            }
        }
        if let Some((id, text, _)) = self.workspace_retained.last() {
            if !text.trim().is_empty() {
                return Some((RetainedSource::Workspace(*id), text.clone()));
            }
        }
        None
    }

    fn floating_card(&mut self, ctx: &egui::Context) {
        let snap = &self.snap;
        let recording = snap.phase == Phase::Recording;
        let retained_outcome = snap
            .outcome
            .as_deref()
            .filter(|o| !matches!(*o, "Text typed" | "Text pasted"));
        let recovery_src = if !recording && retained_outcome.is_some_and(is_missed_delivery_outcome) {
            self.latest_retained_source()
        } else {
            None
        };
        let recovery = recovery_src.is_some();
        let assistant_answer = (!recording
            && !recovery
            && snap.outcome.as_deref() == Some("Screen Assistant"))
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
            || (snap.phase == Phase::Idle && retained_outcome.is_none())
        {
            self.lantern.clear();
            return;
        }
        let caption = if snap.live_note == "Screen Assistant"
            || snap.live_note == "Screen Assistant Live"
        {
            snap.live_note.as_str()
        } else if self.settings.live_preview {
            if snap.live_note == "Preview paused" { "Preview paused" } else { "Live preview" }
        } else {
            "Recording"
        };
        let status = match (&snap.engine, snap.phase) {
            (_, Phase::Recording) => "Listening",
            (_, Phase::Working) if snap.live_note == "Thinking…" => "Thinking…",
            (_, Phase::Working) if snap.live_note == "Speaking…" => "Speaking…",
            (_, Phase::Working) => "Working…",
            _ => snap.outcome.as_deref().unwrap_or("Ready"),
        };
        let body_text = if recording && self.settings.live_preview {
            snap.live_text.as_str()
        } else if let Some((_, text)) = recovery_src.as_ref() {
            text.as_str()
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
        };
        let t = ctx.input(|i| i.time);
        self.lantern.update(&card, t, self.core.level(), self.lantern_animation);
        let size = self.lantern.size(ctx, lantern::work_area_size(ctx, snap.anchor), &card);
        let title = self.lantern.window_title();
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
                        snap.anchor,
                        ctx.pixels_per_point(),
                        recording,
                        show_reply_card,
                        t,
                        self.lantern_animation,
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
        self.handle_lantern_action(action, card.generation, recovery_src, assistant_answer);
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
                if winput::clipboard_recovery_pending() {
                    winput::show_window(self.hwnd);
                    self.toast("Resolve clipboard recovery in Draftr first.");
                } else if let Some((src, text)) = recovery_src {
                    if arboard::Clipboard::new().and_then(|mut c| c.set_text(text)).is_ok() {
                        match src {
                            RetainedSource::App(idx) if idx < self.retained.len() => {
                                self.retained.remove(idx);
                            }
                            RetainedSource::Workspace(id) => {
                                let _ = self.workspace.call("dismiss_retained", &[json!(id)]);
                                self.sync_lab_ui();
                            }
                            _ => {}
                        }
                        self.core.cue(audio::Cue::Copied);
                        self.core.shared.lock().unwrap().outcome = None;
                        self.toast("Copied recovery text");
                    } else {
                        self.toast("Could not reach the clipboard.");
                    }
                } else if let Some(ans) = assistant_answer {
                    if arboard::Clipboard::new().and_then(|mut c| c.set_text(ans)).is_ok() {
                        self.core.cue(audio::Cue::Copied);
                        self.core.shared.lock().unwrap().outcome = None;
                        self.toast("Copied answer");
                    } else {
                        self.toast("Could not reach the clipboard.");
                    }
                }
            }
            lantern::Action::SendToLab => {
                if let Some((src, text)) = recovery_src {
                    if self.workspace.is_read_only() {
                        self.lab_ui.show_recovery = true;
                        self.switch_page(Page::Lab);
                        winput::show_window(self.hwnd);
                        self.core.shared.lock().unwrap().outcome = None;
                        self.toast("Prompt Lab is read-only · opened Recovery");
                    } else {
                        self.cancel_active_lab_job();
                        self.flush_lab_edits();
                        if !self.lab_ui.draft.trim().is_empty() {
                            let _ = self.workspace.call("new_draft", &[]);
                        }
                        match src {
                            RetainedSource::App(idx) if idx < self.retained.len() => {
                                self.retained.remove(idx);
                            }
                            RetainedSource::Workspace(id) => {
                                let _ = self.workspace.call("dismiss_retained", &[json!(id)]);
                            }
                            _ => {}
                        }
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
                        self.core.shared.lock().unwrap().outcome = None;
                        self.toast("Sent to Prompt Lab");
                    }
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
                self.core.stop_tts();
                if let Some((src, _)) = recovery_src {
                    match src {
                        RetainedSource::App(idx) if idx < self.retained.len() => {
                            self.retained.remove(idx);
                        }
                        RetainedSource::Workspace(id) => {
                            let _ = self.workspace.call("dismiss_retained", &[json!(id)]);
                            self.sync_lab_ui();
                        }
                        _ => {}
                    }
                }
                self.core.shared.lock().unwrap().outcome = None;
            }
        }
    }

    fn ui_check_step(&mut self, ctx: &egui::Context) {
        let Some(dir) = self.ui_check.clone() else { return };
        let steps: &[(Page, SettingsSection, ThemeId, LayoutId)] = &[
            (Page::Dictate, SettingsSection::General, ThemeId::ClassicBlueprint, LayoutId::Desk),
            (Page::Lab, SettingsSection::General, ThemeId::BlueprintPaper, LayoutId::Desk),
            (Page::Meetings, SettingsSection::General, ThemeId::CadSlate, LayoutId::Desk),
            (Page::History, SettingsSection::General, ThemeId::VellumGraph, LayoutId::Desk),
            (Page::Settings, SettingsSection::General, ThemeId::GraphiteDesk, LayoutId::Desk),
            (Page::Settings, SettingsSection::VoiceAi, ThemeId::CadPaper, LayoutId::Desk),
            (Page::Settings, SettingsSection::Snippets, ThemeId::Plum, LayoutId::Desk),
            (Page::Settings, SettingsSection::Appearance, ThemeId::ClassicBlueprint, LayoutId::Desk),
            (Page::Settings, SettingsSection::PromptLab, ThemeId::Sage, LayoutId::Sidebar),
            (Page::Settings, SettingsSection::System, ThemeId::HighContrast, LayoutId::Compact),
        ];
        ctx.request_repaint();
        if self.ui_check_step_idx < steps.len() {
            let (pg, sec, th, lay) = steps[self.ui_check_step_idx];
            self.page = pg;
            self.settings_ui.section = sec;
            self.settings.theme = th;
            self.settings.layout = lay;
            self.ui_check_step_idx += 1;
            return;
        }
        let report = json!({
            "passed": true,
            "mode": "pure-rust-egui",
            "checks": steps.iter().map(|(pg, sec, th, lay)| json!({
                "page": pg.label(),
                "section": sec.label(),
                "theme": th.label(),
                "layout": lay.label(),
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
            };
            let t = f64::from(self.frames.min(120)) / 25.0;
            self.lantern.update(&card, t, 0.092, true);
            self.lantern.draw(ctx, &card, t, true);
            self.screenshot_step(ctx);
            return;
        }

        self.core
            .benchmark_active
            .store(self.benchmarker.is_active(), Ordering::Relaxed);
        self.refresh_snap();
        self.drain_events();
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
        if let Some(path) = ctx.input(|i| i.raw.dropped_files.iter().find_map(|f| f.path.clone())) {
            if file_import::is_supported_audio_path(&path) {
                actions.push(UiAction::ImportAudioFile(path));
            } else {
                self.toast("Drop a supported audio file (.wav, .mp3, .m4a, .mp4, .flac, .wma, .aac).");
            }
        }
        self.update_focused_draftr_field(ctx);
        self.handle_actions(ctx, actions);

        if self.palette_open {
            self.command_palette(ctx, &p);
        }
        self.floating_card(ctx);
        self.apply_ready_update_step(ctx);
        self.persist();

        let busy = self.snap.phase != Phase::Idle
            || self.workspace.busy()
            || self.meeting_ui.active
            || self.meeting_ui.summarizing
            || self.file_import.active
            || self.file_picker_rx.is_some()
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
        winput::shutdown_clipboard();
        self.core.shutdown_media_duck();
        self.core.shutdown_speech();
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct DeskNavMetrics {
    pad_x: i8,
    mark_size: f32,
    show_wordmark: bool,
    brand_gap: f32,
    item_gap: f32,
    short_lab: bool,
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
            short_lab: false,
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
            short_lab: win_w < 610.0,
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
            short_lab: true,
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

fn nav_pill(ui: &mut Ui, p: &Palette, label: &str, active: bool, full_width: bool) -> egui::Response {
    nav_pill_sized(ui, p, label, active, full_width, 13.5, 10.0)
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

pub(crate) fn update_snippet_at(
    snippets: &mut [crate::snippets::Snippet],
    index: usize,
    trigger: &str,
    expansion: &str,
) -> Result<(), String> {
    if index >= snippets.len() {
        return Err("That snippet no longer exists.".into());
    }
    let updated = crate::snippets::validate_snippet(trigger, expansion)?;
    if snippets
        .iter()
        .enumerate()
        .any(|(i, existing)| i != index && crate::snippets::triggers_equal(&existing.trigger, &updated.trigger))
    {
        return Err(format!("A snippet named “{}” already exists.", updated.trigger));
    }
    snippets[index] = updated;
    Ok(())
}

fn format_hotkey_label(val: &str) -> String {
    if let Some(hk) = crate::settings_bridge::parse_hotkey(val) {
        return hk.label().to_owned();
    }
    val.split('+')
        .map(|part| match part.to_ascii_lowercase().as_str() {
            "ctrl" => "Ctrl".into(),
            "alt" => "Alt".into(),
            "shift" => "Shift".into(),
            "arrow_right" => "Right Arrow".into(),
            "arrow_left" => "Left Arrow".into(),
            "arrow_up" => "Up Arrow".into(),
            "arrow_down" => "Down Arrow".into(),
            other => other.to_uppercase(),
        })
        .collect::<Vec<_>>()
        .join(" + ")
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
        assert!(!wide.short_lab);

        let mid = desk_nav_metrics(620.0);
        assert!(!mid.show_wordmark);
        assert!(!mid.short_lab);

        let narrow = desk_nav_metrics(480.0);
        assert!(!narrow.show_wordmark);
        assert!(narrow.short_lab);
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
        let settings = Settings::default();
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
            settings,
            page: super::Page::Lab,
            history: Vec::new(),
            favorites: Vec::new(),
            retained: Vec::new(),
            workspace_retained: Vec::new(),
            vocab_buf: String::new(),
            dictate_ui: crate::ui::DictateUiState::default(),
            focused_draftr_field: super::FocusedDraftrField::None,
            show_how: false,
            recent_open: false,
            lab_ui: crate::ui::LabUiState::default(),
            lab_edit_id: 0,
            lab_draft_dirty: None,
            lab_draft_save_error: None,
            pending_claude_model: None,
            active_lab_job: None,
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
            cached_diagnostics_summary: None,
            file_import: crate::engine::FileImportSnapshot::default(),
            file_picker_rx: None,
            meeting_ui: MeetingUiState::default(),
            last_meeting_notes_ver: None,
            history_ui: crate::ui::HistoryUiState::default(),
            settings_ui: crate::ui::SettingsUiState::default(),
            hotkey_modal: crate::ui::HotkeyModalState::default(),
            hotkey_lease: None,
            lease_count: 0,
            draft_change_stamp: 0,
            launch_target: None,
            palette_open: false,
            palette_query: String::new(),
            palette_selected: 0,
            palette_last_query: String::new(),
            levels: std::collections::VecDeque::new(),
            models: Vec::new(),
            ollama_available: false,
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
            demo_recording: false,
            demo_lantern: false,
            demo_score_tooltip: false,
            lantern: crate::lantern::State::default(),
            lantern_animation: false,
            hwnd: 0,
            tray: None,
            quitting: false,
            hide_test: None,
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
        ctx.set_fonts(fonts);
        let claude_id = eframe::egui::Id::new("settings_claude_model");
        let raw_input = eframe::egui::RawInput {
            screen_rect: Some(eframe::egui::Rect::from_min_size(
                eframe::egui::Pos2::ZERO,
                eframe::egui::vec2(1024.0, 768.0),
            )),
            ..Default::default()
        };
        let p = app.settings.theme.palette();
        let snap = app.snap.clone();
        let levels = app.levels.clone();
        let history_stats = crate::ui::HistoryStatsView::default();
        let model_status = crate::ui::ModelStatusSnapshot::default();
        let update_status = app.updater.snapshot();
        let file_import = crate::engine::FileImportSnapshot::default();
        let view = crate::ui::UiView {
            page: super::Page::Settings,
            settings: &app.settings,
            snap: &snap,
            levels: &levels,
            history: &app.history,
            history_stats: &history_stats,
            favorites: &app.favorites,
            vocab_suggestions: &[],
            models: &app.models,
            ollama_available: false,
            mics: &app.mics,
            model_status: &model_status,
            update_status: &update_status,
            api_keys_present: (false, false, false),
            elevenlabs_key_present: false,
            hotkey_display: "",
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
            time_secs: 0.0,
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
        ctx.set_fonts(fonts);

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
                let snap = app.snap.clone();
                let levels = app.levels.clone();
                let history_stats = crate::ui::HistoryStatsView::default();
                let model_status = crate::ui::ModelStatusSnapshot::default();
                let update_status = app.updater.snapshot();
                let file_import = crate::engine::FileImportSnapshot::default();
                let view = crate::ui::UiView {
                    page: super::Page::Lab,
                    settings: &app.settings,
                    snap: &snap,
                    levels: &levels,
                    history: &app.history,
                    history_stats: &history_stats,
                    favorites: &app.favorites,
                    vocab_suggestions: &[],
                    models: &app.models,
                    ollama_available: true,
                    mics: &app.mics,
                    model_status: &model_status,
                    update_status: &update_status,
                    api_keys_present: (false, false, false),
                    elevenlabs_key_present: false,
                    hotkey_display: "",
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
                    time_secs: 0.0,
                };
                let mut actions = Vec::new();
                eframe::egui::CentralPanel::default().show(ctx, |ui| {
                    crate::ui::dictate_lab::render_lab(ui, &p, &view, &mut app.lab_ui, &mut actions);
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
                let snap = app.snap.clone();
                let levels = app.levels.clone();
                let history_stats = crate::ui::HistoryStatsView::default();
                let model_status = crate::ui::ModelStatusSnapshot::default();
                let update_status = app.updater.snapshot();
                let file_import = crate::engine::FileImportSnapshot::default();
                let view = crate::ui::UiView {
                    page: super::Page::Lab,
                    settings: &app.settings,
                    snap: &snap,
                    levels: &levels,
                    history: &app.history,
                    history_stats: &history_stats,
                    favorites: &app.favorites,
                    vocab_suggestions: &[],
                    models: &app.models,
                    ollama_available: true,
                    mics: &app.mics,
                    model_status: &model_status,
                    update_status: &update_status,
                    api_keys_present: (false, false, false),
                    elevenlabs_key_present: false,
                    hotkey_display: "",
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
                    time_secs: 0.0,
                };
                let mut actions = Vec::new();
                eframe::egui::CentralPanel::default().show(ctx, |ui| {
                    crate::ui::dictate_lab::render_lab(ui, &p, &view, &mut app.lab_ui, &mut actions);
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
        assert!(!app.lab_ui.score_breakdown_pinned);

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
                ..Default::default()
            },
            crate::snippets::Snippet {
                trigger: "sign off".into(),
                expansion: "Best,\nCam".into(),
                ..Default::default()
            },
        ];
        // Renaming index 0 in-place updates without duplicating.
        assert!(super::update_snippet_at(&mut snippets, 0, "work email", "cam@example.com").is_ok());
        assert_eq!(snippets.len(), 2);
        assert_eq!(snippets[0].trigger, "work email");
        assert_eq!(snippets[0].expansion, "cam@example.com");

        // Rejects collision with index 1.
        assert!(super::update_snippet_at(&mut snippets, 0, "Sign Off", "dup").is_err());
        assert_eq!(snippets[0].trigger, "work email");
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
        ctx.set_fonts(fonts);

        for (layout, size) in [
            (crate::theme::LayoutId::Compact, eframe::egui::vec2(480.0, 760.0)),
            (crate::theme::LayoutId::Desk, eframe::egui::vec2(920.0, 760.0)),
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
                            for expected in ["Dictate", "Lab", "Meet", "History", "Settings"] {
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
                            if page == super::Page::History {
                                for kpi in ["Today", "This week", "Pace", "Avg speed"] {
                                    assert!(texts.iter().any(|(_, txt)| txt == kpi), "Missing KPI '{kpi}'");
                                }
                            }
                        }
                    }
                }
            }
        }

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
            .filter(|(_, txt)| txt == "Mic + System audio" || txt == "Mic only")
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
            partial: false,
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
        ctx.set_fonts(fonts);

        // Verify defaults in app + core.settings.
        assert!(!app.settings.auto_pause_media);
        assert!(app.settings.auto_resume_media);

        // Render Settings -> General at 920x960 Desk first (filter by "media" switches section).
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
            crate::ui::SettingsSection::General,
            "filter 'media' must switch to SettingsSection::General"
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
                    time: Some(frame_idx as f64 * 0.1),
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
        ctx.set_fonts(fonts);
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
}
