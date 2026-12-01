//! Pure-Rust native egui dashboard UI for Draftr (zero JS/HTML/CSS/WebView2).
//!
//! Modular split:
//! - `widgets`: shared visual primitives (border-inline frames, pill toggles, 3-band theme tiles, sparklines, icons)
//! - `dictate_lab`: Dictate page + Prompt Lab page
//! - `meetings_history`: Local Meeting Notetaker page + History & 4-week stats page
//! - `settings`: Direction A filterable split-pane Settings + interactive Hotkey Picker modal

pub mod dictate_lab;
pub mod meetings_history;
pub mod settings;
pub mod widgets;

use crate::app::{Page, Snap};
use crate::app_tone::TonePreset;
use crate::meeting::MeetingNote;
use crate::models::SavedBenchmarks;
use crate::storage::{
    Destination, Favorite, HistoryEntry, Hotkey, PromptProvider, PromptTarget, Settings,
    SpeechChoice, Style,
};
use crate::theme::{LayoutId, ThemeId};
use std::collections::{HashSet, VecDeque};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SettingsSection {
    #[default]
    General,
    VoiceAi,
    Snippets,
    Appearance,
    PromptLab,
    System,
}

impl SettingsSection {
    pub const ALL: [Self; 6] = [
        Self::General,
        Self::VoiceAi,
        Self::Snippets,
        Self::Appearance,
        Self::PromptLab,
        Self::System,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::VoiceAi => "Voice & AI",
            Self::Snippets => "Snippets",
            Self::Appearance => "Appearance",
            Self::PromptLab => "Prompt Lab",
            Self::System => "System",
        }
    }

    pub fn keywords(self) -> &'static str {
        match self {
            Self::General => "general hotkey dictation command mode screen assistant gemini live vision screenshot speak tts voice elevenlabs microphone destination preview floating card sound cues clipboard quiet whisper mode media pause resume audio playback music duck",
            Self::VoiceAi => "voice ai speech engine parakeet whisper download model install ollama formatting style benchmark app tone casual polished technical rules",
            Self::Snippets => "snippets voice triggers expansion templates email signature",
            Self::Appearance => "appearance theme color scheme palette warm charcoal paper midnight sage contrast espresso nordic plum ocean obsidian mist blossom layout desk sidebar compact zoom",
            Self::PromptLab => "prompt lab target auto coding general writing checking provider claude openai gemini local",
            Self::System => "system shortcuts keyboard saved files clear drafts logs diagnostics version update updates release github auto",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum HistoryGrouping {
    #[default]
    Day,
    App,
}

#[derive(Clone, Debug, Default)]
pub struct LabAssessmentView {
    pub score: Option<f32>,
    pub prev_score: Option<f32>,
    pub summary: String,
    pub gaps: Vec<String>,
    pub criteria: Vec<(String, f32)>,
    pub by: String,
}

#[derive(Clone, Debug, Default)]
pub struct ArchivedDraftItem {
    pub id: String,
    pub label: String,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct DictateUiState {
    pub sandbox_text: String,
    pub focus_vocab_pending: bool,
}

#[derive(Clone, Debug)]
pub struct FloatingAnnotationState {
    pub quote: String,
    pub note: String,
    pub anchor_pos: [f32; 2],
    pub opened_frame: u64,
    pub needs_focus: bool,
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
    pub archived: Vec<ArchivedDraftItem>,
    pub selected_archived: String,
    pub show_archived: bool,
    pub show_recovery: bool,
    pub selected_gaps: HashSet<usize>,
    pub expanded_annotations: HashSet<usize>,
    pub gaps_signature: String,
    pub custom_annotations: Vec<String>,
    pub annotation_draft: String,
}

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
}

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
}

#[derive(Clone, Debug, Default)]
pub struct HistoryUiState {
    pub filter: String,
    pub grouping: HistoryGrouping,
    pub open_ids: HashSet<u64>,
    pub collapsed_groups: HashSet<String>,
    pub selected_group: Option<String>,
    pub jump_target: Option<String>,
    pub jump_frames: u8,
    pub display_limit: usize,
    pub last_filter: String,
    pub confirm_clear: bool,
}

#[derive(Clone, Debug, Default)]
pub struct HotkeyModalState {
    pub open: bool,
    pub listening: bool,
    pub captured_value: String,
    pub captured_label: String,
    pub warning_level: String, // "", "clear", "warning", "blocked"
    pub warning_message: String,
    pub controller_mode: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SettingsUiState {
    pub section: SettingsSection,
    pub filter: String,
    pub snippet_trigger: String,
    pub snippet_expansion: String,
    pub snippet_error: Option<String>,
    pub editing_snippet_idx: Option<usize>,
    pub tone_app_input: String,
    pub tone_preset_input: TonePreset,
    pub tone_error: Option<String>,
    pub claude_model_input: String,
    pub claude_model_error: Option<String>,
    pub assistant_live_model_input: String,
    pub assistant_live_model_error: Option<String>,
    pub confirm_clear_drafts: bool,
    pub confirm_clear_logs: bool,
    pub diagnostics_summary: String,
}

#[derive(Clone, Debug, Default)]
pub struct ModelStatusSnapshot {
    pub active_speech_id: String,
    pub parakeet_installed: bool,
    pub installed_whisper_ids: HashSet<String>,
    pub install_active: bool,
    pub install_kind: String,
    pub install_target_id: String,
    pub install_stage: String,
    pub install_progress: f32,
    pub install_error: Option<String>,
    pub benchmark_active: bool,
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
    pub meeting_active: bool,
    pub file_import: &'a crate::engine::FileImportSnapshot,
    pub toast: Option<&'a str>,
    pub time_secs: f64,
}

/// Actions emitted by UI screens and handled by `DraftrApp`.
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub enum UiAction {
    // Navigation & lifecycle
    GoPage(Page),
    OpenSettingsSection(SettingsSection),
    RequestQuit,
    CopyText(String, &'static str), // (text, toast label)
    RestoreClipboard,
    DiscardClipboard,
    DismissRetained(usize),
    DismissStorageWarning(usize),

    // Dictate & Screen Assistant
    OpenHotkeyPicker,
    StartDictation,
    FinishDictation,
    CancelDictation,
    StartScreenAssistant,
    StopAssistantSpeech,
    ReplayAssistantSpeech,
    SendAssistantToLab,
    DismissAssistantReply,
    ClearDictateSandbox,
    OpenAudioFilePicker,
    ImportAudioFile(std::path::PathBuf),
    CancelAudioFileImport,
    ClearAudioFileImport,
    CopyAudioImport,
    SendAudioImportToLab,
    SaveAudioImportToMeetings,
    UpdateVocab(String),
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

    // Meetings
    MeetingToggleSystemAudio(bool),
    MeetingStart,
    MeetingStopAndSummarize,
    MeetingCancel,
    MeetingDelete(String),
    MeetingResummarize(u64),
    MeetingCycleTurnSpeaker {
        note_id: u64,
        seg_indices: Vec<usize>,
    },

    // History
    ClearHistory,

    // Settings
    SetCommandHotkey(Option<Hotkey>),
    SetAssistantHotkey(Option<Hotkey>),
    SetAssistantEngine {
        provider: PromptProvider,
        live_mode: bool,
    },
    SetAssistantLiveModel(String),
    SetAssistantLiveVoice(String),
    SetAssistantLocalModel(String),
    SetAssistantCaptureFullScreen(bool),
    SetAssistantSpeakReply(bool),
    SetAssistantUseElevenLabs(bool),
    SetMicrophone(String),
    SetDestination(Destination),
    SetLivePreview(bool),
    SetFloatingCard(bool),
    SetSounds(bool),
    SetRestoreClipboard(bool),
    SetQuietMode(bool),
    SetAutoPauseMedia(bool),
    SetAutoResumeMedia(bool),
    SetSpeechEngine(SpeechChoice),
    SetCleanup(bool),
    SetStyle(Style),
    SetLocalModel(String),
    RefreshModels,
    InstallSpeechModel(String),
    InstallCleanupModel(String),
    SelectSpeechModel(String),
    CancelModelInstall,
    StartBenchmark,
    CancelBenchmark,
    SetAutoAppTone(bool),
    AddAppToneRule { app: String, tone: TonePreset },
    DeleteAppToneRule(usize),
    AddSnippet { trigger: String, expansion: String },
    UpdateSnippet { index: usize, trigger: String, expansion: String },
    DeleteSnippet(usize),
    SetTheme(ThemeId),
    SetLayout(LayoutId),
    SetZoom(f32),
    SetPromptTarget(PromptTarget),
    SetPromptEngine(PromptProvider),
    SetPromptJudge(PromptProvider),
    SetEngineLocalModel(String),
    SetJudgeLocalModel(String),
    SetCloudEnabled(bool),
    SetClaudeModel(String),
    FlushClaudeModel,
    ClearDrafts,
    ClearLogs,
    CheckAppUpdates,
    InstallAppUpdate,
    CancelAppUpdate,
    DismissAppUpdate(String),
    SetAutoCheckUpdates(bool),

    // Hotkey modal
    HotkeyModalCaptureKey(String),
    HotkeyModalBeginController,
    HotkeyModalApply(String),
    HotkeyModalCancel,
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
    use super::provider_warning;
    use crate::storage::PromptProvider;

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
}
