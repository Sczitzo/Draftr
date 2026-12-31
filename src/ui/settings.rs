//! Pure-Rust native egui Settings page (Power Workbench with border-inline titled panels)
//! and interactive Hotkey Picker modal.

use crate::app::Page;
use crate::automation;
use crate::cleanup;
use crate::lantern_anim::VoicePalette;
use crate::lantern_style::LanternStyle;
use crate::local_llm::{self, LOCAL_LLM_CATALOG};
use crate::models::{
    self, APPLE_SPEECH_ID, CLEANUP_CATALOG, PARAKEET_ID, QWEN3_ASR_ID, SPEECH_CATALOG,
};
use crate::speech_picks;
use crate::storage::{
    Destination, Hotkey, LocalAiBackend, PromptProvider, PromptTarget, SpeechChoice,
    ZonosVoiceStyle, CLAUDE_MODEL_PRESETS, GEMINI_MODEL_PRESETS, OPENAI_MODEL_PRESETS,
};
use crate::theme::{blend, LayoutId, Palette, ThemeId};
use crate::ui::permission_notice;
use crate::ui::personalize;
use crate::ui::widgets::{self, grouped_pref_row};
use crate::ui::{
    AssistantTtsBackend, HotkeyModalState, SettingsSection, SettingsUiState, UiAction, UiView,
};
use crate::winput;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, Event, FontFamily, FontId, Frame, Id,
    Key, Layout, Margin, Modifiers, Order, ProgressBar, Rect, RichText, Sense, Slider, Stroke,
    StrokeKind, TextEdit, Ui,
};

pub(crate) mod page;

const WORKBENCH_TWO_COL_MIN_W: f32 = 740.0;

fn workbench_two_col(
    ui: &mut Ui,
    avail_w: f32,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
    left: impl FnOnce(&mut Ui, &mut SettingsUiState, &mut Vec<UiAction>),
    right: impl FnOnce(&mut Ui, &mut SettingsUiState, &mut Vec<UiAction>),
) {
    let gap = 14.0_f32;
    let col_w = ((avail_w - gap) * 0.5).max(260.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(col_w);
            ui.set_max_width(col_w);
            left(ui, state, actions);
        });
        ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(col_w);
            ui.set_max_width(col_w);
            right(ui, state, actions);
        });
    });
}
pub(crate) const DEFAULT_MIC_LABEL: &str = "Use Windows default microphone";
pub(crate) const SOUND_PACK_OPTIONS: &[(&str, &str)] = &[
    ("default", "Default"),
    ("soft", "Soft"),
    ("crisp", "Crisp"),
    ("minimal", "Minimal"),
];
/// The sound choices: the style's own recordings first when a redesign is on, then the four packs.
/// Also returns the one in use.
pub(crate) fn sound_choices(s: &crate::storage::Settings) -> (Vec<(&'static str, &'static str)>, &'static str) {
    let look = s.effective_look();
    let own = (look != crate::look_style::Look::Original).then(|| ("look", look.label()));
    let saved = s.sound_pack.trim();
    let current = if crate::look::own_sounds(s).is_some() {
        "look"
    } else {
        SOUND_PACK_OPTIONS.iter().find(|&&(id, _)| id.eq_ignore_ascii_case(saved)).map_or("default", |&(id, _)| id)
    };
    (own.into_iter().chain(SOUND_PACK_OPTIONS.iter().copied()).collect(), current)
}

pub(crate) fn pick_sounds(id: &str) -> UiAction {
    if id == "look" {
        UiAction::SetLookSounds(true)
    } else {
        UiAction::SetSoundPack(id.to_owned())
    }
}

const MCP_CLIENT_BUTTONS: &[(&str, &str)] = &[
    ("claude-desktop", "Claude Desktop"),
    ("cursor", "Cursor"),
    ("antigravity", "Antigravity"),
    ("vscode", "VS Code"),
];
const CLI_EXAMPLE_COMMANDS: &[(&str, &str)] = &[
    ("List recent meetings (JSON)", "draftr-cli meetings list --json"),
    ("List unified open tasks (JSON)", "draftr-cli tasks list --json"),
    ("Export Insights & Voice Profile", "draftr-cli insights --profile --json"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SettingsSearchTarget {
    Tab,
    ScreenAssistant,
    VoiceModal { kind: u8, ai_tab: Option<u8> },
    FineTune,
    WritingSamples,
    McpPreview,
}

#[derive(Clone, Copy, Debug)]
struct SettingsSearchEntry {
    section: SettingsSection,
    title: &'static str,
    location: &'static str,
    keywords: &'static str,
    dictation_only_ok: bool,
    target: SettingsSearchTarget,
    target_key: &'static str,
}

/// The Mac permissions card in System.
const PERMISSIONS_KEY: &str = "system.permissions";

const SETTINGS_SEARCH_INDEX: &[SettingsSearchEntry] = &[
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "Dictation & clean hotkeys",
        location: "General · Dictation",
        keywords: "general hotkey dictation clean paste mouse button right ctrl controller",
        dictation_only_ok: true,
        target: SettingsSearchTarget::Tab,
        target_key: "general.dictation",
    },
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "Microphone",
        location: "General · Dictation",
        keywords: "mic input device audio recording sound default",
        dictation_only_ok: true,
        target: SettingsSearchTarget::Tab,
        target_key: "general.microphone",
    },
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "Command Mode & dictation delivery",
        location: "General · Dictation",
        keywords: "command mode hotkey right alt after dictation destination workspace last app",
        dictation_only_ok: false,
        target: SettingsSearchTarget::Tab,
        target_key: "general.dictation",
    },
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "App mode, startup & behavior",
        location: "General · Behavior",
        keywords: "app mode dictation only full workspace start minimized tray quiet whisper mode media pause resume audio playback music duck stacked messages preview floating card lantern classic dodge drag only sound cues sound pack chime clipboard auto learn edits",
        dictation_only_ok: true,
        target: SettingsSearchTarget::Tab,
        target_key: "general.behavior",
    },
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "Screen Assistant · Capture, AI & Voice",
        location: "General > Screen Assistant",
        keywords: "screen assistant ask screen privacy screenshot lantern hide reply after close floating bar seconds timer capture scope vision gemini live zonos elevenlabs windows voice tts speak voice speed tone audio active window monitor",
        dictation_only_ok: false,
        target: SettingsSearchTarget::ScreenAssistant,
        target_key: "screen_assistant.tts",
    },
    SettingsSearchEntry {
        section: SettingsSection::VoiceAi,
        title: "Voice recognition models & benchmarks",
        location: "Voice & AI > Speech models",
        keywords: "voice recognition speech engine language parakeet whisper local cpu download accuracy benchmark offline on device internet",
        dictation_only_ok: true,
        target: SettingsSearchTarget::VoiceModal { kind: 1, ai_tab: None },
        target_key: "voice_ai.speech_models",
    },
    SettingsSearchEntry {
        section: SettingsSection::VoiceAi,
        title: "AI cleanup, GPU memory & rewording",
        location: "Voice & AI",
        keywords: "in-app dictate ai cleanup gpu memory vram unload idle rewording keep words tighten",
        dictation_only_ok: true,
        target: SettingsSearchTarget::Tab,
        target_key: "voice_ai.ai_models",
    },
    SettingsSearchEntry {
        section: SettingsSection::VoiceAi,
        title: "AI writing models, Ollama & benchmarks",
        location: "Voice & AI > AI models",
        keywords: "ai writing model built-in local llm llama server qwen ollama benchmark vram",
        dictation_only_ok: true,
        target: SettingsSearchTarget::VoiceModal { kind: 2, ai_tab: Some(0) },
        target_key: "voice_ai.ai_models",
    },
    SettingsSearchEntry {
        section: SettingsSection::VoiceAi,
        title: "Download more AI models",
        location: "Voice & AI > AI models",
        keywords: "download more install ai model gguf qwen builtin ollama",
        dictation_only_ok: true,
        target: SettingsSearchTarget::VoiceModal { kind: 2, ai_tab: Some(1) },
        target_key: "voice_ai.ai_models",
    },
    SettingsSearchEntry {
        section: SettingsSection::VoiceAi,
        title: "Writing preferences & dictation tone",
        location: "Voice & AI · Writing preferences",
        keywords: "writing preferences tone style dictation tone very casual casual neutral formal excited polished technical compare presets",
        dictation_only_ok: false,
        target: SettingsSearchTarget::Tab,
        target_key: "voice_ai.writing_tone",
    },
    SettingsSearchEntry {
        section: SettingsSection::VoiceAi,
        title: "Fine-tune formatting switches",
        location: "Voice & AI > Fine-tune",
        keywords: "fine-tune lowercase first letter drop final period keep contractions filler words auto cleanup level",
        dictation_only_ok: false,
        target: SettingsSearchTarget::FineTune,
        target_key: "voice_ai.fine_tune",
    },
    SettingsSearchEntry {
        section: SettingsSection::VoiceAi,
        title: "Writing samples",
        location: "Voice & AI > Writing samples",
        keywords: "writing samples saved samples formatting rules context personal work email code",
        dictation_only_ok: false,
        target: SettingsSearchTarget::WritingSamples,
        target_key: "voice_ai.writing_samples",
    },
    SettingsSearchEntry {
        section: SettingsSection::VoiceAi,
        title: "App exceptions",
        location: "Voice & AI · App exceptions",
        keywords: "app exceptions auto-match by app app tone",
        dictation_only_ok: false,
        target: SettingsSearchTarget::Tab,
        target_key: "voice_ai.app_exceptions",
    },
    SettingsSearchEntry {
        section: SettingsSection::VoiceAi,
        title: "Dictionary & voice snippets",
        location: "Voice & AI",
        keywords: "dictionary voice snippets expansion triggers",
        dictation_only_ok: true,
        target: SettingsSearchTarget::Tab,
        target_key: "voice_ai.dictionary",
    },
    SettingsSearchEntry {
        section: SettingsSection::Appearance,
        title: "Style: Original, Command deck or The Line",
        location: "Appearance · Style",
        keywords: "style look skin redesign original classic command deck the line character companion day night sounds",
        dictation_only_ok: true,
        target: SettingsSearchTarget::Tab,
        target_key: "appearance.style",
    },
    SettingsSearchEntry {
        section: SettingsSection::Appearance,
        title: "Color scheme (8 Studio Themes)",
        location: "Appearance · Color scheme",
        keywords: "appearance theme color scheme palette dark light tactile 3d studio shadow bevel shuffle shader jewel midnight beacon titanium black arctic fjord walnut & brass gilded ledger rose quartz cotton press kiln clay",
        dictation_only_ok: true,
        target: SettingsSearchTarget::Tab,
        target_key: "appearance.theme",
    },
    SettingsSearchEntry {
        section: SettingsSection::Appearance,
        title: "Window layout",
        location: "Appearance · Layout",
        keywords: "layout desk writer sidebar compact",
        dictation_only_ok: true,
        target: SettingsSearchTarget::Tab,
        target_key: "appearance.layout",
    },
    SettingsSearchEntry {
        section: SettingsSection::Appearance,
        title: "Display, zoom & privacy",
        location: "Appearance · Display & Privacy",
        keywords: "zoom text size high contrast accessibility aaa screen share exclude capture sidebar collapsed",
        dictation_only_ok: true,
        target: SettingsSearchTarget::Tab,
        target_key: "appearance.privacy",
    },
    SettingsSearchEntry {
        section: SettingsSection::Appearance,
        title: "Lantern style & animation",
        location: "Appearance · Lantern",
        keywords: "lantern animation lissajous chladni spirograph lorenz phyllotaxis fourier liquid prism kaleidoscope psychedelic ring waveform orb",
        dictation_only_ok: true,
        target: SettingsSearchTarget::Tab,
        target_key: "appearance.lantern",
    },
    SettingsSearchEntry {
        section: SettingsSection::PromptLab,
        title: "Allow paid cloud APIs",
        location: "Prompt Lab · Paid cloud APIs",
        keywords: "cloud ai permission provider api key cost privacy internet online anthropic openai gemini elevenlabs environment env global variable paste secret token",
        dictation_only_ok: false,
        target: SettingsSearchTarget::Tab,
        target_key: "prompt_lab.cloud",
    },
    SettingsSearchEntry {
        section: SettingsSection::PromptLab,
        title: "Prompt targets & cloud AI providers",
        location: "Prompt Lab",
        keywords: "prompt lab target auto coding general writing checking provider claude openai gemini local api key",
        dictation_only_ok: false,
        target: SettingsSearchTarget::Tab,
        target_key: "prompt_lab.main",
    },
    SettingsSearchEntry {
        section: SettingsSection::System,
        title: "Mac permissions",
        location: "System",
        keywords: "permission permissions allow access privacy microphone mic accessibility device control system app protection override hotkey talk key paste screen audio recording macos mac denied blocked",
        dictation_only_ok: true,
        target: SettingsSearchTarget::Tab,
        target_key: PERMISSIONS_KEY,
    },
    SettingsSearchEntry {
        section: SettingsSection::System,
        title: "Clear dictation history",
        location: "System · Saved files & maintenance",
        keywords: "delete remove erase clear history privacy saved dictation voice profile",
        dictation_only_ok: true,
        target: SettingsSearchTarget::Tab,
        target_key: "system.history",
    },
    SettingsSearchEntry {
        section: SettingsSection::System,
        title: "Updates, shortcuts & diagnostics",
        location: "System",
        keywords: "system shortcuts keyboard codex live dictation windows input saved files clear drafts logs diagnostics version update updates update library what's new highlights replay walkthrough release github auto report bug feedback comment leave a comment crash",
        dictation_only_ok: true,
        target: SettingsSearchTarget::Tab,
        target_key: "system.main",
    },
    SettingsSearchEntry {
        section: SettingsSection::Integrations,
        title: "Local MCP server & write tools",
        location: "Integrations · MCP",
        keywords: "integrations mcp model context protocol claude desktop cursor antigravity vscode handshake write tools allow mcp/cli writes permissions",
        dictation_only_ok: false,
        target: SettingsSearchTarget::Tab,
        target_key: "integrations.mcp",
    },
    SettingsSearchEntry {
        section: SettingsSection::Integrations,
        title: "MCP JSON config preview",
        location: "Integrations > JSON preview",
        keywords: "mcp json config preview snippet",
        dictation_only_ok: false,
        target: SettingsSearchTarget::McpPreview,
        target_key: "integrations.mcp",
    },
    SettingsSearchEntry {
        section: SettingsSection::Integrations,
        title: "Local CLI (draftr-cli)",
        location: "Integrations · CLI",
        keywords: "cli command line draftr-cli json meetings tasks",
        dictation_only_ok: false,
        target: SettingsSearchTarget::Tab,
        target_key: "integrations.tools",
    },
    SettingsSearchEntry {
        section: SettingsSection::Integrations,
        title: "Deep Links (draftr://)",
        location: "Integrations · Deep Links",
        keywords: "deep links protocol hkcu draftr url scheme",
        dictation_only_ok: false,
        target: SettingsSearchTarget::Tab,
        target_key: "integrations.deeplinks",
    },
    SettingsSearchEntry {
        section: SettingsSection::Integrations,
        title: "Call Auto-Detect",
        location: "Integrations · Calls",
        keywords: "call auto detect zoom teams meet discord slack wasapi",
        dictation_only_ok: false,
        target: SettingsSearchTarget::Tab,
        target_key: "integrations.calls",
    },
    SettingsSearchEntry {
        section: SettingsSection::Integrations,
        title: "Vibe Coding workspace",
        location: "Integrations · Vibe Coding",
        keywords: "vibe coding workspace symbols @file repo folder code",
        dictation_only_ok: false,
        target: SettingsSearchTarget::Tab,
        target_key: "integrations.vibe",
    },
    SettingsSearchEntry {
        section: SettingsSection::Integrations,
        title: "My Tools (Toolbox)",
        location: "Integrations · Toolbox",
        keywords: "toolbox my tools plugins skills slash commands markdown json",
        dictation_only_ok: false,
        target: SettingsSearchTarget::Tab,
        target_key: "integrations.toolbox",
    },
    SettingsSearchEntry {
        section: SettingsSection::General,
        title: "Auto-learn dictionary edits",
        location: "General · Behavior",
        keywords: "auto learn auto-learn dictionary edits spelling corrections suggestions",
        dictation_only_ok: true,
        target: SettingsSearchTarget::Tab,
        target_key: "integrations.autolearn",
    },
];

fn normalize_settings_search_tokens(query_lower: &str) -> Vec<String> {
    let mut tokens = crate::ui::query_tokens(query_lower);
    // Restrict spelling aliases to navigation. A match never applies a setting.
    for token in &mut tokens {
        let canonical = match token.as_str() {
            "microhpone" | "microfone" | "microphne" | "microponhe" => "microphone",
            "ofline" | "offine" => "offline",
            "histroy" | "histry" => "history",
            "cluod" | "colud" => "cloud",
            _ => continue,
        };
        *token = canonical.into();
    }
    tokens
}

fn search_settings_entries(query_lower: &str, dictation_only: bool) -> Vec<SettingsSearchEntry> {
    let tokens = normalize_settings_search_tokens(query_lower);
    if tokens.is_empty() {
        return Vec::new();
    }
    SETTINGS_SEARCH_INDEX
        .iter()
        .copied()
        .filter(|entry| {
            if dictation_only && !entry.dictation_only_ok || entry.target_key == PERMISSIONS_KEY && !crate::permissions::ON_MAC {
                return false;
            }
            let title_l = entry.title.to_ascii_lowercase();
            let loc_l = entry.location.to_ascii_lowercase();
            tokens.iter().all(|tok| {
                title_l.contains(tok) || loc_l.contains(tok) || entry.keywords.contains(tok)
            })
        })
        .collect()
}

fn empty_search_hint(query: &str, dictation_only: bool) -> (String, bool) {
    if dictation_only {
        let query_lower = query.trim().to_lowercase();
        let full_hits = search_settings_entries(&query_lower, false);
        if !full_hits.is_empty() {
            let tokens = normalize_settings_search_tokens(&query_lower);
            let is_cloud_query = tokens.iter().any(|t| {
                matches!(
                    t.as_str(),
                    "cloud" | "openai" | "gemini" | "claude" | "anthropic" | "elevenlabs"
                )
            });
            let msg = if is_cloud_query
                && full_hits
                    .iter()
                    .any(|e| e.section == SettingsSection::PromptLab)
            {
                "Cloud settings are in Full Workspace under Prompt Lab. Switch App mode in General · Behavior."
                    .to_owned()
            } else {
                let first = &full_hits[0];
                format!(
                    "{} ({}) is available in Full Workspace. Switch App mode in General · Behavior.",
                    first.title, first.location
                )
            };
            return (msg, true);
        }
    }
    (
        "Try a different search term or clear the filter.".to_owned(),
        false,
    )
}

fn apply_settings_search_jump(
    ctx: &egui::Context,
    state: &mut SettingsUiState,
    entry: &SettingsSearchEntry,
) {
    state.section = entry.section;
    state.compact_nav_open = false;
    state.compact_search_open = false;
    state.filter.clear();
    state.screen_assistant_open = false;
    state.voice_modal = 0;

    match entry.target {
        SettingsSearchTarget::Tab => {}
        SettingsSearchTarget::ScreenAssistant => {
            state.screen_assistant_open = true;
            ctx.data_mut(|d| {
                d.insert_temp(
                    Id::new("screen_assistant_opener_id"),
                    Id::new(crate::ui::SETTINGS_SEARCH_ID),
                );
            });
        }
        SettingsSearchTarget::VoiceModal { kind, ai_tab } => {
            state.voice_modal = kind;
            if let Some(tab) = ai_tab {
                state.voice_ai_tab = tab;
            }
            ctx.data_mut(|d| {
                d.insert_temp(
                    Id::new("voice_modal_opener_id"),
                    Id::new(crate::ui::SETTINGS_SEARCH_ID),
                );
            });
        }
        SettingsSearchTarget::FineTune => {
            state.style_ui.fine_tune_open = true;
        }
        SettingsSearchTarget::WritingSamples => {
            state.style_ui.samples_open = true;
        }
        SettingsSearchTarget::McpPreview => {
            ctx.data_mut(|d| d.insert_temp(Id::new("settings_mcp_json_preview_open"), true));
        }
    }

    state.search_highlight_key = Some(entry.target_key.to_owned());
    state.search_highlight_until = ctx.input(|i| i.time) + 2.2;
    state.search_scroll_to_key = Some(entry.target_key.to_owned());
}

pub(crate) fn maybe_highlight_search_target(
    ui: &mut Ui,
    p: &Palette,
    state: &mut SettingsUiState,
    key: &str,
    rect: egui::Rect,
) {
    if state.search_scroll_to_key.as_deref() == Some(key) {
        let target_rect = rect.expand(12.0);
        let align = if state.search_scroll_align_top || target_rect.height() > ui.clip_rect().height() {
            Align::Min
        } else {
            Align::Center
        };
        ui.scroll_to_rect(target_rect, Some(align));
        if state.search_scroll_frames_left > 1 {
            state.search_scroll_frames_left -= 1;
            ui.ctx().request_repaint();
        } else {
            state.search_scroll_frames_left = 0;
            state.search_scroll_to_key = None;
            state.search_scroll_align_top = false;
        }
    }
    if state.search_highlight_key.as_deref() == Some(key) {
        let now = ui.input(|i| i.time);
        if state.search_highlight_until == 0.0 || now <= state.search_highlight_until {
            ui.painter().rect_stroke(
                rect.expand(2.0),
                CornerRadius::same(12),
                Stroke::new(2.0_f32, p.accent),
                StrokeKind::Outside,
            );
            ui.ctx().request_repaint();
        } else {
            state.search_highlight_key = None;
        }
    }
}

fn is_compact_settings_chrome(view: &UiView<'_>, avail_w: f32) -> bool {
    view.settings.layout == LayoutId::Compact || avail_w < 520.0
}

/// Names the style on screen: a redesign, or Original's color scheme.
fn style_summary(s: &crate::storage::Settings) -> &'static str {
    match s.effective_look() {
        crate::look_style::Look::Original => s.effective_theme().label(),
        look => look.label(),
    }
}

fn settings_section_summary(sec: SettingsSection, view: &UiView<'_>, state: &SettingsUiState) -> String {
    match sec {
        SettingsSection::General => {
            if view.hotkey_display.is_empty() {
                "Right Ctrl".to_owned()
            } else {
                view.hotkey_display.to_owned()
            }
        }
        SettingsSection::VoiceAi => {
            let speech_val = active_speech_short_label(view);
            let cleanup_val = if !view.settings.cleanup {
                "Off".to_owned()
            } else {
                resolve_active_ai_summary(view).strip_label
            };
            format!("{speech_val} · {cleanup_val}")
        }
        SettingsSection::Appearance => style_summary(view.settings).to_owned(),
        SettingsSection::PromptLab => view.settings.prompt_engine.label().to_owned(),
        SettingsSection::System => format!("v{}", crate::updater::CURRENT_VERSION),
        SettingsSection::Integrations => {
            if let Some(warning) = state.mcp_access_warning {
                warning.to_owned()
            } else if view.settings.mcp_allow_writes {
                "MCP Read/Write".to_owned()
            } else {
                "MCP Read-only".to_owned()
            }
        }
    }
}

fn active_drilldown_header(
    view: &UiView<'_>,
    state: &SettingsUiState,
) -> Option<(&'static str, &'static str)> {
    if state.section == SettingsSection::General
        && state.screen_assistant_open
        && !view.settings.dictation_only
    {
        Some(("General", "Screen Assistant"))
    } else if state.section == SettingsSection::VoiceAi && state.voice_modal == 1 {
        Some(("Voice & AI", "Voice recognition model"))
    } else if state.section == SettingsSection::VoiceAi && state.voice_modal == 2 {
        Some(("Voice & AI", "AI writing model & benchmarks"))
    } else {
        None
    }
}

fn restore_settings_focus(ctx: &egui::Context, state: &mut SettingsUiState, id: Id) {
    if id == Id::new(crate::ui::SETTINGS_SEARCH_ID) {
        state.compact_search_open = true;
    }
    ctx.memory_mut(|m| m.request_focus(id));
}

fn close_active_drilldown(
    ctx: &egui::Context,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let was_any_open = state.screen_assistant_open || state.voice_modal != 0;
    if state.screen_assistant_open {
        state.screen_assistant_open = false;
        let opener = ctx.data_mut(|d| {
            d.insert_temp(Id::new("screen_assistant_was_open"), false);
            d.insert_temp(Id::new("screen_assistant_focus_pending"), false);
            let id = d
                .get_temp::<Id>(Id::new("screen_assistant_opener_id"))
                .or_else(|| d.get_temp::<Id>(Id::new(crate::ui::SCREEN_ASSISTANT_OPEN_BTN_ID)));
            d.remove::<Id>(Id::new("screen_assistant_opener_id"));
            id
        });
        if let Some(id) = opener {
            restore_settings_focus(ctx, state, id);
        }
    }
    if state.voice_modal != 0 {
        let prev_kind = state.voice_modal;
        state.voice_modal = 0;
        let fallback_key = if prev_kind == 1 {
            Id::new(crate::ui::VOICE_REC_CHANGE_BTN_ID)
        } else {
            Id::new(crate::ui::AI_MODEL_CHANGE_BTN_ID)
        };
        let opener = ctx.data_mut(|d| {
            d.insert_temp(Id::new("voice_modal_prev_kind"), 0u8);
            let id = d
                .get_temp::<Id>(Id::new("voice_modal_opener_id"))
                .or_else(|| d.get_temp::<Id>(fallback_key));
            d.remove::<Id>(Id::new("voice_modal_opener_id"));
            id
        });
        if let Some(id) = opener {
            restore_settings_focus(ctx, state, id);
        }
    }
    if was_any_open && state.voice_preview_active.is_some() {
        actions.push(UiAction::StopVoicePreview);
    }
}

pub(crate) fn clear_drilldown_temp_state(ctx: &egui::Context, clear_voice: bool, clear_assistant: bool) {
    ctx.data_mut(|d| {
        if clear_voice {
            d.insert_temp(Id::new("voice_modal_prev_kind"), 0u8);
            d.remove::<Id>(Id::new("voice_modal_opener_id"));
        }
        if clear_assistant {
            d.insert_temp(Id::new("screen_assistant_was_open"), false);
            d.insert_temp(Id::new("screen_assistant_focus_pending"), false);
            d.remove::<Id>(Id::new("screen_assistant_opener_id"));
        }
    });
}

fn switch_settings_section(
    ctx: &egui::Context,
    state: &mut SettingsUiState,
    next: SettingsSection,
    actions: &mut Vec<UiAction>,
) {
    if state.section != next {
        state.voice_preview_error = None;
        if state.voice_preview_active.is_some() {
            actions.push(UiAction::StopVoicePreview);
        }
    }
    state.section = next;
    state.screen_assistant_open = false;
    state.voice_modal = 0;
    state.compact_nav_open = false;
    state.confirm_clear_drafts = false;
    state.confirm_clear_logs = false;
    state.confirm_clear_history = false;
    clear_drilldown_temp_state(ctx, true, true);
}

fn render_compact_top_bar(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    visible_sections: &[SettingsSection],
    query: &str,
    actions: &mut Vec<UiAction>,
) {
    let avail_w = ui.available_width().max(220.0);
    let drill = active_drilldown_header(view, state);

    Frame::default()
        .fill(p.bg)
        .stroke(Stroke::new(1.0_f32, p.line_soft()))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(4))
        .show(ui, |ui| {
            let inner_w = (avail_w - 10.0).max(200.0);
            ui.set_width(inner_w);
            ui.allocate_ui_with_layout(
                vec2(inner_w, 36.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if let Some((parent_lbl, title_lbl)) = drill {
                        let back_w = 104.0_f32;
                        let is_sa_drill = state.section == SettingsSection::General
                            && state.screen_assistant_open
                            && !view.settings.dictation_only;
                        let (back_r, back_resp) = if is_sa_drill {
                            ui.push_id(crate::ui::SCREEN_ASSISTANT_BACK_BTN_ID, |ui| {
                                ui.allocate_exact_size(vec2(back_w, 34.0), Sense::click())
                            })
                            .inner
                        } else {
                            ui.allocate_exact_size(vec2(back_w, 34.0), Sense::click())
                        };
                        if is_sa_drill {
                            let needs_focus = ui.ctx().data(|d| {
                                !d.get_temp::<bool>(Id::new("screen_assistant_was_open"))
                                    .unwrap_or(false)
                                    || d.get_temp::<bool>(Id::new("screen_assistant_focus_pending"))
                                        .unwrap_or(false)
                            });
                            ui.ctx().data_mut(|d| {
                                d.insert_temp(
                                    Id::new(crate::ui::SCREEN_ASSISTANT_BACK_BTN_ID),
                                    back_resp.id,
                                );
                                if needs_focus {
                                    d.insert_temp(Id::new("screen_assistant_was_open"), true);
                                    d.insert_temp(Id::new("screen_assistant_focus_pending"), false);
                                }
                            });
                            if needs_focus {
                                back_resp.request_focus();
                            }
                        }
                        back_resp.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                true,
                                format!("Back to {parent_lbl}"),
                            )
                        });
                        let fill = if back_resp.hovered() {
                            p.surface2
                        } else {
                            p.surface
                        };
                        ui.painter().rect_filled(back_r, CornerRadius::same(7), fill);
                        ui.painter().rect_stroke(
                            back_r,
                            CornerRadius::same(7),
                            Stroke::new(1.0_f32, if back_resp.hovered() { p.accent } else { p.line_soft() }),
                            StrokeKind::Inside,
                        );
                        let ico_r = Rect::from_min_size(pos2(back_r.left() + 8.0, back_r.center().y - 7.0), vec2(14.0, 14.0));
                        widgets::draw_icon(ui.painter(), ico_r, widgets::Icon::ArrowLeft, p.fg);
                        let p_gal = widgets::layout_clipped_legend(
                            ui.painter(),
                            parent_lbl,
                            FontId::new(12.5, FontFamily::Name("semibold".into())),
                            p.fg,
                            back_w - 28.0,
                        );
                        ui.painter().galley(
                            pos2(back_r.left() + 26.0, back_r.center().y - p_gal.size().y * 0.5),
                            p_gal,
                            p.fg,
                        );
                        if back_resp.has_focus() {
                            ui.painter().rect_stroke(
                                back_r.expand(1.5),
                                CornerRadius::same(8),
                                Stroke::new(2.0_f32, p.accent),
                                StrokeKind::Outside,
                            );
                        }
                        if back_resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            close_active_drilldown(ui.ctx(), state, actions);
                        }

                        let title_w = (inner_w - back_w - 10.0).max(80.0);
                        let t_gal = widgets::layout_clipped_legend(
                            ui.painter(),
                            title_lbl,
                            FontId::new(13.0, FontFamily::Name("semibold".into())),
                            p.muted,
                            title_w,
                        );
                        let (t_r, _) = ui.allocate_exact_size(vec2(title_w, 34.0), Sense::hover());
                        ui.painter().galley(
                            pos2(t_r.left() + 2.0, t_r.center().y - t_gal.size().y * 0.5),
                            t_gal,
                            p.muted,
                        );
                    } else {
                        let search_btn_w = 36.0_f32;
                        let drop_w = (inner_w - search_btn_w - 6.0).max(140.0);
                        let (drop_r, drop_resp) =
                            ui.allocate_exact_size(vec2(drop_w, 34.0), Sense::click());
                        drop_resp.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                true,
                                format!("Settings section: {}", state.section.label()),
                            )
                        });
                        let fill = if state.compact_nav_open || drop_resp.hovered() {
                            p.surface2
                        } else {
                            p.surface
                        };
                        let stroke = if state.compact_nav_open || drop_resp.hovered() {
                            Stroke::new(1.0_f32, p.accent)
                        } else {
                            Stroke::new(1.0_f32, p.line_soft())
                        };
                        ui.painter().rect_filled(drop_r, CornerRadius::same(7), fill);
                        ui.painter().rect_stroke(drop_r, CornerRadius::same(7), stroke, StrokeKind::Inside);

                        let menu_r = Rect::from_min_size(
                            pos2(drop_r.left() + 10.0, drop_r.center().y - 7.0),
                            vec2(14.0, 14.0),
                        );
                        widgets::draw_icon(ui.painter(), menu_r, widgets::Icon::Menu, p.fg);

                        let sec_gal = widgets::layout_clipped_legend(
                            ui.painter(),
                            state.section.label(),
                            FontId::new(13.5, FontFamily::Name("semibold".into())),
                            p.fg,
                            (drop_w - 58.0).max(60.0),
                        );
                        ui.painter().galley(
                            pos2(drop_r.left() + 32.0, drop_r.center().y - sec_gal.size().y * 0.5),
                            sec_gal,
                            p.fg,
                        );

                        let chev_r = Rect::from_min_size(
                            pos2(drop_r.right() - 22.0, drop_r.center().y - 7.0),
                            vec2(14.0, 14.0),
                        );
                        let chev_icon = if state.compact_nav_open {
                            widgets::Icon::ChevronUp
                        } else {
                            widgets::Icon::ChevronDown
                        };
                        widgets::draw_icon(ui.painter(), chev_r, chev_icon, p.muted);
                        if drop_resp.has_focus() {
                            ui.painter().rect_stroke(
                                drop_r.expand(1.5),
                                CornerRadius::same(8),
                                Stroke::new(2.0_f32, p.accent),
                                StrokeKind::Outside,
                            );
                        }
                        if drop_resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            state.compact_nav_open = !state.compact_nav_open;
                        }

                        let search_selected = state.compact_search_open || !query.is_empty();
                        if widgets::icon_toggle_btn(
                            ui,
                            p,
                            widgets::Icon::Search,
                            "Search settings",
                            search_selected,
                            vec2(search_btn_w, 34.0),
                        )
                        .clicked()
                        {
                            state.compact_search_open = !state.compact_search_open;
                            if !state.compact_search_open {
                                state.filter.clear();
                            }
                        }
                    }
                },
            );
        });

    if drill.is_none() && state.compact_nav_open {
        if !ui.ctx().memory(|m| m.any_popup_open())
            && ui.ctx().input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            state.compact_nav_open = false;
            return;
        }
        ui.add_space(6.0);
        Frame::default()
            .fill(p.surface)
            .stroke(Stroke::new(1.0_f32, p.line))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(6))
            .show(ui, |ui| {
                let list_w = (avail_w - 14.0).max(180.0);
                ui.set_width(list_w);
                for (idx, &sec) in visible_sections.iter().enumerate() {
                    if idx > 0 {
                        ui.add_space(2.0);
                    }
                    let selected = state.section == sec;
                    let summary = settings_section_summary(sec, view, state);
                    let (row_r, row_resp) =
                        ui.allocate_exact_size(vec2(list_w, 34.0), Sense::click());
                    row_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            true,
                            format!("{}: {summary}", sec.label()),
                        )
                    });
                    let row_fill = if selected {
                        blend(p.surface, p.accent, if p.dark { 0.2 } else { 0.12 })
                    } else if row_resp.hovered() {
                        p.surface2
                    } else {
                        Color32::TRANSPARENT
                    };
                    ui.painter().rect_filled(row_r, CornerRadius::same(7), row_fill);
                    if selected {
                        ui.painter().rect_stroke(
                            row_r,
                            CornerRadius::same(7),
                            Stroke::new(1.0_f32, p.accent.gamma_multiply(0.6)),
                            StrokeKind::Inside,
                        );
                    }
                    let sum_gal = widgets::layout_clipped_legend(
                        ui.painter(),
                        &summary,
                        FontId::proportional(11.5),
                        if selected { p.fg } else { p.muted },
                        (list_w * 0.52).max(60.0),
                    );
                    let sum_w = sum_gal.size().x;
                    let lbl_gal = widgets::layout_clipped_legend(
                        ui.painter(),
                        sec.label(),
                        FontId::new(13.0, FontFamily::Name("semibold".into())),
                        p.fg,
                        (list_w - sum_w - 28.0).max(60.0),
                    );
                    ui.painter().galley(
                        pos2(row_r.left() + 10.0, row_r.center().y - lbl_gal.size().y * 0.5),
                        lbl_gal,
                        p.fg,
                    );
                    ui.painter().galley(
                        pos2(row_r.right() - 10.0 - sum_w, row_r.center().y - sum_gal.size().y * 0.5),
                        sum_gal,
                        if selected { p.fg } else { p.muted },
                    );
                    if row_resp.has_focus() {
                        ui.painter().rect_stroke(
                            row_r.expand(1.5),
                            CornerRadius::same(8),
                            Stroke::new(2.0_f32, p.accent),
                            StrokeKind::Outside,
                        );
                    }
                    if row_resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        switch_settings_section(ui.ctx(), state, sec, actions);
                    }
                }
            });
    }
}

fn render_search_jump_results(
    ui: &mut Ui,
    p: &Palette,
    state: &mut SettingsUiState,
    matches: &[SettingsSearchEntry],
    enter_submitted: bool,
    dictation_only: bool,
) {
    let avail_w = ui.available_width().max(200.0);
    if matches.is_empty() {
        let (hint_msg, offer_mode_link) = empty_search_hint(&state.filter, dictation_only);
        widgets::frame_titled(ui, p, "No matching settings", None, false, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(10.0);
                ui.add(
                    egui::Label::new(RichText::new(&hint_msg).size(13.0).color(p.muted)).wrap(),
                );
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    if offer_mode_link
                        && widgets::secondary_btn(ui, p, "Go to App mode", true).clicked()
                    {
                        if let Some(entry) = SETTINGS_SEARCH_INDEX
                            .iter()
                            .find(|e| e.target_key == "general.behavior")
                        {
                            apply_settings_search_jump(ui.ctx(), state, entry);
                        }
                    }
                    if widgets::secondary_btn(ui, p, "Clear filter", true).clicked() {
                        state.filter.clear();
                        state.compact_search_open = false;
                    }
                });
                ui.add_space(8.0);
            });
        });
        return;
    }

    if enter_submitted {
        apply_settings_search_jump(ui.ctx(), state, &matches[0]);
        return;
    }

    Frame::default()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.accent.gamma_multiply(0.55)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(6))
        .show(ui, |ui| {
            let inner_w = (avail_w - 14.0).max(180.0);
            ui.set_width(inner_w);
            for (idx, entry) in matches.iter().take(7).enumerate() {
                if idx > 0 {
                    ui.add_space(2.0);
                }
                let (row_r, row_resp) =
                    ui.allocate_exact_size(vec2(inner_w, 34.0), Sense::click());
                row_resp.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        true,
                        format!("{} ({})", entry.title, entry.location),
                    )
                });
                let row_fill = if row_resp.hovered() {
                    p.surface2
                } else {
                    Color32::TRANSPARENT
                };
                ui.painter().rect_filled(row_r, CornerRadius::same(7), row_fill);

                let loc_gal = widgets::layout_clipped_legend(
                    ui.painter(),
                    entry.location,
                    FontId::proportional(11.5),
                    p.muted,
                    (inner_w * 0.44).max(70.0),
                );
                let loc_w = loc_gal.size().x;
                let title_gal = widgets::layout_clipped_legend(
                    ui.painter(),
                    entry.title,
                    FontId::new(12.8, FontFamily::Name("semibold".into())),
                    p.fg,
                    (inner_w - loc_w - 38.0).max(70.0),
                );
                ui.painter().galley(
                    pos2(row_r.left() + 10.0, row_r.center().y - title_gal.size().y * 0.5),
                    title_gal,
                    p.fg,
                );
                ui.painter().galley(
                    pos2(row_r.right() - 26.0 - loc_w, row_r.center().y - loc_gal.size().y * 0.5),
                    loc_gal,
                    p.muted,
                );
                let chev_r = Rect::from_min_size(
                    pos2(row_r.right() - 20.0, row_r.center().y - 6.0),
                    vec2(12.0, 12.0),
                );
                widgets::draw_icon(ui.painter(), chev_r, widgets::Icon::ChevronRight, p.muted);
                if row_resp.has_focus() {
                    ui.painter().rect_stroke(
                        row_r.expand(1.5),
                        CornerRadius::same(8),
                        Stroke::new(2.0_f32, p.accent),
                        StrokeKind::Outside,
                    );
                }
                if row_resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    apply_settings_search_jump(ui.ctx(), state, entry);
                }
            }
        });
}

/// Render the Power Workbench Settings screen with border-inline titled cards.
#[cfg_attr(not(test), allow(dead_code))]
pub fn render_settings(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let visible_sections = SettingsSection::visible_for(view.settings.dictation_only);
    if !visible_sections.contains(&state.section) {
        state.section = visible_sections[0];
    }
    if state.section != SettingsSection::General || view.settings.dictation_only {
        state.screen_assistant_open = false;
        clear_drilldown_temp_state(ui.ctx(), false, true);
    }
    if state.section != SettingsSection::VoiceAi {
        state.voice_modal = 0;
        clear_drilldown_temp_state(ui.ctx(), true, false);
        state.style_ui.exception_app_input.clear();
        state.style_ui.exception_error = None;
    }

    let query = state.filter.trim().to_lowercase();
    let search_matches = search_settings_entries(&query, view.settings.dictation_only);
    let avail_w = ui.available_width().max(220.0);
    let compact_chrome = is_compact_settings_chrome(view, avail_w);

    if compact_chrome {
        let hdr = ui.vertical(|ui| {
            render_compact_top_bar(ui, p, view, state, visible_sections, &query, actions);
        });
        view.tour_registry.track("settings.header", &hdr.response);
        ui.add_space(8.0);
        if state.compact_search_open || !query.is_empty() {
            let enter_submitted = widgets::search_box(
                ui,
                p,
                &mut state.filter,
                "Search settings…",
                Some(crate::ui::SETTINGS_SEARCH_ID),
                "Clear filter",
                Some(avail_w),
            );
            ui.add_space(6.0);
            if !query.is_empty() {
                render_search_jump_results(
                    ui,
                    p,
                    state,
                    &search_matches,
                    enter_submitted,
                    view.settings.dictation_only,
                );
                ui.add_space(8.0);
                if search_matches.is_empty() {
                    return;
                }
            }
        }
    } else {
        state.compact_nav_open = false;
        // Row 1: Settings title + search filter (explicit slot without Frame in right_to_left)
        let mut enter_submitted = false;
        let search_w = 248.0_f32;
        let left_w = (avail_w - search_w - 8.0).max(120.0);
        let hdr = ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(vec2(left_w, 34.0), Layout::left_to_right(Align::Center), |ui| {
                ui.set_width(left_w);
                widgets::page_title(ui, p, "Settings");
            });
            ui.allocate_ui_with_layout(vec2(search_w, 34.0), Layout::top_down(Align::Min), |ui| {
                enter_submitted = widgets::search_box(
                    ui,
                    p,
                    &mut state.filter,
                    "Filter settings…",
                    Some(crate::ui::SETTINGS_SEARCH_ID),
                    "Clear filter",
                    Some(search_w),
                );
            });
        });
        view.tour_registry.track("settings.header", &hdr.response);

        if !query.is_empty() {
            ui.add_space(8.0);
            render_search_jump_results(
                ui,
                p,
                state,
                &search_matches,
                enter_submitted,
                view.settings.dictation_only,
            );
            if search_matches.is_empty() {
                ui.add_space(16.0);
                return;
            }
        }

        ui.add_space(10.0);

        // Row 2: Tab switcher (hardware rocker)
        Frame::default()
            .fill(p.bg)
            .stroke(Stroke::new(1.0_f32, p.line_soft()))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(4))
            .show(ui, |ui| {
                let inner_w = (avail_w - 10.0).max(200.0);
                ui.set_width(inner_w);
                let gap = 4.0_f32;
                let cols = if avail_w >= 620.0 {
                    visible_sections.len()
                } else if view.settings.dictation_only {
                    2
                } else {
                    3
                };
                for (r_idx, row) in visible_sections.chunks(cols).enumerate() {
                    if r_idx > 0 {
                        ui.add_space(gap);
                    }
                    let row_cols = row.len().max(1) as f32;
                    let col_w = ((inner_w - gap * (row_cols - 1.0)) / row_cols).floor().max(64.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for &sec in row {
                            let is_active = state.section == sec;
                            if render_workbench_tab(ui, p, sec, col_w, is_active) {
                                switch_settings_section(ui.ctx(), state, sec, actions);
                            }
                        }
                    });
                }
            });

        ui.add_space(10.0);

        // Row 3: Clickable 4-chip Active Setup Strip
        render_setup_strip(ui, p, view, state, actions, avail_w);

        ui.add_space(10.0);
    }

    render_section_content(ui, p, view, state, actions);
    ui.add_space(16.0);
}

pub(crate) fn writing_settings_visible(
    section: SettingsSection,
    voice_modal: u8,
    dictation_only: bool,
    query_lower: &str,
) -> bool {
    section == SettingsSection::VoiceAi
        && voice_modal == 0
        && !dictation_only
        && (query_lower.trim().is_empty()
            || !search_settings_entries(query_lower, dictation_only).is_empty())
}

#[cfg(test)]
fn section_matches(section: SettingsSection, query_lower: &str, dictation_only: bool) -> bool {
    let tokens = crate::ui::query_tokens(query_lower);
    if tokens.is_empty() {
        return true;
    }
    let label = section.label().to_lowercase();
    let keywords = section.keywords().to_lowercase();
    let writing_keywords = if section == SettingsSection::VoiceAi && !dictation_only {
        "writing preferences tone & style style dictation tone compare your own text explore five ai rewrites generate all five presets fine-tune lowercase first letter lowercase start drop final period drop trailing period keep contractions filler words auto cleanup level app exceptions auto-match by app app tone casual polished technical very casual excited writing samples saved samples formatting rules context personal work email code"
    } else {
        ""
    };
    tokens
        .iter()
        .all(|tok| label.contains(tok) || keywords.contains(tok) || writing_keywords.contains(tok))
}

fn render_workbench_tab(
    ui: &mut Ui,
    p: &Palette,
    section: SettingsSection,
    width: f32,
    active: bool,
) -> bool {
    let desired = vec2(width, 32.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            true,
            active,
            section.label(),
        )
    });
    let painter = ui.painter();

    let fill = if active {
        p.surface
    } else if resp.hovered() {
        p.surface2
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if active {
        Stroke::new(1.0_f32, p.line_soft())
    } else {
        Stroke::NONE
    };

    painter.rect_filled(rect, CornerRadius::same(7), fill);
    if stroke != Stroke::NONE {
        painter.rect_stroke(rect, CornerRadius::same(7), stroke, StrokeKind::Inside);
    }
    if active {
        let top_col = Color32::from_white_alpha(if p.dark { 22 } else { 170 });
        painter.line_segment(
            [pos2(rect.left() + 7.0, rect.top() + 0.75), pos2(rect.right() - 7.0, rect.top() + 0.75)],
            Stroke::new(1.0_f32, top_col),
        );
    }

    let text_col = if active || resp.hovered() { p.fg } else { p.muted };

    let font_size = if width < 94.0 { 11.6 } else { 13.0 };
    let max_text_w = (width - 10.0).max(32.0);
    let gal = widgets::layout_clipped_legend(
        painter,
        section.label(),
        FontId::proportional(font_size),
        text_col,
        max_text_w,
    );
    painter.galley(
        pos2(rect.center().x - gal.size().x * 0.5, rect.center().y - gal.size().y * 0.5),
        gal,
        text_col,
    );

    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(1.5),
            CornerRadius::same(8),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }

    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Paints a rounded rectangle border whose bottom edge opens into a centered gap of half-width
/// `gap_half` so an inline title can straddle the bottom stroke without obscuring the canvas grid.
fn paint_bottom_notched_border(
    painter: &egui::Painter,
    rect: egui::Rect,
    radius: f32,
    gap_half: f32,
    stroke: Stroke,
) {
    use std::f32::consts::{FRAC_PI_2, PI, TAU};

    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5).max(0.0);
    let gh = gap_half.clamp(0.0, (rect.width() * 0.5 - r - 3.0).max(0.0));
    let cx = rect.center().x;
    let x0 = rect.left();
    let y0 = rect.top();
    let x1 = rect.right();
    let y1 = rect.bottom();

    let arc_steps = 6usize;
    let mut pts = Vec::with_capacity(4 * (arc_steps + 1) + 2);
    pts.push(pos2(cx - gh, y1));

    let push_arc = |pts: &mut Vec<egui::Pos2>, c: egui::Pos2, a0: f32, a1: f32| {
        for i in 0..=arc_steps {
            let t = i as f32 / arc_steps as f32;
            let a = a0 + (a1 - a0) * t;
            pts.push(pos2(c.x + r * a.cos(), c.y + r * a.sin()));
        }
    };

    // Bottom-left, top-left, top-right, bottom-right corners clockwise in screen coordinates.
    push_arc(&mut pts, pos2(x0 + r, y1 - r), FRAC_PI_2, PI);
    push_arc(&mut pts, pos2(x0 + r, y0 + r), PI, PI + FRAC_PI_2);
    push_arc(&mut pts, pos2(x1 - r, y0 + r), PI + FRAC_PI_2, TAU);
    push_arc(&mut pts, pos2(x1 - r, y1 - r), 0.0, FRAC_PI_2);
    pts.push(pos2(cx + gh, y1));

    painter.add(egui::Shape::line(pts, stroke));
}

fn render_setup_strip(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
    avail_w: f32,
) {
    let hotkey_val = if view.hotkey_display.is_empty() {
        "Right Ctrl"
    } else {
        view.hotkey_display
    };
    let speech_val = active_speech_short_label(view);
    let ai_summary;
    let cleanup_val = if !view.settings.cleanup {
        "Off"
    } else {
        ai_summary = resolve_active_ai_summary(view);
        ai_summary.strip_label.as_str()
    };
    let theme_val = style_summary(view.settings);

    let chips: [(&str, &str, SettingsSection); 4] = [
        ("Hotkey", hotkey_val, SettingsSection::General),
        ("Speech", speech_val, SettingsSection::VoiceAi),
        ("Cleanup", cleanup_val, SettingsSection::VoiceAi),
        ("Theme", theme_val, SettingsSection::Appearance),
    ];

    let cols = if avail_w >= 560.0 { 4 } else { 2 };
    let gap = 8.0_f32;
    let chip_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).floor().max(100.0);

    for (r_idx, row) in chips.chunks(cols).enumerate() {
        if r_idx > 0 {
            ui.add_space(gap);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for &(k, v, target) in row {
                let is_cur_sec = state.section == target;
                // Reserve 8px below the 46px card box for 11pt segoeui.ttf descenders on the bottom-border title.
                let (slot_rect, resp) = ui.allocate_exact_size(vec2(chip_w, 54.0), Sense::click());
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        true,
                        format!("{k}: {v}"),
                    )
                });
                let painter = ui.painter();
                let card_rect = egui::emath::GuiRounding::round_to_pixels(
                    egui::Rect::from_min_size(slot_rect.min, vec2(chip_w, 46.0)),
                    painter.pixels_per_point(),
                );
                let fill = if resp.hovered() {
                    p.surface2
                } else {
                    p.card_fill()
                };
                let border = if resp.hovered() {
                    p.accent.gamma_multiply(0.7)
                } else if is_cur_sec {
                    p.line_soft()
                } else {
                    p.line_faint()
                };
                painter.rect_filled(card_rect, CornerRadius::same(8), fill);

                let title_max_w = (chip_w - 36.0).max(24.0);
                let k_gal = widgets::layout_clipped_legend(
                    painter,
                    k,
                    FontId::proportional(11.0),
                    p.muted,
                    title_max_w,
                );
                let k_size = k_gal.size();
                let gap_half = k_size.x * 0.5 + 6.0;
                paint_bottom_notched_border(
                    painter,
                    card_rect.shrink(0.5),
                    7.5,
                    gap_half,
                    Stroke::new(1.0_f32, border),
                );
                painter.galley(
                    pos2(
                        card_rect.center().x - k_size.x * 0.5,
                        card_rect.bottom() - 0.5 - k_size.y * 0.5,
                    ),
                    k_gal,
                    p.muted,
                );

                let text_w = (chip_w - 20.0).max(40.0);
                let val_center_y = card_rect.center().y - 2.0;
                if k == "Hotkey" {
                    widgets::paint_shortcut_keycaps_centered(
                        painter,
                        pos2(card_rect.center().x, val_center_y),
                        p,
                        v,
                        widgets::KeycapStyle::MINI,
                        Some(text_w),
                    );
                } else {
                    let v_gal = widgets::layout_clipped_legend(
                        painter,
                        v,
                        FontId::new(12.5, FontFamily::Name("semibold".into())),
                        p.fg,
                        text_w,
                    );
                    let v_size = v_gal.size();
                    painter.galley(
                        pos2(
                            card_rect.center().x - v_size.x * 0.5,
                            val_center_y - v_size.y * 0.5,
                        ),
                        v_gal,
                        p.fg,
                    );
                }
                if resp.has_focus() {
                    paint_bottom_notched_border(
                        painter,
                        card_rect.expand(1.5),
                        9.5,
                        gap_half + 1.0,
                        Stroke::new(2.0_f32, p.accent),
                    );
                }
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                let resp = if k == "Hotkey" {
                    resp.on_hover_text(format!("Dictate & Paste hotkey: {v}"))
                } else {
                    resp
                };
                if resp.clicked() {
                    state.filter.clear();
                    switch_settings_section(ui.ctx(), state, target, actions);
                }
            }
        });
    }
}

fn render_section_content(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    match state.section {
        SettingsSection::General => render_general(ui, p, view, state, actions),
        SettingsSection::VoiceAi => render_voice_ai(ui, p, view, state, actions),
        SettingsSection::Appearance => render_appearance(ui, p, view, state, actions),
        SettingsSection::PromptLab => render_prompt_lab(ui, p, view, state, actions),
        SettingsSection::System => render_system(ui, p, view, state, actions),
        SettingsSection::Integrations => render_integrations(ui, p, view, state, actions),
    }
}

fn resolve_draftr_exe_path() -> std::path::PathBuf {
    if std::env::args_os().any(|a| a == "--screenshot" || a == "--ui-check") {
        return std::path::PathBuf::from(r"%LOCALAPPDATA%\Draftr\Draftr.exe");
    }
    std::env::current_exe()
        .unwrap_or_else(|_| std::path::PathBuf::from(r"C:\Program Files\Draftr\Draftr.exe"))
}

fn resolve_cli_exe_path() -> String {
    let cli_name = if cfg!(windows) { "draftr-cli.exe" } else { "draftr-cli" };
    if std::env::args_os().any(|a| a == "--screenshot" || a == "--ui-check") {
        return format!(r"%LOCALAPPDATA%\Draftr\{cli_name}");
    }
    if let Some(dir) = crate::storage::exe_dir() {
        return dir.join(cli_name).to_string_lossy().into_owned();
    }
    format!(r"C:\Program Files\Draftr\{cli_name}")
}

fn render_integrations_left_col(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let mcp_sc = ui.scope(|ui| {
        render_integrations_mcp_card(ui, p, view, state, actions);
    });
    maybe_highlight_search_target(ui, p, state, "integrations.mcp", mcp_sc.response.rect);
    ui.add_space(12.0);
    let cli_sc = ui.scope(|ui| {
        render_integrations_cli_card(ui, p, state, actions);
    });
    maybe_highlight_search_target(ui, p, state, "integrations.tools", cli_sc.response.rect);
}

fn render_integrations_right_col(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let dl_sc = ui.scope(|ui| {
        render_integrations_deeplink_card(ui, p, view, state, actions);
    });
    maybe_highlight_search_target(ui, p, state, "integrations.deeplinks", dl_sc.response.rect);
    ui.add_space(12.0);
    let cd_sc = ui.scope(|ui| {
        render_integrations_call_detect_card(ui, p, view, actions);
    });
    view.tour_registry.track("settings.calls", &cd_sc.response);
    maybe_highlight_search_target(ui, p, state, "integrations.calls", cd_sc.response.rect);
    ui.add_space(12.0);
    let vibe_sc = ui.scope(|ui| {
        render_integrations_vibe_coding_card(ui, p, view, state, actions);
    });
    maybe_highlight_search_target(ui, p, state, "integrations.vibe", vibe_sc.response.rect);
    ui.add_space(12.0);
    let tb_sc = ui.scope(|ui| {
        render_integrations_toolbox_card(ui, p, view, state, actions);
    });
    maybe_highlight_search_target(ui, p, state, "integrations.toolbox", tb_sc.response.rect);
}

fn render_integrations(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let avail_w = ui.available_width();
    if avail_w >= WORKBENCH_TWO_COL_MIN_W {
        workbench_two_col(
            ui,
            avail_w,
            state,
            actions,
            |ui, state, actions| render_integrations_left_col(ui, p, view, state, actions),
            |ui, state, actions| render_integrations_right_col(ui, p, view, state, actions),
        );
    } else {
        render_integrations_left_col(ui, p, view, state, actions);
        ui.add_space(12.0);
        render_integrations_right_col(ui, p, view, state, actions);
    }
}

pub(crate) fn render_integrations_mcp_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let (mode_badge, mode_tint) = if let Some(warning) = state.mcp_access_warning {
        (warning, Some(p.amber))
    } else if view.settings.mcp_allow_writes {
        ("Write tools enabled", Some(p.amber))
    } else {
        ("Read-only default", Some(p.green))
    };

    let scope = ui.scope(|ui| {
        widgets::frame_titled_badge_help(
            ui,
            p,
            "Local MCP Server (Draftr.exe mcp)",
            mode_badge,
            mode_tint,
            Some("Connect AI coding agents and desktop assistants to your local dictations, meetings, tasks, Scratchpad, Insights, and transforms over stdio MCP — works even when the GUI is closed."),
            false,
            |ui| {
                section_overline(ui, p, "1-click Copy Config JSON");
                ui.add_space(6.0);
                if state.mcp_client_tab.trim().is_empty() {
                    state.mcp_client_tab = "claude-desktop".into();
                }

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for &(client_id, client_label) in MCP_CLIENT_BUTTONS {
                        let is_selected = state.mcp_client_copied.as_deref() == Some(client_id);
                        let fill = if is_selected {
                            blend(p.surface, p.accent, 0.18)
                        } else {
                            p.surface2
                        };
                        let stroke = if is_selected {
                            Stroke::new(1.2_f32, p.accent)
                        } else {
                            Stroke::new(1.0_f32, p.line)
                        };
                        let btn = egui::Button::new(
                            RichText::new(format!("Copy {client_label}"))
                                .size(12.5)
                                .color(p.fg),
                        )
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(CornerRadius::same(7))
                        .min_size(vec2(0.0, 30.0));
                        if ui
                            .add(btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(format!("Copy MCP JSON config for {client_label}"))
                            .clicked()
                        {
                            state.mcp_client_tab = client_id.to_owned();
                            actions.push(UiAction::CopyMcpConfig(client_id.to_owned()));
                        }
                    }
                });

                ui.add_space(8.0);

                // Collapsible JSON preview using Painter icon (zero Unicode triangles)
                let preview_id = Id::new("settings_mcp_json_preview_open");
                let mut preview_open = ui
                    .ctx()
                    .data(|d| d.get_temp::<bool>(preview_id).unwrap_or(false));
                ui.horizontal(|ui| {
                    let (chev_r, chev_resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                    let chev_col = if chev_resp.hovered() { p.accent } else { p.muted };
                    widgets::draw_icon(
                        ui.painter(),
                        chev_r.shrink(4.0),
                        if preview_open {
                            widgets::Icon::ChevronDown
                        } else {
                            widgets::Icon::ChevronRight
                        },
                        chev_col,
                    );
                    let lbl_text = if preview_open {
                        "Hide JSON config preview"
                    } else {
                        "Preview JSON config"
                    };
                    let lbl_resp = ui
                        .add(
                            egui::Label::new(
                                RichText::new(lbl_text).size(12.5).strong().color(p.muted),
                            )
                            .sense(Sense::click()),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if chev_resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
                        || lbl_resp.clicked()
                    {
                        preview_open = !preview_open;
                        ui.ctx().data_mut(|d| d.insert_temp(preview_id, preview_open));
                    }
                });

                if preview_open {
                    ui.add_space(6.0);
                    let active_client = if state.mcp_client_tab.trim().is_empty() {
                        "claude-desktop".to_owned()
                    } else {
                        state.mcp_client_tab.clone()
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                        for &(cid, clabel) in MCP_CLIENT_BUTTONS {
                            let selected = active_client == cid;
                            let btn = egui::Button::new(
                                RichText::new(clabel)
                                    .size(11.5)
                                    .color(if selected { p.fg } else { p.muted }),
                            )
                            .fill(if selected { p.surface2 } else { Color32::TRANSPARENT })
                            .stroke(if selected {
                                Stroke::new(1.0_f32, p.accent)
                            } else {
                                Stroke::new(1.0_f32, p.line_soft())
                            })
                            .corner_radius(CornerRadius::same(6))
                            .min_size(vec2(0.0, 24.0));
                            if ui
                                .add(btn)
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                state.mcp_client_tab = cid.to_owned();
                            }
                        }
                    });
                    ui.add_space(6.0);
                    let exe_path = resolve_draftr_exe_path();
                    let preview_json =
                        automation::mcp_client_config_json(&state.mcp_client_tab, &exe_path);
                    Frame::default()
                        .fill(p.bg)
                        .stroke(Stroke::new(1.0_f32, p.line_faint()))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(
                                egui::Label::new(
                                    RichText::new(preview_json)
                                        .size(11.5)
                                        .monospace()
                                        .color(p.muted),
                                )
                                .wrap(),
                            );
                        });
                }

                ui.add_space(10.0);
                widgets::hline_soft(ui, p);
                ui.add_space(10.0);

                ui.horizontal_wrapped(|ui| {
                    let test_lbl = if state.mcp_test_running {
                        "Testing MCP…"
                    } else {
                        "Test MCP Handshake"
                    };
                    let test = widgets::secondary_btn(ui, p, test_lbl, !state.mcp_test_running);
                    view.tour_registry.track("settings.mcp_test", &test);
                    if test.clicked() {
                        actions.push(UiAction::TestMcpHandshake);
                    }
                    if let Some(status) = &state.mcp_test_status {
                        match status {
                            Ok(msg) => {
                                let (ic_r, _) =
                                    ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                                widgets::draw_icon(
                                    ui.painter(),
                                    ic_r,
                                    widgets::Icon::Check,
                                    p.green,
                                );
                                widgets::badge(ui, p, msg, Some(p.green));
                            }
                            Err(err) => {
                                widgets::badge(ui, p, err, Some(p.rec));
                            }
                        }
                    }
                });

                ui.add_space(10.0);
                widgets::hline_soft(ui, p);
                ui.add_space(10.0);

                let mut allow_writes = view.settings.mcp_allow_writes;
                if setting_toggle_row(
                    ui,
                    p,
                    "Allow MCP/CLI writes",
                    Some(
                        "MCP and CLI can add tasks, notes, dictionary entries and snippets, and toggle tasks or checklists. Meeting task changes need approval. CLI --allow-writes overrides this switch for direct edits.",
                    ),
                    &mut allow_writes,
                ) {
                    actions.push(UiAction::SetMcpAllowWrites(allow_writes));
                }
            },
        );
    });
    view.tour_registry.track("settings.integrations", &scope.response);
}

pub(crate) fn render_integrations_cli_card(
    ui: &mut Ui,
    p: &Palette,
    state: &SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let (cli_badge, cli_tint) = match state.cli_binary_present {
        Some(true) => ("Installed", Some(p.green)),
        Some(false) => ("Not found", Some(p.amber)),
        None => ("CLI", None),
    };
    widgets::frame_titled_badge_help(
        ui,
        p,
        "Local CLI (draftr-cli.exe)",
        cli_badge,
        cli_tint,
        Some("Script your local Draftr data directly from PowerShell or terminal pipelines with JSON output."),
        false,
        |ui| {
        section_overline(ui, p, "CLI executable path");
        ui.add_space(4.0);
        let cli_path = resolve_cli_exe_path();
        Frame::default()
            .fill(p.bg)
            .stroke(Stroke::new(1.0_f32, p.line_faint()))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(10, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let path_w = (ui.available_width() - 64.0).max(100.0);
                    ui.allocate_ui_with_layout(
                        vec2(path_w, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&cli_path)
                                        .size(11.5)
                                        .monospace()
                                        .color(p.fg),
                                )
                                .wrap(),
                            );
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::ghost_btn(ui, p, "Copy", true).clicked() {
                            actions.push(UiAction::CopyText(
                                cli_path.clone(),
                                "Copied draftr-cli.exe path",
                            ));
                        }
                    });
                });
            });

        ui.add_space(10.0);
        section_overline(ui, p, "Example PowerShell commands");
        ui.add_space(6.0);

        for (idx, &(desc, cmd)) in CLI_EXAMPLE_COMMANDS.iter().enumerate() {
            if idx > 0 {
                ui.add_space(6.0);
            }
            Frame::default()
                .fill(p.bg)
                .stroke(Stroke::new(1.0_f32, p.line_faint()))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let cmd_w = (ui.available_width() - 64.0).max(110.0);
                        ui.allocate_ui_with_layout(
                            vec2(cmd_w, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.label(RichText::new(desc).size(11.5).color(p.muted));
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(cmd)
                                            .size(12.0)
                                            .monospace()
                                            .color(p.fg),
                                    )
                                    .wrap(),
                                );
                            },
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::ghost_btn(ui, p, "Copy", true).clicked() {
                                actions.push(UiAction::CopyText(
                                    cmd.to_owned(),
                                    "Copied CLI command",
                                ));
                            }
                        });
                    });
                });
        }
    });
}

pub(crate) fn render_integrations_deeplink_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    use crate::deeplink::ProtocolRegistrationState;
    let reg_state = if view.deeplink_os_registered
        && state.deeplink_reg_state == ProtocolRegistrationState::NotRegistered
    {
        ProtocolRegistrationState::RegisteredCurrentExe
    } else {
        state.deeplink_reg_state
    };
    let (status_lbl, status_tint) = match reg_state {
        ProtocolRegistrationState::RegisteredCurrentExe => ("Registered (HKCU)", Some(p.green)),
        ProtocolRegistrationState::RegisteredOtherExe => ("Other exe (HKCU)", Some(p.amber)),
        ProtocolRegistrationState::NotRegistered => ("Not registered", None),
    };
    widgets::frame_titled_badge_help(
        ui,
        p,
        "Deep Links (draftr://)",
        status_lbl,
        status_tint,
        Some("Opt in to handle allowlisted draftr:// links from docs, scripts, and bookmarks. Per-user HKCU only — zero admin elevation required."),
        false,
        |ui| {
            ui.horizontal_wrapped(|ui| {
                match reg_state {
                    ProtocolRegistrationState::RegisteredCurrentExe => {
                        if widgets::secondary_btn(ui, p, "Unregister draftr:// protocol", true)
                            .clicked()
                        {
                            actions.push(UiAction::SetDeeplinkRegistered(false));
                        }
                    }
                    ProtocolRegistrationState::RegisteredOtherExe => {
                        if widgets::secondary_btn(ui, p, "Re-register draftr:// protocol", true)
                            .clicked()
                        {
                            actions.push(UiAction::SetDeeplinkRegistered(true));
                        }
                        if widgets::ghost_btn(ui, p, "Unregister", true).clicked() {
                            actions.push(UiAction::SetDeeplinkRegistered(false));
                        }
                    }
                    ProtocolRegistrationState::NotRegistered => {
                        if widgets::secondary_btn(ui, p, "Register draftr:// protocol", true)
                            .clicked()
                        {
                            actions.push(UiAction::SetDeeplinkRegistered(true));
                        }
                    }
                }
            });

            ui.add_space(10.0);
            widgets::hline_soft(ui, p);
            ui.add_space(8.0);

            section_overline(ui, p, "Test allowlisted links");
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                if widgets::secondary_btn(ui, p, "draftr://page/insights", true)
                    .on_hover_text("Validate and dispatch draftr://page/insights")
                    .clicked()
                {
                    actions.push(UiAction::TestDeeplink("draftr://page/insights".into()));
                }
                if widgets::secondary_btn(ui, p, "draftr://tour/start", true)
                    .on_hover_text("Validate and dispatch draftr://tour/start")
                    .clicked()
                {
                    actions.push(UiAction::TestDeeplink("draftr://tour/start".into()));
                }
            });
        },
    );
}

fn render_integrations_call_detect_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    actions: &mut Vec<UiAction>,
) {
    let badge_info = view
        .active_call
        .map(|call| (format!("Live: {}", call.app_name), Some(p.green)));
    let (badge_lbl, badge_tint) = match &badge_info {
        Some((lbl, tint)) => (lbl.as_str(), *tint),
        None if view.settings.call_auto_detect => ("Watching", Some(p.accent)),
        None => ("Off", None),
    };
    widgets::frame_titled_badge(ui, p, "Call Auto-Detect", badge_lbl, badge_tint, false, |ui| {
        let mut enabled = view.settings.call_auto_detect;
        if setting_toggle_row(
            ui,
            p,
            "Detect active video calls",
            Some(
                "5s read-only WASAPI session check (Zoom, Teams, Meet, Discord) — never records audio until you click Record.",
            ),
            &mut enabled,
        ) {
            actions.push(UiAction::SetCallAutoDetect(enabled));
        }
    });
}

fn render_integrations_vibe_coding_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let stats = view.vibe_stats;
    let stats_badge = if !view.settings.vibe_coding_enabled {
        "Disabled".to_owned()
    } else if stats.files_count > 0 || stats.symbols_count > 0 {
        format!("{} files · {} symbols", stats.files_count, stats.symbols_count)
    } else if view.settings.vibe_coding_roots.is_empty() {
        "No folders".to_owned()
    } else {
        "Ready to index".to_owned()
    };
    widgets::frame_titled(
        ui,
        p,
        "Vibe Coding (@file & variables)",
        Some(&stats_badge),
        false,
        |ui| {
            let mut enabled = view.settings.vibe_coding_enabled;
            if setting_toggle_row(
                ui,
                p,
                "Format @file paths and code symbols",
                Some(
                    "Deterministically rewrites spoken filenames (@src/main.rs) and identifier casing in code editors (0 MB VRAM).",
                ),
                &mut enabled,
            ) {
                actions.push(UiAction::SetVibeCodingEnabled(enabled));
            }

            ui.add_space(8.0);
            widgets::hline_soft(ui, p);
            ui.add_space(8.0);

            section_overline(ui, p, "Workspace root folders");
            ui.add_space(6.0);

            let mut submit_root = false;
            ui.horizontal_wrapped(|ui| {
                let input_w = (ui.available_width() - 188.0).clamp(130.0, 300.0);
                let resp = ui.add(
                    TextEdit::singleline(&mut state.vibe_root_input)
                        .hint_text(r"e.g. C:\dev\my-project")
                        .desired_width(input_w),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    submit_root = true;
                }
                if widgets::secondary_btn(ui, p, "Browse…", true).clicked() {
                    actions.push(UiAction::BrowseVibeCodingRoot);
                }
                if widgets::secondary_btn(ui, p, "Add folder", true).clicked() {
                    submit_root = true;
                }
            });
            if submit_root {
                actions.push(UiAction::AddVibeCodingRoot(state.vibe_root_input.clone()));
            }
            if let Some(err) = state.vibe_root_error.as_deref().filter(|s| !s.is_empty()) {
                ui.add_space(4.0);
                ui.label(RichText::new(err).size(12.0).color(p.rec));
            }

            ui.add_space(8.0);
            if view.settings.vibe_coding_roots.is_empty() {
                ui.label(
                    RichText::new(
                        "Add one or more project folders so Draftr can match @file mentions and symbol names while coding.",
                    )
                    .size(12.0)
                    .color(p.muted),
                );
            } else {
                for (idx, root) in view.settings.vibe_coding_roots.iter().enumerate() {
                    if idx > 0 {
                        widgets::hline_soft(ui, p);
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let path_w = (ui.available_width() - 78.0).max(100.0);
                        ui.allocate_ui_with_layout(
                            vec2(path_w, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(root)
                                            .size(12.0)
                                            .monospace()
                                            .color(p.fg),
                                    )
                                    .wrap(),
                                );
                            },
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::ghost_btn(ui, p, "Remove", true).clicked() {
                                actions.push(UiAction::RemoveVibeCodingRoot(idx));
                            }
                        });
                    });
                    ui.add_space(4.0);
                }
            }

            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                let can_reindex = !view.settings.vibe_coding_roots.is_empty();
                if widgets::secondary_btn(ui, p, "Re-index workspaces", can_reindex).clicked() {
                    actions.push(UiAction::RefreshVibeIndex);
                }
                if stats.truncated {
                    widgets::badge(ui, p, "Index capped at 10,000 files", Some(p.amber));
                }
            });
        },
    );
}

fn render_integrations_toolbox_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let stats = &state.toolbox_stats;
    let has_path = !view.settings.toolbox_file_path.trim().is_empty();
    let (badge_text, badge_tint) = if !view.settings.toolbox_enabled {
        ("Disabled".to_owned(), None)
    } else if stats.error.is_some() {
        ("File error".to_owned(), Some(p.rec))
    } else if stats.commands_count > 0 {
        (format!("{} commands", stats.commands_count), Some(p.green))
    } else if stats.chars_count > 0 {
        ("Loaded".to_owned(), Some(p.accent))
    } else if has_path {
        ("Ready".to_owned(), None)
    } else {
        ("No file".to_owned(), None)
    };

    widgets::frame_titled_badge_help(
        ui,
        p,
        "My Tools & Commands (Toolbox)",
        &badge_text,
        badge_tint,
        Some("Point Draftr at one Markdown/text cheat sheet of your plugins, skills, and commands. Always included in Prompt Lab alongside any project folder, and rewrites spoken commands in coding apps (0 MB VRAM)."),
        false,
        |ui| {
            let mut enabled = view.settings.toolbox_enabled;
            if setting_toggle_row(
                ui,
                p,
                "Use Toolbox in Prompt Lab & Cleanup",
                Some(
                    "Adds matching plugin/skill instructions to Prompt Lab and expands spoken commands like \"slash grill me\" or \"slash plan\".",
                ),
                &mut enabled,
            ) {
                actions.push(UiAction::SetToolboxEnabled(enabled));
            }

            ui.add_space(8.0);
            widgets::hline_soft(ui, p);
            ui.add_space(8.0);

            section_overline(ui, p, "Toolbox file (.md or .txt)");
            ui.add_space(6.0);

            let mut submit_path = false;
            ui.horizontal_wrapped(|ui| {
                let input_w = (ui.available_width() - 88.0).clamp(120.0, 320.0);
                let resp = ui.add(
                    TextEdit::singleline(&mut state.toolbox_path_input)
                        .hint_text(r"e.g. C:\dev\toolbox.md")
                        .desired_width(input_w),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    submit_path = true;
                }
                if widgets::secondary_btn(ui, p, "Save", true).clicked() {
                    submit_path = true;
                }
            });
            if submit_path {
                actions.push(UiAction::SetToolboxFilePath(state.toolbox_path_input.clone()));
            }

            if let Some(err) = state
                .toolbox_path_error
                .as_deref()
                .or(stats.error.as_deref())
                .filter(|s| !s.is_empty())
            {
                ui.add_space(4.0);
                ui.add(egui::Label::new(RichText::new(err).size(12.0).color(p.rec)).wrap());
            }

            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if widgets::secondary_btn(ui, p, "Browse…", true).clicked() {
                    actions.push(UiAction::BrowseToolboxFile);
                }
                if widgets::secondary_btn(ui, p, "Create starter", true)
                    .on_hover_text("Create %APPDATA%\\Draftr\\toolbox.md if missing and load it")
                    .clicked()
                {
                    actions.push(UiAction::CreateStarterToolboxFile);
                }
                if widgets::secondary_btn(ui, p, "Reload", has_path).clicked() {
                    actions.push(UiAction::RefreshToolboxIndex);
                }
                let can_clear = has_path || !state.toolbox_path_input.trim().is_empty();
                if widgets::ghost_btn(ui, p, "Clear", can_clear).clicked() {
                    actions.push(UiAction::ClearToolboxFilePath);
                }
                if stats.truncated {
                    widgets::badge(ui, p, "File capped at 32 KiB", Some(p.amber));
                }
            });
        },
    );
}

fn section_overline(ui: &mut Ui, p: &Palette, text: &str) {
    ui.label(RichText::new(text).size(11.5).strong().color(p.muted));
}

fn setting_row_inner(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    status: Option<&str>,
    help: Option<&str>,
    control: impl FnOnce(&mut Ui),
) {
    let status_trimmed = status.map(str::trim).filter(|s| !s.is_empty());
    let avail = ui.available_width();
    if avail < 460.0 {
        ui.vertical(|ui| {
            ui.set_max_width(avail);
            widgets::label_with_help(ui, p, title, 14.0, true, help);
            if let Some(st) = status_trimmed {
                ui.add(egui::Label::new(RichText::new(st).size(12.0).color(p.muted)).wrap());
            }
            ui.add_space(4.0);
            control(ui);
        });
    } else {
        let gap = 12.0_f32;
        let left_w = (avail * 0.52).clamp(160.0, 420.0);
        let right_w = (avail - left_w - gap).max(120.0);
        let min_row_h = ui.spacing().interact_size.y.max(32.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            let left_resp = if let Some(st) = status_trimmed {
                ui.allocate_ui_with_layout(
                    vec2(left_w, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(left_w);
                        ui.set_max_width(left_w);
                        widgets::label_with_help(ui, p, title, 14.0, true, help);
                        ui.add(
                            egui::Label::new(RichText::new(st).size(12.0).color(p.muted)).wrap(),
                        );
                    },
                )
            } else {
                ui.allocate_ui_with_layout(
                    vec2(left_w, min_row_h),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.set_width(left_w);
                        ui.set_max_width(left_w);
                        widgets::label_with_help(ui, p, title, 14.0, true, help);
                    },
                )
            };
            let row_h = left_resp.response.rect.height().max(min_row_h);
            ui.allocate_ui_with_layout(
                vec2(right_w, row_h),
                Layout::right_to_left(Align::Center),
                |ui| {
                    ui.set_width(right_w);
                    ui.set_max_width(right_w);
                    control(ui);
                },
            );
        });
    }
}

pub(crate) fn setting_row(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    help: Option<&str>,
    control: impl FnOnce(&mut Ui),
) {
    setting_row_inner(ui, p, title, None, help, control);
}

/// Row with live dynamic status text beneath the title and optional `(?)` tooltip.
fn setting_status_row(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    status: &str,
    help: Option<&str>,
    control: impl FnOnce(&mut Ui),
) {
    setting_row_inner(ui, p, title, Some(status), help, control);
}

pub(crate) fn setting_toggle_row(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    help: Option<&str>,
    value: &mut bool,
) -> bool {
    let mut changed = false;
    let avail = ui.available_width();

    if avail < 190.0 {
        ui.vertical(|ui| {
            widgets::label_with_help(ui, p, title, 14.0, true, help);
            ui.add_space(4.0);
            if widgets::pill_toggle_labeled(ui, p, value, title).changed() {
                changed = true;
            }
        });
    } else {
        let gap = 14.0_f32;
        let text_w = (avail - widgets::TOGGLE_WIDTH - gap).max(100.0);
        let min_h = 28.0_f32;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            let left_resp = ui.allocate_ui_with_layout(
                vec2(text_w, min_h),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_width(text_w);
                    ui.set_max_width(text_w);
                    widgets::label_with_help(ui, p, title, 14.0, true, help);
                },
            );
            let row_h = left_resp.response.rect.height().max(min_h);
            ui.allocate_ui_with_layout(
                vec2(widgets::TOGGLE_WIDTH, row_h),
                Layout::right_to_left(Align::Center),
                |ui| {
                    ui.set_width(widgets::TOGGLE_WIDTH);
                    if widgets::pill_toggle_labeled(ui, p, value, title).changed() {
                        changed = true;
                    }
                },
            );
        });
    }
    changed
}

/// Scopes `egui::Slider` to compact proportions (`20 px` height, `4 px` rail, `104 px` track)
/// matching `widgets::pill_toggle` (`38×20 px`) so slider rows align cleanly with neighboring toggles.
fn compact_slider_scope<R>(ui: &mut Ui, p: &Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        let style = ui.style_mut();
        style.spacing.interact_size.y = 20.0;
        style.spacing.slider_width = 104.0;
        style.spacing.slider_rail_height = 4.0;
        style.spacing.button_padding = vec2(8.0, 2.0);
        style.spacing.item_spacing.x = 6.0;
        style.visuals.selection.bg_fill = p.accent;
        let track_bg = if p.dark { p.bg } else { p.surface2 };
        style.visuals.widgets.inactive.bg_fill = track_bg;
        style.visuals.widgets.inactive.weak_bg_fill = track_bg;
        style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.line_soft());
        style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.5_f32, p.fg);
        style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, p.accent);
        style.visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, p.accent);
        add(ui)
    })
    .inner
}

fn compact_readout_pill(ui: &mut Ui, p: &Palette, text: &str, previewing: bool) {
    let fill = if previewing {
        crate::theme::blend(p.surface, p.accent, if p.dark { 0.16 } else { 0.10 })
    } else {
        p.bg
    };
    let border = if previewing { p.accent } else { p.line_soft() };
    let fg = if previewing { p.accent } else { p.fg };
    let galley = ui
        .fonts(|f| f.layout_no_wrap(text.to_owned(), FontId::monospace(11.5), fg));
    let desired = vec2(galley.size().x + 16.0, (galley.size().y + 4.0).max(22.0));
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().rect(
            rect,
            CornerRadius::same(7),
            fill,
            Stroke::new(1.0_f32, border),
            StrokeKind::Inside,
        );
        let text_pos = pos2(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(text_pos, galley, fg);
    }
}

fn compact_reset_btn(ui: &mut Ui, p: &Palette, enabled: bool) -> egui::Response {
    let (fg, fill, stroke) = if enabled {
        (p.fg, p.surface, p.line)
    } else {
        (p.disabled_btn_fg(), p.disabled_btn_fill(), p.line_soft())
    };
    let b = egui::Button::new(RichText::new("Reset").size(11.5).color(fg))
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, stroke))
        .corner_radius(CornerRadius::same(7))
        .min_size(vec2(0.0, 22.0));
    if enabled {
        ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        widgets::add_disabled_btn(ui, b)
    }
}

/// Shared commit-on-release state machine for compact sliders. Holds `draft` during pointer drags
/// (preventing mid-drag layout/zoom thrash or disk-save spam) and commits once on release or click/keys.
fn slider_commit_on_release<T: Copy>(
    ui: &Ui,
    resp: &eframe::egui::Response,
    value: T,
    draft: &mut Option<T>,
    applied: T,
    differs: impl FnOnce(T, T) -> bool,
) -> Option<T> {
    if resp.drag_started() || resp.dragged() {
        *draft = Some(value);
        None
    } else if resp.drag_stopped() {
        let committed = draft.take().unwrap_or(value);
        differs(committed, applied).then_some(committed)
    } else if resp.changed() {
        *draft = None;
        differs(value, applied).then_some(value)
    } else if draft.is_some() && !ui.input(|i| i.pointer.any_down()) {
        let committed = draft.take().unwrap_or(value);
        differs(committed, applied).then_some(committed)
    } else {
        None
    }
}

fn render_zoom_preview_strip(ui: &mut Ui, p: &Palette, preview: f32, applied_zoom: f32) {
    let rel = (preview / applied_zoom.max(0.5)).clamp(0.6, 1.8);
    let pct = (preview * 100.0).round() as i32;
    ui.add_space(6.0);
    Frame::default()
        .fill(crate::theme::blend(p.surface, p.accent, if p.dark { 0.08 } else { 0.05 }))
        .stroke(Stroke::new(1.0_f32, p.accent.gamma_multiply(0.45)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("Live preview — Hold Right Ctrl to dictate naturally.")
                    .font(FontId::proportional((14.0 * rel).clamp(10.0, 24.0)))
                    .strong()
                    .color(p.fg),
            );
            ui.label(
                RichText::new(format!("Release slider to apply {pct}% across Draftr"))
                    .font(FontId::proportional((11.5 * rel).clamp(9.0, 18.0)))
                    .color(p.muted),
            );
        });
}

// ---------------------------------------------------------------------------
// Section 1: General
// ---------------------------------------------------------------------------

fn render_desktop_breadcrumb(
    ui: &mut Ui,
    p: &Palette,
    parent_lbl: &str,
    title_lbl: &str,
    back_id_salt: Option<&str>,
    request_back_focus: bool,
) -> bool {
    let mut back_clicked = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let back_w = (parent_lbl.len() as f32 * 7.2 + 72.0).clamp(112.0, 180.0);
        let (back_r, back_resp) = if let Some(salt) = back_id_salt {
            ui.push_id(salt, |ui| {
                ui.allocate_exact_size(vec2(back_w, 30.0), Sense::click())
            })
            .inner
        } else {
            ui.allocate_exact_size(vec2(back_w, 30.0), Sense::click())
        };
        if let Some(salt) = back_id_salt {
            ui.ctx()
                .data_mut(|d| d.insert_temp(Id::new(salt), back_resp.id));
        }
        if request_back_focus {
            back_resp.request_focus();
        }
        let label = format!("Back to {parent_lbl}");
        back_resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label.clone())
        });
        let hovered = back_resp.hovered();
        let fill = if hovered { p.surface2 } else { p.surface };
        let stroke = Stroke::new(1.0_f32, if hovered { p.accent } else { p.line });
        ui.painter().rect_filled(back_r, CornerRadius::same(7), fill);
        ui.painter().rect_stroke(back_r, CornerRadius::same(7), stroke, StrokeKind::Inside);
        let ico_r = Rect::from_min_size(
            pos2(back_r.left() + 9.0, back_r.center().y - 6.5),
            vec2(13.0, 13.0),
        );
        widgets::draw_icon(ui.painter(), ico_r, widgets::Icon::ArrowLeft, p.fg);
        let gal = widgets::layout_clipped_legend(
            ui.painter(),
            &label,
            FontId::new(12.5, FontFamily::Name("semibold".into())),
            p.fg,
            back_w - 30.0,
        );
        ui.painter().galley(
            pos2(back_r.left() + 26.0, back_r.center().y - gal.size().y * 0.5),
            gal,
            p.fg,
        );
        if back_resp.has_focus() {
            ui.painter().rect_stroke(
                back_r.expand(1.5),
                CornerRadius::same(8),
                Stroke::new(2.0_f32, p.accent),
                StrokeKind::Outside,
            );
        }
        if back_resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            back_clicked = true;
        }

        ui.label(RichText::new(title_lbl).size(15.5).strong().color(p.fg));
    });
    ui.add_space(6.0);
    widgets::hline_soft(ui, p);
    ui.add_space(10.0);
    back_clicked
}

pub(crate) fn render_screen_assistant_summary_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
) {
    let hk = view.settings.assistant_hotkey.map_or("Off (not set)", Hotkey::label);
    let scope = if view.settings.assistant_capture_full_screen {
        "Full monitor"
    } else {
        "Active window"
    };
    let engine = if view.settings.assistant_provider == PromptProvider::Gemini
        && view.settings.assistant_live_mode
    {
        "Gemini Live".to_owned()
    } else {
        view.settings.assistant_provider.label().to_owned()
    };
    let summary = format!("{hk} · {scope} · {engine}");
    let sc = ui.scope(|ui| {
        widgets::frame_titled(ui, p, "Screen Assistant", None, false, |ui| {
            setting_status_row(
                ui,
                p,
                "Configure vision, engine & voice",
                &summary,
                Some("Check what will be captured and which service will receive it."),
                |ui| {
                    let btn = widgets::secondary_btn(ui, p, "Configure", true);
                    let btn_id = btn.id;
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(Id::new(crate::ui::SCREEN_ASSISTANT_OPEN_BTN_ID), btn_id);
                    });
                    if btn
                        .on_hover_text("Open Screen Assistant hotkey, capture scope, AI engine, and voice controls")
                        .clicked()
                    {
                        ui.ctx()
                            .data_mut(|d| d.insert_temp(Id::new("screen_assistant_opener_id"), btn_id));
                        state.screen_assistant_open = true;
                    }
                },
            );
        });
    });
    maybe_highlight_search_target(ui, p, state, "screen_assistant.tts", sc.response.rect);
}

/// Shared Screen Assistant drilldown handler used by both `SlimPrefsTab::ShortcutsEngines` and
/// legacy `render_general`, keeping `Esc` focus-return and AccessKit parity in one place.
/// Returns `true` when the full-tab Screen Assistant drilldown rendered and took over the body.
pub(crate) fn render_screen_assistant_drilldown(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    parent_label: &str,
    show_compact_breadcrumb: bool,
    actions: &mut Vec<UiAction>,
) -> bool {
    let avail_w = ui.available_width();
    let was_open_key = Id::new("screen_assistant_was_open");
    let focus_pending_key = Id::new("screen_assistant_focus_pending");
    if !view.settings.dictation_only && state.screen_assistant_open {
        let (was_open, focus_pending) = ui.ctx().data(|d| {
            (
                d.get_temp::<bool>(was_open_key).unwrap_or(false),
                d.get_temp::<bool>(focus_pending_key).unwrap_or(false),
            )
        });
        let compact = is_compact_settings_chrome(view, avail_w);
        let request_back_focus = !was_open || focus_pending;
        ui.ctx().data_mut(|d| {
            d.insert_temp(was_open_key, true);
            if compact && !was_open {
                d.insert_temp(focus_pending_key, true);
            } else if !compact && request_back_focus {
                d.insert_temp(focus_pending_key, false);
            }
        });
        if compact && !was_open {
            ui.ctx().request_repaint();
        }
        let mut esc_closed = false;
        if !ui.ctx().memory(|m| m.any_popup_open())
            && ui.ctx().input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            esc_closed = true;
        }
        if esc_closed {
            close_active_drilldown(ui.ctx(), state, actions);
            return true;
        }
        if (show_compact_breadcrumb || !compact)
            && render_desktop_breadcrumb(
                ui,
                p,
                parent_label,
                "Screen Assistant",
                Some(crate::ui::SCREEN_ASSISTANT_BACK_BTN_ID),
                request_back_focus,
            )
        {
            close_active_drilldown(ui.ctx(), state, actions);
            return true;
        }
        let sa_scope = ui.scope(|ui| {
            render_general_screen_assistant_card(ui, p, view, state, actions);
        });
        maybe_highlight_search_target(ui, p, state, "screen_assistant.tts", sa_scope.response.rect);
        return true;
    }

    let was_open = ui.ctx().data(|d| d.get_temp::<bool>(was_open_key).unwrap_or(false));
    if was_open {
        let opener = ui.ctx().data_mut(|d| {
            d.insert_temp(was_open_key, false);
            d.insert_temp(focus_pending_key, false);
            let id = d
                .get_temp::<Id>(Id::new("screen_assistant_opener_id"))
                .or_else(|| d.get_temp::<Id>(Id::new(crate::ui::SCREEN_ASSISTANT_OPEN_BTN_ID)));
            d.remove::<Id>(Id::new("screen_assistant_opener_id"));
            id
        });
        if let Some(id) = opener {
            restore_settings_focus(ui.ctx(), state, id);
        }
    }
    false
}

fn render_general(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let avail_w = ui.available_width();
    if render_screen_assistant_drilldown(ui, p, view, state, "General", false, actions) {
        return;
    }

    if avail_w >= WORKBENCH_TWO_COL_MIN_W {
        workbench_two_col(
            ui,
            avail_w,
            state,
            actions,
            |ui, state, actions| {
                let dict_sc = ui.scope(|ui| {
                    render_general_dictation_card(ui, p, view, state, actions);
                });
                maybe_highlight_search_target(ui, p, state, "general.dictation", dict_sc.response.rect);
                if !view.settings.dictation_only {
                    ui.add_space(12.0);
                    render_screen_assistant_summary_card(ui, p, view, state);
                }
            },
            |ui, state, actions| {
                let beh_sc = ui.scope(|ui| {
                    render_general_behavior_card(ui, p, view, state, actions);
                });
                maybe_highlight_search_target(ui, p, state, "general.behavior", beh_sc.response.rect);
            },
        );
    } else {
        let dict_sc = ui.scope(|ui| {
            render_general_dictation_card(ui, p, view, state, actions);
        });
        maybe_highlight_search_target(ui, p, state, "general.dictation", dict_sc.response.rect);
        ui.add_space(12.0);
        let beh_sc = ui.scope(|ui| {
            render_general_behavior_card(ui, p, view, state, actions);
        });
        maybe_highlight_search_target(ui, p, state, "general.behavior", beh_sc.response.rect);
        if !view.settings.dictation_only {
            ui.add_space(12.0);
            render_screen_assistant_summary_card(ui, p, view, state);
        }
    }
    // Single-key gestures & pill preview already render inside `render_general_dictation_card`.
}

pub(crate) fn secondary_hotkey_conflict_label(
    hk: Hotkey,
    settings: &crate::storage::Settings,
    slot: crate::settings_bridge::HotkeySlot,
) -> Option<&'static str> {
    let id = crate::settings_bridge::hotkey_id(hk);
    match crate::settings_bridge::hotkey_conflict_role(id, settings, slot) {
        Some("Dictate & Paste") => Some("dictation key"),
        Some("Dictate, Clean & Paste") => Some("clean dictation key"),
        Some("Command Mode") => Some("command key"),
        Some("Screen Assistant") => Some("assistant key"),
        Some(_) => Some("in use"),
        None => None,
    }
}

pub(crate) fn render_secondary_hotkey_combo(
    ui: &mut Ui,
    id_salt: &str,
    mut current: Option<Hotkey>,
    conflict_reason: impl Fn(Hotkey) -> Option<&'static str>,
) -> Option<Option<Hotkey>> {
    let selected_text = current.map_or("Off (not set)", Hotkey::label);
    let mut changed = false;
    widgets::bounded_combo(ui, id_salt, selected_text, None, 175.0, |ui| {
        if ui.selectable_value(&mut current, None, "Off (not set)").changed() {
            changed = true;
        }
        for &hk in Hotkey::platform_all() {
            let reason = conflict_reason(hk);
            let text = match reason {
                Some(r) => format!("{} ({r})", hk.label()),
                None => hk.label().to_owned(),
            };
            ui.add_enabled_ui(reason.is_none(), |ui| {
                if ui.selectable_value(&mut current, Some(hk), text).changed() {
                    changed = true;
                }
            });
        }
    });
    changed.then_some(current)
}

pub(crate) fn single_key_gestures_and_pill_preview(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    compact: bool,
) {
    let top = ui.cursor().min;
    single_key_gestures_and_pill_preview_for_hotkey(ui, p, view.hotkey_display, compact);
    view.tour_registry.track_rect(
        "settings.smart_taps",
        ui,
        egui::Rect::from_min_max(top, egui::pos2(ui.max_rect().right(), ui.cursor().top())),
    );
}

pub(crate) fn single_key_gestures_and_pill_preview_for_hotkey(
    ui: &mut Ui,
    p: &Palette,
    hotkey_display: &str,
    compact: bool,
) {
    let hk = if hotkey_display.is_empty() {
        if cfg!(target_os = "macos") { "Right Option" } else { "Right Ctrl" }
    } else {
        hotkey_display
    };
    let tile_bg = p.bg;
    let tile_border = p.line_soft();
    let accent_fg = Palette::ensure_text_aa(p.accent, tile_bg, p.fg);
    let body_fg = Palette::ensure_text_aa(p.fg, tile_bg, p.fg);
    let muted_fg = Palette::ensure_text_aa(p.muted, tile_bg, body_fg);

    // Visual Gesture Cheat-Sheet (replaces old Smart Taps toggle + dense prose).
    // Uses explicit fixed-width rows (never `egui::Grid`) so first-frame layout never triggers
    // `ctx.request_discard` and never drops restored keyboard focus.
    let avail = ui.available_width().max(180.0);
    let cols = if !compact && avail >= 420.0 { 4 } else { 2 };
    let gap = if compact { 4.0_f32 } else { 6.0_f32 };
    let tile_w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).floor().max(80.0);
    let tile_h = if compact { 28.0_f32 } else { 42.0_f32 };
    let tiles: [(&str, &str, bool); 4] = [
        ("Hold / 2x", "Talk / Hands-free", true),
        ("1x / 2x Rec", "AI Clean / Raw", false),
        ("3x Press", "Lantern Action Pill", true),
        ("Esc", "Discard take", false),
    ];

    for (row_idx, row) in tiles.chunks(cols).enumerate() {
        if row_idx > 0 {
            ui.add_space(gap);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (head, desc, highlight) in row {
                let (rect, _) = ui.allocate_exact_size(vec2(tile_w, tile_h), Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(rect, CornerRadius::same(7), tile_bg);
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(7),
                    Stroke::new(
                        1.0_f32,
                        if *highlight { p.accent.gamma_multiply(0.65) } else { tile_border },
                    ),
                    StrokeKind::Inside,
                );
                let pad_x = if compact { 7.0 } else { 9.0 };
                if *head == "Esc" {
                    let cy = rect.center().y;
                    let key_rect = egui::Rect::from_min_size(
                        pos2(rect.left() + pad_x, cy - 8.0),
                        vec2(28.0, 16.0),
                    );
                    let skirt_fill = blend(p.bg, Color32::BLACK, if p.dark { 0.45 } else { 0.22 });
                    let key_face = p.surface;
                    painter.rect_filled(
                        key_rect.translate(vec2(0.0, 1.5)),
                        CornerRadius::same(4),
                        skirt_fill,
                    );
                    painter.rect_filled(key_rect, CornerRadius::same(4), key_face);
                    painter.rect_stroke(
                        key_rect,
                        CornerRadius::same(4),
                        Stroke::new(1.0_f32, p.line),
                        StrokeKind::Inside,
                    );
                    painter.text(
                        key_rect.center(),
                        Align2::CENTER_CENTER,
                        "Esc",
                        FontId::proportional(10.0),
                        Palette::ensure_text_aa(p.fg, key_face, p.fg),
                    );
                    painter.text(
                        pos2(key_rect.right() + 6.0, cy),
                        Align2::LEFT_CENTER,
                        *desc,
                        FontId::proportional(if compact { 10.5 } else { 11.5 }),
                        muted_fg,
                    );
                } else {
                    let head_y = rect.top() + if compact { 8.5 } else { 13.5 };
                    let desc_y = rect.bottom() - if compact { 7.5 } else { 11.5 };
                    painter.text(
                        pos2(rect.left() + pad_x, head_y),
                        Align2::LEFT_CENTER,
                        *head,
                        FontId::proportional(if compact { 10.0 } else { 11.5 }),
                        if *highlight { accent_fg } else { body_fg },
                    );
                    painter.text(
                        pos2(rect.left() + pad_x, desc_y),
                        Align2::LEFT_CENTER,
                        *desc,
                        FontId::proportional(if compact { 10.0 } else { 11.0 }),
                        muted_fg,
                    );
                }
            }
        });
    }

    ui.add_space(if compact { 4.0 } else { 6.0 });

    // Sotto-inspired 1-row Live Pill State Preview (Idle · Listening · 3x Pill · Done)
    let state_id = Id::new("draftr_live_pill_preview_state");
    let mut pill_state = ui
        .ctx()
        .data(|d| d.get_temp::<u8>(state_id))
        .unwrap_or(0);

    let paint_pill_bar = |ui: &mut Ui, pill_w: f32, pill_h: f32, pill_state: u8, hk: &str| {
        let (rect, _) = ui.allocate_exact_size(vec2(pill_w, pill_h), Sense::hover());
        let painter = ui.painter();
        let pill_fill = p.surface;
        let pill_fg = Palette::ensure_text_aa(p.fg, pill_fill, p.fg);
        let pill_accent = Palette::ensure_text_aa(p.accent, pill_fill, pill_fg);
        let pill_r = CornerRadius::same((pill_h * 0.5).round() as u8);
        painter.rect_filled(rect, pill_r, pill_fill);
        painter.rect_stroke(
            rect,
            pill_r,
            Stroke::new(1.2_f32, p.accent),
            StrokeKind::Inside,
        );
        let cy = rect.center().y;
        let pill_font = if compact { 10.0 } else { 11.5 };
        let clipped = painter.with_clip_rect(rect.shrink2(vec2(6.0, 1.0)));
        match pill_state {
            0 => {
                clipped.circle_filled(pos2(rect.left() + 11.0, cy), 3.0, p.accent);
                clipped.text(
                    pos2(rect.left() + 20.0, cy),
                    Align2::LEFT_CENTER,
                    format!("Ready · {hk}"),
                    FontId::proportional(pill_font),
                    pill_fg,
                );
            }
            1 => {
                let bars = [4.0_f32, 7.5, 11.0, 7.5, 4.0];
                for (i, h) in bars.iter().enumerate() {
                    let bx = rect.left() + 10.0 + i as f32 * 3.5;
                    clipped.line_segment(
                        [pos2(bx, cy - h * 0.5), pos2(bx, cy + h * 0.5)],
                        Stroke::new(1.6_f32, if i == 2 { pill_fg } else { p.accent }),
                    );
                }
                clipped.text(
                    pos2(rect.left() + 31.0, cy),
                    Align2::LEFT_CENTER,
                    if compact { "0:04 Listening" } else { "0:04  Listening (focus kept)" },
                    FontId::monospace(pill_font),
                    pill_accent,
                );
            }
            2 => {
                clipped.circle_filled(pos2(rect.left() + 11.0, cy), 3.0, p.accent);
                clipped.text(
                    pos2(rect.left() + 20.0, cy),
                    Align2::LEFT_CENTER,
                    if compact { "Polish · Reply · Ask" } else { "Polish · Concise · Reply · Ask · More" },
                    FontId::proportional(if compact { 10.0 } else { 11.0 }),
                    pill_fg,
                );
            }
            _ => {
                let cx = rect.left() + 11.0;
                clipped.line_segment([pos2(cx - 3.2, cy), pos2(cx - 0.6, cy + 2.8)], Stroke::new(1.6_f32, p.accent));
                clipped.line_segment([pos2(cx - 0.6, cy + 2.8), pos2(cx + 4.2, cy - 3.0)], Stroke::new(1.6_f32, p.accent));
                clipped.text(
                    pos2(rect.left() + 21.0, cy),
                    Align2::LEFT_CENTER,
                    if compact { "Inserted" } else { "Inserted into active app" },
                    FontId::proportional(pill_font),
                    pill_fg,
                );
            }
        }
    };

    Frame::default()
        .fill(tile_bg)
        .stroke(Stroke::new(1.0_f32, tile_border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(if compact { Margin::symmetric(6, 3) } else { Margin::symmetric(8, 6) })
        .show(ui, |ui| {
            ui.set_width((ui.available_width()).max(140.0));
            if compact {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    for (idx, (short_lbl, full_lbl)) in [
                        ("Idle", "Idle"),
                        ("Live", "Listening"),
                        ("3x", "3x Pill"),
                        ("Done", "Done"),
                    ]
                    .iter()
                    .enumerate()
                    {
                        let active = pill_state == idx as u8;
                        let fill = if active { p.accent } else { p.surface };
                        let fg = if active {
                            Palette::ensure_text_aa(p.accent_fg, fill, p.bg)
                        } else {
                            Palette::ensure_text_aa(p.fg, fill, p.fg)
                        };
                        let btn = egui::Button::new(RichText::new(*short_lbl).size(9.5).color(fg))
                            .fill(fill)
                            .stroke(Stroke::new(1.0_f32, if active { p.accent } else { p.line }))
                            .corner_radius(CornerRadius::same(4))
                            .min_size(vec2(0.0, 20.0));
                        let resp = ui.add(btn);
                        resp.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                true,
                                format!("Preview {full_lbl} pill state"),
                            )
                        });
                        if resp.clicked() {
                            pill_state = idx as u8;
                            ui.ctx().data_mut(|d| d.insert_temp(state_id, pill_state));
                        }
                    }
                    let rem_w = ui.available_width().max(118.0);
                    paint_pill_bar(ui, rem_w, 20.0, pill_state, hk);
                });
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    ui.label(RichText::new("Pill preview:").size(11.5).strong().color(muted_fg));
                    for (idx, lbl) in ["Idle", "Listening", "3x Pill", "Done"].iter().enumerate() {
                        let active = pill_state == idx as u8;
                        let fill = if active { p.accent } else { p.surface };
                        let fg = if active {
                            Palette::ensure_text_aa(p.accent_fg, fill, p.bg)
                        } else {
                            Palette::ensure_text_aa(p.fg, fill, p.fg)
                        };
                        let btn = egui::Button::new(RichText::new(*lbl).size(11.0).color(fg))
                            .fill(fill)
                            .stroke(Stroke::new(1.0_f32, if active { p.accent } else { p.line }))
                            .corner_radius(CornerRadius::same(5))
                            .min_size(vec2(0.0, 22.0));
                        let resp = ui.add(btn);
                        resp.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                true,
                                format!("Preview {lbl} pill state"),
                            )
                        });
                        if resp.clicked() {
                            pill_state = idx as u8;
                            ui.ctx().data_mut(|d| d.insert_temp(state_id, pill_state));
                        }
                    }
                });
                ui.add_space(4.0);
                let pill_w = ui.available_width().min(290.0).max(170.0);
                paint_pill_bar(ui, pill_w, 26.0, pill_state, hk);
            }
        });
}

pub(crate) fn render_advanced_direct_shortcuts(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    actions: &mut Vec<UiAction>,
    id_prefix: &str,
    include_assistant: bool,
) {
    if view.settings.dictation_only {
        return;
    }
    let has_any_direct = view.settings.command_hotkey.is_some()
        || (include_assistant && view.settings.assistant_hotkey.is_some());
    let open_id = Id::new((id_prefix, "adv_direct_shortcuts_open"));
    let mut is_open = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(open_id))
        .unwrap_or(has_any_direct);

    if widgets::disclosure_btn(
        ui,
        p,
        "Advanced direct shortcuts (optional)",
        is_open,
        12.0,
        false,
        p.muted,
    )
    .clicked()
    {
        is_open = !is_open;
        ui.ctx().data_mut(|d| d.insert_temp(open_id, is_open));
    }
    if !is_open {
        return;
    }

    ui.add_space(6.0);
    setting_row(
        ui,
        p,
        "Command Mode hotkey",
        Some("Highlight text in any app, press this key, and speak an edit (also reachable via 3x press)."),
        |ui| {
            if let Some(next_hk) = render_secondary_hotkey_combo(
                ui,
                &format!("{id_prefix}_command_hotkey"),
                view.settings.command_hotkey,
                |hk| {
                    secondary_hotkey_conflict_label(
                        hk,
                        view.settings,
                        crate::settings_bridge::HotkeySlot::CommandMode,
                    )
                },
            ) {
                actions.push(UiAction::SetCommandHotkey(next_hk));
            }
        },
    );
    let ctrl_c_bound = view
        .settings
        .registered_hotkey
        .as_deref()
        .is_some_and(|h| h.eq_ignore_ascii_case("ctrl+c"));
    if ctrl_c_bound && view.settings.command_hotkey.is_some() {
        ui.add_space(6.0);
        let fill = blend(p.surface, p.amber, 0.14);
        let txt = Palette::ensure_text_aa(p.amber, fill, p.fg);
        Frame::default()
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, p.amber.gamma_multiply(0.6)))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(
                        "Command Mode is paused while Ctrl+C is assigned to a dictation hotkey.",
                    )
                    .size(12.0)
                    .color(txt),
                );
            });
    }

    if include_assistant {
        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);
        setting_row(
            ui,
            p,
            "Screen Assistant hotkey",
            Some("Captures once on press, answers out loud, leaves clipboard alone (also in 3x Action Pill)."),
            |ui| {
                if let Some(next_hk) = render_secondary_hotkey_combo(
                    ui,
                    &format!("{id_prefix}_assistant_hotkey"),
                    view.settings.assistant_hotkey,
                    |hk| {
                        secondary_hotkey_conflict_label(
                            hk,
                            view.settings,
                            crate::settings_bridge::HotkeySlot::ScreenAssistant,
                        )
                    },
                ) {
                    actions.push(UiAction::SetAssistantHotkey(next_hk));
                }
            },
        );
    }
}

fn render_general_dictation_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    widgets::frame_titled(ui, p, "Dictation", None, false, |ui| {
        let keys_top = ui.cursor().min;
        setting_row(
            ui,
            p,
            "Dictate & Quick Actions",
            Some("One key for Hold to talk, 2x hands-free, 1x/2x finish, and 3x Lantern Action Pill."),
            |ui| {
                let label = if view.hotkey_display.is_empty() {
                    "Right Ctrl"
                } else {
                    view.hotkey_display
                };
                let max_w = ui.available_width().max(120.0);
                let well_resp = widgets::shortcut_well(
                    ui,
                    p,
                    label,
                    widgets::KeycapStyle::STANDARD,
                    Some(max_w),
                )
                .on_hover_text(format!("Click to change Dictate & Quick Actions key ({label})"));
                if well_resp.clicked() {
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(Id::new("hotkey_modal_opener_id"), well_resp.id));
                    actions.push(UiAction::OpenHotkeyPicker);
                }
            },
        );

        ui.add_space(6.0);
        let compact_card = ui.available_width() < 460.0;
        single_key_gestures_and_pill_preview(ui, p, view, compact_card);
        view.tour_registry.track_rect(
            "settings.dictation_keys",
            ui,
            egui::Rect::from_min_max(keys_top, egui::pos2(ui.max_rect().right(), ui.cursor().top())),
        );

        if !view.settings.dictation_only {
            ui.add_space(8.0);
            widgets::hline_soft(ui, p);
            ui.add_space(6.0);
            render_advanced_direct_shortcuts(ui, p, view, actions, "settings", false);
        }

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        let mic_top = ui.cursor().min;
        let mic_help = if view.settings.dictation_only {
            "Input device used for dictation."
        } else {
            "Input device used for dictation and meeting notes."
        };
        setting_row(
            ui,
            p,
            "Microphone",
            Some(mic_help),
            |ui| {
                let mut selected = view.settings.microphone.clone();
                let current_label = if selected.is_empty() {
                    DEFAULT_MIC_LABEL.to_owned()
                } else {
                    selected.clone()
                };
                let mut changed = false;
                let avail_w = ui.available_width();
                let refresh_w = 72.0_f32;
                let gap = 6.0_f32;
                let combo_w = (avail_w - refresh_w - gap).clamp(120.0, 220.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    widgets::bounded_combo(
                        ui,
                        "settings_microphone",
                        &current_label,
                        Some(&current_label),
                        combo_w,
                        |ui| {
                            if ui
                                .selectable_value(&mut selected, String::new(), DEFAULT_MIC_LABEL)
                                .changed()
                            {
                                changed = true;
                            }
                            for mic in view.mics {
                                if mic.is_empty() {
                                    continue;
                                }
                                if ui.selectable_value(&mut selected, mic.clone(), mic).changed() {
                                    changed = true;
                                }
                            }
                        },
                    );
                    if widgets::secondary_btn(ui, p, "Refresh", true)
                        .on_hover_text("Re-scan connected Windows audio input devices")
                        .clicked()
                    {
                        actions.push(UiAction::RefreshMics);
                    }
                });
                if changed {
                    actions.push(UiAction::SetMicrophone(selected));
                }
            },
        );
        if view.mics.is_empty() {
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    RichText::new(crate::permissions::no_mics(
                        state.permissions.as_ref(),
                        "No microphone detected. Plug in a mic or check Windows sound settings, then choose Refresh.",
                    ))
                    .size(12.0)
                    .color(Palette::ensure_text_aa(p.amber, p.surface, p.fg)),
                )
                .wrap(),
            );
        }
        let mic_rect = egui::Rect::from_min_max(mic_top, pos2(ui.max_rect().right(), ui.cursor().top()));
        maybe_highlight_search_target(ui, p, state, "general.microphone", mic_rect);

        if !view.settings.dictation_only {
            ui.add_space(8.0);
            widgets::hline_soft(ui, p);
            ui.add_space(8.0);

            setting_row(
                ui,
                p,
                "After dictation",
                Some("Where completed text is delivered."),
                |ui| {
                    let mut dest = view.settings.destination;
                    let opts = [
                        (Destination::LastApp, Destination::LastApp.label()),
                        (Destination::Workspace, Destination::Workspace.label()),
                    ];
                    let _sel_lbl = dest.label();
                    if widgets::styled_combo(
                        ui,
                        "settings_destination",
                        &mut dest,
                        _sel_lbl,
                        220.0,
                        &opts,
                    ) {
                        actions.push(UiAction::SetDestination(dest));
                    }
                },
            );
        }
    });
}

fn render_general_behavior_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    widgets::frame_titled(ui, p, "Behavior", None, false, |ui| {
        setting_row(
            ui,
            p,
            "App mode",
            Some("Dictation Only streamlines Draftr to voice-to-text, Dictionary, and Settings. Full Workspace unlocks Prompt Lab, Meetings, Scratchpad, and Tasks."),
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                    for (dict_only, lbl) in [
                        (true, "Dictation Only"),
                        (false, "Full Workspace"),
                    ] {
                        let active = view.settings.dictation_only == dict_only;
                        if pill_toggle_btn(ui, p, lbl, active).clicked() && !active {
                            actions.push(UiAction::SetDictationOnly(dict_only));
                        }
                    }
                });
            },
        );
        ui.add_space(6.0);
        widgets::hline_soft(ui, p);
        ui.add_space(6.0);

        let mut start_minimized = view.settings.start_minimized_to_tray;
        if setting_toggle_row(
            ui,
            p,
            "Start minimized to tray",
            Some("Launch quietly in the system tray until you press your dictation hotkey or click the tray icon."),
            &mut start_minimized,
        ) {
            actions.push(UiAction::SetStartMinimizedToTray(start_minimized));
        }
        ui.add_space(6.0);
        widgets::hline_soft(ui, p);
        ui.add_space(6.0);

        let mut live_preview = view.settings.live_preview;
        let mut floating_card = view.settings.floating_card;
        let mut sounds = view.settings.sounds;
        let mut restore_clipboard = view.settings.restore_clipboard;
        let mut quiet_mode = view.settings.quiet_mode;
        let mut auto_pause_media = view.settings.auto_pause_media;
        let mut auto_resume_media = view.settings.auto_resume_media;

        if setting_toggle_row(
            ui,
            p,
            "Live preview",
            Some(models::no_live_words_note(&view.model_status.active_speech_id).unwrap_or("Show partial words in the Dictate workspace while speaking.")),
            &mut live_preview,
        ) {
            actions.push(UiAction::SetLivePreview(live_preview));
        }
        ui.add_space(6.0);
        widgets::hline_soft(ui, p);
        ui.add_space(6.0);

        let floating_row = ui.scope(|ui| {
            if setting_toggle_row(
                ui,
                p,
                "Floating card",
                Some("Show the Lantern while recording. Drag the six dots to move it."),
                &mut floating_card,
            ) {
                actions.push(UiAction::SetFloatingCard(floating_card));
            }
        });
        view.tour_registry.track("settings.floating_card", &floating_row.response);
        ui.add_space(6.0);
        widgets::hline_soft(ui, p);
        ui.add_space(6.0);

        let dodge_row = ui.scope(|ui| {
            let mut dodge = view.settings.lantern_dodge;
            if setting_toggle_row(
                ui,
                p,
                "Classic dodge",
                Some("Let the Lantern move aside and return. Turn off for drag only."),
                &mut dodge,
            ) {
                actions.push(UiAction::SetLanternDodge(dodge));
            }
        });
        view.tour_registry.track("settings.lantern_dodge", &dodge_row.response);
        ui.add_space(6.0);
        widgets::hline_soft(ui, p);
        ui.add_space(6.0);

        if setting_toggle_row(
            ui,
            p,
            "Sound cues",
            Some("Play subtle chimes when recording starts and stops."),
            &mut sounds,
        ) {
            actions.push(UiAction::SetSounds(sounds));
        }
        ui.add_space(6.0);

        Frame::default()
            .inner_margin(Margin {
                left: 16,
                right: 0,
                top: 0,
                bottom: 0,
            })
            .show(ui, |ui| {
                let (choices, sound_now) = sound_choices(view.settings);
                ui.add_enabled_ui(sounds, |ui| {
                    setting_row(
                        ui,
                        p,
                        "Sound pack",
                        Some(if sound_now == "look" {
                            "Recorded glass, wood and clay: for your microphone and your paste."
                        } else {
                            "Chime profile (default, soft, crisp, or minimal)."
                        }),
                        |ui| {
                            let mut selected_pack = sound_now;
                            let sel_lbl = choices
                                .iter()
                                .find_map(|&(id, lbl)| (id == selected_pack).then_some(lbl))
                                .unwrap_or("Default");
                            if widgets::styled_combo(
                                ui,
                                "settings_sound_pack",
                                &mut selected_pack,
                                sel_lbl,
                                145.0,
                                &choices,
                            ) {
                                actions.push(pick_sounds(selected_pack));
                            }
                        },
                    );
                });
            });
        ui.add_space(6.0);
        widgets::hline_soft(ui, p);
        ui.add_space(6.0);

        if setting_toggle_row(
            ui,
            p,
            "Restore clipboard",
            Some("Put your previous clipboard contents back after pasting."),
            &mut restore_clipboard,
        ) {
            actions.push(UiAction::SetRestoreClipboard(restore_clipboard));
        }
        ui.add_space(6.0);
        widgets::hline_soft(ui, p);
        ui.add_space(6.0);

        if setting_toggle_row(
            ui,
            p,
            "Quiet / whisper mode",
            Some("Boosts soft speech and lowers the silence threshold."),
            &mut quiet_mode,
        ) {
            actions.push(UiAction::SetQuietMode(quiet_mode));
        }
        ui.add_space(6.0);
        widgets::hline_soft(ui, p);
        ui.add_space(6.0);

        if setting_toggle_row(
            ui,
            p,
            "Pause playing media while dictating",
            Some("Pauses active background audio or video during push-to-talk."),
            &mut auto_pause_media,
        ) {
            actions.push(UiAction::SetAutoPauseMedia(auto_pause_media));
        }
        ui.add_space(6.0);

        Frame::default()
            .inner_margin(Margin {
                left: 16,
                right: 0,
                top: 0,
                bottom: 0,
            })
            .show(ui, |ui| {
                ui.add_enabled_ui(auto_pause_media, |ui| {
                    if setting_toggle_row(
                        ui,
                        p,
                        "Auto-resume when recording stops",
                        Some("Resumes media paused by Draftr once recording ends."),
                        &mut auto_resume_media,
                    ) {
                        actions.push(UiAction::SetAutoResumeMedia(auto_resume_media));
                    }
                });
            });

        ui.add_space(6.0);
        widgets::hline_soft(ui, p);
        ui.add_space(6.0);

        let mut stacked_messages = view.settings.stacked_messages;
        if setting_toggle_row(
            ui,
            p,
            "Stacked Messages (rapid dictation queue)",
            Some("Start a new dictation immediately while the previous clip finishes transcribing and pastes in order."),
            &mut stacked_messages,
        ) {
            actions.push(UiAction::SetStackedMessages(stacked_messages));
        }
        if view.stacked_in_flight > 0 {
            ui.add_space(4.0);
            widgets::badge(
                ui,
                p,
                &format!("{} queued in flight", view.stacked_in_flight),
                Some(p.accent),
            );
        }

        ui.add_space(6.0);
        widgets::hline_soft(ui, p);
        ui.add_space(6.0);

        let mut auto_learn = view.settings.auto_learn_edits;
        let auto_sc = ui.scope(|ui| {
            if setting_toggle_row(
                ui,
                p,
                "Auto-learn dictionary edits",
                Some("Read-only post-paste check proposes recurring word corrections for your Dictionary (skips password fields)."),
                &mut auto_learn,
            ) {
                actions.push(UiAction::SetAutoLearnEdits(auto_learn));
            }
        });
        maybe_highlight_search_target(ui, p, state, "integrations.autolearn", auto_sc.response.rect);
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LiveModelDropdownState<'a> {
    selected_preset: Option<&'a str>,
    display_label: &'static str,
    show_custom_input: bool,
}

fn resolve_live_model_dropdown(saved: &str, custom_open: bool) -> LiveModelDropdownState<'static> {
    let trimmed = saved.trim();
    if !custom_open {
        if trimmed.is_empty() {
            return LiveModelDropdownState {
                selected_preset: Some(crate::gemini_live::DEFAULT_GEMINI_LIVE_MODEL),
                display_label: crate::gemini_live::DEFAULT_GEMINI_LIVE_MODEL,
                show_custom_input: false,
            };
        }
        if let Some(&(id, label)) = crate::gemini_live::GEMINI_LIVE_MODEL_PRESETS
            .iter()
            .find(|&&(id, _)| id == trimmed)
        {
            return LiveModelDropdownState {
                selected_preset: Some(id),
                display_label: label,
                show_custom_input: false,
            };
        }
    }
    LiveModelDropdownState {
        selected_preset: None,
        display_label: "Custom…",
        show_custom_input: true,
    }
}

struct LiveVoiceOption {
    id: String,
    label: String,
    subtitle: Option<String>,
    display_text: String,
}

fn render_general_screen_assistant_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    widgets::frame_titled(ui, p, "Screen Assistant", None, false, |ui| {
        let err_color = Palette::ensure_text_aa(p.rec, p.card_composite_bg(), p.fg);
        setting_row(
            ui,
            p,
            "Screen Assistant hotkey",
            Some("Captures once on press (never watches in the background), answers out loud, and leaves your clipboard alone."),
            |ui| {
                if let Some(next_hk) = render_secondary_hotkey_combo(
                    ui,
                    "settings_assistant_hotkey",
                    view.settings.assistant_hotkey,
                    |hk| {
                        secondary_hotkey_conflict_label(
                            hk,
                            view.settings,
                            crate::settings_bridge::HotkeySlot::ScreenAssistant,
                        )
                    },
                ) {
                    actions.push(UiAction::SetAssistantHotkey(next_hk));
                }
            },
        );

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        setting_row(
            ui,
            p,
            "Capture scope",
            Some("What to inspect when you press the Screen Assistant hotkey."),
            |ui| {
                let mut full = view.settings.assistant_capture_full_screen;
                let opts = [(false, "Active window"), (true, "Full monitor")];
                let lbl = if full { "Full monitor" } else { "Active window" };
                if widgets::styled_combo(ui, "settings_assistant_scope", &mut full, lbl, 175.0, &opts) {
                    actions.push(UiAction::SetAssistantCaptureFullScreen(full));
                }
            },
        );

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        let is_live = view.settings.assistant_provider == PromptProvider::Gemini
            && view.settings.assistant_live_mode;
        let engine_opts: [((PromptProvider, bool), &str); 5] = [
            ((PromptProvider::Gemini, true), "Gemini Live (Instant voice)"),
            ((PromptProvider::Gemini, false), "Gemini (Streaming + TTS)"),
            ((PromptProvider::Anthropic, false), "Claude (Streaming + TTS)"),
            ((PromptProvider::OpenAi, false), "OpenAI (Streaming + TTS)"),
            ((PromptProvider::Local, false), "Local model (Ollama vision)"),
        ];
        let mut selected_engine = (view.settings.assistant_provider, is_live);
        let engine_lbl = engine_opts
            .iter()
            .find_map(|&(key, label)| (key == selected_engine).then_some(label))
            .unwrap_or("Local model (Ollama vision)");
        let capture_notice = if view.settings.assistant_provider == PromptProvider::Local {
            "Requires an Ollama vision model. Voice output has separate settings."
        } else {
            super::assistant_capture_disclosure(is_live)
        };
        let engine_row = ui.scope(|ui| {
            setting_status_row(
                ui,
                p,
                "Assistant engine",
                capture_notice,
                Some("Choose Gemini Live for instant spoken replies with live transcript (press Esc to stop), or streaming text + TTS."),
                |ui| {
                    if widgets::styled_combo(
                        ui,
                        "settings_assistant_engine",
                        &mut selected_engine,
                        engine_lbl,
                        245.0,
                        &engine_opts,
                    ) {
                        actions.push(UiAction::SetAssistantEngine {
                            provider: selected_engine.0,
                            live_mode: selected_engine.1,
                        });
                    }
                },
            );
        });
        view.tour_registry.track("settings.assistant_engine", &engine_row.response);

        if view.settings.assistant_provider == PromptProvider::Local {
            ui.add_space(6.0);
            render_provider_local_model_row(
                ui,
                p,
                "settings_assistant_local_model",
                "Local vision model (e.g. gemma3:4b)",
                "Use default Ollama model",
                &view.settings.assistant_local_model,
                view.models,
                |m| actions.push(UiAction::SetAssistantLocalModel(m)),
            );
        } else {
            if let Some((warn, is_missing_key)) = crate::ui::provider_warning(
                view.settings.assistant_provider,
                view.settings.cloud_enabled,
                view.api_keys_present,
            ) {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                    widgets::badge(
                        ui,
                        p,
                        warn,
                        Some(if is_missing_key { p.rec } else { p.amber }),
                    );
                    if is_missing_key
                        && !view.settings.dictation_only
                        && widgets::ghost_btn(ui, p, "Set API keys", true).clicked()
                    {
                        actions.push(UiAction::OpenApiKeysSettings);
                    }
                });
            } else if is_live {
                ui.add_space(4.0);
                widgets::badge(
                    ui,
                    p,
                    "Native voice · 15 s warm follow-up",
                    Some(p.green),
                );
            }

            if is_live {
                ui.add_space(6.0);
                let saved_voice = view.settings.assistant_live_voice.trim();
                let mut catalog: Vec<LiveVoiceOption> = crate::gemini_live::GEMINI_LIVE_VOICES
                    .iter()
                    .map(|&(id, label)| {
                        let sub = label
                            .split_once('(')
                            .and_then(|(_, rest)| rest.strip_suffix(')'))
                            .map(str::to_owned);
                        LiveVoiceOption {
                            id: id.to_owned(),
                            label: id.to_owned(),
                            subtitle: sub,
                            display_text: label.to_owned(),
                        }
                    })
                    .collect();
                for v in &state.gemini_live_voices {
                    let already = catalog.iter().any(|item| {
                        if crate::gemini_live::is_opaque_voice_id(&v.id) {
                            item.id == v.id
                        } else {
                            item.id.eq_ignore_ascii_case(&v.id)
                        }
                    });
                    if already {
                        continue;
                    }
                    let display_text = if v.display_name != v.id {
                        format!("{} ({})", v.display_name, v.id)
                    } else if let Some(sub) = v.subtitle.as_deref() {
                        format!("{} ({sub})", v.display_name)
                    } else {
                        v.id.clone()
                    };
                    catalog.push(LiveVoiceOption {
                        id: v.id.clone(),
                        label: v.display_name.clone(),
                        subtitle: v.subtitle.clone().or_else(|| Some("online".to_owned())),
                        display_text,
                    });
                }
                if crate::gemini_live::is_valid_voice_id_syntax(saved_voice)
                    && !catalog.iter().any(|item| {
                        if crate::gemini_live::is_opaque_voice_id(saved_voice) {
                            item.id == saved_voice
                        } else {
                            item.id.eq_ignore_ascii_case(saved_voice)
                        }
                    })
                {
                    catalog.push(LiveVoiceOption {
                        id: saved_voice.to_owned(),
                        label: saved_voice.to_owned(),
                        subtitle: Some("custom".to_owned()),
                        display_text: format!("{saved_voice} (custom)"),
                    });
                }

                setting_row(
                    ui,
                    p,
                    "Live voice",
                    Some("Built-in studio voices or fetched/custom Google voice IDs for Screen Assistant replies."),
                    |ui| {
                        let selected_voice = crate::gemini_live::effective_live_voice(
                            &view.settings.assistant_live_voice,
                        );
                        let preview_enabled =
                            view.settings.cloud_enabled && view.api_keys_present.2;
                        let disabled_reason = if !view.settings.cloud_enabled {
                            Some("Turn on Paid cloud AI to preview Gemini Live voices.")
                        } else if !view.api_keys_present.2 {
                            Some("Set GEMINI_API_KEY to preview Gemini Live voices.")
                        } else {
                            None
                        };
                        let items: Vec<widgets::VoicePickerItem<'_>> = catalog
                            .iter()
                            .map(|opt| widgets::VoicePickerItem {
                                id: &opt.id,
                                label: &opt.label,
                                subtitle: opt.subtitle.as_deref(),
                                preview_key: format!("live:{}", opt.id),
                                preview_enabled,
                                preview_disabled_reason: disabled_reason,
                            })
                            .collect();
                        let selected_idx = catalog
                            .iter()
                            .position(|it| {
                                if crate::gemini_live::is_opaque_voice_id(selected_voice) {
                                    it.id == selected_voice
                                } else {
                                    it.id.eq_ignore_ascii_case(selected_voice)
                                }
                            })
                            .unwrap_or(0);
                        let voice_lbl = catalog
                            .get(selected_idx)
                            .map(|opt| opt.display_text.as_str())
                            .unwrap_or("Aoede (Breezy)");
                        match widgets::voice_picker_combo(
                            ui,
                            p,
                            "settings_assistant_live_voice",
                            selected_idx,
                            voice_lbl,
                            195.0,
                            &items,
                            state.voice_preview_active.as_deref(),
                            state.voice_preview_loading,
                            Some(&mut state.gemini_live_voice_filter),
                        ) {
                            Some(widgets::VoicePickerEvent::Selected(idx)) => {
                                if let Some(it) = items.get(idx) {
                                    actions.push(UiAction::SetAssistantLiveVoice(
                                        it.id.to_owned(),
                                    ));
                                }
                            }
                            Some(widgets::VoicePickerEvent::Preview(idx)) => {
                                if let Some(it) = items.get(idx) {
                                    actions.push(UiAction::PreviewGeminiLiveVoice(
                                        it.id.to_owned(),
                                    ));
                                }
                            }
                            Some(widgets::VoicePickerEvent::StopPreview) => {
                                actions.push(UiAction::StopVoicePreview);
                            }
                            None => {}
                        }
                    },
                );
                if let Some(err) = state.voice_preview_error.as_deref() {
                    ui.add_space(4.0);
                    ui.label(RichText::new(err).size(12.0).color(err_color));
                }

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                    let fetch_lbl = if state.gemini_live_voices_loading {
                        "Loading voices…"
                    } else {
                        "Fetch online voices"
                    };
                    if widgets::secondary_btn(ui, p, fetch_lbl, !state.gemini_live_voices_loading)
                        .clicked()
                    {
                        actions.push(UiAction::RefreshGeminiLiveVoices);
                    }
                    let custom_lbl = if state.gemini_live_custom_voice_open {
                        "Hide custom ID"
                    } else {
                        "Custom ID…"
                    };
                    if widgets::secondary_btn(ui, p, custom_lbl, true).clicked() {
                        state.gemini_live_custom_voice_open =
                            !state.gemini_live_custom_voice_open;
                        if !state.gemini_live_custom_voice_open {
                            state.gemini_live_custom_voice_error = None;
                        } else if state.gemini_live_custom_voice_input.is_empty()
                            && !saved_voice.is_empty()
                        {
                            state.gemini_live_custom_voice_input = saved_voice.to_owned();
                        }
                    }
                    if state.gemini_live_voices_loaded && !state.gemini_live_voices.is_empty() {
                        widgets::badge(
                            ui,
                            p,
                            &format!("{} online voices", state.gemini_live_voices.len()),
                            Some(p.accent),
                        );
                    }
                    let is_saved_builtin = saved_voice.is_empty()
                        || !crate::gemini_live::is_valid_voice_id_syntax(saved_voice)
                        || crate::gemini_live::GEMINI_LIVE_VOICES
                            .iter()
                            .any(|(id, _)| id.eq_ignore_ascii_case(saved_voice));
                    if !is_saved_builtin {
                        let verified_online = state.gemini_live_voice_verification.as_ref().is_some_and(
                            |(id, status)| {
                                id == saved_voice
                                    && *status
                                        == crate::gemini_live::LiveVoiceVerification::VerifiedOnline
                            },
                        );
                        if verified_online {
                            widgets::badge(ui, p, "Verified online", Some(p.green));
                        } else {
                            widgets::badge(ui, p, "Custom · unverified", Some(p.amber));
                        }
                    }
                });
                if let Some(err) = state.gemini_live_voices_error.as_deref() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("{err} Using built-in voices."))
                            .size(11.5)
                            .color(p.amber),
                    );
                }

                if state.gemini_live_custom_voice_open
                    || state.gemini_live_custom_voice_error.is_some()
                {
                    ui.add_space(6.0);
                    setting_row(
                        ui,
                        p,
                        "Custom voice ID",
                        Some("Enter a Google voice_... ID or studio voice name."),
                        |ui| {
                            let voice_edit_id = egui::Id::new("settings_assistant_live_custom_voice");
                            let avail_w = ui.available_width();
                            let apply_w = 64.0_f32;
                            let gap = 6.0_f32;
                            let input_w = (avail_w - apply_w - gap).clamp(80.0, 175.0);
                            let mut submitted = false;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                let resp = ui.add(
                                    TextEdit::singleline(&mut state.gemini_live_custom_voice_input)
                                        .id(voice_edit_id)
                                        .margin(Margin::symmetric(10, 7))
                                        .hint_text("e.g. voice_abc123")
                                        .desired_width(input_w),
                                );
                                if resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                {
                                    submitted = true;
                                }
                                if widgets::secondary_btn(ui, p, "Apply", true).clicked() {
                                    submitted = true;
                                }
                            });
                            if submitted {
                                actions.push(UiAction::SetAssistantLiveVoice(
                                    state.gemini_live_custom_voice_input.clone(),
                                ));
                            }
                        },
                    );
                    if let Some(err) = state.gemini_live_custom_voice_error.as_deref() {
                        ui.add_space(4.0);
                        ui.label(RichText::new(err).size(12.0).color(err_color));
                    }
                }

                ui.add_space(6.0);
                let live_id = egui::Id::new("settings_assistant_live_model");
                let was_focused_id = live_id.with("was_focused");
                let live_focused = ui.ctx().memory(|m| m.has_focus(live_id));
                let live_had_focus = ui
                    .ctx()
                    .data(|d| d.get_temp::<bool>(was_focused_id))
                    .unwrap_or(false);
                let dropdown = resolve_live_model_dropdown(
                    &view.settings.assistant_live_model,
                    state.assistant_live_model_custom_open || live_focused || live_had_focus,
                );
                const LIVE_CUSTOM_SENTINEL: &str = "__custom__";
                setting_row(
                    ui,
                    p,
                    "Live model",
                    Some("Gemini model used for Screen Assistant live voice calls."),
                    |ui| {
                        let mut selected = dropdown
                            .selected_preset
                            .unwrap_or(LIVE_CUSTOM_SENTINEL)
                            .to_owned();
                        let mut picked: Option<String> = None;
                        widgets::bounded_combo(
                            ui,
                            "settings_assistant_live_model_combo",
                            dropdown.display_label,
                            Some(dropdown.display_label),
                            210.0,
                            |ui| {
                                for &(model_id, preset_lbl) in
                                    &crate::gemini_live::GEMINI_LIVE_MODEL_PRESETS
                                {
                                    if ui
                                        .selectable_value(
                                            &mut selected,
                                            model_id.to_owned(),
                                            preset_lbl,
                                        )
                                        .changed()
                                    {
                                        picked = Some(model_id.to_owned());
                                    }
                                }
                                if ui
                                    .selectable_value(
                                        &mut selected,
                                        LIVE_CUSTOM_SENTINEL.to_owned(),
                                        "Custom…",
                                    )
                                    .changed()
                                {
                                    picked = Some(LIVE_CUSTOM_SENTINEL.to_owned());
                                }
                            },
                        );
                        if let Some(val) = picked {
                            if val == LIVE_CUSTOM_SENTINEL {
                                state.assistant_live_model_custom_open = true;
                                if state.assistant_live_model_error.is_none() {
                                    state.assistant_live_model_input =
                                        view.settings.assistant_live_model.clone();
                                }
                            } else {
                                state.assistant_live_model_custom_open = false;
                                state.assistant_live_model_input = val.clone();
                                actions.push(UiAction::SetAssistantLiveModel(val));
                                actions.push(UiAction::FlushAssistantLiveModel);
                            }
                        }
                    },
                );

                if dropdown.show_custom_input {
                    ui.add_space(6.0);
                    setting_row(
                        ui,
                        p,
                        "Custom live model",
                        Some("Enter an exact Gemini Live model ID (blank uses gemini-4-live)."),
                        |ui| {
                            if !live_focused
                                && !live_had_focus
                                && state.assistant_live_model_error.is_none()
                                && state.assistant_live_model_input
                                    != view.settings.assistant_live_model
                            {
                                state.assistant_live_model_input =
                                    view.settings.assistant_live_model.clone();
                            }
                            let input_w = 190.0_f32.min(ui.available_width().max(100.0));
                            let resp = ui.add(
                                TextEdit::singleline(&mut state.assistant_live_model_input)
                                    .id(live_id)
                                    .margin(Margin::symmetric(10, 7))
                                    .hint_text(crate::gemini_live::DEFAULT_GEMINI_LIVE_MODEL)
                                    .desired_width(input_w),
                            );
                            if resp.has_focus() || resp.changed() {
                                state.assistant_live_model_custom_open = true;
                            }
                            if resp.changed() {
                                actions.push(UiAction::SetAssistantLiveModel(
                                    state.assistant_live_model_input.clone(),
                                ));
                            }
                            if resp.lost_focus() {
                                actions.push(UiAction::FlushAssistantLiveModel);
                            }
                            let still_focused = resp.has_focus();
                            ui.ctx()
                                .data_mut(|d| d.insert_temp(was_focused_id, still_focused));
                        },
                    );
                }
                if let Some(err) = state.assistant_live_model_error.as_deref() {
                    ui.add_space(4.0);
                    ui.label(RichText::new(err).size(12.0).color(err_color));
                }
            }
        }

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        let delay_row = ui.scope(|ui| {
            setting_status_row(
                ui,
                p,
                "Close floating bar after",
                "The answer stays in Draftr until you dismiss it.",
                Some("The Lantern closes after speech ends. Text-only replies start the timer immediately."),
                |ui| {
                    let mut seconds = view.settings.assistant_lantern_seconds.clamp(1, 5);
                    let options = [(1, "1 second"), (2, "2 seconds"), (3, "3 seconds"),
                        (4, "4 seconds"), (5, "5 seconds")];
                    let label = options[usize::from(seconds - 1)].1;
                    if widgets::styled_combo(ui, "assistant_lantern_seconds", &mut seconds, label, 140.0, &options) {
                        actions.push(UiAction::SetAssistantLanternSeconds(seconds));
                    }
                },
            );
        });
        view.tour_registry.track("settings.reply_delay", &delay_row.response);
        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        if is_live {
            let mut backend = if view.settings.assistant_use_zonos {
                AssistantTtsBackend::Zonos
            } else if view.settings.assistant_use_elevenlabs {
                AssistantTtsBackend::ElevenLabs
            } else {
                AssistantTtsBackend::Windows
            };
            let opts = [
                (AssistantTtsBackend::Windows, "Windows voice (free)"),
                (AssistantTtsBackend::Zonos, "Zonos (local · on-demand)"),
                (AssistantTtsBackend::ElevenLabs, "ElevenLabs (API)"),
            ];
            let lbl = match backend {
                AssistantTtsBackend::Windows => "Windows voice (free)",
                AssistantTtsBackend::Zonos => "Zonos (local · on-demand)",
                AssistantTtsBackend::ElevenLabs => "ElevenLabs (API)",
            };
            setting_row(
                ui,
                p,
                "Fallback spoken voice",
                Some("Used if Gemini Live falls back to text replies. Switch to Windows voice (free) to avoid ElevenLabs voice charges."),
                |ui| {
                    if widgets::styled_combo(
                        ui,
                        "settings_assistant_live_fallback_tts",
                        &mut backend,
                        lbl,
                        175.0,
                        &opts,
                    ) {
                        actions.push(UiAction::SetAssistantTtsBackend(backend));
                    }
                },
            );
            if view.settings.assistant_speak_reply
                && view.settings.assistant_use_elevenlabs
                && !view.settings.assistant_use_zonos
            {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                    widgets::badge(ui, p, "ElevenLabs fallback active", Some(p.amber));
                    if widgets::secondary_btn(ui, p, "Use Windows voice", true).clicked() {
                        actions.push(UiAction::SetAssistantTtsBackend(
                            AssistantTtsBackend::Windows,
                        ));
                    }
                });
                ui.add_space(2.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "If Live fails, ElevenLabs may receive the reply and charge for voice.",
                        )
                        .size(11.5)
                        .color(p.muted),
                    )
                    .wrap(),
                );
            }
        } else {
            let mut speak = view.settings.assistant_speak_reply;
            if setting_toggle_row(
                ui,
                p,
                "Read answers aloud",
                Some("Speaks the reply out loud right after answering (press Esc to stop)."),
                &mut speak,
            ) {
                actions.push(UiAction::SetAssistantSpeakReply(speak));
            }

            if speak {
                ui.add_space(8.0);
                setting_row(
                    ui,
                    p,
                    "Spoken voice",
                    Some("Built-in Windows voice is free and instant; Zonos runs locally on demand; ElevenLabs uses your API key."),
                    |ui| {
                        let mut backend = if view.settings.assistant_use_zonos {
                            AssistantTtsBackend::Zonos
                        } else if view.settings.assistant_use_elevenlabs {
                            AssistantTtsBackend::ElevenLabs
                        } else {
                            AssistantTtsBackend::Windows
                        };
                        let opts = [
                            (AssistantTtsBackend::Windows, "Windows voice (free)"),
                            (AssistantTtsBackend::Zonos, "Zonos (local · on-demand)"),
                            (AssistantTtsBackend::ElevenLabs, "ElevenLabs (API)"),
                        ];
                        let lbl = match backend {
                            AssistantTtsBackend::Windows => "Windows voice (free)",
                            AssistantTtsBackend::Zonos => "Zonos (local · on-demand)",
                            AssistantTtsBackend::ElevenLabs => "ElevenLabs (API)",
                        };
                        if widgets::styled_combo(
                            ui,
                            "settings_assistant_tts",
                            &mut backend,
                            lbl,
                            175.0,
                            &opts,
                        ) {
                            actions.push(UiAction::SetAssistantTtsBackend(backend));
                        }
                    },
                );
                if view.settings.assistant_use_zonos {
                    ui.add_space(4.0);
                    let custom_url = view.settings.assistant_zonos_url.trim();
                    let is_managed = custom_url.is_empty();
                    let zst = &state.zonos_supervisor_status;
                    let zonos_preview_active =
                        state.voice_preview_active.as_deref() == Some("zonos:stock");

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.spacing_mut().item_spacing.y = 4.0;
                        if is_managed {
                            if zst.running {
                                if zst.cpu_fallback {
                                    widgets::badge(ui, p, "Active (CPU fallback)", Some(p.amber));
                                } else {
                                    widgets::badge(
                                        ui,
                                        p,
                                        "Active (GPU · ~1.6 GB VRAM)",
                                        Some(p.green),
                                    );
                                }
                                if widgets::secondary_btn(ui, p, "Unload now", true).clicked() {
                                    actions.push(UiAction::UnloadZonosNow);
                                }
                            } else if zst.runtime_installed && zst.models_installed {
                                widgets::badge(
                                    ui,
                                    p,
                                    "Ready · on-demand (0 MB VRAM)",
                                    Some(p.accent),
                                );
                            } else {
                                widgets::badge(
                                    ui,
                                    p,
                                    "Local Zonos files not found",
                                    Some(p.amber),
                                );
                                if widgets::secondary_btn(ui, p, "Refresh", true).clicked() {
                                    actions.push(UiAction::RefreshZonosStatus);
                                }
                            }

                            let can_preview =
                                zst.running || (zst.runtime_installed && zst.models_installed);
                            if zonos_preview_active {
                                let lbl = if state.voice_preview_loading {
                                    "Starting…"
                                } else {
                                    "Stop"
                                };
                                if widgets::secondary_btn(ui, p, lbl, true).clicked() {
                                    actions.push(UiAction::StopVoicePreview);
                                }
                            } else if widgets::secondary_btn(ui, p, "Preview", can_preview).clicked()
                            {
                                actions.push(UiAction::PreviewZonosVoice);
                            }
                        } else {
                            if state.zonos_checking {
                                widgets::badge(ui, p, "Checking Zonos…", None);
                            } else if let Some(st) = state.zonos_status.as_ref() {
                                if st.reachable {
                                    widgets::badge(ui, p, &st.detail, Some(p.green));
                                } else {
                                    widgets::badge(
                                        ui,
                                        p,
                                        "Unavailable — text kept",
                                        Some(p.amber),
                                    );
                                }
                            } else {
                                widgets::badge(ui, p, "Custom server not checked", None);
                            }
                            let check_lbl = if state.zonos_checking {
                                "Checking…"
                            } else {
                                "Check"
                            };
                            if widgets::secondary_btn(ui, p, check_lbl, !state.zonos_checking)
                                .clicked()
                            {
                                actions.push(UiAction::RefreshZonosStatus);
                            }
                            if zonos_preview_active {
                                let lbl = if state.voice_preview_loading {
                                    "Loading…"
                                } else {
                                    "Stop"
                                };
                                if widgets::secondary_btn(ui, p, lbl, true).clicked() {
                                    actions.push(UiAction::StopVoicePreview);
                                }
                            } else if widgets::secondary_btn(ui, p, "Preview", true).clicked() {
                                actions.push(UiAction::PreviewZonosVoice);
                            }
                        }
                    });

                    ui.add_space(6.0);
                    let voice_choices: Vec<(String, String)> = if !is_managed {
                        if let Some(st) = state.zonos_status.as_ref().filter(|s| !s.speakers.is_empty()) {
                            st.speakers
                                .iter()
                                .map(|sp| {
                                    (
                                        sp.id.clone(),
                                        crate::zonos::format_zonos_voice_label(&sp.label),
                                    )
                                })
                                .collect()
                        } else {
                            state
                                .zonos_local_voices
                                .iter()
                                .map(|v| (v.key.clone(), v.label.clone()))
                                .collect()
                        }
                    } else {
                        state
                            .zonos_local_voices
                            .iter()
                            .map(|v| (v.key.clone(), v.label.clone()))
                            .collect()
                    };
                    let selected_voice_key = view.settings.assistant_zonos_voice.trim();
                    let found_voice_lbl = voice_choices
                        .iter()
                        .find(|(k, _)| k == selected_voice_key)
                        .map(|(_, lbl)| lbl.clone());
                    let voice_missing = !selected_voice_key.is_empty()
                        && found_voice_lbl.is_none()
                        && (!voice_choices.is_empty() || (is_managed && zst.models_installed));
                    let missing_voice_name =
                        crate::zonos::format_zonos_voice_label(selected_voice_key);
                    let selected_voice_lbl = if selected_voice_key.is_empty() {
                        "Default (American Female)".to_owned()
                    } else if let Some(lbl) = found_voice_lbl {
                        lbl
                    } else if voice_missing {
                        format!("{missing_voice_name} (missing — using default)")
                    } else {
                        missing_voice_name.clone()
                    };
                    setting_row(
                        ui,
                        p,
                        "Voice",
                        Some("Choose from local English stock voices in your Zonos voices folder."),
                        |ui| {
                            let mut next_voice: Option<String> = None;
                            let w = ui.available_width().clamp(110.0, 210.0);
                            widgets::bounded_combo(
                                ui,
                                "settings_zonos_voice",
                                &selected_voice_lbl,
                                Some(&selected_voice_lbl),
                                w,
                                |ui| {
                                    if ui
                                        .selectable_label(
                                            selected_voice_key.is_empty(),
                                            "Default (American Female)",
                                        )
                                        .clicked()
                                    {
                                        next_voice = Some(String::new());
                                    }
                                    for (key, label) in &voice_choices {
                                        if ui
                                            .selectable_label(
                                                selected_voice_key == key.as_str(),
                                                label,
                                            )
                                            .clicked()
                                        {
                                            next_voice = Some(key.clone());
                                        }
                                    }
                                },
                            );
                            if let Some(v) = next_voice {
                                actions.push(UiAction::SetAssistantZonosVoice(v));
                            }
                        },
                    );
                    if voice_missing {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!(
                                "Saved voice \"{missing_voice_name}\" was not found — replies will use the default voice."
                            ))
                            .size(11.5)
                            .color(p.amber),
                        );
                    }

                    ui.add_space(6.0);
                    setting_row(
                        ui,
                        p,
                        "Voice tone",
                        Some("Natural and Upbeat preserve the speaker's natural cadence; Calm softens energy."),
                        |ui| {
                            let labels = [
                                ZonosVoiceStyle::Natural.label(),
                                ZonosVoiceStyle::Upbeat.label(),
                                ZonosVoiceStyle::Calm.label(),
                            ];
                            let tooltips = [
                                ZonosVoiceStyle::Natural.tooltip(),
                                ZonosVoiceStyle::Upbeat.tooltip(),
                                ZonosVoiceStyle::Calm.tooltip(),
                            ];
                            let idx = ZonosVoiceStyle::ALL
                                .iter()
                                .position(|s| *s == view.settings.assistant_zonos_style)
                                .unwrap_or(0);
                            let seg = widgets::segmented(
                                ui,
                                p,
                                "settings_zonos_style",
                                &labels,
                                Some(&tooltips),
                                idx,
                                false,
                                true,
                            );
                            if let Some(clicked) = seg.clicked {
                                if let Some(style) = ZonosVoiceStyle::ALL.get(clicked).copied() {
                                    actions.push(UiAction::SetAssistantZonosStyle(style));
                                }
                            }
                        },
                    );

                    ui.add_space(6.0);
                    setting_row(
                        ui,
                        p,
                        "Speaking speed",
                        Some("Adjusts Zonos pacing from 0.75x (slower) to 1.40x (faster)."),
                        |ui| {
                            let applied_spd =
                                crate::storage::clamp_zonos_speed(view.settings.assistant_zonos_speed);
                            let mut spd = state.zonos_speed_draft.unwrap_or(applied_spd);
                            let previewing = state.zonos_speed_draft.is_some();
                            let can_reset =
                                (spd - 1.0).abs() > 1e-4 || (applied_spd - 1.0).abs() > 1e-4;
                            let pill = format!("{spd:.2}x");
                            compact_slider_scope(ui, p, |ui| {
                                if compact_reset_btn(ui, p, can_reset).clicked() {
                                    state.zonos_speed_draft = None;
                                    actions.push(UiAction::SetAssistantZonosSpeed(1.0));
                                }
                                let slider = Slider::new(&mut spd, 0.75..=1.40)
                                    .step_by(0.05)
                                    .show_value(false)
                                    .trailing_fill(true);
                                let resp = ui.add(slider);
                                if let Some(committed) = slider_commit_on_release(
                                    ui,
                                    &resp,
                                    spd,
                                    &mut state.zonos_speed_draft,
                                    applied_spd,
                                    |a, b| (a - b).abs() > 1e-4,
                                ) {
                                    actions.push(UiAction::SetAssistantZonosSpeed(committed));
                                }
                                compact_readout_pill(ui, p, &pill, previewing);
                            });
                        },
                    );

                    ui.add_space(4.0);
                    if is_managed {
                        if !zst.runtime_installed || !zst.models_installed {
                            ui.label(
                                RichText::new(
                                    "Local Zonos voice files aren't installed yet. Use Refresh after installing them, or point to a custom local server below.",
                                )
                                .size(11.5)
                                .color(p.muted),
                            );
                            ui.add_space(2.0);
                            if widgets::disclosure_btn(
                                ui,
                                p,
                                "Manual setup paths",
                                state.zonos_paths_open,
                                11.5,
                                false,
                                p.muted,
                            )
                            .clicked()
                            {
                                state.zonos_paths_open = !state.zonos_paths_open;
                            }
                            if state.zonos_paths_open {
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(
                                        "Runtime: %LOCALAPPDATA%\\Draftr\\runtimes\\zonos3\\zonos3-server.exe\nModels: %APPDATA%\\Draftr\\models\\zonos3",
                                    )
                                    .size(11.0)
                                    .color(p.muted),
                                );
                            }
                        } else {
                            let secs = zst.idle_unload_secs.max(30);
                            let idle_lbl = if secs.is_multiple_of(60) {
                                format!("{} min", secs / 60)
                            } else {
                                format!("{secs} s")
                            };
                            ui.label(
                                RichText::new(format!(
                                    "Uses {selected_voice_lbl} on demand and unloads after {idle_lbl} idle or when a fullscreen game starts."
                                ))
                                .size(11.5)
                                .color(p.muted),
                            );
                        }
                        if let Some(err) = zst
                            .last_error
                            .as_deref()
                            .filter(|err| state.voice_preview_error.as_deref() != Some(*err))
                        {
                            ui.add_space(4.0);
                            ui.label(RichText::new(err).size(12.0).color(err_color));
                        }
                    } else if let Some(st) = state.zonos_status.as_ref().filter(|s| !s.reachable) {
                        ui.label(
                            RichText::new(format!("{} — replies stay visible as text.", st.detail))
                                .size(11.5)
                                .color(p.muted),
                        );
                    }

                    ui.add_space(6.0);
                    setting_row(
                        ui,
                        p,
                        "Custom local server",
                        Some("Leave blank for built-in on-demand launch, or enter http://127.0.0.1:<port>."),
                        |ui| {
                            let zonos_url_id = egui::Id::new("settings_assistant_zonos_url");
                            let focused = ui.ctx().memory(|m| m.has_focus(zonos_url_id));
                            if !focused
                                && state.zonos_url_error.is_none()
                                && state.zonos_url_input != view.settings.assistant_zonos_url
                            {
                                state.zonos_url_input = view.settings.assistant_zonos_url.clone();
                            }
                            let url_w = ui.available_width().clamp(80.0, 195.0);
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut state.zonos_url_input)
                                    .id(zonos_url_id)
                                    .desired_width(url_w)
                                    .hint_text("Auto-managed")
                                    .font(egui::TextStyle::Body),
                            );
                            if resp.changed() {
                                state.zonos_url_error = None;
                            }
                            let enter_pressed =
                                resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                            if resp.lost_focus() || enter_pressed {
                                actions.push(UiAction::SetAssistantZonosUrl(
                                    state.zonos_url_input.clone(),
                                ));
                            }
                        },
                    );
                    if let Some(err) = state.zonos_url_error.as_deref() {
                        ui.add_space(4.0);
                        ui.label(RichText::new(err).size(12.0).color(err_color));
                    }
                } else if view.settings.assistant_use_elevenlabs {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if !view.settings.cloud_enabled {
                            widgets::badge(
                                ui,
                                p,
                                "Paid cloud AI is off (falls back to Windows voice)",
                                Some(p.amber),
                            );
                        } else if !view.elevenlabs_key_present {
                            widgets::badge(
                                ui,
                                p,
                                "Set ELEVENLABS_API_KEY (falls back to Windows voice)",
                                Some(p.amber),
                            );
                            if !view.settings.dictation_only
                                && widgets::ghost_btn(ui, p, "Set API keys", true).clicked()
                            {
                                actions.push(UiAction::OpenApiKeysSettings);
                            }
                        } else {
                            widgets::badge(ui, p, "ELEVENLABS_API_KEY ready", Some(p.green));
                            let refresh_lbl = if state.elevenlabs_voices_loading {
                                "Loading voices…"
                            } else {
                                "Refresh voices"
                            };
                            if widgets::secondary_btn(
                                ui,
                                p,
                                refresh_lbl,
                                !state.elevenlabs_voices_loading,
                            )
                            .clicked()
                            {
                                actions.push(UiAction::RefreshElevenLabsVoices);
                            }
                        }
                    });
                    if let Some(err) = state.elevenlabs_voices_error.as_deref() {
                        ui.add_space(4.0);
                        ui.label(RichText::new(err).size(12.0).color(err_color));
                    }

                    ui.add_space(8.0);
                    let mut catalog = if state.elevenlabs_voices.is_empty() {
                        crate::tts::default_elevenlabs_voices()
                    } else {
                        state.elevenlabs_voices.clone()
                    };
                    let effective_id = crate::tts::effective_elevenlabs_voice_id(
                        &view.settings.assistant_elevenlabs_voice,
                    )
                    .to_owned();
                    if !catalog.iter().any(|v| v.voice_id == effective_id) {
                        let fallback_name = if !view
                            .settings
                            .assistant_elevenlabs_voice_name
                            .trim()
                            .is_empty()
                        {
                            view.settings.assistant_elevenlabs_voice_name.clone()
                        } else {
                            effective_id.clone()
                        };
                        catalog.insert(
                            0,
                            crate::tts::ElevenLabsVoiceInfo {
                                voice_id: effective_id.clone(),
                                name: fallback_name,
                                descriptor: "saved voice".into(),
                                category: "custom".into(),
                                preview_url: None,
                            },
                        );
                    }
                    let items: Vec<widgets::VoicePickerItem<'_>> = catalog
                        .iter()
                        .map(|v| {
                            let row_enabled = view.settings.cloud_enabled
                                && (v.preview_url.is_some() || view.elevenlabs_key_present);
                            let row_disabled_reason = if !view.settings.cloud_enabled {
                                Some("Turn on Paid cloud AI to preview ElevenLabs voices.")
                            } else if !view.elevenlabs_key_present && v.preview_url.is_none() {
                                Some("Set ELEVENLABS_API_KEY to preview ElevenLabs voices.")
                            } else {
                                None
                            };
                            widgets::VoicePickerItem {
                                id: &v.voice_id,
                                label: &v.name,
                                subtitle: (!v.descriptor.is_empty()).then_some(v.descriptor.as_str()),
                                preview_key: format!("11:{}", v.voice_id),
                                preview_enabled: row_enabled,
                                preview_disabled_reason: row_disabled_reason,
                            }
                        })
                        .collect();
                    let selected_idx = catalog
                        .iter()
                        .position(|v| v.voice_id == effective_id)
                        .unwrap_or(0);
                    let selected_voice = &catalog[selected_idx];
                    let selected_lbl = if selected_voice.descriptor.is_empty() {
                        selected_voice.name.clone()
                    } else {
                        format!("{} ({})", selected_voice.name, selected_voice.descriptor)
                    };
                    setting_row(
                        ui,
                        p,
                        "ElevenLabs voice",
                        Some("Pick which ElevenLabs voice reads answers aloud and audition it."),
                        |ui| {
                            match widgets::voice_picker_combo(
                                ui,
                                p,
                                "settings_assistant_elevenlabs_voice",
                                selected_idx,
                                &selected_lbl,
                                195.0,
                                &items,
                                state.voice_preview_active.as_deref(),
                                state.voice_preview_loading,
                                Some(&mut state.elevenlabs_voice_filter),
                            ) {
                                Some(widgets::VoicePickerEvent::Selected(idx)) => {
                                    if let Some(v) = catalog.get(idx) {
                                        actions.push(UiAction::SetAssistantElevenLabsVoice {
                                            id: v.voice_id.clone(),
                                            name: v.name.clone(),
                                        });
                                    }
                                }
                                Some(widgets::VoicePickerEvent::Preview(idx)) => {
                                    if let Some(v) = catalog.get(idx) {
                                        actions.push(UiAction::PreviewElevenLabsVoice {
                                            id: v.voice_id.clone(),
                                            name: v.name.clone(),
                                            preview_url: v.preview_url.clone(),
                                        });
                                    }
                                }
                                Some(widgets::VoicePickerEvent::StopPreview) => {
                                    actions.push(UiAction::StopVoicePreview);
                                }
                                None => {}
                            }
                        },
                    );
                } else {
                    ui.add_space(8.0);
                    let mut win_entries: Vec<(String, String)> =
                        vec![(String::new(), "System default".to_owned())];
                    for v in &state.windows_voices {
                        win_entries.push((v.id.clone(), v.name.clone()));
                    }
                    if !view.settings.assistant_windows_voice.is_empty()
                        && !win_entries
                            .iter()
                            .any(|(id, _)| id == &view.settings.assistant_windows_voice)
                    {
                        let fallback_lbl = view
                            .settings
                            .assistant_windows_voice
                            .rsplit('\\')
                            .next()
                            .unwrap_or(&view.settings.assistant_windows_voice)
                            .to_owned();
                        win_entries.push((
                            view.settings.assistant_windows_voice.clone(),
                            fallback_lbl,
                        ));
                    }
                    let items: Vec<widgets::VoicePickerItem<'_>> = win_entries
                        .iter()
                        .map(|(id, name)| widgets::VoicePickerItem {
                            id: id.as_str(),
                            label: name.as_str(),
                            subtitle: None,
                            preview_key: format!("win:{id}"),
                            preview_enabled: true,
                            preview_disabled_reason: None,
                        })
                        .collect();
                    let selected_idx = win_entries
                        .iter()
                        .position(|(id, _)| id == &view.settings.assistant_windows_voice)
                        .unwrap_or(0);
                    let selected_lbl = win_entries[selected_idx].1.clone();
                    setting_row(
                        ui,
                        p,
                        "Windows voice",
                        Some("Select any installed Windows speech voice and preview it offline."),
                        |ui| {
                            match widgets::voice_picker_combo(
                                ui,
                                p,
                                "settings_assistant_windows_voice",
                                selected_idx,
                                &selected_lbl,
                                195.0,
                                &items,
                                state.voice_preview_active.as_deref(),
                                state.voice_preview_loading,
                                None,
                            ) {
                                Some(widgets::VoicePickerEvent::Selected(idx)) => {
                                    if let Some((id, _)) = win_entries.get(idx) {
                                        actions.push(UiAction::SetAssistantWindowsVoice(
                                            id.clone(),
                                        ));
                                    }
                                }
                                Some(widgets::VoicePickerEvent::Preview(idx)) => {
                                    if let Some((id, name)) = win_entries.get(idx) {
                                        actions.push(UiAction::PreviewWindowsVoice {
                                            id: id.clone(),
                                            name: name.clone(),
                                        });
                                    }
                                }
                                Some(widgets::VoicePickerEvent::StopPreview) => {
                                    actions.push(UiAction::StopVoicePreview);
                                }
                                None => {}
                            }
                        },
                    );
                }
                if let Some(err) = state.voice_preview_error.as_deref() {
                    ui.add_space(4.0);
                    ui.label(RichText::new(err).size(12.0).color(err_color));
                }
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Section 2: Voice & AI (Wispr Flow-inspired grouped rows + focused modals + Style cards)
// ---------------------------------------------------------------------------

pub(super) struct ActiveAiSummary {
    selected_builtin: bool,
    using_builtin: bool,
    pub(super) missing_selected: bool,
    pub(super) backend_tag: &'static str,
    pub(super) model_label: String,
    pub(super) status_label: String,
    pub(super) strip_label: String,
    ollama_offline_warning: bool,
}

pub(crate) fn resolved_builtin_model_id<'a>(view: &'a UiView<'_>) -> &'a str {
    // Never silently switch to another Built-in model when settings.local_ai_model_id is missing.
    view.settings.local_ai_model_id.trim()
}

pub(super) fn resolve_active_ai_summary(view: &UiView<'_>) -> ActiveAiSummary {
    let st = view.local_llm_status;
    let model_id = resolved_builtin_model_id(view);
    let is_selected_installed = st.runtime_installed
        && !model_id.is_empty()
        && view.installed_local_llm_ids.contains(model_id);
    let any_builtin_installed = st.runtime_installed && !view.installed_local_llm_ids.is_empty();
    let ollama_ready = view.ollama_available
        && !view.settings.local_model.trim().is_empty()
        && find_installed_ollama_model(view.models, &view.settings.local_model).is_some();
    let selected_builtin = match view.settings.local_ai_backend {
        LocalAiBackend::BuiltIn => true,
        LocalAiBackend::Auto => {
            is_selected_installed
                || (!ollama_ready && (any_builtin_installed || (!view.ollama_available && view.models.is_empty())))
        }
        LocalAiBackend::Ollama => false,
    };
    if selected_builtin {
        let entry = local_llm::find_catalog_entry(model_id);
        let matches_running =
            is_selected_installed && st.running && st.model_id.as_deref() == Some(model_id);
        let missing_selected = !is_selected_installed
            && (any_builtin_installed || st.runtime_installed || model_id != "qwen2.5-1.5b");
        let model_label = if is_selected_installed || missing_selected {
            entry.map_or_else(
                || {
                    if model_id.is_empty() {
                        "No Built-in model selected".to_owned()
                    } else {
                        model_id.to_owned()
                    }
                },
                |e| e.name.to_owned(),
            )
        } else {
            "Not installed yet".to_owned()
        };
        let status_label = if missing_selected {
            if model_id.is_empty() {
                "no Built-in model selected — pick a model in Change".to_owned()
            } else if !st.runtime_installed {
                "Built-in runtime missing — install in Change".to_owned()
            } else {
                "selected model not installed — install or pick another".to_owned()
            }
        } else if matches_running && st.cpu_fallback {
            "CPU mode (0 MB VRAM)".to_owned()
        } else if matches_running {
            let mb = entry.map_or(1550, |e| e.est_vram_mb);
            format!("loaded (~{mb} MB VRAM)")
        } else if is_selected_installed {
            "0 MB GPU idle".to_owned()
        } else {
            "needs 1-click install".to_owned()
        };
        let strip_label = if is_selected_installed {
            model_label.clone()
        } else if missing_selected {
            format!("{model_label} (missing)")
        } else if matches!(view.settings.local_ai_backend, LocalAiBackend::BuiltIn)
            || view.settings.local_model.trim().is_empty()
        {
            "Built-in AI (not installed)".to_owned()
        } else {
            view.settings.local_model.clone()
        };
        ActiveAiSummary {
            selected_builtin: true,
            using_builtin: is_selected_installed,
            missing_selected,
            backend_tag: "Built-in",
            model_label,
            status_label,
            strip_label,
            ollama_offline_warning: false,
        }
    } else {
        let configured = view.settings.local_model.trim();
        let matched = !configured.is_empty()
            && find_installed_ollama_model(view.models, configured).is_some();
        let missing_selected = configured.is_empty() || (view.ollama_available && !matched);
        let model_label = if configured.is_empty() {
            "No Ollama model selected".to_owned()
        } else {
            configured.to_owned()
        };
        let (status_label, warn) = if !view.ollama_available {
            let lbl = if configured.is_empty() || view.models.is_empty() {
                "Ollama unavailable".to_owned()
            } else if matched {
                "Ollama unavailable (cached on disk)".to_owned()
            } else {
                "Ollama unavailable (selected model not on disk)".to_owned()
            };
            (lbl, view.settings.cleanup || view.settings.clean_hotkey.is_some())
        } else if view.models.is_empty() {
            ("No models installed".to_owned(), false)
        } else if configured.is_empty() {
            ("no model selected — pick an installed model".to_owned(), false)
        } else if !matched {
            (
                "selected model missing in Ollama — pick or download a model".to_owned(),
                false,
            )
        } else {
            ("ready on Ollama".to_owned(), false)
        };
        let strip_label = if configured.is_empty() {
            "Ollama default".to_owned()
        } else {
            configured.to_owned()
        };
        ActiveAiSummary {
            selected_builtin: false,
            using_builtin: false,
            missing_selected,
            backend_tag: "Ollama",
            model_label,
            status_label,
            strip_label,
            ollama_offline_warning: warn,
        }
    }
}

pub(crate) fn active_speech_short_label(view: &UiView<'_>) -> &'static str {
    models::find_speech_entry(&view.model_status.active_speech_id).map_or(
        if cfg!(target_os = "macos") {
            "Whisper (Metal)"
        } else {
            "Parakeet 0.6B"
        },
        |e| match e.id {
            PARAKEET_ID => "Parakeet 0.6B",
            _ => e.name,
        },
    )
}

pub(crate) fn pill_toggle_btn(ui: &mut Ui, p: &Palette, label: &str, selected: bool) -> egui::Response {
    let btn = egui::Button::new(
        RichText::new(label)
            .size(12.0)
            .strong()
            .color(if selected { p.fg } else { p.muted }),
    )
    .fill(if selected {
        blend(p.surface, p.accent, 0.22)
    } else {
        p.surface2
    })
    .stroke(if selected {
        Stroke::new(1.2_f32, p.accent)
    } else {
        Stroke::new(1.0_f32, p.line)
    })
    .corner_radius(CornerRadius::same(7))
    .min_size(vec2(0.0, 28.0));
    ui.add(btn).on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn paint_checkmark(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
    widgets::draw_icon(ui.painter(), rect, widgets::Icon::Check, color);
}

fn paint_bench_bar(ui: &mut Ui, p: &Palette, ratio: f32, fill_color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(64.0, 6.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(3), p.surface2);
    let fill_w = (rect.width() * ratio.clamp(0.0, 1.0)).max(2.0);
    let fill_rect = egui::Rect::from_min_size(rect.min, vec2(fill_w, rect.height()));
    painter.rect_filled(fill_rect, CornerRadius::same(3), fill_color);
}

fn speech_installed(ms: &crate::ui::ModelStatusSnapshot, entry: &models::SpeechCatalogEntry) -> bool {
    use models::SpeechBackendKind::{BuiltinParakeet, MacosNative, TranscribeGguf, WhisperCpp};
    match entry.backend {
        BuiltinParakeet => ms.parakeet_installed,
        MacosNative | TranscribeGguf => ms.installed_speech_ids.contains(entry.id),
        WhisperCpp => ms.installed_whisper_ids.contains(entry.id),
    }
}

/// The model in use is here but doesn't start, so its file may be damaged.
fn speech_needs_repair(view: &UiView<'_>, entry: &models::SpeechCatalogEntry) -> bool {
    matches!(view.snap.engine, crate::engine::EngineState::Unavailable(_))
        && view.model_status.active_speech_id == entry.id
        && speech_installed(view.model_status, entry)
        // Without the newer speech engine, a good file wouldn't start either.
        && (entry.backend != models::SpeechBackendKind::TranscribeGguf || view.model_status.transcribe_v060_ready)
        && models::can_repair(view.settings, entry)
}

const REPAIR_NOTE: &str = "It doesn't start. Repair checks its file, and downloads it again only if it is damaged.";

/// The quickest installed speech model in this PC's own tests, once there are two to compare.
/// The test has four short sentences, so nearly every model gets them right: it can tell speed, not accuracy.
fn fastest_tested_speech(ms: &crate::ui::ModelStatusSnapshot) -> Option<&'static str> {
    let tested: Vec<(&'static str, f64)> = SPEECH_CATALOG
        .iter()
        .filter(|entry| speech_installed(ms, entry))
        .filter_map(|entry| {
            Some((entry.id, speech_picks::tested_speed(entry.id, &ms.saved_benchmarks)?))
        })
        .collect();
    (tested.len() >= 2).then(|| tested.into_iter().min_by(|a, b| a.1.total_cmp(&b.1)).map(|t| t.0)).flatten()
}

fn spoken_language(view: &UiView<'_>) -> String {
    crate::storage::normalize_speech_language(&view.settings.speech_language)
}

/// Draftr runs any other speech file someone chose in Parakeet's place, but it has no public score.
fn own_speech_file(chosen: &str) -> bool {
    let name = chosen.trim().rsplit(['\\', '/']).next().unwrap_or("");
    !name.is_empty() && !SPEECH_CATALOG.iter().any(|e| e.filename.eq_ignore_ascii_case(name))
}

/// Which speech model suits this person, next to the one they use now.
fn speech_advice(view: &UiView<'_>) -> Option<speech_picks::Advice> {
    let ms = view.model_status;
    if !ms.transcribe_v060_ready {
        // An older speech engine can't run most of the picks. Updating it comes first.
        return None;
    }
    let installed = |id: &str| models::find_speech_entry(id).is_some_and(|e| speech_installed(ms, e));
    // A model that is chosen but not on this PC is nothing to keep.
    let active = ms.active_speech_id.as_str();
    let own_file = active == PARAKEET_ID && own_speech_file(&view.settings.speech_model);
    let active = if own_file {
        "custom"
    } else if models::find_speech_entry(active).is_some() && !installed(active) {
        ""
    } else {
        active
    };
    speech_picks::advice(active, &spoken_language(view), &installed, &ms.saved_benchmarks)
}

fn best_benchmarked_writing(view: &UiView<'_>) -> Vec<String> {
    let ms = view.model_status;
    let mut candidates: Vec<(String, &models::BenchmarkRecord)> = Vec::new();
    for entry in LOCAL_LLM_CATALOG {
        if view.installed_local_llm_ids.contains(entry.id) {
            let key = models::benchmark_key_builtin(entry.id);
            if let Some(rec) = ms.saved_benchmarks.results.get(&key).filter(|r| r.cases > 0) {
                candidates.push((key, rec));
            }
        }
    }
    for m in view.models {
        let key = models::benchmark_key_ollama(m);
        if let Some(rec) = ms.saved_benchmarks.results.get(&key).filter(|r| r.cases > 0) {
            candidates.push((key, rec));
        }
    }
    models::top_writing_keys(&candidates, view.settings.style)
}

/// What a one-line summary says instead of a score that would mislead.
fn unfair_score(rec: &models::BenchmarkRecord, style: crate::storage::Style) -> Option<&'static str> {
    if rec.is_incomplete() {
        Some("speed test incomplete")
    } else {
        rec.not_comparable(style).map(|_| "speed test not comparable")
    }
}

fn render_benchmark_score_strip(
    ui: &mut Ui,
    p: &Palette,
    rec: Option<&models::BenchmarkRecord>,
    empty_hint: &str,
    style: crate::storage::Style,
) {
    let Some(rec) = rec else {
        ui.label(RichText::new(empty_hint).size(12.0).color(p.muted));
        return;
    };
    let pct = rec.effective_score_pct();
    let ratio = (pct as f32 / 100.0).clamp(0.0, 1.0);
    if rec.effective_task() == "speech" {
        let bar_col = if pct >= 90 {
            p.green
        } else if pct >= 75 {
            p.amber
        } else {
            p.rec
        };
        let speed_txt = rec
            .rtf
            .filter(|&r| r > 0.0)
            .map(|r| format!("{:.1}x realtime", (1.0 / r).min(999.9)))
            .unwrap_or_else(|| format!("{:.2}s median", rec.median_seconds));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 2.0);
            paint_bench_bar(ui, p, ratio, bar_col);
            let lbl = ui.label(
                RichText::new(format!(
                    "{pct}% accuracy  {speed_txt}  {:.2}s median",
                    rec.median_seconds
                ))
                .font(FontId::monospace(11.5))
                .color(p.fg),
            );
            if let Some(load) = rec.load_seconds {
                let _ = lbl.on_hover_text(format!("Load time: {load:.2}s"));
            }
            ui.label(
                RichText::new(format!("{}/{} clips · {}", rec.passed, rec.cases, rec.recorded))
                    .size(11.5)
                    .color(p.muted),
            );
        });
    } else {
        let not_comparable = rec.not_comparable(style);
        let bar_col = if not_comparable.is_some() {
            p.muted
        } else if pct >= 85 {
            p.green
        } else if pct >= 60 {
            p.amber
        } else {
            p.rec
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 2.0);
            let result = if rec.is_incomplete() {
                ui.label(RichText::new("Incomplete").size(11.5).strong().color(p.amber));
                rec.answered_score()
            } else {
                paint_bench_bar(ui, p, ratio, bar_col);
                format!("{}/{} ({pct}%)", rec.passed, rec.cases)
            };
            let lbl = ui.label(
                RichText::new(format!("{result}  {:.2}s median", rec.median_seconds))
                .font(FontId::monospace(11.5))
                .color(p.fg),
            );
            if let Some(load) = rec.load_seconds {
                let _ = lbl.on_hover_text(format!("Load/warm time: {load:.2}s"));
            }
            let meta = if rec.style.is_empty() {
                rec.recorded.clone()
            } else {
                format!("{} · {}", rec.style, rec.recorded)
            };
            ui.label(RichText::new(meta).size(11.5).color(p.muted));
        });
        if let Some(why) = not_comparable {
            ui.add(egui::Label::new(RichText::new(why).size(11.5).color(p.muted)).wrap());
        }
    }
    if !rec.summary_note.is_empty() {
        ui.add(egui::Label::new(RichText::new(&rec.summary_note).size(11.5).color(p.amber)).wrap());
    }
}

fn benchmark_banner_title(ms: &crate::ui::ModelStatusSnapshot) -> String {
    match ms.benchmark_target_kind.as_str() {
        "speech" => {
            let name = models::find_speech_entry(&ms.benchmark_target_id)
                .map_or(ms.benchmark_target_id.as_str(), |e| e.name);
            format!("Benchmarking {name}")
        }
        "builtin" => {
            let name = local_llm::find_catalog_entry(&ms.benchmark_target_id)
                .map_or(ms.benchmark_target_id.as_str(), |e| e.name);
            format!("Benchmarking {name}")
        }
        "ollama" => format!("Benchmarking {}", ms.benchmark_target_id),
        _ => "Benchmarking local AI writing models".to_owned(),
    }
}

fn grouped_sheet_card(ui: &mut Ui, p: &Palette, add_contents: impl FnOnce(&mut Ui)) {
    Frame::default()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.line_soft()))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui);
        });
}

fn is_ai_install_kind(kind: &str) -> bool {
    matches!(kind, "cleanup" | "local_llm")
}

fn install_target_display_name(ms: &crate::ui::ModelStatusSnapshot) -> &str {
    if ms.install_kind == "local_llm" {
        local_llm::find_catalog_entry(&ms.install_target_id)
            .map_or(ms.install_target_id.as_str(), |e| e.name)
    } else if ms.install_kind == "cleanup" {
        models::find_cleanup_entry(&ms.install_target_id)
            .map_or(ms.install_target_id.as_str(), |e| e.name)
    } else if ms.install_kind == "speech_runtime" {
        "Speech Engine v0.6.0"
    } else {
        models::find_speech_entry(&ms.install_target_id)
            .map_or(ms.install_target_id.as_str(), |e| e.name)
    }
}

fn render_transcribe_upgrade_banner(
    ui: &mut Ui,
    p: &Palette,
    ms: &crate::ui::ModelStatusSnapshot,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
    id: &str,
) {
    if !ms.transcribe_upgrade_available
        || state.transcribe_upgrade_dismissed
        || (ms.install_active && ms.install_kind == "speech_runtime")
    {
        return;
    }
    let cta = if ms.install_active || ms.benchmark_active {
        ""
    } else {
        "Update Speech Engine"
    };
    ui.add_space(6.0);
    widgets::info_banner_card(
        ui,
        p,
        id,
        "Speech engine v0.6.0 update available (17 MB)",
        "Faster Vulkan dictation, custom Dictionary phrase boosting on Parakeet, and optional Parakeet Ultra, Cohere & Qwen3 engines. Keeps v0.4.2 fallback safe.",
        cta,
        || actions.push(UiAction::UpgradeTranscribeRuntime),
        || state.transcribe_upgrade_dismissed = true,
    );
    ui.add_space(4.0);
}

fn compact_cancel_colors(p: &Palette) -> (Color32, Color32, Stroke) {
    let fill = blend(p.surface, p.rec, if p.dark { 0.16 } else { 0.08 });
    let fg = Palette::ensure_text_aa(p.rec, fill, p.fg);
    let stroke = Stroke::new(1.0_f32, p.rec.gamma_multiply(0.6));
    (fg, fill, stroke)
}

fn compact_cancel_btn(ui: &mut Ui, p: &Palette, enabled: bool) -> egui::Response {
    let (fg, fill, stroke) = compact_cancel_colors(p);
    let btn = egui::Button::new(RichText::new("Cancel").size(11.5).color(fg))
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(6))
        .min_size(vec2(0.0, 24.0));
    ui.add_enabled(enabled, btn)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn paint_inline_progress_bar(ui: &mut Ui, p: &Palette, progress: f32, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(3), p.surface2);
    let ratio = progress.clamp(0.0, 1.0);
    let fill_w = (rect.width() * ratio).max(if ratio > 0.0 { 4.0 } else { 2.0 });
    let fill_rect = egui::Rect::from_min_size(rect.min, vec2(fill_w, rect.height()));
    painter.rect_filled(fill_rect, CornerRadius::same(3), p.accent);
}

fn render_inline_progress(ui: &mut Ui, p: &Palette, progress: f32, stage: &str) {
    let pct = (progress.clamp(0.0, 1.0) * 100.0).round() as u32;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 2.0);
        let bar_w = (ui.available_width() - 40.0).clamp(64.0, 220.0);
        paint_inline_progress_bar(ui, p, progress, bar_w);
        ui.label(
            RichText::new(format!("{pct}%"))
                .font(FontId::monospace(11.5))
                .color(p.fg),
        );
    });
    if !stage.is_empty() {
        ui.add_space(2.0);
        ui.add(egui::Label::new(RichText::new(stage).size(11.5).color(p.muted)).wrap());
    }
}

#[allow(clippy::too_many_arguments)]
fn render_compact_fallback_progress(
    ui: &mut Ui,
    p: &Palette,
    active: bool,
    title: &str,
    progress: f32,
    stage: &str,
    error: Option<&str>,
    cancel_action: UiAction,
    actions: &mut Vec<UiAction>,
    track_focus: &dyn Fn(egui::Response) -> egui::Response,
) {
    if active {
        ui.add_space(4.0);
        Frame::default()
            .fill(blend(p.surface, p.accent, if p.dark { 0.12 } else { 0.05 }))
            .corner_radius(CornerRadius::same(7))
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let left_w = (ui.available_width() - 68.0).max(100.0);
                    ui.allocate_ui_with_layout(
                        vec2(left_w, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(title).size(12.0).strong().color(p.fg),
                                )
                                .wrap(),
                            );
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if track_focus(compact_cancel_btn(ui, p, true)).clicked() {
                            actions.push(cancel_action);
                        }
                    });
                });
                ui.add_space(3.0);
                render_inline_progress(ui, p, progress, stage);
            });
        ui.add_space(4.0);
    }
    if let Some(err) = error.filter(|s| !s.is_empty()) {
        ui.add_space(2.0);
        ui.add(egui::Label::new(RichText::new(err).size(11.5).color(p.rec)).wrap());
        ui.add_space(4.0);
    }
}

fn modal2_install_target_visible(
    view: &UiView<'_>,
    ms: &crate::ui::ModelStatusSnapshot,
    voice_ai_tab: u8,
) -> bool {
    if voice_ai_tab != 1 {
        return false;
    }
    match ms.install_kind.as_str() {
        "local_llm" => LOCAL_LLM_CATALOG.iter().any(|e| {
            e.id == ms.install_target_id && !view.installed_local_llm_ids.contains(e.id)
        }),
        "cleanup" => CLEANUP_CATALOG.iter().any(|e| {
            e.id == ms.install_target_id && find_installed_ollama_model(view.models, e.id).is_none()
        }),
        _ => false,
    }
}

fn modal2_benchmark_target_visible(
    view: &UiView<'_>,
    ms: &crate::ui::ModelStatusSnapshot,
    voice_ai_tab: u8,
) -> bool {
    if voice_ai_tab != 0 {
        return false;
    }
    match ms.benchmark_target_kind.as_str() {
        "builtin" => LOCAL_LLM_CATALOG.iter().any(|e| {
            e.id == ms.benchmark_target_id && view.installed_local_llm_ids.contains(e.id)
        }),
        "ollama" => view.models.iter().any(|m| m == &ms.benchmark_target_id),
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn render_progress_banner(
    ui: &mut Ui,
    p: &Palette,
    active: bool,
    title: &str,
    progress: f32,
    stage: &str,
    error: Option<&str>,
    cancel_action: UiAction,
    actions: &mut Vec<UiAction>,
) {
    if active {
        ui.add_space(4.0);
        Frame::default()
            .fill(blend(p.surface, p.accent, if p.dark { 0.14 } else { 0.05 }))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(title).size(12.5).strong().color(p.fg));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::danger_btn(ui, p, "Cancel", true).clicked() {
                            actions.push(cancel_action);
                        }
                    });
                });
                ui.add_space(4.0);
                ui.add(
                    ProgressBar::new(progress.clamp(0.0, 1.0))
                        .show_percentage()
                        .animate(true),
                );
                if !stage.is_empty() {
                    ui.add_space(3.0);
                    ui.label(RichText::new(stage).size(11.5).color(p.muted));
                }
            });
        ui.add_space(6.0);
    }
    if let Some(err) = error.filter(|s| !s.is_empty()) {
        ui.add_space(2.0);
        ui.add(egui::Label::new(RichText::new(err).size(12.0).color(p.rec)).wrap());
        ui.add_space(6.0);
    }
}

fn render_install_progress_banner(
    ui: &mut Ui,
    p: &Palette,
    ms: &crate::ui::ModelStatusSnapshot,
    actions: &mut Vec<UiAction>,
    ai_scope: bool,
) {
    let in_scope = is_ai_install_kind(&ms.install_kind) == ai_scope;
    let target_name = install_target_display_name(ms);
    render_progress_banner(
        ui,
        p,
        ms.install_active && in_scope,
        &format!("Installing {target_name}"),
        ms.install_progress,
        &ms.install_stage,
        ms.install_error.as_deref().filter(|_| in_scope),
        UiAction::CancelModelInstall,
        actions,
    );
}

fn render_ollama_offline_callout(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    models_refreshing: bool,
    actions: &mut Vec<UiAction>,
) {
    Frame::default()
        .fill(blend(p.surface, p.amber, 0.12))
        .stroke(Stroke::new(1.0_f32, blend(p.surface, p.amber, 0.55)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let count = view.models.len();
            let noun = if count == 1 { "model" } else { "models" };
            let msg = if count > 0 {
                format!(
                    "Ollama unavailable on 127.0.0.1:11434 ({count} {noun} cached on disk, not ready). Start Ollama or switch to Built-in AI."
                )
            } else {
                "Ollama unavailable on 127.0.0.1:11434. Start Ollama to run or download Ollama models.".to_owned()
            };
            ui.add(egui::Label::new(RichText::new(msg).size(12.0).color(p.fg)).wrap());
            ui.add_space(6.0);
            let builtin_ready =
                view.local_llm_status.runtime_installed && !view.installed_local_llm_ids.is_empty();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                let start_clicked = if builtin_ready {
                    widgets::secondary_btn(ui, p, "Start Ollama", !models_refreshing).clicked()
                } else {
                    widgets::primary_btn(ui, p, "Start Ollama", !models_refreshing).clicked()
                };
                if start_clicked {
                    actions.push(UiAction::StartOllama);
                }
                if widgets::secondary_btn(ui, p, "Refresh Ollama", !models_refreshing).clicked() {
                    actions.push(UiAction::RefreshModels);
                }
                if builtin_ready && widgets::primary_btn(ui, p, "Use Built-in AI instead", true).clicked() {
                    actions.push(UiAction::SetLocalAiBackend(LocalAiBackend::BuiltIn));
                }
            });
        });
}

fn render_writing_settings(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let prefs_scope = ui.scope(|ui| {
        ui.label(RichText::new("Writing preferences").size(16.0).strong().color(p.fg));
        ui.add_space(8.0);
        personalize::render_style_tone_and_preferences(
            ui,
            p,
            view,
            &mut state.style_ui,
            actions,
        );
    });
    let rect = prefs_scope.response.rect;
    let target = "settings.writing_preferences";
    if view.tour_registry.requested_reveal() == Some(target) && ui.clip_rect().contains_rect(rect) {
        view.tour_registry.clear_reveal();
    }
    view.tour_registry.track_rect(target, ui, rect);
}

pub(crate) fn render_voice_ai(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let ai = resolve_active_ai_summary(view);
    let ms = view.model_status;
    let st = view.local_llm_status;
    let prev_modal_key = Id::new("voice_modal_prev_kind");
    let prev_modal = ui
        .ctx()
        .data(|d| d.get_temp::<u8>(prev_modal_key).unwrap_or(0));
    let change_speech_id = ui
        .ctx()
        .data(|d| d.get_temp::<Id>(Id::new(crate::ui::VOICE_REC_CHANGE_BTN_ID)))
        .unwrap_or_else(|| ui.make_persistent_id("voice_rec_change_fallback"));
    let change_ai_id = ui
        .ctx()
        .data(|d| d.get_temp::<Id>(Id::new(crate::ui::AI_MODEL_CHANGE_BTN_ID)))
        .unwrap_or_else(|| ui.make_persistent_id("ai_model_change_fallback"));

    let avail_w = ui.available_width();
    let col_w = avail_w.min(680.0);
    let left_pad = ((avail_w - col_w) * 0.5).max(0.0);

    ui.horizontal(|ui| {
        if left_pad > 1.0 {
            ui.add_space(left_pad);
        }
        ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(col_w);
            ui.set_max_width(col_w);

            if state.voice_modal != 0 {
                let opener_id = ui
                    .ctx()
                    .data(|d| d.get_temp::<Id>(Id::new("voice_modal_opener_id")))
                    .unwrap_or(if state.voice_modal == 1 {
                        change_speech_id
                    } else {
                        change_ai_id
                    });
                render_voice_drilldown(ui, p, view, state, actions, prev_modal, opener_id);
                return;
            } else if prev_modal != 0 {
                let fallback = if prev_modal == 1 {
                    change_speech_id
                } else {
                    change_ai_id
                };
                let opener_id = ui.ctx().data_mut(|d| {
                    d.insert_temp(prev_modal_key, 0u8);
                    let id = d.get_temp::<Id>(Id::new("voice_modal_opener_id"));
                    d.remove::<Id>(Id::new("voice_modal_opener_id"));
                    id
                }).unwrap_or(fallback);
                restore_settings_focus(ui.ctx(), state, opener_id);
            }

            // ===============================================================
            // Section 1: Voice & AI (Calm grouped rows + In-page drill-downs)
            // ===============================================================
            ui.label(RichText::new("Voice & AI").size(16.0).strong().color(p.fg));
            ui.add_space(8.0);

            let main_sc = ui.scope(|ui| {
            grouped_sheet_card(ui, p, |ui| {
                // Row 1: Voice recognition
                let speech_name = active_speech_short_label(view);
                let speech_rec = match speech_model_label(&ms.active_speech_id, &spoken_language(view)) {
                    Some(label) if label.starts_with("Recommended") => " (Recommended)",
                    _ => "",
                };
                let speech_status = match &view.snap.engine {
                    crate::engine::EngineState::Ready(_) => "Ready on this PC",
                    crate::engine::EngineState::Loading => "Loading on this PC",
                    crate::engine::EngineState::Unavailable(_) => "Unavailable · check setup",
                };
                let mut speech_sub = format!("{speech_status} · {speech_name}{speech_rec}");
                if let Some(advice) = speech_advice(view).filter(|a| a.switch) {
                    speech_sub.push_str(&format!(". {}", advice.title));
                }
                let speech_help = if view.settings.dictation_only {
                    "Turns your voice into text locally on your device."
                } else {
                    "Turns your voice into text for dictation, Command Mode, and Meetings."
                };
                let voice_row_scope = ui.scope(|ui| {
                    grouped_pref_row(
                        ui,
                        p,
                        "Voice recognition",
                        Some(&speech_sub),
                        Some(speech_help),
                        p.muted,
                        |ui| {
                            let btn = widgets::secondary_btn(ui, p, "Change", true);
                            ui.ctx().data_mut(|d| {
                                d.insert_temp(Id::new(crate::ui::VOICE_REC_CHANGE_BTN_ID), btn.id);
                            });
                            if btn.clicked() {
                                ui.ctx()
                                    .data_mut(|d| d.insert_temp(Id::new("voice_modal_opener_id"), btn.id));
                                state.voice_modal = 1;
                            }
                        },
                    );
                });
                if view.tour_registry.requested_reveal() == Some("settings.voice_recognition")
                    && ui.clip_rect().contains_rect(voice_row_scope.response.rect)
                {
                    view.tour_registry.clear_reveal();
                }
                view.tour_registry
                    .track("settings.voice_recognition", &voice_row_scope.response);
                render_transcribe_upgrade_banner(
                    ui,
                    p,
                    ms,
                    state,
                    actions,
                    "voice_ai_transcribe_upgrade",
                );
                render_install_progress_banner(ui, p, ms, actions, false);
                let speech_bench_scope = ms.benchmark_target_kind == "speech";
                let speech_bench_title = benchmark_banner_title(ms);
                render_progress_banner(
                    ui,
                    p,
                    ms.benchmark_active && speech_bench_scope,
                    &speech_bench_title,
                    ms.benchmark_progress,
                    &ms.benchmark_stage,
                    ms.benchmark_error.as_deref().filter(|_| speech_bench_scope),
                    UiAction::CancelBenchmark,
                    actions,
                );

                widgets::hline_soft(ui, p);

                // Row 2: In-app Dictate AI cleanup
                let cleanup_help = "Cleans up text dictated inside Draftr. Global hotkeys use their own cleanup settings.";
                grouped_pref_row(
                    ui,
                    p,
                    "In-app Dictate AI cleanup",
                    None,
                    Some(cleanup_help),
                    p.muted,
                    |ui| {
                        let mut cleanup = view.settings.cleanup;
                        if widgets::pill_toggle(ui, p, &mut cleanup).changed() {
                            actions.push(UiAction::SetCleanup(cleanup));
                        }
                    },
                );

                widgets::hline_soft(ui, p);

                // Row 3: AI model (`settings.local_ai` tour anchor)
                let builtin_ready = st.runtime_installed && !view.installed_local_llm_ids.is_empty();
                let builtin_missing = ai.selected_builtin && !ai.using_builtin;

                let model_summary = if ai.ollama_offline_warning {
                    let count = view.models.len();
                    let noun = if count == 1 { "model" } else { "models" };
                    if count > 0 {
                        format!(
                            "Ollama unavailable — {count} {noun} cached on disk (not ready). Start Ollama or use Built-in AI"
                        )
                    } else {
                        "Ollama unavailable — start Ollama or use Built-in AI".to_owned()
                    }
                } else if ai.selected_builtin && ai.missing_selected {
                    format!("Built-in {} missing — {}", ai.model_label, ai.status_label)
                } else if builtin_missing {
                    "Built-in AI not installed — Recommended Qwen 2.5 1.5B (0 MB GPU idle)"
                        .to_owned()
                } else if ai.using_builtin {
                    let bid = resolved_builtin_model_id(view);
                    let rec_key = models::benchmark_key_builtin(bid);
                    if let Some(rec) = ms.saved_benchmarks.results.get(&rec_key) {
                        let result = if let Some(why) = unfair_score(rec, view.settings.style) {
                            why.to_owned()
                        } else {
                            format!("{}/{} ({}%), {:.2}s median", rec.passed, rec.cases, rec.effective_score_pct(), rec.median_seconds)
                        };
                        format!("{} {} — {result} · {}", ai.backend_tag, ai.model_label, ai.status_label)
                    } else {
                        let rec = if bid == "qwen2.5-1.5b" {
                            "Recommended fast default, "
                        } else {
                            ""
                        };
                        format!("{} {} — {}{}", ai.backend_tag, ai.model_label, rec, ai.status_label)
                    }
                } else if ai.status_label == "ready on Ollama" {
                    if let Some(rec) = ms.saved_benchmarks.results.get(ai.model_label.as_str()) {
                        if let Some(why) = unfair_score(rec, view.settings.style) {
                            format!("Ollama {} — {why}", ai.model_label)
                        } else {
                            format!(
                                "Ollama {} — {}/{} passed, {:.2}s median",
                                ai.model_label, rec.passed, rec.cases, rec.median_seconds
                            )
                        }
                    } else {
                        format!("Ollama {} — {}", ai.model_label, ai.status_label)
                    }
                } else if ai.model_label == "No Ollama model selected" {
                    format!("No Ollama model selected — {}", ai.status_label)
                } else {
                    format!("Ollama {} — {}", ai.model_label, ai.status_label)
                };
                let ai_subtitle = if view.settings.cleanup {
                    model_summary
                } else {
                    format!("In-app cleanup off — {model_summary}")
                };

                let ai_row_scope = ui.scope(|ui| {
                    grouped_pref_row(
                        ui,
                        p,
                        "AI model",
                        Some(&ai_subtitle),
                        Some("Runs locally on your device. Built-in AI automatically frees GPU VRAM when idle or gaming."),
                        if ai.ollama_offline_warning || ai.missing_selected {
                            p.amber
                        } else {
                            p.muted
                        },
                        |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                if !ai.selected_builtin && !view.ollama_available {
                                    if widgets::secondary_btn(
                                        ui,
                                        p,
                                        "Start Ollama",
                                        !state.models_refreshing,
                                    )
                                    .clicked()
                                    {
                                        actions.push(UiAction::StartOllama);
                                    }
                                    if builtin_ready
                                        && widgets::primary_btn(ui, p, "Use Built-in", true)
                                            .clicked()
                                    {
                                        actions.push(UiAction::SetLocalAiBackend(
                                            LocalAiBackend::BuiltIn,
                                        ));
                                    }
                                } else if builtin_missing
                                    && !ms.install_active
                                    && !ms.benchmark_active
                                    && widgets::primary_btn(ui, p, "Install Built-in", true).clicked()
                                {
                                    let target_id = if ai.missing_selected
                                        && local_llm::find_catalog_entry(resolved_builtin_model_id(view))
                                            .is_some()
                                    {
                                        resolved_builtin_model_id(view).to_owned()
                                    } else {
                                        "qwen2.5-1.5b".into()
                                    };
                                    actions.push(UiAction::InstallLocalLlm(target_id));
                                }
                                let btn = widgets::secondary_btn(ui, p, "Change", true);
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(Id::new(crate::ui::AI_MODEL_CHANGE_BTN_ID), btn.id);
                                });
                                if btn.clicked() {
                                    ui.ctx()
                                        .data_mut(|d| d.insert_temp(Id::new("voice_modal_opener_id"), btn.id));
                                    state.voice_modal = 2;
                                }
                                if widgets::icon_action_btn(
                                    ui,
                                    p,
                                    widgets::Icon::Refresh,
                                    "Refresh local models",
                                    !state.models_refreshing,
                                )
                                .clicked()
                                {
                                    actions.push(UiAction::RefreshModels);
                                }
                            });
                        },
                    );
                    if let Some(err) = st.last_error.as_deref().filter(|s| !s.is_empty()) {
                        ui.add(
                            egui::Label::new(RichText::new(err).size(12.0).color(p.rec)).wrap(),
                        );
                        ui.add_space(6.0);
                    }
                    render_install_progress_banner(ui, p, ms, actions, true);
                    let ai_bench_scope = ms.benchmark_target_kind != "speech";
                    let ai_bench_title = benchmark_banner_title(ms);
                    render_progress_banner(
                        ui,
                        p,
                        ms.benchmark_active && ai_bench_scope,
                        &ai_bench_title,
                        ms.benchmark_progress,
                        &ms.benchmark_stage,
                        ms.benchmark_error.as_deref().filter(|_| ai_bench_scope),
                        UiAction::CancelBenchmark,
                        actions,
                    );
                });
                view.tour_registry
                    .track("settings.local_ai", &ai_row_scope.response);

                // Row 4: AI rewording (visible in both Full Workspace and Dictation Only)
                widgets::hline_soft(ui, p);
                personalize::render_ai_rewording_row(
                    ui,
                    p,
                    view,
                    "settings_voice_ai_rewording",
                    actions,
                );

                // Row 5: GPU memory stays visible whenever Built-in AI is installed & selected or loaded in VRAM
                if (ai.using_builtin && builtin_ready) || st.running {
                    widgets::hline_soft(ui, p);
                    grouped_pref_row(
                        ui,
                        p,
                        "GPU memory",
                        None,
                        Some("Automatically frees VRAM back to 0 MB when idle or when a fullscreen game starts."),
                        p.muted,
                        |ui| {
                            let mut idle_secs = view.settings.local_ai_idle_unload_secs;
                            let opts = [
                                (60u64, "Unload after 1 min"),
                                (120u64, "Unload after 2 min"),
                                (180u64, "Unload after 3 min"),
                                (300u64, "Unload after 5 min"),
                                (600u64, "Unload after 10 min"),
                            ];
                            let custom_lbl;
                            let idle_lbl = if let Some((_, l)) =
                                opts.iter().find(|(s, _)| *s == idle_secs)
                            {
                                *l
                            } else if idle_secs.is_multiple_of(60) {
                                custom_lbl = format!("Unload after {} min", idle_secs / 60);
                                &custom_lbl
                            } else {
                                custom_lbl = format!("Unload after {idle_secs} s");
                                &custom_lbl
                            };
                            if widgets::styled_combo(
                                ui,
                                "settings_local_ai_idle",
                                &mut idle_secs,
                                idle_lbl,
                                150.0,
                                &opts,
                            ) {
                                actions.push(UiAction::SetLocalAiIdleUnloadSecs(idle_secs));
                            }
                            if st.running
                                && widgets::primary_btn(ui, p, "Unload now", true).clicked()
                            {
                                actions.push(UiAction::UnloadLocalAiNow);
                            }
                        },
                    );
                }
            });
            });
            maybe_highlight_search_target(ui, p, state, "voice_ai.ai_models", main_sc.response.rect);

            if !view.settings.dictation_only {
                ui.add_space(18.0);
                let wr_sc = ui.scope(|ui| {
                    render_writing_settings(ui, p, view, state, actions);
                });
                maybe_highlight_search_target(ui, p, state, "voice_ai.writing_tone", wr_sc.response.rect);
                if let Some(ft_r) = ui.ctx().data(|d| d.get_temp::<Rect>(Id::new("style_fine_tune_rect"))) {
                    maybe_highlight_search_target(ui, p, state, "voice_ai.fine_tune", ft_r);
                }
                if let Some(ws_r) = ui.ctx().data(|d| d.get_temp::<Rect>(Id::new("style_writing_samples_rect"))) {
                    maybe_highlight_search_target(ui, p, state, "voice_ai.writing_samples", ws_r);
                }

                ui.add_space(18.0);

                // ===============================================================
                // Section 2: App exceptions (custom app tone overrides)
                // ===============================================================
                let ex_sc = ui.scope(|ui| {
                    personalize::render_app_exceptions_card(
                        ui,
                        p,
                        view,
                        &mut state.style_ui,
                        actions,
                    );
                });
                maybe_highlight_search_target(ui, p, state, "voice_ai.app_exceptions", ex_sc.response.rect);
            }

            ui.add_space(14.0);
            let dict_sc = ui.scope(|ui| {
                render_dictionary_link(ui, p, view, actions);
            });
            maybe_highlight_search_target(ui, p, state, "voice_ai.dictionary", dict_sc.response.rect);
        });
    });
}

fn render_dictionary_link(ui: &mut Ui, p: &Palette, view: &UiView<'_>, actions: &mut Vec<UiAction>) {
    let word_count = view.dictionary.entries.len();
    let snip_count = view.settings.snippets.len();
    let word_label = if word_count == 1 { "word" } else { "words" };
    let snip_label = if snip_count == 1 { "snippet" } else { "snippets" };
    let detail = format!("{word_count} custom {word_label} · {snip_count} voice {snip_label}");
    grouped_sheet_card(ui, p, |ui| {
        ui.horizontal(|ui| {
            let left_w = (ui.available_width() - 88.0).max(120.0);
            ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(left_w);
                ui.set_max_width(left_w);
                widgets::label_with_help(
                    ui,
                    p,
                    "Dictionary & voice snippets",
                    13.5,
                    true,
                    Some("Add custom names, spellings, and spoken snippet shortcuts."),
                );
                ui.add(egui::Label::new(RichText::new(detail).size(11.8).color(p.muted)).wrap());
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let open = widgets::secondary_btn(ui, p, "Open", true);
                open.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), "Open Dictionary & voice snippets")
                });
                if open.clicked() {
                    actions.push(UiAction::GoPage(Page::Dictionary));
                }
            });
        });
    });
}

fn builtin_rec_tag(id: &str) -> Option<&'static str> {
    match id {
        "qwen2.5-1.5b" => Some("Recommended default"),
        "qwen3-4b" => Some("Recommended balanced"),
        _ => None,
    }
}

fn render_active_tag(ui: &mut Ui, p: &Palette) {
    paint_checkmark(ui, p.green);
    ui.label(RichText::new("Active").size(12.5).strong().color(p.fg));
}

fn speech_model_label(id: &str, language: &str) -> Option<&'static str> {
    use speech_picks::Role;
    match (speech_picks::role(id, language), id) {
        (Some(Role::Everyday), _) => Some("Recommended"),
        (Some(Role::Live), _) => Some("Recommended, shows words while you speak"),
        (Some(Role::Accurate), _) => Some("Fewest mistakes, slower"),
        (None, PARAKEET_ID) => Some("Shows words while you speak"),
        (None, APPLE_SPEECH_ID) => Some("Recommended on macOS"),
        (None, "whisper:ggml-large-v3-turbo-q5_0.bin") if cfg!(target_os = "macos") => Some("Recommended for other languages"),
        _ => None,
    }
}

/// How accurate a model is, and the licence it comes with.
fn speech_model_facts(id: &str, language: &str) -> Option<String> {
    let license = speech_picks::license(id)?;
    Some(match speech_picks::mistakes(id, language) {
        Some(mistakes) => format!("{mistakes}. License: {license}"),
        None => format!("License: {license}"),
    })
}

fn speech_advice_card(ui: &mut Ui, p: &Palette, advice: &speech_picks::Advice) {
    Frame::default()
        .fill(blend(p.surface, p.accent, if p.dark { 0.14 } else { 0.05 }))
        .stroke(Stroke::new(1.0_f32, p.line_soft()))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.add(egui::Label::new(RichText::new(&advice.title).size(13.5).strong().color(p.fg)).wrap());
            for line in &advice.lines {
                ui.add(egui::Label::new(RichText::new(line).size(12.0).color(p.fg)).wrap());
            }
            ui.add(egui::Label::new(RichText::new(speech_picks::source()).size(11.5).color(p.muted)).wrap());
        });
    ui.add_space(10.0);
}

fn modal_model_card(
    ui: &mut Ui,
    p: &Palette,
    active: bool,
    left: impl FnOnce(&mut Ui),
    right: impl FnOnce(&mut Ui),
) {
    let active_fill = blend(p.surface, p.accent, if p.dark { 0.14 } else { 0.05 });
    Frame::default()
        .fill(if active { active_fill } else { p.bg })
        .stroke(Stroke::new(
            if active { 1.3_f32 } else { 1.0_f32 },
            if active { p.accent } else { p.line_soft() },
        ))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if ui.available_width() < 340.0 {
                ui.vertical(|ui| {
                    left(ui);
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        right(ui);
                    });
                });
            } else {
                ui.horizontal_top(|ui| {
                    let right_w = 112.0_f32;
                    let left_w = (ui.available_width() - right_w - 10.0).max(150.0);
                    ui.allocate_ui_with_layout(
                        vec2(left_w, 0.0),
                        Layout::top_down(Align::Min),
                        left,
                    );
                    ui.allocate_ui_with_layout(
                        vec2(right_w, 0.0),
                        Layout::top_down(Align::Max),
                        |ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                            right(ui);
                        },
                    );
                });
            }
        });
    ui.add_space(7.0);
}

#[allow(clippy::too_many_arguments)]
fn render_download_model_row(
    ui: &mut Ui,
    p: &Palette,
    badge_text: &str,
    badge_color: Color32,
    name: &str,
    rec_tag: Option<&str>,
    meta: &str,
    extra_left: impl FnOnce(&mut Ui),
    right: impl FnOnce(&mut Ui),
) {
    let render_left = |ui: &mut Ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 2.0);
            ui.spacing_mut().interact_size.y = 20.0;
            widgets::badge(ui, p, badge_text, Some(badge_color));
            widgets::badge(ui, p, "Downloadable", None);
            ui.label(RichText::new(name).size(13.0).strong().color(p.fg));
            if let Some(r) = rec_tag {
                ui.label(RichText::new(r).size(11.5).strong().color(p.fg));
            }
        });
        ui.add(egui::Label::new(RichText::new(meta).size(12.0).color(p.muted)).wrap());
        extra_left(ui);
    };
    if ui.available_width() < 320.0 {
        ui.vertical(|ui| {
            render_left(ui);
            ui.add_space(6.0);
            ui.horizontal_wrapped(right);
        });
    } else {
        ui.horizontal(|ui| {
            let left_w = (ui.available_width() - 104.0).max(140.0);
            ui.allocate_ui_with_layout(
                vec2(left_w, 0.0),
                Layout::top_down(Align::Min),
                render_left,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), right);
        });
    }
    ui.add_space(4.0);
    widgets::hline_soft(ui, p);
    ui.add_space(4.0);
}

fn render_voice_drilldown(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
    prev_modal: u8,
    opener_id: Id,
) {
    let ctx = ui.ctx().clone();
    if !ctx.memory(|m| m.any_popup_open())
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        state.voice_modal = 0;
        if state.voice_preview_active.is_some() {
            actions.push(UiAction::StopVoicePreview);
        }
        ctx.data_mut(|d| {
            d.insert_temp(Id::new("voice_modal_prev_kind"), 0u8);
            d.remove::<Id>(Id::new("voice_modal_opener_id"));
        });
        restore_settings_focus(&ctx, state, opener_id);
        return;
    }

    let modal_kind = state.voice_modal;
    let focus_ids_key = Id::new(("voice_modal_focus_ids", modal_kind));
    let focus_ids = std::cell::RefCell::new(Vec::<Id>::new());
    let track_focus = |r: egui::Response| -> egui::Response {
        if r.enabled() {
            focus_ids.borrow_mut().push(r.id);
        }
        r
    };
    let title = match modal_kind {
        1 => "Voice recognition model",
        _ => "AI writing model & benchmarks",
    };
    if !is_compact_settings_chrome(view, ui.available_width())
        && render_desktop_breadcrumb(ui, p, "Voice & AI", title, None, false)
    {
        state.voice_modal = 0;
        if state.voice_preview_active.is_some() {
            actions.push(UiAction::StopVoicePreview);
        }
        ctx.data_mut(|d| {
            d.insert_temp(Id::new("voice_modal_prev_kind"), 0u8);
            d.remove::<Id>(Id::new("voice_modal_opener_id"));
        });
        restore_settings_focus(&ctx, state, opener_id);
        return;
    }

    let ms = view.model_status;
    let ai = resolve_active_ai_summary(view);

    let card_resp = Frame::default()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.line_soft()))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(16, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).size(16.0).strong().color(p.fg));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let done_resp = track_focus(widgets::secondary_btn(ui, p, "Done", true));
                    if prev_modal != modal_kind {
                        done_resp.request_focus();
                    }
                    if done_resp.clicked() {
                        state.voice_modal = 0;
                        if state.voice_preview_active.is_some() {
                            actions.push(UiAction::StopVoicePreview);
                        }
                    }
                });
            });
            ui.add_space(6.0);
            widgets::hline_soft(ui, p);
            ui.add_space(10.0);

            match modal_kind {
                // Drill-down 1: Speech Recognition Model Picker + Per-Model Speech Benchmarks
                1 => {
                    ui.scope(|ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(
                                        "Installed speech models work offline on this PC. Downloads need internet access. Benchmark a model to check accuracy and speed.",
                                    )
                                    .size(12.0)
                                    .color(p.muted),
                                )
                                .wrap(),
                            );
                            ui.add_space(8.0);
                            render_transcribe_upgrade_banner(
                                ui,
                                p,
                                ms,
                                state,
                                actions,
                                "speech_modal_transcribe_upgrade",
                            );
                            render_install_progress_banner(ui, p, ms, actions, false);
                            let speech_bench_scope = ms.benchmark_target_kind == "speech";
                            let speech_bench_title = benchmark_banner_title(ms);
                            render_progress_banner(
                                ui,
                                p,
                                ms.benchmark_active && speech_bench_scope,
                                &speech_bench_title,
                                ms.benchmark_progress,
                                &ms.benchmark_stage,
                                ms.benchmark_error.as_deref().filter(|_| speech_bench_scope),
                                UiAction::CancelBenchmark,
                                actions,
                            );
                            let action_busy = ms.install_active || ms.benchmark_active;
                            let fastest = fastest_tested_speech(ms);
                            let language = spoken_language(view);
                            if let Some(advice) = speech_advice(view) {
                                speech_advice_card(ui, p, &advice);
                            }

                            for entry in SPEECH_CATALOG {
                                if cfg!(target_os = "macos") && entry.id == PARAKEET_ID {
                                    continue;
                                }
                                let installed = speech_installed(ms, entry);
                                let active = ms.active_speech_id == entry.id;
                                let installing_this = ms.install_active
                                    && !is_ai_install_kind(&ms.install_kind)
                                    && ms.install_target_id == entry.id;
                                let benching_this = ms.benchmark_active
                                    && ms.benchmark_target_kind == "speech"
                                    && ms.benchmark_target_id == entry.id;
                                let rec = speech_model_label(entry.id, &language);
                                let bench_key = models::benchmark_key_speech(entry.id);
                                let saved_rec = ms.saved_benchmarks.results.get(&bench_key);

                                modal_model_card(
                                    ui,
                                    p,
                                    active,
                                    |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(6.0, 2.0);
                                            ui.label(
                                                RichText::new(entry.name)
                                                    .size(13.5)
                                                    .strong()
                                                    .color(p.fg),
                                            );
                                            let (badge_label, badge_color) = match entry.backend {
                                                models::SpeechBackendKind::BuiltinParakeet
                                                | models::SpeechBackendKind::TranscribeGguf => {
                                                    ("transcribe.cpp", p.accent)
                                                }
                                                models::SpeechBackendKind::MacosNative => match entry.id {
                                                    APPLE_SPEECH_ID => ("Apple Neural Engine", p.green),
                                                    _ => ("Qwen3 Accelerate", p.accent),
                                                },
                                                models::SpeechBackendKind::WhisperCpp => {
                                                    ("whisper.cpp", p.accent)
                                                }
                                            };
                                            widgets::badge(ui, p, badge_label, Some(badge_color));
                                            for (label, color) in [
                                                (rec, p.fg),
                                                ((fastest == Some(entry.id)).then_some("Fastest in your tests"), p.green),
                                            ] {
                                                if let Some(label) = label {
                                                    ui.label(RichText::new(label).size(11.5).strong().color(color));
                                                }
                                            }
                                        });
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(format!(
                                                    "{} ({} MB, {})",
                                                    entry.note, entry.size_mb, entry.ram_note
                                                ))
                                                .size(12.0)
                                                .color(p.muted),
                                            )
                                            .wrap(),
                                        );
                                        if let Some(facts) = speech_model_facts(entry.id, &language) {
                                            ui.add(egui::Label::new(RichText::new(facts).size(12.0).color(p.muted)).wrap());
                                        }
                                        if installed {
                                            ui.add_space(4.0);
                                            render_benchmark_score_strip(
                                                ui,
                                                p,
                                                saved_rec,
                                                "Not benchmarked yet — click Benchmark to measure word accuracy & speed",
                                                view.settings.style,
                                            );
                                        } else if entry.id == APPLE_SPEECH_ID {
                                            ui.add_space(4.0);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(
                                                        "Built into macOS 26+ when bundled via scripts/build-mac.sh.",
                                                    )
                                                    .size(12.0)
                                                    .color(p.muted),
                                                )
                                                .wrap(),
                                            );
                                        } else if entry.id == QWEN3_ASR_ID {
                                            ui.add_space(4.0);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(
                                                        "Optional Apple Silicon runtime — install draftr-qwen3-asr-server and model files to enable.",
                                                    )
                                                    .size(12.0)
                                                    .color(p.muted),
                                                )
                                                .wrap(),
                                            );
                                        }
                                    },
                                    |ui| {
                                        if installing_this {
                                            widgets::badge(
                                                ui,
                                                p,
                                                "Installing...",
                                                Some(p.amber),
                                            );
                                        } else if installed {
                                            if active && speech_needs_repair(view, entry) {
                                                if track_focus(widgets::secondary_btn(ui, p, "Repair", !action_busy))
                                                    .on_hover_text(REPAIR_NOTE)
                                                    .clicked()
                                                {
                                                    actions.push(UiAction::RepairSpeechModel(entry.id.to_owned()));
                                                }
                                            } else if active {
                                                ui.horizontal(|ui| {
                                                    render_active_tag(ui, p);
                                                });
                                            } else if entry.backend
                                                == models::SpeechBackendKind::TranscribeGguf
                                                && !ms.transcribe_v060_ready
                                            {
                                                if ms.transcribe_upgrade_available {
                                                    if track_focus(widgets::secondary_btn(
                                                        ui,
                                                        p,
                                                        "Update engine",
                                                        !action_busy,
                                                    ))
                                                    .clicked()
                                                    {
                                                        actions.push(UiAction::UpgradeTranscribeRuntime);
                                                    }
                                                } else {
                                                    widgets::badge(
                                                        ui,
                                                        p,
                                                        "Needs v0.6.0",
                                                        Some(p.amber),
                                                    )
                                                    .on_hover_text(
                                                        "Your custom speech runtime folder is not v0.6.0 — clear or update transcribe_dir in settings.json.",
                                                    );
                                                }
                                            } else if track_focus(widgets::secondary_btn(
                                                ui,
                                                p,
                                                "Use",
                                                !action_busy,
                                            ))
                                            .clicked()
                                            {
                                                actions.push(UiAction::SelectSpeechModel(
                                                    entry.id.to_owned(),
                                                ));
                                            }
                                            if benching_this {
                                                widgets::badge(
                                                    ui,
                                                    p,
                                                    "Testing...",
                                                    Some(p.accent),
                                                );
                                            } else {
                                                let bench_lbl = if saved_rec.is_some() {
                                                    "Re-test"
                                                } else {
                                                    "Benchmark"
                                                };
                                                let bench_ready = !action_busy
                                                    && (entry.backend
                                                        != models::SpeechBackendKind::TranscribeGguf
                                                        || ms.transcribe_v060_ready);
                                                if track_focus(widgets::ghost_btn(ui, p, bench_lbl, bench_ready))
                                                    .on_hover_text(
                                                        if entry.backend
                                                            == models::SpeechBackendKind::TranscribeGguf
                                                            && !ms.transcribe_v060_ready
                                                        {
                                                            "Update Speech Engine to v0.6.0 before benchmarking this model"
                                                        } else {
                                                            "Synthesizes offline speech clips and scores word accuracy & speed for this model"
                                                        },
                                                    )
                                                    .clicked()
                                                {
                                                    actions.push(UiAction::StartSpeechBenchmark(
                                                        entry.id.to_owned(),
                                                    ));
                                                }
                                            }
                                        } else if entry.id == APPLE_SPEECH_ID {
                                            widgets::badge(
                                                ui,
                                                p,
                                                "macOS 26+",
                                                Some(p.muted),
                                            );
                                        } else if entry.id == QWEN3_ASR_ID {
                                            widgets::badge(
                                                ui,
                                                p,
                                                "Manual setup",
                                                Some(p.muted),
                                            );
                                        } else if entry.backend
                                            == models::SpeechBackendKind::TranscribeGguf
                                            && !ms.transcribe_v060_ready
                                            && !ms.transcribe_upgrade_available
                                        {
                                            widgets::badge(
                                                ui,
                                                p,
                                                "Needs v0.6.0",
                                                Some(p.amber),
                                            )
                                            .on_hover_text(
                                                "Your custom speech runtime folder is not v0.6.0 — clear or update transcribe_dir in settings.json.",
                                            );
                                        } else if track_focus(widgets::secondary_btn(
                                            ui,
                                            p,
                                            "Install",
                                            !action_busy,
                                        ))
                                        .clicked()
                                        {
                                            actions.push(UiAction::InstallSpeechModel(
                                                entry.id.to_owned(),
                                            ));
                                        }
                                    },
                                );
                            }

                            ui.add_space(4.0);
                            widgets::hline_soft(ui, p);
                            ui.add_space(6.0);
                            setting_row(
                                ui,
                                p,
                                "Speech language",
                                Some(if ms.active_speech_id != PARAKEET_ID
                                    && !models::knows_language(&ms.active_speech_id, &crate::storage::normalize_speech_language(&view.settings.speech_language))
                                {
                                    "Your speech model doesn't know this language, so it guesses. Choose another model above."
                                } else {
                                    "Used by multilingual Whisper, Parakeet Ultra, Cohere, and Qwen3 models — English is fastest; Auto-detect runs slower"
                                }),
                                |ui| {
                                    let normalized = crate::storage::normalize_speech_language(
                                        &view.settings.speech_language,
                                    );
                                    let mut lang_sel: &str = normalized.as_str();
                                    let lang_label = crate::storage::SPEECH_LANGUAGE_OPTIONS
                                        .iter()
                                        .find(|&&(code, _)| code == lang_sel)
                                        .map_or(lang_sel, |&(_, lbl)| lbl);
                                    let w = 160.0_f32.min(ui.available_width().max(80.0));
                                    let mut changed = false;
                                    let combo = widgets::bounded_combo(
                                        ui,
                                        "settings_speech_language",
                                        lang_label,
                                        Some(lang_label),
                                        w,
                                        |ui| {
                                            for &(val, label) in crate::storage::SPEECH_LANGUAGE_OPTIONS {
                                                if ui.selectable_value(&mut lang_sel, val, label).changed() {
                                                    changed = true;
                                                }
                                            }
                                        },
                                    );
                                    track_focus(combo.response);
                                    if changed {
                                        actions.push(UiAction::SetSpeechLanguage(
                                            lang_sel.to_owned(),
                                        ));
                                    }
                                },
                            );
                            ui.add_space(4.0);
                            setting_row(
                                ui,
                                p,
                                "Speech runtime",
                                Some("Advanced backend selection override"),
                                |ui| {
                                    let mut choice = view.settings.speech_engine;
                                    let choice_label = choice.label();
                                    #[cfg(target_os = "macos")]
                                    let opts = [
                                        (SpeechChoice::Auto, SpeechChoice::Auto.label()),
                                        (SpeechChoice::AppleSpeech, SpeechChoice::AppleSpeech.label()),
                                        (SpeechChoice::Qwen3Asr, SpeechChoice::Qwen3Asr.label()),
                                        (SpeechChoice::WhisperCli, SpeechChoice::WhisperCli.label()),
                                    ];
                                    #[cfg(not(target_os = "macos"))]
                                    let opts = [
                                        (SpeechChoice::Auto, SpeechChoice::Auto.label()),
                                        (SpeechChoice::Transcribe, SpeechChoice::Transcribe.label()),
                                        (SpeechChoice::WhisperCli, SpeechChoice::WhisperCli.label()),
                                    ];
                                    let w = ui.available_width().clamp(80.0, 160.0);
                                    let mut changed = false;
                                    let combo = widgets::bounded_combo(
                                        ui,
                                        "settings_speech_engine",
                                        choice_label,
                                        Some(choice_label),
                                        w,
                                        |ui| {
                                            for &(val, label) in &opts {
                                                if ui.selectable_value(&mut choice, val, label).changed() {
                                                    changed = true;
                                                }
                                            }
                                        },
                                    );
                                    track_focus(combo.response);
                                    if changed {
                                        actions.push(UiAction::SetSpeechEngine(choice));
                                    }
                                },
                            );
                        });
                }

                // Drill-down 2: AI Writing Models, Grouped Routing, Per-Model Benchmarks & Downloads
                _ => {
                    ui.scope(|ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(
                                        "Cleans up dictation, matches app tone, and runs local transforms. Benchmark models individually or all at once.",
                                    )
                                    .size(12.0)
                                    .color(p.muted),
                                )
                                .wrap(),
                            );
                            ui.add_space(8.0);

                            let any_builtin_installed = !view.installed_local_llm_ids.is_empty()
                                && view.local_llm_status.runtime_installed;
                            let any_ollama_ready = view.ollama_available && !view.models.is_empty();
                            let can_bench_all = (any_builtin_installed || any_ollama_ready)
                                && !ms.install_active
                                && !ms.benchmark_active;

                            // Row 1: View tabs (left) + Batch benchmark / Refresh (right when wide, wrapped cleanly when narrow)
                            if ui.available_width() >= 440.0 {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                    for (tab_idx, lbl) in [(0u8, "Installed"), (1u8, "Download more")] {
                                        if track_focus(pill_toggle_btn(ui, p, lbl, state.voice_ai_tab == tab_idx))
                                            .clicked()
                                        {
                                            state.voice_ai_tab = tab_idx;
                                        }
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                        if track_focus(widgets::icon_action_btn(
                                            ui,
                                            p,
                                            widgets::Icon::Refresh,
                                            "Refresh local models",
                                            !state.models_refreshing,
                                        ))
                                        .clicked()
                                        {
                                            actions.push(UiAction::RefreshModels);
                                        }
                                        if track_focus(widgets::secondary_btn(ui, p, "Benchmark all", can_bench_all))
                                            .on_hover_text("Run dictation cleanup benchmark on every available local model")
                                            .clicked()
                                        {
                                            actions.push(UiAction::StartBenchmark);
                                        }
                                    });
                                });
                            } else {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                    for (tab_idx, lbl) in [(0u8, "Installed"), (1u8, "Download more")] {
                                        if track_focus(pill_toggle_btn(ui, p, lbl, state.voice_ai_tab == tab_idx))
                                            .clicked()
                                        {
                                            state.voice_ai_tab = tab_idx;
                                        }
                                    }
                                    if track_focus(widgets::secondary_btn(ui, p, "Benchmark all", can_bench_all))
                                        .on_hover_text("Run dictation cleanup benchmark on every available local model")
                                        .clicked()
                                    {
                                        actions.push(UiAction::StartBenchmark);
                                    }
                                    if track_focus(widgets::icon_action_btn(
                                        ui,
                                        p,
                                        widgets::Icon::Refresh,
                                        "Refresh local models",
                                        !state.models_refreshing,
                                    ))
                                    .clicked()
                                    {
                                        actions.push(UiAction::RefreshModels);
                                    }
                                });
                            }

                            ui.add_space(6.0);

                            // Row 2: Dedicated Engine Routing Strip
                            Frame::default()
                                .fill(p.bg)
                                .stroke(Stroke::new(1.0_f32, p.line_soft()))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(10, 7))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                        ui.label(
                                            RichText::new("Engine:")
                                                .size(12.0)
                                                .strong()
                                                .color(p.muted),
                                        );
                                        for (backend, lbl) in [
                                            (LocalAiBackend::Auto, "Automatic"),
                                            (LocalAiBackend::BuiltIn, "Built-in"),
                                            (LocalAiBackend::Ollama, "Ollama"),
                                        ] {
                                            let sel = view.settings.local_ai_backend == backend;
                                            if track_focus(pill_toggle_btn(ui, p, lbl, sel)).clicked() && !sel {
                                                actions.push(UiAction::SetLocalAiBackend(backend));
                                            }
                                        }
                                        let route_hint = match view.settings.local_ai_backend {
                                            LocalAiBackend::Auto => "Prefers Built-in AI",
                                            LocalAiBackend::BuiltIn => "Built-in only",
                                            LocalAiBackend::Ollama => "Ollama only",
                                        };
                                        ui.label(
                                            RichText::new(route_hint).size(11.5).color(p.muted),
                                        );
                                    });
                                });

                            if !view.ollama_available && !ai.selected_builtin {
                                ui.add_space(8.0);
                                render_ollama_offline_callout(
                                    ui,
                                    p,
                                    view,
                                    state.models_refreshing,
                                    actions,
                                );
                            }
                            let install_in_ai = is_ai_install_kind(&ms.install_kind);
                            let install_target_visible =
                                modal2_install_target_visible(view, ms, state.voice_ai_tab);
                            let install_fallback_active =
                                ms.install_active && install_in_ai && !install_target_visible;
                            let install_fallback_err = ms
                                .install_error
                                .as_deref()
                                .filter(|s| !s.is_empty() && install_in_ai && !install_target_visible);
                            if install_fallback_active || install_fallback_err.is_some() {
                                let inst_title =
                                    format!("Installing {}", install_target_display_name(ms));
                                render_compact_fallback_progress(
                                    ui,
                                    p,
                                    install_fallback_active,
                                    &inst_title,
                                    ms.install_progress,
                                    &ms.install_stage,
                                    install_fallback_err,
                                    UiAction::CancelModelInstall,
                                    actions,
                                    &track_focus,
                                );
                            }

                            let ai_bench_scope = ms.benchmark_target_kind != "speech";
                            let bench_target_visible =
                                modal2_benchmark_target_visible(view, ms, state.voice_ai_tab);
                            let bench_fallback_active =
                                ms.benchmark_active && ai_bench_scope && !bench_target_visible;
                            let bench_fallback_err = ms
                                .benchmark_error
                                .as_deref()
                                .filter(|s| !s.is_empty() && ai_bench_scope && !bench_target_visible);
                            if bench_fallback_active || bench_fallback_err.is_some() {
                                let ai_bench_title = benchmark_banner_title(ms);
                                render_compact_fallback_progress(
                                    ui,
                                    p,
                                    bench_fallback_active,
                                    &ai_bench_title,
                                    ms.benchmark_progress,
                                    &ms.benchmark_stage,
                                    bench_fallback_err,
                                    UiAction::CancelBenchmark,
                                    actions,
                                    &track_focus,
                                );
                            }
                            ui.add_space(8.0);

                            let action_busy = ms.install_active || ms.benchmark_active;
                            if state.voice_ai_tab == 0 {
                                let top_keys = best_benchmarked_writing(view);
                                let top_label = if top_keys.len() > 1 { "Tied for top score" } else { "Top benchmarked" };
                                let resolved_builtin = resolved_builtin_model_id(view);
                                let mut any_installed = false;

                                if ai.missing_selected {
                                    let missing_msg = if ai.selected_builtin {
                                        format!(
                                            "Selected Built-in model “{}” is not installed. Pick an installed model below or download it in Download more.",
                                            ai.model_label
                                        )
                                    } else if view.models.is_empty() {
                                        "No Ollama model is installed yet. Download a model in Download more or switch to Built-in AI.".to_owned()
                                    } else {
                                        format!(
                                            "Selected Ollama model “{}” is not installed in Ollama. Pick an installed model below or download it in Download more.",
                                            ai.model_label
                                        )
                                    };
                                    Frame::default()
                                        .fill(blend(p.surface, p.amber, 0.12))
                                        .stroke(Stroke::new(1.0_f32, blend(p.surface, p.amber, 0.55)))
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(missing_msg).size(12.0).color(p.fg),
                                                )
                                                .wrap(),
                                            );
                                        });
                                    ui.add_space(8.0);
                                }

                                let installed_builtins: Vec<_> = LOCAL_LLM_CATALOG
                                    .iter()
                                    .filter(|e| view.installed_local_llm_ids.contains(e.id))
                                    .collect();
                                if !installed_builtins.is_empty() {
                                    any_installed = true;
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(8.0, 2.0);
                                        section_overline(ui, p, "Built-in local AI");
                                        ui.label(
                                            RichText::new("Zero setup · 0 MB idle VRAM")
                                                .size(11.5)
                                                .color(p.muted),
                                        );
                                    });
                                    ui.add_space(4.0);
                                    for entry in installed_builtins {
                                        let active =
                                            ai.using_builtin && resolved_builtin == entry.id;
                                        let bench_key = models::benchmark_key_builtin(entry.id);
                                        let is_top = top_keys.contains(&bench_key);
                                        let benching_this = ms.benchmark_active
                                            && ms.benchmark_target_kind == "builtin"
                                            && ms.benchmark_target_id == entry.id;
                                        let saved_rec = ms.saved_benchmarks.results.get(&bench_key);
                                        modal_model_card(
                                            ui,
                                            p,
                                            active,
                                            |ui| {
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.spacing_mut().item_spacing = vec2(6.0, 2.0);
                                                    ui.label(
                                                        RichText::new(entry.name)
                                                            .size(13.5)
                                                            .strong()
                                                            .color(p.fg),
                                                    );
                                                    widgets::badge(
                                                        ui,
                                                        p,
                                                        "Built-in",
                                                        Some(p.green),
                                                    );
                                                    widgets::badge(
                                                        ui,
                                                        p,
                                                        "Ready",
                                                        Some(p.green),
                                                    );
                                                    if is_top {
                                                        ui.label(
                                                            RichText::new(top_label)
                                                                .size(11.5)
                                                                .strong()
                                                                .color(p.green),
                                                        );
                                                    } else if let Some(r) = builtin_rec_tag(entry.id)
                                                    {
                                                        ui.label(
                                                            RichText::new(r)
                                                                .size(11.5)
                                                                .strong()
                                                                .color(p.fg),
                                                        );
                                                    }
                                                });
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(format!(
                                                            "{} (~{} MB GPU active, 0 MB idle, {})",
                                                            entry.note,
                                                            entry.est_vram_mb,
                                                            entry.license
                                                        ))
                                                        .size(12.0)
                                                        .color(p.muted),
                                                    )
                                                    .wrap(),
                                                );
                                                ui.add_space(4.0);
                                                if benching_this {
                                                    render_inline_progress(
                                                        ui,
                                                        p,
                                                        ms.benchmark_progress,
                                                        &ms.benchmark_stage,
                                                    );
                                                } else {
                                                    render_benchmark_score_strip(
                                                        ui,
                                                        p,
                                                        saved_rec,
                                                        "Not benchmarked yet — click Benchmark to test dictation cleanup",
                                                        view.settings.style,
                                                    );
                                                    if !ms.benchmark_active
                                                        && ms.benchmark_target_kind == "builtin"
                                                        && ms.benchmark_target_id == entry.id
                                                    {
                                                        if let Some(err) = ms
                                                            .benchmark_error
                                                            .as_deref()
                                                            .filter(|s| !s.is_empty())
                                                        {
                                                            ui.add_space(3.0);
                                                            ui.add(
                                                                egui::Label::new(
                                                                    RichText::new(err)
                                                                        .size(11.5)
                                                                        .color(p.rec),
                                                                )
                                                                .wrap(),
                                                            );
                                                        }
                                                    }
                                                }
                                            },
                                            |ui| {
                                                if active {
                                                    ui.horizontal(|ui| {
                                                        render_active_tag(ui, p);
                                                    });
                                                } else if track_focus(widgets::secondary_btn(
                                                    ui,
                                                    p,
                                                    "Use",
                                                    !action_busy,
                                                ))
                                                .clicked()
                                                {
                                                    actions.push(UiAction::ActivateAiModel {
                                                        backend: LocalAiBackend::BuiltIn,
                                                        model_id: entry.id.to_owned(),
                                                    });
                                                }
                                                if benching_this {
                                                    if track_focus(compact_cancel_btn(ui, p, true))
                                                        .clicked()
                                                    {
                                                        actions.push(UiAction::CancelBenchmark);
                                                    }
                                                } else {
                                                    let bench_lbl = if saved_rec.is_some() {
                                                        "Re-test"
                                                    } else {
                                                        "Benchmark"
                                                    };
                                                    if track_focus(widgets::ghost_btn(
                                                        ui,
                                                        p,
                                                        bench_lbl,
                                                        !action_busy,
                                                    ))
                                                    .on_hover_text(
                                                        format!("Run {}-case dictation cleanup benchmark on this Built-in model", models::writing_samples()),
                                                    )
                                                    .clicked()
                                                    {
                                                        actions.push(
                                                            UiAction::StartBuiltInBenchmark(
                                                                entry.id.to_owned(),
                                                            ),
                                                        );
                                                    }
                                                }
                                            },
                                        );
                                    }
                                }

                                if !view.models.is_empty()
                                    || (view.ollama_available
                                        && view.settings.local_ai_backend == LocalAiBackend::Ollama)
                                {
                                    if any_installed {
                                        ui.add_space(6.0);
                                    }
                                    if !view.models.is_empty() {
                                        any_installed = true;
                                    }
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(8.0, 2.0);
                                        section_overline(ui, p, "Ollama models");
                                        widgets::badge(
                                            ui,
                                            p,
                                            if view.ollama_available { "Online" } else { "Ollama unavailable" },
                                            Some(if view.ollama_available {
                                                p.green
                                            } else {
                                                p.amber
                                            }),
                                        );
                                    });
                                    if view.models.is_empty() && any_installed {
                                        ui.add_space(2.0);
                                        ui.label(
                                            RichText::new("No models installed")
                                                .size(12.0)
                                                .color(p.muted),
                                        );
                                    }
                                    ui.add_space(4.0);
                                }

                                for m in view.models {
                                    let active = !ai.selected_builtin
                                        && view.ollama_available
                                        && (view.settings.local_model == *m
                                            || find_installed_ollama_model(
                                                std::slice::from_ref(m),
                                                &view.settings.local_model,
                                            )
                                            .is_some());
                                    let bench_key = models::benchmark_key_ollama(m);
                                    let is_top = top_keys.contains(&bench_key);
                                    let is_rec =
                                        m == "qwen3.5:4b" || m.starts_with("qwen3.5:4b:");
                                    let benching_this = ms.benchmark_active
                                        && ms.benchmark_target_kind == "ollama"
                                        && ms.benchmark_target_id == *m;
                                    let saved_rec = ms.saved_benchmarks.results.get(&bench_key);
                                    modal_model_card(
                                        ui,
                                        p,
                                        active,
                                        |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing = vec2(6.0, 2.0);
                                                ui.label(
                                                    RichText::new(m)
                                                        .size(13.5)
                                                        .strong()
                                                        .color(p.fg),
                                                );
                                                widgets::badge(
                                                    ui,
                                                    p,
                                                    if view.ollama_available {
                                                        "Ollama · Ready"
                                                    } else {
                                                        "Ollama unavailable"
                                                    },
                                                    if view.ollama_available {
                                                        Some(p.accent)
                                                    } else {
                                                        Some(p.amber)
                                                    },
                                                );
                                                if is_top {
                                                    ui.label(
                                                        RichText::new(top_label)
                                                            .size(11.5)
                                                            .strong()
                                                            .color(p.green),
                                                    );
                                                } else if is_rec {
                                                    ui.label(
                                                        RichText::new("Recommended for 8 GB GPU")
                                                            .size(11.5)
                                                            .strong()
                                                            .color(p.fg),
                                                    );
                                                }
                                            });
                                            ui.add_space(4.0);
                                            if benching_this {
                                                render_inline_progress(
                                                    ui,
                                                    p,
                                                    ms.benchmark_progress,
                                                    &ms.benchmark_stage,
                                                );
                                            } else {
                                                let empty_hint = if view.ollama_available {
                                                    "Not benchmarked yet — click Benchmark to test dictation cleanup"
                                                } else {
                                                    "Cached on disk — Ollama unavailable until started"
                                                };
                                                render_benchmark_score_strip(
                                                    ui,
                                                    p,
                                                    saved_rec,
                                                    empty_hint,
                                                    view.settings.style,
                                                );
                                                if !ms.benchmark_active
                                                    && ms.benchmark_target_kind == "ollama"
                                                    && ms.benchmark_target_id == *m
                                                {
                                                    if let Some(err) = ms
                                                        .benchmark_error
                                                        .as_deref()
                                                        .filter(|s| !s.is_empty())
                                                    {
                                                        ui.add_space(3.0);
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(err)
                                                                    .size(11.5)
                                                                    .color(p.rec),
                                                            )
                                                            .wrap(),
                                                        );
                                                    }
                                                }
                                            }
                                        },
                                        |ui| {
                                            if active {
                                                ui.horizontal(|ui| {
                                                    render_active_tag(ui, p);
                                                });
                                            } else if track_focus(widgets::secondary_btn(
                                                ui,
                                                p,
                                                "Use",
                                                !action_busy,
                                            ))
                                            .clicked()
                                            {
                                                actions.push(UiAction::ActivateAiModel {
                                                    backend: LocalAiBackend::Ollama,
                                                    model_id: m.clone(),
                                                });
                                            }
                                            if benching_this {
                                                if track_focus(compact_cancel_btn(ui, p, true))
                                                    .clicked()
                                                {
                                                    actions.push(UiAction::CancelBenchmark);
                                                }
                                            } else {
                                                let bench_lbl = if saved_rec.is_some() {
                                                    "Re-test"
                                                } else {
                                                    "Benchmark"
                                                };
                                                let can_bench_one =
                                                    view.ollama_available && !action_busy;
                                                let mut btn = track_focus(widgets::ghost_btn(
                                                    ui,
                                                    p,
                                                    bench_lbl,
                                                    can_bench_one,
                                                ));
                                                btn = if !view.ollama_available {
                                                    btn.on_hover_text(
                                                        "Start Ollama to benchmark this model",
                                                    )
                                                } else {
                                                    btn.on_hover_text(
                                                        format!("Run {}-case dictation cleanup benchmark on this Ollama model", models::writing_samples()),
                                                    )
                                                };
                                                if btn.clicked() {
                                                    actions.push(UiAction::StartOllamaBenchmark(
                                                        m.clone(),
                                                    ));
                                                }
                                            }
                                        },
                                    );
                                }

                                if !any_installed {
                                    let is_ollama_mode =
                                        view.settings.local_ai_backend == LocalAiBackend::Ollama;
                                    let (empty_title, empty_body) = if !view.ollama_available
                                        && is_ollama_mode
                                    {
                                        (
                                            "Ollama unavailable",
                                            "Start Ollama on 127.0.0.1:11434 to check installed models, or switch to Built-in AI.",
                                        )
                                    } else if view.ollama_available && is_ollama_mode {
                                        (
                                            "No models installed",
                                            "Download a local Ollama model below or pull any model tag in Download more.",
                                        )
                                    } else {
                                        (
                                            "No models installed",
                                            "Install the recommended Built-in model (0 MB VRAM idle) or switch to Download more.",
                                        )
                                    };
                                    Frame::default()
                                        .fill(p.bg)
                                        .stroke(Stroke::new(1.0_f32, p.line_soft()))
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(Margin::symmetric(14, 12))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.label(
                                                RichText::new(empty_title)
                                                    .size(13.5)
                                                    .strong()
                                                    .color(p.fg),
                                            );
                                            ui.add_space(4.0);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(empty_body)
                                                        .size(12.0)
                                                        .color(p.muted),
                                                )
                                                .wrap(),
                                            );
                                            ui.add_space(8.0);
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                                if is_ollama_mode && !view.ollama_available {
                                                    if track_focus(widgets::primary_btn(
                                                        ui,
                                                        p,
                                                        "Start Ollama",
                                                        !state.models_refreshing,
                                                    ))
                                                    .clicked()
                                                    {
                                                        actions.push(UiAction::StartOllama);
                                                    }
                                                    if track_focus(widgets::secondary_btn(
                                                        ui,
                                                        p,
                                                        "Refresh Ollama",
                                                        !state.models_refreshing,
                                                    ))
                                                    .clicked()
                                                    {
                                                        actions.push(UiAction::RefreshModels);
                                                    }
                                                    if track_focus(widgets::ghost_btn(
                                                        ui,
                                                        p,
                                                        "Install Qwen 2.5 1.5B (Built-in)",
                                                        !action_busy,
                                                    ))
                                                    .clicked()
                                                    {
                                                        actions.push(UiAction::InstallLocalLlm(
                                                            "qwen2.5-1.5b".into(),
                                                        ));
                                                    }
                                                } else if is_ollama_mode && view.ollama_available {
                                                    if track_focus(widgets::primary_btn(
                                                        ui,
                                                        p,
                                                        "Download Qwen 3.5 2B (Ollama)",
                                                        !action_busy,
                                                    ))
                                                    .clicked()
                                                    {
                                                        actions.push(UiAction::InstallCleanupModel(
                                                            "qwen3.5:2b".into(),
                                                        ));
                                                    }
                                                    if track_focus(widgets::secondary_btn(
                                                        ui,
                                                        p,
                                                        "Pull any model",
                                                        true,
                                                    ))
                                                    .clicked()
                                                    {
                                                        state.voice_ai_tab = 1;
                                                    }
                                                } else if track_focus(widgets::primary_btn(
                                                    ui,
                                                    p,
                                                    "Install Qwen 2.5 1.5B (Recommended)",
                                                    !action_busy,
                                                ))
                                                .clicked()
                                                {
                                                    actions.push(UiAction::InstallLocalLlm(
                                                        "qwen2.5-1.5b".into(),
                                                    ));
                                                }
                                            });
                                        });
                                }
                            } else {
                                let mut any_downloadable = false;
                                for entry in LOCAL_LLM_CATALOG {
                                    if view.installed_local_llm_ids.contains(entry.id) {
                                        continue;
                                    }
                                    any_downloadable = true;
                                    let installing_this = ms.install_active
                                        && ms.install_kind == "local_llm"
                                        && ms.install_target_id == entry.id;
                                    let meta = format!(
                                        "{} MB disk, ~{} MB GPU, {}",
                                        entry.disk_mb, entry.est_vram_mb, entry.license
                                    );
                                    render_download_model_row(
                                        ui,
                                        p,
                                        "Built-in",
                                        p.green,
                                        entry.name,
                                        builtin_rec_tag(entry.id),
                                        &meta,
                                        |ui| {
                                            if installing_this {
                                                ui.add_space(4.0);
                                                render_inline_progress(
                                                    ui,
                                                    p,
                                                    ms.install_progress,
                                                    &ms.install_stage,
                                                );
                                            } else if !ms.install_active
                                                && ms.install_kind == "local_llm"
                                                && ms.install_target_id == entry.id
                                            {
                                                if let Some(err) = ms
                                                    .install_error
                                                    .as_deref()
                                                    .filter(|s| !s.is_empty())
                                                {
                                                    ui.add_space(3.0);
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(err)
                                                                .size(11.5)
                                                                .color(p.rec),
                                                        )
                                                        .wrap(),
                                                    );
                                                }
                                            }
                                        },
                                        |ui| {
                                            if installing_this {
                                                if track_focus(compact_cancel_btn(ui, p, true))
                                                    .clicked()
                                                {
                                                    actions.push(UiAction::CancelModelInstall);
                                                }
                                            } else if track_focus(widgets::secondary_btn(
                                                ui,
                                                p,
                                                "Install",
                                                !action_busy,
                                            ))
                                            .clicked()
                                            {
                                                actions.push(UiAction::InstallLocalLlm(
                                                    entry.id.to_owned(),
                                                ));
                                            }
                                        },
                                    );
                                }
                                for entry in CLEANUP_CATALOG {
                                    if find_installed_ollama_model(view.models, entry.id).is_some()
                                    {
                                        continue;
                                    }
                                    any_downloadable = true;
                                    let downloading_this = ms.install_active
                                        && ms.install_kind == "cleanup"
                                        && ms.install_target_id == entry.id;
                                    let rec = (entry.id == "qwen3.5:4b")
                                        .then_some("Recommended for 8 GB GPU");
                                    let meta = format!("{}, {}", entry.size_gb, entry.vram_note);
                                    render_download_model_row(
                                        ui,
                                        p,
                                        "Ollama",
                                        p.accent,
                                        entry.name,
                                        rec,
                                        &meta,
                                        |ui| {
                                            if downloading_this {
                                                ui.add_space(4.0);
                                                render_inline_progress(
                                                    ui,
                                                    p,
                                                    ms.install_progress,
                                                    &ms.install_stage,
                                                );
                                            } else if !ms.install_active
                                                && ms.install_kind == "cleanup"
                                                && ms.install_target_id == entry.id
                                            {
                                                if let Some(err) = ms
                                                    .install_error
                                                    .as_deref()
                                                    .filter(|s| !s.is_empty())
                                                {
                                                    ui.add_space(3.0);
                                                    ui.add(
                                                        egui::Label::new(
                                                            RichText::new(err)
                                                                .size(11.5)
                                                                .color(p.rec),
                                                        )
                                                        .wrap(),
                                                    );
                                                }
                                            }
                                        },
                                        |ui| {
                                            if downloading_this {
                                                if track_focus(compact_cancel_btn(ui, p, true))
                                                    .clicked()
                                                {
                                                    actions.push(UiAction::CancelModelInstall);
                                                }
                                            } else {
                                                let can_dl = view.ollama_available && !action_busy;
                                                let mut btn = track_focus(widgets::secondary_btn(
                                                    ui,
                                                    p,
                                                    "Download",
                                                    can_dl,
                                                ));
                                                if !view.ollama_available {
                                                    btn = btn.on_hover_text(
                                                        "Start Ollama to download models",
                                                    );
                                                }
                                                if btn.clicked() {
                                                    actions.push(UiAction::InstallCleanupModel(
                                                        entry.id.to_owned(),
                                                    ));
                                                }
                                            }
                                        },
                                    );
                                }
                                if !any_downloadable {
                                    ui.label(
                                        RichText::new(
                                            "All catalog Built-in and Ollama models are already installed.",
                                        )
                                        .size(12.5)
                                        .color(p.muted),
                                    );
                                }
                                ui.add_space(8.0);
                                Frame::default()
                                    .fill(p.bg)
                                    .stroke(Stroke::new(1.0_f32, p.line_soft()))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(8.0, 2.0);
                                            ui.label(
                                                RichText::new("Pull any Ollama model")
                                                    .size(13.0)
                                                    .strong()
                                                    .color(p.fg),
                                            );
                                            ui.label(
                                                RichText::new(
                                                    "Enter any model tag from ollama.com/library",
                                                )
                                                .size(11.5)
                                                .color(p.muted),
                                            );
                                        });
                                        ui.add_space(6.0);
                                        let can_submit = view.ollama_available
                                            && !action_busy
                                            && !state.custom_ollama_model_input.trim().is_empty();
                                        let mut trigger_pull = false;
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                            let input_w = (ui.available_width() - 100.0)
                                                .clamp(150.0, 280.0);
                                            let resp = ui.add(
                                                TextEdit::singleline(
                                                    &mut state.custom_ollama_model_input,
                                                )
                                                .id(Id::new("settings_custom_ollama_model_input"))
                                                .desired_width(input_w)
                                                .hint_text("e.g. llama3.2:3b, qwen2.5:3b, gemma3:4b")
                                                .font(egui::TextStyle::Body),
                                            );
                                            if resp.changed() {
                                                state.custom_ollama_model_error = None;
                                            }
                                            if resp.has_focus()
                                                && ui.input(|i| i.key_pressed(Key::Enter))
                                                && can_submit
                                            {
                                                trigger_pull = true;
                                            }
                                            let mut pull_btn = track_focus(widgets::secondary_btn(
                                                ui,
                                                p,
                                                "Pull",
                                                can_submit,
                                            ));
                                            if !view.ollama_available {
                                                pull_btn = pull_btn.on_hover_text(
                                                    "Start Ollama to pull models",
                                                );
                                            }
                                            if pull_btn.clicked() {
                                                trigger_pull = true;
                                            }
                                        });
                                        if trigger_pull {
                                            match models::validate_ollama_model_id(
                                                &state.custom_ollama_model_input,
                                            ) {
                                                Ok(valid) => {
                                                    state.custom_ollama_model_error = None;
                                                    actions.push(UiAction::InstallCleanupModel(
                                                        valid,
                                                    ));
                                                }
                                                Err(err) => {
                                                    state.custom_ollama_model_error = Some(err);
                                                }
                                            }
                                        }
                                        if !view.ollama_available {
                                            ui.add_space(6.0);
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                                                if track_focus(widgets::secondary_btn(
                                                    ui,
                                                    p,
                                                    "Start Ollama",
                                                    !state.models_refreshing,
                                                ))
                                                .clicked()
                                                {
                                                    actions.push(UiAction::StartOllama);
                                                }
                                                ui.label(
                                                    RichText::new(
                                                        "Start Ollama to pull custom models",
                                                    )
                                                    .size(11.5)
                                                    .color(p.muted),
                                                );
                                            });
                                        }
                                        if let Some(err) =
                                            state.custom_ollama_model_error.as_deref()
                                        {
                                            ui.add_space(4.0);
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(err).size(11.5).color(p.rec),
                                                )
                                                .wrap(),
                                            );
                                        }
                                    });
                            }
                        });
                }

            }
        });

    let target_key = if modal_kind == 1 {
        "voice_ai.speech_models"
    } else {
        "voice_ai.ai_models"
    };
    maybe_highlight_search_target(ui, p, state, target_key, card_resp.response.rect);

    let ids_vec = focus_ids.into_inner();
    ctx.data_mut(|d| {
        d.insert_temp(focus_ids_key, ids_vec);
        if state.voice_modal == 0 {
            d.insert_temp(Id::new("voice_modal_prev_kind"), 0u8);
            d.remove::<Id>(Id::new("voice_modal_opener_id"));
        } else {
            d.insert_temp(Id::new("voice_modal_prev_kind"), modal_kind);
        }
    });
    if state.voice_modal == 0 {
        restore_settings_focus(&ctx, state, opener_id);
    }
}

// ---------------------------------------------------------------------------
// Section 3: Appearance
// ---------------------------------------------------------------------------

fn filtered_themes(filter: crate::ui::ThemeFilter) -> Vec<ThemeId> {
    ThemeId::CURATED
        .iter()
        .copied()
        .filter(|t| {
            let is_dark = t.palette().dark;
            match filter {
                crate::ui::ThemeFilter::All => true,
                crate::ui::ThemeFilter::Dark => is_dark,
                crate::ui::ThemeFilter::Light => !is_dark,
            }
        })
        .collect()
}

fn theme_filter_button_label(flt: crate::ui::ThemeFilter) -> String {
    let n = filtered_themes(flt).len();
    match flt {
        crate::ui::ThemeFilter::All => format!("All themes ({n})"),
        crate::ui::ThemeFilter::Dark => format!("Dark themes ({n})"),
        crate::ui::ThemeFilter::Light => format!("Light themes ({n})"),
    }
}

fn theme_filter_pool_label(flt: crate::ui::ThemeFilter) -> String {
    let n = filtered_themes(flt).len();
    match flt {
        crate::ui::ThemeFilter::All => format!("{n} themes"),
        crate::ui::ThemeFilter::Dark => format!("{n} dark"),
        crate::ui::ThemeFilter::Light => format!("{n} light"),
    }
}

fn next_shuffled_theme(current: ThemeId, pool: &[ThemeId], seed: usize) -> ThemeId {
    if pool.is_empty() {
        return current;
    }
    if pool.len() == 1 {
        return pool[0];
    }
    if let Some(cur_pos) = pool.iter().position(|&t| t == current) {
        let step = 1 + (seed % (pool.len() - 1));
        pool[(cur_pos + step) % pool.len()]
    } else {
        pool[seed % pool.len()]
    }
}

pub(crate) fn render_appearance(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let style_sc = ui.scope(|ui| super::style_picker::render(ui, p, view.settings, actions));
    maybe_highlight_search_target(ui, p, state, "appearance.style", style_sc.response.rect);
    view.tour_registry.track("settings.look", &style_sc.response);
    ui.add_space(12.0);

    // Color scheme card (Curated 8 Tactile 3D Studio Themes: 4 Dark + 4 Light)
    let all_themes = ThemeId::CURATED;
    let total = all_themes.len();
    let eff_theme = view.settings.effective_theme();
    let cur_pos = all_themes.iter().position(|&t| t == eff_theme);
    let cur_idx = cur_pos.unwrap_or(0);
    let pool = filtered_themes(state.theme_filter);
    let pool_idx = pool.iter().position(|&t| t == eff_theme);
    let theme_badge = if view.settings.is_high_contrast() {
        "High contrast · Accessibility".to_owned()
    } else {
        match cur_pos {
            Some(i) => format!("{} · {}/{}", eff_theme.label(), i + 1, total),
            None => format!("{} · Legacy", eff_theme.label()),
        }
    };
    let theme_sc = ui.scope(|ui| {
        widgets::frame_titled_help(
            ui,
            p,
            "Color scheme",
            Some(&theme_badge),
            Some("4 Dark and 4 Light tactile 3D studio themes. High contrast lives under Display & Privacy."),
            false,
            |ui| {
                // Filter symbol row: All (HalfCircle) / Dark (Moon) / Light (Sun)
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (flt, icon) in [
                        (crate::ui::ThemeFilter::All, widgets::Icon::HalfCircle),
                        (crate::ui::ThemeFilter::Dark, widgets::Icon::Moon),
                        (crate::ui::ThemeFilter::Light, widgets::Icon::Sun),
                    ] {
                        let label = theme_filter_button_label(flt);
                        let sel = state.theme_filter == flt;
                        if widgets::icon_toggle_btn(ui, p, icon, &label, sel, vec2(28.0, 28.0)).clicked() {
                            state.theme_filter = flt;
                        }
                    }
                    ui.add_space(4.0);
                    let pool_lbl = theme_filter_pool_label(state.theme_filter);
                    ui.label(RichText::new(pool_lbl).size(11.5).color(p.muted));
                });

                ui.add_space(8.0);

                // Slim Active Compact Deck bar
                let cur_pal = eff_theme.palette();
                let mode_tag = if cur_pal.dark { "Dark" } else { "Light" };
                let meta_line = format!("{mode_tag} · {}", eff_theme.subtitle());

                Frame::default()
                    .fill(p.bg)
                    .stroke(Stroke::new(1.0_f32, p.line_soft()))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        let inner_w = ui.available_width().max(180.0);
                        ui.set_width(inner_w);
                        let btns_w = 4.0 * 30.0 + 3.0 * 6.0;
                        let stack_deck_actions = inner_w < 260.0;
                        let mut toggle_deck_expanded = false;
                        let deck_expanded = !state.theme_deck_collapsed;
                        let mut render_deck_actions = |ui: &mut Ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if widgets::icon_action_btn(
                                ui,
                                p,
                                widgets::Icon::ChevronLeft,
                                "Previous color scheme",
                                !pool.is_empty(),
                            )
                            .clicked()
                            {
                                let next_t = match pool_idx {
                                    Some(i) => pool[(i + pool.len() - 1) % pool.len()],
                                    None => pool[pool.len() - 1],
                                };
                                actions.push(UiAction::SetTheme(next_t));
                            }
                            if widgets::icon_action_btn(
                                ui,
                                p,
                                widgets::Icon::ChevronRight,
                                "Next color scheme",
                                !pool.is_empty(),
                            )
                            .clicked()
                            {
                                let next_t = match pool_idx {
                                    Some(i) => pool[(i + 1) % pool.len()],
                                    None => pool[0],
                                };
                                actions.push(UiAction::SetTheme(next_t));
                            }
                            if widgets::icon_action_btn(
                                ui,
                                p,
                                widgets::Icon::Shuffle,
                                "Shuffle color scheme",
                                pool.len() > 1,
                            )
                            .clicked()
                            {
                                let seed_key = Id::new("theme_shuffle_seq");
                                let seq = ui.ctx().data_mut(|d| {
                                    let n = d.get_temp::<usize>(seed_key).unwrap_or(0);
                                    d.insert_temp(seed_key, n.wrapping_add(1));
                                    n
                                });
                                let picked = next_shuffled_theme(
                                    view.settings.theme,
                                    &pool,
                                    seq.wrapping_add(cur_idx * 5 + 3),
                                );
                                actions.push(UiAction::SetTheme(picked));
                            }
                            let grid_lbl = if deck_expanded {
                                format!("Hide all {total} Shader Jewels")
                            } else {
                                format!("Show all {total} Shader Jewels")
                            };
                            if widgets::icon_toggle_btn(
                                ui,
                                p,
                                widgets::Icon::Grid,
                                &grid_lbl,
                                deck_expanded,
                                vec2(28.0, 28.0),
                            )
                            .clicked()
                            {
                                toggle_deck_expanded = true;
                            }
                        };
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let (j_rect, j_resp) = ui.allocate_exact_size(vec2(42.0, 42.0), Sense::click());
                            j_resp.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    true,
                                    format!("{} · Toggle all Shader Jewels", eff_theme.label()),
                                )
                            });
                            widgets::paint_shader_jewel(
                                ui.painter(),
                                j_rect,
                                eff_theme,
                                true,
                                j_resp.hovered(),
                                p,
                            );
                            if j_resp.has_focus() {
                                ui.painter().rect_stroke(
                                    j_rect.expand(2.0),
                                    CornerRadius::same(9),
                                    Stroke::new(2.0_f32, p.accent),
                                    StrokeKind::Outside,
                                );
                            }
                            if j_resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text(format!("{} · Toggle all Shader Jewels", eff_theme.label()))
                                .clicked()
                            {
                                state.theme_deck_collapsed = !state.theme_deck_collapsed;
                            }

                            let info_w = if stack_deck_actions {
                                (inner_w - 42.0 - 10.0).max(80.0)
                            } else {
                                (inner_w - 42.0 - btns_w - 18.0).max(60.0)
                            };
                            ui.allocate_ui_with_layout(
                                vec2(info_w, 42.0),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.add_space(3.0);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(eff_theme.label())
                                                .size(13.5)
                                                .strong()
                                                .color(p.fg),
                                        )
                                        .truncate(),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(meta_line).size(11.5).color(p.muted),
                                        )
                                        .truncate(),
                                    );
                                },
                            );

                            if !stack_deck_actions {
                                render_deck_actions(ui);
                            }
                        });
                        if stack_deck_actions {
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                render_deck_actions(ui);
                            });
                        }
                        if toggle_deck_expanded {
                            state.theme_deck_collapsed = !state.theme_deck_collapsed;
                        }
                    });

                // 4×2 3D Shader Jewel gallery (expanded by default: 4 Dark on Row 1, 4 Light on Row 2)
                if !state.theme_deck_collapsed {
                    ui.add_space(10.0);
                    let avail = ui.available_width();
                    let gap = 8.0_f32;
                    let cols = if avail >= 210.0 { 4 } else { 2 };
                    let tile_w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32)
                        .floor()
                        .clamp(44.0, 96.0);
                    let tile_h = (tile_w * 0.68).clamp(40.0, 62.0);
                    for row in pool.chunks(cols) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for &theme in row {
                                let selected = theme == eff_theme;
                                let (rect, resp) =
                                    ui.allocate_exact_size(vec2(tile_w, tile_h), Sense::click());
                                let mode = if theme.palette().dark { "Dark" } else { "Light" };
                                resp.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        true,
                                        format!("{} ({mode})", theme.label()),
                                    )
                                });
                                widgets::paint_shader_jewel(
                                    ui.painter(),
                                    rect,
                                    theme,
                                    selected,
                                    resp.hovered(),
                                    p,
                                );
                                if resp.has_focus() {
                                    ui.painter().rect_stroke(
                                        rect.expand(2.0),
                                        CornerRadius::same(9),
                                        Stroke::new(2.0_f32, p.accent),
                                        StrokeKind::Outside,
                                    );
                                }
                                let tip = format!("{}\n{mode} · {}", theme.label(), theme.subtitle());
                                if resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(tip)
                                    .clicked()
                                {
                                    actions.push(UiAction::SetTheme(theme));
                                }
                            }
                        });
                        ui.add_space(gap);
                    }
                }
            },
        );
    });
    view.tour_registry.track("settings.theme_deck", &theme_sc.response);
    maybe_highlight_search_target(ui, p, state, "appearance.theme", theme_sc.response.rect);

    ui.add_space(12.0);

    // Layout card
    let layout_badge = if view.settings.dictation_only {
        "Top bar"
    } else {
        view.settings.layout.label()
    };
    let layout_sc = ui.scope(|ui| {
    widgets::frame_titled(
        ui,
        p,
        "Layout",
        Some(layout_badge),
        false,
        |ui| {
        ui.add_space(4.0);
        if view.settings.dictation_only {
            ui.add(
                egui::Label::new(
                    RichText::new("Dictation Only uses a streamlined top bar. Switch to Full Workspace to pick Sidebar, Writer's desk, or Compact layouts.")
                        .size(13.0)
                        .color(p.muted),
                )
                .wrap(),
            );
            ui.add_space(10.0);
            if widgets::secondary_btn(ui, p, "Switch to Full Workspace", true).clicked() {
                actions.push(UiAction::SetDictationOnly(false));
            }
        } else {
            let avail = ui.available_width();
            if avail >= 480.0 {
                let gap = 10.0;
                let tile_w = ((avail - gap * 2.0) / 3.0).floor().max(130.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for layout in LayoutId::ALL {
                        let selected = layout == view.settings.layout;
                        if widgets::layout_tile(ui, p, layout, selected, tile_w).clicked() {
                            actions.push(UiAction::SetLayout(layout));
                        }
                    }
                });
            } else {
                for layout in LayoutId::ALL {
                    let selected = layout == view.settings.layout;
                    if widgets::layout_tile(ui, p, layout, selected, avail).clicked() {
                        actions.push(UiAction::SetLayout(layout));
                    }
                    ui.add_space(8.0);
                }
            }
        }
    });
    });
    maybe_highlight_search_target(ui, p, state, "appearance.layout", layout_sc.response.rect);

    ui.add_space(12.0);

    // Text size / Zoom + Screen-share privacy, Creator Mode & Sidebar default
    let priv_sc = ui.scope(|ui| {
    widgets::frame_titled(ui, p, "Display & Privacy", None, false, |ui| {
        let applied_zoom = view.settings.zoom.clamp(0.85, 1.60);
        setting_row(
            ui,
            p,
            "Text size / Zoom",
            Some("Scale interface text and controls across Draftr."),
            |ui| {
                let mut zoom = state.zoom_draft.unwrap_or(applied_zoom).clamp(0.85, 1.60);
                let previewing = state.zoom_draft.is_some();
                let can_reset = (zoom - 1.0).abs() > 0.005 || (applied_zoom - 1.0).abs() > 0.005;
                let pct = format!("{}%", (zoom * 100.0).round() as i32);
                compact_slider_scope(ui, p, |ui| {
                    if compact_reset_btn(ui, p, can_reset).clicked() {
                        state.zoom_draft = None;
                        actions.push(UiAction::SetZoom(1.0));
                    }
                    let slider = Slider::new(&mut zoom, 0.85..=1.60)
                        .step_by(0.05)
                        .show_value(false)
                        .trailing_fill(true);
                    let resp = ui.add(slider);
                    compact_readout_pill(ui, p, &pct, previewing);
                    if let Some(committed) = slider_commit_on_release(
                        ui,
                        &resp,
                        zoom,
                        &mut state.zoom_draft,
                        applied_zoom,
                        |a, b| (a - b).abs() > 0.001,
                    ) {
                        actions.push(UiAction::SetZoom(committed));
                    }
                });
            },
        );
        if let Some(preview) = state.zoom_draft {
            render_zoom_preview_strip(ui, p, preview, applied_zoom);
        }

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        let mut high_contrast = view.settings.is_high_contrast();
        if setting_toggle_row(
            ui,
            p,
            "High contrast mode",
            Some("Maximum WCAG AAA pure-black contrast across Draftr and the floating Lantern while remembering your chosen theme."),
            &mut high_contrast,
        ) {
            actions.push(UiAction::SetHighContrast(high_contrast));
        }

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        let mut exclude = view.settings.exclude_from_capture;
        if setting_toggle_row(
            ui,
            p,
            "Hide Draftr & Lantern in screen shares",
            Some("Excludes the main window and floating Lantern card from OBS, Zoom, Teams, and Meet screen captures."),
            &mut exclude,
        ) {
            actions.push(UiAction::SetExcludeFromCapture(exclude));
        }

        if !view.settings.dictation_only {
            ui.add_space(8.0);
            widgets::hline_soft(ui, p);
            ui.add_space(8.0);

            let mut sidebar_collapsed = view.settings.sidebar_collapsed;
            if setting_toggle_row(
                ui,
                p,
                "Default Sidebar collapsed",
                Some("Keep the left navigation rail in compact icon mode to maximize canvas width (toggle anytime with Ctrl+B)."),
                &mut sidebar_collapsed,
            ) {
                actions.push(UiAction::SetSidebarCollapsed(sidebar_collapsed));
            }
        }
    });
    });
    maybe_highlight_search_target(ui, p, state, "appearance.privacy", priv_sc.response.rect);

    ui.add_space(12.0);

    // Lantern voice animation picker with live preview
    let cur_style = view.settings.lantern_style;
    let style_badge = format!(
        "{} · {}/{}",
        cur_style.label(),
        cur_style.index() + 1,
        LanternStyle::ALL.len()
    );
    let lantern_sc = ui.scope(|ui| {
    widgets::frame_titled(
        ui,
        p,
        "Lantern voice animation",
        Some(&style_badge),
        false,
        |ui| {
            if view.settings.effective_look() != crate::look_style::Look::Original {
                ui.label(
                    egui::RichText::new("For Original's floating bar. The style you're using now has its own.")
                        .size(12.5)
                        .color(p.muted),
                );
                ui.add_space(8.0);
            }
            let (energy, now_t, animated) = lantern_preview_step(ui, state, cur_style);

            let mut selected = cur_style;
            let mut style_changed = false;
            let mut click_step: isize = 0;
            let mut preview_rect = egui::Rect::NOTHING;
            let mut picker_rect = egui::Rect::NOTHING;
            let opts: Vec<(LanternStyle, &str)> = LanternStyle::ALL
                .into_iter()
                .map(|st| (st, st.label()))
                .collect();
            let pal = VoicePalette::from_theme(p);
            let avail = ui.available_width();

            let draw_preview = |ui: &mut Ui,
                                state: &mut SettingsUiState,
                                selected: LanternStyle,
                                click_step: &mut isize,
                                preview_rect: &mut egui::Rect| {
                let id = ui.make_persistent_id("settings_lantern_preview_btn");
                let (_, rect) = ui.allocate_space(vec2(84.0, 84.0));
                let resp = ui.interact(rect, id, Sense::click());
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        ui.is_enabled(),
                        "Next voice style",
                    )
                });
                state.lantern_preview.draw(
                    ui.painter(),
                    rect.center(),
                    84.0,
                    selected,
                    energy,
                    now_t as f32,
                    animated,
                    &pal,
                );
                if resp.hovered() || resp.has_focus() {
                    ui.painter().rect_stroke(
                        rect.shrink(2.0),
                        CornerRadius::same(18),
                        Stroke::new(1.2_f32, p.accent),
                        StrokeKind::Inside,
                    );
                }
                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Click or scroll to cycle voice styles")
                    .clicked()
                {
                    *click_step += 1;
                }
                *preview_rect = rect;
            };

            let mut draw_controls = |ui: &mut Ui,
                                     selected: &mut LanternStyle,
                                     width: f32,
                                     click_step: &mut isize,
                                     picker_rect: &mut egui::Rect| {
                ui.label(
                    RichText::new("Voice indicator style")
                        .size(13.0)
                        .strong()
                        .color(p.fg),
                );
                ui.add_space(4.0);
                let row_resp = ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let btn_h = ui.spacing().interact_size.y.max(28.0);
                    let btn_size = vec2(30.0, btn_h);
                    let arrows_w = btn_size.x * 2.0 + 6.0 * 2.0;
                    let combo_w = (width - arrows_w).clamp(80.0, 280.0);
                    let tip = format!("{} — scroll to cycle", selected.label());
                    widgets::bounded_combo(
                        ui,
                        "settings_lantern_style",
                        selected.label(),
                        Some(&tip),
                        combo_w,
                        |ui| {
                            for &(val, label) in &opts {
                                if ui.selectable_value(selected, val, label).changed() {
                                    style_changed = true;
                                }
                            }
                        },
                    );
                    if lantern_stepper_btn(
                        ui,
                        p,
                        "lantern_style_prev",
                        false,
                        btn_size,
                        "Previous voice style",
                    )
                    .clicked()
                    {
                        *click_step -= 1;
                    }
                    if lantern_stepper_btn(
                        ui,
                        p,
                        "lantern_style_next",
                        true,
                        btn_size,
                        "Next voice style",
                    )
                    .clicked()
                    {
                        *click_step += 1;
                    }
                });
                *picker_rect = row_resp.response.rect;
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(selected.description())
                            .size(12.0)
                            .color(p.muted),
                    )
                    .wrap(),
                );
            };

            if avail >= 400.0 {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    draw_preview(ui, state, selected, &mut click_step, &mut preview_rect);
                    let rest_w = (ui.available_width()).max(170.0);
                    ui.vertical(|ui| {
                        ui.set_width(rest_w);
                        draw_controls(ui, &mut selected, rest_w, &mut click_step, &mut picker_rect);
                    });
                });
            } else {
                ui.vertical(|ui| {
                    draw_preview(ui, state, selected, &mut click_step, &mut preview_rect);
                    ui.add_space(8.0);
                    draw_controls(ui, &mut selected, avail, &mut click_step, &mut picker_rect);
                });
            }

            let in_zone =
                ui.rect_contains_pointer(preview_rect) || ui.rect_contains_pointer(picker_rect);
            let wheel_step = lantern_wheel_step(ui, state, in_zone, now_t);

            let total_step = click_step + wheel_step;
            if total_step != 0 {
                selected = selected.step(total_step);
                style_changed = true;
            }

            if style_changed {
                state.lantern_preview.reset();
                actions.push(UiAction::SetLanternStyle(selected));
                ui.ctx().request_repaint();
            }
        },
    );
    });
    maybe_highlight_search_target(ui, p, state, "appearance.lantern", lantern_sc.response.rect);
}

fn lantern_stepper_btn(
    ui: &mut Ui,
    p: &Palette,
    id_salt: &str,
    next: bool,
    size: egui::Vec2,
    tooltip: &str,
) -> egui::Response {
    let id = ui.make_persistent_id(id_salt);
    let (_, rect) = ui.allocate_space(size);
    let resp = ui.interact(rect, id, Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), tooltip)
    });
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered() || resp.has_focus();
        let active = resp.is_pointer_button_down_on();
        let fill = if active {
            blend(p.surface2, p.accent, 0.20)
        } else if hovered {
            blend(p.surface2, p.fg, 0.06)
        } else {
            p.surface2
        };
        let stroke_col = if hovered { p.accent } else { p.line_soft() };
        ui.painter().rect(
            rect,
            CornerRadius::same(6),
            fill,
            Stroke::new(1.0_f32, stroke_col),
            StrokeKind::Inside,
        );
        widgets::draw_icon(
            ui.painter(),
            rect.shrink(5.0),
            if next {
                widgets::Icon::ChevronRight
            } else {
                widgets::Icon::ChevronLeft
            },
            p.fg,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

/// Moves the voice animation's preview as if someone were talking, without opening the microphone.
/// Gives how loud that is, the time, and whether things may move.
fn lantern_preview_step(ui: &Ui, state: &mut SettingsUiState, style: LanternStyle) -> (f32, f64, bool) {
    let animated = crate::lantern::animations_enabled();
    let now_t = ui.input(|i| i.time);
    let dt = if state.lantern_preview_t > 0.0 {
        (now_t - state.lantern_preview_t).clamp(0.0, 0.05) as f32
    } else {
        0.016
    };
    state.lantern_preview_t = now_t;

    let cycle = now_t % 3.4;
    let energy = if cycle < 2.1 {
        let syl = 0.5 + 0.5 * ((now_t * 13.5).sin() as f32);
        (0.28 + 0.62 * syl).clamp(0.0, 1.0)
    } else {
        0.0
    };
    state
        .lantern_preview
        .step(style, energy, dt, animated);
    if animated && crate::ui::main_window_visible(ui.ctx()) {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
    (energy, now_t, animated)
}

/// How many voice animations the mouse wheel moves, while the mouse is over the preview.
fn lantern_wheel_step(ui: &Ui, state: &mut SettingsUiState, in_zone: bool, now_t: f64) -> isize {
    let popup_open = ui.memory(|m| m.any_popup_open());
    let (wheel_events, raw_scroll_y, smooth_scroll_y) = ui.input(|i| {
        let events: Vec<(egui::MouseWheelUnit, egui::Vec2, Modifiers)> = i
            .events
            .iter()
            .filter_map(|ev| match ev {
                Event::MouseWheel {
                    unit,
                    delta,
                    modifiers,
                } => Some((*unit, *delta, *modifiers)),
                _ => None,
            })
            .collect();
        (events, i.raw_scroll_delta.y, i.smooth_scroll_delta.y)
    });
    let (wheel_step, consume_scroll) = process_lantern_wheel(
        in_zone,
        popup_open,
        now_t,
        &wheel_events,
        raw_scroll_y,
        smooth_scroll_y,
        &mut state.lantern_scroll_accum,
        &mut state.lantern_page_scroll_until,
        &mut state.lantern_wheel_suppress_until,
    );
    if consume_scroll {
        ui.ctx().input_mut(|i| {
            i.smooth_scroll_delta = egui::Vec2::ZERO;
        });
    }
    wheel_step
}

#[allow(clippy::too_many_arguments)]
fn process_lantern_wheel(
    in_zone: bool,
    popup_open: bool,
    now_t: f64,
    wheel_events: &[(egui::MouseWheelUnit, egui::Vec2, Modifiers)],
    raw_scroll_y: f32,
    smooth_scroll_y: f32,
    scroll_accum: &mut f32,
    page_scroll_until: &mut f64,
    suppress_until: &mut f64,
) -> (isize, bool) {
    const GUARD_SECS: f64 = 0.25;
    const POINT_THRESHOLD: f32 = 24.0;

    if popup_open {
        *scroll_accum = 0.0;
        return (0, false);
    }

    if !in_zone {
        if raw_scroll_y.abs() > 0.01 {
            *suppress_until = 0.0;
            *page_scroll_until = now_t + GUARD_SECS;
            *scroll_accum = 0.0;
            return (0, false);
        }
        if now_t < *suppress_until {
            *scroll_accum = 0.0;
            return (0, true);
        }
        if smooth_scroll_y.abs() > 0.5 {
            *page_scroll_until = now_t + GUARD_SECS;
        }
        *scroll_accum = 0.0;
        return (0, false);
    }

    if now_t < *page_scroll_until {
        if raw_scroll_y.abs() > 0.01 || smooth_scroll_y.abs() > 0.5 {
            *page_scroll_until = now_t + GUARD_SECS;
        }
        *scroll_accum = 0.0;
        return (0, false);
    }

    let mut step: isize = 0;
    for &(unit, delta, mods) in wheel_events {
        if mods.ctrl || mods.mac_cmd || mods.command {
            continue;
        }
        match unit {
            egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => {
                if delta.y < 0.0 {
                    step += 1;
                } else if delta.y > 0.0 {
                    step -= 1;
                }
                *scroll_accum = 0.0;
            }
            egui::MouseWheelUnit::Point => {
                *scroll_accum += delta.y;
                while *scroll_accum <= -POINT_THRESHOLD {
                    step += 1;
                    *scroll_accum += POINT_THRESHOLD;
                }
                while *scroll_accum >= POINT_THRESHOLD {
                    step -= 1;
                    *scroll_accum -= POINT_THRESHOLD;
                }
            }
        }
    }

    if step != 0 {
        *suppress_until = now_t + GUARD_SECS;
    }

    (step, true)
}

// ---------------------------------------------------------------------------
// Section 5: Prompt Lab
// ---------------------------------------------------------------------------

fn render_prompt_lab(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let sc = ui.scope(|ui| {
        let avail_w = ui.available_width();
        if avail_w >= WORKBENCH_TWO_COL_MIN_W {
            workbench_two_col(
                ui,
                avail_w,
                state,
                actions,
                |ui, _state, actions| render_prompt_lab_targets_card(ui, p, view, actions),
                |ui, state, actions| render_prompt_lab_cloud_card(ui, p, view, state, actions),
            );
        } else {
            render_prompt_lab_targets_card(ui, p, view, actions);
            ui.add_space(12.0);
            render_prompt_lab_cloud_card(ui, p, view, state, actions);
        }
    });
    maybe_highlight_search_target(ui, p, state, "prompt_lab.main", sc.response.rect);
}

fn render_prompt_lab_targets_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    actions: &mut Vec<UiAction>,
) {
    widgets::frame_titled(ui, p, "Target & AI providers", None, false, |ui| {
        setting_row(
            ui,
            p,
            "Default prompt target",
            Some("Tailor engineered prompts for coding agents or general AI."),
            |ui| {
                let mut target = view.settings.prompt_target;
                let opts = [
                    (PromptTarget::Auto, PromptTarget::Auto.label()),
                    (PromptTarget::ClaudeCode, PromptTarget::ClaudeCode.label()),
                    (PromptTarget::General, PromptTarget::General.label()),
                ];
                let _sel_lbl = target.label();
                if widgets::styled_combo(
                    ui,
                    "settings_prompt_target",
                    &mut target,
                    _sel_lbl,
                    185.0,
                    &opts,
                ) {
                    actions.push(UiAction::SetPromptTarget(target));
                }
            },
        );

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        let provider_opts: Vec<(PromptProvider, &str)> = PromptProvider::ALL
            .iter()
            .map(|&prov| (prov, prov.label()))
            .collect();

        setting_status_row(
            ui,
            p,
            "Writing AI",
            if view.settings.prompt_engine == PromptProvider::Local {
                "Requires a local model."
            } else {
                "Sends text to this provider. Charges may apply."
            },
            Some("Provider that drafts and rewrites prompts in Prompt Lab."),
            |ui| {
                let mut prov = view.settings.prompt_engine;
                let _sel_lbl = prov.label();
                if widgets::styled_combo(
                    ui,
                    "settings_prompt_engine",
                    &mut prov,
                    _sel_lbl,
                    175.0,
                    &provider_opts,
                ) {
                    actions.push(UiAction::SetPromptEngine(prov));
                }
            },
        );

        if view.settings.prompt_engine == PromptProvider::Local {
            ui.add_space(6.0);
            let default_lbl = if crate::engine::uses_builtin_local_ai(view.settings) {
                "Use active Built-in local AI"
            } else {
                "Use default Ollama model"
            };
            render_provider_local_model_row(
                ui,
                p,
                "settings_engine_local_model",
                "Local model for writing",
                default_lbl,
                &view.settings.engine_local_model,
                view.models,
                |m| actions.push(UiAction::SetEngineLocalModel(m)),
            );
        } else {
            ui.add_space(6.0);
            render_provider_cloud_model_row(
                ui,
                p,
                "settings_engine_cloud_model",
                "Cloud model for writing",
                view.settings.prompt_engine,
                view.settings,
                actions,
            );
            if let Some((warn, is_missing_key)) = crate::ui::provider_warning(
                view.settings.prompt_engine,
                view.settings.cloud_enabled,
                view.api_keys_present,
            ) {
                ui.add_space(4.0);
                widgets::badge(
                    ui,
                    p,
                    warn,
                    Some(if is_missing_key { p.rec } else { p.amber }),
                );
            }
        }

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        setting_status_row(
            ui,
            p,
            "Checking AI",
            if view.settings.prompt_judge == PromptProvider::Local {
                "Requires a local model."
            } else {
                "Sends text to this provider. Charges may apply."
            },
            Some("Provider that scores drafts and highlights gaps."),
            |ui| {
                let mut prov = view.settings.prompt_judge;
                let _sel_lbl = prov.label();
                if widgets::styled_combo(
                    ui,
                    "settings_prompt_judge",
                    &mut prov,
                    _sel_lbl,
                    175.0,
                    &provider_opts,
                ) {
                    actions.push(UiAction::SetPromptJudge(prov));
                }
            },
        );

        if view.settings.prompt_judge == PromptProvider::Local {
            ui.add_space(6.0);
            let default_lbl = if crate::engine::uses_builtin_local_ai(view.settings) {
                "Use active Built-in local AI"
            } else {
                "Use default Ollama model"
            };
            render_provider_local_model_row(
                ui,
                p,
                "settings_judge_local_model",
                "Local model for checking",
                default_lbl,
                &view.settings.judge_local_model,
                view.models,
                |m| actions.push(UiAction::SetJudgeLocalModel(m)),
            );
        } else {
            ui.add_space(6.0);
            render_provider_cloud_model_row(
                ui,
                p,
                "settings_judge_cloud_model",
                "Cloud model for checking",
                view.settings.prompt_judge,
                view.settings,
                actions,
            );
            if let Some((warn, is_missing_key)) = crate::ui::provider_warning(
                view.settings.prompt_judge,
                view.settings.cloud_enabled,
                view.api_keys_present,
            ) {
                ui.add_space(4.0);
                widgets::badge(
                    ui,
                    p,
                    warn,
                    Some(if is_missing_key { p.rec } else { p.amber }),
                );
            }
        }
    });
}

fn render_provider_cloud_model_row(
    ui: &mut Ui,
    p: &Palette,
    id: &str,
    label: &str,
    provider: PromptProvider,
    settings: &crate::storage::Settings,
    actions: &mut Vec<UiAction>,
) {
    let (current, presets): (&str, &[(&str, &str)]) = match provider {
        PromptProvider::Local => return,
        PromptProvider::Anthropic => (settings.claude_model.as_str(), CLAUDE_MODEL_PRESETS),
        PromptProvider::OpenAi => (settings.openai_model.as_str(), OPENAI_MODEL_PRESETS),
        PromptProvider::Gemini => (settings.gemini_model.as_str(), GEMINI_MODEL_PRESETS),
    };
    let display = presets
        .iter()
        .find_map(|&(model_id, preset_lbl)| (model_id == current).then_some(preset_lbl))
        .unwrap_or(current);
    setting_row(ui, p, label, None, |ui| {
        let mut selected = current.to_owned();
        let mut changed = false;
        widgets::bounded_combo(ui, id, display, Some(display), 210.0, |ui| {
            for &(model_id, preset_lbl) in presets {
                if ui
                    .selectable_value(&mut selected, model_id.to_owned(), preset_lbl)
                    .changed()
                {
                    changed = true;
                }
            }
            if !presets.iter().any(|&(id, _)| id == current) {
                let custom_lbl = format!("Custom: {current}");
                let _ = ui.selectable_value(&mut selected, current.to_owned(), custom_lbl);
            }
        });
        if changed {
            match provider {
                PromptProvider::Anthropic => {
                    actions.push(UiAction::SetClaudeModel(selected));
                    actions.push(UiAction::FlushClaudeModel);
                }
                PromptProvider::OpenAi => {
                    actions.push(UiAction::SetOpenAiModel(selected));
                    actions.push(UiAction::FlushOpenAiModel);
                }
                PromptProvider::Gemini => {
                    actions.push(UiAction::SetGeminiModel(selected));
                    actions.push(UiAction::FlushGeminiModel);
                }
                PromptProvider::Local => {}
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn render_cloud_model_selector(
    ui: &mut Ui,
    p: &Palette,
    provider: PromptProvider,
    combo_id: &str,
    input_id_name: &str,
    title: &str,
    subtitle: &str,
    current: &str,
    presets: &[(&str, &str)],
    hint: &str,
    input: &mut String,
    error: &Option<String>,
    custom_open: &mut bool,
    actions: &mut Vec<UiAction>,
) {
    let is_custom = *custom_open
        || !presets.iter().any(|&(id, _)| id == current)
        || !presets.iter().any(|&(id, _)| id == input.as_str());

    let display = if *custom_open && presets.iter().any(|&(id, _)| id == current) {
        "Custom model ID…".to_owned()
    } else if let Some((_, preset_lbl)) = presets.iter().find(|&&(id, _)| id == current) {
        (*preset_lbl).to_owned()
    } else {
        format!("Custom: {current}")
    };

    const CUSTOM_SENTINEL: &str = "__custom__";
    setting_row(ui, p, title, Some(subtitle), |ui| {
        let mut selected = if is_custom {
            CUSTOM_SENTINEL.to_owned()
        } else {
            current.to_owned()
        };
        let mut picked_val: Option<String> = None;
        widgets::bounded_combo(ui, combo_id, &display, Some(&display), 210.0, |ui| {
            for &(model_id, preset_lbl) in presets {
                if ui
                    .selectable_value(&mut selected, model_id.to_owned(), preset_lbl)
                    .changed()
                {
                    picked_val = Some(model_id.to_owned());
                }
            }
            if ui
                .selectable_value(
                    &mut selected,
                    CUSTOM_SENTINEL.to_owned(),
                    "Custom model ID…",
                )
                .changed()
            {
                picked_val = Some(CUSTOM_SENTINEL.to_owned());
            }
        });
        if let Some(val) = picked_val {
            if val == CUSTOM_SENTINEL {
                *custom_open = true;
            } else {
                *custom_open = false;
                *input = val.clone();
                match provider {
                    PromptProvider::Anthropic => {
                        actions.push(UiAction::SetClaudeModel(val));
                        actions.push(UiAction::FlushClaudeModel);
                    }
                    PromptProvider::OpenAi => {
                        actions.push(UiAction::SetOpenAiModel(val));
                        actions.push(UiAction::FlushOpenAiModel);
                    }
                    PromptProvider::Gemini => {
                        actions.push(UiAction::SetGeminiModel(val));
                        actions.push(UiAction::FlushGeminiModel);
                    }
                    PromptProvider::Local => {}
                }
            }
        }
    });

    if is_custom {
        ui.add_space(6.0);
        setting_row(
            ui,
            p,
            "Custom model ID",
            Some("Enter an exact API model identifier if not listed above."),
            |ui| {
                let edit_id = egui::Id::new(input_id_name);
                let was_focused_id = edit_id.with("was_focused");
                let focused = ui.ctx().memory(|m| m.has_focus(edit_id));
                let had_focus = ui
                    .ctx()
                    .data(|d| d.get_temp::<bool>(was_focused_id))
                    .unwrap_or(false);
                if !focused && !had_focus && error.is_none() && input.as_str() != current {
                    *input = current.to_owned();
                }
                let input_w = 195.0_f32.min(ui.available_width().max(100.0));
                let resp = ui.add(
                    TextEdit::singleline(input)
                        .id(edit_id)
                        .margin(Margin::symmetric(10, 7))
                        .hint_text(hint)
                        .desired_width(input_w),
                );
                if resp.changed() {
                    match provider {
                        PromptProvider::Anthropic => {
                            actions.push(UiAction::SetClaudeModel(input.clone()));
                        }
                        PromptProvider::OpenAi => {
                            actions.push(UiAction::SetOpenAiModel(input.clone()));
                        }
                        PromptProvider::Gemini => {
                            actions.push(UiAction::SetGeminiModel(input.clone()));
                        }
                        PromptProvider::Local => {}
                    }
                }
                if resp.lost_focus() {
                    match provider {
                        PromptProvider::Anthropic => actions.push(UiAction::FlushClaudeModel),
                        PromptProvider::OpenAi => actions.push(UiAction::FlushOpenAiModel),
                        PromptProvider::Gemini => actions.push(UiAction::FlushGeminiModel),
                        PromptProvider::Local => {}
                    }
                }
                let still_focused = resp.has_focus();
                ui.ctx()
                    .data_mut(|d| d.insert_temp(was_focused_id, still_focused));
            },
        );
        if let Some(err) = error.as_deref() {
            ui.add_space(4.0);
            ui.label(RichText::new(err).size(12.0).color(p.rec));
        }
    }
}

pub(crate) fn render_prompt_lab_cloud_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    widgets::frame_titled(ui, p, "Paid cloud APIs", None, false, |ui| {
        let cloud_top = ui.cursor().min;
        let mut cloud = view.settings.cloud_enabled;
        if setting_toggle_row(
            ui,
            p,
            "Allow paid cloud APIs",
            Some("Allow Anthropic, OpenAI, Gemini, and ElevenLabs cloud requests when selected in Prompt Lab, Screen Assistant / spoken voice, or cloud cleanup."),
            &mut cloud,
        ) {
            actions.push(UiAction::SetCloudEnabled(cloud));
        }
        ui.add_space(2.0);
        ui.add(
            egui::Label::new(
                RichText::new("Applies to Anthropic, OpenAI, Gemini, and ElevenLabs when selected in Prompt Lab, Screen Assistant / spoken voice, or cloud cleanup.")
                    .size(11.5)
                    .color(p.muted),
            )
            .wrap(),
        );
        let cloud_rect = egui::Rect::from_min_max(cloud_top, pos2(ui.max_rect().right(), ui.cursor().top()));
        maybe_highlight_search_target(ui, p, state, "prompt_lab.cloud", cloud_rect);
        if !cloud
            && (view.settings.prompt_engine != PromptProvider::Local
                || view.settings.prompt_judge != PromptProvider::Local)
        {
            ui.add_space(4.0);
            widgets::badge(ui, p, "Required for selected cloud AI", Some(p.amber));
        }

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
            section_overline(ui, p, "Environment API keys");
            if widgets::ghost_btn(ui, p, "Refresh", true).clicked() {
                actions.push(UiAction::RefreshApiKeys);
            }
        });
        ui.add_space(2.0);
        ui.add(
            egui::Label::new(
                RichText::new(cleanup::api_key_storage_hint())
                    .size(11.5)
                    .color(p.muted),
            )
            .wrap(),
        );
        ui.add_space(8.0);
        let (has_anthropic, has_openai, has_gemini) = view.api_keys_present;
        let key_present = [
            has_anthropic,
            has_openai,
            has_gemini,
            view.elevenlabs_key_present,
        ];
        for (idx, &(var_name, _provider_label)) in cleanup::API_KEY_ENV_VARS.iter().enumerate() {
            let present = key_present[idx];
            let expanded =
                state.api_key_editor_open[idx] || !state.api_key_inputs[idx].trim().is_empty();
            if idx > 0 {
                ui.add_space(4.0);
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                render_env_key_badge(ui, p, var_name, present);
                if widgets::secondary_btn(ui, p, "Paste", true).clicked() {
                    actions.push(UiAction::PasteApiKeyEnv {
                        var_name: var_name.to_owned(),
                    });
                }
                let edit_lbl = if expanded {
                    "Close"
                } else if present {
                    "Update"
                } else {
                    "Set"
                };
                if widgets::ghost_btn(ui, p, edit_lbl, true).clicked() {
                    if expanded {
                        state.api_key_inputs[idx].clear();
                        state.api_key_editor_open[idx] = false;
                        state.api_key_reveal[idx] = false;
                    } else {
                        state.api_key_editor_open[idx] = true;
                    }
                }
                if present && widgets::ghost_btn(ui, p, "Clear", true).clicked() {
                    actions.push(UiAction::RemoveApiKeyEnv(var_name.to_owned()));
                }
            });
            if expanded {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    let input_w = (ui.available_width() - 190.0).clamp(130.0, 260.0);
                    let hint = if present {
                        "Paste new key to replace…"
                    } else {
                        "Paste API key…"
                    };
                    let resp = ui.add(
                        TextEdit::singleline(&mut state.api_key_inputs[idx])
                            .id(Id::new(("settings_api_key_input", var_name)))
                            .password(!state.api_key_reveal[idx])
                            .desired_width(input_w)
                            .hint_text(hint)
                            .font(egui::TextStyle::Body),
                    );
                    let can_save = !state.api_key_inputs[idx].trim().is_empty();
                    let enter_save =
                        resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && can_save;
                    let reveal_lbl = if state.api_key_reveal[idx] {
                        "Hide"
                    } else {
                        "Show"
                    };
                    if widgets::ghost_btn(ui, p, reveal_lbl, true).clicked() {
                        state.api_key_reveal[idx] = !state.api_key_reveal[idx];
                    }
                    if widgets::primary_btn(ui, p, "Save", can_save).clicked() || enter_save {
                        actions.push(UiAction::SaveApiKeyEnv {
                            var_name: var_name.to_owned(),
                            value: state.api_key_inputs[idx].clone(),
                        });
                    }
                    if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                        state.api_key_inputs[idx].clear();
                        state.api_key_editor_open[idx] = false;
                        state.api_key_reveal[idx] = false;
                    }
                });
            }
        }
        if let Some((msg, is_err)) = state.api_key_status.as_ref() {
            ui.add_space(6.0);
            ui.add(
                egui::Label::new(
                    RichText::new(msg)
                        .size(11.5)
                        .color(if *is_err { p.rec } else { p.green }),
                )
                .wrap(),
            );
        }

        ui.add_space(10.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        section_overline(ui, p, "Cloud models");
        if !cloud {
            ui.add_space(2.0);
            ui.label(
                RichText::new("Enable the switch above to use these cloud models.")
                    .size(12.0)
                    .color(p.muted),
            );
        }
        ui.add_space(6.0);

        render_cloud_model_selector(
            ui,
            p,
            PromptProvider::Anthropic,
            "settings_claude_model_combo",
            "settings_claude_model",
            "Claude (Anthropic)",
            "Model used when Claude is selected.",
            &view.settings.claude_model,
            CLAUDE_MODEL_PRESETS,
            "claude-haiku-5-5",
            &mut state.claude_model_input,
            &state.claude_model_error,
            &mut state.claude_custom_open,
            actions,
        );

        ui.add_space(8.0);

        render_cloud_model_selector(
            ui,
            p,
            PromptProvider::OpenAi,
            "settings_openai_model_combo",
            "settings_openai_model",
            "OpenAI",
            "Model used when OpenAI is selected.",
            &view.settings.openai_model,
            OPENAI_MODEL_PRESETS,
            "gpt-6.1-terra",
            &mut state.openai_model_input,
            &state.openai_model_error,
            &mut state.openai_custom_open,
            actions,
        );

        ui.add_space(8.0);

        render_cloud_model_selector(
            ui,
            p,
            PromptProvider::Gemini,
            "settings_gemini_model_combo",
            "settings_gemini_model",
            "Gemini",
            "Model used when Gemini is selected.",
            &view.settings.gemini_model,
            GEMINI_MODEL_PRESETS,
            "gemini-3.5-flash-lite",
            &mut state.gemini_model_input,
            &state.gemini_model_error,
            &mut state.gemini_custom_open,
            actions,
        );
    });
}

fn render_provider_local_model_row(
    ui: &mut Ui,
    p: &Palette,
    id: &str,
    label: &str,
    default_label: &str,
    current: &str,
    models: &[String],
    mut on_change: impl FnMut(String),
) {
    setting_row(ui, p, label, None, |ui| {
        let mut selected = current.to_owned();
        let display = if selected.is_empty() {
            default_label.to_owned()
        } else {
            selected.clone()
        };
        let mut changed = false;
        widgets::bounded_combo(ui, id, &display, Some(&display), 230.0, |ui| {
            if ui
                .selectable_value(&mut selected, String::new(), default_label)
                .changed()
            {
                changed = true;
            }
            for m in models {
                if ui.selectable_value(&mut selected, m.clone(), m).changed() {
                    changed = true;
                }
            }
        });
        if changed {
            on_change(selected);
        }
    });
}

fn render_env_key_badge(ui: &mut Ui, p: &Palette, name: &str, present: bool) {
    let text = if present {
        format!("{name}: Set")
    } else {
        format!("{name}: Not set")
    };
    let tint = if present { Some(p.green) } else { None };
    widgets::badge(ui, p, &text, tint);
}

// ---------------------------------------------------------------------------
// Section 6: System
// ---------------------------------------------------------------------------

/// What macOS lets Draftr do, with a way to change each answer.
pub(crate) fn render_system_permissions_card(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut SettingsUiState, actions: &mut Vec<UiAction>) {
    let Some(now) = state.permissions else { return };
    let card = ui.scope(|ui| {
        widgets::frame_titled(ui, p, "Mac permissions", None, false, |ui| {
            for (i, row) in permission_notice::rows(&now, view.settings.dictation_only).into_iter().enumerate() {
                if i > 0 {
                    ui.add_space(8.0);
                }
                setting_status_row(ui, p, row.name, &row.now, None, |ui| permission_notice::row_buttons(ui, p, &row, actions));
            }
            if let Some(next) = permission_notice::next_steps(&now) {
                ui.add_space(8.0);
                ui.add(egui::Label::new(RichText::new(&next.says).size(13.0).color(p.fg)).wrap());
                permission_notice::steps(ui, &next.steps, 13.0, p.fg);
            }
        });
    });
    view.tour_registry.track("settings.permissions", &card.response);
    maybe_highlight_search_target(ui, p, state, PERMISSIONS_KEY, card.response.rect);
    ui.add_space(12.0);
}

fn render_system(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let sc = ui.scope(|ui| {
        render_system_permissions_card(ui, p, view, state, actions);
        let avail_w = ui.available_width();
        if avail_w >= WORKBENCH_TWO_COL_MIN_W {
            workbench_two_col(
                ui,
                avail_w,
                state,
                actions,
                |ui, state, actions| {
                    render_system_updates_card(ui, p, view, actions);
                    ui.add_space(12.0);
                    render_system_maintenance_card(ui, p, view, state, actions);
                },
                |ui, state, actions| {
                    render_system_shortcuts_card(ui, p, view);
                    render_codex_live_setup(ui, p, view, actions);
                    ui.add_space(12.0);
                    render_system_diagnostics_card(ui, p, view.settings.dictation_only, state, actions);
                },
            );
        } else {
            render_system_updates_card(ui, p, view, actions);
            ui.add_space(12.0);
            render_system_shortcuts_card(ui, p, view);
            render_codex_live_setup(ui, p, view, actions);
            ui.add_space(12.0);
            render_system_maintenance_card(ui, p, view, state, actions);
            ui.add_space(12.0);
            render_system_diagnostics_card(ui, p, view.settings.dictation_only, state, actions);
        }
    });
    maybe_highlight_search_target(ui, p, state, "system.main", sc.response.rect);
}

pub(crate) fn render_system_updates_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    actions: &mut Vec<UiAction>,
) {
    let ver_badge = format!("v{}", crate::updater::CURRENT_VERSION);
    widgets::frame_titled(ui, p, "App updates", Some(&ver_badge), false, |ui| {
        use crate::updater::{UpdatePhase, CURRENT_VERSION};

        let (status_title, status_sub, is_err) = match &view.update_status.phase {
            UpdatePhase::Idle => (
                "Signed updates via GitHub Releases".to_owned(),
                "Checking needs internet access. Updates reuse your installed speech models offline instead of downloading them again.".to_owned(),
                false,
            ),
            UpdatePhase::Checking => (
                "Checking for updates…".to_owned(),
                "Contacting GitHub Releases for Draftr.".to_owned(),
                false,
            ),
            UpdatePhase::UpToDate => (
                "You're up to date".to_owned(),
                format!("Draftr v{CURRENT_VERSION} is the latest verified release."),
                false,
            ),
            UpdatePhase::Available(u) => {
                let mb = u.size as f64 / (1024.0 * 1024.0);
                let sub = if u.notes.is_empty() {
                    format!("Signed Draftr update ({mb:.1} MB) ready to download and install.")
                } else {
                    format!("{mb:.1} MB: {}", u.notes)
                };
                (format!("Draftr v{} is available", u.version), sub, false)
            }
            UpdatePhase::Downloading {
                update,
                downloaded,
                total,
            } => {
                let pct = if *total > 0 {
                    ((*downloaded as f64 / *total as f64) * 100.0).clamp(0.0, 100.0)
                } else {
                    0.0
                };
                (
                    format!("Downloading Draftr v{}… ({pct:.0}%)", update.version),
                    "Verifying signature and SHA-256 before restarting.".to_owned(),
                    false,
                )
            }
            UpdatePhase::ReadyToApply { update, .. } => (
                format!("Ready to install Draftr v{}", update.version),
                view.update_status
                    .restart_block_reason
                    .map(|reason| format!("Verified and staged. Waiting to restart: {reason}"))
                    .unwrap_or_else(|| {
                        "Verified and staged. Waiting for active work to finish before restarting."
                            .to_owned()
                    }),
                false,
            ),
            UpdatePhase::Error(err) => ("Update failed".to_owned(), err.clone(), true),
        };

        let update_top = ui.cursor().min;
        let update_help = if cfg!(target_os = "macos") {
            "Checks GitHub Releases for newer macOS versions."
        } else {
            "Checks verify an Ed25519 signature and SHA-256 hash before replacing Draftr."
        };
        let update_cta = if cfg!(target_os = "macos") {
            "Open Releases"
        } else {
            "Update & restart"
        };
        setting_status_row(
            ui,
            p,
            &status_title,
            &status_sub,
            Some(update_help),
            |ui| match &view.update_status.phase {
                UpdatePhase::Checking => {
                    widgets::secondary_btn(ui, p, "Checking…", false);
                }
                UpdatePhase::Available(_) => {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if widgets::primary_btn(ui, p, update_cta, true).clicked() {
                            actions.push(UiAction::InstallAppUpdate);
                        }
                        if widgets::ghost_btn(ui, p, "Recheck", true).clicked() {
                            actions.push(UiAction::CheckAppUpdates);
                        }
                        if widgets::ghost_btn(ui, p, "What's new", true).clicked() {
                            actions.push(UiAction::OpenWhatsNew);
                        }
                    });
                }
                UpdatePhase::Downloading { .. } => {
                    if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                        actions.push(UiAction::CancelAppUpdate);
                    }
                }
                UpdatePhase::ReadyToApply { .. } => {
                    widgets::primary_btn(ui, p, "Restarting…", false);
                    if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                        actions.push(UiAction::CancelAppUpdate);
                    }
                }
                UpdatePhase::Idle | UpdatePhase::UpToDate | UpdatePhase::Error(_) => {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if widgets::secondary_btn(ui, p, "Check for updates", true).clicked() {
                            actions.push(UiAction::CheckAppUpdates);
                        }
                        if widgets::ghost_btn(ui, p, "What's new", true).clicked() {
                            actions.push(UiAction::OpenWhatsNew);
                        }
                    });
                }
            },
        );
        view.tour_registry.track_rect("settings.updates", ui,
            egui::Rect::from_min_max(update_top, egui::pos2(ui.max_rect().right(), ui.cursor().top())));
        if is_err {
            ui.add_space(2.0);
            ui.label(
                RichText::new("Your current Draftr binary was not modified.")
                    .size(11.5)
                    .color(p.rec),
            );
        }
        if let UpdatePhase::Downloading { downloaded, total, .. } = &view.update_status.phase {
            let frac = if *total > 0 {
                (*downloaded as f32 / *total as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            ui.add_space(6.0);
            ui.add(
                egui::ProgressBar::new(frac)
                    .desired_height(6.0)
                    .fill(p.accent),
            );
        }

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        let library = widgets::secondary_btn(ui, p, "Update library", true)
            .on_hover_text("Replay highlights and guided tours from earlier versions.");
        view.tour_registry.track("settings.update_library", &library);
        if library.clicked() {
            actions.push(UiAction::OpenUpdateLibrary);
        }
        ui.add_space(8.0);
        let mut auto_check = view.settings.auto_check_updates;
        if setting_toggle_row(
            ui,
            p,
            "Check for updates on launch",
            Some("Quietly checks GitHub Releases on startup and shows a banner when ready."),
            &mut auto_check,
        ) {
            actions.push(UiAction::SetAutoCheckUpdates(auto_check));
        }
    });
}

pub(crate) fn render_system_shortcuts_card(ui: &mut Ui, p: &Palette, view: &UiView<'_>) {
    let card = ui.scope(|ui| widgets::frame_titled(ui, p, "Keyboard shortcuts", None, false, |ui| {
        let dictation_key = if view.hotkey_display.is_empty() {
            "Right Ctrl"
        } else {
            view.hotkey_display
        };
        let cmd_key = view
            .settings
            .command_hotkey
            .map_or("Off", Hotkey::label);
        let asst_key = view
            .settings
            .assistant_hotkey
            .map_or("Off", Hotkey::label);

        let rows: Vec<(String, &'static str)> = if view.settings.dictation_only {
            vec![
                (dictation_key.to_owned(), "Start or finish dictation"),
                ("Esc".to_owned(), "Cancel active recording"),
                ("Ctrl+1 to Ctrl+3".to_owned(), "Switch between pages"),
                ("Ctrl+F".to_owned(), "Focus search"),
                ("Ctrl+K".to_owned(), "Open command palette"),
            ]
        } else {
            vec![
                (dictation_key.to_owned(), "Start, finish, or 3x Lantern Action Pill"),
                (cmd_key.to_owned(), "Command Mode (optional direct shortcut)"),
                (asst_key.to_owned(), "Screen Assistant (optional direct shortcut)"),
                ("Esc".to_owned(), "Cancel active recording or dismiss pill"),
                ("Ctrl+1 to Ctrl+5".to_owned(), "Dictate, Prompt Lab, Meetings, Scratchpad, My Tasks"),
                ("Ctrl+6 / Ctrl+7".to_owned(), "Insights / Rewrite text"),
                ("Ctrl+8 / Ctrl+9".to_owned(), "Dictionary & Snippets / Writing preferences"),
                ("Ctrl+F".to_owned(), "Focus search"),
                ("Ctrl+K".to_owned(), "Open command palette"),
                ("Ctrl+Enter".to_owned(), "Check or refine active Prompt Lab draft"),
                ("Ctrl+Shift+Enter".to_owned(), "Paste active Prompt Lab draft"),
            ]
        };

        for (idx, (key_lbl, desc)) in rows.iter().enumerate() {
            if idx > 0 {
                ui.add_space(5.0);
                widgets::hline_soft(ui, p);
                ui.add_space(5.0);
            }
            widgets::shortcut_row(ui, p, key_lbl, 0.50, |ui| {
                ui.add(egui::Label::new(RichText::new(*desc).size(13.0).color(p.muted)).wrap());
            });
        }
    }));
    view.tour_registry.track("settings.system_shortcuts", &card.response);
}

/// Shown beside the button that adds Draftr's Windows input method.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) const LIVE_SETUP_NOTICE: &str = "This adds a Draftr input method to Windows and asks for administrator approval. Removing it asks for approval again.";

#[cfg(windows)]
pub(crate) fn render_codex_live_setup(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    actions: &mut Vec<UiAction>,
) {
    use crate::live_editor::SetupStatus;

    let status = crate::live_editor::setup_status();
    ui.add_space(12.0);
    let configured = view
        .settings
        .registered_hotkey
        .as_deref()
        .is_some_and(|key| crate::winput::registered_keyboard_shortcut(key).is_some());
    let idle = view.snap.phase == crate::engine::Phase::Idle && view.stacked_in_flight == 0;
    let setup = ui.scope(|ui| widgets::frame_titled(ui, p, "Live dictation in text fields", None, false, |ui| {
        match status {
            SetupStatus::Busy => {
                ui.label("Waiting for Windows input setup.");
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
            }
            SetupStatus::Ready { installed, failed } => {
                let (button, instructions) = if installed {
                    ("Remove setup", "Choose Draftr Live Dictation with Windows + Space, then use either dictation shortcut in a supported text field.")
                } else if !configured {
                    ("Set up", "Choose a keyboard combination for either dictation shortcut first.")
                } else if !models::shows_live_words(&view.model_status.active_speech_id) {
                    ("Set up", "Your speech model shows words when you finish. To see them as you speak in supported text fields, choose Parakeet under Voice recognition.")
                } else {
                    ("Set up", "Shows words as you speak in supported text fields. Your cleanup shortcut also revises the text there.")
                };
                setting_row(ui, p, instructions, None, |ui| {
                    if widgets::secondary_btn(ui, p, button, idle && (configured || installed)).clicked() {
                        actions.push(UiAction::RequestCodexLiveSetup(!installed));
                    }
                });
                ui.add(egui::Label::new(RichText::new(LIVE_SETUP_NOTICE).size(12.5).color(p.muted)).wrap());
                if failed {
                    ui.label("Windows input setup didn’t finish. You can try again.");
                }
            }
            SetupStatus::Unavailable => {
                ui.label("Windows setup files are missing. Use the complete Draftr Windows download to enable live typing.");
            }
        }
    }));
    view.tour_registry.track("settings.live_setup", &setup.response);
    if status == SetupStatus::Unavailable {
        view.tour_registry.register("settings.setup_missing", setup.response.rect);
    } else if matches!(status, SetupStatus::Ready { installed: false, .. }) && !configured {
        view.tour_registry.register("settings.needs_keys", setup.response.rect);
    }
}

#[cfg(not(windows))]
pub(crate) fn render_codex_live_setup(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    _actions: &mut Vec<UiAction>,
) {
    ui.add_space(12.0);
    let setup = ui.scope(|ui| {
        widgets::frame_titled(ui, p, "Live dictation in text fields", None, false, |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(
                        "In-field live typing is currently Windows-only (TSF input method). On macOS, Draftr pastes cleanly into the active app.",
                    )
                    .size(12.5)
                    .color(p.muted),
                )
                .wrap(),
            );
        })
    });
    view.tour_registry.track("settings.live_setup", &setup.response);
}

pub(crate) fn render_system_maintenance_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    widgets::frame_titled(ui, p, "Saved files & maintenance", None, false, |ui| {
        if !view.settings.dictation_only {
            setting_row(
                ui,
                p,
                "Clear drafts & recovery",
                Some("Removes current and archived drafts and all recovery text, including temporary items in Kept."),
                |ui| {
                    if state.confirm_clear_drafts {
                        if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                            state.confirm_clear_drafts = false;
                        }
                        if widgets::danger_btn(ui, p, "Confirm clear", true).clicked() {
                            state.confirm_clear_drafts = false;
                            actions.push(UiAction::ClearDrafts);
                        }
                    } else if widgets::secondary_btn(ui, p, "Clear drafts & recovery", true)
                        .clicked()
                    {
                        state.confirm_clear_drafts = true;
                    }
                },
            );

            ui.add_space(8.0);
            widgets::hline_soft(ui, p);
            ui.add_space(8.0);
        }

        let history_busy = view.snap.phase != crate::engine::Phase::Idle
            || view.stacked_in_flight > 0
            || view.file_import.active;
        // Allow retry when the rows were removed but a cache file was locked.
        let can_clear_history = !history_busy;
        if !can_clear_history {
            state.confirm_clear_history = false;
        }
        let history_top = ui.cursor().min;
        setting_status_row(
            ui,
            p,
            "Clear dictation history",
            "Removes history, Voice Profile cache, app icons and delivery receipts.",
            Some("Saved drafts, notes and exported cards stay in place."),
            |ui| {
                if state.confirm_clear_history {
                    if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                        state.confirm_clear_history = false;
                    }
                    if widgets::danger_btn(ui, p, "Confirm clear history", can_clear_history)
                        .clicked()
                    {
                        state.confirm_clear_history = false;
                        actions.push(UiAction::ClearHistory);
                    }
                } else if widgets::secondary_btn(
                    ui,
                    p,
                    "Clear dictation history",
                    can_clear_history,
                )
                .clicked()
                {
                    state.confirm_clear_history = true;
                }
            },
        );
        let history_rect = egui::Rect::from_min_max(history_top, pos2(ui.max_rect().right(), ui.cursor().top()));
        maybe_highlight_search_target(ui, p, state, "system.history", history_rect);

        ui.add_space(8.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        setting_row(
            ui,
            p,
            "Clear app logs",
            Some("Clears local diagnostic log files written by Draftr."),
            |ui| {
                if state.confirm_clear_logs {
                    if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                        state.confirm_clear_logs = false;
                    }
                    if widgets::danger_btn(ui, p, "Confirm clear logs", true).clicked() {
                        state.confirm_clear_logs = false;
                        actions.push(UiAction::ClearLogs);
                    }
                } else if widgets::secondary_btn(ui, p, "Clear app logs", true).clicked() {
                    state.confirm_clear_logs = true;
                }
            },
        );
    });
}

pub(crate) fn render_system_diagnostics_card(
    ui: &mut Ui,
    p: &Palette,
    dictation_only: bool,
    state: &SettingsUiState,
    actions: &mut Vec<UiAction>,
) {
    let badge_label = if state.has_recent_crash {
        Some("Crash report saved".to_owned())
    } else if state.recent_error_count > 0 {
        let noun = if state.recent_error_count == 1 {
            "event"
        } else {
            "events"
        };
        Some(format!("{} recent {noun}", state.recent_error_count))
    } else {
        None
    };

    let diag_help = Some("Runtime summary for troubleshooting. Includes version, Windows build, speech/AI mode, and recent redacted logs — never transcripts or API keys.");
    let render_body = |ui: &mut Ui| {
        let text = if state.diagnostics_summary.trim().is_empty() {
            "No diagnostics available yet."
        } else {
            state.diagnostics_summary.as_str()
        };
        Frame::default()
            .fill(p.bg)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    egui::Label::new(RichText::new(text).size(12.0).monospace().color(p.muted))
                        .wrap(),
                );
            });
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            if widgets::secondary_btn(ui, p, "Copy diagnostics", true).clicked() {
                actions.push(UiAction::CopyDiagnosticsReport);
            }
            if !dictation_only && widgets::secondary_btn(ui, p, "Leave a comment", true).clicked() {
                actions.push(UiAction::FocusHelpFeedback);
            }
            if widgets::secondary_btn(ui, p, "Report a bug", true).clicked() {
                actions.push(UiAction::OpenBugReport);
            }
        });
    };

    if let Some(ref badge) = badge_label {
        widgets::frame_titled_badge_help(
            ui,
            p,
            "Diagnostics",
            badge,
            Some(p.amber),
            diag_help,
            false,
            render_body,
        );
    } else {
        widgets::frame_titled_help(ui, p, "Diagnostics", None, diag_help, false, render_body);
    }
}

// ---------------------------------------------------------------------------
// Interactive Hotkey Picker Modal
// ---------------------------------------------------------------------------

/// Render the centered modal for selecting or capturing a dictation hotkey.
pub fn render_hotkey_modal(
    ctx: &egui::Context,
    p: &Palette,
    state: &mut HotkeyModalState,
    actions: &mut Vec<UiAction>,
) {
    if !state.open {
        let was_open = ctx.data(|d| d.get_temp::<bool>(Id::new("hotkey_modal_was_open")).unwrap_or(false));
        if was_open {
            let opener = ctx.data_mut(|d| {
                d.insert_temp(Id::new("hotkey_modal_was_open"), false);
                let id = d.get_temp::<Id>(Id::new("hotkey_modal_opener_id"));
                d.remove::<Id>(Id::new("hotkey_modal_opener_id"));
                id
            });
            if let Some(id) = opener {
                ctx.memory_mut(|m| m.request_focus(id));
            }
        }
        return;
    }
    ctx.data_mut(|d| d.insert_temp(Id::new("hotkey_modal_was_open"), true));

    // Live keyboard combo capture while listening
    let mut esc_pressed = false;
    let mut captured_combo: Option<String> = None;
    ctx.input(|i| {
        for ev in &i.events {
            if let Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } = *ev
            {
                if key == Key::Escape && modifiers.is_none() {
                    esc_pressed = true;
                    break;
                }
                if state.listening && !state.controller_mode {
                    if let Some(combo) = egui_key_to_hotkey_value(key, modifiers) {
                        captured_combo = Some(combo);
                        break;
                    }
                }
            }
        }
    });

    if esc_pressed {
        actions.push(UiAction::HotkeyModalCancel);
        return;
    }
    if let Some(combo) = captured_combo {
        actions.push(UiAction::HotkeyModalCaptureKey(combo));
    }

    // Translucent backdrop scrim
    let screen = ctx.screen_rect();
    egui::Area::new(Id::new("hotkey_modal_scrim"))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(135));
            if resp.clicked() {
                actions.push(UiAction::HotkeyModalCancel);
            }
        });

    let modal_w = (screen.width() - 64.0).clamp(236.0, 440.0);
    let modal_max_h = (screen.height() - 24.0).max(240.0);
    let modal_scroll_h = (screen.height() - 280.0).clamp(76.0, 320.0);
    let modal_title = match state.target {
        crate::settings_bridge::HotkeySlot::CleanDictation => "Change Dictate, Clean & Paste hotkey",
        _ => "Change Dictate & Paste hotkey",
    };
    egui::Window::new(modal_title)
        .id(Id::new("hotkey_picker_modal"))
        .order(Order::Foreground)
        .collapsible(false)
        .resizable(false)
        .default_height((screen.height() - 48.0).clamp(260.0, 560.0))
        .max_height(modal_max_h)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .frame(
            Frame::default()
                .fill(p.surface)
                .stroke(Stroke::new(1.0_f32, p.line))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(18, 16)),
        )
        .show(ctx, |ui| {
            ui.ctx().memory_mut(|m| m.set_modal_layer(ui.layer_id()));
            ui.set_width(modal_w);

            ui.label(
                RichText::new(
                    "Press a keyboard shortcut, pick a preset key or mouse button, or bind a game controller button.",
                )
                .size(13.0)
                .color(p.muted),
            );
            ui.add_space(10.0);

            // Live capture preview card
            let highlight = state.listening || state.controller_mode;
            let box_border = if highlight { p.accent } else { p.line };
            let box_fill = if highlight {
                blend(p.bg, p.accent, 0.08)
            } else {
                p.bg
            };
            Frame::default()
                .fill(box_fill)
                .stroke(Stroke::new(1.4_f32, box_border))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(14, 14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        if !state.captured_label.is_empty() {
                            let max_w = (ui.available_width() - 12.0).max(120.0);
                            widgets::shortcut_keycaps(
                                ui,
                                p,
                                &state.captured_label,
                                widgets::KeycapStyle::LARGE,
                                Some(max_w),
                            );
                        } else {
                            let placeholder = if state.controller_mode {
                                "Press any button on your controller…"
                            } else if state.listening {
                                "Press a key combination now…"
                            } else {
                                "No hotkey selected"
                            };
                            ui.label(
                                RichText::new(placeholder)
                                    .size(16.0)
                                    .strong()
                                    .color(p.fg),
                            );
                        }
                        ui.add_space(4.0);
                        let sub = if state.controller_mode {
                            "Listening for XInput controller button"
                        } else if state.listening {
                            "Listening for Ctrl / Alt / Shift + key, or F1–F24"
                        } else {
                            "Click Capture keyboard combo to record a custom shortcut"
                        };
                        ui.label(RichText::new(sub).size(11.5).color(p.muted));
                    });
                });

            // Conflict / assessment message
            if !state.warning_message.is_empty() {
                ui.add_space(8.0);
                let warn_col = match state.warning_level.as_str() {
                    "blocked" => p.rec,
                    "warning" => p.amber,
                    "clear" => p.green,
                    _ => p.muted,
                };
                let banner_fill = blend(p.surface, warn_col, 0.14);
                let banner_fg = Palette::ensure_text_aa(warn_col, banner_fill, p.fg);
                Frame::default()
                    .fill(banner_fill)
                    .stroke(Stroke::new(1.0_f32, warn_col.gamma_multiply(0.6)))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(&state.warning_message).size(12.5).color(banner_fg));
                        if state.warning_level == "warning" {
                            ui.add_space(4.0);
                            ui.checkbox(
                                &mut state.warning_acknowledged,
                                RichText::new("I understand — override this shortcut anyway")
                                    .size(12.0)
                                    .color(p.fg),
                            );
                        }
                    });
            }

            ui.add_space(10.0);
            egui::ScrollArea::vertical()
                .id_salt("hotkey_modal_scroll")
                .max_height(modal_scroll_h)
                .show(ui, |ui| {
            section_overline(ui, p, "Quick presets");
            ui.add_space(6.0);

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for &hk in Hotkey::platform_all() {
                    let id = crate::settings_bridge::hotkey_id(hk);
                    let selected = state.captured_value == id;
                    let fill = if selected {
                        blend(p.surface, p.accent, 0.2)
                    } else {
                        p.surface2
                    };
                    let stroke = if selected {
                        Stroke::new(1.2_f32, p.accent)
                    } else {
                        Stroke::new(1.0_f32, p.line)
                    };
                    let btn = egui::Button::new(RichText::new(hk.label()).size(12.5).color(p.fg))
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(CornerRadius::same(7))
                        .min_size(vec2(0.0, 28.0));
                    if ui
                        .add(btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        state.controller_mode = false;
                        actions.push(UiAction::HotkeyModalCaptureKey(id.to_owned()));
                    }
                }
            });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                section_overline(ui, p, "Mouse buttons");
                widgets::help_tip_icon(
                    ui,
                    p,
                    "Non-consuming ergonomic polling: your mouse button still passes through normally to browsers and apps.",
                );
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for &(id, label, _) in winput::MOUSE_BUTTON_BINDINGS {
                    let selected = state.captured_value == id;
                    let fill = if selected {
                        blend(p.surface, p.accent, 0.2)
                    } else {
                        p.surface2
                    };
                    let stroke = if selected {
                        Stroke::new(1.2_f32, p.accent)
                    } else {
                        Stroke::new(1.0_f32, p.line)
                    };
                    let btn = egui::Button::new(RichText::new(label).size(12.5).color(p.fg))
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(CornerRadius::same(7))
                        .min_size(vec2(0.0, 28.0));
                    if ui
                        .add(btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        state.controller_mode = false;
                        state.listening = false;
                        actions.push(UiAction::HotkeyModalCaptureKey(id.to_owned()));
                    }
                }
            });

            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                let listen_label = if state.listening && !state.controller_mode {
                    "Listening for keys…"
                } else {
                    "Capture keyboard combo"
                };
                if widgets::secondary_btn(ui, p, listen_label, true).clicked() {
                    state.controller_mode = false;
                    state.listening = true;
                }
                let ctrl_label = if state.controller_mode {
                    "Listening for controller…"
                } else {
                    "Use game controller"
                };
                if widgets::secondary_btn(ui, p, ctrl_label, !state.controller_mode).clicked() {
                    actions.push(UiAction::HotkeyModalBeginController);
                }
            });
            });

            ui.add_space(12.0);
            widgets::hline(ui, p);
            ui.add_space(10.0);

            ui.horizontal(|ui| {
                if state.target == crate::settings_bridge::HotkeySlot::CleanDictation && state.can_clear {
                    if widgets::danger_btn(ui, p, "Clear shortcut", true).clicked() {
                        actions.push(UiAction::HotkeyModalClear);
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let can_apply = !state.captured_value.is_empty()
                        && state.warning_level != "blocked"
                        && (state.warning_level != "warning" || state.warning_acknowledged);
                    if widgets::primary_btn(ui, p, "Use hotkey", can_apply).clicked() {
                        actions.push(UiAction::HotkeyModalApply(state.captured_value.clone()));
                    }
                    ui.add_space(4.0);
                    if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                        actions.push(UiAction::HotkeyModalCancel);
                    }
                });
            });
        });
}

fn egui_key_to_hotkey_value(key: Key, modifiers: Modifiers) -> Option<String> {
    let fn_trigger: Option<&'static str> = match key {
        Key::F1 => Some("f1"),
        Key::F2 => Some("f2"),
        Key::F3 => Some("f3"),
        Key::F4 => Some("f4"),
        Key::F5 => Some("f5"),
        Key::F6 => Some("f6"),
        Key::F7 => Some("f7"),
        Key::F8 => Some("f8"),
        Key::F9 => Some("f9"),
        Key::F10 => Some("f10"),
        Key::F11 => Some("f11"),
        Key::F12 => Some("f12"),
        Key::F13 => Some("f13"),
        Key::F14 => Some("f14"),
        Key::F15 => Some("f15"),
        Key::F16 => Some("f16"),
        Key::F17 => Some("f17"),
        Key::F18 => Some("f18"),
        Key::F19 => Some("f19"),
        Key::F20 => Some("f20"),
        Key::F21 => Some("f21"),
        Key::F22 => Some("f22"),
        Key::F23 => Some("f23"),
        Key::F24 => Some("f24"),
        _ => None,
    };

    let mut mods: Vec<&'static str> = Vec::with_capacity(4);
    if cfg!(target_os = "macos") {
        if modifiers.ctrl {
            mods.push("ctrl");
        }
        if modifiers.mac_cmd || (modifiers.command && !modifiers.ctrl) {
            mods.push("cmd");
        }
    } else if modifiers.ctrl || modifiers.command {
        mods.push("ctrl");
    }
    if modifiers.alt {
        mods.push("alt");
    }
    if modifiers.shift {
        mods.push("shift");
    }

    if let Some(f) = fn_trigger {
        if mods.is_empty() {
            return Some(f.to_owned());
        }
        return Some(format!("{}+{f}", mods.join("+")));
    }

    if mods.is_empty() {
        return None;
    }

    let trigger: &'static str = match key {
        Key::A => "a",
        Key::B => "b",
        Key::C => "c",
        Key::D => "d",
        Key::E => "e",
        Key::F => "f",
        Key::G => "g",
        Key::H => "h",
        Key::I => "i",
        Key::J => "j",
        Key::K => "k",
        Key::L => "l",
        Key::M => "m",
        Key::N => "n",
        Key::O => "o",
        Key::P => "p",
        Key::Q => "q",
        Key::R => "r",
        Key::S => "s",
        Key::T => "t",
        Key::U => "u",
        Key::V => "v",
        Key::W => "w",
        Key::X => "x",
        Key::Y => "y",
        Key::Z => "z",
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Num5 => "5",
        Key::Num6 => "6",
        Key::Num7 => "7",
        Key::Num8 => "8",
        Key::Num9 => "9",
        Key::Space => "space",
        Key::Enter => "enter",
        Key::Backspace => "backspace",
        Key::ArrowLeft => "arrow_left",
        Key::ArrowUp => "arrow_up",
        Key::ArrowRight => "arrow_right",
        Key::ArrowDown => "arrow_down",
        Key::PageUp => "page_up",
        Key::PageDown => "page_down",
        Key::End => "end",
        Key::Home => "home",
        Key::Insert => "insert",
        Key::Delete => "delete",
        _ => return None,
    };

    Some(format!("{}+{trigger}", mods.join("+")))
}

pub(crate) fn find_installed_ollama_model<'a>(models: &'a [String], id: &str) -> Option<&'a str> {
    let want = id.trim();
    models
        .iter()
        .map(String::as_str)
        .find(|raw| {
            let m = raw.trim();
            m.eq_ignore_ascii_case(want)
                || m.strip_suffix(":latest")
                    .is_some_and(|stem| stem.eq_ignore_ascii_case(want))
                || want
                    .strip_suffix(":latest")
                    .is_some_and(|stem| stem.eq_ignore_ascii_case(m))
        })
}

#[cfg(test)]
pub(crate) fn is_ollama_model_installed(models: &[String], id: &str) -> bool {
    find_installed_ollama_model(models, id).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_tone::TonePreset;
    use crate::storage::Settings;
    use crate::ui::{ModelStatusSnapshot, StyleUiState, ToneComparisonUiState, ToneRuleSource};

    #[test]
    fn tone_comparison_input_generates_only_for_valid_text_and_can_cancel() {
        fn text_position(shape: &egui::Shape, label: &str) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    Some(egui::Rect::from_min_size(text.pos, text.galley.size()).center())
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| text_position(shape, label)),
                _ => None,
            }
        }
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "brand", "serif"] {
            fonts.families.insert(FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts.clone());
        let palette = ThemeId::CadSlate.palette();
        let settings = Settings::default();
        let view = crate::ui::make_test_view(Page::Settings, &settings);
        let frame = |state: &mut StyleUiState, events| {
            let mut actions = Vec::new();
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 900.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            personalize::render_style_tone_and_preferences(
                                ui,
                                &palette,
                                &view,
                                state,
                                &mut actions,
                            );
                        });
                    });
                },
            );
            (output, actions)
        };
        let click = |state: &mut StyleUiState, label| {
            let (output, _) = frame(state, Vec::new());
            let point = output.shapes.iter().find_map(|shape| text_position(&shape.shape, label))
                .expect("comparison button must be visible");
            let mouse_button = |pressed| Event::PointerButton {
                pos: point,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let _ = frame(state, vec![Event::PointerMoved(point), mouse_button(true)]);
            frame(state, vec![mouse_button(false)]).1
        };
        let mut state = StyleUiState {
            tone_comparison: ToneComparisonUiState {
                open: true,
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(click(&mut state, "Generate all five").is_empty());
        assert!(matches!(&click(&mut state, "Use test sample")[..], [UiAction::CancelToneComparison]));
        let source = state.tone_comparison.source.clone();
        assert!(!source.is_empty());
        assert!(matches!(&click(&mut state, "Generate all five")[..],
            [UiAction::StartToneComparison { source: value }] if value == &source));
        state.tone_comparison.running = true;
        state.tone_comparison.rows[0] = Some(Err("Preview failed".into()));
        assert!(matches!(&click(&mut state, "Cancel")[..], [UiAction::CancelToneComparison]));
        assert_eq!(state.tone_comparison.source, source);
        assert!(!state.tone_comparison.running && state.tone_comparison.rows.iter().all(Option::is_none));
    }

    #[test]
    fn ollama_model_installed_matches_exact_and_latest_tag() {
        let installed = vec!["qwen3.5:4b".to_owned(), "llama3.2:latest".to_owned()];
        assert!(is_ollama_model_installed(&installed, "qwen3.5:4b"));
        assert!(is_ollama_model_installed(&installed, "qwen3.5:4b:latest"));
        assert!(is_ollama_model_installed(&installed, "llama3.2"));
        assert!(!is_ollama_model_installed(&installed, "gemma3:4b"));
    }

    #[test]
    fn voice_formatting_card_renders_ollama_download_buttons_and_emits_install_action() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "serif"] {
            fonts.families.insert(FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts.clone());
        let p = ThemeId::WarmCharcoal.palette();
        crate::theme::apply(&ctx, &p, 1.0);

        let models = vec!["qwen3.5:2b".to_owned()];
        // `settings.local_model` is defaulted/missing (`"qwen3.5:4b"` not in `view.models`),
        // so it must NOT display a false green "Active" badge instead of "Download".
        let settings = Settings {
            local_model: "qwen3.5:4b".into(),
            ..Settings::default()
        };
        let view = UiView {
            models: &models,
            ollama_available: true,
            ..crate::ui::make_test_view(crate::app::Page::Settings, &settings)
        };

        let mut ui_state = SettingsUiState {
            section: SettingsSection::VoiceAi,
            voice_modal: 2,
            voice_ai_tab: 1,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let mut out = egui::FullOutput::default();
        for _ in 0..2 {
            actions.clear();
            out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 1400.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_voice_ai(ui, &p, &view, &mut ui_state, &mut actions);
                        });
                    });
                },
            );
        }
        fn collect_texts(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    out.push((t.galley.text().to_owned(), egui::Rect::from_min_size(t.pos, t.galley.size())));
                }
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        collect_texts(s, out);
                    }
                }
                _ => {}
            }
        }
        let mut texts = Vec::new();
        for c in &out.shapes {
            collect_texts(&c.shape, &mut texts);
        }
        assert!(texts.iter().any(|(t, _)| t == "AI writing model & benchmarks"));
        assert!(
            texts.iter().any(|(t, _)| t == "Qwen 3.5 4B"),
            "Expected Qwen 3.5 4B in texts: {:?}",
            texts.iter().map(|(t, r)| (t.as_str(), r.min.y, r.max.y)).collect::<Vec<_>>()
        );
        assert!(
            !texts.iter().any(|(t, _)| t == "Active"),
            "Saved-but-uninstalled local_model must show Download rather than a false Active badge"
        );
        let download_rect = texts
            .iter()
            .find(|(t, _)| t == "Download")
            .map(|(_, r)| *r)
            .expect("Download button must render for uninstalled cleanup models");

        let click_pos = download_rect.center();
        for events in [
            vec![
                Event::PointerMoved(click_pos),
                Event::PointerButton {
                    pos: click_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            vec![
                Event::PointerMoved(click_pos),
                Event::PointerButton {
                    pos: click_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
        ] {
            actions.clear();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 1400.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_voice_ai(ui, &p, &view, &mut ui_state, &mut actions);
                        });
                    });
                },
            );
        }
        assert!(
            actions.iter().any(|a| matches!(a, UiAction::InstallCleanupModel(_))),
            "Clicking Download must emit UiAction::InstallCleanupModel, got {actions:?}"
        );
    }

    #[test]
    fn screen_assistant_settings_render_in_desk_and_compact() {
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
        ctx.set_fonts(fonts.clone());

        let p = ThemeId::WarmCharcoal.palette();
        let settings = crate::storage::Settings {
            assistant_hotkey: Some(crate::storage::Hotkey::Pause),
            assistant_use_elevenlabs: true,
            cloud_enabled: true,
            ..Default::default()
        };
        let view = UiView {
            ollama_available: true,
            elevenlabs_key_present: true,
            ..crate::ui::make_test_view(crate::app::Page::Settings, &settings)
        };
        fn collect(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
                _ => {}
            }
        }
        let mut ui_state = SettingsUiState::default();
        for theme in ThemeId::ALL {
            let mut state = SettingsUiState { screen_assistant_open: true, ..Default::default() };
            let rendered = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_general(ui, &theme.palette(), &view, &mut state, &mut Vec::new());
                    });
                },
            );
            let mut labels = Vec::new();
            for item in &rendered.shapes {
                collect(&item.shape, &mut labels);
            }
            let row = |label: &str| labels.iter().position(|s| s == label);
            let timer = row("Close floating bar after").expect("timer row");
            assert!(row("Assistant engine").is_some_and(|engine| engine < timer), "{theme:?} {labels:?}");
            // The first screen of the small window must say which AI service gets the picture.
            let engine_bottom = rendered.shapes.iter().find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.text() == "Assistant engine" => Some(t.pos.y + t.galley.size().y),
                _ => None,
            });
            assert!(engine_bottom.is_some_and(|y| y < 600.0), "{theme:?} {engine_bottom:?}");
            assert!(labels.iter().any(|s| s.contains("The answer stays in Draftr until you dismiss it.")), "{theme:?}");
            assert!(labels.iter().any(|s| s == "2 seconds"), "{theme:?}");
        }
        // Summary card shows Screen Assistant & Configure when collapsed; drill-down shows full controls.
        for (w, h) in [(900.0, 1200.0), (450.0, 1950.0)] {
            ui_state.screen_assistant_open = false;
            let mut sum_actions = Vec::new();
            let sum_out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_general(ui, &p, &view, &mut ui_state, &mut sum_actions);
                        });
                    });
                },
            );
            let mut sum_texts = Vec::new();
            for c in &sum_out.shapes {
                collect(&c.shape, &mut sum_texts);
            }
            let sum_joined = sum_texts.join("\n");
            assert!(sum_joined.contains("Screen Assistant"));
            assert!(sum_joined.contains("Configure"));
            assert!(sum_joined.contains("Active window"));
            assert!(sum_joined.contains(settings.assistant_provider.label()));

            ui_state.screen_assistant_open = true;
            let mut actions = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_general(ui, &p, &view, &mut ui_state, &mut actions);
                        });
                    });
                },
            );
            let mut texts = Vec::new();
            for c in &out.shapes {
                collect(&c.shape, &mut texts);
            }
            let joined = texts.join("\n");
            assert!(joined.contains("Screen Assistant"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("Close floating bar after"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("Capture scope"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("Assistant engine"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("ELEVENLABS_API_KEY ready"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("ElevenLabs voice"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("Refresh voices"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("Preview"), "w={w} h={h} got:\n{joined}");
        }

        // Also verify Windows voice mode shows Windows voice selector + Preview.
        let mut win_settings = settings.clone();
        win_settings.assistant_use_elevenlabs = false;
        let win_view = UiView {
            settings: &win_settings,
            ..view
        };
        for (w, h) in [(900.0, 1200.0), (450.0, 1950.0)] {
            let mut actions = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_general(ui, &p, &win_view, &mut ui_state, &mut actions);
                        });
                    });
                },
            );
            let mut texts = Vec::new();
            for c in &out.shapes {
                collect(&c.shape, &mut texts);
            }
            let joined = texts.join("\n");
            assert!(joined.contains("Windows voice"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("System default"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("Preview"), "w={w} h={h} got:\n{joined}");
        }

        // Also verify Zonos (local on-demand) renders cleanly in Desktop & Compact across stopped/ready/running/external states.
        let zonos_settings = Settings {
            assistant_use_elevenlabs: false,
            assistant_use_zonos: true,
            assistant_zonos_voice: "Savannah_en-American_F_1".into(),
            assistant_zonos_style: ZonosVoiceStyle::Upbeat,
            assistant_zonos_speed: 1.15,
            ..settings.clone()
        };
        let zonos_view = UiView {
            settings: &zonos_settings,
            ..view
        };
        let mut zonos_state = SettingsUiState {
            screen_assistant_open: true,
            zonos_supervisor_status: crate::zonos::ZonosSupervisorStatus {
                runtime_installed: true,
                models_installed: true,
                running: false,
                cpu_fallback: false,
                in_flight: 0,
                idle_unload_secs: 180,
                voice_label: None,
                last_error: None,
            },
            zonos_local_voices: vec![
                crate::zonos::ZonosVoiceOption {
                    key: "AmericanFemale".into(),
                    label: "American Female".into(),
                },
                crate::zonos::ZonosVoiceOption {
                    key: "Savannah_en-American_F_1".into(),
                    label: "Savannah (American · F)".into(),
                },
            ],
            ..SettingsUiState::default()
        };
        for (w, h) in [(900.0, 1200.0), (450.0, 1950.0)] {
            let mut actions = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_general(ui, &p, &zonos_view, &mut zonos_state, &mut actions);
                        });
                    });
                },
            );
            let mut texts = Vec::new();
            for c in &out.shapes {
                collect(&c.shape, &mut texts);
            }
            let joined = texts.join("\n");
            assert!(joined.contains("Zonos (local · on-demand)"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("Ready · on-demand (0 MB VRAM)"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("Voice"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("Savannah (American · F)"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("Voice tone"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("Upbeat"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("Speaking speed"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("1.15x"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("Custom local server"), "w={w} h={h} got:\n{joined}");
        }

        zonos_state.zonos_supervisor_status.running = true;
        let mut zonos_running_actions = Vec::new();
        let out_running = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(450.0, 1600.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        render_general(
                            ui,
                            &p,
                            &zonos_view,
                            &mut zonos_state,
                            &mut zonos_running_actions,
                        );
                    });
                });
            },
        );
        let mut running_texts = Vec::new();
        for c in &out_running.shapes {
            collect(&c.shape, &mut running_texts);
        }
        let joined_running = running_texts.join("\n");
        assert!(joined_running.contains("Active (GPU · ~1.6 GB VRAM)"), "got:\n{joined_running}");
        assert!(joined_running.contains("Unload now"), "got:\n{joined_running}");

        // Verify missing-files badge and custom external loopback URL status badge render clearly.
        zonos_state.zonos_supervisor_status.running = false;
        zonos_state.zonos_supervisor_status.runtime_installed = false;
        let mut missing_actions = Vec::new();
        let out_missing = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(450.0, 1600.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        render_general(ui, &p, &zonos_view, &mut zonos_state, &mut missing_actions);
                    });
                });
            },
        );
        let mut missing_texts = Vec::new();
        for c in &out_missing.shapes {
            collect(&c.shape, &mut missing_texts);
        }
        let joined_missing = missing_texts.join("\n");
        assert!(joined_missing.contains("Local Zonos files not found"), "got:\n{joined_missing}");
        assert!(joined_missing.contains("Refresh"), "got:\n{joined_missing}");
        assert!(
            !joined_missing.contains("%LOCALAPPDATA%"),
            "missing-files state should hide raw env-var paths until expanded, got:\n{joined_missing}"
        );
        assert!(
            joined_missing.contains("Manual setup paths"),
            "missing-files state should offer expandable Manual setup paths disclosure, got:\n{joined_missing}"
        );
        zonos_state.zonos_paths_open = true;
        let mut expanded_actions = Vec::new();
        let out_expanded = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(450.0, 1600.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        render_general(ui, &p, &zonos_view, &mut zonos_state, &mut expanded_actions);
                    });
                });
            },
        );
        let mut expanded_texts = Vec::new();
        for c in &out_expanded.shapes {
            collect(&c.shape, &mut expanded_texts);
        }
        let joined_expanded = expanded_texts.join("\n");
        assert!(
            joined_expanded.contains("%LOCALAPPDATA%"),
            "expanding Manual setup paths must reveal exact install paths, got:\n{joined_expanded}"
        );

        let mut ext_settings = zonos_settings.clone();
        ext_settings.assistant_zonos_url = "http://127.0.0.1:1929".into();
        let ext_view = UiView {
            settings: &ext_settings,
            ..view
        };
        zonos_state.zonos_url_input = "http://127.0.0.1:1929".into();
        zonos_state.zonos_status = Some(crate::tts::ZonosStatus {
            reachable: false,
            detail: "connection closed while probing Zonos on custom loopback port 1929 before receiving headers".into(),
            ..Default::default()
        });
        let mut ext_actions = Vec::new();
        let out_ext = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(450.0, 1600.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        render_general(ui, &p, &ext_view, &mut zonos_state, &mut ext_actions);
                    });
                });
            },
        );
        let mut ext_texts = Vec::new();
        for c in &out_ext.shapes {
            collect(&c.shape, &mut ext_texts);
        }
        let joined_ext = ext_texts.join("\n");
        assert!(joined_ext.contains("Unavailable — text kept"), "got:\n{joined_ext}");
        assert!(joined_ext.contains("Check"), "got:\n{joined_ext}");
        assert!(SettingsSection::General.keywords().contains("zonos"));
        assert!(SettingsSection::General.keywords().contains("speed"));
        assert!(SettingsSection::General.keywords().contains("tone"));

        // Verify a missing saved Zonos voice surfaces a fallback indicator instead of silently hiding the mismatch.
        let missing_voice_settings = Settings {
            assistant_zonos_voice: "DeletedSpeaker_en-American_F_1".into(),
            ..zonos_settings.clone()
        };
        let missing_voice_view = UiView {
            settings: &missing_voice_settings,
            ..view
        };
        let mut missing_voice_state = SettingsUiState {
            screen_assistant_open: true,
            zonos_supervisor_status: crate::zonos::ZonosSupervisorStatus {
                runtime_installed: true,
                models_installed: true,
                ..Default::default()
            },
            zonos_local_voices: zonos_state.zonos_local_voices.clone(),
            ..SettingsUiState::default()
        };
        let mut mv_actions = Vec::new();
        let out_mv = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(450.0, 1950.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        render_general(
                            ui,
                            &p,
                            &missing_voice_view,
                            &mut missing_voice_state,
                            &mut mv_actions,
                        );
                    });
                });
            },
        );
        let mut mv_texts = Vec::new();
        for c in &out_mv.shapes {
            collect(&c.shape, &mut mv_texts);
        }
        let joined_mv = mv_texts.join("\n");
        assert!(
            joined_mv.contains("(missing — using default)"),
            "got:\n{joined_mv}"
        );
        assert!(
            joined_mv.contains("replies will use the default voice"),
            "got:\n{joined_mv}"
        );

        // Also verify Gemini Live view shows Live model row, Live voice + Preview, and hides Spoken voice row.
        let mut live_settings = settings.clone();
        live_settings.assistant_provider = PromptProvider::Gemini;
        live_settings.assistant_live_mode = true;
        let live_view = UiView {
            settings: &live_settings,
            api_keys_present: (false, false, true),
            ..view
        };
        for (w, h) in [(900.0, 1200.0), (450.0, 1950.0)] {
            let mut actions = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_general(ui, &p, &live_view, &mut ui_state, &mut actions);
                        });
                    });
                },
            );
            let mut texts = Vec::new();
            for c in &out.shapes {
                collect(&c.shape, &mut texts);
            }
            let joined = texts.join("\n");
            assert!(joined.contains("your voice only when you finish"), "{joined}");
            assert!(joined.contains("Gemini Live (Instant voice)"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("Live voice"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("Live model"), "w={w} h={h} got:\n{joined}");
            assert!(joined.contains("Preview"), "w={w} h={h} got:\n{joined}");
            assert!(!joined.contains("Spoken voice"), "w={w} h={h} got:\n{joined}");
        }
    }

    #[test]
    fn settings_integrations_search_matching_covers_mcp_cli_deeplinks_vibe_and_calls() {
        for query in [
            "integrations",
            "mcp",
            "claude desktop",
            "cursor",
            "antigravity",
            "vscode",
            "cli",
            "deep links",
            "hkcu",
            "vibe coding",
            "call auto detect",
            "toolbox",
            "plugins",
            "skills",
            "commands",
        ] {
            assert!(
                section_matches(SettingsSection::Integrations, query, false),
                "SettingsSection::Integrations must match search query {query:?}"
            );
        }
        assert!(section_matches(SettingsSection::VoiceAi, "llama server", false));
        assert!(section_matches(SettingsSection::VoiceAi, "vram unload", false));
        for query in ["ai rewording", "keep words", "tighten"] {
            assert!(section_matches(SettingsSection::VoiceAi, query, false), "{query} full");
            assert!(section_matches(SettingsSection::VoiceAi, query, true), "{query} dictation_only");
        }
        for hidden_query in [
            "writing preferences",
            "tone & style",
            "style",
            "dictation tone",
            "compare your own text",
            "explore five ai rewrites",
            "generate all five",
            "presets",
            "fine-tune",
            "lowercase first letter",
            "drop final period",
            "keep contractions",
            "filler words",
            "auto cleanup level",
            "app exceptions",
            "auto-match by app",
            "app tone",
            "casual",
            "polished",
            "technical",
            "very casual",
            "excited",
            "writing samples",
            "saved samples",
            "formatting",
        ] {
            assert!(
                section_matches(SettingsSection::VoiceAi, hidden_query, false),
                "{hidden_query} must match in Full Workspace"
            );
            assert!(
                !section_matches(SettingsSection::VoiceAi, hidden_query, true),
                "{hidden_query} must NOT match in Dictation Only"
            );
        }
        assert!(section_matches(SettingsSection::General, "mouse button", false));
        assert!(section_matches(SettingsSection::General, "stacked messages", false));
        assert!(section_matches(SettingsSection::Appearance, "screen share", false));
        assert!(!section_matches(SettingsSection::Appearance, "creator mode", false));
    }

    #[test]
    fn settings_local_ai_integrations_and_hotkey_modal_render_and_register_tour_anchors() {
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
        ctx.set_fonts(fonts.clone());

        let p = ThemeId::Obsidian.palette();
        crate::theme::apply(&ctx, &p, 1.0);

        let settings = crate::storage::Settings {
            vibe_coding_roots: vec![r"C:\dev\draftr".into()],
            ..Default::default()
        };
        let tour_registry = crate::tour::TourRegistry::new();
        let view = UiView {
            tour_registry: &tour_registry,
            ..crate::ui::make_test_view(crate::app::Page::Settings, &settings)
        };

        fn collect(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
                _ => {}
            }
        }

        // 1. Voice & AI registers `settings.local_ai` and renders grouped rows + Download more modal
        let mut ui_state = SettingsUiState {
            section: SettingsSection::VoiceAi,
            ..Default::default()
        };
        for (w, h) in [(900.0, 1400.0), (480.0, 1800.0)] {
            ui_state.voice_modal = 0;
            tour_registry.begin_frame();
            let mut actions = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_settings(ui, &p, &view, &mut ui_state, &mut actions);
                        });
                    });
                },
            );
            assert!(
                tour_registry.rect_of("settings.local_ai").is_some(),
                "Voice & AI must register settings.local_ai TourRegistry anchor at {w}x{h}"
            );
            let mut texts = Vec::new();
            out.shapes.iter().for_each(|c| collect(&c.shape, &mut texts));
            let joined = texts.join("\n");
            assert!(joined.contains("Voice recognition"));
            assert!(joined.contains("In-app Dictate AI cleanup"));
            assert!(joined.contains("AI model"));
            assert!(joined.contains("AI rewording"));
            assert!(!joined.contains("Writing mode"));
            assert!(joined.contains("App exceptions"));
            assert!(
                tour_registry.rect_of("settings.writing_preferences").is_some(),
                "Voice & AI must register settings.writing_preferences TourRegistry anchor at {w}x{h}"
            );
            assert!(
                tour_registry.rect_of("style.cards").is_some(),
                "Voice & AI must register style.cards TourRegistry anchor at {w}x{h}"
            );
            let tone_rect = tour_registry.rect_of("settings.dictation_tone").expect("dictation tone module");
            assert!(tone_rect.width() <= w, "dictation tone must fit available width");
            assert!(tone_rect.height() > 180.0, "Proof sheet and level control must render at {w}: {tone_rect:?}");
            if w >= 600.0 {
                for tone in ["Very casual", "Casual", "Neutral", "Formal", "Excited"] {
                    assert!(texts.iter().any(|item| item == tone), "missing tone {tone}");
                }
            } else {
                assert!(texts.iter().any(|item| item == "Neutral"), "missing active tone Neutral at {w}");
            }

            ui_state.voice_modal = 2;
            ui_state.voice_ai_tab = 1;
            let mut modal_actions = Vec::new();
            let mut modal_out = egui::FullOutput::default();
            for _ in 0..2 {
                modal_actions.clear();
                modal_out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                render_settings(ui, &p, &view, &mut ui_state, &mut modal_actions);
                            });
                        });
                    },
                );
            }
            let mut modal_texts = Vec::new();
            modal_out
                .shapes
                .iter()
                .for_each(|c| collect(&c.shape, &mut modal_texts));
            let modal_joined = modal_texts.join("\n");
            assert!(modal_joined.contains("Qwen 2.5 1.5B Instruct (Q4_K_M)"));
            assert!(modal_joined.contains("Qwen 3 4B (Q4_K_M)"));
            if w >= 600.0 {
                assert!(modal_joined.contains("Qwen 2.5 7B Instruct (Q4_K_M)"));
            }
        }
        ui_state.voice_modal = 0;

        // 2. Integrations registers `settings.integrations` and renders all 5 workbench cards
        ui_state.section = SettingsSection::Integrations;
        ui_state.mcp_access_warning = Some("Unsaved · was on");
        assert_eq!(settings_section_summary(SettingsSection::Integrations, &view, &ui_state),
            "Unsaved · was on");
        for (w, h) in [(900.0, 1400.0), (480.0, 2200.0)] {
            tour_registry.begin_frame();
            let mut actions = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_settings(ui, &p, &view, &mut ui_state, &mut actions);
                        });
                    });
                },
            );
            assert!(
                tour_registry.rect_of("settings.integrations").is_some(),
                "Integrations must register settings.integrations TourRegistry anchor at {w}x{h}"
            );
            let mut texts = Vec::new();
            out.shapes.iter().for_each(|c| collect(&c.shape, &mut texts));
            let joined = texts.join("\n");
            assert!(joined.contains("Local MCP Server (Draftr.exe mcp)"));
            assert!(joined.contains("Copy Claude Desktop"));
            assert!(joined.contains("Copy Cursor"));
            assert!(joined.contains("Copy Antigravity"));
            assert!(joined.contains("Copy VS Code"));
            assert!(joined.contains("Test MCP Handshake"));
            assert!(joined.contains("Allow MCP/CLI writes"));
            assert!(joined.contains("Unsaved · was on"));
            assert!(!joined.contains("Read-only default"));
            assert!(joined.contains("Local CLI (draftr-cli.exe)"));
            assert!(joined.contains("draftr-cli meetings list --json"));
            assert!(joined.contains("Deep Links (draftr://)"));
            assert!(joined.contains("Call Auto-Detect"));
            assert!(joined.contains("Vibe Coding (@file & variables)"));
            assert!(joined.contains("Re-index workspaces"));
            assert!(joined.contains("My Tools & Commands (Toolbox)"));
            assert!(joined.contains("Create starter"));
        }

        // 3. Hotkey modal renders mouse-button quick bindings with non-consuming advisory
        let mut hk_state = HotkeyModalState {
            open: true,
            listening: true,
            captured_value: "ctrl_r".into(),
            captured_label: "Right Ctrl".into(),
            ..Default::default()
        };
        let mut hk_actions = Vec::new();
        let mut hk_out = egui::FullOutput::default();
        for _ in 0..2 {
            hk_out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 720.0))),
                    ..Default::default()
                },
                |ctx| {
                    render_hotkey_modal(ctx, &p, &mut hk_state, &mut hk_actions);
                },
            );
        }
        let mut hk_texts = Vec::new();
        hk_out
            .shapes
            .iter()
            .for_each(|c| collect(&c.shape, &mut hk_texts));
        let hk_joined = hk_texts.join("\n");
        assert!(hk_joined.contains("Mouse buttons"));
        assert!(hk_joined.contains("Mouse Back"));
        assert!(hk_joined.contains("Mouse Forward"));
        assert!(hk_joined.contains("Mouse Middle"));
        assert!(!hk_joined.contains("Non-consuming"), "mouse advisory should live in (?) hover tooltip");
    }

    #[test]
    fn zoom_slider_is_compact_previews_during_drag_and_commits_on_release() {
        use crate::storage::Settings;
        use crate::theme::{LayoutId, ThemeId};

        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        fonts.families.insert(
            egui::FontFamily::Name("semibold".into()),
            fonts
                .families
                .get(&egui::FontFamily::Proportional)
                .cloned()
                .unwrap_or_default(),
        );
        fonts.families.insert(
            egui::FontFamily::Name("humanist".into()),
            fonts
                .families
                .get(&egui::FontFamily::Proportional)
                .cloned()
                .unwrap_or_default(),
        );
        ctx.set_fonts(fonts.clone());

        let p = ThemeId::ClassicBlueprint.palette();
        let mut settings = Settings {
            layout: LayoutId::Sidebar,
            zoom: 1.0,
            ..Settings::default()
        };

        let mut ui_state = SettingsUiState {
            section: SettingsSection::Appearance,
            ..Default::default()
        };

        // 1. Verify compact slider & Reset button geometry (<= 24 px height)
        let mut slider_rect = egui::Rect::NOTHING;
        let mut reset_btn_rect = egui::Rect::NOTHING;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(780.0, 400.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let applied_zoom = settings.zoom;
                    setting_row(ui, &p, "Text size / Zoom", Some("desc"), |ui| {
                        let mut zoom = ui_state.zoom_draft.unwrap_or(applied_zoom);
                        compact_slider_scope(ui, &p, |ui| {
                            reset_btn_rect = compact_reset_btn(ui, &p, true).rect;
                            let slider = Slider::new(&mut zoom, 0.85..=1.60)
                                .step_by(0.05)
                                .show_value(false)
                                .trailing_fill(true);
                            slider_rect = ui.add(slider).rect;
                            compact_readout_pill(ui, &p, "100%", false);
                        });
                    });
                });
            },
        );
        assert!(
            slider_rect.height() <= 24.0,
            "Compact zoom slider must stay <= 24px tall to match 20px toggles, got {}",
            slider_rect.height()
        );
        assert!(
            reset_btn_rect.height() <= 24.0,
            "Compact Reset button must stay <= 24px tall, got {}",
            reset_btn_rect.height()
        );

        let run_appearance_frame = |ui_state: &mut SettingsUiState,
                                    settings: &Settings,
                                    events: Vec<Event>,
                                    actions: &mut Vec<UiAction>| {
            let view = crate::ui::make_test_view(crate::app::Page::Settings, settings);
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(780.0, 1600.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_appearance(ui, &p, &view, ui_state, actions);
                        });
                    });
                },
            );
            let mut texts = Vec::new();
            fn collect_t(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
                match shape {
                    egui::epaint::Shape::Text(t) => out.push((
                        t.galley.text().to_owned(),
                        egui::Rect::from_min_size(t.pos, t.galley.size()),
                    )),
                    egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect_t(s, out)),
                    _ => {}
                }
            }
            out.shapes
                .iter()
                .for_each(|c| collect_t(&c.shape, &mut texts));
            texts
        };

        // 2. Locate real slider & Reset positions inside render_appearance
        let mut init_actions = Vec::new();
        let init_texts = run_appearance_frame(&mut ui_state, &settings, vec![], &mut init_actions);
        let pct_rect = init_texts
            .iter()
            .find(|(t, _)| t == "100%")
            .map(|(_, r)| *r)
            .expect("100% readout pill must render in Appearance");
        let real_reset_rect = init_texts
            .iter()
            .find(|(t, _)| t == "Reset")
            .map(|(_, r)| *r)
            .expect("Reset button must render in Appearance");
        let start_pos = pos2((pct_rect.right() + real_reset_rect.left()) * 0.5, pct_rect.center().y);
        let drag_pos = pos2(real_reset_rect.left() - 22.0, pct_rect.center().y);

        // 3. Press and drag mid-flight: must hold zoom_draft, show live preview, and emit ZERO SetZoom
        let mut mid_actions = Vec::new();
        let _ = run_appearance_frame(
            &mut ui_state,
            &settings,
            vec![
                Event::PointerMoved(start_pos),
                Event::PointerButton {
                    pos: start_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut mid_actions,
        );
        let mid_texts = run_appearance_frame(
            &mut ui_state,
            &settings,
            vec![Event::PointerMoved(drag_pos)],
            &mut mid_actions,
        );
        let mid_joined: String = mid_texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
        assert!(
            mid_actions.iter().all(|a| !matches!(a, UiAction::SetZoom(_))),
            "Mid-drag must NOT emit UiAction::SetZoom (would cause zoom feedback glitch), got {mid_actions:?}"
        );
        assert!(
            ui_state.zoom_draft.is_some_and(|z| z > 1.05),
            "Expected zoom_draft > 1.05 during drag, got {:?}",
            ui_state.zoom_draft
        );
        assert!(mid_joined.contains("Live preview"));
        assert!(mid_joined.contains("Release slider to apply"));

        // 4. Release pointer: must clear zoom_draft and emit exactly ONE SetZoom(> 1.05)
        let mut release_actions = Vec::new();
        let _ = run_appearance_frame(
            &mut ui_state,
            &settings,
            vec![Event::PointerButton {
                pos: drag_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            &mut release_actions,
        );
        assert!(ui_state.zoom_draft.is_none());
        let zoom_commits: Vec<f32> = release_actions
            .iter()
            .filter_map(|a| match a {
                UiAction::SetZoom(z) => Some(*z),
                _ => None,
            })
            .collect();
        assert_eq!(
            zoom_commits.len(),
            1,
            "Expected exactly 1 SetZoom on release, got {zoom_commits:?}"
        );
        assert!(zoom_commits[0] > 1.05);

        // 5. Apply committed zoom, then click Reset -> emits SetZoom(1.0)
        settings.zoom = zoom_commits[0];
        let mut dummy_actions = Vec::new();
        let mut reset_actions = Vec::new();
        let _ = run_appearance_frame(
            &mut ui_state,
            &settings,
            vec![
                Event::PointerMoved(real_reset_rect.center()),
                Event::PointerButton {
                    pos: real_reset_rect.center(),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut dummy_actions,
        );
        let _ = run_appearance_frame(
            &mut ui_state,
            &settings,
            vec![Event::PointerButton {
                pos: real_reset_rect.center(),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            &mut reset_actions,
        );
        assert!(
            reset_actions
                .iter()
                .any(|a| matches!(a, UiAction::SetZoom(z) if (*z - 1.0).abs() < 0.001)),
            "Clicking Reset must emit SetZoom(1.0), got {reset_actions:?}"
        );
        assert!(ui_state.zoom_draft.is_none());
    }

    #[test]
    fn system_diagnostics_card_renders_actions_and_crash_badge_at_compact_and_desk() {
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
        ctx.set_fonts(fonts.clone());
        let p = ThemeId::ClassicBlueprint.palette();
        crate::theme::apply(&ctx, &p, 1.0);

        let state = SettingsUiState {
            section: SettingsSection::System,
            diagnostics_summary: "Version: v1.5.2 | Speech: Parakeet | Data: %APPDATA%\\Draftr".into(),
            has_recent_crash: true,
            recent_error_count: 2,
            ..Default::default()
        };

        for w in [450.0_f32, 780.0_f32] {
            let mut actions = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(w, 900.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_system_diagnostics_card(ui, &p, false, &state, &mut actions);
                    });
                },
            );
            let mut texts = Vec::new();
            fn collect_diag_t(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
                match shape {
                    egui::epaint::Shape::Text(t) => out.push((
                        t.galley.text().to_owned(),
                        egui::Rect::from_min_size(t.pos, t.galley.size()),
                    )),
                    egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect_diag_t(s, out)),
                    _ => {}
                }
            }
            out.shapes.iter().for_each(|c| collect_diag_t(&c.shape, &mut texts));
            let joined: String = texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
            assert!(joined.contains("Crash report saved"));
            assert!(joined.contains("Copy diagnostics"));
            assert!(joined.contains("Report a bug"));
            for (label, rect) in &texts {
                if label == "Copy diagnostics" || label == "Report a bug" {
                    assert!(
                        rect.right() <= w + 1.0,
                        "Button '{label}' overflowed width {w}: {rect:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn wispr_style_cards_and_modals_emit_tone_update_and_render_progress() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "serif"] {
            fonts.families.insert(FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts.clone());
        let p = ThemeId::CadSlate.palette();
        crate::theme::apply(&ctx, &p, 1.0);

        let settings = Settings {
            cleanup: true,
            local_ai_backend: LocalAiBackend::BuiltIn,
            auto_app_tone: true,
            app_tone_rules: vec![crate::app_tone::AppToneRule {
                app: "Slack".into(),
                tone: TonePreset::Default,
            }],
            ..Settings::default()
        };
        let model_status = ModelStatusSnapshot {
            active_speech_id: PARAKEET_ID.into(),
            parakeet_installed: true,
            install_active: true,
            install_kind: "local_llm".into(),
            install_target_id: "qwen2.5-1.5b".into(),
            install_stage: "Downloading weights...".into(),
            install_progress: 0.45,
            benchmark_active: true,
            benchmark_stage: "Testing qwen3.5:4b...".into(),
            benchmark_progress: 0.5,
            ..Default::default()
        };
        let stores = crate::ui::test_stores();
        let mut builtin_status = stores.local_llm_status.clone();
        builtin_status.runtime_installed = true;
        let mut builtin_installed_ids = stores.installed_local_llm_ids.clone();
        builtin_installed_ids.insert("qwen2.5-1.5b".into());
        let tour_registry = crate::tour::TourRegistry::new();
        let view = UiView {
            ollama_available: true,
            model_status: &model_status,
            local_llm_status: &builtin_status,
            installed_local_llm_ids: &builtin_installed_ids,
            tour_registry: &tour_registry,
            ..crate::ui::make_test_view(crate::app::Page::Settings, &settings)
        };

        let mut ui_state = SettingsUiState {
            section: SettingsSection::VoiceAi,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 2200.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        render_voice_ai(ui, &p, &view, &mut ui_state, &mut actions);
                    });
                });
            },
        );
        fn collect_t(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    out.push((t.galley.text().to_owned(), egui::Rect::from_min_size(t.pos, t.galley.size())));
                }
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect_t(s, out)),
                _ => {}
            }
        }
        let mut texts = Vec::new();
        out.shapes.iter().for_each(|c| collect_t(&c.shape, &mut texts));
        let joined: String = texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
        assert!(joined.contains("GPU memory"));
        assert!(joined.contains("Installing Qwen 2.5 1.5B"));
        assert!(joined.contains("Benchmarking local AI writing models"));
        assert!(joined.contains("App exceptions"));
        assert!(joined.contains("Auto-match by app"));
        assert!(joined.contains("Slack"));
        assert!(joined.contains("Work context · Neutral"));
        assert!(texts.iter().any(|(t, _)| t == "Neutral"));

        // Removing the Slack exception emits DeleteAppToneRule(0).
        let remove_rect = ctx
            .read_response(Id::new(("app_tone_remove", 0usize)))
            .map(|r| r.rect)
            .expect("App exception remove button must exist");
        let remove_pos = remove_rect.center();
        for events in [
            vec![
                Event::PointerMoved(remove_pos),
                Event::PointerButton {
                    pos: remove_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            vec![
                Event::PointerMoved(remove_pos),
                Event::PointerButton {
                    pos: remove_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
        ] {
            actions.clear();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 2200.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_voice_ai(ui, &p, &view, &mut ui_state, &mut actions);
                        });
                    });
                },
            );
        }
        assert!(
            actions.iter().any(|a| matches!(a, UiAction::DeleteAppToneRule(0))),
            "Clicking remove icon must emit DeleteAppToneRule(0), got {actions:?}"
        );

        // Adding a rule inline emits AddAppToneRule with ToneRuleSource::Style.
        ui_state.style_ui.exception_app_input = "Notion".into();
        let add_out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 2200.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        render_voice_ai(ui, &p, &view, &mut ui_state, &mut actions);
                    });
                });
            },
        );
        let mut add_texts = Vec::new();
        add_out.shapes.iter().for_each(|c| collect_t(&c.shape, &mut add_texts));
        let add_pos = add_texts
            .iter()
            .find(|(t, _)| t == "Add")
            .map(|(_, r)| r.center())
            .expect("Add button must render in App exceptions");
        for events in [
            vec![
                Event::PointerMoved(add_pos),
                Event::PointerButton {
                    pos: add_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            vec![
                Event::PointerMoved(add_pos),
                Event::PointerButton {
                    pos: add_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
        ] {
            actions.clear();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 2200.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_voice_ai(ui, &p, &view, &mut ui_state, &mut actions);
                        });
                    });
                },
            );
        }
        assert!(
            actions.iter().any(|a| matches!(
                a,
                UiAction::AddAppToneRule {
                    app,
                    tone: TonePreset::Default,
                    source: ToneRuleSource::Style,
                } if app == "Notion"
            )),
            "Clicking Add must emit AddAppToneRule with ToneRuleSource::Style, got {actions:?}"
        );
        ui_state.style_ui.exception_app_input.clear();

        // Verify modals 1 and 2 fit inside 480x760 Compact as well as wide viewports.
        for modal in [1u8, 2] {
            ui_state.voice_modal = modal;
            for (w, h) in [(900.0_f32, 1200.0_f32), (480.0_f32, 760.0_f32)] {
                let mut modal_out = egui::FullOutput::default();
                for _ in 0..2 {
                    actions.clear();
                    modal_out = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| {
                                render_voice_ai(ui, &p, &view, &mut ui_state, &mut actions);
                            });
                        },
                    );
                }
                let mut m_texts = Vec::new();
                modal_out.shapes.iter().for_each(|c| collect_t(&c.shape, &mut m_texts));
                assert!(
                    m_texts.iter().any(|(t, _)| t == "Done"),
                    "Modal {modal} must render visible Done button at {w}x{h}"
                );
                for (lbl, rect) in &m_texts {
                    if lbl == "Done" || lbl == "Voice recognition model" || lbl == "AI writing model & benchmarks" {
                        assert!(
                            rect.left() >= -1.0
                                && rect.top() >= -1.0
                                && rect.right() <= w + 1.0
                                && rect.bottom() <= h + 1.0,
                            "Modal {modal} text '{lbl}' overflowed {w}x{h}: {rect:?}"
                        );
                    }
                }
                if modal == 2 {
                    assert_no_overlap(&m_texts, "Installed", "Download more", &format!("Modal 2 {w}x{h}"));
                    assert_no_overlap(&m_texts, "Download more", "Benchmark all", &format!("Modal 2 {w}x{h}"));
                    for btn_lbl in ["Installed", "Download more", "Benchmark all"] {
                        let (_, brect) = m_texts
                            .iter()
                            .find(|(t, _)| t == btn_lbl)
                            .unwrap_or_else(|| panic!("Modal 2 missing '{btn_lbl}' at {w}x{h}"));
                        assert!(
                            brect.left() >= -1.0 && brect.right() <= w + 1.0,
                            "Modal 2 '{btn_lbl}' clipped horizontally at {w}x{h}: {brect:?}"
                        );
                    }
                }
            }
        }

        // Fresh install without Built-in AI installed or running hides "GPU memory".
        let fresh_stores = crate::ui::test_stores();
        let mut fresh_view = UiView {
            local_llm_status: &fresh_stores.local_llm_status,
            installed_local_llm_ids: &fresh_stores.installed_local_llm_ids,
            ..view
        };
        let _ = &mut fresh_view;
        let mut fresh_state = SettingsUiState {
            section: SettingsSection::VoiceAi,
            ..Default::default()
        };
        let fresh_ctx = egui::Context::default();
        fresh_ctx.set_fonts(fonts.clone());
        crate::theme::apply(&fresh_ctx, &p, 1.0);
        let fresh_out = fresh_ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 1120.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        render_voice_ai(ui, &p, &fresh_view, &mut fresh_state, &mut actions);
                    });
                });
            },
        );
        let mut fresh_texts = Vec::new();
        fresh_out.shapes.iter().for_each(|c| collect_t(&c.shape, &mut fresh_texts));
        let fresh_joined: String = fresh_texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
        assert!(
            !fresh_joined.contains("GPU memory"),
            "GPU memory must stay hidden on fresh install when Built-in AI is neither installed nor running"
        );
        assert!(
            !fresh_joined.contains("Prompt Lab and Meetings"),
            "AI writing cleanup help text must not claim it powers Prompt Lab and Meetings"
        );

        // Voice modal keyboard containment: focuses Done on open, wraps Tab / Shift+Tab inside modal,
        // and restores focus to triggering Change button on Esc.
        let kb_ctx = egui::Context::default();
        kb_ctx.set_fonts(fonts);
        crate::theme::apply(&kb_ctx, &p, 1.0);
        let mut kb_state = SettingsUiState {
            section: SettingsSection::VoiceAi,
            ..Default::default()
        };
        let run_kb_voice = |ctx: &egui::Context, state: &mut SettingsUiState, events: Vec<Event>| {
            let mut kb_actions = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 900.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_voice_ai(ui, &p, &view, state, &mut kb_actions);
                    });
                },
            );
            (out, kb_actions)
        };
        let (init_out, _) = run_kb_voice(&kb_ctx, &mut kb_state, Vec::new());
        let mut init_texts = Vec::new();
        init_out.shapes.iter().for_each(|c| collect_t(&c.shape, &mut init_texts));
        let change_pos = init_texts
            .iter()
            .find(|(t, _)| t == "Change")
            .map(|(_, r)| r.center())
            .expect("Voice recognition Change button must render");
        for pressed in [true, false] {
            run_kb_voice(
                &kb_ctx,
                &mut kb_state,
                vec![
                    Event::PointerMoved(change_pos),
                    Event::PointerButton {
                        pos: change_pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        assert_eq!(kb_state.voice_modal, 1, "Clicking Change must open Modal 1");
        let opener_id = kb_ctx
            .data(|d| d.get_temp::<Id>(Id::new("voice_modal_opener_id")))
            .expect("Opener Change button ID must be recorded");
        // Settle initial focus on Done.
        let _ = run_kb_voice(&kb_ctx, &mut kb_state, Vec::new());
        let modal_ids: Vec<Id> = kb_ctx.data(|d| {
            d.get_temp(Id::new(("voice_modal_focus_ids", 1u8)))
                .unwrap_or_default()
        });
        assert!(modal_ids.len() >= 3, "Modal 1 should record interactive widgets: {modal_ids:?}");
        let done_id = modal_ids[0];
        assert!(
            kb_ctx.data(|d| d.get_temp::<egui::LayerId>(Id::new("voice_modal_layer_id"))).is_none(),
            "In-page drill-down must not register a floating voice_modal_layer_id"
        );
        assert_eq!(kb_ctx.memory(|m| m.focused()), Some(done_id), "Drill-down open must focus Done");

        // Tab advances across drill-down controls inside the page.
        let mut visited = std::collections::HashSet::new();
        for _ in 0..8 {
            let _ = run_kb_voice(
                &kb_ctx,
                &mut kb_state,
                vec![Event::Key {
                    key: egui::Key::Tab,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
            );
            let _ = run_kb_voice(&kb_ctx, &mut kb_state, Vec::new());
            let cur = kb_ctx
                .memory(|m| m.focused())
                .expect("Tab inside drill-down must keep a widget focused");
            visited.insert(cur);
        }
        assert!(
            visited.len() >= 2,
            "Tab inside drill-down must advance across controls, only visited {visited:?}"
        );

        // Esc closes drill-down and restores focus to the triggering Change button.
        let _ = run_kb_voice(
            &kb_ctx,
            &mut kb_state,
            vec![Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(kb_state.voice_modal, 0, "Esc must close Voice drill-down");
        assert_eq!(
            kb_ctx.memory(|m| m.focused()),
            Some(opener_id),
            "Esc close must restore focus to triggering Change button"
        );

        // Re-opening Modal 1 and clicking Done also restores focus to the triggering Change button.
        let _ = run_kb_voice(&kb_ctx, &mut kb_state, Vec::new());
        for pressed in [true, false] {
            run_kb_voice(
                &kb_ctx,
                &mut kb_state,
                vec![
                    Event::PointerMoved(change_pos),
                    Event::PointerButton {
                        pos: change_pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        assert_eq!(kb_state.voice_modal, 1);
        let (reopen_out, _) = run_kb_voice(&kb_ctx, &mut kb_state, Vec::new());
        let mut reopen_texts = Vec::new();
        reopen_out.shapes.iter().for_each(|c| collect_t(&c.shape, &mut reopen_texts));
        let done_pos = reopen_texts
            .iter()
            .find(|(t, _)| t == "Done")
            .map(|(_, r)| r.center())
            .expect("Done button must render in drill-down 1");
        for pressed in [true, false] {
            run_kb_voice(
                &kb_ctx,
                &mut kb_state,
                vec![
                    Event::PointerMoved(done_pos),
                    Event::PointerButton {
                        pos: done_pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        assert_eq!(kb_state.voice_modal, 0, "Clicking Done must close Voice drill-down");
        assert_eq!(
            kb_ctx.memory(|m| m.focused()),
            Some(opener_id),
            "Done close must restore focus to triggering Change button"
        );

        // Open drill-down 1 and open its Speech engine / language popup; Esc must close popup without closing drill-down 1.
        let _ = run_kb_voice(&kb_ctx, &mut kb_state, Vec::new());
        for pressed in [true, false] {
            run_kb_voice(
                &kb_ctx,
                &mut kb_state,
                vec![
                    Event::PointerMoved(change_pos),
                    Event::PointerButton {
                        pos: change_pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        let _ = run_kb_voice(&kb_ctx, &mut kb_state, Vec::new());
        kb_ctx.memory_mut(|m| m.open_popup(egui::Id::new("voice_modal_test_popup")));
        assert!(kb_ctx.memory(|m| m.any_popup_open()));
        let _ = run_kb_voice(
            &kb_ctx,
            &mut kb_state,
            vec![Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(
            kb_state.voice_modal, 1,
            "First Esc with an open ComboBox popup must leave Modal 1 open"
        );
        kb_ctx.memory_mut(|m| m.close_popup());
        let _ = run_kb_voice(
            &kb_ctx,
            &mut kb_state,
            vec![Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        assert_eq!(kb_state.voice_modal, 0, "Second Esc after popup closes must dismiss Modal 1");

        fn assert_no_overlap(texts: &[(String, egui::Rect)], a: &str, b: &str, ctx_lbl: &str) {
            let Some((_, ra)) = texts.iter().find(|(t, _)| t.contains(a)) else {
                panic!("{ctx_lbl}: missing text '{a}'");
            };
            let Some((_, rb)) = texts.iter().find(|(t, _)| t.contains(b)) else {
                panic!("{ctx_lbl}: missing text '{b}'");
            };
            let same_row = ra.top() < rb.bottom() - 2.0 && rb.top() < ra.bottom() - 2.0;
            if same_row {
                assert!(
                    ra.right() <= rb.left() + 2.0 || rb.right() <= ra.left() + 2.0,
                    "{ctx_lbl}: '{a}' {ra:?} overlapped '{b}' {rb:?}"
                );
            }
        }

        // Verify cleanup=false with running BuiltIn keeps Unload now reachable,
        // does not trigger false Ollama-offline callouts (empty or populated Ollama models),
        // resolves switched local_ai_model_id over stale running model_id,
        // and avoids horizontal collisions on both desktop and 480x760 Compact.
        let running_status = crate::local_llm::LocalLlmStatus {
            runtime_installed: true,
            running: true,
            model_id: Some("qwen2.5-1.5b".to_owned()),
            ..stores.local_llm_status.clone()
        };
        let mut both_ids = std::collections::HashSet::new();
        both_ids.insert("qwen2.5-1.5b".to_owned());
        both_ids.insert("qwen3-4b".to_owned());
        let off_switched_settings = Settings {
            cleanup: false,
            local_ai_backend: LocalAiBackend::BuiltIn,
            local_ai_model_id: "qwen3-4b".into(),
            ..Settings::default()
        };
        let ollama_models = vec!["qwen3.5:4b".to_owned()];
        let idle_model_status = ModelStatusSnapshot {
            active_speech_id: PARAKEET_ID.into(),
            parakeet_installed: true,
            ..Default::default()
        };
        let view_off = UiView {
            settings: &off_switched_settings,
            ollama_available: false,
            models: &ollama_models,
            model_status: &idle_model_status,
            local_llm_status: &running_status,
            installed_local_llm_ids: &both_ids,
            ..view
        };
        assert_eq!(resolved_builtin_model_id(&view_off), "qwen3-4b");

        for (w, h) in [(900.0_f32, 900.0_f32), (480.0_f32, 760.0_f32)] {
            ui_state.voice_modal = 0;
            let mut row_out = egui::FullOutput::default();
            for _ in 0..2 {
                actions.clear();
                row_out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                render_voice_ai(ui, &p, &view_off, &mut ui_state, &mut actions);
                            });
                        });
                    },
                );
            }
            let mut r_texts = Vec::new();
            row_out.shapes.iter().for_each(|c| collect_t(&c.shape, &mut r_texts));
            let r_joined: String = r_texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
            assert!(
                r_joined.contains("Unload now"),
                "GPU Unload now must stay reachable when cleanup=false at {w}x{h}"
            );
            assert_no_overlap(&r_texts, "Voice recognition", "Change", &format!("Row1 {w}x{h}"));
            assert_no_overlap(&r_texts, "AI model", "Change", &format!("Row3 {w}x{h}"));
            assert_no_overlap(&r_texts, "Unload after", "Unload now", &format!("Row5 {w}x{h}"));
        }

        ui_state.voice_modal = 2;
        ui_state.voice_ai_tab = 0;
        let mut off_out = egui::FullOutput::default();
        for _ in 0..2 {
            actions.clear();
            off_out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 900.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_voice_ai(ui, &p, &view_off, &mut ui_state, &mut actions);
                    });
                },
            );
        }
        let mut off_texts = Vec::new();
        off_out.shapes.iter().for_each(|c| collect_t(&c.shape, &mut off_texts));
        let off_joined: String = off_texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
        assert!(
            !off_joined.contains("Ollama isn't responding") && !off_joined.contains("Ollama isn't running"),
            "cleanup=false with BuiltIn must not show Ollama offline callout"
        );
        assert_no_overlap(&off_texts, "Ollama", "Benchmark all", "Modal 2 toolbar 900x900");
        assert!(off_joined.contains("Qwen 3 4B (Q4_K_M)"));
        let active_y = off_texts
            .iter()
            .find(|(t, _)| t == "Active")
            .map(|(_, r)| r.center().y)
            .expect("Active card must appear in Modal 2 when cleanup=false");
        let q3_y = off_texts
            .iter()
            .find(|(t, _)| t == "Qwen 3 4B (Q4_K_M)")
            .map(|(_, r)| r.center().y)
            .expect("Qwen 3 4B card must appear");
        assert!(
            (active_y - q3_y).abs() < 40.0,
            "Active marker must sit on newly selected Qwen 3 4B card, not old running Qwen 2.5"
        );

        // Fresh install (Auto backend, runtime missing, Ollama offline, zero models) shows Install Built-in CTA.
        ui_state.voice_modal = 0;
        let fresh_settings = Settings::default();
        let empty_ids = std::collections::HashSet::new();
        let missing_runtime = crate::local_llm::LocalLlmStatus {
            runtime_installed: false,
            running: false,
            model_id: None,
            ..stores.local_llm_status.clone()
        };
        let view_fresh = UiView {
            settings: &fresh_settings,
            ollama_available: false,
            models: &[],
            model_status: &idle_model_status,
            local_llm_status: &missing_runtime,
            installed_local_llm_ids: &empty_ids,
            ..view
        };
        let fresh_out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 900.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_voice_ai(ui, &p, &view_fresh, &mut ui_state, &mut actions);
                });
            },
        );
        let mut fresh_texts = Vec::new();
        fresh_out.shapes.iter().for_each(|c| collect_t(&c.shape, &mut fresh_texts));
        assert!(
            fresh_texts.iter().any(|(t, _)| t == "Install Built-in"),
            "Fresh default install must surface 1-click Install Built-in button on Row 3"
        );

        // Ollama online with unpulled configured model or empty local_model must NOT report "ready on Ollama".
        let ollama_models_2b = vec!["qwen3.5:2b".to_owned()];
        for bad_model in ["qwen2.5:7b", ""] {
            let ollama_mismatch_settings = Settings {
                cleanup: true,
                local_ai_backend: LocalAiBackend::Ollama,
                local_model: bad_model.into(),
                ..Settings::default()
            };
            let view_mismatch = UiView {
                settings: &ollama_mismatch_settings,
                ollama_available: true,
                models: &ollama_models_2b,
                local_llm_status: &missing_runtime,
                installed_local_llm_ids: &empty_ids,
                ..view
            };
            let summary = resolve_active_ai_summary(&view_mismatch);
            assert_ne!(
                summary.status_label, "ready on Ollama",
                "Missing/blank local_model='{bad_model}' must never report ready on Ollama"
            );
        }

        // Dictation only mode hides "App exceptions" and keeps "AI rewording" editable in both cleanup ON and OFF states.
        for cleanup_on in [true, false] {
            let dict_only_settings = Settings {
                dictation_only: true,
                cleanup: cleanup_on,
                style: crate::storage::Style::Clean,
                ..Settings::default()
            };
            let view_dict_only = UiView {
                settings: &dict_only_settings,
                ..view_fresh
            };
            let dict_out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 900.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_voice_ai(ui, &p, &view_dict_only, &mut ui_state, &mut actions);
                    });
                },
            );
            let mut d_texts = Vec::new();
            dict_out.shapes.iter().for_each(|c| collect_t(&c.shape, &mut d_texts));
            let d_joined: String = d_texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
            assert!(!d_joined.contains("App exceptions"), "Dictation only must hide App exceptions");
            assert!(d_joined.contains("AI rewording"), "Dictation only must render AI rewording");
            assert!(d_joined.contains("Keep words") && d_joined.contains("Tighten"));
            if !cleanup_on {
                let tighten_pos = d_texts
                    .iter()
                    .find(|(t, _)| t == "Tighten")
                    .map(|(_, r)| r.center())
                    .expect("Tighten option must stay editable when cleanup is off");
                for events in [
                    vec![
                        Event::PointerMoved(tighten_pos),
                        Event::PointerButton {
                            pos: tighten_pos,
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    vec![
                        Event::PointerMoved(tighten_pos),
                        Event::PointerButton {
                            pos: tighten_pos,
                            button: egui::PointerButton::Primary,
                            pressed: false,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                ] {
                    actions.clear();
                    let _ = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 900.0))),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| {
                                render_voice_ai(ui, &p, &view_dict_only, &mut ui_state, &mut actions);
                            });
                        },
                    );
                }
                assert!(
                    actions.iter().any(|a| matches!(a, UiAction::SetStyle(crate::storage::Style::Tighten))),
                    "Clicking Tighten when cleanup=false must emit SetStyle(Tighten)"
                );
            }
        }

        // Switching section clears orphaned voice_modal and exception_app_input/exception_error.
        ui_state.section = SettingsSection::General;
        ui_state.voice_modal = 2;
        ui_state.style_ui.exception_app_input = "Slack".into();
        ui_state.style_ui.exception_error = Some("Previous error".into());
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 900.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_settings(ui, &p, &view_fresh, &mut ui_state, &mut actions);
                });
            },
        );
        assert_eq!(ui_state.voice_modal, 0, "Leaving VoiceAi section must reset voice_modal");
        assert!(ui_state.style_ui.exception_app_input.is_empty());
        assert!(ui_state.style_ui.exception_error.is_none());
    }

    #[test]
    fn settings_general_long_microphone_name_never_overflows_across_layouts() {
        use crate::models::PARAKEET_ID;
        use crate::storage::{LocalAiBackend, Settings};
        use crate::theme::{LayoutId, ThemeId};

        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist"] {
            fonts
                .families
                .insert(egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts.clone());

        let p = ThemeId::CadSlate.palette();
        crate::theme::apply(&ctx, &p, 1.0);
        let long_mic = "SteelSeries Sonar - Microphone (SteelSeries Sonar Virtual Audio Device)";
        let long_model = "qwen2.5-coder-32b-instruct-extremely-long-quant-tag:q4_K_M".to_owned();
        let model_status = ModelStatusSnapshot {
            active_speech_id: PARAKEET_ID.into(),
            parakeet_installed: true,
            ..Default::default()
        };
        let tour_registry = crate::tour::TourRegistry::new();
        let mics = vec![long_mic.to_owned()];
        let models = vec![long_model.clone()];

        fn walk_bounds(
            shape: &egui::epaint::Shape,
            rects: &mut Vec<egui::Rect>,
            texts: &mut Vec<(String, egui::Rect)>,
        ) {
            match shape {
                egui::epaint::Shape::Rect(r) => {
                    rects.push(r.rect);
                }
                egui::epaint::Shape::Text(t) => {
                    let b = egui::Rect::from_min_size(t.pos, t.galley.size());
                    rects.push(b);
                    texts.push((t.galley.text().to_owned(), b));
                }
                egui::epaint::Shape::Vec(items) => {
                    for s in items {
                        walk_bounds(s, rects, texts);
                    }
                }
                _ => {}
            }
        }

        let cases = [
            ("General Sidebar 920x720 collapsed (2-col)", SettingsSection::General, LayoutId::Sidebar, 920.0_f32, 720.0_f32, 790.0_f32, true),
            ("General Sidebar 820x720 collapsed (1-col)", SettingsSection::General, LayoutId::Sidebar, 820.0_f32, 720.0_f32, 690.0_f32, false),
            ("General Desk 760x720 (1-col)", SettingsSection::General, LayoutId::Desk, 760.0_f32, 720.0_f32, 690.0_f32, false),
            ("General Compact 480x760 (1-col)", SettingsSection::General, LayoutId::Compact, 480.0_f32, 760.0_f32, 438.0_f32, false),
            ("PromptLab Sidebar 920x720 collapsed (2-col)", SettingsSection::PromptLab, LayoutId::Sidebar, 920.0_f32, 720.0_f32, 790.0_f32, false),
            ("Integrations Sidebar 920x720 collapsed (2-col)", SettingsSection::Integrations, LayoutId::Sidebar, 920.0_f32, 720.0_f32, 790.0_f32, false),
            ("System Sidebar 920x720 collapsed (2-col)", SettingsSection::System, LayoutId::Sidebar, 920.0_f32, 720.0_f32, 790.0_f32, false),
        ];

        for (label, section, layout, win_w, win_h, content_w, expect_two_col) in cases {
            let settings = Settings {
                layout,
                sidebar_collapsed: layout == LayoutId::Sidebar,
                microphone: long_mic.to_owned(),
                local_ai_backend: LocalAiBackend::BuiltIn,
                prompt_engine: crate::storage::PromptProvider::Local,
                prompt_judge: crate::storage::PromptProvider::Local,
                engine_local_model: long_model.clone(),
                judge_local_model: long_model.clone(),
                ..Settings::default()
            };
            let view = UiView {
                models: &models,
                ollama_available: true,
                mics: &mics,
                model_status: &model_status,
                hotkey_display: "Ctrl + Left Arrow",
                tour_registry: &tour_registry,
                ..crate::ui::make_test_view(crate::app::Page::Settings, &settings)
            };
            let mut ui_state = SettingsUiState {
                section,
                ..Default::default()
            };
            let mut actions = Vec::new();
            let mut alloc_rect = egui::Rect::NOTHING;

            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(win_w, win_h))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::default().inner_margin(Margin::ZERO))
                        .show(ctx, |ui| {
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                let resp = ui.allocate_ui_with_layout(
                                    vec2(content_w, 0.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_width(content_w);
                                        render_settings(ui, &p, &view, &mut ui_state, &mut actions);
                                    },
                                );
                                alloc_rect = resp.response.rect;
                            });
                        });
                },
            );

            let content_right = alloc_rect.left() + content_w;
            assert!(
                alloc_rect.right() <= content_right + 1.0,
                "{label}: allocated right {:.1} exceeded content_right {:.1}",
                alloc_rect.right(),
                content_right
            );

            let mut rects = Vec::new();
            let mut texts = Vec::new();
            for clipped in &out.shapes {
                walk_bounds(&clipped.shape, &mut rects, &mut texts);
            }
            for r in &rects {
                let is_panel_bg = r.min == pos2(0.0, 0.0)
                    && (r.width() - win_w).abs() < 1.0
                    && (r.height() - win_h).abs() < 1.0;
                if is_panel_bg {
                    continue;
                }
                assert!(
                    r.left() >= alloc_rect.left() - 1.0 && r.right() <= content_right + 1.0,
                    "{label}: painted shape {r:?} out of horizontal bounds [{:.1}, {:.1}]; matching texts={:?}",
                    alloc_rect.left(),
                    content_right,
                    texts
                        .iter()
                        .filter(|(_, tr)| tr.right() > content_right + 1.0 || tr.left() < alloc_rect.left() - 1.0)
                        .collect::<Vec<_>>()
                );
            }

            if expect_two_col {
                let dict_r = texts
                    .iter()
                    .find(|(t, _)| t == "Dictation")
                    .map(|(_, r)| *r)
                    .expect("Dictation card title must render");
                let beh_r = texts
                    .iter()
                    .find(|(t, _)| t == "Behavior")
                    .map(|(_, r)| *r)
                    .expect("Behavior card title must render");
                assert!(
                    beh_r.left() > dict_r.right(),
                    "{label}: Behavior ({beh_r:?}) should sit right of Dictation ({dict_r:?})"
                );
                let toggles: Vec<egui::Rect> = rects
                    .iter()
                    .copied()
                    .filter(|r| (r.width() - widgets::TOGGLE_WIDTH).abs() < 0.5 && (r.height() - 20.0).abs() < 0.5)
                    .collect();
                assert!(
                    toggles.len() >= 5,
                    "{label}: expected Behavior toggle switches, got {}",
                    toggles.len()
                );
                for tr in toggles {
                    assert!(
                        tr.right() <= content_right + 1.0,
                        "{label}: Behavior toggle {tr:?} overflowed content_right {content_right:.1}"
                    );
                }
            }
        }
    }

    #[test]
    fn setting_row_wide_vertically_centers_control_without_bloat() {
        use crate::theme::ThemeId;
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
        ctx.set_fonts(fonts.clone());
        let p = ThemeId::ClassicBlueprint.palette();
        crate::theme::apply(&ctx, &p, 1.0);

        ctx.style_mut(|s| s.interaction.tooltip_delay = 0.0);

        let mut single_ctrl_rect = egui::Rect::NOTHING;
        let mut single_row_rect = egui::Rect::NOTHING;
        let mut help_row_rect = egui::Rect::NOTHING;
        let mut help_ctrl_rect = egui::Rect::NOTHING;
        let mut two_ctrl_rect = egui::Rect::NOTHING;
        let mut two_title_rect = egui::Rect::NOTHING;
        let mut two_sub_rect = egui::Rect::NOTHING;

        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 320.0))),
                time: Some(1.0),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.set_width(520.0);
                    single_row_rect = ui
                        .scope(|ui| {
                            setting_row(ui, &p, "Single line row", None, |ui| {
                                single_ctrl_rect = widgets::secondary_btn(ui, &p, "Action", true).rect;
                            });
                        })
                        .response
                        .rect;
                    ui.add_space(12.0);
                    help_row_rect = ui
                        .scope(|ui| {
                            setting_row(
                                ui,
                                &p,
                                "Help tip row",
                                Some("Detailed explanatory tooltip revealed on hover."),
                                |ui| {
                                    help_ctrl_rect = widgets::secondary_btn(ui, &p, "Pick", true).rect;
                                },
                            );
                        })
                        .response
                        .rect;
                    ui.add_space(12.0);
                    setting_status_row(
                        ui,
                        &p,
                        "Dynamic status row",
                        "Detailed dynamic status line that wraps cleanly beside control.",
                        Some("Extra update help"),
                        |ui| {
                            two_ctrl_rect = widgets::secondary_btn(ui, &p, "Choose", true).rect;
                        },
                    );
                });
            },
        );

        let mut single_title_rect = egui::Rect::NOTHING;
        let mut help_title_rect = egui::Rect::NOTHING;
        let mut rest_texts = Vec::new();
        for clipped in &out.shapes {
            if let egui::epaint::Shape::Text(t) = &clipped.shape {
                let b = egui::Rect::from_min_size(t.pos, t.galley.size());
                let txt = t.galley.text();
                rest_texts.push(txt.to_owned());
                if txt == "Single line row" {
                    single_title_rect = b;
                } else if txt == "Help tip row" {
                    help_title_rect = b;
                } else if txt == "Dynamic status row" {
                    two_title_rect = b;
                } else if txt.contains("Detailed dynamic status") {
                    two_sub_rect = b;
                }
            }
        }

        assert!(
            single_row_rect.height() <= 38.0,
            "1-line wide setting_row height {:.1} bloated past 38.0",
            single_row_rect.height()
        );
        assert!(
            help_row_rect.height() <= 38.0,
            "1-line wide setting_row with (?) height {:.1} bloated past 38.0",
            help_row_rect.height()
        );
        assert!(
            !rest_texts.iter().any(|t| t.contains("Detailed explanatory tooltip")),
            "help tooltip must not render inline at rest: {rest_texts:?}"
        );
        assert!(
            (single_ctrl_rect.center().y - single_title_rect.center().y).abs() <= 3.0,
            "1-line control center {:.1} drifted from label center {:.1}",
            single_ctrl_rect.center().y,
            single_title_rect.center().y
        );
        assert!(
            (help_ctrl_rect.center().y - help_title_rect.center().y).abs() <= 3.0,
            "help-row control center {:.1} drifted from label center {:.1}",
            help_ctrl_rect.center().y,
            help_title_rect.center().y
        );
        let two_left_center_y = (two_title_rect.top() + two_sub_rect.bottom()) * 0.5;
        assert!(
            (two_ctrl_rect.center().y - two_left_center_y).abs() <= 4.0,
            "2-line status row control center {:.1} drifted from left block center {:.1}",
            two_ctrl_rect.center().y,
            two_left_center_y
        );

        // Hover the (?) icon right beside "Help tip row" and verify tooltip appears.
        let tip_pos = pos2(help_title_rect.right() + 16.0, help_title_rect.center().y);
        let draw_help_only = |t: f64, events: Vec<egui::Event>| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 320.0))),
                    time: Some(t),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.set_width(520.0);
                        ui.scope(|ui| {
                            setting_row(
                                ui,
                                &p,
                                "Single line row",
                                None,
                                |ui| {
                                    let _ = widgets::secondary_btn(ui, &p, "Action", true);
                                },
                            );
                        });
                        ui.add_space(12.0);
                        ui.scope(|ui| {
                            setting_row(
                                ui,
                                &p,
                                "Help tip row",
                                Some("Detailed explanatory tooltip revealed on hover."),
                                |ui| {
                                    let _ = widgets::secondary_btn(ui, &p, "Pick", true);
                                },
                            );
                        });
                    });
                },
            )
        };
        let _ = draw_help_only(2.0, vec![egui::Event::PointerMoved(tip_pos)]);
        let hover_out = draw_help_only(2.6, Vec::new());
        let mut hover_texts = Vec::new();
        for clipped in &hover_out.shapes {
            if let egui::epaint::Shape::Text(t) = &clipped.shape {
                hover_texts.push(t.galley.text().to_owned());
            }
        }
        assert!(
            hover_texts.join(" ").contains("Detailed explanatory tooltip"),
            "hovering setting_row (?) icon must display tooltip, got: {hover_texts:?}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn compact_parakeet_card_explains_acceleration_and_closes_with_escape() {
        let size = vec2(480.0, 760.0);
        for theme in ThemeId::ALL {
            let (ctx, _) = init_modal_test_ctx();
            let p = theme.palette();
            crate::theme::apply(&ctx, &p, 1.0);
            let settings = Settings { layout: LayoutId::Compact, theme, ..Default::default() };
            let view = crate::ui::make_test_view(Page::Settings, &settings);
            let mut state = SettingsUiState { voice_modal: 1, ..Default::default() };
            let mut draw = |events| ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events,
                ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_voice_ai(ui, &p, &view, &mut state, &mut Vec::new());
                });
            });
            draw(vec![]);
            let screen = Rect::from_min_size(egui::Pos2::ZERO, size);
            let mut found = false;
            for shape in draw(vec![]).shapes {
                let mut texts = Vec::new();
                collect_modal_texts(&shape.shape, &mut texts);
                for (text, rect) in texts {
                    assert_ne!(text, "Built-in CPU");
                    if text.contains("Automatic GPU selection with CPU fallback") {
                        assert!(!text.contains("0 GB VRAM"));
                        assert!(screen.intersect(shape.clip_rect).contains_rect(rect), "{theme:?} {rect:?}");
                        found = true;
                    }
                }
            }
            assert!(found, "Missing Parakeet GPU guidance on {theme:?}");
            draw(vec![Event::Key {
                key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false,
                modifiers: Modifiers::NONE,
            }]);
            assert_eq!(state.voice_modal, 0);
        }
    }

    #[test]
    fn writing_scores_say_when_they_are_incomplete_not_comparable_or_tied() {
        use crate::models::{BenchmarkRecord, SavedBenchmarks};
        let rec = |passed, failed, style: &str, note: &str| BenchmarkRecord {
            passed,
            cases: models::writing_samples(),
            failed_cases: failed,
            median_seconds: 0.2,
            recorded: "2026-12-02".into(),
            style: style.into(),
            task: "writing".into(),
            summary_note: note.into(),
            ..Default::default()
        };
        let all = [
            ("errored:1b", rec(4, models::writing_samples() - 4, "clean", "10 sample(s) errored: Ollama isn't running")),
            ("other:1b", rec(11, 0, "tighten", "")),
            ("tied:1b", rec(10, 0, "clean", "")),
            ("tied:2b", rec(10, 0, "clean", "")),
        ];
        let settings = Settings { style: crate::storage::Style::Clean, ..Settings::default() };
        let p = crate::theme::ThemeId::ClassicBlueprint.palette();
        for width in [480.0, 900.0] {
            // Everything, then only one of the tied models.
            for (shown, tied) in [(4, 2), (3, 0)] {
                let names: Vec<String> = all[..shown].iter().map(|(n, _)| (*n).to_owned()).collect();
                let status = ModelStatusSnapshot {
                    saved_benchmarks: SavedBenchmarks {
                        results: all.iter().map(|(n, r)| ((*n).to_owned(), r.clone())).collect(),
                    },
                    ..Default::default()
                };
                let view = UiView {
                    models: &names,
                    ollama_available: true,
                    model_status: &status,
                    ..crate::ui::make_test_view(Page::Settings, &settings)
                };
                let ctx = egui::Context::default();
                let mut fonts = egui::FontDefinitions::default();
                let prop = fonts.families[&egui::FontFamily::Proportional].clone();
                for fam in ["semibold", "humanist", "serif"] {
                    fonts.families.insert(egui::FontFamily::Name(fam.into()), prop.clone());
                }
                ctx.set_fonts(fonts);
                crate::theme::apply(&ctx, &p, 1.0);
                let mut state = SettingsUiState {
                    section: SettingsSection::VoiceAi,
                    voice_modal: 2,
                    ..Default::default()
                };
                let mut texts = Vec::new();
                for _ in 0..2 {
                    let input = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 1600.0))),
                        ..Default::default()
                    };
                    let out = ctx.run(input, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            render_voice_ai(ui, &p, &view, &mut state, &mut Vec::new());
                        });
                    });
                    texts.clear();
                    out.shapes.iter().for_each(|c| collect_modal_texts(&c.shape, &mut texts));
                }
                let count = |what: &str| texts.iter().filter(|(t, _)| t.contains(what)).count();
                let at = format!("{width} wide, {shown} models: {texts:?}");
                assert_eq!(count("Incomplete"), 1, "{at}");
                assert_eq!(count("4 of 4 answered samples passed"), 1, "{at}");
                assert_eq!(count("4/"), 0, "{at}");
                assert_eq!(count("Not comparable: tested with a different cleanup style"), 1, "{at}");
                assert_eq!(count("Tied for top score"), tied, "{at}");
                assert_eq!(count("Top benchmarked"), usize::from(tied == 0), "{at}");
                for (text, rect) in &texts {
                    if ["Incomplete", "Not comparable", "Tied for"].iter().any(|w| text.contains(w)) {
                        assert!(rect.right() <= width, "{text} runs off the screen at {rect:?}, {width} wide");
                    }
                }
            }
        }
    }

    #[test]
    fn the_ai_model_row_never_shows_a_misleading_score() {
        use crate::models::{BenchmarkRecord, SavedBenchmarks};
        use crate::storage::{LocalAiBackend, Style};
        let p = crate::theme::ThemeId::ClassicBlueprint.palette();
        let ids: std::collections::HashSet<String> = ["qwen2.5-1.5b".to_owned()].into();
        let names = vec!["one:1b".to_owned()];
        for (backend, key) in [(LocalAiBackend::Ollama, "one:1b"), (LocalAiBackend::BuiltIn, "builtin:qwen2.5-1.5b")] {
            for (failed, tested, says, score) in [
                (0, "clean", "11/14", true),
                (1, "clean", "speed test incomplete", false),
                (0, "tighten", "speed test not comparable", false),
            ] {
                let settings = Settings {
                    style: Style::Clean,
                    cleanup: true,
                    local_ai_backend: backend,
                    local_ai_model_id: "qwen2.5-1.5b".into(),
                    local_model: "one:1b".into(),
                    ..Settings::default()
                };
                let rec = BenchmarkRecord {
                    passed: 11,
                    cases: models::writing_samples(),
                    failed_cases: failed,
                    style: tested.into(),
                    task: "writing".into(),
                    ..Default::default()
                };
                let status = ModelStatusSnapshot {
                    saved_benchmarks: SavedBenchmarks { results: [(key.to_owned(), rec)].into() },
                    ..Default::default()
                };
                let stores = crate::ui::test_stores();
                let runtime = crate::local_llm::LocalLlmStatus { runtime_installed: true, ..stores.local_llm_status.clone() };
                let view = UiView {
                    models: &names,
                    ollama_available: true,
                    model_status: &status,
                    local_llm_status: &runtime,
                    installed_local_llm_ids: &ids,
                    ..crate::ui::make_test_view(Page::Settings, &settings)
                };
                let ctx = egui::Context::default();
                let mut fonts = egui::FontDefinitions::default();
                let prop = fonts.families[&egui::FontFamily::Proportional].clone();
                for fam in ["semibold", "humanist", "serif"] {
                    fonts.families.insert(egui::FontFamily::Name(fam.into()), prop.clone());
                }
                ctx.set_fonts(fonts);
                crate::theme::apply(&ctx, &p, 1.0);
                let mut state = SettingsUiState { section: SettingsSection::VoiceAi, ..Default::default() };
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 1600.0))),
                    ..Default::default()
                };
                let out = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_voice_ai(ui, &p, &view, &mut state, &mut Vec::new());
                    });
                });
                let mut texts = Vec::new();
                out.shapes.iter().for_each(|c| collect_modal_texts(&c.shape, &mut texts));
                let all: String = texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
                assert!(all.contains(says), "{key}, {tested}, {failed} errors: {all}");
                assert_eq!(all.contains("11/14"), score, "{key}: {all}");
            }
        }
    }

    #[test]
    fn model_modals_per_model_benchmarks_and_cloud_presets_render_cleanly() {
        use crate::models::{
            benchmark_key_builtin, benchmark_key_speech, BenchmarkRecord, SavedBenchmarks,
            PARAKEET_ID,
        };
        use crate::storage::{LocalAiBackend, PromptProvider, Settings};
        use crate::theme::{LayoutId, ThemeId};
        use std::collections::{BTreeMap, HashSet};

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
        ctx.set_fonts(fonts.clone());
        let stores = crate::ui::test_stores();
        let p = ThemeId::ClassicBlueprint.palette();
        crate::theme::apply(&ctx, &p, 1.0);

        let test_speech_id = if cfg!(target_os = "macos") {
            APPLE_SPEECH_ID
        } else {
            PARAKEET_ID
        };
        let mut results = BTreeMap::new();
        results.insert(
            benchmark_key_speech(test_speech_id),
            BenchmarkRecord {
                model: test_speech_id.into(),
                passed: 4,
                cases: 4,
                median_seconds: 0.19,
                recorded: "2026-12-02".into(),
                style: "speech".into(),
                task: "speech".into(),
                backend: "parakeet".into(),
                score_pct: Some(96),
                rtf: Some(0.05),
                load_seconds: Some(0.8),
                ..Default::default()
            },
        );
        results.insert(
            benchmark_key_builtin("qwen2.5-1.5b"),
            BenchmarkRecord {
                model: "qwen2.5-1.5b".into(),
                passed: 11,
                cases: 12,
                median_seconds: 0.34,
                recorded: "2026-12-02".into(),
                style: "tighten".into(),
                task: "writing".into(),
                backend: "builtin".into(),
                score_pct: Some(92),
                ..Default::default()
            },
        );

        let mut installed_speech = HashSet::new();
        installed_speech.insert(test_speech_id.to_owned());
        let model_status = ModelStatusSnapshot {
            active_speech_id: test_speech_id.into(),
            parakeet_installed: !cfg!(target_os = "macos"),
            installed_speech_ids: installed_speech,
            saved_benchmarks: SavedBenchmarks { results },
            ..Default::default()
        };
        let mut builtin_ids = HashSet::new();
        builtin_ids.insert("qwen2.5-1.5b".to_owned());
        let running_status = crate::local_llm::LocalLlmStatus {
            runtime_installed: true,
            running: false,
            ..stores.local_llm_status.clone()
        };
        let ollama_models = vec!["qwen3.5:4b".to_owned()];
        let settings = Settings {
            layout: LayoutId::Sidebar,
            local_ai_backend: LocalAiBackend::Auto,
            prompt_engine: PromptProvider::OpenAi,
            prompt_judge: PromptProvider::Gemini,
            cloud_enabled: false,
            ..Settings::default()
        };

        let view = UiView {
            models: &ollama_models,
            ollama_available: true,
            model_status: &model_status,
            api_keys_present: (true, true, true),
            local_llm_status: &running_status,
            installed_local_llm_ids: &builtin_ids,
            ..crate::ui::make_test_view(Page::Settings, &settings)
        };

        fn collect_t(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    out.push((t.galley.text().to_owned(), egui::Rect::from_min_size(t.pos, t.galley.size())));
                }
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        collect_t(s, out);
                    }
                }
                _ => {}
            }
        }

        // 1. Modal 1 shows speech benchmark metrics and emits StartSpeechBenchmark on click.
        let mut ui_state = SettingsUiState {
            section: SettingsSection::VoiceAi,
            voice_modal: 1,
            claude_model_input: settings.claude_model.clone(),
            openai_model_input: settings.openai_model.clone(),
            gemini_model_input: settings.gemini_model.clone(),
            ..Default::default()
        };
        let mut actions = Vec::new();
        let mut m1_out = egui::FullOutput::default();
        for _ in 0..2 {
            actions.clear();
            m1_out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 900.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_voice_ai(ui, &p, &view, &mut ui_state, &mut actions);
                    });
                },
            );
        }
        let mut m1_texts = Vec::new();
        m1_out.shapes.iter().for_each(|c| collect_t(&c.shape, &mut m1_texts));
        let m1_joined: String = m1_texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
        assert!(m1_joined.contains("96% accuracy"));
        assert!(m1_joined.contains("20.0x realtime"));
        let retest_rect = m1_texts
            .iter()
            .find(|(t, _)| t == "Re-test")
            .map(|(_, r)| *r)
            .expect("Saved speech model must show Re-test button");
        let click_pos = retest_rect.center();
        for pressed in [true, false] {
            actions.clear();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 900.0))),
                    events: vec![
                        Event::PointerMoved(click_pos),
                        Event::PointerButton {
                            pos: click_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_voice_ai(ui, &p, &view, &mut ui_state, &mut actions);
                    });
                },
            );
        }
        assert!(
            actions.iter().any(|a| matches!(a, UiAction::StartSpeechBenchmark(id) if id == test_speech_id)),
            "Clicking Re-test on speech model must emit StartSpeechBenchmark, got {actions:?}"
        );

        // 2. Modal 2 shows Built-in + Ollama groups, separate Engine strip, and per-model Benchmark buttons.
        ui_state.voice_modal = 2;
        ui_state.voice_ai_tab = 0;
        let mut m2_out = egui::FullOutput::default();
        for _ in 0..2 {
            actions.clear();
            m2_out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 900.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_voice_ai(ui, &p, &view, &mut ui_state, &mut actions);
                    });
                },
            );
        }
        let mut m2_texts = Vec::new();
        m2_out.shapes.iter().for_each(|c| collect_t(&c.shape, &mut m2_texts));
        let m2_joined: String = m2_texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
        assert!(m2_joined.contains("Built-in local AI"));
        assert!(m2_joined.contains("Ollama models"));
        assert!(m2_joined.contains("11/12 (92%)"));
        assert!(m2_joined.contains("Benchmark all"));
        let ollama_bench_rect = m2_texts
            .iter()
            .find(|(t, _)| t == "Benchmark")
            .map(|(_, r)| *r)
            .expect("Unbenchmarked Ollama model must show Benchmark button");
        let click_pos = ollama_bench_rect.center();
        for pressed in [true, false] {
            actions.clear();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 900.0))),
                    events: vec![
                        Event::PointerMoved(click_pos),
                        Event::PointerButton {
                            pos: click_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_voice_ai(ui, &p, &view, &mut ui_state, &mut actions);
                    });
                },
            );
        }
        assert!(
            actions.iter().any(|a| matches!(a, UiAction::StartOllamaBenchmark(m) if m == "qwen3.5:4b")),
            "Clicking Benchmark on Ollama model must emit StartOllamaBenchmark, got {actions:?}"
        );

        // 3. Prompt Lab & Paid Cloud APIs card shows presets for Claude/OpenAI/Gemini with no manual Custom ID box by default.
        ui_state.voice_modal = 0;
        ui_state.section = SettingsSection::PromptLab;
        let mut pl_out = egui::FullOutput::default();
        for _ in 0..2 {
            actions.clear();
            pl_out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(1024.0, 900.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_prompt_lab(ui, &p, &view, &mut ui_state, &mut actions);
                    });
                },
            );
        }
        let mut pl_texts = Vec::new();
        pl_out.shapes.iter().for_each(|c| collect_t(&c.shape, &mut pl_texts));
        let pl_joined: String = pl_texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
        assert!(pl_joined.contains("Claude (Anthropic)"));
        assert!(pl_joined.contains("OpenAI"));
        assert!(pl_joined.contains("Gemini"));
        assert!(pl_joined.contains("Cloud model for writing"));
        assert!(pl_joined.contains("Cloud model for checking"));
        assert_eq!(pl_joined.matches("Charges may apply").count(), 2);
        assert!(!pl_joined.contains("when selected above"));
        assert!(!pl_joined.contains("Custom model ID"));
    }

    #[test]
    fn dictation_only_settings_renders_four_sections_zero_overflow_and_emits_mode_actions() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "serif"] {
            fonts.families.insert(FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts.clone());
        let p = ThemeId::ClassicBlueprint.palette();
        crate::theme::apply(&ctx, &p, 1.0);

        fn walk_shapes(
            shape: &egui::epaint::Shape,
            rects: &mut Vec<egui::Rect>,
            texts: &mut Vec<(String, egui::Rect)>,
        ) {
            match shape {
                egui::epaint::Shape::Rect(r) => rects.push(r.rect),
                egui::epaint::Shape::Text(t) => {
                    let b = egui::Rect::from_min_size(t.pos, t.galley.size());
                    rects.push(b);
                    texts.push((t.galley.text().to_owned(), b));
                }
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        walk_shapes(s, rects, texts);
                    }
                }
                _ => {}
            }
        }
        macro_rules! make_view {
            ($settings:expr) => {
                crate::ui::make_test_view(Page::Settings, $settings)
            };
        }

        let dict_only_settings = Settings {
            dictation_only: true,
            layout: LayoutId::Sidebar,
            sidebar_collapsed: true,
            ..Settings::default()
        };

        // 1. Render all 4 Dictation Only sections at 920x720 and 480x760 Compact with zero overflow.
        for (label, win_w, win_h, content_w) in [
            ("Dictation Only 920x720", 920.0_f32, 720.0_f32, 860.0_f32),
            ("Dictation Only Compact 480x760", 480.0_f32, 760.0_f32, 438.0_f32),
        ] {
            for &sec in SettingsSection::visible_for(true) {
                let view = make_view!(&dict_only_settings);
                let mut ui_state = SettingsUiState {
                    section: sec,
                    ..Default::default()
                };
                let mut actions = Vec::new();
                let mut alloc_rect = egui::Rect::NOTHING;
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(win_w, 2000.0))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(Frame::default().inner_margin(Margin::ZERO))
                            .show(ctx, |ui| {
                                let resp = ui.allocate_ui_with_layout(
                                    vec2(content_w, 0.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_width(content_w);
                                        render_settings(ui, &p, &view, &mut ui_state, &mut actions);
                                    },
                                );
                                alloc_rect = resp.response.rect;
                            });
                    },
                );

                let content_right = alloc_rect.left() + content_w;
                let mut rects = Vec::new();
                let mut texts = Vec::new();
                for c in &out.shapes {
                    walk_shapes(&c.shape, &mut rects, &mut texts);
                }
                for r in &rects {
                    let is_panel_bg = r.min == pos2(0.0, 0.0)
                        && (r.width() - win_w).abs() < 1.0
                        && (r.height() - 2000.0).abs() < 1.0;
                    if is_panel_bg {
                        continue;
                    }
                    assert!(
                        r.left() >= alloc_rect.left() - 1.0 && r.right() <= content_right + 1.0,
                        "{label} ({sec:?}): shape {r:?} out of horizontal bounds [{:.1}, {:.1}]",
                        alloc_rect.left(),
                        content_right
                    );
                }

                let _ = win_h;
                let joined: String = texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
                for forbidden in ['\u{2713}', '\u{25BE}'] {
                    assert!(!joined.contains(forbidden), "{label} ({sec:?}): forbidden glyph {forbidden}");
                }

                // Desktop rocker shows only the 4 Dictation Only tabs; Compact shows dropdown items when opened
                if content_w >= 520.0 {
                    for tab_lbl in ["General", "Voice & AI", "Appearance", "System"] {
                        assert!(
                            texts.iter().any(|(t, _)| t == tab_lbl),
                            "{label} ({sec:?}): missing tab '{tab_lbl}'"
                        );
                    }
                    assert!(
                        texts.iter().all(|(t, _)| t != "Prompt Lab" && t != "Integrations"),
                        "{label} ({sec:?}): hidden section tab leaked into rocker"
                    );
                } else {
                    assert!(
                        texts.iter().any(|(t, _)| t == sec.label()),
                        "{label} ({sec:?}): missing active compact section '{}'",
                        sec.label()
                    );
                    let mut nav_state = SettingsUiState {
                        section: sec,
                        compact_nav_open: true,
                        ..Default::default()
                    };
                    let mut nav_actions = Vec::new();
                    let nav_out = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(win_w, 2000.0))),
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default()
                                .frame(Frame::default().inner_margin(Margin::ZERO))
                                .show(ctx, |ui| {
                                    ui.allocate_ui_with_layout(
                                        vec2(content_w, 0.0),
                                        Layout::top_down(Align::Min),
                                        |ui| {
                                            ui.set_width(content_w);
                                            render_settings(ui, &p, &view, &mut nav_state, &mut nav_actions);
                                        },
                                    );
                                });
                        },
                    );
                    let mut nav_rects = Vec::new();
                    let mut nav_texts = Vec::new();
                    for c in &nav_out.shapes {
                        walk_shapes(&c.shape, &mut nav_rects, &mut nav_texts);
                    }
                    for tab_lbl in ["General", "Voice & AI", "Appearance", "System"] {
                        assert!(
                            nav_texts.iter().any(|(t, _)| t == tab_lbl),
                            "{label} ({sec:?}): compact dropdown missing '{tab_lbl}'"
                        );
                    }
                    assert!(
                        nav_texts.iter().all(|(t, _)| t != "Prompt Lab" && t != "Integrations"),
                        "{label} ({sec:?}): hidden section leaked into compact dropdown"
                    );
                }

                match sec {
                    SettingsSection::General => {
                        assert!(joined.contains("App mode"));
                        assert!(joined.contains("Dictation Only"));
                        assert!(joined.contains("Full Workspace"));
                        assert!(joined.contains("Start minimized to tray"));
                        assert!(!joined.contains("Command Mode hotkey"));
                        assert!(!joined.contains("After dictation"));
                        assert!(!joined.contains("Screen Assistant"));
                    }
                    SettingsSection::VoiceAi => {
                        assert!(joined.contains("Voice recognition"));
                        assert!(joined.contains("In-app Dictate AI cleanup"));
                        assert!(joined.contains("AI model"));
                        assert!(joined.contains("Dictionary & voice snippets"));
                        assert!(!joined.contains("Dictation tone"));
                        assert!(!joined.contains("Writing preferences"));
                        assert!(!joined.contains("Auto-match by app"));
                    }
                    SettingsSection::Appearance => {
                        assert!(joined.contains("Dictation Only uses a streamlined top bar."));
                        assert!(joined.contains("Switch to Full Workspace"));
                        assert!(!joined.contains("Default Sidebar collapsed"));
                    }
                    SettingsSection::System => {
                        assert!(joined.contains("Start or finish dictation"));
                        assert!(joined.contains("Cancel active recording"));
                        assert!(joined.contains("Switch between pages"));
                        assert!(joined.contains("Open command palette"));
                        assert!(texts.iter().any(|(t, _)| t == "Esc"));
                        assert!(texts.iter().any(|(t, _)| t == "3"));
                        assert!(texts.iter().any(|(t, _)| t == "K"));
                        assert!(!joined.contains("Command Mode"));
                        assert!(!joined.contains("Prompt Lab"));
                        assert!(texts.iter().all(|(t, _)| t != "5" && t != "Enter"));
                    }
                    _ => unreachable!(),
                }
            }
        }

        // 2. Hidden section search in Dictation Only produces empty match state (not hidden section).
        {
            let view = make_view!(&dict_only_settings);
            let mut ui_state = SettingsUiState {
                section: SettingsSection::General,
                filter: "integrations".into(),
                ..Default::default()
            };
            let mut actions = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(860.0, 720.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_settings(ui, &p, &view, &mut ui_state, &mut actions);
                    });
                },
            );
            let mut rects = Vec::new();
            let mut texts = Vec::new();
            out.shapes.iter().for_each(|c| walk_shapes(&c.shape, &mut rects, &mut texts));
            assert!(texts.iter().any(|(t, _)| t == "No matching settings"));
        }

        // 3. Clicking Full Workspace, Switch to Full Workspace, and Start minimized to tray emits expected actions.
        let click_at = |settings: &Settings, sec: SettingsSection, pos: egui::Pos2| -> Vec<UiAction> {
            let view = make_view!(settings);
            let mut ui_state = SettingsUiState {
                section: sec,
                ..Default::default()
            };
            let mut actions = Vec::new();
            for pressed in [true, false] {
                actions.clear();
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 1200.0))),
                        events: vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt(("test_click", sec as u8))
                                .vertical_scroll_offset(0.0)
                                .show(ui, |ui| {
                                    render_settings(ui, &p, &view, &mut ui_state, &mut actions);
                                });
                        });
                    },
                );
            }
            actions
        };

        let find_text_center = |settings: &Settings, sec: SettingsSection, needle: &str| -> egui::Pos2 {
            let view = make_view!(settings);
            let mut ui_state = SettingsUiState {
                section: sec,
                ..Default::default()
            };
            let mut actions = Vec::new();
            let mut out = egui::FullOutput::default();
            for _ in 0..2 {
                out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 1200.0))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt(("test_find", sec as u8, needle))
                                .vertical_scroll_offset(0.0)
                                .show(ui, |ui| {
                                    render_settings(ui, &p, &view, &mut ui_state, &mut actions);
                                });
                        });
                    },
                );
            }
            let mut rects = Vec::new();
            let mut texts = Vec::new();
            out.shapes.iter().for_each(|c| walk_shapes(&c.shape, &mut rects, &mut texts));
            texts
                .iter()
                .find(|(t, _)| t == needle)
                .map(|(_, r)| r.center())
                .unwrap_or_else(|| {
                    let all: Vec<_> = texts.iter().map(|(t, r)| format!("{t:?}@{:.0}", r.top())).collect();
                    panic!("Expected text '{needle}' in {sec:?}; got: {all:?}")
                })
        };

        let fw_pos = find_text_center(&dict_only_settings, SettingsSection::General, "Full Workspace");
        let fw_actions = click_at(&dict_only_settings, SettingsSection::General, fw_pos);
        assert!(
            fw_actions.iter().any(|a| matches!(a, UiAction::SetDictationOnly(false))),
            "Clicking Full Workspace must emit SetDictationOnly(false), got {fw_actions:?}"
        );

        let switch_pos = find_text_center(&dict_only_settings, SettingsSection::Appearance, "Switch to Full Workspace");
        let switch_actions = click_at(&dict_only_settings, SettingsSection::Appearance, switch_pos);
        assert!(
            switch_actions.iter().any(|a| matches!(a, UiAction::SetDictationOnly(false))),
            "Clicking Switch to Full Workspace must emit SetDictationOnly(false), got {switch_actions:?}"
        );

        let full_settings = Settings::default();
        let do_pos = find_text_center(&full_settings, SettingsSection::General, "Dictation Only");
        let do_actions = click_at(&full_settings, SettingsSection::General, do_pos);
        assert!(
            do_actions.iter().any(|a| matches!(a, UiAction::SetDictationOnly(true))),
            "Clicking Dictation Only must emit SetDictationOnly(true), got {do_actions:?}"
        );

        // Toggle Start minimized to tray (right-aligned pill toggle on same Y center as label)
        let tray_label_pos = find_text_center(&full_settings, SettingsSection::General, "Start minimized to tray");
        let view = make_view!(&full_settings);
        let mut ui_state = SettingsUiState {
            section: SettingsSection::General,
            ..Default::default()
        };
        let mut dummy_actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 1200.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("test_tray_toggle_lookup")
                        .vertical_scroll_offset(0.0)
                        .show(ui, |ui| {
                            render_settings(ui, &p, &view, &mut ui_state, &mut dummy_actions);
                        });
                });
            },
        );
        let mut rects = Vec::new();
        let mut texts = Vec::new();
        out.shapes.iter().for_each(|c| walk_shapes(&c.shape, &mut rects, &mut texts));
        let tray_toggle_pos = rects
            .iter()
            .filter(|r| (r.width() - widgets::TOGGLE_WIDTH).abs() < 0.5 && (r.height() - 20.0).abs() < 0.5)
            .min_by_key(|r| ((r.center().y - tray_label_pos.y).abs() * 100.0) as i32)
            .expect("Expected pill toggle for Start minimized to tray")
            .center();
        let tray_actions = click_at(&full_settings, SettingsSection::General, tray_toggle_pos);
        assert!(
            tray_actions.iter().any(|a| matches!(a, UiAction::SetStartMinimizedToTray(true))),
            "Toggling Start minimized to tray must emit SetStartMinimizedToTray(true), got {tray_actions:?}"
        );
    }

    #[test]
    fn setup_strip_titles_sit_centered_on_bottom_notched_border_without_overlap() {
        use crate::models::PARAKEET_ID;
        use crate::storage::{LocalAiBackend, Settings};
        use crate::theme::{LayoutId, ThemeId};

        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist"] {
            fonts
                .families
                .insert(egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts.clone());

        let p = ThemeId::CadSlate.palette();
        crate::theme::apply(&ctx, &p, 1.0);
        let model_status = ModelStatusSnapshot {
            active_speech_id: PARAKEET_ID.into(),
            parakeet_installed: true,
            ..Default::default()
        };

        #[derive(Clone, Copy, Debug)]
        struct NotchedBorder {
            first: egui::Pos2,
            last: egui::Pos2,
            min_x: f32,
            max_x: f32,
            top_y: f32,
        }

        fn collect_strip_shapes(
            shape: &egui::epaint::Shape,
            texts: &mut Vec<(String, egui::Rect)>,
            notched_paths: &mut Vec<NotchedBorder>,
        ) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    texts.push((
                        t.galley.text().to_owned(),
                        egui::Rect::from_min_size(t.pos, t.galley.size()),
                    ));
                }
                egui::epaint::Shape::Path(path) => {
                    if !path.closed && path.points.len() >= 20 {
                        if let (Some(&first), Some(&last)) = (path.points.first(), path.points.last()) {
                            if (first.y - last.y).abs() < 0.5 && first.x < last.x {
                                let (mut min_x, mut max_x, mut top_y) =
                                    (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY);
                                for pt in &path.points {
                                    min_x = min_x.min(pt.x);
                                    max_x = max_x.max(pt.x);
                                    top_y = top_y.min(pt.y);
                                }
                                notched_paths.push(NotchedBorder {
                                    first,
                                    last,
                                    min_x,
                                    max_x,
                                    top_y,
                                });
                            }
                        }
                    }
                }
                egui::epaint::Shape::Vec(items) => {
                    for s in items {
                        collect_strip_shapes(s, texts, notched_paths);
                    }
                }
                _ => {}
            }
        }

        for (label, layout, content_w, expect_two_rows) in [
            ("Desk 860px (4-col)", LayoutId::Desk, 860.0_f32, false),
            ("Desk 540px (2x2)", LayoutId::Desk, 540.0_f32, true),
        ] {
            let settings = Settings {
                theme: ThemeId::CadSlate,
                layout,
                cleanup: true,
                local_ai_backend: LocalAiBackend::BuiltIn,
                ..Settings::default()
            };
            let view = UiView {
                model_status: &model_status,
                hotkey_display: "Ctrl + Left Arrow",
                ..crate::ui::make_test_view(crate::app::Page::Settings, &settings)
            };
            let mut ui_state = SettingsUiState::default();
            let mut actions = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(content_w, 760.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(Frame::default().inner_margin(Margin::ZERO))
                        .show(ctx, |ui| {
                            ui.set_width(content_w);
                            render_settings(ui, &p, &view, &mut ui_state, &mut actions);
                        });
                },
            );

            let mut texts = Vec::new();
            let mut notched_paths = Vec::new();
            for clipped in &out.shapes {
                collect_strip_shapes(&clipped.shape, &mut texts, &mut notched_paths);
            }
            assert_eq!(
                notched_paths.len(),
                4,
                "{label}: expected 4 bottom-notched border paths, got {}",
                notched_paths.len()
            );

            let title_names = ["Hotkey", "Speech", "Cleanup", "Theme"];
            let mut matched_cards = Vec::new();
            for name in title_names {
                let (title_rect, path) = texts
                    .iter()
                    .find_map(|(t, tr)| {
                        if t != name {
                            return None;
                        }
                        notched_paths
                            .iter()
                            .copied()
                            .find(|nb| {
                                (tr.center().y - nb.first.y).abs() < 3.0
                                    && nb.first.x < tr.left()
                                    && nb.last.x > tr.right()
                            })
                            .map(|nb| (*tr, nb))
                    })
                    .unwrap_or_else(|| {
                        panic!("{label}: missing centered bottom-border title '{name}' inside notched gap; paths={notched_paths:?}")
                    });
                let card_cx = (path.min_x + path.max_x) * 0.5;
                let notch_cx = (path.first.x + path.last.x) * 0.5;
                assert!(
                    (notch_cx - card_cx).abs() <= 1.5,
                    "{label}: '{name}' notch ({notch_cx:.1}) must center on card ({card_cx:.1})"
                );
                assert!(
                    (title_rect.center().x - notch_cx).abs() <= 1.5,
                    "{label}: '{name}' title ({:.1}) must center in notch ({notch_cx:.1})",
                    title_rect.center().x
                );
                matched_cards.push((name, title_rect, path));
            }

            // All 4 cards must keep their values centered inside the box and strictly above the bottom-border title.
            for (title_name, value_text, require_centered_text) in [
                ("Hotkey", "Ctrl", false),
                ("Speech", "Parakeet 0.6B", true),
                ("Cleanup", "Built-in AI (not installed)", true),
                ("Theme", "CAD slate", true),
            ] {
                let (_, title_r, path) = matched_cards
                    .iter()
                    .find(|(n, _, _)| *n == title_name)
                    .copied()
                    .unwrap();
                let val_r = texts
                    .iter()
                    .find(|(t, vr)| {
                        t == value_text
                            && vr.left() >= path.min_x
                            && vr.right() <= path.max_x
                            && vr.center().y < title_r.center().y
                    })
                    .map(|(_, r)| *r)
                    .unwrap_or_else(|| {
                        panic!("{label}: missing value '{value_text}' inside '{title_name}' bounds {path:?}")
                    });
                assert!(
                    val_r.bottom() < title_r.top(),
                    "{label}: '{value_text}' ({val_r:?}) overlapped bottom-border title '{title_name}' ({title_r:?})"
                );
                if require_centered_text {
                    assert!(
                        (val_r.center().x - title_r.center().x).abs() <= 2.0,
                        "{label}: '{value_text}' ({val_r:?}) should be horizontally centered with '{title_name}' ({title_r:?})"
                    );
                }
            }

            if expect_two_rows {
                let row2_top_y = notched_paths
                    .iter()
                    .map(|nb| nb.top_y)
                    .fold(f32::NEG_INFINITY, f32::max);
                for name in ["Hotkey", "Speech"] {
                    let tr = matched_cards
                        .iter()
                        .find(|(n, _, _)| *n == name)
                        .map(|(_, r, _)| *r)
                        .unwrap();
                    assert!(
                        tr.bottom() < row2_top_y,
                        "{label}: row-1 bottom title '{name}' ({tr:?}) overlapped row-2 top ({row2_top_y:.1})"
                    );
                }
            }

            // Focused chip must emit a notched focus ring straddling its bottom title without crossing it.
            if !expect_two_rows {
                let focus_ctx = egui::Context::default();
                let mut f_fonts = egui::FontDefinitions::default();
                let f_prop = f_fonts
                    .families
                    .get(&egui::FontFamily::Proportional)
                    .cloned()
                    .unwrap_or_default();
                for fam in ["semibold", "humanist"] {
                    f_fonts
                        .families
                        .insert(egui::FontFamily::Name(fam.into()), f_prop.clone());
                }
                focus_ctx.set_fonts(f_fonts);
                crate::theme::apply(&focus_ctx, &p, 1.0);
                let mut focus_out = egui::FullOutput::default();
                for frame_idx in 0..2 {
                    let events = if frame_idx == 1 {
                        vec![Event::Key {
                            key: Key::Tab,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: Modifiers::NONE,
                        }]
                    } else {
                        Vec::new()
                    };
                    let mut f_state = SettingsUiState::default();
                    focus_out = focus_ctx.run(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(content_w, 120.0))),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            let mut f_actions = Vec::new();
                            egui::CentralPanel::default()
                                .frame(Frame::default().inner_margin(Margin::ZERO))
                                .show(ctx, |ui| {
                                    render_setup_strip(ui, &p, &view, &mut f_state, &mut f_actions, content_w);
                                });
                        },
                    );
                }
                let mut f_texts = Vec::new();
                let mut f_paths = Vec::new();
                for clipped in &focus_out.shapes {
                    collect_strip_shapes(&clipped.shape, &mut f_texts, &mut f_paths);
                }
                assert_eq!(
                    f_paths.len(),
                    5,
                    "Focused setup strip must paint 4 card borders + 1 notched focus ring, got {}",
                    f_paths.len()
                );
                let hotkey_title_r = f_texts
                    .iter()
                    .find(|(t, _)| t == "Hotkey")
                    .map(|(_, r)| *r)
                    .expect("Hotkey title must render in focused strip");
                let focus_rings = f_paths
                    .iter()
                    .filter(|nb| nb.first.x < hotkey_title_r.left() && nb.last.x > hotkey_title_r.right())
                    .count();
                assert_eq!(
                    focus_rings, 2,
                    "Hotkey card border + focus ring must both open cleanly around the 'Hotkey' title"
                );
            }
        }
    }

    #[test]
    fn process_lantern_wheel_handles_notches_touchpad_guard_and_popups() {
        let mut accum = 0.0_f32;
        let mut page_until = 0.0_f64;
        let mut suppress_until = 0.0_f64;
        let line_down = vec![(egui::MouseWheelUnit::Line, vec2(0.0, -1.0), Modifiers::NONE)];
        let line_up = vec![(egui::MouseWheelUnit::Line, vec2(0.0, 1.0), Modifiers::NONE)];

        // 1. Notched wheel down/up inside zone steps immediately and pauses parent scroll.
        let (step, consume) = process_lantern_wheel(
            true,
            false,
            1.0,
            &line_down,
            -40.0,
            -40.0,
            &mut accum,
            &mut page_until,
            &mut suppress_until,
        );
        assert_eq!((step, consume), (1, true));
        assert!((suppress_until - 1.25).abs() < 1e-6);

        let (step, consume) = process_lantern_wheel(
            true,
            false,
            1.05,
            &line_up,
            40.0,
            40.0,
            &mut accum,
            &mut page_until,
            &mut suppress_until,
        );
        assert_eq!((step, consume), (-1, true));

        // 2. Leaving the zone right after a step eats leftover smoothing tail, then a fresh
        // outside raw scroll cancels suppression and arms the page-scroll guard.
        let (step, consume) = process_lantern_wheel(
            false,
            false,
            1.10,
            &[],
            0.0,
            12.0,
            &mut accum,
            &mut page_until,
            &mut suppress_until,
        );
        assert_eq!((step, consume), (0, true));

        let (step, consume) = process_lantern_wheel(
            false,
            false,
            1.15,
            &line_down,
            -40.0,
            -40.0,
            &mut accum,
            &mut page_until,
            &mut suppress_until,
        );
        assert_eq!((step, consume), (0, false));
        assert!((page_until - 1.40).abs() < 1e-6);

        // 3. Rolling into the zone during active page-scroll guard does NOT flip and does NOT
        // block page scroll, and keeps extending the guard while scrolling continues.
        let (step, consume) = process_lantern_wheel(
            true,
            false,
            1.30,
            &line_down,
            -40.0,
            -40.0,
            &mut accum,
            &mut page_until,
            &mut suppress_until,
        );
        assert_eq!((step, consume), (0, false));
        assert!((page_until - 1.55).abs() < 1e-6);

        // Once quiet for >= 0.25s, wheel cycling responds immediately again.
        let (step, consume) = process_lantern_wheel(
            true,
            false,
            1.60,
            &line_down,
            -40.0,
            -40.0,
            &mut accum,
            &mut page_until,
            &mut suppress_until,
        );
        assert_eq!((step, consume), (1, true));

        // 4. Touchpad Point events accumulate until the 24pt threshold and ignore Ctrl+Scroll.
        let point_half = vec![(egui::MouseWheelUnit::Point, vec2(0.0, -14.0), Modifiers::NONE)];
        let (step, consume) = process_lantern_wheel(
            true,
            false,
            2.0,
            &point_half,
            -14.0,
            -14.0,
            &mut accum,
            &mut page_until,
            &mut suppress_until,
        );
        assert_eq!((step, consume), (0, true));
        assert!((accum - (-14.0)).abs() < 1e-5);

        let (step, consume) = process_lantern_wheel(
            true,
            false,
            2.02,
            &point_half,
            -14.0,
            -14.0,
            &mut accum,
            &mut page_until,
            &mut suppress_until,
        );
        assert_eq!((step, consume), (1, true));
        assert!((accum - (-4.0)).abs() < 1e-5);

        let ctrl_scroll = vec![(egui::MouseWheelUnit::Line, vec2(0.0, -1.0), Modifiers::CTRL)];
        let (step, consume) = process_lantern_wheel(
            true,
            false,
            2.1,
            &ctrl_scroll,
            0.0,
            0.0,
            &mut accum,
            &mut page_until,
            &mut suppress_until,
        );
        assert_eq!((step, consume), (0, true));

        // 5. Open popup suppresses wheel cycling and clears point accumulator.
        let (step, consume) = process_lantern_wheel(
            true,
            true,
            2.2,
            &line_down,
            -40.0,
            -40.0,
            &mut accum,
            &mut page_until,
            &mut suppress_until,
        );
        assert_eq!((step, consume), (0, false));
        assert_eq!(accum, 0.0);
    }

    #[test]
    fn appearance_lantern_arrows_preview_click_and_wheel_cycling() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist"] {
            fonts
                .families
                .insert(egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts.clone());
        let p = ThemeId::ClassicBlueprint.palette();
        crate::theme::apply(&ctx, &p, 1.0);

        let mut settings = crate::storage::Settings::default();
        let tour_registry = crate::tour::TourRegistry::new();

        fn collect_shapes(
            shape: &egui::epaint::Shape,
            texts: &mut Vec<(String, egui::Rect)>,
            rects: &mut Vec<egui::Rect>,
        ) {
            match shape {
                egui::epaint::Shape::Text(t) => texts.push((
                    t.galley.text().to_owned(),
                    egui::Rect::from_min_size(t.pos, t.galley.size()),
                )),
                egui::epaint::Shape::Rect(r) => rects.push(r.rect),
                egui::epaint::Shape::Vec(v) => v
                    .iter()
                    .for_each(|s| collect_shapes(s, texts, rects)),
                _ => {}
            }
        }

        let run_frame = |ui_state: &mut SettingsUiState,
                         s: &mut crate::storage::Settings,
                         screen_size: egui::Vec2,
                         time: f64,
                         events: Vec<Event>| {
            let mut actions = Vec::new();
            let mut scroll_y = 0.0_f32;
            let view = UiView {
                tour_registry: &tour_registry,
                ..crate::ui::make_test_view(crate::app::Page::Settings, s)
            };
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), screen_size)),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let sa = egui::ScrollArea::vertical().show(ui, |ui| {
                            render_appearance(ui, &p, &view, ui_state, &mut actions);
                            ui.add_space(800.0);
                        });
                        scroll_y = sa.state.offset.y;
                    });
                },
            );
            for act in &actions {
                if let UiAction::SetLanternStyle(st) = act {
                    s.lantern_style = *st;
                }
            }
            let mut texts = Vec::new();
            let mut rects = Vec::new();
            out.shapes
                .iter()
                .for_each(|c| collect_shapes(&c.shape, &mut texts, &mut rects));
            (actions, scroll_y, texts, rects)
        };

        let mut ui_state = SettingsUiState::default();
        let desktop = vec2(780.0, 1400.0);

        // Warm-up frames at wide layout to locate controls.
        let (_, _, texts, rects) = run_frame(&mut ui_state, &mut settings, desktop, 1.0, vec![]);
        let badge_text = texts
            .iter()
            .map(|(t, _)| t.as_str())
            .find(|t| t.contains("Classic Voice Ring · 1/8"))
            .expect("Header pill must show 'Classic Voice Ring · 1/8'");
        assert!(badge_text.contains("1/8"));

        let style_label_rect = texts
            .iter()
            .find(|(t, _)| t == "Voice indicator style")
            .map(|(_, r)| *r)
            .expect("Voice indicator style label must render");
        let combo_text_rect = texts
            .iter()
            .find(|(t, r)| t == "Classic Voice Ring" && r.top() > style_label_rect.top())
            .map(|(_, r)| *r)
            .expect("Lantern dropdown text must render");

        let mut stepper_rects: Vec<egui::Rect> = rects
            .iter()
            .copied()
            .filter(|r| (r.width() - 30.0).abs() < 0.5 && r.top() > style_label_rect.top())
            .collect();
        stepper_rects.sort_by(|a, b| a.left().partial_cmp(&b.left()).unwrap());
        stepper_rects.dedup_by(|a, b| (a.left() - b.left()).abs() < 0.5 && (a.top() - b.top()).abs() < 0.5);
        assert_eq!(stepper_rects.len(), 2, "Expected Prev and Next stepper rects: {stepper_rects:?}");
        let prev_rect = stepper_rects[0];
        let next_rect = stepper_rects[1];

        let preview_rect = egui::Rect::from_center_size(
            pos2(style_label_rect.left() - 14.0 - 42.0, style_label_rect.top() + 42.0),
            vec2(84.0, 84.0),
        );

        let click_at = |ui_state: &mut SettingsUiState,
                        s: &mut crate::storage::Settings,
                        t: f64,
                        pos: egui::Pos2| {
            let _ = run_frame(ui_state, s, desktop, t, vec![Event::PointerMoved(pos)]);
            let _ = run_frame(
                ui_state,
                s,
                desktop,
                t + 0.02,
                vec![Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                }],
            );
            run_frame(
                ui_state,
                s,
                desktop,
                t + 0.04,
                vec![Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                }],
            )
        };

        // 1. Clicking Prev from ClassicRing (1/8) wraps to LiquidPrism (8/8), then Next wraps back to ClassicRing (1/8).
        let (acts, _, _, _) = click_at(&mut ui_state, &mut settings, 1.1, prev_rect.center());
        assert!(acts.iter().any(|a| matches!(a, UiAction::SetLanternStyle(LanternStyle::LiquidPrism))));
        assert_eq!(settings.lantern_style, LanternStyle::LiquidPrism);

        let (acts, _, _, _) = click_at(&mut ui_state, &mut settings, 1.2, next_rect.center());
        assert!(acts.iter().any(|a| matches!(a, UiAction::SetLanternStyle(LanternStyle::ClassicRing))));
        assert_eq!(settings.lantern_style, LanternStyle::ClassicRing);

        // 2. Clicking the 84x84 preview box advances to Lissajous (2/7).
        let (acts, _, _, _) = click_at(&mut ui_state, &mut settings, 1.3, preview_rect.center());
        assert!(acts.iter().any(|a| matches!(a, UiAction::SetLanternStyle(LanternStyle::Lissajous))));
        assert_eq!(settings.lantern_style, LanternStyle::Lissajous);

        // 3. Hovering picker row and scrolling down advances style AND keeps ScrollArea offset at 0.0.
        let _ = run_frame(
            &mut ui_state,
            &mut settings,
            desktop,
            2.0,
            vec![Event::PointerMoved(combo_text_rect.center())],
        );
        let (acts, scroll_y, _, _) = run_frame(
            &mut ui_state,
            &mut settings,
            desktop,
            2.05,
            vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0.0, -1.0),
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(acts.iter().any(|a| matches!(a, UiAction::SetLanternStyle(LanternStyle::Chladni))));
        assert_eq!(scroll_y, 0.0, "Hover-scrolling picker must pause parent ScrollArea");

        // 4. Hovering the 84x84 preview box and scrolling up steps back to Lissajous without scrolling page.
        let _ = run_frame(
            &mut ui_state,
            &mut settings,
            desktop,
            2.4,
            vec![Event::PointerMoved(preview_rect.center())],
        );
        let (acts, scroll_y, _, _) = run_frame(
            &mut ui_state,
            &mut settings,
            desktop,
            2.45,
            vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0.0, 1.0),
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(acts.iter().any(|a| matches!(a, UiAction::SetLanternStyle(LanternStyle::Lissajous))));
        assert_eq!(scroll_y, 0.0, "Hover-scrolling preview must pause parent ScrollArea");

        // 5. Scrolling outside the zone moves the ScrollArea without changing style, and rolling into
        // the zone within 0.25s does NOT flip the style.
        let outside_pos = pos2(760.0, 20.0);
        let _ = run_frame(
            &mut ui_state,
            &mut settings,
            desktop,
            3.0,
            vec![Event::PointerMoved(outside_pos)],
        );
        let (acts, scroll_y, _, _) = run_frame(
            &mut ui_state,
            &mut settings,
            desktop,
            3.05,
            vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0.0, -2.0),
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(acts.is_empty(), "Scrolling outside Lantern zone must not change style");
        assert!(scroll_y > 0.0, "Scrolling outside Lantern zone must scroll Appearance page");

        let (acts, _, _, _) = run_frame(
            &mut ui_state,
            &mut settings,
            desktop,
            3.10,
            vec![
                Event::PointerMoved(preview_rect.center()),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: vec2(0.0, -1.0),
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        assert!(
            acts.is_empty(),
            "Accidental-scroll guard must prevent flipping style within 0.25s of page scroll"
        );

        // 6. Compact viewport (480x760 inner width) must keep [ Dropdown ] [ ‹ ] [ › ] inside bounds.
        let compact = vec2(444.0, 2200.0);
        let (_, _, c_texts, c_rects) = run_frame(&mut ui_state, &mut settings, compact, 4.0, vec![]);
        let c_label = c_texts
            .iter()
            .find(|(t, _)| t == "Voice indicator style")
            .map(|(_, r)| *r)
            .expect("Compact view must render Voice indicator style");
        let c_steppers: Vec<egui::Rect> = c_rects
            .iter()
            .copied()
            .filter(|r| (r.width() - 30.0).abs() < 0.5 && r.top() > c_label.top())
            .collect();
        assert!(!c_steppers.is_empty(), "Compact view must render stepper buttons");
        for sr in c_steppers {
            assert!(
                sr.right() <= compact.x,
                "Compact stepper button overflowed right edge: {sr:?} vs {}",
                compact.x
            );
        }
    }

    #[test]
    fn system_shortcuts_card_includes_ctrl_8_and_ctrl_shift_enter_in_full_workspace() {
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
        let settings = crate::storage::Settings {
            dictation_only: false,
            ..Default::default()
        };
        let view = crate::ui::make_test_view(crate::app::Page::Settings, &settings);

        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(780.0, 900.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_system_shortcuts_card(ui, &p, &view);
                });
            },
        );
        let mut texts = Vec::new();
        fn collect(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
                _ => {}
            }
        }
        out.shapes.iter().for_each(|c| collect(&c.shape, &mut texts));
        let joined = texts.join("\n");
        assert!(joined.contains("Dictionary & Snippets"), "missing Ctrl+8 description: {joined}");
        assert!(texts.iter().any(|t| t == "8"), "missing Ctrl+8 keycap: {texts:?}");
        assert!(texts.iter().any(|t| t == "Shift"), "missing Shift keycap for Ctrl+Shift+Enter: {texts:?}");
        assert!(joined.contains("Paste active Prompt Lab draft"), "missing paste description: {joined}");
    }

    #[test]
    fn live_model_dropdown_resolves_presets_and_custom_values() {
        assert_eq!(
            resolve_live_model_dropdown("", false),
            LiveModelDropdownState {
                selected_preset: Some("gemini-4-live"),
                display_label: "gemini-4-live",
                show_custom_input: false,
            }
        );
        assert_eq!(
            resolve_live_model_dropdown("gemini-4-live", false),
            LiveModelDropdownState {
                selected_preset: Some("gemini-4-live"),
                display_label: "gemini-4-live",
                show_custom_input: false,
            }
        );
        assert_eq!(
            resolve_live_model_dropdown("gemini-3.8-live", false),
            LiveModelDropdownState {
                selected_preset: Some("gemini-3.8-live"),
                display_label: "gemini-3.8-live",
                show_custom_input: false,
            }
        );
        assert_eq!(
            resolve_live_model_dropdown("gemini-custom-exp", false),
            LiveModelDropdownState {
                selected_preset: None,
                display_label: "Custom…",
                show_custom_input: true,
            }
        );
        assert_eq!(
            resolve_live_model_dropdown("gemini-4-live", true),
            LiveModelDropdownState {
                selected_preset: None,
                display_label: "Custom…",
                show_custom_input: true,
            }
        );
    }

    #[test]
    fn screen_assistant_live_settings_renders_dropdown_custom_and_voice_controls() {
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

        fn collect_texts(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    out.push((t.galley.text().to_owned(), egui::Rect::from_min_size(t.pos, t.galley.size())));
                }
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect_texts(s, out)),
                _ => {}
            }
        }

        // 1. Default preset shows gemini-4-live and hides Custom live model input.
        let default_settings = crate::storage::Settings {
            assistant_provider: PromptProvider::Gemini,
            assistant_live_mode: true,
            ..Default::default()
        };
        let mut state = SettingsUiState::default();
        let mut actions = Vec::new();
        let view = crate::ui::make_test_view(crate::app::Page::Settings, &default_settings);
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 900.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_general_screen_assistant_card(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        let mut texts = Vec::new();
        out.shapes.iter().for_each(|c| collect_texts(&c.shape, &mut texts));
        assert!(texts.iter().any(|(t, _)| t == "gemini-4-live"));
        assert!(texts.iter().any(|(t, _)| t == "Aoede (Breezy)"));
        assert!(texts.iter().any(|(t, _)| t == "Fetch online voices"));
        assert!(!texts.iter().any(|(t, _)| t == "Custom live model"));

        // 2. Saved custom model & custom voice populate Custom… + Custom · unverified at Compact width.
        let custom_settings = crate::storage::Settings {
            assistant_provider: PromptProvider::Gemini,
            assistant_live_mode: true,
            assistant_live_model: "gemini-custom-live-v9".into(),
            assistant_live_voice: "voice_custom_99".into(),
            ..Default::default()
        };
        let mut custom_state = SettingsUiState::default();
        let mut custom_actions = Vec::new();
        let custom_view = crate::ui::make_test_view(crate::app::Page::Settings, &custom_settings);
        let compact_w = 444.0_f32;
        let mut out_custom = egui::FullOutput::default();
        for _ in 0..2 {
            custom_actions.clear();
            out_custom = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        pos2(0.0, 0.0),
                        vec2(compact_w, 900.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_general_screen_assistant_card(
                            ui,
                            &p,
                            &custom_view,
                            &mut custom_state,
                            &mut custom_actions,
                        );
                    });
                },
            );
        }
        let mut custom_texts = Vec::new();
        out_custom
            .shapes
            .iter()
            .for_each(|c| collect_texts(&c.shape, &mut custom_texts));
        assert!(custom_texts.iter().any(|(t, _)| t == "Custom…"));
        assert!(custom_texts.iter().any(|(t, _)| t == "Custom live model"));
        assert!(custom_texts.iter().any(|(t, _)| t == "gemini-custom-live-v9"));
        assert!(custom_texts.iter().any(|(t, _)| t == "Custom · unverified"));
        assert_eq!(custom_state.assistant_live_model_input, "gemini-custom-live-v9");

        // Click "Fetch online voices" and verify UiAction::RefreshGeminiLiveVoices is emitted.
        let fetch_pos = custom_texts
            .iter()
            .find(|(t, _)| t == "Fetch online voices")
            .map(|(_, r)| r.center())
            .expect("Fetch online voices button must render");
        for pressed in [true, false] {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        pos2(0.0, 0.0),
                        vec2(compact_w, 900.0),
                    )),
                    events: vec![
                        Event::PointerMoved(fetch_pos),
                        Event::PointerButton {
                            pos: fetch_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_general_screen_assistant_card(
                            ui,
                            &p,
                            &custom_view,
                            &mut custom_state,
                            &mut custom_actions,
                        );
                    });
                },
            );
        }
        assert!(
            custom_actions
                .iter()
                .any(|a| matches!(a, UiAction::RefreshGeminiLiveVoices)),
            "expected RefreshGeminiLiveVoices action on click"
        );
    }

    fn init_modal_test_ctx() -> (egui::Context, Palette) {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "serif"] {
            fonts.families.insert(FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts);
        let p = ThemeId::ClassicBlueprint.palette();
        crate::theme::apply(&ctx, &p, 1.0);
        (ctx, p)
    }

    fn collect_modal_texts(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::epaint::Shape::Text(t) => {
                out.push((
                    t.galley.text().to_owned(),
                    egui::Rect::from_min_size(t.pos, t.galley.size()),
                ));
            }
            egui::epaint::Shape::Vec(v) => {
                for s in v {
                    collect_modal_texts(s, out);
                }
            }
            _ => {}
        }
    }

    fn run_modal2_pass(
        ctx: &egui::Context,
        p: &Palette,
        view: &UiView<'_>,
        ui_state: &mut SettingsUiState,
        size: egui::Vec2,
        events: Vec<Event>,
    ) -> (Vec<(String, egui::Rect)>, Vec<UiAction>) {
        let mut actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), size)),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("test_modal2_scroll")
                        .show(ui, |ui| {
                            render_voice_ai(ui, p, view, ui_state, &mut actions);
                        });
                });
            },
        );
        let mut texts = Vec::new();
        out.shapes
            .iter()
            .for_each(|c| collect_modal_texts(&c.shape, &mut texts));
        let modal_texts = texts
            .iter()
            .position(|(t, _)| t == "AI writing model & benchmarks")
            .map(|i| texts.split_off(i))
            .unwrap_or_else(|| if ui_state.voice_modal == 2 { texts } else { Vec::new() });
        (modal_texts, actions)
    }

    fn click_text_target(
        ctx: &egui::Context,
        p: &Palette,
        view: &UiView<'_>,
        ui_state: &mut SettingsUiState,
        size: egui::Vec2,
        pos: egui::Pos2,
    ) -> Vec<UiAction> {
        let mut all = Vec::new();
        for pressed in [true, false] {
            let (_, mut actions) = run_modal2_pass(
                ctx,
                p,
                view,
                ui_state,
                size,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
            all.append(&mut actions);
        }
        all
    }

    #[test]
    fn modal2_benchmark_progress_renders_compact_and_inline_with_target_model() {
        use std::collections::HashSet;
        let (ctx, p) = init_modal_test_ctx();
        let stores = crate::ui::test_stores();
        let mut builtin_ids = HashSet::new();
        builtin_ids.insert("qwen2.5-1.5b".to_owned());
        let builtin_status = crate::local_llm::LocalLlmStatus {
            runtime_installed: true,
            ..stores.local_llm_status.clone()
        };
        let ollama_models = vec![
            "qwen3.5:4b".to_owned(),
            "mimo-v2.6:9b-q4_K_M".to_owned(),
        ];
        let stage = "Testing mimo-v2.6:9b-q4_K_M (1/1) · sample 3/12…";
        let model_status = ModelStatusSnapshot {
            active_speech_id: PARAKEET_ID.into(),
            parakeet_installed: true,
            benchmark_active: true,
            benchmark_target_kind: "ollama".into(),
            benchmark_target_id: "mimo-v2.6:9b-q4_K_M".into(),
            benchmark_progress: 0.25,
            benchmark_stage: stage.into(),
            ..Default::default()
        };
        let settings = Settings {
            layout: LayoutId::Sidebar,
            local_ai_backend: LocalAiBackend::Auto,
            ..Settings::default()
        };
        let view = UiView {
            models: &ollama_models,
            ollama_available: true,
            model_status: &model_status,
            local_llm_status: &builtin_status,
            installed_local_llm_ids: &builtin_ids,
            ..crate::ui::make_test_view(Page::Settings, &settings)
        };

        for screen_w in [900.0_f32, 480.0_f32] {
            let size = vec2(screen_w, if screen_w < 500.0 { 760.0 } else { 800.0 });
            let mut ui_state = SettingsUiState {
                section: SettingsSection::VoiceAi,
                voice_modal: 2,
                voice_ai_tab: 0,
                ..Default::default()
            };
            let _ = run_modal2_pass(&ctx, &p, &view, &mut ui_state, size, vec![]);
            let (mut texts, _) = run_modal2_pass(&ctx, &p, &view, &mut ui_state, size, vec![]);
            if !texts.iter().any(|(t, _)| t.contains("sample 3/12")) {
                let scroll_pos = pos2(size.x * 0.5, size.y * 0.5);
                let _ = run_modal2_pass(
                    &ctx,
                    &p,
                    &view,
                    &mut ui_state,
                    size,
                    vec![
                        Event::PointerMoved(scroll_pos),
                        Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: vec2(0.0, -320.0),
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
                texts = run_modal2_pass(&ctx, &p, &view, &mut ui_state, size, vec![]).0;
            }
            assert!(!texts.is_empty(), "Modal 2 must render on frame 2 (w={screen_w})");
            assert!(
                texts.iter().all(|(_, r)| r.max.x <= screen_w + 1.0),
                "Overflow on screen_w={screen_w}: {:?}",
                texts.iter().filter(|(_, r)| r.max.x > screen_w + 1.0).collect::<Vec<_>>()
            );
            assert!(
                !texts.iter().any(|(t, _)| t.contains("Benchmarking mimo-v2.6:9b-q4_K_M")),
                "Top-locked benchmark banner should not appear when target card is visible (w={screen_w})"
            );
            assert!(
                !texts.iter().any(|(t, _)| t == "Testing..."),
                "Old Testing... badge should be replaced by Cancel (w={screen_w})"
            );
            assert!(
                texts.iter().any(|(t, _)| t == "25%"),
                "Inline percentage 25% must appear (w={screen_w})"
            );
            let qwen_y = texts
                .iter()
                .find(|(t, _)| t == "qwen3.5:4b")
                .map(|(_, r)| r.min.y);
            let mimo_y = texts
                .iter()
                .find(|(t, _)| t == "mimo-v2.6:9b-q4_K_M")
                .map(|(_, r)| r.min.y)
                .expect("mimo-v2.6:9b-q4_K_M must be rendered");
            let stage_r = texts
                .iter()
                .find(|(t, _)| t.contains("sample 3/12"))
                .map(|(_, r)| *r)
                .expect("Inline benchmark stage text must appear");
            let cancel_r = texts
                .iter()
                .find(|(t, _)| t == "Cancel")
                .map(|(_, r)| *r)
                .expect("Inline Cancel button must appear");
            assert!(
                stage_r.min.y > mimo_y && qwen_y.is_none_or(|qy| stage_r.min.y > qy),
                "Stage text y={} must be inline below mimo-v2.6 ({mimo_y}) and qwen3.5 ({qwen_y:?})",
                stage_r.min.y
            );
            assert!(
                (cancel_r.min.y - mimo_y).abs() < 80.0 && qwen_y.is_none_or(|qy| cancel_r.min.y > qy),
                "Cancel y={} must align with mimo-v2.6 ({mimo_y}) below qwen3.5 ({qwen_y:?})",
                cancel_r.min.y
            );
            let actions = click_text_target(&ctx, &p, &view, &mut ui_state, size, cancel_r.center());
            assert!(
                actions.iter().any(|a| matches!(a, UiAction::CancelBenchmark)),
                "Clicking inline Cancel must emit CancelBenchmark, got {actions:?}"
            );
        }
    }

    #[test]
    fn modal2_download_progress_renders_compact_and_inline_with_target_row() {
        use std::collections::HashSet;
        let (ctx, p) = init_modal_test_ctx();
        let stores = crate::ui::test_stores();
        let builtin_ids = HashSet::new();
        let builtin_status = stores.local_llm_status.clone();
        let ollama_models: Vec<String> = Vec::new();
        let settings = Settings {
            layout: LayoutId::Sidebar,
            local_ai_backend: LocalAiBackend::Auto,
            ..Settings::default()
        };

        // Case A: Ollama cleanup download (`qwen3.5:4b`)
        let cleanup_status = ModelStatusSnapshot {
            active_speech_id: PARAKEET_ID.into(),
            parakeet_installed: true,
            install_active: true,
            install_kind: "cleanup".into(),
            install_target_id: "qwen3.5:4b".into(),
            install_progress: 0.42,
            install_stage: "Downloading 1.1 / 2.6 GB…".into(),
            ..Default::default()
        };
        let cleanup_view = UiView {
            models: &ollama_models,
            ollama_available: true,
            model_status: &cleanup_status,
            local_llm_status: &builtin_status,
            installed_local_llm_ids: &builtin_ids,
            ..crate::ui::make_test_view(Page::Settings, &settings)
        };
        for screen_w in [900.0_f32, 480.0_f32] {
            let (case_ctx, case_p) = init_modal_test_ctx();
            let size = vec2(screen_w, if screen_w < 500.0 { 760.0 } else { 800.0 });
            let mut ui_state = SettingsUiState {
                section: SettingsSection::VoiceAi,
                voice_modal: 2,
                voice_ai_tab: 1,
                ..Default::default()
            };
            let _ = run_modal2_pass(&case_ctx, &case_p, &cleanup_view, &mut ui_state, size, vec![]);
            let (mut texts, _) =
                run_modal2_pass(&case_ctx, &case_p, &cleanup_view, &mut ui_state, size, vec![]);
            for _ in 0..4 {
                if texts.iter().any(|(t, _)| t == "42%") {
                    break;
                }
                let scroll_pos = pos2(size.x * 0.5, size.y * 0.5);
                let _ = run_modal2_pass(
                    &case_ctx,
                    &case_p,
                    &cleanup_view,
                    &mut ui_state,
                    size,
                    vec![
                        Event::PointerMoved(scroll_pos),
                        Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: vec2(0.0, -320.0),
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
                texts =
                    run_modal2_pass(&case_ctx, &case_p, &cleanup_view, &mut ui_state, size, vec![])
                        .0;
            }
            assert!(!texts.is_empty(), "Modal 2 must render on frame 2 (w={screen_w})");
            assert!(
                texts.iter().all(|(_, r)| r.max.x <= screen_w + 1.0),
                "Overflow on screen_w={screen_w}: {:?}",
                texts.iter().filter(|(_, r)| r.max.x > screen_w + 1.0).collect::<Vec<_>>()
            );
            assert!(
                !texts.iter().any(|(t, _)| t.contains("Installing Qwen 3.5 4B")),
                "Top-locked install banner must not appear when target row is visible (w={screen_w})"
            );
            assert!(
                !texts.iter().any(|(t, _)| t == "Downloading..." || t == "Installing..."),
                "Old static status badge should be replaced by Cancel (w={screen_w})"
            );
            assert!(texts.iter().any(|(t, _)| t == "42%"));
            let earlier_y = texts
                .iter()
                .find(|(t, _)| t.contains("Qwen 2.5 1.5B") || t.contains("Qwen 3.5 2B"))
                .map(|(_, r)| r.min.y)
                .expect("Earlier catalog row before Qwen 3.5 4B must exist");
            let target_y = texts
                .iter()
                .find(|(t, _)| t == "Qwen 3.5 4B")
                .map(|(_, r)| r.min.y)
                .expect("Target row Qwen 3.5 4B must exist");
            let stage_r = texts
                .iter()
                .find(|(t, _)| t.contains("Downloading 1.1 / 2.6 GB"))
                .map(|(_, r)| *r)
                .expect("Inline download stage text must appear");
            let cancel_r = texts
                .iter()
                .find(|(t, _)| t == "Cancel")
                .map(|(_, r)| *r)
                .expect("Inline Cancel button must appear");
            assert!(
                stage_r.min.y > earlier_y && stage_r.min.y > target_y,
                "Stage text y={} must sit inline below Qwen 3.5 4B ({target_y}) and Qwen 2.5 1.5B ({earlier_y})",
                stage_r.min.y
            );
            assert!(
                cancel_r.min.y > earlier_y && (cancel_r.min.y - target_y).abs() < 60.0,
                "Cancel y={} must align with Qwen 3.5 4B ({target_y}) below Qwen 2.5 1.5B ({earlier_y})",
                cancel_r.min.y
            );
            let actions = click_text_target(
                &case_ctx,
                &case_p,
                &cleanup_view,
                &mut ui_state,
                size,
                cancel_r.center(),
            );
            assert!(
                actions.iter().any(|a| matches!(a, UiAction::CancelModelInstall)),
                "Clicking inline Cancel must emit CancelModelInstall, got {actions:?}"
            );
        }

        // Case B: Built-in local_llm download (`qwen3-4b`)
        let local_status = ModelStatusSnapshot {
            active_speech_id: PARAKEET_ID.into(),
            parakeet_installed: true,
            install_active: true,
            install_kind: "local_llm".into(),
            install_target_id: "qwen3-4b".into(),
            install_progress: 0.65,
            install_stage: "Downloading 1.6 / 2.5 GB…".into(),
            ..Default::default()
        };
        let local_view = UiView {
            models: &ollama_models,
            ollama_available: true,
            model_status: &local_status,
            local_llm_status: &builtin_status,
            installed_local_llm_ids: &builtin_ids,
            ..crate::ui::make_test_view(Page::Settings, &settings)
        };
        let size = vec2(900.0, 800.0);
        let mut ui_state = SettingsUiState {
            section: SettingsSection::VoiceAi,
            voice_modal: 2,
            voice_ai_tab: 1,
            ..Default::default()
        };
        let _ = run_modal2_pass(&ctx, &p, &local_view, &mut ui_state, size, vec![]);
        let (texts, _) = run_modal2_pass(&ctx, &p, &local_view, &mut ui_state, size, vec![]);
        assert!(!texts.iter().any(|(t, _)| t.contains("Installing Qwen 3 4B")));
        assert!(!texts.iter().any(|(t, _)| t == "Installing..."));
        assert!(texts.iter().any(|(t, _)| t == "65%"));
        let earlier_y = texts
            .iter()
            .find(|(t, _)| t.contains("Qwen 2.5 1.5B"))
            .map(|(_, r)| r.min.y)
            .unwrap();
        let target_y = texts
            .iter()
            .find(|(t, _)| t.contains("Qwen 3 4B"))
            .map(|(_, r)| r.min.y)
            .unwrap();
        let stage_r = texts
            .iter()
            .find(|(t, _)| t.contains("Downloading 1.6 / 2.5 GB"))
            .map(|(_, r)| *r)
            .unwrap();
        assert!(stage_r.min.y > earlier_y && stage_r.min.y > target_y);
    }

    #[test]
    fn modal2_off_tab_and_batch_progress_and_errors_use_compact_fallback() {
        use std::collections::HashSet;
        let (ctx, p) = init_modal_test_ctx();
        let stores = crate::ui::test_stores();
        let mut builtin_ids = HashSet::new();
        builtin_ids.insert("qwen2.5-1.5b".to_owned());
        let builtin_status = crate::local_llm::LocalLlmStatus {
            runtime_installed: true,
            ..stores.local_llm_status.clone()
        };
        let ollama_models = vec!["qwen3.5:4b".to_owned()];
        let settings = Settings {
            layout: LayoutId::Sidebar,
            local_ai_backend: LocalAiBackend::Auto,
            ..Settings::default()
        };

        // Subcase A: Install active for qwen3-4b while viewing Installed tab (tab 0) -> compact fallback strip.
        let off_tab_inst = ModelStatusSnapshot {
            active_speech_id: PARAKEET_ID.into(),
            parakeet_installed: true,
            install_active: true,
            install_kind: "local_llm".into(),
            install_target_id: "qwen3-4b".into(),
            install_progress: 0.30,
            install_stage: "Downloading 0.8 / 2.5 GB…".into(),
            ..Default::default()
        };
        let view_a = UiView {
            models: &ollama_models,
            ollama_available: true,
            model_status: &off_tab_inst,
            local_llm_status: &builtin_status,
            installed_local_llm_ids: &builtin_ids,
            ..crate::ui::make_test_view(Page::Settings, &settings)
        };
        let mut ui_state = SettingsUiState {
            section: SettingsSection::VoiceAi,
            voice_modal: 2,
            voice_ai_tab: 0,
            ..Default::default()
        };
        let size = vec2(480.0, 760.0);
        let _ = run_modal2_pass(&ctx, &p, &view_a, &mut ui_state, size, vec![]);
        let (texts, _) = run_modal2_pass(&ctx, &p, &view_a, &mut ui_state, size, vec![]);
        assert!(!texts.is_empty(), "Modal 2 must render on frame 2 (subcase A)");
        assert!(texts.iter().all(|(_, r)| r.max.x <= 481.0));
        assert!(texts.iter().any(|(t, _)| t.contains("Installing Qwen 3 4B")));
        assert!(texts.iter().any(|(t, _)| t == "30%"));
        let cancel_r = texts.iter().find(|(t, _)| t == "Cancel").map(|(_, r)| *r).unwrap();
        let actions = click_text_target(&ctx, &p, &view_a, &mut ui_state, size, cancel_r.center());
        assert!(actions.iter().any(|a| matches!(a, UiAction::CancelModelInstall)));

        // Subcase B: Batch benchmark (all_writing) on Installed tab -> compact fallback strip.
        let batch_bench = ModelStatusSnapshot {
            active_speech_id: PARAKEET_ID.into(),
            parakeet_installed: true,
            benchmark_active: true,
            benchmark_target_kind: "all_writing".into(),
            benchmark_target_id: String::new(),
            benchmark_progress: 0.50,
            benchmark_stage: "Testing Qwen 2.5 1.5B (1/2) · sample 6/12…".into(),
            ..Default::default()
        };
        let view_b = UiView {
            models: &ollama_models,
            ollama_available: true,
            model_status: &batch_bench,
            local_llm_status: &builtin_status,
            installed_local_llm_ids: &builtin_ids,
            ..crate::ui::make_test_view(Page::Settings, &settings)
        };
        let _ = run_modal2_pass(&ctx, &p, &view_b, &mut ui_state, size, vec![]);
        let (texts, _) = run_modal2_pass(&ctx, &p, &view_b, &mut ui_state, size, vec![]);
        assert!(texts.iter().all(|(_, r)| r.max.x <= 481.0));
        assert!(texts.iter().any(|(t, _)| t == "Benchmarking local AI writing models"));
        assert!(texts.iter().any(|(t, _)| t == "50%"));
        let cancel_r = texts.iter().find(|(t, _)| t == "Cancel").map(|(_, r)| *r).unwrap();
        let actions = click_text_target(&ctx, &p, &view_b, &mut ui_state, size, cancel_r.center());
        assert!(actions.iter().any(|a| matches!(a, UiAction::CancelBenchmark)));

        // Subcase C: Install error for visible qwen3-4b appears inline on tab 1 and in fallback on tab 0.
        let err_status = ModelStatusSnapshot {
            active_speech_id: PARAKEET_ID.into(),
            parakeet_installed: true,
            install_active: false,
            install_kind: "local_llm".into(),
            install_target_id: "qwen3-4b".into(),
            install_error: Some("Network interrupted".into()),
            ..Default::default()
        };
        let view_c = UiView {
            models: &ollama_models,
            ollama_available: true,
            model_status: &err_status,
            local_llm_status: &builtin_status,
            installed_local_llm_ids: &builtin_ids,
            ..crate::ui::make_test_view(Page::Settings, &settings)
        };
        ui_state.voice_ai_tab = 1;
        let _ = run_modal2_pass(&ctx, &p, &view_c, &mut ui_state, vec2(900.0, 800.0), vec![]);
        let (texts_tab1, _) =
            run_modal2_pass(&ctx, &p, &view_c, &mut ui_state, vec2(900.0, 800.0), vec![]);
        let qwen3_y = texts_tab1
            .iter()
            .find(|(t, _)| t.contains("Qwen 3 4B"))
            .map(|(_, r)| r.min.y)
            .unwrap();
        let err_y = texts_tab1
            .iter()
            .find(|(t, _)| t.contains("Network interrupted"))
            .map(|(_, r)| r.min.y)
            .expect("Install error must render on Download more tab");
        assert!(err_y > qwen3_y, "Error ({err_y}) must render inline below Qwen 3 4B ({qwen3_y})");

        ui_state.voice_ai_tab = 0;
        let _ = run_modal2_pass(&ctx, &p, &view_c, &mut ui_state, vec2(900.0, 800.0), vec![]);
        let (texts_tab0, _) =
            run_modal2_pass(&ctx, &p, &view_c, &mut ui_state, vec2(900.0, 800.0), vec![]);
        assert!(
            texts_tab0.iter().any(|(t, _)| t.contains("Network interrupted")),
            "Off-tab install error must still be visible via fallback"
        );
    }

    #[test]
    fn compact_cancel_btn_meets_wcag_aa_across_all_18_themes() {
        for theme in ThemeId::ALL {
            let p = theme.palette();
            let (fg, fill, _) = compact_cancel_colors(&p);
            let ratio = crate::theme::contrast_ratio(fg, fill);
            assert!(
                ratio >= 4.5,
                "{}: compact_cancel_btn contrast = {ratio:.2} (< 4.5)",
                theme.label()
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn smart_taps_compact_keyboard_all_palettes() {
        for theme in ThemeId::ALL {
            let ctx = egui::Context::default();
            let mut fonts = egui::FontDefinitions::default();
            for fam in ["semibold", "humanist", "serif"] {
                fonts.families.insert(FontFamily::Name(fam.into()), fonts.families[&FontFamily::Proportional].clone());
            }
            ctx.set_fonts(fonts);
            let p = theme.palette();
            crate::theme::apply(&ctx, &p, 1.0);
            let settings = Settings::default();
            let view = crate::ui::make_test_view(Page::Settings, &settings);
            let _ = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0))),
                ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    single_key_gestures_and_pill_preview(ui, &p, &view, true);
                    assert!(
                        ui.min_rect().right() <= 480.0 && ui.min_rect().bottom() <= 760.0,
                        "{theme:?}: single-key gesture card overflowed 480x760"
                    );
                });
            });
        }
    }

    #[test]
    fn general_dictation_renders_single_key_ui_retires_clean_hotkey_and_collapses_advanced() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "serif"] {
            fonts.families.insert(FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts);
        let p = ThemeId::MidnightBeacon.palette();
        crate::theme::apply(&ctx, &p, 1.0);

        fn collect_t(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push((
                    t.galley.text().to_owned(),
                    egui::Rect::from_min_size(t.pos, t.galley.size()),
                )),
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect_t(s, out)),
                _ => {}
            }
        }

        for dictation_only in [false, true] {
            let settings = Settings {
                dictation_only,
                clean_hotkey: Some("ctrl+shift+f8".into()),
                command_hotkey: None,
                assistant_hotkey: None,
                ..Settings::default()
            };
            let view = crate::ui::make_test_view(Page::Settings, &settings);
            let mut actions = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_general_dictation_card(ui, &p, &view, &mut SettingsUiState::default(), &mut actions);
                        });
                    });
                },
            );
            let mut texts = Vec::new();
            out.shapes.iter().for_each(|c| collect_t(&c.shape, &mut texts));
            let joined: String = texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
            assert!(
                joined.contains("Dictate & Quick Actions"),
                "dictation_only={dictation_only}: missing Dictate & Quick Actions"
            );
            assert!(
                !joined.contains("Dictate, Clean & Paste hotkey"),
                "dictation_only={dictation_only}: retired Clean & Paste hotkey must not render"
            );
            assert!(
                joined.contains("Lantern Action Pill"),
                "dictation_only={dictation_only}: missing 3x Lantern Action Pill gesture hint"
            );
            if !dictation_only {
                assert!(
                    joined.contains("Advanced direct shortcuts"),
                    "optional direct shortcuts disclosure must render"
                );
                assert!(
                    !joined.contains("Command Mode hotkey"),
                    "Command Mode hotkey must stay collapsed by default when unassigned"
                );
            }
        }

        // Retired legacy clean_hotkey in settings.json must never block secondary hotkey pickers.
        let conflict_settings = Settings {
            clean_hotkey: Some("pause".into()),
            ..Settings::default()
        };
        assert_eq!(
            secondary_hotkey_conflict_label(Hotkey::Pause, &conflict_settings, crate::settings_bridge::HotkeySlot::CommandMode),
            None
        );
        assert_eq!(
            secondary_hotkey_conflict_label(Hotkey::Pause, &conflict_settings, crate::settings_bridge::HotkeySlot::ScreenAssistant),
            None
        );
    }

    #[test]
    fn voice_ai_and_modal2_show_refresh_icon_btn_with_accessible_label_and_model_states() {
        use std::collections::HashSet;
        let (ctx, p) = init_modal_test_ctx();
        ctx.enable_accesskit();
        let stores = crate::ui::test_stores();

        // 1. Missing selected Built-in model must NOT silently switch to another installed Built-in model.
        let mut only_15b = HashSet::new();
        only_15b.insert("qwen2.5-1.5b".to_owned());
        let builtin_runtime = crate::local_llm::LocalLlmStatus {
            runtime_installed: true,
            ..stores.local_llm_status.clone()
        };
        let missing_builtin_settings = Settings {
            cleanup: true,
            local_ai_backend: LocalAiBackend::BuiltIn,
            local_ai_model_id: "qwen3-4b".into(),
            ..Settings::default()
        };
        let view_missing_builtin = UiView {
            local_llm_status: &builtin_runtime,
            installed_local_llm_ids: &only_15b,
            ..crate::ui::make_test_view(Page::Settings, &missing_builtin_settings)
        };
        let sum_missing = resolve_active_ai_summary(&view_missing_builtin);
        assert_eq!(sum_missing.model_label, "Qwen 3 4B (Q4_K_M)");
        assert!(sum_missing.missing_selected, "missing selected Built-in must be flagged");

        // Auto backend with missing selected Built-in (qwen3-4b) and online valid Ollama model routes to Ollama.
        let auto_ollama_fallback = Settings {
            cleanup: true,
            local_ai_backend: LocalAiBackend::Auto,
            local_ai_model_id: "qwen3-4b".into(),
            local_model: "llama3.2:latest".into(),
            ..Settings::default()
        };
        let online_ollama = vec!["llama3.2:latest".to_owned()];
        let view_auto_fallback = UiView {
            models: &online_ollama,
            ollama_available: true,
            local_llm_status: &builtin_runtime,
            installed_local_llm_ids: &only_15b,
            ..crate::ui::make_test_view(Page::Settings, &auto_ollama_fallback)
        };
        let sum_auto = resolve_active_ai_summary(&view_auto_fallback);
        assert!(!sum_auto.selected_builtin, "Auto must fall back to Ollama when Built-in selection is missing and Ollama model is ready");
        assert_eq!(sum_auto.backend_tag, "Ollama");
        assert_eq!(sum_auto.status_label, "ready on Ollama");
        assert!(!sum_auto.missing_selected);

        // 2. Offline Ollama with disk-cached models -> "Ollama unavailable" (not ready), strictly distinct from online 0-model "No models installed".
        let disk_models = vec!["qwen3.5:4b".to_owned()];
        let ollama_settings = Settings {
            cleanup: true,
            local_ai_backend: LocalAiBackend::Ollama,
            local_model: "qwen3.5:4b".into(),
            ..Settings::default()
        };
        let view_ollama_offline = UiView {
            models: &disk_models,
            ollama_available: false,
            local_llm_status: &stores.local_llm_status,
            installed_local_llm_ids: &stores.installed_local_llm_ids,
            ..crate::ui::make_test_view(Page::Settings, &ollama_settings)
        };
        let sum_offline = resolve_active_ai_summary(&view_ollama_offline);
        assert!(
            sum_offline.status_label.contains("Ollama unavailable"),
            "Expected 'Ollama unavailable', got {:?}",
            sum_offline.status_label
        );
        assert_ne!(sum_offline.status_label, "No models installed");

        let view_ollama_empty = UiView {
            models: &[],
            ollama_available: true,
            local_llm_status: &stores.local_llm_status,
            installed_local_llm_ids: &stores.installed_local_llm_ids,
            ..crate::ui::make_test_view(Page::Settings, &ollama_settings)
        };
        let sum_empty = resolve_active_ai_summary(&view_ollama_empty);
        assert_eq!(sum_empty.status_label, "No models installed");

        // 3. Row 3 & Modal 2 expose "Refresh local models" icon button (AccessKit Button) at wide and 480x760 Compact,
        //    emit RefreshModels on click, and disable when models_refreshing == true.
        let mut ui_state = SettingsUiState {
            section: SettingsSection::VoiceAi,
            voice_modal: 0,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let row_out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        render_voice_ai(ui, &p, &view_missing_builtin, &mut ui_state, &mut actions);
                    });
                });
            },
        );
        let row_update = row_out.platform_output.accesskit_update.expect("accesskit update");
        let row_refresh_node = row_update
            .nodes
            .iter()
            .find_map(|(_, node)| {
                (node.role() == egui::accesskit::Role::Button
                    && node.label() == Some("Refresh local models"))
                .then_some(node)
            })
            .expect("Row 3 must expose 'Refresh local models' icon button");
        let row_bounds = row_refresh_node.bounds().expect("Row 3 refresh button bounds");
        let row_refresh_pos = pos2(
            ((row_bounds.x0 + row_bounds.x1) * 0.5) as f32,
            ((row_bounds.y0 + row_bounds.y1) * 0.5) as f32,
        );
        for pressed in [true, false] {
            actions.clear();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0))),
                    events: vec![
                        Event::PointerMoved(row_refresh_pos),
                        Event::PointerButton {
                            pos: row_refresh_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_voice_ai(ui, &p, &view_missing_builtin, &mut ui_state, &mut actions);
                        });
                    });
                },
            );
        }
        assert!(
            actions.iter().any(|a| matches!(a, UiAction::RefreshModels)),
            "Clicking Row 3 Refresh local models must emit UiAction::RefreshModels"
        );

        // Also verify models_refreshing == true disables the Row 3 Refresh button in AccessKit.
        ui_state.models_refreshing = true;
        let disabled_row_out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        render_voice_ai(ui, &p, &view_missing_builtin, &mut ui_state, &mut actions);
                    });
                });
            },
        );
        let disabled_row_update = disabled_row_out
            .platform_output
            .accesskit_update
            .expect("disabled row accesskit update");
        let disabled_row_btn = disabled_row_update
            .nodes
            .iter()
            .find_map(|(_, node)| {
                (node.role() == egui::accesskit::Role::Button
                    && node.label() == Some("Refresh local models"))
                .then_some(node)
            })
            .expect("Row 3 Refresh local models must still exist when disabled");
        assert!(
            disabled_row_btn.is_disabled(),
            "Row 3 Refresh local models must be disabled while models_refreshing == true"
        );
        ui_state.models_refreshing = false;

        // Modal 2 wide & narrow: Refresh local models accessible label, click, no overlap,
        // Installed/Ready vs Downloadable, missing Built-in banner without Active on qwen2.5-1.5b.
        for (w, h) in [(900.0_f32, 800.0_f32), (480.0_f32, 760.0_f32)] {
            ui_state.voice_modal = 2;
            ui_state.voice_ai_tab = 0;
            ui_state.models_refreshing = false;
            let _ = run_modal2_pass(&ctx, &p, &view_missing_builtin, &mut ui_state, vec2(w, h), vec![]);
            let (m_texts, _) = run_modal2_pass(&ctx, &p, &view_missing_builtin, &mut ui_state, vec2(w, h), vec![]);
            let m_joined: String = m_texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
            assert!(!m_texts.is_empty(), "Modal 2 must render shapes at {w}x{h}");
            assert!(!m_texts.iter().any(|(t, _)| t == "Active"), "Missing selected qwen3-4b must not mark qwen2.5-1.5b Active");
            assert!(m_joined.contains("Qwen 3 4B (Q4_K_M)"), "Missing selected model must be flagged in Modal 2; got:\n{m_joined}");
            assert!(m_joined.contains("Ready"), "Installed tab must mark ready models");
            assert!(!m_texts.iter().any(|(t, _)| t == "Refresh"), "Text 'Refresh' button must be replaced by icon_action_btn");
            let bench_r = m_texts
                .iter()
                .find(|(t, _)| t == "Benchmark all")
                .map(|(_, r)| *r)
                .expect("Modal 2 must render Benchmark all");

            let (modal_ctx, _) = init_modal_test_ctx();
            modal_ctx.enable_accesskit();
            let mut m2_state = SettingsUiState {
                section: SettingsSection::VoiceAi,
                voice_modal: 2,
                voice_ai_tab: 0,
                models_refreshing: false,
                ..Default::default()
            };
            let _ = run_modal2_pass(&modal_ctx, &p, &view_missing_builtin, &mut m2_state, vec2(w, h), vec![]);
            let m_out = modal_ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("test_modal2_scroll")
                            .show(ui, |ui| {
                                render_voice_ai(ui, &p, &view_missing_builtin, &mut m2_state, &mut actions);
                            });
                    });
                },
            );
            let m_update = m_out.platform_output.accesskit_update.expect("Modal 2 accesskit update");
            let m_refresh_bounds = m_update
                .nodes
                .iter()
                .filter_map(|(_, node)| {
                    (node.role() == egui::accesskit::Role::Button
                        && node.label() == Some("Refresh local models"))
                    .then(|| node.bounds())
                    .flatten()
                })
                .find(|b| (((b.y0 + b.y1) * 0.5) as f32 - bench_r.center().y).abs() < 24.0)
                .expect("Modal 2 must expose 'Refresh local models' icon button on toolbar row");
            assert!(
                m_refresh_bounds.x1 <= f64::from(w) + 1.0,
                "Modal 2 Refresh local models overflowed width {w}: {m_refresh_bounds:?}"
            );
            assert!(
                bench_r.right() <= m_refresh_bounds.x0 as f32 + 1.0
                    || m_refresh_bounds.x1 as f32 <= bench_r.left() + 1.0
                    || bench_r.bottom() <= m_refresh_bounds.y0 as f32 + 1.0,
                "Modal 2 Benchmark all {bench_r:?} overlapped Refresh local models {m_refresh_bounds:?} at {w}x{h}"
            );
            let m_refresh_pos = pos2(
                ((m_refresh_bounds.x0 + m_refresh_bounds.x1) * 0.5) as f32,
                ((m_refresh_bounds.y0 + m_refresh_bounds.y1) * 0.5) as f32,
            );
            let refresh_actions =
                click_text_target(&modal_ctx, &p, &view_missing_builtin, &mut m2_state, vec2(w, h), m_refresh_pos);
            assert!(
                refresh_actions.iter().any(|a| matches!(a, UiAction::RefreshModels)),
                "Clicking Modal 2 Refresh local models at {w}x{h} must emit RefreshModels"
            );

            ui_state.voice_ai_tab = 1;
            let _ = run_modal2_pass(&ctx, &p, &view_missing_builtin, &mut ui_state, vec2(w, h), vec![]);
            let (d_texts, _) = run_modal2_pass(&ctx, &p, &view_missing_builtin, &mut ui_state, vec2(w, h), vec![]);
            let d_joined: String = d_texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
            assert!(d_joined.contains("Downloadable"), "Download more tab must distinguish Downloadable models");
        }

        // 4. Modal 2 keeps disk-cached Ollama models visible when offline and marks them "Ollama unavailable" (not "No models installed"),
        //    strictly distinct from online 0-model "No models installed", and flags missing selected Ollama model.
        ui_state.voice_modal = 2;
        ui_state.voice_ai_tab = 0;
        let _ = run_modal2_pass(&ctx, &p, &view_ollama_offline, &mut ui_state, vec2(480.0, 760.0), vec![]);
        let (off_m_texts, _) =
            run_modal2_pass(&ctx, &p, &view_ollama_offline, &mut ui_state, vec2(480.0, 760.0), vec![]);
        let off_m_joined: String = off_m_texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
        assert!(off_m_joined.contains("qwen3.5:4b"), "Disk-cached Ollama model must stay visible when offline");
        assert!(off_m_joined.contains("Ollama unavailable"));
        assert!(!off_m_joined.contains("No models installed"));

        let _ = run_modal2_pass(&ctx, &p, &view_ollama_empty, &mut ui_state, vec2(480.0, 760.0), vec![]);
        let (emp_m_texts, _) =
            run_modal2_pass(&ctx, &p, &view_ollama_empty, &mut ui_state, vec2(480.0, 760.0), vec![]);
        let emp_m_joined: String = emp_m_texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
        assert!(emp_m_joined.contains("No models installed"));
        assert!(!emp_m_joined.contains("Ollama unavailable"));

        let missing_ollama_settings = Settings {
            cleanup: true,
            local_ai_backend: LocalAiBackend::Ollama,
            local_model: "llama3:8b".into(),
            ..Settings::default()
        };
        let view_missing_ollama = UiView {
            models: &disk_models,
            ollama_available: true,
            local_llm_status: &stores.local_llm_status,
            installed_local_llm_ids: &stores.installed_local_llm_ids,
            ..crate::ui::make_test_view(Page::Settings, &missing_ollama_settings)
        };
        let sum_missing_ollama = resolve_active_ai_summary(&view_missing_ollama);
        assert!(sum_missing_ollama.missing_selected);
        let _ = run_modal2_pass(&ctx, &p, &view_missing_ollama, &mut ui_state, vec2(480.0, 760.0), vec![]);
        let (miss_o_texts, _) =
            run_modal2_pass(&ctx, &p, &view_missing_ollama, &mut ui_state, vec2(480.0, 760.0), vec![]);
        let miss_o_joined: String = miss_o_texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
        assert!(miss_o_joined.contains("llama3:8b"));
        assert!(!miss_o_texts.iter().any(|(t, _)| t == "Active"));

        // 5. All 18 themes meet WCAG AA contrast on badge & icon_action_btn colors.
        for theme in ThemeId::ALL {
            let tp = theme.palette();
            for tint in [None, Some(tp.green), Some(tp.amber), Some(tp.accent)] {
                let (fg, fill, _) = widgets::badge_colors(&tp, tint, false);
                let ratio = crate::theme::contrast_ratio(fg, fill);
                assert!(ratio >= 4.5, "{}: badge contrast = {ratio:.2}", theme.label());
            }
            for (hov, en) in [(false, true), (true, true), (false, false)] {
                let (fg, fill, _) = widgets::icon_action_btn_colors(&tp, hov, en);
                let ratio = crate::theme::contrast_ratio(fg, fill);
                assert!(ratio >= 4.5, "{}: icon_action_btn contrast = {ratio:.2}", theme.label());
            }
        }
    }

    #[test]
    fn compact_header_replaces_tab_grid_and_setup_strip_with_dropdown_and_search() {
        let (ctx, p) = init_modal_test_ctx();
        let settings = crate::storage::Settings {
            layout: LayoutId::Compact,
            ..Default::default()
        };
        let view = crate::ui::make_test_view(Page::Settings, &settings);
        let mut ui_state = SettingsUiState::default();
        let mut actions = Vec::new();

        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(460.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_settings(ui, &p, &view, &mut ui_state, &mut actions);
                });
            },
        );
        let mut texts = Vec::new();
        out.shapes.iter().for_each(|c| collect_modal_texts(&c.shape, &mut texts));
        // 4-chip Active Setup Strip bottom-notched titles must NOT appear on Compact main view
        assert!(
            !texts.iter().any(|(t, _)| t == "Hotkey") && !texts.iter().any(|(t, _)| t == "Cleanup"),
            "Compact header must omit stacked 4-chip Active Setup Strip: {texts:?}"
        );
        // Compact chrome must place the first General card ("App mode" or "Dictation") high above the fold (y <= 105)
        let first_card_y = texts
            .iter()
            .filter(|(t, _)| t == "App mode" || t == "Dictation")
            .map(|(_, r)| r.top())
            .fold(f32::INFINITY, f32::min);
        assert!(
            first_card_y <= 105.0,
            "Compact header must keep first card starting <= 105px, got {first_card_y:.1}"
        );

        // Opening compact_nav_open shows all 6 sections with live summary subtitles
        ui_state.compact_nav_open = true;
        let out_nav = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(460.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_settings(ui, &p, &view, &mut ui_state, &mut actions);
                });
            },
        );
        let mut nav_texts = Vec::new();
        out_nav.shapes.iter().for_each(|c| collect_modal_texts(&c.shape, &mut nav_texts));
        for sec_lbl in ["General", "Voice & AI", "Appearance", "Prompt Lab", "System", "Integrations"] {
            assert!(
                nav_texts.iter().any(|(t, _)| t == sec_lbl),
                "Compact nav dropdown missing section {sec_lbl}"
            );
        }

        // Inside a drill-down on Compact, top bar switches to <- Parent + Title (no duplicate breadcrumb card)
        ui_state.compact_nav_open = false;
        ui_state.screen_assistant_open = true;
        let out_drill = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(460.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_settings(ui, &p, &view, &mut ui_state, &mut actions);
                });
            },
        );
        let mut drill_texts = Vec::new();
        out_drill.shapes.iter().for_each(|c| collect_modal_texts(&c.shape, &mut drill_texts));
        let back_count = drill_texts.iter().filter(|(t, _)| t == "General").count();
        assert_eq!(back_count, 1, "Compact drill-down top bar must show a single Back button to General: {drill_texts:?}");
    }

    #[test]
    fn drilldowns_render_in_page_for_screen_assistant_and_voice_models() {
        let (ctx, p) = init_modal_test_ctx();
        let settings = crate::storage::Settings::default();
        let view = crate::ui::make_test_view(Page::Settings, &settings);

        // 1. General shows Screen Assistant summary card with Configure button (full controls hidden until clicked)
        let mut state = SettingsUiState::default();
        let mut actions = Vec::new();
        let out_closed = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 900.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_settings(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        let mut closed_texts = Vec::new();
        out_closed.shapes.iter().for_each(|c| collect_modal_texts(&c.shape, &mut closed_texts));
        assert!(closed_texts.iter().any(|(t, _)| t == "Screen Assistant"));
        assert!(closed_texts.iter().any(|(t, _)| t == "Configure"));
        assert!(!closed_texts.iter().any(|(t, _)| t == "Capture scope"));

        // Click Configure -> opens Screen Assistant drill-down inline
        let cfg_pos = closed_texts
            .iter()
            .find(|(t, _)| t == "Configure")
            .map(|(_, r)| r.center())
            .expect("Configure button");
        for pressed in [true, false] {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 900.0))),
                    events: vec![
                        Event::PointerMoved(cfg_pos),
                        Event::PointerButton {
                            pos: cfg_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_settings(ui, &p, &view, &mut state, &mut actions);
                    });
                },
            );
        }
        assert!(state.screen_assistant_open, "Configure must open Screen Assistant drill-down");
        let out_open = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 900.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_settings(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        let mut open_texts = Vec::new();
        out_open.shapes.iter().for_each(|c| collect_modal_texts(&c.shape, &mut open_texts));
        assert!(open_texts.iter().any(|(t, _)| t == "Capture scope"));
        assert!(open_texts.iter().any(|(t, _)| t == "Back to General"));

        // 2. Voice & AI drill-down renders inline (zero floating window/scrim layers)
        state.screen_assistant_open = false;
        state.section = SettingsSection::VoiceAi;
        state.voice_modal = 2;
        let out_m2 = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 900.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_settings(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        let mut m2_texts = Vec::new();
        out_m2.shapes.iter().for_each(|c| collect_modal_texts(&c.shape, &mut m2_texts));
        assert!(m2_texts.iter().any(|(t, _)| t == "AI writing model & benchmarks"));
        assert!(m2_texts.iter().any(|(t, _)| t == "Back to Voice & AI"));
        assert!(
            ctx.data(|d| d.get_temp::<egui::LayerId>(Id::new("voice_modal_layer_id"))).is_none(),
            "In-page drill-down must not spawn a floating voice_modal_layer_id window"
        );
    }

    #[test]
    fn hotkey_modal_has_compact_bounds_modal_layer_and_focus_return_without_breaking_capture() {
        let (ctx, p) = init_modal_test_ctx();
        let opener_id = Id::new("test_hotkey_opener_btn");
        ctx.data_mut(|d| d.insert_temp(Id::new("hotkey_modal_opener_id"), opener_id));

        let mut hk_state = HotkeyModalState {
            open: true,
            listening: true,
            captured_value: "ctrl_r".into(),
            captured_label: "Right Ctrl".into(),
            ..Default::default()
        };
        let mut actions = Vec::new();
        let mut out = egui::FullOutput::default();
        for _ in 0..2 {
            out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let _ = ui.allocate_response(vec2(80.0, 28.0), Sense::click());
                    });
                    render_hotkey_modal(ctx, &p, &mut hk_state, &mut actions);
                },
            );
        }
        assert!(ctx.memory(|m| m.top_modal_layer().is_some()), "Hotkey modal must set egui modal_layer");
        let mut texts = Vec::new();
        out.shapes.iter().for_each(|c| collect_modal_texts(&c.shape, &mut texts));
        for (_, r) in &texts {
            assert!(r.bottom() <= 756.0 && r.top() >= 4.0, "Hotkey modal content must stay inside 480x760: {r:?}");
        }
        assert!(texts.iter().any(|(t, _)| t == "Use hotkey"));

        // Raw key capture still works while listening = true
        actions.clear();
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0))),
                events: vec![Event::Key {
                    key: Key::F9,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::CTRL,
                }],
                ..Default::default()
            },
            |ctx| {
                render_hotkey_modal(ctx, &p, &mut hk_state, &mut actions);
            },
        );
        assert!(
            actions.iter().any(|a| matches!(a, UiAction::HotkeyModalCaptureKey(_))),
            "Listening hotkey modal must still capture raw Ctrl+F9: {actions:?}"
        );

        // Closing restores focus to opener_id
        hk_state.open = false;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                render_hotkey_modal(ctx, &p, &mut hk_state, &mut actions);
            },
        );
        assert_eq!(ctx.memory(|m| m.focused()), Some(opener_id));
    }

    #[test]
    fn appearance_compact_deck_filters_shuffles_expands_8_studio_jewels_and_meets_wcag() {
        assert_eq!(filtered_themes(crate::ui::ThemeFilter::All).len(), 8);
        assert_eq!(filtered_themes(crate::ui::ThemeFilter::Dark).len(), 4);
        assert_eq!(filtered_themes(crate::ui::ThemeFilter::Light).len(), 4);
        assert_eq!(theme_filter_button_label(crate::ui::ThemeFilter::All), "All themes (8)");
        assert_eq!(theme_filter_pool_label(crate::ui::ThemeFilter::Dark), "4 dark");
        assert_eq!(theme_filter_pool_label(crate::ui::ThemeFilter::Light), "4 light");

        let dark_pool = filtered_themes(crate::ui::ThemeFilter::Dark);
        let picked = next_shuffled_theme(dark_pool[0], &dark_pool, 0);
        assert_ne!(picked, dark_pool[0]);
        assert!(dark_pool.contains(&picked));

        let (ctx, p) = init_modal_test_ctx();
        ctx.enable_accesskit();
        let settings = crate::storage::Settings {
            layout: LayoutId::Compact,
            ..Default::default()
        };
        let view = crate::ui::make_test_view(Page::Settings, &settings);
        let mut state = SettingsUiState {
            section: SettingsSection::Appearance,
            ..Default::default()
        };
        let mut actions = Vec::new();
        // Expanded by default: all 8 Shader Jewels (4 Dark + 4 Light) and High Contrast toggle are immediately exposed.
        let out_expanded = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(460.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_appearance(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        let upd_exp = out_expanded.platform_output.accesskit_update.expect("accesskit update");
        let btn_labels: Vec<&str> = upd_exp
            .nodes
            .iter()
            .filter_map(|(_, n)| n.label())
            .collect();
        for expected in [
            "All themes (8)",
            "Dark themes (4)",
            "Light themes (4)",
            "Previous color scheme",
            "Next color scheme",
            "Shuffle color scheme",
            "Hide all 8 Shader Jewels",
            "High contrast mode",
        ] {
            assert!(
                btn_labels.contains(&expected),
                "Missing symbol button or toggle accessible label {expected:?}; got {btn_labels:?}"
            );
        }
        let jewel_count = ThemeId::CURATED
            .iter()
            .filter(|th| {
                upd_exp
                    .nodes
                    .iter()
                    .any(|(_, n)| n.label().is_some_and(|l| l.starts_with(th.label())))
            })
            .count();
        assert_eq!(jewel_count, 8, "Default Appearance deck must expose all 8 curated Shader Jewels");

        state.theme_deck_collapsed = true;
        let out_collapsed = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(460.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_appearance(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        let upd_col = out_collapsed.platform_output.accesskit_update.expect("accesskit update");
        let col_labels: Vec<&str> = upd_col.nodes.iter().filter_map(|(_, n)| n.label()).collect();
        assert!(col_labels.contains(&"Show all 8 Shader Jewels"));
        assert!(
            !col_labels.iter().any(|l| l.starts_with("Kiln clay")),
            "Collapsed Compact Deck must hide the 8 jewel drawer buttons"
        );

        for q in ["midnight", "titanium", "arctic", "walnut", "gilded", "rose", "cotton", "kiln"] {
            let hits = search_settings_entries(q, false);
            assert!(
                hits.iter().any(|e| e.section == SettingsSection::Appearance && e.target_key == "appearance.theme"),
                "Expected Settings Search hit for {q:?} in Appearance; got {hits:?}"
            );
        }
        let hc_hits = search_settings_entries("high contrast", false);
        assert!(
            hc_hits.iter().any(|e| e.section == SettingsSection::Appearance && e.target_key == "appearance.privacy"),
            "Expected Settings Search hit for 'high contrast' in Display & Privacy; got {hc_hits:?}"
        );

        for theme in ThemeId::ALL {
            let tp = theme.palette();
            for (sel, hov) in [(false, false), (false, true), (true, false)] {
                let (fg, fill, _) = widgets::icon_toggle_btn_colors(&tp, sel, hov);
                let ratio = crate::theme::contrast_ratio(fg, fill);
                assert!(ratio >= 4.5, "{}: icon_toggle_btn contrast = {ratio:.2}", theme.label());
            }
        }
    }

    #[test]
    fn settings_search_privacy_jumps_reach_the_named_controls_without_changing_them() {
        for dictation_only in [false, true] {
            let settings = Settings { dictation_only, ..Settings::default() };
            let view = crate::ui::make_test_view(Page::Settings, &settings);
            for (query, key, section) in [
                ("microphone", "general.microphone", SettingsSection::General),
                ("mic", "general.microphone", SettingsSection::General),
                ("microhpone", "general.microphone", SettingsSection::General),
                ("ofline", "voice_ai.speech_models", SettingsSection::VoiceAi),
                ("histroy", "system.history", SettingsSection::System),
                ("offline", "voice_ai.speech_models", SettingsSection::VoiceAi),
                ("history", "system.history", SettingsSection::System),
                ("clear history", "system.history", SettingsSection::System),
                ("cloud", "prompt_lab.cloud", SettingsSection::PromptLab),
            ] {
                let hits = search_settings_entries(query, dictation_only);
                if dictation_only && query == "cloud" {
                    assert!(hits.is_empty(), "Cloud controls require Full Workspace");
                    continue;
                }
                assert_eq!(hits.first().map(|hit| hit.target_key), Some(key), "{query}");
                let (ctx, p) = init_modal_test_ctx();
                let mut state = SettingsUiState { filter: query.into(), ..Default::default() };
                let mut actions = Vec::new();
                let screen = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0));
                let mut labels = Vec::new();
                for frame in 0..4 {
                    let out = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(screen),
                            time: Some(f64::from(frame) * 0.25),
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| {
                                egui::ScrollArea::vertical().show(ui, |ui| {
                                    if frame == 0 {
                                        render_search_jump_results(
                                            ui,
                                            &p,
                                            &mut state,
                                            &hits,
                                            true,
                                            dictation_only,
                                        );
                                    }
                                    render_settings(ui, &p, &view, &mut state, &mut actions);
                                });
                            });
                        },
                    );
                    labels.clear();
                    for shape in &out.shapes {
                        collect_modal_texts(&shape.shape, &mut labels);
                    }
                }
                let target = if key == "voice_ai.speech_models" { "Voice recognition model" } else { hits[0].title };
                assert!(
                    labels.iter().any(|(label, rect)| label == target && screen.contains_rect(*rect)),
                    "Jump to {query} missed {target}: {labels:?}"
                );
                assert_eq!(state.section, section, "{query}");
                assert_eq!(state.search_highlight_key.as_deref(), Some(key), "{query}");
                assert!(state.search_scroll_to_key.is_none(), "No matching row for {query}");
                assert!(!state.confirm_clear_history && actions.is_empty(), "{query}: {actions:?}");
            }
        }
    }

    #[test]
    fn settings_search_1click_jump_reaches_tabs_drilldowns_and_collapsed_drawers() {
        let ctx = egui::Context::default();

        let zonos = search_settings_entries("zonos", false);
        assert!(
            zonos.iter().any(|e| e.section == SettingsSection::General && e.target_key == "screen_assistant.tts"),
            "Expected Zonos match in Screen Assistant: {zonos:?}"
        );
        let mut state = SettingsUiState::default();
        apply_settings_search_jump(&ctx, &mut state, &zonos[0]);
        assert_eq!(state.section, SettingsSection::General);
        assert!(state.screen_assistant_open);

        let vram = search_settings_entries("vram", false);
        assert!(
            vram.iter().any(|e| e.section == SettingsSection::VoiceAi && e.target_key == "voice_ai.ai_models"),
            "Expected VRAM match in Voice & AI: {vram:?}"
        );

        let lc = search_settings_entries("lowercase", false);
        assert!(!lc.is_empty());
        apply_settings_search_jump(&ctx, &mut state, &lc[0]);
        assert_eq!(state.section, SettingsSection::VoiceAi);
        assert_eq!(state.voice_modal, 0);
        assert!(state.style_ui.fine_tune_open);

        let ws = search_settings_entries("writing samples", false);
        assert!(!ws.is_empty());
        apply_settings_search_jump(&ctx, &mut state, &ws[0]);
        assert!(state.style_ui.samples_open);

        let mcp = search_settings_entries("mcp json", false);
        assert!(!mcp.is_empty());
        apply_settings_search_jump(&ctx, &mut state, &mcp[0]);
        assert_eq!(state.section, SettingsSection::Integrations);
        assert!(ctx.data(|d| d.get_temp::<bool>(Id::new("settings_mcp_json_preview_open")).unwrap_or(false)));

        // Dictation Only hides full-workspace-only entries like Integrations, Screen Assistant, and Command Mode
        assert!(search_settings_entries("mcp json", true).is_empty());
        assert!(search_settings_entries("zonos", true).is_empty());
        assert!(search_settings_entries("command mode", true).is_empty());
        assert!(!search_settings_entries("sound pack", true).is_empty());
        assert!(!search_settings_entries("speech language", true).is_empty());

        // Writing preferences stays visible when searching other sections, hides when AI drill-down opens
        assert!(writing_settings_visible(SettingsSection::VoiceAi, 0, false, "theme"));
        assert!(!writing_settings_visible(SettingsSection::VoiceAi, 2, false, ""));

        // External close (simulating app.shortcuts() Esc) restores focus to screen_assistant_opener_id
        let (sa_ctx, _) = init_modal_test_ctx();
        let sa_p = ThemeId::CadSlate.palette();
        let sa_settings = crate::storage::Settings::default();
        let sa_view = crate::ui::make_test_view(Page::Settings, &sa_settings);
        let sa_opener = Id::new("test_sa_opener_btn");
        sa_ctx.data_mut(|d| d.insert_temp(Id::new("screen_assistant_opener_id"), sa_opener));
        let mut sa_state = SettingsUiState {
            section: SettingsSection::General,
            screen_assistant_open: true,
            ..Default::default()
        };
        let mut sa_actions = Vec::new();
        let _ = sa_ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 900.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_settings(ui, &sa_p, &sa_view, &mut sa_state, &mut sa_actions);
                });
            },
        );
        sa_state.screen_assistant_open = false;
        let _ = sa_ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 900.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_settings(ui, &sa_p, &sa_view, &mut sa_state, &mut sa_actions);
                });
            },
        );
        assert_eq!(sa_ctx.memory(|m| m.focused()), Some(sa_opener));
    }

    #[test]
    fn f12_s4_settings_search_covers_all_24_themes_and_distinct_integration_targets() {
        for theme in ThemeId::CURATED {
            let q = theme.label().to_lowercase();
            let hits = search_settings_entries(&q, false);
            assert!(
                hits.iter().any(|e| e.target_key == "appearance.theme"),
                "theme {:?} must match appearance.theme in SETTINGS_SEARCH_INDEX",
                theme.label()
            );
        }
        let tb = search_settings_entries("toolbox", false);
        assert!(
            tb.iter().any(|e| e.target_key == "integrations.toolbox"),
            "toolbox search must target integrations.toolbox"
        );
        let al = search_settings_entries("auto-learn", false);
        assert!(
            al.iter().any(|e| e.target_key == "integrations.autolearn"),
            "auto-learn search must target integrations.autolearn"
        );
        let vibe = search_settings_entries("vibe coding", false);
        assert!(
            vibe.iter().any(|e| e.target_key == "integrations.vibe"),
            "vibe coding search must target integrations.vibe"
        );
    }

    #[test]
    fn f13_slice3_integrations_search_key_split() {
        let dl = search_settings_entries("deep links", false);
        assert!(
            dl.iter().any(|e| e.target_key == "integrations.deeplinks"),
            "deep links search must target distinct integrations.deeplinks"
        );
        let calls = search_settings_entries("zoom", false);
        assert!(
            calls.iter().any(|e| e.target_key == "integrations.calls"),
            "call auto-detect search must target integrations.calls"
        );
    }

    #[test]
    fn desktop_settings_tabs_expose_selectable_widget_info_and_focus_ring() {
        let (ctx, p) = init_modal_test_ctx();
        ctx.enable_accesskit();
        let settings = Settings::default();
        let view = crate::ui::make_test_view(Page::Settings, &settings);
        let mut state = SettingsUiState {
            section: SettingsSection::VoiceAi,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 720.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_settings(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        let upd = out
            .platform_output
            .accesskit_update
            .expect("desktop Settings must emit accesskit update");
        for sec in SettingsSection::ALL {
            let want_toggled = if sec == SettingsSection::VoiceAi {
                egui::accesskit::Toggled::True
            } else {
                egui::accesskit::Toggled::False
            };
            let found = upd.nodes.iter().any(|(_, node)| {
                node.label() == Some(sec.label()) && node.toggled() == Some(want_toggled)
            });
            assert!(
                found,
                "Desktop Settings tab {:?} must expose SelectableLabel WidgetInfo with toggled={want_toggled:?}",
                sec.label()
            );
        }
    }

    #[test]
    fn drilldown_focus_returns_to_real_opener_or_settings_search_and_focuses_screen_assistant_back() {
        let (ctx, p) = init_modal_test_ctx();
        let settings = Settings::default();
        let view = crate::ui::make_test_view(Page::Settings, &settings);
        let desktop_screen = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0));

        // 1. Voice & AI Change buttons persist real widget IDs so fallback focus returns to them.
        let mut state = SettingsUiState {
            section: SettingsSection::VoiceAi,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(desktop_screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_settings(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        let speech_change_id = ctx
            .data(|d| d.get_temp::<Id>(Id::new(crate::ui::VOICE_REC_CHANGE_BTN_ID)))
            .expect("Voice recognition Change button ID must be persisted");
        let ai_change_id = ctx
            .data(|d| d.get_temp::<Id>(Id::new(crate::ui::AI_MODEL_CHANGE_BTN_ID)))
            .expect("AI model Change button ID must be persisted");
        assert_ne!(speech_change_id, ai_change_id);

        // Programmatic open of Modal 2 (no opener override) -> Esc returns focus to real AI Change btn.
        state.voice_modal = 2;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(desktop_screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_settings(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(desktop_screen),
                events: vec![Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_settings(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        assert_eq!(state.voice_modal, 0);
        assert_eq!(
            ctx.memory(|m| m.focused()),
            Some(ai_change_id),
            "Closing Voice Modal 2 must return focus to the real AI Change button ID"
        );

        // 2. Search jump into VoiceModal sets opener to SETTINGS_SEARCH_ID; Esc restores it.
        let offline_hit = search_settings_entries("offline", false);
        assert!(!offline_hit.is_empty());
        apply_settings_search_jump(&ctx, &mut state, &offline_hit[0]);
        assert_eq!(state.voice_modal, 1);
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(desktop_screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_settings(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(desktop_screen),
                events: vec![Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_settings(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        assert_eq!(
            ctx.memory(|m| m.focused()),
            Some(Id::new(crate::ui::SETTINGS_SEARCH_ID)),
            "Closing search-jumped Voice drilldown must restore focus to Settings search box"
        );

        // 3. Search jump into ScreenAssistant focuses Back to General on open and returns to search on Esc.
        let zonos_hit = search_settings_entries("zonos", false);
        assert!(!zonos_hit.is_empty());
        apply_settings_search_jump(&ctx, &mut state, &zonos_hit[0]);
        assert!(state.screen_assistant_open);
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(desktop_screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_settings(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        let sa_back_id = ctx
            .data(|d| d.get_temp::<Id>(Id::new(crate::ui::SCREEN_ASSISTANT_BACK_BTN_ID)))
            .expect("Screen Assistant Back to General ID must be persisted");
        assert_eq!(
            ctx.memory(|m| m.focused()),
            Some(sa_back_id),
            "Opening Screen Assistant drilldown must request initial focus on Back to General"
        );
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(desktop_screen),
                events: vec![Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_settings(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        assert!(!state.screen_assistant_open);
        assert_eq!(
            ctx.memory(|m| m.focused()),
            Some(Id::new(crate::ui::SETTINGS_SEARCH_ID)),
            "Closing search-jumped Screen Assistant drilldown must return focus to Settings search box"
        );
    }

    #[test]
    fn gemini_live_exposes_elevenlabs_fallback_off_switch_and_cloud_api_subtitle_names_elevenlabs() {
        let (ctx, p) = init_modal_test_ctx();
        ctx.enable_accesskit();
        let settings = Settings {
            assistant_provider: PromptProvider::Gemini,
            assistant_live_mode: true,
            assistant_use_elevenlabs: true,
            assistant_use_zonos: false,
            cloud_enabled: true,
            ..Settings::default()
        };
        let view = crate::ui::make_test_view(Page::Settings, &settings);
        let mut state = SettingsUiState {
            section: SettingsSection::General,
            screen_assistant_open: true,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let screen = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 1200.0));

        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        render_general_screen_assistant_card(ui, &p, &view, &mut state, &mut actions);
                    });
                });
            },
        );
        let mut texts = Vec::new();
        out.shapes
            .iter()
            .for_each(|c| collect_modal_texts(&c.shape, &mut texts));
        assert!(
            texts.iter().any(|(t, _)| t == "Fallback spoken voice"),
            "Gemini Live must expose Fallback spoken voice row: {texts:?}"
        );
        assert!(
            texts.iter().any(|(t, _)| t == "ElevenLabs fallback active"),
            "Gemini Live with ElevenLabs enabled must warn about ElevenLabs fallback: {texts:?}"
        );
        let use_win_rect = texts
            .iter()
            .find(|(t, _)| t == "Use Windows voice")
            .map(|(_, r)| *r)
            .expect("Gemini Live with ElevenLabs enabled must show 1-click Use Windows voice button");
        assert!(
            use_win_rect.right() <= screen.right(),
            "Use Windows voice must stay inside 480px Compact width: {use_win_rect:?}"
        );
        let use_win_pos = use_win_rect.center();

        for pressed in [true, false] {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![
                        Event::PointerMoved(use_win_pos),
                        Event::PointerButton {
                            pos: use_win_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_general_screen_assistant_card(
                                ui,
                                &p,
                                &view,
                                &mut state,
                                &mut actions,
                            );
                        });
                    });
                },
            );
        }
        assert!(
            actions.iter().any(|a| matches!(
                a,
                UiAction::SetAssistantTtsBackend(AssistantTtsBackend::Windows)
            )),
            "Clicking Use Windows voice must emit SetAssistantTtsBackend(Windows): {actions:?}"
        );

        // Prompt Lab "Allow paid cloud APIs" help text must name Anthropic, OpenAI, Gemini, and ElevenLabs.
        let cloud_out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_prompt_lab_cloud_card(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        let mut cloud_texts = Vec::new();
        cloud_out
            .shapes
            .iter()
            .for_each(|c| collect_modal_texts(&c.shape, &mut cloud_texts));
        let cloud_joined: String = cloud_texts
            .iter()
            .map(|(t, _)| t.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let has_complete_cloud_subtitle = cloud_joined.contains("Anthropic")
            && cloud_joined.contains("OpenAI")
            && cloud_joined.contains("Gemini")
            && cloud_joined.contains("ElevenLabs");
        assert!(
            has_complete_cloud_subtitle,
            "Allow paid cloud APIs subtitle must name Anthropic, OpenAI, Gemini, and ElevenLabs; got:\n{cloud_joined}"
        );
    }

    #[test]
    fn dictation_only_empty_search_explains_full_workspace_controls_and_behavior_label() {
        // Auto-learn dictionary edits location must match the "Behavior" card title.
        let autolearn_entry = SETTINGS_SEARCH_INDEX
            .iter()
            .find(|e| e.target_key == "integrations.autolearn")
            .expect("autolearn search entry must exist");
        assert_eq!(autolearn_entry.location, "General · Behavior");

        // Typo aliases ("cluod", "colud") and Full-Workspace-only queries explain Full Workspace mode.
        for q in [
            "cluod",
            "colud",
            "cloud",
            "cloud api",
            "openai",
            "gemini",
            "claude",
            "ask screen",
            "prompt",
            "mcp",
            "integrations",
            "meetings",
        ] {
            assert!(
                search_settings_entries(q, true).is_empty(),
                "{q:?} should have no Dictation Only hits"
            );
            let (msg, offer_mode) = empty_search_hint(q, true);
            assert!(
                offer_mode && msg.contains("Full Workspace"),
                "Dictation Only empty search for {q:?} must explain Full Workspace; got {msg:?}"
            );
        }

        // Unmatched gibberish still falls back to generic hint without offering App mode jump.
        let (generic_msg, offer_generic) = empty_search_hint("zzzyyyxxx", true);
        assert!(!offer_generic);
        assert!(generic_msg.contains("Try a different search term"));
    }

    #[test]
    fn prompt_lab_cloud_card_renders_all_four_env_key_editors_and_emits_actions() {
        let (ctx, p) = init_modal_test_ctx();
        let settings = Settings::default();
        let view = UiView {
            api_keys_present: (true, false, false),
            elevenlabs_key_present: false,
            ..crate::ui::make_test_view(Page::Settings, &settings)
        };
        let mut state = SettingsUiState::default();
        state.api_key_inputs[1] = "sk-openai-test-value".into();
        let mut actions = Vec::new();

        for (w, h) in [(760.0_f32, 900.0_f32), (480.0_f32, 900.0_f32)] {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_prompt_lab_cloud_card(ui, &p, &view, &mut state, &mut actions);
                        });
                    });
                },
            );
            let mut texts = Vec::new();
            out.shapes
                .iter()
                .for_each(|c| collect_modal_texts(&c.shape, &mut texts));
            let joined: String = texts
                .iter()
                .map(|(t, _)| t.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            assert!(joined.contains("ANTHROPIC_API_KEY: Set"), "w={w} got:\n{joined}");
            assert!(joined.contains("OPENAI_API_KEY: Not set"), "w={w} got:\n{joined}");
            assert!(joined.contains("GEMINI_API_KEY: Not set"), "w={w} got:\n{joined}");
            assert!(joined.contains("ELEVENLABS_API_KEY: Not set"), "w={w} got:\n{joined}");
            assert!(!joined.contains("sk-openai-test-value"), "Input must remain masked by default");
        }

        // Click Paste on first row (ANTHROPIC_API_KEY) and Clear on ANTHROPIC_API_KEY.
        let mut rendered_texts = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 1100.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_prompt_lab_cloud_card(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        out.shapes
            .iter()
            .for_each(|c| collect_modal_texts(&c.shape, &mut rendered_texts));
        let paste_pos = rendered_texts
            .iter()
            .find(|(t, _)| t == "Paste")
            .map(|(_, r)| r.center())
            .expect("Paste button must render");
        let clear_pos = rendered_texts
            .iter()
            .find(|(t, _)| t == "Clear")
            .map(|(_, r)| r.center())
            .expect("Clear button must render for Set key");
        for pos in [paste_pos, clear_pos] {
            for pressed in [true, false] {
                actions.clear();
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 1100.0))),
                        events: vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            render_prompt_lab_cloud_card(ui, &p, &view, &mut state, &mut actions);
                        });
                    },
                );
            }
            if pos == paste_pos {
                assert!(
                    actions.iter().any(|a| matches!(a, UiAction::PasteApiKeyEnv { var_name } if var_name == "ANTHROPIC_API_KEY")),
                    "Clicking Paste must emit PasteApiKeyEnv, got {actions:?}"
                );
            } else {
                assert!(
                    actions.iter().any(|a| matches!(a, UiAction::RemoveApiKeyEnv(v) if v == "ANTHROPIC_API_KEY")),
                    "Clicking Clear must emit RemoveApiKeyEnv, got {actions:?}"
                );
            }
        }

        // clear_api_key_drafts scrubs pasted keys, reveal toggles, and open flags.
        state.api_key_inputs = ["a".into(), "b".into(), "c".into(), "d".into()];
        state.api_key_reveal = [true; 4];
        state.api_key_editor_open = [true; 4];
        state.clear_api_key_drafts();
        assert!(state.api_key_inputs.iter().all(String::is_empty));
        assert_eq!(state.api_key_reveal, [false; 4]);
        assert_eq!(state.api_key_editor_open, [false; 4]);
    }

    #[test]
    fn ollama_offline_callout_and_custom_pull_emit_start_and_install_actions() {
        let (ctx, p) = init_modal_test_ctx();
        let settings = Settings {
            local_ai_backend: LocalAiBackend::Ollama,
            ..Settings::default()
        };
        let offline_view = UiView {
            ollama_available: false,
            ..crate::ui::make_test_view(Page::Settings, &settings)
        };
        let mut actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 600.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_ollama_offline_callout(ui, &p, &offline_view, false, &mut actions);
                });
            },
        );
        let mut texts = Vec::new();
        out.shapes
            .iter()
            .for_each(|c| collect_modal_texts(&c.shape, &mut texts));
        let start_pos = texts
            .iter()
            .find(|(t, _)| t == "Start Ollama")
            .map(|(_, r)| r.center())
            .expect("Start Ollama button must render");
        for pressed in [true, false] {
            actions.clear();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 600.0))),
                    events: vec![
                        Event::PointerMoved(start_pos),
                        Event::PointerButton {
                            pos: start_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_ollama_offline_callout(ui, &p, &offline_view, false, &mut actions);
                    });
                },
            );
        }
        assert!(
            actions.iter().any(|a| matches!(a, UiAction::StartOllama)),
            "Clicking Start Ollama must emit UiAction::StartOllama, got {actions:?}"
        );

        // Custom Ollama model pull in Modal 2 Download more tab.
        let online_view = UiView {
            ollama_available: true,
            ..crate::ui::make_test_view(Page::Settings, &settings)
        };
        let mut ui_state = SettingsUiState {
            section: SettingsSection::VoiceAi,
            voice_modal: 2,
            voice_ai_tab: 1,
            custom_ollama_model_input: "llama3.2:3b".into(),
            ..Default::default()
        };
        let _ = run_modal2_pass(&ctx, &p, &online_view, &mut ui_state, vec2(760.0, 1400.0), vec![]);
        let (dl_texts, _) =
            run_modal2_pass(&ctx, &p, &online_view, &mut ui_state, vec2(760.0, 1400.0), vec![]);
        let pull_pos = dl_texts
            .iter()
            .find(|(t, _)| t == "Pull")
            .map(|(_, r)| r.center())
            .expect("Pull button must render in Download more tab");
        let pull_actions =
            click_text_target(&ctx, &p, &online_view, &mut ui_state, vec2(760.0, 1400.0), pull_pos);
        assert!(
            pull_actions
                .iter()
                .any(|a| matches!(a, UiAction::InstallCleanupModel(id) if id == "llama3.2:3b")),
            "Clicking Pull with llama3.2:3b must emit InstallCleanupModel, got {pull_actions:?}"
        );

        ui_state.custom_ollama_model_input = "qwen3.5:cloud".into();
        let _ = click_text_target(&ctx, &p, &online_view, &mut ui_state, vec2(760.0, 1400.0), pull_pos);
        assert!(
            ui_state
                .custom_ollama_model_error
                .as_deref()
                .is_some_and(|e| e.contains("cloud")),
            "Cloud model tag must populate validation error"
        );
    }

    #[test]
    fn microphone_row_renders_refresh_button_and_empty_mic_amber_hint() {
        let (ctx, p) = init_modal_test_ctx();
        let settings = Settings::default();
        let mut view = crate::ui::make_test_view(Page::Settings, &settings);
        view.mics = &[];
        let mut state = SettingsUiState {
            section: SettingsSection::General,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let screen = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0));

        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_general_dictation_card(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        let mut texts = Vec::new();
        out.shapes
            .iter()
            .for_each(|c| collect_modal_texts(&c.shape, &mut texts));
        let joined: String = texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
        assert!(
            joined.contains("No microphone detected"),
            "Empty mic list must show clear amber hint; got:\n{joined}"
        );
        let refresh_pos = texts
            .iter()
            .find(|(t, _)| t == "Refresh")
            .map(|(_, r)| r.center())
            .expect("Microphone row must render Refresh button");

        for pressed in [true, false] {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![
                        Event::PointerMoved(refresh_pos),
                        Event::PointerButton {
                            pos: refresh_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_general_dictation_card(ui, &p, &view, &mut state, &mut actions);
                    });
                },
            );
        }
        assert!(
            actions.iter().any(|a| matches!(a, UiAction::RefreshMics)),
            "Clicking Microphone Refresh must emit UiAction::RefreshMics: {actions:?}"
        );

        // When at least one mic is present, the empty-mic warning disappears.
        let mics = ["USB Microphone".to_owned()];
        let view_with_mic = UiView { mics: &mics, ..view };
        let out_with_mic = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_general_dictation_card(ui, &p, &view_with_mic, &mut state, &mut actions);
                });
            },
        );
        let mut texts_with_mic = Vec::new();
        out_with_mic
            .shapes
            .iter()
            .for_each(|c| collect_modal_texts(&c.shape, &mut texts_with_mic));
        assert!(
            !texts_with_mic
                .iter()
                .any(|(t, _)| t.contains("No microphone detected")),
            "Detected microphones must hide the No microphone detected hint"
        );
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn speech_advice_fits_every_theme_and_the_small_window() {
        use crate::models::{BenchmarkRecord, COHERE_NANO_ID, QWEN3_ASR_1_7B_ID};
        let small = "whisper:ggml-small.en-q5_1.bin";
        for theme in ThemeId::ALL {
            let p = theme.palette();
            let fill = blend(p.surface, p.accent, if p.dark { 0.14 } else { 0.05 });
            for text in [p.fg, p.muted] {
                assert!(crate::theme::contrast_ratio(text, fill) >= 4.5, "{theme:?}: hard to read");
            }
            for size in [vec2(480.0, 760.0), vec2(900.0, 900.0)] {
                let (ctx, _) = init_modal_test_ctx();
                crate::theme::apply(&ctx, &p, 1.0);
                let settings = Settings { theme, ..Default::default() };
                let status = ModelStatusSnapshot {
                    active_speech_id: small.into(),
                    installed_whisper_ids: [small.to_owned()].into(),
                    transcribe_v060_ready: true,
                    ..Default::default()
                };
                let view = UiView { model_status: &status, ..crate::ui::make_test_view(Page::Settings, &settings) };
                let mut state = SettingsUiState { section: SettingsSection::VoiceAi, voice_modal: 1, ..Default::default() };
                let screen = Rect::from_min_size(egui::Pos2::ZERO, size);
                let mut out = egui::FullOutput::default();
                let mut actions = Vec::new();
                for _ in 0..2 {
                    out = ctx.run(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| render_voice_ai(ui, &p, &view, &mut state, &mut actions));
                    });
                }
                assert!(actions.is_empty(), "advice must never download or switch: {actions:?}");
                let mut seen = 0;
                for shape in &out.shapes {
                    let mut texts = Vec::new();
                    collect_modal_texts(&shape.shape, &mut texts);
                    for (text, rect) in texts {
                        if text.contains("For English, try Cohere") || text.contains("fewer mistakes in English") || text.contains("Nothing is sent") {
                            assert!(rect.left() >= 0.0 && rect.right() <= size.x, "{theme:?} {size:?} {text}");
                            seen += 1;
                        }
                    }
                }
                assert!(seen >= 3, "{theme:?} {size:?}: {seen}");
            }
        }
        // One test says nothing about speed. Two do, and a model that got the words wrong can't win.
        let record = |rtf, pct| BenchmarkRecord { task: "speech".into(), cases: 4, passed: 4, rtf: Some(rtf), score_pct: Some(pct), ..Default::default() };
        let mut status = ModelStatusSnapshot {
            installed_speech_ids: [COHERE_NANO_ID.to_owned(), QWEN3_ASR_1_7B_ID.to_owned()].into(),
            installed_whisper_ids: [small.to_owned()].into(),
            ..Default::default()
        };
        assert_eq!(fastest_tested_speech(&status), None);
        assert!(own_speech_file(r"D:\models\mine.gguf") && !own_speech_file("") && !own_speech_file(r"D:\x\parakeet-unified-en-0.6b-q8_0.gguf"));
        status.saved_benchmarks.results.insert(models::benchmark_key_speech(QWEN3_ASR_1_7B_ID), record(0.3, 98));
        assert_eq!(fastest_tested_speech(&status), None);
        status.saved_benchmarks.results.insert(models::benchmark_key_speech(small), record(0.01, 40));
        assert_eq!(fastest_tested_speech(&status), None);
        status.saved_benchmarks.results.insert(models::benchmark_key_speech(COHERE_NANO_ID), record(0.07, 98));
        assert_eq!(fastest_tested_speech(&status), Some(COHERE_NANO_ID));
        status.installed_speech_ids.remove(COHERE_NANO_ID);
        assert_eq!(fastest_tested_speech(&status), None);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn pareto_missing_parakeet_offers_install_and_updates_disclose_model_reuse() {
        use crate::models::{PARAKEET_ID, SPEECH_CATALOG};

        let (ctx, p) = init_modal_test_ctx();
        let settings = Settings::default();
        let model_status = ModelStatusSnapshot {
            active_speech_id: PARAKEET_ID.into(),
            parakeet_installed: false,
            ..Default::default()
        };
        let view = UiView {
            model_status: &model_status,
            ..crate::ui::make_test_view(Page::Settings, &settings)
        };
        let mut ui_state = SettingsUiState {
            section: SettingsSection::VoiceAi,
            voice_modal: 1,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let screen = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 1500.0));
        let mut out = egui::FullOutput::default();
        for _ in 0..2 {
            actions.clear();
            out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_voice_ai(ui, &p, &view, &mut ui_state, &mut actions);
                    });
                },
            );
        }
        let mut texts = Vec::new();
        out.shapes
            .iter()
            .for_each(|c| collect_modal_texts(&c.shape, &mut texts));
        let joined: String = texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");

        assert!(!joined.contains("full ZIP"), "Parakeet no longer comes with the download; got:\n{joined}");
        let downloadable = |backend| {
            SPEECH_CATALOG.iter().filter(|e| !e.filename.is_empty() && e.backend == backend).count()
        };
        let whisper = downloadable(crate::models::SpeechBackendKind::WhisperCpp);
        let newer = downloadable(crate::models::SpeechBackendKind::TranscribeGguf);
        assert!(whisper > 0 && newer > 0);
        let parakeet = downloadable(crate::models::SpeechBackendKind::BuiltinParakeet);
        assert_eq!(parakeet, 1);
        let count = |texts: &[(String, egui::Rect)], label: &str| texts.iter().filter(|(t, _)| t == label).count();
        // An older speech engine can't run the newer models, so they say so instead of offering Install.
        assert_eq!(
            (count(&texts, "Install"), count(&texts, "Needs v0.6.0")),
            (whisper + parakeet, newer),
            "old speech engine: only Whisper and Parakeet can be installed"
        );
        let ready_status = ModelStatusSnapshot {
            transcribe_v060_ready: true,
            ..model_status.clone()
        };
        let ready_view = UiView {
            model_status: &ready_status,
            ..crate::ui::make_test_view(Page::Settings, &settings)
        };
        let ready_out = ctx.run(
            egui::RawInput { screen_rect: Some(screen), ..Default::default() },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_voice_ai(ui, &p, &ready_view, &mut ui_state, &mut actions);
                });
            },
        );
        let mut ready_texts = Vec::new();
        ready_out.shapes.iter().for_each(|c| collect_modal_texts(&c.shape, &mut ready_texts));
        assert_eq!(
            (count(&ready_texts, "Install"), count(&ready_texts, "Needs v0.6.0")),
            (whisper + parakeet + newer, 0),
            "current speech engine: every downloadable model can be installed"
        );

        // System -> App updates idle subtitle discloses speech model reuse (R01) across Desk and Compact 480x760.
        for size in [vec2(900.0, 900.0), vec2(480.0, 760.0)] {
            let mut sys_actions = Vec::new();
            let sys_out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), size)),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_system_updates_card(ui, &p, &view, &mut sys_actions);
                    });
                },
            );
            let mut sys_texts = Vec::new();
            sys_out
                .shapes
                .iter()
                .for_each(|c| collect_modal_texts(&c.shape, &mut sys_texts));
            let sys_joined: String = sys_texts
                .iter()
                .map(|(t, _)| t.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            assert!(
                sys_joined.contains("reuse your installed speech models"),
                "App updates idle subtitle must disclose speech model reuse at {size:?}; got:\n{sys_joined}"
            );
        }

        // Also verify missing Parakeet modal renders cleanly at Compact 480x760 with its Install button.
        let compact_screen = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0));
        let mut compact_out = egui::FullOutput::default();
        for _ in 0..2 {
            actions.clear();
            compact_out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(compact_screen),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_voice_ai(ui, &p, &view, &mut ui_state, &mut actions);
                    });
                },
            );
        }
        let mut compact_texts = Vec::new();
        compact_out
            .shapes
            .iter()
            .for_each(|c| collect_modal_texts(&c.shape, &mut compact_texts));
        let compact_joined: String = compact_texts
            .iter()
            .map(|(t, _)| t.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            compact_joined.contains("Parakeet Unified English 0.6B") && compact_joined.contains("Install"),
            "Compact 480x760 missing Parakeet row must offer Install; got:\n{compact_joined}"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_speech_modal_renders_backends_and_emits_use_action_in_compact_and_desk() {
        let (ctx, p) = init_modal_test_ctx();
        let settings = Settings::default();
        let mut installed_speech = std::collections::HashSet::new();
        installed_speech.insert(APPLE_SPEECH_ID.into());
        installed_speech.insert(QWEN3_ASR_ID.into());
        let model_status = ModelStatusSnapshot {
            active_speech_id: APPLE_SPEECH_ID.into(),
            parakeet_installed: false,
            installed_speech_ids: installed_speech,
            ..Default::default()
        };
        let view = UiView {
            model_status: &model_status,
            hotkey_display: "Right Option (⌥)",
            ..crate::ui::make_test_view(Page::Settings, &settings)
        };
        let mut ui_state = SettingsUiState {
            section: SettingsSection::VoiceAi,
            voice_modal: 1,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let mut compact_out = egui::FullOutput::default();
        for _ in 0..2 {
            actions.clear();
            compact_out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_voice_ai(ui, &p, &view, &mut ui_state, &mut actions);
                    });
                },
            );
        }
        let mut compact_texts = Vec::new();
        compact_out
            .shapes
            .iter()
            .for_each(|c| collect_modal_texts(&c.shape, &mut compact_texts));
        assert!(compact_texts.iter().any(|(t, _)| t == "Apple SpeechAnalyzer"));
        assert!(compact_texts.iter().any(|(t, _)| t == "Done"));

        let mut desk_out = egui::FullOutput::default();
        for _ in 0..2 {
            actions.clear();
            desk_out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 1000.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_voice_ai(ui, &p, &view, &mut ui_state, &mut actions);
                    });
                },
            );
        }
        let mut desk_texts = Vec::new();
        desk_out
            .shapes
            .iter()
            .for_each(|c| collect_modal_texts(&c.shape, &mut desk_texts));
        assert!(desk_texts.iter().any(|(t, _)| t == "Apple SpeechAnalyzer"));
        assert!(desk_texts.iter().any(|(t, _)| t == "Qwen3-ASR 0.6B"));
        assert!(!desk_texts.iter().any(|(t, _)| t == "Parakeet Unified English 0.6B"));

        let use_rect = desk_texts
            .iter()
            .find(|(t, _)| t == "Use")
            .map(|(_, r)| *r)
            .expect("Non-active installed Qwen3-ASR must show Use button");
        let click_pos = use_rect.center();
        for pressed in [true, false] {
            actions.clear();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 1000.0))),
                    events: vec![
                        Event::PointerMoved(click_pos),
                        Event::PointerButton {
                            pos: click_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_voice_ai(ui, &p, &view, &mut ui_state, &mut actions);
                    });
                },
            );
        }
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, UiAction::SelectSpeechModel(id) if id == QWEN3_ASR_ID)),
            "Clicking Use on Qwen3-ASR must emit SelectSpeechModel({QWEN3_ASR_ID}), got {actions:?}"
        );
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn transcribe_v060_upgrade_banner_and_new_catalog_cards_render_and_trigger_actions() {
        use crate::models::{COHERE_NANO_ID, PARAKEET_ID, PARAKEET_ULTRA_ID, QWEN3_ASR_1_7B_ID};
        use egui::{pos2, vec2, Event, Modifiers};

        let (ctx, p) = init_modal_test_ctx();
        let settings = Settings::default();
        let model_status = ModelStatusSnapshot {
            active_speech_id: PARAKEET_ID.into(),
            parakeet_installed: true,
            transcribe_v060_ready: false,
            transcribe_upgrade_available: true,
            ..Default::default()
        };
        let view = UiView {
            model_status: &model_status,
            ..crate::ui::make_test_view(Page::Settings, &settings)
        };

        let mut ui_state = SettingsUiState {
            section: SettingsSection::VoiceAi,
            voice_modal: 1,
            ..Default::default()
        };
        let mut actions = Vec::new();

        // A narrow and a wide window, tall enough for the first cards, must both render the banner and new Apache-2.0 catalog entries.
        for size in [vec2(480.0, 960.0), vec2(900.0, 1000.0)] {
            let mut out = egui::FullOutput::default();
            for _ in 0..2 {
                actions.clear();
                out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), size)),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            render_voice_ai(ui, &p, &view, &mut ui_state, &mut actions);
                        });
                    },
                );
            }
            let mut texts = Vec::new();
            out.shapes
                .iter()
                .for_each(|c| collect_modal_texts(&c.shape, &mut texts));
            let joined: String = texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join(" | ");
            assert!(
                joined.contains("Speech engine v0.6.0 update available"),
                "Upgrade banner missing at {size:?}: {joined}"
            );
            assert!(
                joined.contains("Parakeet Ultra 0.6B"),
                "Parakeet Ultra catalog card missing at {size:?}: {joined}"
            );
            assert!(
                joined.contains("Cohere Transcribe 2.0 Nano"),
                "Cohere catalog card missing at {size:?}: {joined}"
            );
            assert!(
                joined.contains("Qwen3-ASR 1.7B"),
                "Qwen3-ASR 1.7B catalog card missing at {size:?}: {joined}"
            );
            assert!(
                texts.iter().any(|(t, _)| t == "transcribe.cpp"),
                "transcribe.cpp badge missing at {size:?}"
            );

            // Clicking the banner CTA emits UpgradeTranscribeRuntime.
            let cta_rect = texts
                .iter()
                .find(|(t, _)| t == "Update Speech Engine")
                .map(|(_, r)| *r)
                .expect("Update Speech Engine CTA button missing");
            let click_pos = cta_rect.center();
            for pressed in [true, false] {
                actions.clear();
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), size)),
                        events: vec![
                            Event::PointerMoved(click_pos),
                            Event::PointerButton {
                                pos: click_pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            render_voice_ai(ui, &p, &view, &mut ui_state, &mut actions);
                        });
                    },
                );
            }
            assert!(
                actions.iter().any(|a| matches!(a, UiAction::UpgradeTranscribeRuntime)),
                "Clicking Update Speech Engine at {size:?} must emit UpgradeTranscribeRuntime, got {actions:?}"
            );
        }

        // Verify all three catalog IDs are present and distinct.
        assert_ne!(PARAKEET_ULTRA_ID, COHERE_NANO_ID);
        assert_ne!(COHERE_NANO_ID, QWEN3_ASR_1_7B_ID);
        assert_ne!(PARAKEET_ULTRA_ID, QWEN3_ASR_1_7B_ID);
    }
}
