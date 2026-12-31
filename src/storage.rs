//! Settings, history, favorites and the draft, saved as plain JSON files.

use crate::theme::{LayoutId, ThemeId};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, OnceLock};

pub(crate) fn lock_unpoisoned<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub const CURRENT_SCHEMA_VERSION: u32 = 1;

fn default_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

fn default_assistant_lantern_seconds() -> u8 {
    2
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}
fn default_true() -> bool {
    true
}

fn default_local_ai_model_id() -> String {
    "qwen2.5-1.5b".into()
}

fn default_local_ai_idle_unload_secs() -> u64 {
    180
}

fn default_sound_pack() -> String {
    "default".into()
}

fn default_openai_model() -> String {
    "gpt-6.1-terra".into()
}

/// OpenAI switched these off on 2026-12-11. Draftr saves the model name also when it is the default,
/// so a new default alone would not reach anyone.
fn read_openai_model<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let saved = String::deserialize(deserializer)?;
    let name = saved.trim().to_ascii_lowercase();
    let switched_off = ["gpt-5", "gpt-5-mini"]
        .iter()
        .filter_map(|model| name.strip_prefix(model))
        .any(|date| date.is_empty() || date.starts_with("-2025-"));
    Ok(if switched_off { default_openai_model() } else { saved })
}

fn default_gemini_model() -> String {
    "gemini-3.5-flash-lite".into()
}

fn default_speech_language() -> String {
    "en".into()
}

pub const SPEECH_LANGUAGE_OPTIONS: &[(&str, &str)] = &[
    ("en", "English (fastest)"),
    ("auto", "Auto-detect (slower)"),
    ("es", "Spanish"),
    ("fr", "French"),
    ("de", "German"),
    ("pt", "Portuguese"),
    ("it", "Italian"),
    ("nl", "Dutch"),
    ("ja", "Japanese"),
    ("zh", "Chinese"),
    ("ko", "Korean"),
    ("hi", "Hindi"),
    ("ru", "Russian"),
    ("pl", "Polish"),
    ("tr", "Turkish"),
    ("ar", "Arabic"),
];

/// Parses a valid speech language (`"auto"` or 2-letter ASCII ISO-639-1 code), rejecting invalid input.
pub fn parse_speech_language(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed == "auto" {
        return Some(trimmed);
    }
    if trimmed.len() == 2 && trimmed.bytes().all(|b| b.is_ascii_lowercase()) {
        return Some(trimmed);
    }
    None
}

pub fn normalize_speech_language(raw: &str) -> String {
    parse_speech_language(raw).unwrap_or_else(|| "en".into())
}

pub const CLAUDE_MODEL_PRESETS: &[(&str, &str)] = &[
    ("claude-haiku-5-5", "Claude Haiku 5.5 — Fast & budget"),
    ("claude-sonnet-5-5", "Claude Sonnet 5.5 — Balanced quality"),
    ("claude-opus-5-5", "Claude Opus 5.5 — Deepest reasoning"),
];

pub const OPENAI_MODEL_PRESETS: &[(&str, &str)] = &[
    ("gpt-6.1-terra", "GPT-6.1 Terra — Balanced quality"),
    ("gpt-6-luna", "GPT-6 Luna — Fast & budget"),
    ("gpt-6.2-sol", "GPT-6.2 Sol — Flagship quality"),
];

pub const GEMINI_MODEL_PRESETS: &[(&str, &str)] = &[
    ("gemini-3.5-flash-lite", "Gemini 3.5 Flash-Lite — Fastest & budget"),
    ("gemini-3.6-flash", "Gemini 3.6 Flash — Balanced"),
    ("gemini-3.8-flash", "Gemini 3.8 Flash — High quality"),
];

/// Counts of deterministic and automated fixes applied to a single dictation.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(default)]
pub struct FixCounts {
    pub fillers: u32,
    pub corrections: u32,
    pub dictionary: u32,
    pub snippets: u32,
}

#[allow(dead_code)]
impl FixCounts {
    pub fn total(&self) -> u32 {
        self.fillers
            .saturating_add(self.corrections)
            .saturating_add(self.dictionary)
            .saturating_add(self.snippets)
    }

    pub fn is_zero(&self) -> bool {
        self.fillers == 0 && self.corrections == 0 && self.dictionary == 0 && self.snippets == 0
    }
}

/// Preferred backend for local LLM cleanup, transforms, and meeting Q&A.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum LocalAiBackend {
    #[default]
    Auto,
    BuiltIn,
    Ollama,
}

#[allow(dead_code)]
impl LocalAiBackend {
    pub const ALL: [Self; 3] = [Self::Auto, Self::BuiltIn, Self::Ollama];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic (Built-in, then Ollama)",
            Self::BuiltIn => "Built-in local AI",
            Self::Ollama => "Ollama",
        }
    }
}

fn validate_cloud_model_id(
    model: &str,
    label: &str,
    required_prefix: Option<&str>,
    example: &str,
) -> Result<String, String> {
    let trimmed = model.trim();
    if trimmed.is_empty() {
        return Err(format!("{label} model cannot be empty."));
    }
    if trimmed.len() > 128 {
        return Err(format!(
            "{label} model identifier is too long (maximum 128 characters)."
        ));
    }
    if trimmed == "."
        || trimmed == ".."
        || trimmed.starts_with('.')
        || trimmed.ends_with('.')
        || trimmed.contains("..")
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(format!(
            "{label} model identifier may only contain ASCII letters, digits, '-', '_', and '.'."
        ));
    }
    if let Some(prefix) = required_prefix {
        let lower = trimmed.to_ascii_lowercase();
        let Some(suffix) = lower.strip_prefix(prefix) else {
            return Err(format!(
                "{label} model identifier must start with \"{prefix}\"."
            ));
        };
        if !suffix.bytes().any(|b| b.is_ascii_alphanumeric()) {
            return Err(format!(
                "Enter a complete {label} model identifier (for example, {example})."
            ));
        }
    }
    Ok(trimmed.to_owned())
}

pub fn validate_claude_model(model: &str) -> Result<String, String> {
    validate_cloud_model_id(model, "Claude", Some("claude-"), "claude-haiku-5-5")
}

pub fn validate_openai_model(model: &str) -> Result<String, String> {
    validate_cloud_model_id(model, "OpenAI", None, "gpt-6.1-terra")
}

pub fn validate_gemini_model(model: &str) -> Result<String, String> {
    validate_cloud_model_id(model, "Gemini", Some("gemini-"), "gemini-3.5-flash-lite")
}

pub fn data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            let dir = PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("Draftr");
            let _ = std::fs::create_dir_all(&dir);
            return dir;
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
            let dir = PathBuf::from(xdg).join("Draftr");
            let _ = std::fs::create_dir_all(&dir);
            return dir;
        }
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            let dir = PathBuf::from(home).join(".local").join("share").join("Draftr");
            let _ = std::fs::create_dir_all(&dir);
            return dir;
        }
    }
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("Draftr");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn find_exe_in_dirs(exe_name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    dirs.iter()
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(exe_name))
        .find(|candidate| candidate.is_file())
}

pub fn find_system_exe(exe_name: &str) -> Option<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(target_os = "macos")]
    {
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
    }
    if let Some(path_env) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path_env));
    }
    find_exe_in_dirs(exe_name, &dirs)
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hotkey {
    RightCtrl,
    RightShift,
    RightAlt,
    Pause,
    ScrollLock,
    RightCommand,
    FnKey,
    LeftCtrl,
}

impl Hotkey {
    pub const ALL: [Hotkey; 5] = [Hotkey::RightCtrl, Hotkey::RightShift, Hotkey::RightAlt, Hotkey::Pause, Hotkey::ScrollLock];
    #[cfg(target_os = "macos")]
    pub const MAC_ALL: [Hotkey; 5] = [
        Hotkey::RightAlt,
        Hotkey::RightCommand,
        Hotkey::RightShift,
        Hotkey::FnKey,
        Hotkey::LeftCtrl,
    ];

    pub fn platform_all() -> &'static [Hotkey] {
        #[cfg(target_os = "macos")]
        {
            &Self::MAC_ALL
        }
        #[cfg(not(target_os = "macos"))]
        {
            &Self::ALL
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Hotkey::RightCtrl => "ctrl_r",
            Hotkey::RightShift => "shift_r",
            Hotkey::RightAlt => "alt_r",
            Hotkey::Pause => "pause",
            Hotkey::ScrollLock => "scroll_lock",
            Hotkey::RightCommand => "cmd_r",
            Hotkey::FnKey => "fn_key",
            Hotkey::LeftCtrl => "ctrl_l",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Hotkey::RightCtrl => "Right Ctrl",
            Hotkey::RightShift => "Right Shift",
            Hotkey::RightAlt => {
                if cfg!(target_os = "macos") {
                    "Right Option (\u{2325})"
                } else {
                    "Right Alt"
                }
            }
            Hotkey::Pause => "Pause",
            Hotkey::ScrollLock => "Scroll Lock",
            Hotkey::RightCommand => "Right Command (\u{2318})",
            Hotkey::FnKey => "Fn / Globe",
            Hotkey::LeftCtrl => "Left Control (\u{2303})",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    Tighten,
    Clean,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum SpeechChoice {
    Auto,
    Transcribe,
    WhisperCli,
    AppleSpeech,
    Qwen3Asr,
}

impl SpeechChoice {
    pub fn label(self) -> &'static str {
        match self {
            SpeechChoice::Auto => "Automatic",
            SpeechChoice::Transcribe => "transcribe.cpp speech engine",
            SpeechChoice::WhisperCli => "whisper.cpp program",
            SpeechChoice::AppleSpeech => "Apple SpeechAnalyzer",
            SpeechChoice::Qwen3Asr => "Qwen3-ASR 0.6B",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PromptTarget {
    #[default]
    Auto,
    ClaudeCode,
    General,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum PromptProvider {
    #[default]
    Local,
    Anthropic,
    OpenAi,
    Gemini,
}

impl PromptProvider {
    pub const ALL: [Self; 4] = [Self::Local, Self::Anthropic, Self::OpenAi, Self::Gemini];

    pub fn id(self) -> &'static str {
        match self { Self::Local => "local", Self::Anthropic => "anthropic", Self::OpenAi => "openai", Self::Gemini => "gemini" }
    }

    pub fn label(self) -> &'static str {
        match self { Self::Local => "Local model", Self::Anthropic => "Claude", Self::OpenAi => "OpenAI", Self::Gemini => "Gemini" }
    }

    pub fn keys(self) -> &'static [&'static str] {
        match self {
            Self::Local => &[], Self::Anthropic => &["ANTHROPIC_API_KEY"], Self::OpenAi => &["OPENAI_API_KEY"],
            Self::Gemini => &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
        }
    }

    pub fn model_for_settings<'a>(self, local: &'a str, settings: &'a Settings) -> &'a str {
        match self {
            Self::Local => local,
            Self::Anthropic => &settings.claude_model,
            Self::OpenAi => &settings.openai_model,
            Self::Gemini => &settings.gemini_model,
        }
    }
}

impl PromptTarget {
    pub fn label(self) -> &'static str {
        match self {
            PromptTarget::Auto => "Auto (detect from draft)",
            PromptTarget::ClaudeCode => "Coding agent",
            PromptTarget::General => "General AI",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum ZonosVoiceStyle {
    #[default]
    Natural,
    Upbeat,
    Calm,
}

impl ZonosVoiceStyle {
    pub const ALL: [Self; 3] = [Self::Natural, Self::Upbeat, Self::Calm];

    pub fn label(self) -> &'static str {
        match self {
            Self::Natural => "Natural",
            Self::Upbeat => "Upbeat",
            Self::Calm => "Calm",
        }
    }

    pub fn tooltip(self) -> &'static str {
        match self {
            Self::Natural => "Balanced, expressive delivery using the voice's natural cadence.",
            Self::Upbeat => "Brighter, livelier energy and slightly faster pace.",
            Self::Calm => "Softer, steadier tone for relaxed answers.",
        }
    }
}

pub fn default_zonos_speed() -> f32 {
    1.0
}

pub fn clamp_zonos_speed(v: f32) -> f32 {
    if !v.is_finite() {
        return 1.0;
    }
    ((v.clamp(0.75, 1.40) * 20.0).round() / 20.0).clamp(0.75, 1.40)
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Destination {
    LastApp,
    Workspace,
}

impl Destination {
    pub fn label(self) -> &'static str {
        match self {
            Destination::LastApp => "Type into the app I was using",
            Destination::Workspace => "Add to my Prompt Lab draft",
        }
    }
    #[allow(dead_code)]
    pub fn short(self) -> &'static str {
        match self {
            Destination::LastApp => "Into last app",
            Destination::Workspace => "Into Prompt Lab",
        }
    }
}

const fn default_smart_taps() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub hotkey: Hotkey,
    #[serde(default = "default_smart_taps")]
    pub smart_taps: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registered_hotkey: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clean_hotkey: Option<String>,
    pub command_hotkey: Option<Hotkey>,
    #[serde(default)]
    pub assistant_hotkey: Option<Hotkey>,
    #[serde(default)]
    pub assistant_provider: PromptProvider,
    #[serde(default)]
    pub assistant_live_mode: bool,
    #[serde(default)]
    pub assistant_live_model: String,
    #[serde(default)]
    pub assistant_live_voice: String,
    #[serde(default)]
    pub assistant_live_voice_hint: String,
    #[serde(default)]
    pub assistant_local_model: String,
    #[serde(default)]
    pub assistant_capture_full_screen: bool,
    #[serde(default = "default_assistant_lantern_seconds")]
    pub assistant_lantern_seconds: u8,
    #[serde(default = "default_true")]
    pub assistant_speak_reply: bool,
    #[serde(default)]
    pub assistant_use_elevenlabs: bool,
    #[serde(default)]
    pub assistant_use_zonos: bool,
    #[serde(default)]
    pub assistant_zonos_url: String,
    #[serde(default)]
    pub assistant_zonos_voice: String,
    #[serde(default)]
    pub assistant_zonos_style: ZonosVoiceStyle,
    #[serde(default = "default_zonos_speed")]
    pub assistant_zonos_speed: f32,
    #[serde(default)]
    pub assistant_windows_voice: String,
    #[serde(default)]
    pub assistant_elevenlabs_voice: String,
    #[serde(default)]
    pub assistant_elevenlabs_voice_name: String,
    pub microphone: String,
    pub destination: Destination,
    pub sounds: bool,
    pub floating_card: bool,
    /// Move aside and return like 1.18. Off means drag only.
    pub lantern_dodge: bool,
    /// Show partial words in the Dictate workspace while speaking.
    pub live_preview: bool,
    pub restore_clipboard: bool,
    pub quiet_mode: bool,
    #[serde(default)]
    pub auto_pause_media: bool,
    #[serde(default = "default_true")]
    pub auto_resume_media: bool,

    pub speech_engine: SpeechChoice,
    pub transcribe_dir: String,
    pub speech_model: String,
    pub whisper_cli: String,
    pub whisper_model: String,
    pub speech_threads: i32,
    #[serde(default = "default_speech_language")]
    pub speech_language: String,

    pub cleanup: bool,
    pub style: Style,
    pub ollama_url: String,
    pub local_model: String,
    pub vocab: String,
    /// Suggested words the person dismissed (original: learned.json "dismissed").
    pub vocab_dismissed: Vec<String>,
    pub snippets: Vec<crate::snippets::Snippet>,
    /// Privacy-safe SHA-256 fingerprints of dismissed local repeated-phrase snippet suggestions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dismissed_snippet_phrases: Vec<String>,
    pub auto_app_tone: bool,
    pub app_tone_rules: Vec<crate::app_tone::AppToneRule>,

    pub cloud_enabled: bool,
    pub claude_model: String,
    #[serde(default = "default_openai_model", deserialize_with = "read_openai_model")]
    pub openai_model: String,
    #[serde(default = "default_gemini_model")]
    pub gemini_model: String,
    pub prompt_engine: PromptProvider,
    pub prompt_judge: PromptProvider,
    pub engine_local_model: String,
    pub judge_local_model: String,
    pub prompt_target: PromptTarget,
    pub auto_check_updates: bool,
    pub learn: bool,

    pub theme: ThemeId,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub high_contrast: bool,
    pub layout: LayoutId,
    pub zoom: f32,

    #[serde(default)]
    pub sidebar_collapsed: bool,
    #[serde(default)]
    pub local_ai_backend: LocalAiBackend,
    #[serde(default = "default_local_ai_model_id")]
    pub local_ai_model_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rewrite_ai_model_override: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meetings_ai_model_override: Option<String>,
    #[serde(default = "default_local_ai_idle_unload_secs")]
    pub local_ai_idle_unload_secs: u64,
    #[serde(default)]
    pub exclude_from_capture: bool,
    #[serde(default = "default_true")]
    pub call_auto_detect: bool,
    #[serde(default = "default_true")]
    pub vibe_coding_enabled: bool,
    #[serde(default)]
    pub vibe_coding_roots: Vec<String>,
    #[serde(default = "default_true")]
    pub auto_learn_edits: bool,
    #[serde(default)]
    pub mcp_allow_writes: bool,
    #[serde(default)]
    pub deeplink_registered: bool,
    #[serde(default)]
    pub dismissed_banners: Vec<String>,
    #[serde(default)]
    pub checklist_completed: Vec<String>,
    #[serde(default)]
    pub checklist_skipped: Vec<String>,
    #[serde(default)]
    pub checklist_dismissed: bool,
    #[serde(default)]
    pub stacked_messages: bool,
    #[serde(default)]
    pub creator_mode: bool,
    #[serde(default = "default_sound_pack")]
    pub sound_pack: String,
    #[serde(default)]
    pub lantern_style: crate::lantern_style::LanternStyle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_prism_lantern_style: Option<crate::lantern_style::LanternStyle>,
    /// Original, Command deck or the Line. Never touches `theme`, `layout`, `lantern_style` or `sound_pack`.
    #[serde(default, skip_serializing_if = "is_default")]
    pub look: crate::look_style::Look,
    #[serde(default, skip_serializing_if = "is_default")]
    pub look_shade: crate::look_style::LookShade,
    /// The redesigns' own pages, or the ones Original has. Original ignores it.
    #[serde(default, skip_serializing_if = "is_default")]
    pub look_pages: crate::look_style::LookPages,
    /// Play the look's own recordings instead of `sound_pack`.
    #[serde(default = "default_true", skip_serializing_if = "Clone::clone")]
    pub look_sounds: bool,
    /// Picking a look turned High contrast off, so returning to Original turns it on again.
    #[serde(default, skip_serializing_if = "is_default")]
    pub look_replaced_high_contrast: bool,
    #[serde(default)]
    pub dictation_only: bool,
    #[serde(default)]
    pub mode_chosen: bool,
    #[serde(default)]
    pub start_minimized_to_tray: bool,
    #[serde(default)]
    pub last_seen_version: String,
    #[serde(default)]
    pub lab_recent_folders: Vec<String>,
    #[serde(default = "default_true")]
    pub toolbox_enabled: bool,
    #[serde(default)]
    pub toolbox_file_path: String,
    /// Set when CLI/MCP creates `settings.json` before the user has ever launched the Draftr GUI,
    /// so the first GUI launch still presents the Mode Picker.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pending_first_gui_launch: bool,
    /// A new user has not yet chosen Continue on the first-launch privacy notice. Saved, so closing
    /// Draftr early shows the notice again before the launch update check may run.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub privacy_notice_pending: bool,
    /// A new user has not finished the first launch. Saved, so it carries on after an early quit.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub first_launch_pending: bool,
    /// Someone without a speech model chose "Not now", so the setup doesn't open by itself at launch.
    /// The talk key and the button on Home still open it. Starting a download takes this back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub speech_setup_declined: bool,
    /// "Not now" on a Mac's missing permission. Home keeps one line about it, and Draftr doesn't
    /// ask macOS by itself. Any change to the permissions takes this back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub permission_notice_hidden: bool,
    #[serde(flatten)]
    pub extra_fields: serde_json::Map<String, serde_json::Value>,
}

impl Settings {
    /// True when the High Contrast Accessibility override is active (either via the dedicated
    /// `high_contrast` toggle or a legacy saved `"theme": "HighContrast"` setting).
    #[allow(dead_code)]
    pub fn is_high_contrast(&self) -> bool {
        self.high_contrast || self.theme == ThemeId::HighContrast
    }

    /// Active theme taking the Accessibility High Contrast override into account while
    /// keeping the user's underlying 1-of-8 theme preserved in `self.theme`.
    #[allow(dead_code, clippy::clone_on_copy)] // draftr-cli's ThemeId shim is Clone (Cow), not Copy
    pub fn effective_theme(&self) -> ThemeId {
        if self.is_high_contrast() {
            ThemeId::HighContrast
        } else {
            self.theme.clone()
        }
    }

    /// The look on screen. High contrast always shows Original, and the saved look is kept for later.
    #[allow(dead_code)]
    pub fn effective_look(&self) -> crate::look_style::Look {
        if self.is_high_contrast() {
            crate::look_style::Look::Original
        } else {
            self.look
        }
    }

    /// True when pages use the arrangement drawn for the redesigns.
    #[allow(dead_code)]
    pub fn new_pages(&self) -> bool {
        self.look_pages == crate::look_style::LookPages::New
            && self.effective_look() != crate::look_style::Look::Original
    }

    /// Clone settings with any optional per-window Rewrite AI model override applied.
    pub fn with_rewrite_ai_override(&self) -> Self {
        let mut s = self.clone();
        if let Some(id) = self
            .rewrite_ai_model_override
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            s.local_ai_backend = LocalAiBackend::BuiltIn;
            s.local_ai_model_id = id.to_owned();
        }
        s
    }

    /// Clone settings with any optional per-window Meetings AI model override applied.
    pub fn with_meetings_ai_override(&self) -> Self {
        let mut s = self.clone();
        if let Some(id) = self
            .meetings_ai_model_override
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            s.local_ai_backend = LocalAiBackend::BuiltIn;
            s.local_ai_model_id = id.to_owned();
        }
        s
    }

    /// Effective dictation destination, forcing `LastApp` in Dictation Only mode.
    pub fn effective_destination(&self) -> Destination {
        if self.dictation_only {
            Destination::LastApp
        } else {
            self.destination
        }
    }

    /// Effective call auto-detection setting, disabled in Dictation Only mode.
    pub fn effective_call_auto_detect(&self) -> bool {
        !self.dictation_only && self.call_auto_detect
    }

    /// Effective vibe-coding setting, disabled in Dictation Only mode.
    pub fn effective_vibe_coding(&self) -> bool {
        !self.dictation_only && self.vibe_coding_enabled
    }

    /// Effective Toolbox setting, disabled in Dictation Only mode or when no file path is configured.
    pub fn effective_toolbox(&self) -> bool {
        !self.dictation_only
            && self.toolbox_enabled
            && !self.toolbox_file_path.trim().is_empty()
    }

    /// Effective Command Mode hotkey, suppressed in Dictation Only mode while keeping the saved choice.
    pub fn effective_command_hotkey(&self) -> Option<Hotkey> {
        if self.dictation_only {
            None
        } else {
            self.command_hotkey
        }
    }

    /// Effective Screen Assistant hotkey, suppressed in Dictation Only mode while keeping the saved choice.
    pub fn effective_assistant_hotkey(&self) -> Option<Hotkey> {
        if self.dictation_only {
            None
        } else {
            self.assistant_hotkey
        }
    }

    /// Canonical identifier for the primary Dictate & Paste hotkey (`registered_hotkey` or `hotkey`).
    pub fn primary_hotkey_id(&self) -> String {
        self.registered_hotkey
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(str::trim)
            .map(str::to_owned)
            .unwrap_or_else(|| self.hotkey.id().to_owned())
    }
}

pub const PARAKEET_REVISION: &str = "7e948f21b7bdbac698d3318db9d350f1096f3b6c";
pub const CURRENT_TRANSCRIBE_DIR_NAME: &str = "transcribe-0.6.0-cpu-vulkan";
pub const LEGACY_TRANSCRIBE_DIR_NAME: &str = "transcribe-0.4.2-cpu-vulkan";
pub const TRANSCRIBE_V060_VERSION: &str = "0.6.0";
pub const TRANSCRIBE_V060_HEADER_HASH: &str = "bbf5386cbd965136";

/// Folder of the running program (where a packaged copy keeps its runtime and model).
pub fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf()))
}

/// Managed `%LOCALAPPDATA%\Draftr\runtimes\transcribe-0.6.0-cpu-vulkan` directory.
pub fn managed_transcribe_runtime_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default();
    base.join("Draftr").join("runtimes").join(CURRENT_TRANSCRIBE_DIR_NAME)
}

/// Returns `true` when `path` is empty (default) or one of Draftr's own default bundled or managed
/// runtime folders (including `0.4.2` auto-persisted into older `settings.json` files), so it never
/// shadows `0.6.0` or blocks the v0.6.0 upgrade prompt.
pub fn is_legacy_or_default_transcribe_dir(path: &Path) -> bool {
    let exe = exe_dir();
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    is_legacy_or_default_transcribe_dir_in(path, exe.as_deref(), local.as_deref())
}

fn is_legacy_or_default_transcribe_dir_in(
    path: &Path,
    exe: Option<&Path>,
    local_appdata: Option<&Path>,
) -> bool {
    let trimmed = path.to_string_lossy();
    let trimmed = trimmed.trim();
    if trimmed.is_empty() {
        return true;
    }
    let norm_path = Path::new(trimmed);
    for name in [CURRENT_TRANSCRIBE_DIR_NAME, LEGACY_TRANSCRIBE_DIR_NAME] {
        if let Some(e) = exe {
            if same_path(norm_path, &e.join("runtime").join(name)) {
                return true;
            }
        }
        if let Some(l) = local_appdata {
            if same_path(norm_path, &l.join("Draftr").join("runtimes").join(name)) {
                return true;
            }
        }
    }
    // Also recognize older auto-persisted Draftr `runtimes\transcribe-0.4.2-cpu-vulkan` or
    // `runtime\transcribe-0.4.2-cpu-vulkan` paths across moved/renamed portable installs.
    if let (Some(leaf), Some(parent_name)) = (
        norm_path.file_name().and_then(|n| n.to_str()),
        norm_path.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()),
    ) {
        if (leaf.eq_ignore_ascii_case(LEGACY_TRANSCRIBE_DIR_NAME)
            || leaf.eq_ignore_ascii_case(CURRENT_TRANSCRIBE_DIR_NAME))
            && (parent_name.eq_ignore_ascii_case("runtimes")
                || parent_name.eq_ignore_ascii_case("runtime"))
        {
            return true;
        }
    }
    false
}

/// Reads `(version, header_hash)` from `<dir>\contract.json` (`<= 4 KiB`) without spawning any DLL/process.
pub fn read_transcribe_contract(dir: &Path) -> Option<(String, String)> {
    let path = dir.join("contract.json");
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > 4096 {
        return None;
    }
    let raw = std::fs::read_to_string(&path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let ver = val.get("version")?.as_str()?.trim().to_owned();
    let hash = val.get("header_hash")?.as_str()?.trim().to_owned();
    if ver.is_empty() || hash.is_empty() {
        return None;
    }
    Some((ver, hash))
}

/// Returns `true` when `dir` holds a verified `transcribe.dll` v0.6.0 bundle.
pub fn is_verified_v060_transcribe_dir(dir: &Path) -> bool {
    dir.join("transcribe.dll").is_file()
        && read_transcribe_contract(dir)
            .is_some_and(|(v, h)| v == TRANSCRIBE_V060_VERSION && h == TRANSCRIBE_V060_HEADER_HASH)
}

/// Returns `true` when the active effective `transcribe.dll` runtime is verified v0.6.0.
pub fn transcribe_v060_installed(settings: &Settings) -> bool {
    let dir = effective_transcribe_dir(&settings.transcribe_dir);
    is_verified_v060_transcribe_dir(&dir)
}

/// Pure helper for testing & resolving the active `transcribe.dll` directory.
/// Honors genuine user custom overrides while preferring `0.6.0` over legacy auto-saved `0.4.2` defaults.
pub fn resolve_effective_transcribe_dir(
    configured: &str,
    exe: Option<&Path>,
    local_appdata: Option<&Path>,
) -> PathBuf {
    let trimmed = configured.trim();
    if !trimmed.is_empty() && !is_disallowed_network_or_device_path(trimmed) {
        let c = PathBuf::from(trimmed);
        let chosen = !is_legacy_or_default_transcribe_dir_in(&c, exe, local_appdata);
        if chosen && c.join("transcribe.dll").is_file() {
            return c;
        }
    }
    let v060_candidates: [Option<PathBuf>; 2] = [
        exe.map(|e| e.join("runtime").join(CURRENT_TRANSCRIBE_DIR_NAME)),
        local_appdata.map(|l| l.join("Draftr").join("runtimes").join(CURRENT_TRANSCRIBE_DIR_NAME)),
    ];
    for cand in v060_candidates.into_iter().flatten() {
        if is_verified_v060_transcribe_dir(&cand) {
            return cand;
        }
    }
    let legacy_candidates: [Option<PathBuf>; 2] = [
        exe.map(|e| e.join("runtime").join(LEGACY_TRANSCRIBE_DIR_NAME)),
        local_appdata.map(|l| l.join("Draftr").join("runtimes").join(LEGACY_TRANSCRIBE_DIR_NAME)),
    ];
    for cand in legacy_candidates.into_iter().flatten() {
        if cand.join("transcribe.dll").is_file() {
            return cand;
        }
    }
    local_appdata
        .map(|l| l.join("Draftr").join("runtimes").join(CURRENT_TRANSCRIBE_DIR_NAME))
        .unwrap_or_else(managed_transcribe_runtime_dir)
}

/// The speech model packaged with new Windows downloads.
pub const COHERE_FILE: &str = "cohere-transcribe-2.0-nano-Q8_0.gguf";
/// The speech model packaged up to 1.29.1, now an optional download.
pub const PARAKEET_FILE: &str = "parakeet-unified-en-0.6b-Q8_0.gguf";
/// Other models that Draftr downloads and that run on the same engine, in the order they are tried
/// when nothing else is there.
pub const OTHER_DOWNLOADED_FILES: [&str; 3] = [COHERE_FILE, "parakeet-ultra-Q8_0.gguf", "Qwen3-ASR-1.7B-Q5_K_M.gguf"];

/// `<exe>\models`, where the packaged speech model lives.
pub fn packaged_models_dir() -> Option<PathBuf> {
    exe_dir().map(|dir| dir.join("models"))
}

fn downloaded_speech_models_dir() -> PathBuf {
    data_dir().join("models").join("speech")
}

/// The file the person chose, when it is there and safe to open.
fn chosen_speech_model(configured: &str, cached: &Path) -> Option<PathBuf> {
    let trimmed = configured.trim();
    if trimmed.is_empty() || is_disallowed_network_or_device_path(trimmed) {
        return None;
    }
    let chosen = PathBuf::from(trimmed);
    (!same_path(&chosen, cached) && chosen.is_file()).then_some(chosen)
}

/// Parakeet comes before Cohere, so a folder that already has it keeps working as before an
/// update, and choosing Parakeet in Settings (which clears `configured`) finds it.
fn pick_speech_model(configured: &str, packaged: Option<&Path>, downloaded: &Path, cached: &Path) -> PathBuf {
    if let Some(chosen) = chosen_speech_model(configured, cached) {
        return chosen;
    }
    let folders = || packaged.into_iter().chain([downloaded]);
    let found = |dir: &Path, name: &str| Some(dir.join(name)).filter(|file| file.is_file());
    let trimmed = configured.trim();
    if !is_disallowed_network_or_device_path(trimmed) {
        // The app folder may have moved. Look for the same model before choosing another.
        let name = trimmed.rsplit(['\\', '/']).next().unwrap_or("");
        if name.to_ascii_lowercase().ends_with(".gguf") {
            if let Some(file) = folders().find_map(|dir| found(dir, name)) {
                return file;
            }
        }
    }
    folders()
        .find_map(|dir| found(dir, PARAKEET_FILE))
        .or_else(|| (same_path(Path::new(trimmed), cached) && cached.is_file()).then(|| cached.to_path_buf()))
        .or_else(|| packaged.and_then(|dir| found(dir, COHERE_FILE)))
        .or_else(|| cached.is_file().then(|| cached.to_path_buf()))
        // Draftr came without a model, and closed before the choice for this one was saved.
        .or_else(|| OTHER_DOWNLOADED_FILES.iter().find_map(|name| found(downloaded, name)))
        .unwrap_or_else(|| cached.to_path_buf())
}

/// Where Parakeet itself is: a Parakeet file the person chose, else a packaged, downloaded or
/// cached copy. The result may not exist.
pub fn parakeet_model(custom: &str) -> PathBuf {
    let cached = PathBuf::from(cached_speech_model());
    chosen_speech_model(custom, &cached).unwrap_or_else(|| {
        packaged_models_dir()
            .into_iter()
            .chain([downloaded_speech_models_dir()])
            .map(|dir| dir.join(PARAKEET_FILE))
            .find(|file| file.is_file())
            .unwrap_or(cached)
    })
}

/// Returns `true` for UNC network shares (`\\server\share`, `//server/share`, `\/...`, `/\...`,
/// `\\?\UNC\...`) and raw device paths (`\\.\...`) so local-only readers never trigger SMB probes.
pub fn is_disallowed_network_or_device_path(raw: &str) -> bool {
    let norm = raw.trim().replace('/', "\\");
    if let Some(rest) = norm.strip_prefix(r"\\") {
        if let Some(after_q) = rest.strip_prefix(r"?\") {
            if after_q.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("unc\\")) {
                return true;
            }
            let bytes = after_q.as_bytes();
            return !(bytes.len() >= 3
                && bytes[0].is_ascii_alphabetic()
                && bytes[1] == b':'
                && bytes[2] == b'\\');
        }
        return true;
    }
    false
}

/// The runtime folder to use: a genuine custom folder the person chose (with transcribe.dll),
/// else the newest available `0.6.0` copy (bundled or managed), else legacy `0.4.2` fallback.
pub fn effective_transcribe_dir(configured: &str) -> PathBuf {
    let exe = exe_dir();
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    resolve_effective_transcribe_dir(configured, exe.as_deref(), local.as_deref())
}

/// The model file to use: one the person chose, else a packaged or downloaded copy, else the cache.
pub fn effective_speech_model(configured: &str) -> PathBuf {
    pick_speech_model(
        configured,
        packaged_models_dir().as_deref(),
        &downloaded_speech_models_dir(),
        &PathBuf::from(cached_speech_model()),
    )
}

fn same_path(a: &std::path::Path, b: &std::path::Path) -> bool {
    let norm = |p: &std::path::Path| p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase().replace('/', "\\");
    norm(a) == norm(b)
}

pub fn default_transcribe_dir() -> String {
    let exe = exe_dir();
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    resolve_effective_transcribe_dir("", exe.as_deref(), local.as_deref())
        .to_string_lossy()
        .into_owned()
}

pub fn default_speech_model() -> String {
    effective_speech_model("").to_string_lossy().into_owned()
}

fn cached_speech_model() -> String {
    #[cfg(unix)]
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    #[cfg(not(unix))]
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
    home.join(".cache")
        .join("huggingface")
        .join("hub")
        .join("models--handy-computer--parakeet-unified-en-0.6b-gguf")
        .join("snapshots")
        .join(PARAKEET_REVISION)
        .join(PARAKEET_FILE)
        .to_string_lossy()
        .into_owned()
}

#[cfg(target_os = "macos")]
pub(crate) fn apple_perf_core_count() -> Option<i32> {
    let mut count: i32 = 0;
    let mut size = std::mem::size_of::<i32>();
    let rc = unsafe {
        libc::sysctlbyname(
            c"hw.perflevel0.physicalcpu".as_ptr(),
            (&mut count as *mut i32).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (rc == 0 && count >= 1).then_some(count)
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn apple_perf_core_count() -> Option<i32> {
    None
}

fn default_speech_threads() -> i32 {
    if let Some(perf) = apple_perf_core_count() {
        return perf.clamp(1, 8);
    }
    let logical = std::thread::available_parallelism().map_or(4, |n| n.get() as i32).max(1);
    (logical / 2).clamp(1, 8).max(logical.min(4))
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            schema_version: CURRENT_SCHEMA_VERSION,
            hotkey: if cfg!(target_os = "macos") {
                Hotkey::RightAlt
            } else {
                Hotkey::RightCtrl
            },
            smart_taps: true,
            registered_hotkey: None,
            clean_hotkey: None,
            command_hotkey: None,
            assistant_hotkey: None,
            assistant_provider: PromptProvider::Local,
            assistant_live_mode: false,
            assistant_live_model: String::new(),
            assistant_live_voice: String::new(),
            assistant_live_voice_hint: String::new(),
            assistant_local_model: String::new(),
            assistant_capture_full_screen: false,
            assistant_lantern_seconds: default_assistant_lantern_seconds(),
            assistant_speak_reply: true,
            assistant_use_elevenlabs: false,
            assistant_use_zonos: false,
            assistant_zonos_url: String::new(),
            assistant_zonos_voice: String::new(),
            assistant_zonos_style: ZonosVoiceStyle::Natural,
            assistant_zonos_speed: default_zonos_speed(),
            assistant_windows_voice: String::new(),
            assistant_elevenlabs_voice: String::new(),
            assistant_elevenlabs_voice_name: String::new(),
            microphone: String::new(),
            destination: Destination::LastApp,
            sounds: true,
            floating_card: true,
            lantern_dodge: false,
            live_preview: true,
            restore_clipboard: true,
            quiet_mode: false,
            auto_pause_media: false,
            auto_resume_media: true,
            speech_engine: SpeechChoice::Auto,
            transcribe_dir: default_transcribe_dir(),
            speech_model: default_speech_model(),
            whisper_cli: String::new(),
            whisper_model: String::new(),
            speech_threads: default_speech_threads(),
            speech_language: default_speech_language(),
            cleanup: true,
            style: Style::Tighten,
            ollama_url: "http://127.0.0.1:11434".into(),
            local_model: "qwen2.5:7b".into(),
            vocab: String::new(),
            vocab_dismissed: Vec::new(),
            snippets: Vec::new(),
            dismissed_snippet_phrases: Vec::new(),
            auto_app_tone: true,
            app_tone_rules: Vec::new(),
            cloud_enabled: false,
            claude_model: "claude-haiku-5-5".into(),
            openai_model: default_openai_model(),
            gemini_model: default_gemini_model(),
            prompt_engine: PromptProvider::Local,
            prompt_judge: PromptProvider::Local,
            engine_local_model: String::new(),
            judge_local_model: String::new(),
            prompt_target: PromptTarget::Auto,
            auto_check_updates: true,
            learn: true,
            theme: ThemeId::MidnightBeacon,
            high_contrast: false,
            layout: LayoutId::Sidebar,
            zoom: 1.0,
            sidebar_collapsed: false,
            local_ai_backend: LocalAiBackend::Auto,
            local_ai_model_id: default_local_ai_model_id(),
            rewrite_ai_model_override: None,
            meetings_ai_model_override: None,
            local_ai_idle_unload_secs: default_local_ai_idle_unload_secs(),
            exclude_from_capture: false,
            call_auto_detect: true,
            vibe_coding_enabled: true,
            vibe_coding_roots: Vec::new(),
            auto_learn_edits: true,
            mcp_allow_writes: false,
            deeplink_registered: false,
            dismissed_banners: Vec::new(),
            checklist_completed: Vec::new(),
            checklist_skipped: Vec::new(),
            checklist_dismissed: false,
            stacked_messages: false,
            creator_mode: false,
            sound_pack: default_sound_pack(),
            lantern_style: crate::lantern_style::LanternStyle::default(),
            pre_prism_lantern_style: None,
            look: crate::look_style::Look::Original,
            look_shade: crate::look_style::LookShade::Auto,
            look_pages: crate::look_style::LookPages::New,
            look_sounds: true,
            look_replaced_high_contrast: false,
            dictation_only: false,
            mode_chosen: false,
            start_minimized_to_tray: false,
            last_seen_version: String::new(),
            lab_recent_folders: Vec::new(),
            toolbox_enabled: true,
            toolbox_file_path: String::new(),
            pending_first_gui_launch: false,
            privacy_notice_pending: false,
            first_launch_pending: false,
            speech_setup_declined: false,
            permission_notice_hidden: false,
            extra_fields: serde_json::Map::new(),
        }
    }
}

pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let tmp = path.with_extension(format!("{}.{}.tmp", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let mut f = std::fs::File::create_new(&tmp)?;
    let written = (|| {
        f.write_all(bytes)?;
        f.sync_all()
    })();
    drop(f);
    let result = written.and_then(|()| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

fn quarantine_corrupt_file(path: &Path) -> std::io::Result<PathBuf> {
    let (_, unix) = now_stamp();
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "data.json".into());
    for attempt in 0..100u32 {
        let candidate_name = if attempt == 0 {
            format!("{file_name}.corrupt.{unix}")
        } else {
            format!("{file_name}.corrupt.{unix}.{attempt}")
        };
        let candidate = path.with_file_name(candidate_name);
        if !candidate.exists() {
            std::fs::rename(path, &candidate)?;
            return Ok(candidate);
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "Could not allocate quarantine filename",
    ))
}

fn load_json_with_quarantine_ex<T>(
    path: &Path,
    label: &str,
    parse: impl FnOnce(&str) -> Result<T, serde_json::Error>,
    default: impl FnOnce() -> T,
) -> (T, Option<String>, bool) {
    let mut raw = None;
    let mut last_err = None;
    for attempt in 0..3 {
        match std::fs::read(path) {
            Ok(bytes) => {
                raw = Some(bytes);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return (default(), None, false);
            }
            Err(e) => {
                last_err = Some(e);
                if attempt < 2 {
                    std::thread::sleep(std::time::Duration::from_millis(30));
                }
            }
        }
    }
    let Some(raw) = raw else {
        let e = last_err.expect("read error");
        return (
            default(),
            Some(format!(
                "Could not read {label} ({e}). Using defaults in read-only mode so your saved file is not overwritten."
            )),
            true,
        );
    };
    // Text saved in another encoding never becomes readable by waiting, unlike a locked file.
    let parsed = match std::str::from_utf8(&raw) {
        Ok(text) if text.trim().is_empty() => return (default(), None, false),
        Ok(text) => parse(text).map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    };
    match parsed {
        Ok(value) => (value, None, false),
        Err(parse_err) => {
            let (warning, read_only) = match quarantine_corrupt_file(path) {
                Ok(backup) => {
                    let backup_name = backup
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| backup.display().to_string());
                    (
                        format!(
                            "Your saved {label} file was unreadable ({parse_err}) and was moved to {backup_name}. Using defaults."
                        ),
                        false,
                    )
                }
                Err(rename_err) => (
                    format!(
                        "Your saved {label} file was unreadable ({parse_err}) and could not be quarantined ({rename_err}). Using defaults in read-only mode."
                    ),
                    true,
                ),
            };
            (default(), Some(warning), read_only)
        }
    }
}

pub(crate) fn load_json_with_quarantine<T>(
    path: &Path,
    label: &str,
    parse: impl FnOnce(&str) -> Result<T, serde_json::Error>,
    default: impl FnOnce() -> T,
) -> (T, Option<String>) {
    let (v, warn, _) = load_json_with_quarantine_ex(path, label, parse, default);
    (v, warn)
}

/// Try a read three times in 60 ms, because another program may hold the file for a moment.
pub(crate) fn read_with_retry<T>(mut read: impl FnMut() -> Result<T, String>) -> Result<T, String> {
    for _ in 0..2 {
        if let Ok(value) = read() {
            return Ok(value);
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    read()
}

#[derive(Debug)]
pub struct SettingsLoadOutcome {
    pub settings: Settings,
    pub warning: Option<String>,
    pub is_fresh_install: bool,
    pub read_only_on_disk: bool,
}

pub(crate) fn load_settings_with_outcome_from(path: &Path) -> SettingsLoadOutcome {
    let missing_on_disk =
        std::fs::metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    let (settings, warning, read_only_on_disk) = load_json_with_quarantine_ex(
        path,
        "settings",
        |s| serde_json::from_str::<Settings>(s),
        Settings::default,
    );
    let is_fresh_install = missing_on_disk || settings.pending_first_gui_launch;
    SettingsLoadOutcome {
        settings,
        warning,
        is_fresh_install,
        read_only_on_disk,
    }
}

fn load_settings_from(path: &Path) -> (Settings, Option<String>) {
    let out = load_settings_with_outcome_from(path);
    (out.settings, out.warning)
}

#[cfg(test)]
fn load_settings_with_freshness_from(path: &Path) -> (Settings, Option<String>, bool) {
    let out = load_settings_with_outcome_from(path);
    (out.settings, out.warning, out.is_fresh_install)
}

static SETTINGS_WARNING: Mutex<Option<String>> = Mutex::new(None);
static SETTINGS_READ_ONLY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub fn load_settings_with_freshness() -> (Settings, bool) {
    let out = load_settings_with_outcome_from(&data_dir().join("settings.json"));
    if let Some(msg) = out.warning {
        *SETTINGS_WARNING.lock().unwrap() = Some(msg);
    }
    SETTINGS_READ_ONLY.store(out.read_only_on_disk, std::sync::atomic::Ordering::Release);
    (out.settings, out.is_fresh_install)
}

#[allow(dead_code)]
pub fn take_settings_read_only() -> bool {
    SETTINGS_READ_ONLY.load(std::sync::atomic::Ordering::Acquire)
}

pub fn load_settings_with_warning() -> (Settings, Option<String>) {
    load_settings_from(&data_dir().join("settings.json"))
}

pub fn take_settings_warning() -> Option<String> {
    SETTINGS_WARNING.lock().unwrap().take()
}

pub fn load_settings() -> Settings {
    let (settings, warning) = load_settings_with_warning();
    if let Some(msg) = warning {
        *SETTINGS_WARNING.lock().unwrap() = Some(msg);
    }
    settings
}

#[allow(dead_code)]
pub fn save_settings_checked(s: &Settings) -> std::io::Result<()> {
    write_settings(&data_dir().join("settings.json"), s)
}

pub fn load_settings_from_strict(path: &Path) -> Result<Settings, String> {
    let raw = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Settings::default()),
        Err(e) => return Err(format!("Could not read settings: {e}")),
    };
    serde_json::from_str::<Settings>(&raw)
        .map_err(|e| format!("Could not parse settings.json: {e}"))
}

fn load_settings_for_rmw(path: &Path) -> Result<Settings, String> {
    let raw = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Settings::default()),
        Err(e) => return Err(format!("Could not read settings: {e}")),
    };
    if raw.trim().is_empty() {
        return Ok(Settings::default());
    }
    serde_json::from_str::<Settings>(&raw)
        .map_err(|e| format!("Could not parse settings.json: {e}"))
}

pub fn mutate_settings_locked_at(
    path: &Path,
    mutate: impl FnOnce(&mut Settings),
) -> Result<Settings, String> {
    let _write_lock = DataWriteLock::acquire()?;
    let mut settings = load_settings_for_rmw(path)?;
    mutate(&mut settings);
    write_settings(path, &settings).map_err(|e| format!("Could not save settings: {e}"))?;
    Ok(settings)
}

#[allow(dead_code)]
pub fn mutate_settings_locked(
    mutate: impl FnOnce(&mut Settings),
) -> Result<Settings, String> {
    mutate_settings_locked_at(&data_dir().join("settings.json"), mutate)
}

pub const DATA_WRITE_LOCK_NAME: &str = "Local\\DraftrDataWriteLock";
pub const SINGLE_INSTANCE_MUTEX_NAME: &str = "Local\\DraftrSingleInstance";
const LOCK_TIMEOUT_MS: u32 = 3_000;

#[cfg(windows)]
pub(crate) fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Strips Windows `\\?\` / `\\?\UNC\` extended-length path prefixes for uniform comparison.
pub(crate) fn strip_verbatim_prefix(raw: &str) -> String {
    if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        raw.to_owned()
    }
}

/// Window property marker set by the live (non-preview) Draftr GUI window in `win_ipc::install`.
#[cfg(windows)]
pub(crate) const GUI_IPC_WINDOW_PROP: &str = "DraftrGuiIpc";

/// Compares two filesystem paths normalized for Windows case-insensitivity, slash direction,
/// trailing separators, and `\\?\` extended-length prefixes.
pub(crate) fn normalized_paths_equal(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| -> String {
        let resolved = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let raw = resolved.to_string_lossy();
        let stripped = strip_verbatim_prefix(&raw);
        let unified = stripped.replace('/', "\\");
        unified.trim_end_matches('\\').to_ascii_lowercase()
    };
    norm(a) == norm(b)
}

/// Verifies whether `candidate_exe` is a live Draftr executable sitting in the same installation
/// directory as `own_exe` (matching `Draftr.exe` or an in-flight `Draftr.exe.old*` update image).
#[cfg(any(windows, test))]
pub(crate) fn is_verified_sibling_draftr_exe(own_exe: &Path, candidate_exe: &Path) -> bool {
    let split_dir_name = |p: &Path| -> Option<(String, String)> {
        let s = strip_verbatim_prefix(&p.to_string_lossy()).replace('/', "\\");
        let trimmed = s.trim_end_matches('\\');
        let (dir, name) = trimmed.rsplit_once('\\')?;
        if dir.is_empty() || name.is_empty() {
            return None;
        }
        Some((dir.to_owned(), name.to_owned()))
    };
    let (Some((own_dir, _)), Some((cand_dir, fname))) =
        (split_dir_name(own_exe), split_dir_name(candidate_exe))
    else {
        return false;
    };
    if !own_dir.eq_ignore_ascii_case(&cand_dir) {
        return false;
    }
    let lower = fname.to_ascii_lowercase();
    lower == "draftr.exe"
        || lower == "draftr.exe.old"
        || lower
            .strip_prefix("draftr.exe.old.")
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
}

/// Enumerates live (non-preview) Draftr GUI top-level windows verified by:
/// 1. Window title (`"Draftr"` or `"Draftr Trial"`),
/// 2. Live GUI IPC marker property (`DraftrGuiIpc == 1`, absent on `--ui-check`/`--screenshot`),
/// 3. Owning process image path (`QueryFullProcessImageNameW`) matching `Draftr.exe` in the same
///    install directory as `current_exe()` and `pid != current_process_id`.
///
/// Calls `on_hwnd(hwnd as isize)`. Return `false` from `on_hwnd` to stop enumeration early.
#[cfg(windows)]
pub(crate) fn for_each_verified_draftr_gui_window<F: FnMut(isize) -> bool>(on_hwnd: F) {
    use windows_sys::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetPropW, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
    };

    let Ok(own_exe) = std::env::current_exe() else {
        return;
    };
    let prop_w = to_wide_null(GUI_IPC_WINDOW_PROP);

    struct State<'a, F: FnMut(isize) -> bool> {
        own_pid: u32,
        own_exe: &'a Path,
        prop_ptr: *const u16,
        on_hwnd: F,
    }

    unsafe extern "system" fn enum_proc<F: FnMut(isize) -> bool>(
        hwnd: HWND,
        lparam: LPARAM,
    ) -> BOOL {
        let state = unsafe { &mut *(lparam as *mut State<'_, F>) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid == 0 || pid == state.own_pid {
            return 1;
        }
        let marker = unsafe { GetPropW(hwnd, state.prop_ptr) };
        if (marker as usize) != 1 {
            return 1;
        }
        let len = unsafe { GetWindowTextLengthW(hwnd) };
        if !(6..=64).contains(&len) {
            return 1;
        }
        let mut title_buf = [0u16; 64];
        let copied = unsafe { GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32) };
        if copied <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&title_buf[..(copied as usize).min(title_buf.len())]);
        if title != "Draftr" && title != "Draftr Trial" {
            return 1;
        }
        let proc = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if proc.is_null() {
            return 1;
        }
        let mut path_buf = [0u16; 1024];
        let mut path_len = path_buf.len() as u32;
        let ok = unsafe { QueryFullProcessImageNameW(proc, 0, path_buf.as_mut_ptr(), &mut path_len) };
        unsafe { CloseHandle(proc) };
        if ok == 0 || path_len == 0 {
            return 1;
        }
        let full = String::from_utf16_lossy(&path_buf[..path_len as usize]);
        if !is_verified_sibling_draftr_exe(state.own_exe, Path::new(&full)) {
            return 1;
        }
        if (state.on_hwnd)(hwnd as isize) { 1 } else { 0 }
    }

    let mut state = State {
        own_pid: std::process::id(),
        own_exe: &own_exe,
        prop_ptr: prop_w.as_ptr(),
        on_hwnd,
    };
    unsafe {
        let _ = EnumWindows(
            Some(enum_proc::<F>),
            (&mut state as *mut State<'_, F>) as LPARAM,
        );
    }
}

/// Returns `true` when the named Win32 mutex currently exists in this session.
#[cfg(windows)]
pub(crate) fn is_named_mutex_held(name: &str) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::OpenMutexW;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    let wide = to_wide_null(name);
    let h = unsafe { OpenMutexW(SYNCHRONIZE, 0, wide.as_ptr()) };
    if h.is_null() {
        false
    } else {
        unsafe { CloseHandle(h) };
        true
    }
}

/// Filename of the per-user Unix/macOS GUI single-instance `flock` lock inside `data_dir()`.
#[cfg(unix)]
pub(crate) const MACOS_INSTANCE_LOCK_FILENAME: &str = ".instance.lock";

/// Returns `true` when the primary Draftr GUI single-instance lock is held in `dir`
/// without creating the lock file, following symlinks, or blocking concurrent readers.
#[cfg(unix)]
pub(crate) fn is_instance_lock_held_at(dir: &Path) -> bool {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;

    let lock_path = dir.join(MACOS_INSTANCE_LOCK_FILENAME);
    let Ok(file) = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&lock_path)
    else {
        return false;
    };
    for _ in 0..2 {
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) };
        if rc == 0 {
            unsafe {
                libc::flock(file.as_raw_fd(), libc::LOCK_UN);
            }
            return false;
        }
        match std::io::Error::last_os_error().raw_os_error() {
            Some(code) if code == libc::EWOULDBLOCK || code == libc::EAGAIN => return true,
            Some(code) if code == libc::EINTR => continue,
            _ => return false,
        }
    }
    false
}

/// Returns `true` when the primary Draftr GUI single-instance mutex (`Local\DraftrSingleInstance`)
/// is currently held by a running Draftr window.
#[cfg(windows)]
pub(crate) fn is_gui_single_instance_running() -> bool {
    is_named_mutex_held(SINGLE_INSTANCE_MUTEX_NAME)
}

#[cfg(unix)]
pub(crate) fn is_gui_single_instance_running() -> bool {
    is_instance_lock_held_at(&data_dir())
}

#[cfg(not(any(windows, unix)))]
pub(crate) fn is_gui_single_instance_running() -> bool {
    false
}

/// RAII guard holding the cross-process `Local\DraftrDataWriteLock` mutex (Win32 mutex / Unix `flock`).
pub struct DataWriteLock {
    #[cfg(windows)]
    handle: windows_sys::Win32::Foundation::HANDLE,
    #[cfg(unix)]
    _file: Option<std::fs::File>,
    #[cfg(unix)]
    _guard: Option<std::sync::MutexGuard<'static, ()>>,
    #[cfg(not(any(windows, unix)))]
    _guard: Option<std::sync::MutexGuard<'static, ()>>,
}

#[cfg(not(windows))]
thread_local! {
    static NON_WIN_LOCK_DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

impl DataWriteLock {
    /// Acquire `Local\DraftrDataWriteLock` with a 3-second timeout.
    pub fn acquire() -> Result<Self, String> {
        Self::acquire_with_timeout(LOCK_TIMEOUT_MS)
    }

    pub(crate) fn acquire_with_timeout(timeout_ms: u32) -> Result<Self, String> {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::{
                CloseHandle, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT,
            };
            use windows_sys::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};

            let name = to_wide_null(DATA_WRITE_LOCK_NAME);
            let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
            if handle.is_null() {
                return Err("Could not open Draftr cross-process data write lock.".into());
            }
            let wait = unsafe { WaitForSingleObject(handle, timeout_ms) };
            if wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED {
                Ok(Self { handle })
            } else {
                unsafe {
                    CloseHandle(handle);
                }
                if wait == WAIT_TIMEOUT && timeout_ms == 0 {
                    Err("Draftr data is busy.".into())
                } else if wait == WAIT_TIMEOUT {
                    Err(
                        "Timed out waiting 3s for Draftr data write lock (Local\\DraftrDataWriteLock). Please retry."
                            .into(),
                    )
                } else {
                    Err(format!(
                        "Failed to acquire Draftr data write lock (WaitForSingleObject status {wait})."
                    ))
                }
            }
        }
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
            let depth = NON_WIN_LOCK_DEPTH.with(|d| d.get());
            if depth > 0 {
                NON_WIN_LOCK_DEPTH.with(|d| d.set(depth.saturating_add(1)));
                return Ok(Self {
                    _file: None,
                    _guard: None,
                });
            }
            let guard = LOCK
                .get_or_init(|| Mutex::new(()))
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let dir = data_dir();
            let _ = std::fs::create_dir_all(&dir);
            let lock_path = dir.join(".write.lock");
            let file = std::fs::OpenOptions::new()
                .create(true)
                .read(true)
                .write(true)
                .truncate(false)
                .open(&lock_path)
                .map_err(|e| format!("Could not open Draftr cross-process data write lock: {e}"))?;
            let fd = file.as_raw_fd();
            let deadline =
                std::time::Instant::now() + std::time::Duration::from_millis(u64::from(timeout_ms));
            loop {
                let rc = unsafe { libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) };
                if rc == 0 {
                    NON_WIN_LOCK_DEPTH.with(|d| d.set(depth.saturating_add(1)));
                    return Ok(Self {
                        _file: Some(file),
                        _guard: Some(guard),
                    });
                }
                let err = std::io::Error::last_os_error();
                let raw = err.raw_os_error();
                if raw == Some(libc::EINTR) {
                    continue;
                }
                if raw != Some(libc::EWOULDBLOCK) && raw != Some(libc::EAGAIN) {
                    return Err(format!("Failed to acquire Draftr data write lock: {err}"));
                }
                if std::time::Instant::now() >= deadline {
                    return Err(
                        "Timed out waiting 3s for Draftr data write lock (.write.lock). Please retry."
                            .into(),
                    );
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
        }
        #[cfg(not(any(windows, unix)))]
        {
            static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
            let depth = NON_WIN_LOCK_DEPTH.with(|d| d.get());
            let guard = if depth == 0 {
                Some(
                    LOCK.get_or_init(|| Mutex::new(()))
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()),
                )
            } else {
                None
            };
            NON_WIN_LOCK_DEPTH.with(|d| d.set(depth.saturating_add(1)));
            Ok(Self { _guard: guard })
        }
    }
}

#[cfg(not(windows))]
impl Drop for DataWriteLock {
    fn drop(&mut self) {
        NON_WIN_LOCK_DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

#[cfg(windows)]
impl Drop for DataWriteLock {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::ReleaseMutex;
        if !self.handle.is_null() {
            unsafe {
                ReleaseMutex(self.handle);
                CloseHandle(self.handle);
            }
            self.handle = std::ptr::null_mut();
        }
    }
}

fn write_settings(path: &Path, settings: &Settings) -> std::io::Result<()> {
    atomic_write(path, &serde_json::to_vec_pretty(settings)?)
}

#[cfg(test)]
#[test]
fn checked_settings_replace_the_old_file_and_report_failure() {
    let root = std::env::temp_dir().join(format!("draftr-settings-test-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let path = root.join("settings.json");
    let mut settings = Settings::default();
    write_settings(&path, &settings).unwrap();
    settings.live_preview = false;
    write_settings(&path, &settings).unwrap();
    let saved: Settings = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(!saved.live_preview);
    assert!(write_settings(&root.join("missing").join("settings.json"), &settings).is_err());
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(root).unwrap();

    // Backward compatibility: legacy JSON missing all new fields deserializes with safe defaults.
    let legacy: Settings = serde_json::from_str(r#"{"hotkey":"RightCtrl","cleanup":true}"#).unwrap();
    assert!(!legacy.quiet_mode);
    assert!(!legacy.auto_pause_media);
    assert!(legacy.auto_resume_media);
    assert_eq!(legacy.command_hotkey, None);
    assert!(legacy.snippets.is_empty());
    assert!(legacy.auto_app_tone);
    assert!(legacy.app_tone_rules.is_empty());

    let defaults = Settings::default();
    assert!(!defaults.auto_pause_media);
    assert!(defaults.auto_resume_media);

    // Explicit false for auto_resume_media overrides default_true.
    let explicit: Settings = serde_json::from_str(
        r#"{"auto_pause_media":true,"auto_resume_media":false}"#,
    )
    .unwrap();
    assert!(explicit.auto_pause_media);
    assert!(!explicit.auto_resume_media);
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct HistoryEntry {
    pub when: String,
    pub unix: u64,
    pub raw: String,
    pub cleaned: String,
    pub seconds: f32,
    pub processing_secs: f32,
    pub engine: String,
    pub outcome: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub app_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_icon: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "FixCounts::is_zero")]
    pub fixes: FixCounts,
}

impl HistoryEntry {
    pub fn text(&self) -> &str {
        if self.cleaned.is_empty() {
            &self.raw
        } else {
            &self.cleaned
        }
    }

    /// Returns true for rows that are not live dictation sessions (voice commands,
    /// imported audio files, and Home Voice test sandbox trials).
    pub fn is_non_dictation(&self) -> bool {
        matches!(self.kind.as_str(), "command" | "file_import" | "voice_test")
            || self.outcome.eq_ignore_ascii_case("voice test")
    }
}

pub(crate) fn load_history_from(dir: &Path) -> Vec<HistoryEntry> {
    let active = dir.join("history.jsonl");
    let archive = std::fs::read(dir.join("history.1.jsonl")).unwrap_or_default();
    let current = std::fs::read(&active).unwrap_or_default();
    // Read-only clients must see one logical history even if the live file
    // is still locked against replacement. Never infer overlap from row text.
    let skip = pending_history_rotation(&active).ok().flatten()
        .and_then(|r| r.committed_prefix(&archive, &current))
        .unwrap_or(0);
    parse_history_rows(&archive).chain(parse_history_rows(&current[skip..])).collect()
}

pub fn load_history() -> Vec<HistoryEntry> {
    flush_history_updates();
    // CLI/MCP already hold this lock when calling load_history_from directly.
    let _lock = DataWriteLock::acquire().ok();
    load_history_from(&data_dir())
}

const API_ATTEMPTS_PRUNE_BYTES: u64 = 64 * 1024;
const API_ATTEMPTS_MAX_LINES: usize = 50_000;

fn record_api_attempt_at(path: &Path, month: &str) -> std::io::Result<()> {
    let needs_prune = std::fs::metadata(path)
        .map(|m| m.len() >= API_ATTEMPTS_PRUNE_BYTES)
        .unwrap_or(false);
    if needs_prune {
        if let Ok(existing) = std::fs::read_to_string(path) {
            let mut kept: Vec<&str> = existing
                .lines()
                .filter(|line| *line == month)
                .collect();
            if kept.len() >= API_ATTEMPTS_MAX_LINES {
                let drop_n = kept.len() - (API_ATTEMPTS_MAX_LINES - 1);
                kept.drain(0..drop_n);
            }
            kept.push(month);
            let mut payload = kept.join("\n");
            payload.push('\n');
            return atomic_write(path, payload.as_bytes());
        }
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    writeln!(file, "{month}")
}

pub fn record_api_attempt() -> std::io::Result<()> {
    let (date, _) = now_stamp();
    let month = date.get(..7).ok_or_else(|| std::io::Error::other("Date unavailable"))?;
    record_api_attempt_at(&data_dir().join("api-attempts.txt"), month)
}

fn parse_history_rows(bytes: &[u8]) -> impl Iterator<Item = HistoryEntry> + '_ {
    bytes.split(|byte| *byte == b'\n').filter_map(|row| serde_json::from_slice(row).ok())
}

#[cfg(test)]
fn read_history_rows(path: &Path) -> Vec<HistoryEntry> {
    parse_history_rows(&std::fs::read(path).unwrap_or_default()).collect()
}

/// Vocabulary words already listed (split on commas, new lines, and semicolons).
pub fn vocab_words(vocab: &str) -> Vec<String> {
    vocab
        .split([',', '\n', ';'])
        .map(|w| w.trim())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_string())
        .collect()
}

/// Maximum serialized CSV length persisted in `settings.vocab`.
pub const MAX_VOCAB_BYTES: usize = 16_000;

/// Lowercase stop-words excluded from automatic vocabulary suggestions (matched case-insensitively).
const SUGGEST_STOP: &[&str] = &[
    "i", "i'm", "i'll", "i've", "i'd", "ok", "okay", "claude", "ai", "api",
    "am", "pm", "us", "uk", "eu", "ui", "ux", "os", "id", "tv", "pc", "hr", "pr", "qa",
    "the", "a", "an", "and", "but", "or", "nor", "for", "yet", "so", "then", "if",
    "when", "what", "why", "how", "who", "where", "which", "also", "yes", "no", "not",
    "it", "is", "in", "on", "at", "to", "of", "by", "as", "be", "do", "go", "we", "he", "me", "my", "up",
    "all", "are", "was", "were", "has", "had", "have", "can", "will", "would", "could", "should", "must",
    "might", "shall", "this", "that", "these", "those", "they", "them", "their", "there", "here",
    "you", "your", "our", "out", "now", "new", "one", "two", "too", "its", "his", "her", "him", "she",
    "from", "with", "into", "over", "just", "like", "more", "some", "such", "very", "only",
    "please", "thanks", "thank", "hello", "hey", "hi", "dear", "best", "regards", "cheers",
    "fyi", "tbd", "tba", "eta", "asap", "usa", "utc", "gmt", "est", "pst", "cst", "mst",
    "ceo", "cto", "cfo",
    "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday",
    "january", "february", "march", "april", "may", "june", "july", "august", "september",
    "october", "november", "december",
];

pub(crate) fn is_suggest_stop(lower: &str) -> bool {
    SUGGEST_STOP.contains(&lower)
}

pub(crate) fn is_shouting_entry(text: &str) -> bool {
    let mut alpha = 0usize;
    let mut upper = 0usize;
    let mut words = 0usize;
    let mut all_upper_words = 0usize;
    for raw_word in text.split_whitespace() {
        let mut w_alpha = 0usize;
        let mut w_upper = 0usize;
        for c in raw_word.chars() {
            if c.is_alphabetic() {
                w_alpha += 1;
                if c.is_uppercase() {
                    w_upper += 1;
                }
            }
        }
        if w_alpha > 0 {
            alpha += w_alpha;
            upper += w_upper;
            words += 1;
            if w_alpha >= 2 && w_upper == w_alpha {
                all_upper_words += 1;
            }
        }
    }
    words >= 2 && all_upper_words >= 2 && upper * 5 >= alpha * 4
}

/// Capitalised words and acronyms seen mid-sentence at least twice in dictation history,
/// minus known and dismissed words, case-insensitively merged (choosing the most frequent
/// casing), most frequent first, at most `limit`.
pub fn suggest_vocab(history: &[HistoryEntry], vocab: &str, dismissed: &[String], limit: usize) -> Vec<String> {
    let mut known: std::collections::HashSet<String> = vocab_words(vocab).iter().map(|w| w.to_lowercase()).collect();
    known.extend(dismissed.iter().map(|w| w.to_lowercase()));
    // Map lowercase key -> (exact casing variant -> frequency)
    let mut counts: std::collections::HashMap<String, std::collections::HashMap<String, usize>> =
        std::collections::HashMap::new();
    for e in history {
        if e.is_non_dictation() {
            continue;
        }
        let text = e.text();
        if is_shouting_entry(text) {
            continue;
        }
        let mut start_of_sentence = true;
        let mut tok = String::new();
        let mut flush = |tok: &mut String, sos: &mut bool| {
            let trimmed = tok.trim_end_matches(['\'', '’', '-']);
            if !trimmed.is_empty() {
                let char_len = trimmed.chars().count();
                if !*sos && char_len >= 2 {
                    let first_upper = trimmed.chars().next().is_some_and(|c| c.is_uppercase());
                    let all_upper = trimmed.chars().filter(|c| c.is_alphabetic()).all(|c| c.is_uppercase());
                    let acronym_ok = !all_upper || char_len >= 3;
                    if first_upper && acronym_ok {
                        let lower = trimmed.to_lowercase();
                        if !SUGGEST_STOP.contains(&lower.as_str()) {
                            *counts.entry(lower).or_default().entry(trimmed.to_owned()).or_default() += 1;
                        }
                    }
                }
                *sos = false;
            }
            tok.clear();
        };
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            let ok = if tok.is_empty() {
                c.is_alphabetic()
            } else {
                c.is_alphanumeric() || c == '\'' || c == '’' || c == '-'
            };
            if ok {
                tok.push(c);
            } else {
                flush(&mut tok, &mut start_of_sentence);
                if c.is_numeric() {
                    start_of_sentence = false;
                } else if matches!(c, '!' | '?' | '\n') {
                    start_of_sentence = true;
                } else if c == '.' && !chars.peek().is_some_and(|next| next.is_alphanumeric()) {
                    start_of_sentence = true;
                }
            }
        }
        flush(&mut tok, &mut start_of_sentence);
    }
    let mut out: Vec<(String, usize)> = counts
        .into_iter()
        .filter_map(|(lower, forms)| {
            if known.contains(&lower) {
                return None;
            }
            let total: usize = forms.values().sum();
            if total < 2 {
                return None;
            }
            let best_form = forms
                .into_iter()
                .max_by(|(a_form, a_cnt), (b_form, b_cnt)| {
                    a_cnt.cmp(b_cnt).then_with(|| b_form.cmp(a_form))
                })
                .map(|(form, _)| form)?;
            Some((best_form, total))
        })
        .collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out.into_iter().take(limit).map(|(t, _)| t).collect()
}

enum HistoryJob {
    UpdateOutcome {
        path: PathBuf,
        entry: HistoryEntry,
        outcome: String,
    },
    Flush(mpsc::SyncSender<()>),
}

static HISTORY_WRITER: OnceLock<mpsc::Sender<HistoryJob>> = OnceLock::new();
static LAST_HISTORY_ERROR: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn last_history_error_cell() -> &'static Mutex<Option<String>> {
    LAST_HISTORY_ERROR.get_or_init(|| Mutex::new(None))
}

#[allow(dead_code)]
pub fn take_history_error() -> Option<String> {
    last_history_error_cell().lock().unwrap().take()
}

const HISTORY_ROTATE_BYTES: u64 = 6 * 1024 * 1024;
const HISTORY_KEEP_BYTES: usize = 4 * 1024 * 1024;

fn history_writer() -> &'static mpsc::Sender<HistoryJob> {
    HISTORY_WRITER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<HistoryJob>();
        let _ = std::thread::Builder::new()
            .name("history-writer".into())
            .spawn(move || {
                for job in rx {
                    match job {
                        HistoryJob::UpdateOutcome { path, entry, outcome } => {
                            let is_default_history = path == data_dir().join("history.jsonl");
                            let res = if is_default_history {
                                DataWriteLock::acquire()
                                    .map_err(std::io::Error::other)
                                    .and_then(|_lock| replace_history_outcome(&path, &entry, &outcome))
                            } else {
                                replace_history_outcome(&path, &entry, &outcome)
                            };
                            if let Err(err) = res {
                                let msg = format!("Could not update history outcome: {err}");
                                eprintln!("{msg}");
                                *last_history_error_cell().lock().unwrap() = Some(msg.clone());
                                if is_default_history {
                                    crate::diagnostics::error(&msg);
                                }
                            }
                        }
                        HistoryJob::Flush(done) => {
                            let _ = done.send(());
                        }
                    }
                }
            });
        tx
    })
}

pub fn flush_history_updates() {
    if let Some(tx) = HISTORY_WRITER.get() {
        let (done_tx, done_rx) = mpsc::sync_channel(1);
        if tx.send(HistoryJob::Flush(done_tx)).is_ok() {
            let _ = done_rx.recv();
        }
    }
}

pub fn append_history(e: &HistoryEntry) -> std::io::Result<()> {
    flush_history_updates();
    let _lock = DataWriteLock::acquire().map_err(std::io::Error::other)?;
    append_history_row(&data_dir().join("history.jsonl"), e)
}

pub fn update_latest_history_outcome(entry: &HistoryEntry, outcome: &str) -> std::io::Result<()> {
    flush_history_updates();
    let _lock = DataWriteLock::acquire().map_err(std::io::Error::other)?;
    replace_history_outcome(&data_dir().join("history.jsonl"), entry, outcome)
}

pub fn update_latest_history_outcome_async(entry: HistoryEntry, outcome: String) {
    let path = data_dir().join("history.jsonl");
    let _ = history_writer().send(HistoryJob::UpdateOutcome { path, entry, outcome });
}

fn replace_history_outcome(path: &Path, entry: &HistoryEntry, outcome: &str) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind, Read};
    const REWRITE_LIMIT: u64 = 8 * 1024 * 1024;
    finish_history_rotation(path)?;
    let mut history = Vec::new();
    std::fs::File::open(path)?.take(REWRITE_LIMIT + 1).read_to_end(&mut history)?;
    let mut original = serde_json::to_vec(entry)?;
    original.push(b'\n');
    if history.len() as u64 > REWRITE_LIMIT || !history.ends_with(&original)
        || (history.len() > original.len() && history[history.len() - original.len() - 1] != b'\n')
    {
        return Err(Error::new(ErrorKind::InvalidData, "Could not confirm the latest History row"));
    }
    history.truncate(history.len() - original.len());
    let mut updated = entry.clone();
    updated.outcome = outcome.into();
    serde_json::to_writer(&mut history, &updated)?;
    history.push(b'\n');
    atomic_write(path, &history)
}

fn trim_jsonl_tail(bytes: &[u8], max_len: usize) -> &[u8] {
    if bytes.len() <= max_len {
        return bytes;
    }
    let search_from = bytes.len() - max_len;
    let tail_start = match bytes[search_from..].iter().position(|&b| b == b'\n') {
        Some(rel) if search_from + rel + 1 < bytes.len() => search_from + rel + 1,
        _ => bytes[..search_from]
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |pos| pos + 1),
    };
    &bytes[tail_start..]
}

pub(crate) const HISTORY_ROTATION_FILE: &str = "history.rotation.json";

// Only fingerprints and the split offset go into the intent file. The two
// JSONL files remain ordinary, independently readable legacy history files.
#[derive(Serialize, Deserialize)]
struct HistoryRotation {
    prefix_len: usize,
    original: [u8; 32],
    next_archive: [u8; 32],
}

impl HistoryRotation {
    fn fingerprint(bytes: &[u8]) -> [u8; 32] {
        use ring::digest::{digest, SHA256};
        digest(&SHA256, bytes).as_ref().try_into().expect("SHA-256 length")
    }

    fn committed_prefix(&self, archive: &[u8], current: &[u8]) -> Option<usize> {
        let prefix = current.get(..self.prefix_len)?;
        (prefix.ends_with(b"\n")
            && !archive.is_empty()
            && (archive.ends_with(prefix) || prefix.ends_with(archive))
            && Self::fingerprint(current) == self.original
            && Self::fingerprint(archive) == self.next_archive)
            .then_some(self.prefix_len)
    }
}

fn pending_history_rotation(path: &Path) -> std::io::Result<Option<HistoryRotation>> {
    match std::fs::read(path.with_file_name(HISTORY_ROTATION_FILE)) {
        // A damaged marker describes no repair. Ignoring it leaves both history
        // files as they are; failing here would block every later save.
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).ok()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn read_history_bytes(path: &Path) -> std::io::Result<Vec<u8>> {
    match std::fs::read(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        result => result,
    }
}

// Called under DataWriteLock before any append or outcome rewrite. There is
// only one state requiring a repair: archive replaced, current still original.
// Before the first rename or after the second, no history bytes need changing.
fn finish_history_rotation(path: &Path) -> std::io::Result<bool> {
    let Some(rotation) = pending_history_rotation(path)? else { return Ok(false) };
    let archive = read_history_bytes(&path.with_extension("1.jsonl"))?;
    let current = read_history_bytes(path)?;
    let skip = rotation.committed_prefix(&archive, &current);
    if let Some(offset) = skip {
        atomic_write(path, &current[offset..])?;
    }
    remove_history_file(&path.with_file_name(HISTORY_ROTATION_FILE))?;
    Ok(skip.is_some())
}

fn rotate_history_if_needed(
    path: &Path,
    max_bytes: u64,
    keep_bytes: usize,
) -> std::io::Result<bool> {
    if finish_history_rotation(path)? {
        return Ok(true);
    }
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    if meta.len() <= max_bytes {
        return Ok(false);
    }
    let bytes = std::fs::read(path)?;
    if bytes.len() <= keep_bytes {
        return Ok(false);
    }

    let kept_tail = trim_jsonl_tail(&bytes, keep_bytes);
    let tail_start = bytes.len() - kept_tail.len();
    let rotated_prefix = &bytes[..tail_start];
    if !rotated_prefix.is_empty() {
        let archive_path = path.with_extension("1.jsonl");
        let mut combined = read_history_bytes(&archive_path)?;
        if !combined.is_empty() && !combined.ends_with(b"\n") {
            combined.push(b'\n');
        }
        combined.extend_from_slice(rotated_prefix);
        let bounded_archive = trim_jsonl_tail(&combined, max_bytes.min(usize::MAX as u64) as usize);
        let intent = path.with_file_name(HISTORY_ROTATION_FILE);
        let rotation = HistoryRotation {
            prefix_len: tail_start,
            original: HistoryRotation::fingerprint(&bytes),
            next_archive: HistoryRotation::fingerprint(bounded_archive),
        };
        atomic_write(&intent, &serde_json::to_vec(&rotation)?)?;
        atomic_write(&archive_path, bounded_archive)?;
        atomic_write(path, kept_tail)?;
        remove_history_file(&intent)?;
        return Ok(true);
    }
    Ok(false)
}

fn append_history_row_with_limits(
    path: &Path,
    entry: &HistoryEntry,
    max_bytes: u64,
    keep_bytes: usize,
) -> std::io::Result<()> {
    use std::io::{Read, Seek, SeekFrom};
    rotate_history_if_needed(path, max_bytes, keep_bytes)?;
    let mut bytes = serde_json::to_vec(entry)?;
    bytes.push(b'\n');
    let mut file = std::fs::OpenOptions::new().create(true).read(true).append(true).open(path)?;
    if file.metadata()?.len() > 0 {
        file.seek(SeekFrom::End(-1))?;
        let mut last = [0];
        file.read_exact(&mut last)?;
        if last[0] != b'\n' {
            // Keep a possibly interrupted old row separate from the new transcript.
            bytes.insert(0, b'\n');
        }
    }
    file.write_all(&bytes)?;
    file.sync_all()
}

fn append_history_row(path: &Path, entry: &HistoryEntry) -> std::io::Result<()> {
    append_history_row_with_limits(path, entry, HISTORY_ROTATE_BYTES, HISTORY_KEEP_BYTES)
}

const APP_ICONS_FILE: &str = "app-icons.json";
const SHARP_APP_ICON_PREFIX: &str = "iVBORw0KGgoAAAANSUhEUgAAAIAAAACA";

pub(crate) fn is_sharp_app_icon(icon_b64: &str) -> bool {
    icon_b64.starts_with(SHARP_APP_ICON_PREFIX)
}

fn load_app_icons_from(dir: &Path) -> HashMap<String, String> {
    let path = dir.join(APP_ICONS_FILE);
    let Ok(bytes) = std::fs::read(&path) else {
        return HashMap::new();
    };
    serde_json::from_slice::<HashMap<String, String>>(&bytes)
        .map(|raw| {
            raw.into_iter()
                .filter_map(|(k, v)| {
                    let key = k.trim().to_ascii_lowercase();
                    (!key.is_empty() && !v.is_empty()).then_some((key, v))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn record_app_icon_in(
    dir: &Path,
    cache: &mut HashMap<String, String>,
    app_name: &str,
    icon_b64: &str,
) -> bool {
    let key = app_name.trim().to_ascii_lowercase();
    if key.is_empty() || icon_b64.is_empty() {
        return false;
    }
    if let Some(prev) = cache.get(&key) {
        if prev == icon_b64 || is_sharp_app_icon(prev) || !is_sharp_app_icon(icon_b64) {
            return false;
        }
    }
    let mut next = cache.clone();
    next.insert(key, icon_b64.to_owned());
    let Ok(bytes) = serde_json::to_vec(&next) else {
        return false;
    };
    let _ = std::fs::create_dir_all(dir);
    if atomic_write(&dir.join(APP_ICONS_FILE), &bytes).is_ok() {
        *cache = next;
        true
    } else {
        false
    }
}

static APP_ICONS_PREVIEW: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static APP_ICONS_REV: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

/// Monotonic revision counter bumped whenever `app-icons.json` changes in memory.
pub fn app_icons_revision() -> u64 {
    APP_ICONS_REV.load(Ordering::Acquire)
}

/// Disables reading or writing `%APPDATA%\Draftr\app-icons.json` in preview/UI-check runs.
pub fn set_app_icons_preview_mode(preview: bool) {
    APP_ICONS_PREVIEW.store(preview, Ordering::Release);
}

fn app_icons_cell() -> &'static Mutex<Arc<HashMap<String, String>>> {
    static CACHE: OnceLock<Mutex<Arc<HashMap<String, String>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(Arc::new(load_app_icons_from(&data_dir()))))
}

/// Returns the deduplicated per-app icon map stored in `%APPDATA%\Draftr\app-icons.json`.
pub fn cached_app_icons() -> Arc<HashMap<String, String>> {
    if cfg!(test) || APP_ICONS_PREVIEW.load(Ordering::Acquire) {
        return Arc::new(HashMap::new());
    }
    Arc::clone(&app_icons_cell().lock().unwrap_or_else(|e| e.into_inner()))
}

/// Persists a base64 PNG icon for `app_name` into `app-icons.json` when missing or sharper.
pub fn record_app_icon(app_name: &str, icon_b64: &str) {
    if cfg!(test) || APP_ICONS_PREVIEW.load(Ordering::Acquire) {
        return;
    }
    let key = app_name.trim().to_ascii_lowercase();
    if key.is_empty() || icon_b64.is_empty() {
        return;
    }
    {
        let guard = app_icons_cell().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(prev) = guard.get(&key) {
            if prev == icon_b64 || is_sharp_app_icon(prev) || !is_sharp_app_icon(icon_b64) {
                return;
            }
        }
    }
    let Ok(_lock) = DataWriteLock::acquire() else {
        return;
    };
    let mut guard = app_icons_cell().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(prev) = guard.get(&key) {
        if prev == icon_b64 || is_sharp_app_icon(prev) || !is_sharp_app_icon(icon_b64) {
            return;
        }
    }
    let mut map = (**guard).clone();
    if record_app_icon_in(&data_dir(), &mut map, app_name, icon_b64) {
        *guard = Arc::new(map);
        APP_ICONS_REV.fetch_add(1, Ordering::AcqRel);
    }
}

#[cfg(test)]
mod history_tests {
    use super::*;

    #[test]
    fn appending_preserves_old_rows_and_isolates_truncated_tail() {
        let dir = std::env::temp_dir().join(format!("draftr-history-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("history.jsonl");
        let sample = HistoryEntry { raw: "Test dictation".into(), ..Default::default() };
        let interrupted = b"{\"raw\":\"older text\"}\n{\"raw\":\"\xf0\x9f";
        std::fs::write(&file, interrupted).unwrap();
        append_history_row(&file, &sample).unwrap();
        let data = std::fs::read(&file).unwrap();
        assert!(data.starts_with(interrupted));
        let readable: Vec<_> = read_history_rows(&file).into_iter().map(|row| row.raw).collect();
        assert_eq!(readable, vec!["older text".to_string(), sample.raw.clone()]);
        let unrelated = HistoryEntry { raw: "Another entry".into(), ..sample.clone() };
        assert!(replace_history_outcome(&file, &unrelated, "paste confirmed").is_err());
        assert_eq!(std::fs::read(&file).unwrap(), data);
        replace_history_outcome(&file, &sample, "paste confirmed").unwrap();
        assert_eq!(read_history_rows(&file).last().unwrap().outcome, "paste confirmed");
        assert!(std::fs::read(&file).unwrap().starts_with(interrupted));
        assert!(replace_history_outcome(&file, &sample, "paste confirmed").is_err());
        assert!(append_history_row(&dir.join("missing").join("history.jsonl"), &sample).is_err());
        // Verify background outcome updater flushes cleanly in order before readback.
        let sample2 = HistoryEntry { raw: "Async outcome test".into(), outcome: "saved · delivery not confirmed".into(), ..Default::default() };
        append_history_row(&file, &sample2).unwrap();
        let _ = history_writer().send(HistoryJob::UpdateOutcome {
            path: file.clone(),
            entry: sample2,
            outcome: "paste confirmed".into(),
        });
        flush_history_updates();
        assert_eq!(read_history_rows(&file).last().unwrap().outcome, "paste confirmed");
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn rotate_history_aborts_without_truncating_when_archive_write_fails() {
        let dir = std::env::temp_dir().join(format!(
            "draftr-rotate-fail-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("history.jsonl");
        let archive_blocker = dir.join("history.1.jsonl");
        // Occupy archive path with a directory so atomic_write(&archive_path, ..) fails.
        std::fs::create_dir(&archive_blocker).unwrap();

        let mut original = Vec::new();
        for i in 0..8 {
            let row = HistoryEntry {
                raw: format!("Dictation row {i} with enough bytes to exceed rotation limit"),
                ..Default::default()
            };
            original.extend(serde_json::to_vec(&row).unwrap());
            original.push(b'\n');
        }
        std::fs::write(&file, &original).unwrap();

        let res = rotate_history_if_needed(&file, 150, 80);
        assert!(
            res.is_err(),
            "rotation must fail instead of silently swallowing archive write errors"
        );
        assert_eq!(
            std::fs::read(&file).unwrap(),
            original,
            "history.jsonl must remain intact when archive write fails"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn interrupted_history_rotation_survives_each_locked_destination_and_two_retries() {
        use std::os::windows::fs::OpenOptionsExt;
        for locked in ["history.1.jsonl", "history.jsonl"] {
            let dir = std::env::temp_dir().join(format!(
                "draftr-history-locked-{}-{locked}", std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let file = dir.join("history.jsonl");
            let archive = dir.join("history.1.jsonl");
            // Legitimate repeated rows cross the archive/current boundary.
            // These legacy records carry neither a sequence number nor a timestamp.
            std::fs::write(&archive, b"{\"raw\":\"0\"}\n").unwrap();
            let current = (0..10).map(|i| format!("{{\"raw\":\"{i}\"}}\n")).collect::<String>();
            std::fs::write(&file, &current).unwrap();
            let expected = ["0", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
            let rows = || load_history_from(&dir).into_iter().map(|r| r.raw).collect::<Vec<_>>();
            let rotate = || rotate_history_if_needed(
                &file, current.len() as u64 - 1, current.len() * 7 / 10,
            );
            let blocker = std::fs::OpenOptions::new().read(true)
                .share_mode(1).open(dir.join(locked)).unwrap(); // FILE_SHARE_READ only
            assert!(rotate().is_err());
            assert_eq!(std::fs::read_to_string(&file).unwrap(), current);
            assert_eq!(rows(), expected);
            assert!(rotate().is_err());
            assert_eq!(rows(), expected);
            drop(blocker);
            assert!(rotate().unwrap());
            assert_eq!(rows(), expected);
            assert!(!rotate().unwrap());
            assert_eq!(rows(), expected);
            assert!(!dir.join(HISTORY_ROTATION_FILE).exists());
            assert_eq!(read_history_rows(&file).len() + read_history_rows(&archive).len(), 11);
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn history_outcome_write_finishes_interrupted_rotation_without_replaying_the_prefix() {
        let dir = std::env::temp_dir().join(format!(
            "draftr-history-replay-{}", std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.jsonl");
        let archive = dir.join("history.1.jsonl");
        let marker = dir.join(HISTORY_ROTATION_FILE);
        let entry = HistoryEntry { raw: "Same".into(), ..Default::default() };
        let mut row = serde_json::to_vec(&entry).unwrap();
        row.push(b'\n');
        let original = row.repeat(3);
        let intent = serde_json::to_vec(&HistoryRotation {
            prefix_len: row.len(),
            original: HistoryRotation::fingerprint(&original),
            next_archive: HistoryRotation::fingerprint(&row),
        }).unwrap();
        std::fs::write(&path, &original).unwrap();
        std::fs::write(&archive, &row).unwrap();
        // No marker means all identical rows are legitimate.
        assert_eq!(load_history_from(&dir).len(), 4);
        std::fs::write(&marker, &intent).unwrap();
        assert_eq!(load_history_from(&dir).len(), 3);
        replace_history_outcome(&path, &entry, "confirmed").unwrap();
        assert!(!marker.exists());
        // Simulate a crash after both replacements but before cleanup.
        std::fs::write(&marker, &intent).unwrap();
        assert!(!finish_history_rotation(&path).unwrap());
        let rows = load_history_from(&dir);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows.last().unwrap().outcome, "confirmed");
        assert!(rows[..2].iter().all(|r| r.outcome.is_empty()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_damaged_rotation_marker_never_stops_history_from_saving() {
        let dir = std::env::temp_dir().join(format!(
            "draftr-history-bad-marker-{}", std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.jsonl");
        let entry = |raw: &str| HistoryEntry { raw: raw.into(), ..Default::default() };
        append_history_row_with_limits(&path, &entry("First"), 1024 * 1024, 512 * 1024).unwrap();
        for damaged in [&b""[..], &b"\0\0\0\0"[..], &b"{\"prefix_len\":1"[..]] {
            std::fs::write(dir.join(HISTORY_ROTATION_FILE), damaged).unwrap();
            append_history_row_with_limits(&path, &entry("Next"), 1024 * 1024, 512 * 1024).unwrap();
        }
        let rows = load_history_from(&dir);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].raw, "First");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn clear_history_in_removes_voice_profile_cache_and_app_icons() {
        let dir = std::env::temp_dir().join(format!(
            "draftr-clear-history-in-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let files = [
            dir.join("history.jsonl"),
            dir.join("history.1.jsonl"),
            dir.join(HISTORY_ROTATION_FILE),
            dir.join(APP_ICONS_FILE),
            dir.join(crate::voice_profile::CACHE_FILENAME),
            dir.join(crate::diagnostics::FLIGHT_RECORDER_FILE),
        ];
        for f in &files {
            std::fs::write(f, b"{\"sample\":true}\n").unwrap();
            assert!(f.exists());
        }

        clear_history_in(&dir).unwrap();
        for f in &files {
            assert!(
                !f.exists(),
                "clear_history_in must remove {}",
                f.display()
            );
        }

        // Calling again on an already-clean directory succeeds idempotently.
        clear_history_in(&dir).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}

fn remove_history_file(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

// Shared with diagnostics and Clear logs. Keep the CLI storage module
// independent of the GUI-only diagnostics implementation.
pub(crate) static DIAGNOSTIC_LOG_IO: Mutex<()> = Mutex::new(());

pub(crate) fn clear_history_in(dir: &Path) -> std::io::Result<()> {
    // Never orphan a cached narrative by erasing its source first. If the
    // cache is locked, leave the rows in place and let the user retry.
    remove_history_file(&dir.join(crate::voice_profile::CACHE_FILENAME))?;
    let mut first_err = {
        let _log = DIAGNOSTIC_LOG_IO.lock().unwrap_or_else(|e| e.into_inner());
        remove_history_file(&dir.join(crate::diagnostics::FLIGHT_RECORDER_FILE)).err()
    };
    for name in [
        "history.jsonl",
        "history.1.jsonl",
        APP_ICONS_FILE,
    ] {
        if let Err(err) = remove_history_file(&dir.join(name)) {
            if first_err.is_none() {
                first_err = Some(err);
            }
        }
    }
    // If both JSONL files survived a partial clear, keep the intent until
    // retry so an interrupted rotation stays readable without duplicates.
    if !dir.join("history.jsonl").try_exists()? || !dir.join("history.1.jsonl").try_exists()? {
        if let Err(err) = remove_history_file(&dir.join(HISTORY_ROTATION_FILE)) {
            first_err.get_or_insert(err);
        }
    }
    match first_err {
        Some(err) => Err(err),
        None => Ok(()),
    }
}

pub fn clear_history() -> std::io::Result<()> {
    flush_history_updates();
    let _lock = DataWriteLock::acquire().map_err(std::io::Error::other)?;
    let dir = data_dir();
    let res = clear_history_in(&dir);
    if !cfg!(test)
        && !APP_ICONS_PREVIEW.load(Ordering::Acquire)
        && !dir.join(APP_ICONS_FILE).exists()
    {
        *app_icons_cell().lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(HashMap::new());
        APP_ICONS_REV.fetch_add(1, Ordering::AcqRel);
    }
    res
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Favorite {
    pub name: String,
    pub text: String,
    pub when: String,
    /// How many times it was copied from the tray menu (the original shows "name  (uses)").
    pub uses: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct FavoritesFile {
    #[serde(default = "default_schema_version")]
    schema_version: u32,
    #[serde(default)]
    favorites: Vec<Favorite>,
}

fn parse_favorites_json(raw: &str) -> Result<Vec<Favorite>, serde_json::Error> {
    if raw.trim_start().starts_with('[') {
        serde_json::from_str::<Vec<Favorite>>(raw)
    } else {
        serde_json::from_str::<FavoritesFile>(raw).map(|file| file.favorites)
    }
}

fn load_favorites_from(path: &Path) -> (Vec<Favorite>, Option<String>) {
    load_json_with_quarantine(path, "favorites", parse_favorites_json, Vec::new)
}

pub fn load_favorites_with_warning() -> (Vec<Favorite>, Option<String>) {
    load_favorites_guarded(&data_dir().join("favorites.json"))
}

pub fn save_favorites(f: &[Favorite]) -> std::io::Result<()> {
    save_favorites_guarded(&data_dir().join("favorites.json"), f)
}

// Set when favorites.json exists but could not be read, so the empty list shown
// in its place is never saved over the real one.
static FAVORITES_READ_ONLY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn load_favorites_guarded(path: &Path) -> (Vec<Favorite>, Option<String>) {
    let (favorites, warning, read_only) =
        load_json_with_quarantine_ex(path, "favorites", parse_favorites_json, Vec::new);
    FAVORITES_READ_ONLY.store(read_only, Ordering::Release);
    (favorites, warning)
}

fn save_favorites_guarded(path: &Path, f: &[Favorite]) -> std::io::Result<()> {
    if FAVORITES_READ_ONLY.load(Ordering::Acquire) {
        return Err(std::io::Error::other(
            "your saved favorites could not be read when Draftr started, so they were left unchanged. Restart Draftr and try again",
        ));
    }
    save_favorites_to(path, f)
}

fn save_favorites_to(path: &Path, f: &[Favorite]) -> std::io::Result<()> {
    let payload = FavoritesFile {
        schema_version: CURRENT_SCHEMA_VERSION,
        favorites: f.to_vec(),
    };
    let json = serde_json::to_vec_pretty(&payload).map_err(std::io::Error::other)?;
    atomic_write(path, &json)
}

/// Current Unix timestamp in seconds.
pub(crate) fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Local time as "YYYY-MM-DD HH:MM" plus Unix seconds.
pub fn now_stamp() -> (String, u64) {
    let unix = now_unix();
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::GetLocalTime;
        let mut t = unsafe { std::mem::zeroed() };
        unsafe { GetLocalTime(&mut t) };
        let s = format!("{:04}-{:02}-{:02} {:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute);
        (s, unix)
    }
    #[cfg(unix)]
    {
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        let t = unix as libc::time_t;
        let ok = unsafe { !libc::localtime_r(&t, &mut tm).is_null() };
        if ok {
            let s = format!(
                "{:04}-{:02}-{:02} {:02}:{:02}",
                tm.tm_year + 1900,
                tm.tm_mon + 1,
                tm.tm_mday,
                tm.tm_hour,
                tm.tm_min,
            );
            return (s, unix);
        }
        (format!("t+{unix}"), unix)
    }
    #[cfg(not(any(windows, unix)))]
    {
        (format!("t+{unix}"), unix)
    }
}

/// Current local calendar date as `(year, month, day)`.
pub fn local_today_ymd() -> (i32, u32, u32) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::GetLocalTime;
        let mut t = unsafe { std::mem::zeroed() };
        unsafe { GetLocalTime(&mut t) };
        (i32::from(t.wYear), u32::from(t.wMonth), u32::from(t.wDay))
    }
    #[cfg(not(windows))]
    {
        crate::insights::civil_from_days((now_unix() / 86_400) as i64)
    }
}

/// Format a Unix timestamp in local time (`"YYYY-MM-DD HH:MM"`).
pub fn format_local_unix_stamp(unix_secs: u64) -> String {
    if unix_secs == 0 {
        return "Saved snapshot".to_owned();
    }
    let (now_when, now_u) = now_stamp();
    let offset = crate::insights::local_offset_secs_from(&now_when, now_u);
    let adjusted = (unix_secs as i64).saturating_add(offset);
    let days = adjusted.div_euclid(86_400);
    let rem = adjusted.rem_euclid(86_400) as u64;
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;
    let (y, m, d) = crate::insights::civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02} {hour:02}:{min:02}")
}

/// Split a search query into non-empty lowercase tokens.
pub(crate) fn query_tokens(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|t| !t.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(text: &str) -> HistoryEntry {
        HistoryEntry {
            raw: text.into(),
            cleaned: text.into(),
            ..Default::default()
        }
    }

    #[test]
    fn smart_taps_default_on_and_legacy_clean_hotkey_round_trips_safely() {
        let fresh: Settings = serde_json::from_str("{}").unwrap();
        assert!(fresh.smart_taps, "single-key smart gestures must default on");
        let legacy: Settings = serde_json::from_str(
            r#"{"smart_taps":false,"clean_hotkey":"ctrl+shift+f8"}"#,
        )
        .unwrap();
        assert!(!legacy.smart_taps);
        assert_eq!(legacy.clean_hotkey.as_deref(), Some("ctrl+shift+f8"));
        let enabled = Settings { smart_taps: true, ..fresh };
        let saved = serde_json::to_string(&enabled).unwrap();
        assert!(serde_json::from_str::<Settings>(&saved).unwrap().smart_taps);
    }

    #[test]
    fn looks_are_additive_and_never_disturb_the_original_settings() {
        use crate::look_style::{Look, LookPages, LookShade};
        // A file from before looks existed opens as Original and is written back without new keys.
        let old: Settings = serde_json::from_str(r#"{"theme":"Paper","layout":"Desk","sound_pack":"soft"}"#).unwrap();
        assert_eq!((old.look, old.look_shade, old.look_sounds), (Look::Original, LookShade::Auto, true));
        let saved = serde_json::to_value(&old).unwrap();
        assert!(saved.as_object().unwrap().keys().all(|k| !k.starts_with("look")), "{saved}");
        // Trying both looks and coming back leaves the file exactly as it was.
        let mut s = old.clone();
        for look in [Look::CommandDeck, Look::Line] {
            s.look = look;
            let there: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
            assert_eq!(there.look, look);
            assert_eq!(there.effective_look(), look);
            s = there;
        }
        s.look = Look::Original;
        assert_eq!(serde_json::to_value(&s).unwrap(), saved);
        // Both redesigns open on their own pages. Classic brings back the pages you had, and Original never changes.
        for look in Look::ALL {
            let new = Settings { look, ..old.clone() };
            assert_eq!(new.new_pages(), look != Look::Original, "{look:?}");
            let classic = Settings { look_pages: LookPages::Classic, ..new };
            assert!(!classic.new_pages(), "{look:?}");
            let saved = serde_json::to_string(&classic).unwrap();
            assert_eq!(serde_json::from_str::<Settings>(&saved).unwrap().look_pages, LookPages::Classic);
        }
        // High contrast wins without forgetting the chosen look.
        let hc = Settings { look: Look::Line, high_contrast: true, ..old };
        assert_eq!(hc.effective_look(), Look::Original);
        assert!(!hc.new_pages());
        assert_eq!(hc.look, Look::Line);
        // One odd value never costs you the rest of your settings.
        let odd: Settings = serde_json::from_str(r#"{"look":"hologram","look_shade":3,"look_pages":[1],"zoom":1.25}"#).unwrap();
        assert_eq!((odd.look, odd.look_shade, odd.look_pages, odd.zoom), (Look::Original, LookShade::Auto, LookPages::New, 1.25));
    }

    #[test]
    fn suggest_vocab_unicode_semicolons_acronyms_and_sos() {
        // Semicolon-delimited vocab parsed consistently alongside commas and newlines.
        assert_eq!(
            vocab_words("Alpha; Beta, Gamma\nDelta ;  Epsilon "),
            vec!["Alpha", "Beta", "Gamma", "Delta", "Epsilon"]
        );

        let history = vec![
            // Unicode proper nouns mid-sentence
            entry("We met at Café yesterday."),
            entry("The Café served great coffee."),
            entry("Take an Über home."),
            entry("Book an Über now."),
            // Case-insensitive count merging choosing most-frequent casing
            entry("Push to GitHub today."),
            entry("Open GitHub PR."),
            entry("Check Github issues."),
            // Acronyms >= 3 chars suggested; 2-char & stop-list excluded
            entry("Run CUDA kernels with WASM support."),
            entry("Optimize CUDA and WASM builds."),
            entry("Meet at AM and PM with OK and US and UI and OS and ID and AI and API and THE and AND."),
            entry("Again AM and PM with OK and US and UI and OS and ID and AI and API and THE and AND."),
            // Per-entry shouting guard skips all-caps shouting utterances
            entry("DO NOT DELETE THIS FILE"),
            entry("DO NOT DELETE THIS FILE"),
            // 1-char starter ("I Parakeet") and internal-dot non-reset ("Check CLAUDE.md and Parakeet")
            entry("I Parakeet daily."),
            entry("Check CLAUDE.md and Parakeet."),
            // Semicolon-separated known vocab entry should be excluded
            entry("Deploy Kubernetes now."),
            entry("Scale Kubernetes cluster."),
            // Command Mode entries must be skipped completely
            HistoryEntry {
                raw: "Rewrite using CommandOnlyWord.".into(),
                cleaned: "Rewrite using CommandOnlyWord.".into(),
                kind: "command".into(),
                ..Default::default()
            },
            HistoryEntry {
                raw: "Make CommandOnlyWord concise.".into(),
                cleaned: "Make CommandOnlyWord concise.".into(),
                kind: "command".into(),
                ..Default::default()
            },
        ];

        let suggestions = suggest_vocab(&history, "Existing; Kubernetes", &[], 20);

        assert!(suggestions.contains(&"Café".to_string()), "expected Café in {suggestions:?}");
        assert!(suggestions.contains(&"Über".to_string()), "expected Über in {suggestions:?}");
        assert!(suggestions.contains(&"GitHub".to_string()), "expected GitHub in {suggestions:?}");
        assert!(!suggestions.contains(&"Github".to_string()), "Github should merge into GitHub: {suggestions:?}");
        assert!(suggestions.contains(&"CUDA".to_string()), "expected CUDA in {suggestions:?}");
        assert!(suggestions.contains(&"WASM".to_string()), "expected WASM in {suggestions:?}");
        assert!(suggestions.contains(&"Parakeet".to_string()), "expected Parakeet in {suggestions:?}");

        for excluded in [
            "Kubernetes", "CommandOnlyWord", "AM", "PM", "OK", "US", "UI", "OS", "ID", "AI", "API",
            "THE", "AND", "DO", "NOT", "DELETE", "THIS", "FILE",
        ] {
            assert!(
                !suggestions.iter().any(|s| s.eq_ignore_ascii_case(excluded)),
                "unexpected stop/shouting/known/command word {excluded} in {suggestions:?}"
            );
        }

        // Internal-dot non-reset even when the capitalized word immediately follows `CLAUDE.md`.
        let dot_history = vec![
            entry("Check CLAUDE.md Parakeet."),
            entry("Check v2.0 Parakeet."),
        ];
        assert_eq!(suggest_vocab(&dot_history, "", &[], 10), vec!["Parakeet".to_string()]);

        // HistoryEntry.kind backward compatibility: omitted on legacy JSON & empty serialization.
        let legacy: HistoryEntry = serde_json::from_str(r#"{"raw":"hello"}"#).unwrap();
        assert_eq!(legacy.kind, "");
        let legacy_json = serde_json::to_string(&legacy).unwrap();
        assert!(!legacy_json.contains("\"kind\""));
        let cmd = HistoryEntry { raw: "fix".into(), kind: "command".into(), ..Default::default() };
        let cmd_json = serde_json::to_string(&cmd).unwrap();
        assert!(cmd_json.contains("\"kind\":\"command\""));
        let cmd_roundtrip: HistoryEntry = serde_json::from_str(&cmd_json).unwrap();
        assert_eq!(cmd_roundtrip.kind, "command");

        // remove_history_file: Ok(()) on existing file and NotFound, Err on real filesystem failure.
        let dir = std::env::temp_dir().join(format!("draftr-clear-history-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("history.jsonl");
        std::fs::write(&file, b"{\"raw\":\"hi\"}\n").unwrap();
        assert!(remove_history_file(&file).is_ok());
        assert!(!file.exists());
        assert!(remove_history_file(&file).is_ok(), "NotFound should return Ok(())");
        let blocker_dir = dir.join("not-a-file");
        std::fs::create_dir(&blocker_dir).unwrap();
        assert!(remove_history_file(&blocker_dir).is_err(), "real remove_file error should propagate");
        std::fs::remove_dir(&blocker_dir).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn save_favorites_returns_error_on_write_failure_and_persists_on_success() {
        let dir = std::env::temp_dir().join(format!("draftr-save-fav-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let favs = vec![Favorite {
            name: "Standup".into(),
            text: "Daily update".into(),
            when: "2026-11-25 10:00".into(),
            uses: 2,
        }];

        // Writing into a path whose target is an existing directory must return Err.
        let dir_as_file = dir.join("favorites.dir");
        std::fs::create_dir(&dir_as_file).unwrap();
        assert!(save_favorites_to(&dir_as_file, &favs).is_err());

        // Writing to a normal file writes schema_version wrapper and round-trips cleanly.
        let file = dir.join("favorites.json");
        save_favorites_to(&file, &favs).unwrap();
        let raw = std::fs::read_to_string(&file).unwrap();
        let wrapped: FavoritesFile = serde_json::from_str(&raw).unwrap();
        assert_eq!(wrapped.schema_version, CURRENT_SCHEMA_VERSION);
        let (loaded, warning) = load_favorites_from(&file);
        assert!(warning.is_none());
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "Standup");
        assert_eq!(loaded[0].uses, 2);

        // Legacy bare array favorites.json still loads with no warning.
        std::fs::write(&file, serde_json::to_vec(&favs).unwrap()).unwrap();
        let (legacy_loaded, legacy_warning) = load_favorites_from(&file);
        assert!(legacy_warning.is_none());
        assert_eq!(legacy_loaded.len(), 1);
        assert_eq!(legacy_loaded[0].name, "Standup");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn favorites_locked_at_startup_are_never_overwritten_by_an_empty_list() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("draftr-locked-fav-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("favorites.json");
        let favorite = |name: &str| Favorite { name: name.into(), text: "Text".into(), ..Default::default() };
        save_favorites_to(&file, &[favorite("Standup"), favorite("Review")]).unwrap();
        let before = std::fs::read(&file).unwrap();

        // Another program (backup, antivirus) holds the file while Draftr starts.
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
        let (mut favorites, warning) = load_favorites_guarded(&file);
        assert!(favorites.is_empty() && warning.is_some());
        drop(held);

        favorites.push(favorite("New"));
        assert!(save_favorites_guarded(&file, &favorites).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), before);

        // A readable file lifts the guard.
        let (mut favorites, warning) = load_favorites_guarded(&file);
        assert!(favorites.len() == 2 && warning.is_none());
        favorites.push(favorite("New"));
        save_favorites_guarded(&file, &favorites).unwrap();
        assert_eq!(load_favorites_from(&file).0.len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_in_another_text_encoding_is_set_aside_so_saving_still_works() {
        let dir = std::env::temp_dir().join(format!("draftr-utf16-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("favorites.json");
        let utf16: Vec<u8> = "\u{feff}[]".encode_utf16().flat_map(u16::to_le_bytes).collect();
        std::fs::write(&file, &utf16).unwrap();

        let (favorites, warning, read_only) =
            load_json_with_quarantine_ex(&file, "favorites", parse_favorites_json, Vec::new);
        assert!(favorites.is_empty() && !read_only);
        assert!(warning.unwrap().contains("was moved to favorites.json.corrupt."));
        let kept = std::fs::read_dir(&dir).unwrap().flatten()
            .find(|f| f.file_name().to_string_lossy().contains(".corrupt.")).unwrap();
        assert_eq!(std::fs::read(kept.path()).unwrap(), utf16);
        save_favorites_to(&file, &[Favorite { name: "New".into(), ..Default::default() }]).unwrap();
        assert_eq!(load_favorites_from(&file).0.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_settings_and_favorites_are_quarantined_with_warning_and_schema_defaults() {
        let dir = std::env::temp_dir().join(format!("draftr-corrupt-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Missing file -> defaults with no warning, and is_fresh_install == true.
        let settings_path = dir.join("settings.json");
        let (missing_settings, missing_warn, missing_fresh) = load_settings_with_freshness_from(&settings_path);
        assert_eq!(missing_settings.schema_version, CURRENT_SCHEMA_VERSION);
        assert!(missing_warn.is_none());
        assert!(missing_fresh);

        // Legacy JSON missing schema_version and assistant_* fields deserializes with safe defaults, and is_fresh_install == false.
        std::fs::write(&settings_path, r#"{"hotkey":"Pause","cleanup":false}"#).unwrap();
        let (legacy, legacy_warn, legacy_fresh) = load_settings_with_freshness_from(&settings_path);
        assert!(legacy_warn.is_none());
        assert!(!legacy_fresh);
        assert!(!legacy.dictation_only);
        assert!(!legacy.mode_chosen);
        assert!(!legacy.start_minimized_to_tray);
        assert_eq!(legacy.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(legacy.hotkey, Hotkey::Pause);
        assert!(!legacy.cleanup);
        assert_eq!(legacy.clean_hotkey, None);
        assert_eq!(legacy.assistant_hotkey, None);
        assert_eq!(legacy.assistant_provider, PromptProvider::Local);
        assert!(!legacy.assistant_live_mode);
        assert!(legacy.assistant_live_model.is_empty());
        assert!(legacy.assistant_live_voice.is_empty());
        assert!(legacy.assistant_local_model.is_empty());
        assert!(!legacy.assistant_capture_full_screen);
        assert_eq!(legacy.assistant_lantern_seconds, 2);
        let mut edited = legacy.clone();
        edited.assistant_lantern_seconds = 4;
        let saved = serde_json::to_string(&edited).unwrap();
        let restored: Settings = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.assistant_lantern_seconds, 4);
        assert!(legacy.assistant_speak_reply);
        assert!(!legacy.assistant_use_elevenlabs);
        assert!(!legacy.assistant_use_zonos);
        assert!(legacy.assistant_zonos_url.is_empty());
        assert!(legacy.assistant_zonos_voice.is_empty());
        assert_eq!(legacy.assistant_zonos_style, ZonosVoiceStyle::Natural);
        assert_eq!(legacy.assistant_zonos_speed, 1.0);
        assert!(legacy.assistant_windows_voice.is_empty());
        assert!(legacy.assistant_elevenlabs_voice.is_empty());
        assert!(legacy.assistant_elevenlabs_voice_name.is_empty());

        // Speed clamping handles non-finite, out-of-range, and 0.05 step rounding.
        assert_eq!(clamp_zonos_speed(f32::NAN), 1.0);
        assert_eq!(clamp_zonos_speed(f32::INFINITY), 1.0);
        assert_eq!(clamp_zonos_speed(0.20), 0.75);
        assert_eq!(clamp_zonos_speed(2.50), 1.40);
        assert_eq!(clamp_zonos_speed(1.13), 1.15);

        // Assistant voice fields round-trip cleanly when saved.
        let custom_voice_settings = Settings {
            assistant_windows_voice: "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Speech\\Voices\\Tokens\\TTS_MS_EN-US_ZIRA_11.0".into(),
            assistant_elevenlabs_voice: "EXAVITQu4vr4xnSDxMaL".into(),
            assistant_elevenlabs_voice_name: "Sarah".into(),
            assistant_use_zonos: true,
            assistant_zonos_url: "http://127.0.0.1:1929".into(),
            assistant_zonos_voice: "Savannah_en-American_F_1".into(),
            assistant_zonos_style: ZonosVoiceStyle::Upbeat,
            assistant_zonos_speed: 1.15,
            ..Settings::default()
        };
        let serialized = serde_json::to_string(&custom_voice_settings).unwrap();
        assert!(!serialized.contains("\"clean_hotkey\""), "None clean_hotkey should be omitted");
        std::fs::write(&settings_path, serialized).unwrap();
        let (reloaded, reloaded_warn) = load_settings_from(&settings_path);
        assert!(reloaded_warn.is_none());
        assert_eq!(reloaded.clean_hotkey, None);

        let with_clean = Settings {
            clean_hotkey: Some("ctrl+shift+f8".into()),
            ..Settings::default()
        };
        let with_clean_json = serde_json::to_string(&with_clean).unwrap();
        let roundtrip_clean: Settings = serde_json::from_str(&with_clean_json).unwrap();
        assert_eq!(roundtrip_clean.clean_hotkey.as_deref(), Some("ctrl+shift+f8"));
        assert_eq!(reloaded.assistant_windows_voice, custom_voice_settings.assistant_windows_voice);
        assert_eq!(reloaded.assistant_elevenlabs_voice, "EXAVITQu4vr4xnSDxMaL");
        assert_eq!(reloaded.assistant_elevenlabs_voice_name, "Sarah");
        assert!(reloaded.assistant_use_zonos);
        assert_eq!(reloaded.assistant_zonos_url, "http://127.0.0.1:1929");
        assert_eq!(reloaded.assistant_zonos_voice, "Savannah_en-American_F_1");
        assert_eq!(reloaded.assistant_zonos_style, ZonosVoiceStyle::Upbeat);
        assert_eq!(reloaded.assistant_zonos_speed, 1.15);

        // Corrupt non-empty settings.json is quarantined to settings.json.corrupt.<ts>, and is_fresh_install == false.
        std::fs::write(&settings_path, "{broken settings json").unwrap();
        let (recovered, warn, corrupt_fresh) = load_settings_with_freshness_from(&settings_path);
        assert!(!corrupt_fresh);
        assert_eq!(recovered.schema_version, CURRENT_SCHEMA_VERSION);
        let warn = warn.expect("corrupt settings should emit a warning");
        assert!(warn.contains("settings.json.corrupt."), "got: {warn}");
        assert!(!settings_path.exists(), "corrupt settings.json should be moved aside");
        let quarantined_settings: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with("settings.json.corrupt."))
            .collect();
        assert_eq!(quarantined_settings.len(), 1);
        assert_eq!(
            std::fs::read_to_string(quarantined_settings[0].path()).unwrap(),
            "{broken settings json"
        );

        // Corrupt non-empty favorites.json is quarantined to favorites.json.corrupt.<ts>.
        let fav_path = dir.join("favorites.json");
        std::fs::write(&fav_path, "[broken favorites").unwrap();
        let (favs, fav_warn) = load_favorites_from(&fav_path);
        assert!(favs.is_empty());
        let fav_warn = fav_warn.expect("corrupt favorites should emit a warning");
        assert!(fav_warn.contains("favorites.json.corrupt."), "got: {fav_warn}");
        assert!(!fav_path.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_rotation_preserves_latest_rows_and_allows_outcome_replacement() {
        let dir = std::env::temp_dir().join(format!("draftr-rotate-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("history.jsonl");

        for i in 0..12u32 {
            let entry = HistoryEntry {
                when: "2026-11-29 10:00".into(),
                unix: 1_700_000_000 + u64::from(i),
                raw: format!("Dictation number {i} with enough padding text to trigger rotation"),
                outcome: "saved · delivery not confirmed".into(),
                ..Default::default()
            };
            append_history_row_with_limits(&file, &entry, 450, 300).unwrap();
        }

        let archive = dir.join("history.1.jsonl");
        assert!(archive.exists(), "rotation should create history.1.jsonl");
        assert!(std::fs::metadata(&file).unwrap().len() <= 550);

        let rows = read_history_rows(&file);
        assert!(!rows.is_empty());
        let latest = rows.last().unwrap().clone();
        assert!(latest.raw.starts_with("Dictation number 11"));

        // load_history_from merges history.1.jsonl + history.jsonl chronologically with zero duplicates.
        let archived_rows = read_history_rows(&archive);
        assert!(!archived_rows.is_empty());
        let merged = load_history_from(&dir);
        assert_eq!(merged.len(), archived_rows.len() + rows.len());
        let unix_times: Vec<u64> = merged.iter().map(|r| r.unix).collect();
        let mut sorted_times = unix_times.clone();
        sorted_times.sort_unstable();
        sorted_times.dedup();
        assert_eq!(unix_times, sorted_times, "merged rotated history must stay chronological and deduplicated");

        // Outcome replacement still succeeds on the rotated active file.
        replace_history_outcome(&file, &latest, "paste confirmed").unwrap();
        assert_eq!(
            read_history_rows(&file).last().unwrap().outcome,
            "paste confirmed"
        );
        assert_eq!(
            load_history_from(&dir).last().unwrap().outcome,
            "paste confirmed"
        );

        // Background writer records an error instead of silently swallowing it when confirmation fails.
        let _ = take_history_error();
        let bogus = HistoryEntry { raw: "missing row".into(), ..Default::default() };
        let _ = history_writer().send(HistoryJob::UpdateOutcome {
            path: file.clone(),
            entry: bogus,
            outcome: "paste confirmed".into(),
        });
        flush_history_updates();
        assert!(take_history_error().is_some());

        // api-attempts.txt prunes stale months once size threshold is crossed.
        let attempts_path = dir.join("api-attempts.txt");
        let mut stale = "2026-10\n".repeat(9_000); // > 64 KiB
        stale.push_str("2026-11\n");
        std::fs::write(&attempts_path, stale).unwrap();
        record_api_attempt_at(&attempts_path, "2026-11").unwrap();
        let after = std::fs::read_to_string(&attempts_path).unwrap();
        assert!(!after.contains("2026-10"));
        assert_eq!(after.lines().filter(|line| *line == "2026-11").count(), 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fix_counts_local_ai_backend_and_legacy_deserialization() {
        let zero = FixCounts::default();
        assert!(zero.is_zero());
        assert_eq!(zero.total(), 0);

        let fixes = FixCounts {
            fillers: 3,
            corrections: 2,
            dictionary: 4,
            snippets: 1,
        };
        assert!(!fixes.is_zero());
        assert_eq!(fixes.total(), 10);

        // Saturating total prevents overflow.
        let huge = FixCounts {
            fillers: u32::MAX,
            corrections: 5,
            dictionary: 0,
            snippets: 0,
        };
        assert_eq!(huge.total(), u32::MAX);

        // LocalAiBackend lowercase serde values.
        assert_eq!(serde_json::to_string(&LocalAiBackend::Auto).unwrap(), "\"auto\"");
        assert_eq!(serde_json::to_string(&LocalAiBackend::BuiltIn).unwrap(), "\"builtin\"");
        assert_eq!(serde_json::to_string(&LocalAiBackend::Ollama).unwrap(), "\"ollama\"");
        assert_eq!(serde_json::from_str::<LocalAiBackend>("\"builtin\"").unwrap(), LocalAiBackend::BuiltIn);

        // Legacy HistoryEntry JSON without `fixes` deserializes to zero and omits `fixes` when re-serialized.
        let legacy_hist: HistoryEntry = serde_json::from_str(r#"{"raw":"hello world"}"#).unwrap();
        assert!(legacy_hist.fixes.is_zero());
        let hist_json = serde_json::to_string(&legacy_hist).unwrap();
        assert!(!hist_json.contains("\"fixes\""), "zero FixCounts must be omitted: {hist_json}");

        let with_fixes = HistoryEntry {
            raw: "um hello".into(),
            cleaned: "Hello.".into(),
            fixes,
            ..Default::default()
        };
        let with_fixes_json = serde_json::to_string(&with_fixes).unwrap();
        assert!(with_fixes_json.contains("\"fixes\""));
        let roundtrip: HistoryEntry = serde_json::from_str(&with_fixes_json).unwrap();
        assert_eq!(roundtrip.fixes, fixes);

        // Legacy Settings JSON missing all Wave 1 fields deserializes with exact expected defaults.
        let legacy_settings: Settings =
            serde_json::from_str(r#"{"schema_version":1,"hotkey":"RightCtrl"}"#).unwrap();
        assert_eq!(legacy_settings.schema_version, CURRENT_SCHEMA_VERSION);
        assert!(!legacy_settings.sidebar_collapsed);
        assert_eq!(legacy_settings.local_ai_backend, LocalAiBackend::Auto);
        assert_eq!(legacy_settings.local_ai_model_id, "qwen2.5-1.5b");
        assert_eq!(legacy_settings.local_ai_idle_unload_secs, 180);
        assert!(!legacy_settings.exclude_from_capture);
        assert!(legacy_settings.call_auto_detect);
        assert!(legacy_settings.vibe_coding_enabled);
        assert!(legacy_settings.vibe_coding_roots.is_empty());
        assert!(legacy_settings.toolbox_enabled);
        assert!(legacy_settings.toolbox_file_path.is_empty());
        assert!(legacy_settings.auto_learn_edits);
        assert!(!legacy_settings.mcp_allow_writes);
        assert!(!legacy_settings.deeplink_registered);
        assert!(legacy_settings.dismissed_banners.is_empty());
        assert!(legacy_settings.checklist_completed.is_empty());
        assert!(legacy_settings.checklist_skipped.is_empty());
        assert!(!legacy_settings.checklist_dismissed);
        assert!(!legacy_settings.stacked_messages);
        assert!(!legacy_settings.creator_mode);
        assert_eq!(legacy_settings.sound_pack, "default");
        assert_eq!(
            legacy_settings.lantern_style,
            crate::lantern_style::LanternStyle::ClassicRing
        );

        // Explicit overrides for true-default fields must take effect.
        let overrides: Settings = serde_json::from_str(
            r#"{
                "sidebar_collapsed": true,
                "local_ai_backend": "builtin",
                "local_ai_model_id": "qwen3-4b",
                "local_ai_idle_unload_secs": 300,
                "exclude_from_capture": true,
                "call_auto_detect": false,
                "vibe_coding_enabled": false,
                "vibe_coding_roots": ["G:\\Apps\\Listen"],
                "toolbox_enabled": false,
                "toolbox_file_path": "C:\\Users\\alice\\AppData\\Roaming\\Draftr\\toolbox.md",
                "auto_learn_edits": false,
                "mcp_allow_writes": true,
                "deeplink_registered": true,
                "dismissed_banners": ["quiet_mode"],
                "checklist_completed": ["mic_quiz"],
                "checklist_skipped": ["ai_setup"],
                "checklist_dismissed": true,
                "stacked_messages": true,
                "creator_mode": true,
                "sound_pack": "studio",
                "lantern_style": "lorenz"
            }"#,
        )
        .unwrap();
        assert!(overrides.sidebar_collapsed);
        assert_eq!(overrides.local_ai_backend, LocalAiBackend::BuiltIn);
        assert_eq!(overrides.local_ai_model_id, "qwen3-4b");
        assert_eq!(overrides.local_ai_idle_unload_secs, 300);
        assert!(overrides.exclude_from_capture);
        assert!(!overrides.call_auto_detect);
        assert!(!overrides.vibe_coding_enabled);
        assert_eq!(overrides.vibe_coding_roots, vec!["G:\\Apps\\Listen"]);
        assert!(!overrides.toolbox_enabled);
        assert_eq!(
            overrides.toolbox_file_path,
            "C:\\Users\\alice\\AppData\\Roaming\\Draftr\\toolbox.md"
        );
        assert!(!overrides.auto_learn_edits);
        assert!(overrides.mcp_allow_writes);
        assert!(overrides.deeplink_registered);
        assert_eq!(overrides.dismissed_banners, vec!["quiet_mode"]);
        assert_eq!(overrides.checklist_completed, vec!["mic_quiz"]);
        assert_eq!(overrides.checklist_skipped, vec!["ai_setup"]);
        assert!(overrides.checklist_dismissed);
        assert!(overrides.stacked_messages);
        assert!(overrides.creator_mode);
        assert_eq!(overrides.sound_pack, "studio");
        assert_eq!(
            overrides.lantern_style,
            crate::lantern_style::LanternStyle::Lorenz
        );
    }

    #[test]
    fn speech_model_choice_keeps_existing_people_on_parakeet() {
        let base = std::env::temp_dir().join(format!("draftr-pick-model-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (app, downloads) = (base.join("app"), base.join("downloads"));
        std::fs::create_dir_all(&app).unwrap();
        std::fs::create_dir_all(&downloads).unwrap();
        let cached = base.join("cache").join(PARAKEET_FILE);
        let pick = |configured: &str| pick_speech_model(configured, Some(&app), &downloads, &cached);
        let put = |dir: &Path, name: &str| {
            std::fs::write(dir.join(name), b"GGUF").unwrap();
            dir.join(name)
        };

        // Nothing installed: the old cache path, as before.
        assert_eq!(pick(""), cached);
        // Draftr came without a model and downloaded one: any of them works, Cohere first.
        for name in OTHER_DOWNLOADED_FILES.iter().rev() {
            let only = put(&downloads, name);
            assert_eq!((pick(""), pick(&cached.to_string_lossy())), (only.clone(), only));
        }
        // A copy in the cache was used before, so it stays ahead of them.
        std::fs::create_dir_all(cached.parent().unwrap()).unwrap();
        std::fs::write(&cached, b"GGUF").unwrap();
        assert_eq!(pick(""), cached);
        std::fs::remove_file(&cached).unwrap();
        // A new download has only Cohere.
        let cohere = put(&app, COHERE_FILE);
        assert_eq!(pick(""), cohere);
        // Someone whose old folder is gone still gets a working model.
        assert_eq!(pick(r"C:\Old Draftr\models\parakeet-unified-en-0.6b-Q8_0.gguf"), cohere);
        // A copy in the Hugging Face cache counts once someone chose it.
        std::fs::write(&cached, b"GGUF").unwrap();
        assert_eq!((pick(""), pick(&cached.to_string_lossy())), (cohere.clone(), cached.clone()));
        // Downloading Parakeet doesn't switch anyone who is on Cohere, even after a move.
        let downloaded = put(&downloads, PARAKEET_FILE);
        assert_eq!(pick(&cohere.to_string_lossy()), cohere);
        assert_eq!(pick(r"C:\Old Draftr\models\cohere-transcribe-2.0-nano-Q8_0.gguf"), cohere);
        // Choosing Parakeet clears the setting.
        assert_eq!(pick(""), downloaded);
        // An existing folder that also received the new files keeps Parakeet.
        let packaged = put(&app, PARAKEET_FILE);
        assert_eq!(pick(""), packaged);
        // A file the person picked always wins, and network paths never do.
        let custom = put(&base, "my-model.gguf");
        assert_eq!(pick(&custom.to_string_lossy()), custom);
        assert_eq!(pick(r"\\server\share\cohere-transcribe-2.0-nano-Q8_0.gguf"), packaged);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn data_dir_and_platform_hotkeys_are_valid() {
        let dir = data_dir();
        assert!(dir.ends_with("Draftr"));
        #[cfg(target_os = "macos")]
        if std::env::var_os("HOME").is_some_and(|v| !v.is_empty()) {
            let s = dir.to_string_lossy();
            assert!(
                s.contains("Library/Application Support/Draftr"),
                "macOS data_dir must use Application Support, got {s}"
            );
            assert_eq!(Settings::default().hotkey, Hotkey::RightAlt);
        }
        #[cfg(target_os = "macos")]
        {
            assert!(apple_perf_core_count().is_none_or(|n| n >= 1));
            assert!(default_speech_threads() >= 1);
        }
        #[cfg(windows)]
        assert_eq!(Settings::default().hotkey, Hotkey::RightCtrl);
        assert!(!Hotkey::platform_all().is_empty());
    }

    #[test]
    fn speech_language_defaults_to_en_and_normalizes() {
        let legacy: Settings = serde_json::from_str(r#"{"schema_version":1}"#).unwrap();
        assert_eq!(legacy.speech_language, "en");
        assert_eq!(normalize_speech_language("  EN "), "en");
        assert_eq!(normalize_speech_language("AUTO"), "auto");
        assert_eq!(normalize_speech_language("es"), "es");
        assert_eq!(normalize_speech_language("FR"), "fr");
        assert_eq!(normalize_speech_language(""), "en");
        assert_eq!(normalize_speech_language("english"), "en");
        assert_eq!(normalize_speech_language("12"), "en");
    }

    #[test]
    fn app_icon_store_deduplicates_and_prefers_sharp() {
        let dir = std::env::temp_dir().join(format!(
            "draftr-app-icons-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let blurry = "iVBORw0KGgoAAAANSUhEUgAAABAAAAAQblurry";
        let sharp = "iVBORw0KGgoAAAANSUhEUgAAAIAAAACAsharp";
        let mut cache = HashMap::new();

        assert!(record_app_icon_in(&dir, &mut cache, "Code.exe", blurry));
        assert_eq!(cache.get("code.exe").map(String::as_str), Some(blurry));
        // Duplicate non-sharp write is a no-op.
        assert!(!record_app_icon_in(&dir, &mut cache, "code.exe", "iVBORw0KGgoother"));
        // Sharp icon upgrades the stored entry.
        assert!(record_app_icon_in(&dir, &mut cache, "Code.exe", sharp));
        assert_eq!(cache.get("code.exe").map(String::as_str), Some(sharp));
        // Blurry icon never downgrades a sharp icon.
        assert!(!record_app_icon_in(&dir, &mut cache, "Code.exe", blurry));

        let reloaded = load_app_icons_from(&dir);
        assert_eq!(reloaded.get("code.exe").map(String::as_str), Some(sharp));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_openai_models_that_were_switched_off_are_replaced() {
        let load = |model: &str| {
            let json = serde_json::json!({ "schema_version": 1, "openai_model": model });
            serde_json::from_value::<Settings>(json).unwrap().openai_model
        };
        for old in ["gpt-5-mini", "gpt-5", " GPT-5-Mini ", "gpt-5-mini-2025-08-07", "gpt-5-2025-08-07"] {
            assert_eq!(load(old), "gpt-6.1-terra", "{old}");
        }
        for kept in ["gpt-6.1-terra", "gpt-6-luna", "gpt-5.2", "gpt-5-nano", "gpt-4.1", "gpt-4.1-mini", "o3-mini", "my-model", ""] {
            assert_eq!(load(kept), kept);
        }
        for (model, _) in OPENAI_MODEL_PRESETS {
            assert_eq!(load(model), *model, "Draftr must not offer a model that was switched off");
        }
        assert_eq!(OPENAI_MODEL_PRESETS[0].0, default_openai_model());
    }

    #[test]
    fn cloud_model_presets_defaults_and_validators() {
        let legacy: Settings =
            serde_json::from_str(r#"{"schema_version":1,"hotkey":"RightCtrl"}"#).unwrap();
        assert_eq!(legacy.openai_model, "gpt-6.1-terra");
        assert_eq!(legacy.gemini_model, "gemini-3.5-flash-lite");

        assert_eq!(validate_openai_model("  gpt-5  ").unwrap(), "gpt-5");
        assert!(validate_openai_model("").is_err());
        assert!(validate_openai_model("gpt 5").is_err());

        assert_eq!(
            validate_gemini_model("  gemini-3.6-flash ").unwrap(),
            "gemini-3.6-flash"
        );
        assert!(validate_gemini_model("gpt-5").is_err());
        assert!(validate_gemini_model("gemini-").is_err());

        let s = Settings {
            claude_model: "claude-sonnet-5-5".into(),
            openai_model: "gpt-5".into(),
            gemini_model: "gemini-3.8-flash".into(),
            ..Default::default()
        };
        assert_eq!(
            PromptProvider::Local.model_for_settings("qwen3.5:4b", &s),
            "qwen3.5:4b"
        );
        assert_eq!(
            PromptProvider::Anthropic.model_for_settings("", &s),
            "claude-sonnet-5-5"
        );
        assert_eq!(PromptProvider::OpenAi.model_for_settings("", &s), "gpt-5");
        assert_eq!(
            PromptProvider::Gemini.model_for_settings("", &s),
            "gemini-3.8-flash"
        );
    }

    #[test]
    fn dictation_only_effective_helpers_and_freshness_flag() {
        let mut s = Settings::default();
        assert!(!s.dictation_only);
        assert!(!s.mode_chosen);
        assert!(!s.start_minimized_to_tray);

        s.destination = Destination::Workspace;
        s.call_auto_detect = true;
        s.vibe_coding_enabled = true;
        s.toolbox_enabled = true;
        s.toolbox_file_path = r"C:\dev\toolbox.md".into();
        s.command_hotkey = Some(Hotkey::RightShift);
        s.assistant_hotkey = Some(Hotkey::Pause);

        assert_eq!(s.effective_destination(), Destination::Workspace);
        assert!(s.effective_call_auto_detect());
        assert!(s.effective_vibe_coding());
        assert!(s.effective_toolbox());
        assert_eq!(s.effective_command_hotkey(), Some(Hotkey::RightShift));
        assert_eq!(s.effective_assistant_hotkey(), Some(Hotkey::Pause));

        s.dictation_only = true;
        assert_eq!(s.effective_destination(), Destination::LastApp);
        assert!(!s.effective_call_auto_detect());
        assert!(!s.effective_vibe_coding());
        assert!(!s.effective_toolbox());
        assert_eq!(s.effective_command_hotkey(), None);
        assert_eq!(s.effective_assistant_hotkey(), None);
        // Saved fields stay intact for lossless switching back to Full Workspace.
        assert_eq!(s.destination, Destination::Workspace);
        assert_eq!(s.command_hotkey, Some(Hotkey::RightShift));
        assert_eq!(s.assistant_hotkey, Some(Hotkey::Pause));

        // Empty existing settings.json is not a fresh install.
        let dir = std::env::temp_dir().join(format!("draftr-freshness-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        assert!(load_settings_with_freshness_from(&path).2);
        std::fs::write(&path, "").unwrap();
        let (_, empty_warn, empty_fresh) = load_settings_with_freshness_from(&path);
        assert!(empty_warn.is_none());
        assert!(!empty_fresh);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn find_exe_in_dirs_picks_first_existing_file_in_order() {
        let root = std::env::temp_dir().join(format!("draftr-find-exe-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir_a = root.join("a");
        let dir_b = root.join("b");
        let dir_c = root.join("c");
        std::fs::create_dir_all(&dir_a).unwrap();
        std::fs::create_dir_all(&dir_b).unwrap();
        std::fs::create_dir_all(&dir_c).unwrap();

        let exe_b = dir_b.join("whisper-server");
        let exe_c = dir_c.join("whisper-server");
        std::fs::write(&exe_b, b"b").unwrap();
        std::fs::write(&exe_c, b"c").unwrap();

        let found = find_exe_in_dirs("whisper-server", &[dir_a.clone(), dir_b, dir_c.clone()]);
        assert_eq!(found, Some(exe_b));
        assert_eq!(find_exe_in_dirs("missing-bin", &[dir_a, dir_c]), None);
        assert_eq!(
            find_exe_in_dirs("Cargo.toml", &[PathBuf::new(), PathBuf::from(".")]),
            None,
            "empty or relative PATH entries must never match files in CWD"
        );
        assert_eq!(find_system_exe("draftr-nonexistent-test-bin-99999"), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn load_settings_from_strict_errors_on_corrupt_json_without_quarantining() {
        let dir = std::env::temp_dir().join(format!(
            "draftr-strict-settings-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");

        // Missing file returns defaults cleanly.
        let missing = load_settings_from_strict(&path).expect("missing file should default");
        assert_eq!(missing.schema_version, CURRENT_SCHEMA_VERSION);

        // Valid JSON returns parsed Settings.
        let custom = Settings {
            quiet_mode: true,
            ..Default::default()
        };
        write_settings(&path, &custom).unwrap();
        let loaded = load_settings_from_strict(&path).expect("valid JSON should parse");
        assert!(loaded.quiet_mode);

        // Corrupt JSON returns Err and leaves the file untouched (no quarantine, no overwrite).
        std::fs::write(&path, "{corrupt settings").unwrap();
        let err = load_settings_from_strict(&path).unwrap_err();
        assert!(!err.is_empty());
        assert!(path.exists(), "corrupt file must remain in place");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{corrupt settings");
        let quarantined: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().contains(".corrupt."))
            .collect();
        assert!(quarantined.is_empty(), "strict loader must not quarantine");

        // Empty existing file also errors instead of defaulting.
        std::fs::write(&path, "").unwrap();
        assert!(load_settings_from_strict(&path).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn accented_folder_names_are_checked_without_crashing() {
        for local in [r"\\?\C:\École\model.gguf", r"\\?\D:\Übung\transcribe.dll", r"C:\École\model.gguf"] {
            assert!(!is_disallowed_network_or_device_path(local), "{local}");
        }
        for blocked in [r"\\?\UNC\srv\École", r"\\?\unc\srv\share", r"\\?\éa", r"\\?\aбв\x", r"\\?\"] {
            assert!(is_disallowed_network_or_device_path(blocked), "{blocked}");
        }
    }

    #[test]
    fn settings_load_outcome_and_locked_rmw_preserve_disk_and_block_unc_speech_overrides() {
        let dir = std::env::temp_dir().join(format!("draftr-f12-s1-storage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // 1. Non-NotFound read error (directory sitting at settings.json) sets read_only_on_disk = true.
        let blocked_dir = dir.join("blocked");
        std::fs::create_dir_all(blocked_dir.join("settings.json")).unwrap();
        let blocked = load_settings_with_outcome_from(&blocked_dir.join("settings.json"));
        assert!(blocked.read_only_on_disk, "unreadable settings.json must arm read-only guard");
        assert!(blocked.warning.is_some());

        // 2. Quarantined corrupt JSON moves file aside and stays writable (read_only_on_disk = false).
        let corrupt_dir = dir.join("corrupt");
        std::fs::create_dir_all(&corrupt_dir).unwrap();
        let corrupt_path = corrupt_dir.join("settings.json");
        std::fs::write(&corrupt_path, "{broken json").unwrap();
        let quarantined = load_settings_with_outcome_from(&corrupt_path);
        assert!(
            !quarantined.read_only_on_disk,
            "successfully quarantined corrupt settings.json must stay writable"
        );
        assert!(quarantined.warning.is_some());

        // 3. 0-byte settings.json is writable and mutate_settings_locked_at succeeds while corrupt JSON fails closed.
        let rmw_dir = dir.join("rmw");
        std::fs::create_dir_all(&rmw_dir).unwrap();
        let rmw_path = rmw_dir.join("settings.json");
        std::fs::write(&rmw_path, "").unwrap();
        let empty_out = load_settings_with_outcome_from(&rmw_path);
        assert!(!empty_out.read_only_on_disk);
        let updated = mutate_settings_locked_at(&rmw_path, |s| {
            s.quiet_mode = true;
        })
        .expect("0-byte settings.json must succeed under locked RMW");
        assert!(updated.quiet_mode);

        std::fs::write(&rmw_path, "{corrupt").unwrap();
        assert!(
            mutate_settings_locked_at(&rmw_path, |s| s.quiet_mode = false).is_err(),
            "corrupt settings.json must fail closed under locked RMW"
        );

        // 4. UNC/device overrides on transcribe_dir and speech_model are ignored.
        for bad in [
            r"\\attacker\share\transcribe",
            "//attacker/share/model.gguf",
            r"\\?\UNC\attacker\share\model.gguf",
            r"\\.\PhysicalDrive0",
        ] {
            let td = effective_transcribe_dir(bad);
            assert!(
                !is_disallowed_network_or_device_path(&td.to_string_lossy()),
                "effective_transcribe_dir leaked UNC/device path: {td:?}"
            );
            let sm = effective_speech_model(bad);
            assert!(
                !is_disallowed_network_or_device_path(&sm.to_string_lossy()),
                "effective_speech_model leaked UNC/device path: {sm:?}"
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn data_write_lock_acquires_and_releases_cleanly() {
        let lock = DataWriteLock::acquire().expect("first DataWriteLock acquire");
        drop(lock);
        let handle = std::thread::spawn(|| {
            let thread_lock = DataWriteLock::acquire().expect("cross-thread acquire after drop");
            drop(thread_lock);
        });
        handle.join().expect("lock worker thread should finish cleanly");
        let reacquired = DataWriteLock::acquire().expect("re-acquire after worker thread");
        drop(reacquired);
    }

    #[test]
    fn f13_slice1_verified_sibling_exe_matching() {
        let own = Path::new(r"G:\Apps\Draftr\draftr-cli.exe");
        assert!(is_verified_sibling_draftr_exe(own, Path::new(r"G:\Apps\Draftr\Draftr.exe")));
        assert!(is_verified_sibling_draftr_exe(own, Path::new(r"G:\Apps\Draftr\Draftr.exe.old")));
        assert!(is_verified_sibling_draftr_exe(own, Path::new(r"\\?\G:\Apps\Draftr\draftr.exe.old.12345.1")));
        assert!(!is_verified_sibling_draftr_exe(own, Path::new(r"C:\Temp\Draftr.exe")));
        assert!(!is_verified_sibling_draftr_exe(own, Path::new(r"G:\Apps\Draftr\explorer.exe")));
        assert!(!is_verified_sibling_draftr_exe(own, Path::new(r"G:\Apps\Draftr\Draftr.exe.evil.exe")));
        assert!(!is_verified_sibling_draftr_exe(own, Path::new(r"G:\Apps\Draftr\Draftr.exe.old.evil.exe")));
    }

    #[cfg(windows)]
    #[test]
    fn f13_review_single_instance_mutex_name_and_detection() {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::CreateMutexW;

        assert_eq!(SINGLE_INSTANCE_MUTEX_NAME, "Local\\DraftrSingleInstance");
        let unique = format!("Local\\DraftrTestMutexProbe_{}", std::process::id());
        assert!(!is_named_mutex_held(&unique));
        let wide = to_wide_null(&unique);
        let h = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
        assert!(!h.is_null(), "CreateMutexW should succeed");
        assert!(is_named_mutex_held(&unique));
        unsafe { CloseHandle(h) };
        assert!(!is_named_mutex_held(&unique));
    }

    #[test]
    fn f13_slice2_unknown_json_fields_preserved_across_stores() {
        let s_raw = r#"{"schema_version":1,"future_v2_flag":true,"future_nested":{"k":42}}"#;
        let s: Settings = serde_json::from_str(s_raw).unwrap();
        let s_out: serde_json::Value = serde_json::to_value(&s).unwrap();
        assert_eq!(s_out["future_v2_flag"], serde_json::json!(true));
        assert_eq!(s_out["future_nested"]["k"], serde_json::json!(42));

        let d: crate::dictionary::DictionaryStore = serde_json::from_str(s_raw).unwrap();
        assert_eq!(serde_json::to_value(&d).unwrap()["future_v2_flag"], serde_json::json!(true));

        let f: crate::scratchpad::FolderStore = serde_json::from_str(s_raw).unwrap();
        assert_eq!(serde_json::to_value(&f).unwrap()["future_v2_flag"], serde_json::json!(true));

        let sp: crate::scratchpad::ScratchpadStore = serde_json::from_str(s_raw).unwrap();
        assert_eq!(serde_json::to_value(&sp).unwrap()["future_v2_flag"], serde_json::json!(true));

        let t: crate::tasks::TaskStore = serde_json::from_str(s_raw).unwrap();
        assert_eq!(serde_json::to_value(&t).unwrap()["future_v2_flag"], serde_json::json!(true));

        let m: crate::meeting::MeetingNote = serde_json::from_str(s_raw).unwrap();
        assert_eq!(serde_json::to_value(&m).unwrap()["future_v2_flag"], serde_json::json!(true));

        let tr: crate::transforms::TransformStore = serde_json::from_str(s_raw).unwrap();
        assert_eq!(serde_json::to_value(&tr).unwrap()["future_v2_flag"], serde_json::json!(true));
    }

    #[cfg(unix)]
    #[test]
    fn instance_lock_probe_handles_missing_unlocked_shared_and_exclusive_states() {
        use std::os::fd::AsRawFd;

        let dir = std::env::temp_dir().join(format!(
            "draftr-instance-lock-probe-{}-{}",
            std::process::id(),
            now_unix()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let lock_path = dir.join(MACOS_INSTANCE_LOCK_FILENAME);

        // 1. Missing lock file returns false and must not create the file.
        assert!(!is_instance_lock_held_at(&dir));
        assert!(
            !lock_path.exists(),
            "read-only probe must not create a missing .instance.lock file"
        );

        // 2. Existing unlocked file and concurrent shared-lock reader both report false.
        let unlocked = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .unwrap();
        assert!(!is_instance_lock_held_at(&dir));
        let rc_sh = unsafe { libc::flock(unlocked.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) };
        assert_eq!(rc_sh, 0, "LOCK_SH on unlocked file should succeed");
        assert!(
            !is_instance_lock_held_at(&dir),
            "concurrent LOCK_SH probe must not falsely report GUI running"
        );
        unsafe { libc::flock(unlocked.as_raw_fd(), libc::LOCK_UN) };
        drop(unlocked);

        // 3. Exclusive lock holder (GUI single_instance) is detected, even from the same process.
        let holder = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .unwrap();
        let rc_ex = unsafe { libc::flock(holder.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        assert_eq!(rc_ex, 0, "LOCK_EX should succeed");
        assert!(
            is_instance_lock_held_at(&dir),
            "probe must detect active LOCK_EX GUI holder"
        );

        // 4. Releasing the exclusive holder clears detection immediately.
        drop(holder);
        assert!(
            !is_instance_lock_held_at(&dir),
            "probe must report false immediately after LOCK_EX holder exits"
        );

        // 5. Symlink at .instance.lock must be refused without following (O_NOFOLLOW).
        let target_path = dir.join("real-target.lock");
        let target_holder = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&target_path)
            .unwrap();
        assert_eq!(
            unsafe { libc::flock(target_holder.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
            0
        );
        let _ = std::fs::remove_file(&lock_path);
        std::os::unix::fs::symlink(&target_path, &lock_path).unwrap();
        assert!(
            !is_instance_lock_held_at(&dir),
            "probe must not follow a symlinked .instance.lock"
        );
        drop(target_holder);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn effective_transcribe_dir_prefers_v060_over_persisted_legacy_v042_default() {
        let root = std::env::temp_dir().join(format!("draftr-transcribe-dir-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let exe_dir = root.join("app");
        let local_appdata = root.join("local");
        let bundled_042 = exe_dir.join("runtime").join(LEGACY_TRANSCRIBE_DIR_NAME);
        let managed_060 = local_appdata.join("Draftr").join("runtimes").join(CURRENT_TRANSCRIBE_DIR_NAME);
        let custom_dir = root.join("custom-speech");
        std::fs::create_dir_all(&bundled_042).unwrap();
        std::fs::create_dir_all(&managed_060).unwrap();
        std::fs::create_dir_all(&custom_dir).unwrap();
        let valid_contract = format!(
            r#"{{"version":"{}","header_hash":"{}"}}"#,
            TRANSCRIBE_V060_VERSION, TRANSCRIBE_V060_HEADER_HASH
        );
        std::fs::write(bundled_042.join("transcribe.dll"), b"042").unwrap();
        std::fs::write(managed_060.join("transcribe.dll"), b"060").unwrap();
        // Without a valid contract.json, a corrupt/partial 0.6.0 folder falls back safely to 0.4.2.
        assert_eq!(
            resolve_effective_transcribe_dir("", Some(&exe_dir), Some(&local_appdata)),
            bundled_042
        );
        std::fs::write(managed_060.join("contract.json"), &valid_contract).unwrap();
        std::fs::write(custom_dir.join("transcribe.dll"), b"custom").unwrap();

        // Persisted legacy bundled 0.4.2 path in settings.json must NOT shadow newly installed 0.6.0.
        let resolved = resolve_effective_transcribe_dir(
            &bundled_042.to_string_lossy(),
            Some(&exe_dir),
            Some(&local_appdata),
        );
        assert_eq!(resolved, managed_060);

        // Genuine custom path with transcribe.dll IS still honored.
        let custom_resolved = resolve_effective_transcribe_dir(
            &custom_dir.to_string_lossy(),
            Some(&exe_dir),
            Some(&local_appdata),
        );
        assert_eq!(custom_resolved, custom_dir);

        // Bundled 0.6.0 takes top priority over managed 0.6.0.
        let bundled_060 = exe_dir.join("runtime").join(CURRENT_TRANSCRIBE_DIR_NAME);
        std::fs::create_dir_all(&bundled_060).unwrap();
        std::fs::write(bundled_060.join("transcribe.dll"), b"b060").unwrap();
        std::fs::write(bundled_060.join("contract.json"), &valid_contract).unwrap();
        let bundled_win = resolve_effective_transcribe_dir("", Some(&exe_dir), Some(&local_appdata));
        assert_eq!(bundled_win, bundled_060);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn effective_transcribe_dir_falls_back_to_v042_when_v060_absent() {
        let root = std::env::temp_dir().join(format!("draftr-transcribe-fallback-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let exe_dir = root.join("app");
        let local_appdata = root.join("local");
        let bundled_042 = exe_dir.join("runtime").join(LEGACY_TRANSCRIBE_DIR_NAME);
        std::fs::create_dir_all(&bundled_042).unwrap();
        std::fs::write(bundled_042.join("transcribe.dll"), b"042").unwrap();

        let resolved = resolve_effective_transcribe_dir("", Some(&exe_dir), Some(&local_appdata));
        assert_eq!(resolved, bundled_042);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parse_transcribe_contract_version_and_hash() {
        let root = std::env::temp_dir().join(format!("draftr-contract-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        assert_eq!(read_transcribe_contract(&root), None);

        std::fs::write(
            root.join("contract.json"),
            r#"{"version":"0.6.0","header_hash":"bbf5386cbd965136","backends":["vulkan","cpu"]}"#,
        )
        .unwrap();
        assert_eq!(
            read_transcribe_contract(&root),
            Some(("0.6.0".to_owned(), "bbf5386cbd965136".to_owned()))
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
