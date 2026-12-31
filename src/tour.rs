//! Guided Spotlight Tour, Setup Checklist, and 3-step Interactive Mic Quiz state machines.
//!
//! Pure-Rust, zero external dependencies, 100% unit-testable without a live audio device or window.


use crate::app::Page;
use crate::storage::Settings;
use crate::ui::SettingsSection;
use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

// ---------------------------------------------------------------------------
// 1. Per-frame TourRegistry
// ---------------------------------------------------------------------------

#[derive(Default, Debug)]
struct TourRegistryInner {
    rects: HashMap<&'static str, egui::Rect>,
    requested_reveal: Option<&'static str>,
    just_revealed: bool,
}

/// Lightweight per-frame registry mapping semantic widget IDs (e.g. `"dictate.puck"`) to screen
/// coordinates so the Spotlight overlay can paint a live interactive cutout around any control
/// and request `scroll_to_me` when the target is off-screen.
#[derive(Default, Debug)]
pub struct TourRegistry {
    inner: Mutex<TourRegistryInner>,
}

impl TourRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Clear previous frame's widget rectangles at the start of each frame (preserves any pending
    /// `requested_reveal` until the target widget renders and scrolls itself into view).
    pub fn begin_frame(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.rects.clear();
    }

    /// Register a widget's screen rectangle for the current frame.
    pub fn register(&self, target_id: &'static str, rect: egui::Rect) {
        if rect.is_positive() {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.rects.insert(target_id, rect);
        }
    }

    /// One-line helper for UI screens: registers `resp.rect` AND scrolls the widget into view
    /// if the Spotlight tour requested a reveal for `target_id`.
    pub fn track(&self, target_id: &'static str, resp: &egui::Response) {
        if self.track_reveal(target_id, resp.rect) {
            resp.scroll_to_me(Some(egui::Align::Center));
        }
    }

    pub fn track_rect(&self, target_id: &'static str, ui: &egui::Ui, rect: egui::Rect) {
        if self.track_reveal(target_id, rect) {
            let align = if target_id == "settings.writing_preferences" {
                egui::Align::TOP
            } else {
                egui::Align::Center
            };
            ui.scroll_to_rect(rect, Some(align));
        }
    }

    fn track_reveal(&self, target_id: &'static str, rect: egui::Rect) -> bool {
        if !rect.is_positive() {
            return false;
        }
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.rects.insert(target_id, rect);
        if g.requested_reveal == Some(target_id) {
            g.requested_reveal = None;
            g.just_revealed = true;
            return true;
        }
        false
    }

    /// Ask the next frame that renders `target_id` to auto-scroll it into view.
    pub fn request_reveal(&self, target_id: &'static str) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.requested_reveal = Some(target_id);
        g.just_revealed = false;
    }

    pub fn clear_reveal(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.requested_reveal = None;
        g.just_revealed = false;
    }

    /// Returns `true` if a requested reveal scrolled a target into view since the last check,
    /// clearing the flag so reduced-motion callers can schedule one extra repaint.
    pub fn take_just_revealed(&self) -> bool {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut g.just_revealed)
    }

    pub fn requested_reveal(&self) -> Option<&'static str> {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.requested_reveal
    }

    pub fn rect_of(&self, target_id: &str) -> Option<egui::Rect> {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.rects.get(target_id).copied()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.rects.len()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

// ---------------------------------------------------------------------------
// 2. Built-in 9-step Guided Tour + Ad-hoc Spotlight
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TourSampleAction {
    LoadLabSamplePrompt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TourStep {
    pub id: &'static str,
    pub target_id: &'static str,
    pub page: Page,
    pub settings_section: Option<SettingsSection>,
    pub title: &'static str,
    pub body: &'static str,
    pub sample_action: Option<TourSampleAction>,
}

pub const HOME_MIC_GUIDE: &str = "Click a text box in another app, then hold your shortcut and release to finish. The Home mic starts a voice test here. Finish saves it to History. Discard cancels it.";

pub const BUILT_IN_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "home-dictate",
        target_id: "dictate.puck",
        page: Page::Dictate,
        settings_section: None,
        title: "Home Dictate",
        body: HOME_MIC_GUIDE,
        sample_action: None,
    },
    TourStep {
        id: "quiet-info-cards",
        target_id: "dictate.info_cards",
        page: Page::Dictate,
        settings_section: None,
        title: "Quiet Mode & Info Cards",
        body: "Late-night whisper capture, audio file drop-to-transcribe, and quick tip cards live right on Home. Dismiss any tip once you know it.",
        sample_action: None,
    },
    TourStep {
        id: "prompt-lab",
        target_id: "writing.tabs",
        page: Page::Lab,
        settings_section: None,
        title: "Prompt Lab",
        body: "Switch between Rewrite text and Prompt Lab in Writing. In Prompt Lab, dictate rough ideas, annotate phrases, and check your draft before refining it.",
        sample_action: None,
    },
    TourStep {
        id: "meetings",
        target_id: "meetings.record",
        page: Page::Meetings,
        settings_section: None,
        title: "Bot-Free Meetings",
        body: "Capture your mic plus system audio locally with automatic speaker clustering, summary templates, post-meeting skills, and cited Q&A.",
        sample_action: None,
    },
    TourStep {
        id: "scratchpad-tasks",
        target_id: "scratchpad.editor",
        page: Page::Scratchpad,
        settings_section: None,
        title: "Scratchpad & My Tasks",
        body: "Keep quick voice notes organized in folders, and track every meeting action item and Markdown checklist together in Tasks.",
        sample_action: None,
    },
    TourStep {
        id: "insights-voice-profile",
        target_id: "nav.insights",
        page: Page::Insights,
        settings_section: None,
        title: "Insights & Voice Profile",
        body: "See words dictated, typing time saved, streaks, your 16-week activity heatmap, Voice Profile archetype, and full searchable History.",
        sample_action: None,
    },
    TourStep {
        id: "transforms-style",
        target_id: "transforms.grid",
        page: Page::Transforms,
        settings_section: None,
        title: "Rewrite text",
        body: "Select a passage and choose Edit selection to use a recipe. Open Manage recipes to edit a recipe or add your own.",
        sample_action: None,
    },
    TourStep {
        id: "dictionary-snippets",
        target_id: "dictionary.add",
        page: Page::Dictionary,
        settings_section: None,
        title: "Dictionary & Snippets",
        body: "Fix recurring names or jargon deterministically before cleanup, review auto-learned edit suggestions, and expand dynamic voice snippets.",
        sample_action: None,
    },
    TourStep {
        id: "local-ai-mcp",
        target_id: "settings.integrations",
        page: Page::Settings,
        settings_section: Some(SettingsSection::Integrations),
        title: "Local AI & MCP Integrations",
        body: "Run built-in local AI that auto-unloads to 0 MB VRAM when idle, connect Claude/Cursor/Antigravity via MCP, and enable Vibe Coding or screen-share hiding.",
        sample_action: None,
    },
];

pub const RELEASE_1_18_0_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1180-themes",
        target_id: "settings.theme_deck",
        page: Page::Settings,
        settings_section: Some(SettingsSection::Appearance),
        title: "Find the six textured themes",
        body: "Select the sparkle icon in Color scheme, then use the arrows to try the six textured themes.",
        sample_action: None,
    },
    TourStep {
        id: "v1180-updates",
        target_id: "settings.updates",
        page: Page::Settings,
        settings_section: Some(SettingsSection::System),
        title: "Check for signed updates",
        body: "Check for updates looks for a new Draftr release. The update also verifies and updates the companion command-line tool.",
        sample_action: None,
    },
    TourStep {
        id: "v1180-mcp",
        target_id: "settings.mcp_test",
        page: Page::Settings,
        settings_section: Some(SettingsSection::Integrations),
        title: "Test the local connection",
        body: "Select Test MCP Handshake to check whether an assistant can connect to Draftr. This test does not enable write access.",
        sample_action: None,
    },
];

pub const RELEASE_1_17_0_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1170-scratchpad",
        target_id: "scratchpad.dictate",
        page: Page::Scratchpad,
        settings_section: None,
        title: "Speak into a note",
        body: "Choose Dictate here to start recording. When you finish, Draftr adds your words to the end of this note.",
        sample_action: None,
    },
    TourStep {
        id: "v1170-tasks",
        target_id: "tasks.add",
        page: Page::Tasks,
        settings_section: None,
        title: "See your tasks together",
        body: "Enter a task, optionally choose a due date, then select Add. The list also includes Scratchpad checklists and meeting action items.",
        sample_action: None,
    },
    TourStep {
        id: "v1170-insights",
        target_id: "insights.history",
        page: Page::Insights,
        settings_section: None,
        title: "Find a past dictation",
        body: "Search for a phrase in your completed dictations. Use Day or App to group the results.",
        sample_action: None,
    },
];

const RELEASE_1_17_1_TOUR_STEPS: &[TourStep] = &[
    RELEASE_1_17_0_TOUR_STEPS[0],
    RELEASE_1_17_0_TOUR_STEPS[1],
    RELEASE_1_17_0_TOUR_STEPS[2],
    RELEASE_1_18_0_TOUR_STEPS[0],
];

pub const RELEASE_1_16_0_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1160-capture",
        target_id: "meetings.record",
        page: Page::Meetings,
        settings_section: None,
        title: "Set up a meeting",
        body: "Choose a template and whether to include system audio. Start meeting begins recording and opens the live notepad.",
        sample_action: None,
    },
    TourStep {
        id: "v1160-list",
        target_id: "meetings.list",
        page: Page::Meetings,
        settings_section: None,
        title: "Find a saved meeting",
        body: "Search by name or choose a folder. Select a meeting to open its notes. In Compact, the notes replace the list.",
        sample_action: None,
    },
    TourStep {
        id: "v1160-reader",
        target_id: "meetings.reader",
        page: Page::Meetings,
        settings_section: None,
        title: "Read meeting notes",
        body: "Open Summary & Tasks for action items, My Notes for your own notes, or Transcript for the conversation.",
        sample_action: None,
    },
    TourStep {
        id: "v1160-calls",
        target_id: "settings.calls",
        page: Page::Meetings,
        settings_section: None,
        title: "Choose whether to detect calls",
        body: "Use Call Auto-Detect in Meetings Options to control whether Draftr offers to take notes when a call starts.",
        sample_action: None,
    },
];

pub const RELEASE_1_15_0_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1150-header",
        target_id: "settings.header",
        page: Page::Settings,
        settings_section: Some(SettingsSection::General),
        title: "Find a setting",
        body: "Use the search box at the top of Settings. In Compact, open it with the magnifying glass. Choose a result to jump to that setting.",
        sample_action: None,
    },
    TourStep {
        id: "v1150-drilldowns",
        target_id: "settings.local_ai",
        page: Page::Settings,
        settings_section: Some(SettingsSection::VoiceAi),
        title: "Choose a cleanup model",
        body: "In the AI model row, choose Change to compare models. Use the back button to return to Voice & AI.",
        sample_action: None,
    },
    TourStep {
        id: "v1150-themes",
        target_id: "settings.theme_deck",
        page: Page::Settings,
        settings_section: Some(SettingsSection::Appearance),
        title: "Compare color schemes",
        body: "Use the sun or moon to filter themes. Open the grid and select a color scheme to apply it.",
        sample_action: None,
    },
];

pub const RELEASE_1_14_3_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1143-models",
        target_id: "lab.models",
        page: Page::Lab,
        settings_section: None,
        title: "Check which model is selected",
        body: "Open Models to see which AI will work on your draft and whether it runs locally or in the cloud.",
        sample_action: None,
    },
    TourStep {
        id: "v1143-draft",
        target_id: "lab.draft",
        page: Page::Lab,
        settings_section: None,
        title: "Speak into Draft",
        body: "Use your dictation shortcut to add text to Draft. With an empty, editable draft you can also try a sample.",
        sample_action: Some(TourSampleAction::LoadLabSamplePrompt),
    },
    TourStep {
        id: "v1143-engineer",
        target_id: "lab.engineer",
        page: Page::Lab,
        settings_section: None,
        title: "Improve your prompt",
        body: "With text in Draft, choose Refine to improve it while preserving intent, or Check for a scored review.",
        sample_action: Some(TourSampleAction::LoadLabSamplePrompt),
    },
    TourStep {
        id: "v1143-more",
        target_id: "lab.more",
        page: Page::Lab,
        settings_section: None,
        title: "Find a recovered draft",
        body: "Open the three-dot menu. Recovery appears only when there is a rescued draft. Choose Load into draft to bring it back.",
        sample_action: None,
    },
];

const RELEASE_1_32_0_TOUR_STEPS: &[TourStep] = if crate::release_notes::ON_MAC {
    &[TourStep {
        id: "v1320-mac-permissions",
        target_id: crate::release_notes::V1320_TARGET,
        page: Page::Settings,
        settings_section: Some(SettingsSection::System),
        title: "What macOS lets Draftr do",
        body: "This shows whether the microphone, the talk key and pasting are on. If one is off, a button opens the right page and the steps are here too.",
        sample_action: None,
    }]
} else {
    &[TourStep {
        id: "v1320-speech-repair",
        target_id: crate::release_notes::V1320_TARGET,
        page: Page::Settings,
        settings_section: Some(SettingsSection::VoiceAi),
        title: "What turns your voice into text",
        body: "If the speech model you use doesn't start, a Repair button shows up here. It downloads the model again only if its file is damaged.",
        sample_action: None,
    }]
};

const RELEASE_1_31_2_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1312-cleanup-ai",
        target_id: "settings.local_ai",
        page: Page::Settings,
        settings_section: Some(SettingsSection::VoiceAi),
        title: "The AI that tidies your words",
        body: "Its writing test changed, so test your models again before you compare scores. How much it may reword is set just below.",
        sample_action: None,
    },
];

const RELEASE_1_31_1_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1311-language",
        target_id: "settings.voice_recognition",
        page: Page::Settings,
        settings_section: Some(SettingsSection::VoiceAi),
        title: "Choose the language you speak",
        body: "Draftr uses this to tell a word from a hesitation. With German chosen, it keeps \"er\" and \"um\".",
        sample_action: None,
    },
];

const RELEASE_1_31_0_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1310-downloads",
        target_id: "settings.voice_recognition",
        page: Page::Settings,
        settings_section: Some(SettingsSection::VoiceAi),
        title: "Get another speech model",
        body: "Choose a model here to download it. If it stops early, start it again and it uses what was already saved.",
        sample_action: None,
    },
];

const RELEASE_1_30_0_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1300-speech-picks",
        target_id: "settings.voice_recognition",
        page: Page::Settings,
        settings_section: Some(SettingsSection::VoiceAi),
        title: "See which speech model fits",
        body: "On Windows, open the model list for advice on the language you speak. Your model stays until you pick another.",
        sample_action: None,
    },
    TourStep {
        id: "v1300-updates",
        target_id: "settings.updates",
        page: Page::Settings,
        settings_section: Some(SettingsSection::System),
        title: "Choose when Draftr looks for updates",
        body: "Draftr looks for a new version when it opens. You can turn that off here and check yourself instead.",
        sample_action: None,
    },
];

const RELEASE_1_29_1_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1291-refine",
        target_id: "lab.engineer",
        page: Page::Lab,
        settings_section: None,
        title: "Improve a prompt",
        body: "Put a prompt in Draft, then choose Refine. The new Command deck and The Line pages call it Improve.",
        sample_action: Some(TourSampleAction::LoadLabSamplePrompt),
    },
];

const RELEASE_1_29_0_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1290-pages",
        target_id: "settings.look",
        page: Page::Settings,
        settings_section: Some(SettingsSection::Appearance),
        title: "New pages for two styles",
        body: "Pick Command deck or The Line. Under Pages, Classic brings back the pages you know.",
        sample_action: None,
    },
];

const RELEASE_1_28_0_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1280-styles",
        target_id: "settings.look",
        page: Page::Settings,
        settings_section: Some(SettingsSection::Appearance),
        title: "Pick a style",
        body: "Command deck and The Line look, move and sound different. Original is one click away.",
        sample_action: None,
    },
    TourStep {
        id: "v1280-meetings",
        target_id: "meetings.record",
        page: Page::Meetings,
        settings_section: None,
        title: "Record a long call without babysitting it",
        body: "You can switch headphones or speakers while you record. Summaries and action items read the whole transcript, and dictation works while they are written.",
        sample_action: None,
    },
    TourStep {
        id: "v1280-sends-last",
        target_id: "settings.assistant_engine",
        page: Page::Settings,
        settings_section: Some(SettingsSection::General),
        title: "Choose who answers Ask Screen",
        body: "Gemini Live gets the picture and your voice only after you finish asking. Press Esc before then and nothing is sent. The local model keeps pictures on this PC.",
        sample_action: None,
    },
];

const RELEASE_1_27_3_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1273-speech-v060",
        target_id: "settings.voice_recognition",
        page: Page::Settings,
        settings_section: Some(SettingsSection::VoiceAi),
        title: "Speech engine v0.6.0 & optional local models",
        body: "Bundled Windows speech now runs on transcribe.cpp v0.6.0 with automatic post-update sync, custom Dictionary boosting, and optional downloads for Parakeet Ultra 0.6B, Cohere Transcribe 2.0 Nano, and Qwen3-ASR 1.7B.",
        sample_action: None,
    },
    TourStep {
        id: "v1273-dict-snippets",
        target_id: "dictionary.add",
        page: Page::Dictionary,
        settings_section: None,
        title: "List-first Dictionary & Snippets + Quick Launcher",
        body: "Manage words, preset packs with 1-click Undo, and reusable snippets in one fast list, or open the Quick Snippet Launcher from the Lantern Action Pill, tray, or Command Palette.",
        sample_action: None,
    },
];

const RELEASE_1_27_2_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1272-themes",
        target_id: "settings.theme_deck",
        page: Page::Settings,
        settings_section: Some(SettingsSection::Appearance),
        title: "Explore 8 Tactile 3D Studio themes",
        body: "Switch between 4 Dark and 4 Light studio finishes in Look & Mode, or turn on the dedicated High Contrast accessibility switch right below.",
        sample_action: None,
    },
    TourStep {
        id: "v1272-updates",
        target_id: "settings.updates",
        page: Page::Settings,
        settings_section: Some(SettingsSection::System),
        title: "Updates keep your local model",
        body: "Check for updates here. Normal in-app updates download only the signed executables (~33 MB) and reuse your installed English speech model.",
        sample_action: None,
    },
];

const RELEASE_1_27_1_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1271-single-key",
        title: "One key for every dictation gesture",
        body: "Hold to talk or double-tap for hands-free on Right Ctrl (or your chosen key). Tap once while recording for cleaned text, twice for raw words, or press Esc to discard.",
        ..RELEASE_1_26_0_TOUR_STEPS[0]
    },
    TourStep {
        id: "v1271-action-pill",
        title: "Triple-press for the Lantern Action Pill",
        body: "Triple-press while idle to open quick actions without stealing focus from your active editor. Use Reply... to preview and copy or insert a draft safely, or hold your hotkey to speak an edit.",
        ..RELEASE_1_26_1_TOUR_STEPS[0]
    },
];

const RELEASE_1_27_0_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1270-dictation",
        title: "Choose your finish",
        body: "Bundled English speech uses the CPU while the GPU starts, then frees the CPU standby once ready. With Smart taps on, double-tap to start and tap once for cleaned text or twice for plain text.",
        ..RELEASE_1_26_0_TOUR_STEPS[0]
    },
    TourStep {
        id: "v1270-safety",
        title: "Verified companion updates & saved work",
        body: "Windows updates verify both Draftr.exe and draftr-cli.exe before replacing files (and macOS checks filter on .dmg assets), while Meetings, Scratchpad, Tasks, and privacy settings guard against interrupted writes.",
        ..RELEASE_1_18_0_TOUR_STEPS[1]
    },
    TourStep {
        id: "v1270-clipboard",
        title: "Keep your latest copy",
        body: "If the clipboard changes before a paste, check the original app. If the words are missing, use Copy in the Lantern to recover them.",
        ..RELEASE_1_26_1_TOUR_STEPS[0]
    },
    TourStep {
        id: "v1270-prompt-lab",
        title: "Refine prompts without intent drift",
        body: "Prompt Lab defaults to Refine with source-aware scoring that preserves tentative wording and permissions. Explore Dictionary & Snippets for the new offline Presets library.",
        ..RELEASE_1_14_3_TOUR_STEPS[2]
    },
];

const RELEASE_1_26_1_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1261-recovery",
        target_id: "home.options",
        page: Page::Dictate,
        settings_section: None,
        title: "Recover text directly from the Lantern",
        body: "Keep the Lantern enabled. If a paste is not confirmed, check the original app first. Copy or dismiss in the Lantern; clear all removes notices, not text. Resolve a pending clipboard there too.",
        sample_action: None,
    },
];

const RELEASE_1_26_0_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1260-shortcuts",
        target_id: crate::release_notes::PRIMARY_SHORTCUT_TARGET,
        title: "Turn on Smart taps",
        body: "Double-tap your primary shortcut to start. Tap once to clean up the text or twice to keep spoken corrections. Text appears when you finish.",
        ..RELEASE_1_19_0_TOUR_STEPS[0]
    },
    TourStep {
        id: "v1260-review",
        title: "Review the whole group",
        body: "When a request arrives, choose Review request in the top banner. Check each meeting and task before choosing Apply all or Reject all.",
        ..RELEASE_1_25_0_TOUR_STEPS[0]
    },
    TourStep {
        id: "v1260-access",
        title: "Choose assistant access",
        body: "MCP starts read-only. Allow MCP/CLI writes enables supported edits. Meeting task changes still need your approval in Draftr.",
        ..RELEASE_1_25_0_TOUR_STEPS[2]
    },
];

const RELEASE_1_25_0_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1250-review",
        target_id: "meetings.reader",
        page: Page::Meetings,
        settings_section: None,
        title: "Review the exact task",
        body: "When an assistant requests a change, choose Review request. Check the meeting date, task and proposed status before choosing Apply.",
        sample_action: None,
    },
    TourStep {
        id: "v1250-tasks",
        target_id: "tasks.add",
        page: Page::Tasks,
        settings_section: None,
        title: "Check your task list",
        body: "Approved meeting changes appear in Tasks. Reject leaves the task alone. Cancel or Esc lets you review again before the request expires.",
        sample_action: None,
    },
    TourStep {
        id: "v1250-permissions",
        target_id: "settings.integrations",
        page: Page::Settings,
        settings_section: Some(SettingsSection::Integrations),
        title: "Control assistant access",
        body: "Keep Allow MCP/CLI writes off to block meeting task requests. Turning it on allows other supported edits and lets assistants request meeting task changes.",
        sample_action: None,
    },
];

const RELEASE_1_24_1_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1241-history-report",
        target_id: "insights.history",
        page: Page::Insights,
        settings_section: None,
        title: "Report a problem from any History row",
        body: "Hit a paste miss or timing glitch? Click Report on any past dictation in History (or open Report a problem from the tray menu or Ctrl+K) to inspect and send a scrubbed diagnostic receipt.",
        sample_action: None,
    },
    TourStep {
        id: "v1241-help-report",
        target_id: "sidebar.checklist",
        page: Page::Help,
        settings_section: None,
        title: "Zero dictated words ever recorded",
        body: "The on-device Flight Recorder captures only structural metadata (engine timings, window classes, and paste/audio telemetry) — never your words, audio, or clipboard text — and you can inspect every field before sending.",
        sample_action: None,
    },
    TourStep {
        id: "v1241-home-options",
        target_id: "home.options",
        page: Page::Dictate,
        settings_section: None,
        title: "Per-window Options & signed updates",
        body: "Keep using Ctrl+, Options across every window while normal in-app updates stay fast (~30 MB Ed25519-signed executables) and keep your local speech model intact.",
        sample_action: None,
    },
];

const RELEASE_1_24_0_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1240-options",
        target_id: "home.options",
        page: Page::Dictate,
        settings_section: None,
        title: "Open per-window Options",
        body: "Click Options (or press Ctrl+,) in any window to adjust Capture, Style, Lantern, Command Mode, Prompt Lab, Call Auto-Detect, or Dictionary without scrolling.",
        sample_action: None,
    },
    TourStep {
        id: "v1240-ai-engines",
        target_id: "settings.local_ai",
        page: Page::Settings,
        settings_section: Some(SettingsSection::VoiceAi),
        title: "Quick Mic & AI switchers + per-window pins",
        body: "Manage shared Built-in Local AI models here, or click Mic / AI chips on Home, Rewrite, and Meetings to switch in place or pin a separate model per window.",
        sample_action: None,
    },
    TourStep {
        id: "v1240-app-prefs",
        target_id: "settings.header",
        page: Page::Settings,
        settings_section: Some(SettingsSection::General),
        title: "Slim 3-tab App Preferences & jumper",
        body: "Settings is now 3 calm tabs with a unified 4-hotkey conflict map. Type in Find any setting to jump straight to any window's Options.",
        sample_action: None,
    },
];

const RELEASE_1_23_1_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1231-themes",
        target_id: "settings.theme_deck",
        page: Page::Settings,
        settings_section: Some(SettingsSection::Appearance),
        title: "Try the Prism Trip sketchbook",
        body: "Prism Trip now layers subtle mycelium, fractal, and consciousness margin sketches while remembering your previous Lantern style when you switch themes.",
        sample_action: None,
    },
    TourStep {
        id: "v1231-clean-keys",
        target_id: "settings.dictation_keys",
        page: Page::Settings,
        settings_section: Some(SettingsSection::General),
        title: "Sub-second Built-in Clean Dictation",
        body: "Dictate, Clean & Paste now runs warm Built-in Qwen3-4B cleanup in ~503 ms average (~362 ms Plain CPU) and resolves day-part and modified-quantity self-corrections.",
        sample_action: None,
    },
    TourStep {
        id: "v1231-updates",
        target_id: "settings.updates",
        page: Page::Settings,
        settings_section: Some(SettingsSection::System),
        title: "Updates keep your local model",
        body: "Check for updates here. Normal in-app updates download only the updated executables (~30 MB) and reuse your installed English speech model.",
        sample_action: None,
    },
];

const RELEASE_1_23_0_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1230-themes",
        target_id: "settings.theme_deck",
        page: Page::Settings,
        settings_section: Some(SettingsSection::Appearance),
        title: "Explore 10 signature themes",
        body: "Pick from 10 curated dark, light, and psychedelic Prism Trip finishes. Prism Trip pairs automatically with the new Kaleidoscope Liquid Light Lantern.",
        sample_action: None,
    },
    TourStep {
        id: "v1230-clean-keys",
        target_id: "settings.dictation_keys",
        page: Page::Settings,
        settings_section: Some(SettingsSection::General),
        title: "Faster Clean Dictation & Matrix polish",
        body: "Dictate, Clean & Paste now pre-cleans dictionary rules live while you speak, resolves “uh, actually…” self-corrections, and animates active edits on the Lantern and Home.",
        sample_action: None,
    },
    TourStep {
        id: "v1230-updates",
        target_id: "settings.updates",
        page: Page::Settings,
        settings_section: Some(SettingsSection::System),
        title: "Updates keep your local model",
        body: "Check for updates here. Normal in-app updates download only the updated executables (~30 MB) and reuse your installed English speech model.",
        sample_action: None,
    },
];

const RELEASE_1_22_1_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1221-updates",
        target_id: "settings.updates",
        page: Page::Settings,
        settings_section: Some(SettingsSection::System),
        title: "Updates keep your local model",
        body: "Check for updates here. Normal in-app updates download the updated executables (~30 MB) and reuse your installed English speech model.",
        sample_action: None,
    },
    TourStep {
        id: "v1221-history",
        target_id: "insights.history",
        page: Page::Insights,
        settings_section: None,
        title: "Reliable To Writing from History",
        body: "Choose To Writing on any past dictation to edit a copy in Writing with Undo kept separate and Windows Accessibility focus preserved.",
        sample_action: None,
    },
];

const RELEASE_1_22_0_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1220-updates",
        target_id: "settings.updates",
        page: Page::Settings,
        settings_section: Some(SettingsSection::System),
        title: "Updates keep your local model",
        body: "Check for updates here. Normal in-app updates download the updated executables and reuse your installed English speech model.",
        sample_action: None,
    },
    TourStep {
        id: "v1220-history",
        target_id: "insights.history",
        page: Page::Insights,
        settings_section: None,
        title: "Edit a copy from History",
        body: "Search past dictations or choose Edit a copy on an entry to work on it in Writing while keeping your earlier draft ready to return to.",
        sample_action: None,
    },
];

const RELEASE_1_21_0_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1210-shortcuts",
        title: "Finish or discard dictation",
        body: "Hold your shortcut and release to finish. For hands-free recording, tap to start and tap again to finish. Press Esc to discard while recording.",
        ..RELEASE_1_19_0_TOUR_STEPS[0]
    },
    TourStep {
        id: "v1210-note",
        title: "Dictate into the starting note",
        body: "Create or select a note, then choose Dictate here. Switching notes won’t redirect the recording. If the original note is gone, look in Kept on Home.",
        ..RELEASE_1_17_0_TOUR_STEPS[0]
    },
];

const RELEASE_1_20_2_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1202-controls",
        title: "Find both dictation shortcuts",
        body: "These are your shortcuts for plain dictation and cleanup. Select a shortcut to change it.",
        ..RELEASE_1_19_0_TOUR_STEPS[0]
    },
    TourStep {
        id: "v1202-library",
        target_id: "settings.update_library",
        page: Page::Settings,
        settings_section: Some(SettingsSection::System),
        title: "Open the Update library",
        body: "Choose Update library, then a version. Select Walk me through it when available, or browse the highlights.",
        sample_action: None,
    },
];

const RELEASE_1_20_1_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1201-floating-card",
        target_id: "settings.floating_card",
        page: Page::Dictate,
        settings_section: None,
        title: "Move the compact Lantern",
        body: "Turn on Floating card in Home Options > Lantern. While recording, drag the six dots to move the Lantern. Live words appear in supported text boxes.",
        sample_action: None,
    },
    TourStep {
        id: "v1201-classic-dodge",
        target_id: "settings.lantern_dodge",
        page: Page::Dictate,
        settings_section: None,
        title: "Choose how the Lantern moves",
        body: "Leave Classic dodge off for drag only. Turn it on to let the Lantern move aside and return. The gear on the Lantern has the same switch.",
        sample_action: None,
    },
];

const RELEASE_1_20_0_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1200-floating-card",
        target_id: "settings.floating_card",
        page: Page::Dictate,
        settings_section: None,
        title: "Show the Lantern while recording",
        body: "Turn on Floating card in Home Options > Lantern. Drag the six dots to move the Lantern. Turn on Classic dodge from its gear if you want it to move aside and return.",
        sample_action: None,
    },
    TourStep {
        id: "v1200-reply-delay",
        target_id: "settings.reply_delay",
        page: Page::Settings,
        settings_section: Some(SettingsSection::General),
        title: "Choose when the floating bar closes",
        body: "Pick 1–5 seconds. The countdown starts after speech ends, or as soon as a text-only reply arrives. The answer stays in Draftr until you dismiss it. The gear on a reply brings you back here.",
        sample_action: None,
    },
];

const RELEASE_1_19_1_TOUR_STEPS: &[TourStep] = &[TourStep {
    id: "v1191-lantern",
    target_id: "settings.floating_card",
    page: Page::Dictate,
    settings_section: None,
    title: "Try the red Lantern",
    body: "Turn on Floating card in Home Options > Lantern to see the red Lantern during dictation. Drag the six dots to move it or open the gear to change how it moves.",
    sample_action: None,
}];

const RELEASE_1_19_0_TOUR_STEPS: &[TourStep] = &[
    TourStep {
        id: "v1190-shortcuts",
        target_id: "settings.dictation_keys",
        page: Page::Settings,
        settings_section: Some(SettingsSection::General),
        title: "Choose your dictation shortcuts",
        body: "Dictate & Paste keeps your words as spoken. Dictate, Clean & Paste revises them when you finish. Choose a keyboard combination for either one.",
        sample_action: None,
    },
    TourStep {
        id: "v1190-live-typing",
        target_id: "settings.live_setup",
        page: Page::Settings,
        settings_section: Some(SettingsSection::System),
        title: "See words in your text box",
        body: "Choose Set up if needed. Press Windows + Space and select Draftr Live Dictation. Try either shortcut in a supported text box.",
        sample_action: None,
    },
];

pub fn release_tour_steps(version: &str) -> Option<&'static [TourStep]> {
    let clean = version.trim().trim_start_matches('v');
    match clean {
        "1.32.0" => Some(RELEASE_1_32_0_TOUR_STEPS),
        "1.31.2" => Some(RELEASE_1_31_2_TOUR_STEPS),
        "1.31.1" => Some(RELEASE_1_31_1_TOUR_STEPS),
        "1.31.0" => Some(RELEASE_1_31_0_TOUR_STEPS),
        "1.30.0" => Some(RELEASE_1_30_0_TOUR_STEPS),
        "1.29.1" => Some(RELEASE_1_29_1_TOUR_STEPS),
        "1.29.0" => Some(RELEASE_1_29_0_TOUR_STEPS),
        "1.28.0" => Some(RELEASE_1_28_0_TOUR_STEPS),
        "1.27.3" => Some(RELEASE_1_27_3_TOUR_STEPS),
        "1.27.2" => Some(RELEASE_1_27_2_TOUR_STEPS),
        "1.27.1" => Some(RELEASE_1_27_1_TOUR_STEPS),
        "1.27.0" => Some(RELEASE_1_27_0_TOUR_STEPS),
        "1.26.1" => Some(RELEASE_1_26_1_TOUR_STEPS),
        "1.26.0" => Some(RELEASE_1_26_0_TOUR_STEPS),
        "1.25.0" => Some(RELEASE_1_25_0_TOUR_STEPS),
        "1.24.1" => Some(RELEASE_1_24_1_TOUR_STEPS),
        "1.24.0" => Some(RELEASE_1_24_0_TOUR_STEPS),
        "1.23.1" => Some(RELEASE_1_23_1_TOUR_STEPS),
        "1.23.0" => Some(RELEASE_1_23_0_TOUR_STEPS),
        "1.22.1" => Some(RELEASE_1_22_1_TOUR_STEPS),
        "1.22.0" => Some(RELEASE_1_22_0_TOUR_STEPS),
        "1.21.0" => Some(RELEASE_1_21_0_TOUR_STEPS),
        "1.20.2" => Some(RELEASE_1_20_2_TOUR_STEPS),
        "1.20.1" => Some(RELEASE_1_20_1_TOUR_STEPS),
        "1.20.0" => Some(RELEASE_1_20_0_TOUR_STEPS),
        "1.19.1" => Some(RELEASE_1_19_1_TOUR_STEPS),
        "1.19.0" => Some(RELEASE_1_19_0_TOUR_STEPS),
        "1.18.0" => Some(RELEASE_1_18_0_TOUR_STEPS),
        "1.17.1" => Some(RELEASE_1_17_1_TOUR_STEPS),
        "1.17.0" => Some(RELEASE_1_17_0_TOUR_STEPS),
        "1.16.0" => Some(RELEASE_1_16_0_TOUR_STEPS),
        "1.15.0" => Some(RELEASE_1_15_0_TOUR_STEPS),
        "1.14.4" | "1.14.3" => Some(RELEASE_1_14_3_TOUR_STEPS),
        _ => None,
    }
}

fn canonical_release_version(version: &str) -> Option<&'static str> {
    release_tour_steps(version)?;
    Some(crate::release_notes::for_version(version)?.version)
}

/// Navigation instruction returned whenever a tour step starts or changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TourNavigation {
    pub page: Option<Page>,
    pub settings_section: Option<SettingsSection>,
    pub reveal_target: Option<&'static str>,
}

/// Single-target spotlight (triggered by `draftr://tour/spotlight/<id>`, Info Cards, or Checklist).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdHocSpotlight {
    pub target_id: String,
    pub title: String,
    pub body: String,
}

/// Presentation snapshot consumed by `ui::tour_overlay::render_tour_overlay`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveTourCard {
    pub target_id: String,
    pub badge_label: String,
    pub title: String,
    pub body: String,
    pub step_num: usize,
    pub total_steps: usize,
    pub is_ad_hoc: bool,
    pub sample_action: Option<TourSampleAction>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TourState {
    pub location: Option<(Page, Option<SettingsSection>)>,
    pub active: bool,
    pub step_index: usize,
    pub ad_hoc: Option<AdHocSpotlight>,
    pub completed_once: bool,
    pub release_version: Option<&'static str>,
    /// The new pages are on, so the words fit what they show.
    pub new_pages: bool,
}

/// What a stop says on the new pages, where things have other names.
fn new_words(target: &str) -> Option<(&'static str, &'static str)> {
    Some(match target {
        "dictate.puck" => ("This is me", "Click a text box in any app, hold your talk key, talk, and let go. Your words land at your cursor. Press me to try it right here."),
        "dictate.info_cards" => ("Tips from me", "Small tips show up here. Put away the ones you know. Quiet Mode, for a soft voice, and audio files are on this page too."),
        "writing.tabs" => ("Say it better", "Rewrite changes text you have. Prompt Lab shapes a prompt for an AI, and points at what is missing before you send it."),
        "meetings.record" => ("I take notes on calls", "No bot joins. I write down who said what on this PC, then sum it up."),
        "scratchpad.editor" => ("Everything you keep", "Your notes are here. Tasks are one tab away, with the ones from your calls and notes in the same list."),
        "nav.insights" | "insights.overview" => ("See how you talk", "Words spoken, time saved, and a picture of your style. Search finds everything you've said."),
        "transforms.grid" => ("Pick a recipe", "Paste or say a draft, then pick how to change it. Undo always brings yours back."),
        "dictionary.add" => ("Teach me your words", "Add names I get wrong. Snippets turn a short phrase into longer text."),
        "settings.integrations" => ("Let your AI agent help", "Claude, Cursor or Antigravity can look things up in your notes and calls. They can't change anything unless you allow it."),
        "settings.local_ai" => ("Pick what tidies your words", "The AI I can install runs on this PC. It lets go of graphics memory when it's idle."),
        "settings.writing_preferences" => ("Sound like you", "Pick where you are writing, then how it should sound. You see the change before you use it."),
        "sidebar.checklist" => ("Getting started", "Five short steps. Do them in any order, and skip the ones you don't need."),
        _ => return None,
    })
}

impl TourState {
    fn current_steps(&self) -> &'static [TourStep] {
        self.release_version
            .and_then(release_tour_steps)
            .unwrap_or(BUILT_IN_TOUR_STEPS)
    }

    pub fn start_guided(&mut self) -> TourNavigation {
        self.active = true;
        self.step_index = 0;
        self.ad_hoc = None;
        self.release_version = None;
        let step = BUILT_IN_TOUR_STEPS[0];
        TourNavigation {
            page: Some(step.page),
            settings_section: step.settings_section,
            reveal_target: Some(step.target_id),
        }
    }

    pub fn start_release_tour(&mut self, version: &str) -> Option<TourNavigation> {
        let canon = canonical_release_version(version)?;
        let steps = release_tour_steps(canon)?;
        let step = steps.first()?;
        self.active = true;
        self.step_index = 0;
        self.ad_hoc = None;
        self.release_version = Some(canon);
        Some(TourNavigation {
            page: Some(step.page),
            settings_section: step.settings_section,
            reveal_target: Some(step.target_id),
        })
    }

    pub fn spotlight_step(&mut self, step: &TourStep, release: Option<&'static str>) -> TourNavigation {
        self.active = true;
        self.release_version = release;
        self.ad_hoc = Some(AdHocSpotlight {
            target_id: step.target_id.to_owned(),
            title: step.title.to_owned(),
            body: step.body.to_owned(),
        });
        TourNavigation {
            page: Some(step.page),
            settings_section: step.settings_section,
            reveal_target: Some(step.target_id),
        }
    }

    /// Start a single-target spotlight for a known or custom `target_id`.
    pub fn spotlight_target(&mut self, target_id: &str) -> TourNavigation {
        let trimmed = target_id.trim();
        let lower = trimmed.to_ascii_lowercase();
        let built_in_target = match lower.as_str() {
            "nav.transforms" => "transforms.grid",
            "nav.dictionary" => "dictionary.add",
            "nav.lab" | "nav.writing" => "writing.tabs",
            "nav.scratchpad" => "scratchpad.editor",
            _ => trimmed,
        };
        // Check built-in steps first for exact match.
        if let Some(step) = BUILT_IN_TOUR_STEPS
            .iter()
            .find(|s| s.target_id.eq_ignore_ascii_case(built_in_target) || s.id.eq_ignore_ascii_case(built_in_target))
        {
            return self.spotlight_step(step, None);
        }

        // Known secondary spotlight targets across the app.
        let audio_drop_body;
        let (canonical_target, page, section, title, body): (
            Option<&'static str>,
            Option<Page>,
            Option<SettingsSection>,
            &str,
            &str,
        ) = match lower.as_str() {
            "lab.editor" => (
                Some("lab.editor"),
                Some(Page::Lab),
                None,
                "Prompt Lab draft",
                "Dictate or type your draft here, then annotate, check, or refine it.",
            ),
            "lab.project" => (
                Some("lab.project"),
                Some(Page::Lab),
                None,
                "Project context",
                "Attach a local folder so Prompt Lab can ground edits in your real files.",
            ),
            "home.options" => (
                Some("home.options"),
                Some(Page::Dictate),
                None,
                "Per-window Options",
                "Click Options (or press Ctrl+,) in any window to adjust that window's settings in a compact zero-scroll inspector.",
            ),
            "dictate.sandbox" => (
                Some("dictate.sandbox"),
                Some(Page::Dictate),
                None,
                "Voice Test Sandbox",
                "Practice dictating right inside Draftr before pasting into another app.",
            ),
            "insights.overview" | "nav.insights" => (
                Some("insights.overview"),
                Some(Page::Insights),
                None,
                "Insights & Overview",
                "Explore dictated words, typing time saved, streaks, activity heatmap, and searchable History.",
            ),
            "insights.voice" => (
                Some("insights.voice"),
                Some(Page::Insights),
                None,
                "Voice Profile",
                "Explore your speaking archetype, catchphrases, top words, and personal milestones.",
            ),
            "dictate.quiet" | "quiet" => (
                Some("dictate.quiet"),
                Some(Page::Dictate),
                None,
                "Quiet / Whisper Mode",
                "Boost microphone sensitivity for soft late-night dictation without waking the room.",
            ),
            "dictate.audio_drop" | "audio_drop" => {
                audio_drop_body = format!(
                    "Drop any {} recording here to transcribe locally.",
                    crate::file_import::supported_extensions_display()
                );
                (
                    Some("dictate.audio_drop"),
                    Some(Page::Dictate),
                    None,
                    "Audio File Drop Zone",
                    audio_drop_body.as_str(),
                )
            }
            "settings.local_ai" | "local_ai" => (
                Some("settings.local_ai"),
                Some(Page::Settings),
                Some(SettingsSection::VoiceAi),
                "Built-in Local AI",
                "Install the local Vulkan/CPU model runtime for instant polish, transforms, and meeting Q&A. Auto-unloads to 0 MB VRAM when idle.",
            ),
            "settings.mcp" | "mcp" => (
                Some("settings.integrations"),
                Some(Page::Settings),
                Some(SettingsSection::Integrations),
                "MCP & CLI Integrations",
                "Copy a ready-to-paste MCP server config for Claude Desktop, Cursor, Antigravity, or VS Code.",
            ),
            "nav.tasks" | "tasks" => (
                Some("tasks.list"),
                Some(Page::Tasks),
                None,
                "My Tasks",
                "Every meeting action item, Scratchpad checklist, and standalone todo synced in one place.",
            ),
            "settings.writing_preferences" | "nav.style" | "style.cards" | "style" => (
                Some("settings.writing_preferences"),
                Some(Page::Settings),
                Some(SettingsSection::VoiceAi),
                "Writing preferences",
                "In Settings → Voice & AI, pick a context, choose a tone level, see live preview changes or explore five AI rewrites, and adjust Fine-tune switches, app exceptions, and writing samples.",
            ),
            "sidebar.checklist" | "checklist" => (
                Some("sidebar.checklist"),
                None,
                None,
                "Setup Checklist",
                "Complete these five quick steps to calibrate your mic and unlock Draftr's local superpowers.",
            ),
            _ => (
                None,
                None,
                None,
                "Feature Spotlight",
                "Use the highlighted control or click Done to dismiss this spotlight.",
            ),
        };

        self.active = true;
        self.release_version = None;
        self.ad_hoc = Some(AdHocSpotlight {
            target_id: canonical_target.unwrap_or(trimmed).to_owned(),
            title: title.to_owned(),
            body: body.to_owned(),
        });
        TourNavigation {
            page,
            settings_section: section,
            reveal_target: canonical_target,
        }
    }

    /// Advance to the next step; returns `None` when the tour finishes.
    pub fn next(&mut self) -> Option<TourNavigation> {
        if !self.active {
            return None;
        }
        if self.ad_hoc.is_some() {
            self.finish();
            return None;
        }
        let steps = self.current_steps();
        if self.step_index + 1 >= steps.len() {
            self.finish();
            return None;
        }
        self.step_index += 1;
        let step = steps[self.step_index];
        Some(TourNavigation {
            page: Some(step.page),
            settings_section: step.settings_section,
            reveal_target: Some(step.target_id),
        })
    }

    /// Move to the previous step in the guided tour.
    pub fn prev(&mut self) -> Option<TourNavigation> {
        if !self.active || self.ad_hoc.is_some() || self.step_index == 0 {
            return None;
        }
        let steps = self.current_steps();
        self.step_index -= 1;
        let step = steps[self.step_index];
        Some(TourNavigation {
            page: Some(step.page),
            settings_section: step.settings_section,
            reveal_target: Some(step.target_id),
        })
    }

    pub fn skip(&mut self) {
        self.active = false;
        self.location = None;
        self.ad_hoc = None;
        self.release_version = None;
    }

    pub fn finish(&mut self) {
        let was_release = self.release_version.is_some();
        self.active = false;
        self.location = None;
        self.ad_hoc = None;
        self.release_version = None;
        if !was_release {
            self.completed_once = true;
        }
    }

    pub fn active_card(&self) -> Option<ActiveTourCard> {
        let mut card = self.card()?;
        if self.new_pages {
            if self.release_version.is_some() {
                card.body = card.body.replace("choose Refine", "choose Improve");
            } else if let Some((title, body)) = new_words(&card.target_id) {
                (card.title, card.body) = (title.to_owned(), body.to_owned());
            }
        }
        Some(card)
    }

    fn card(&self) -> Option<ActiveTourCard> {
        if !self.active {
            return None;
        }
        if let Some(ref ad_hoc) = self.ad_hoc {
            return Some(ActiveTourCard {
                target_id: ad_hoc.target_id.clone(),
                badge_label: "Spotlight".to_owned(),
                title: ad_hoc.title.clone(),
                body: ad_hoc.body.clone(),
                step_num: 1,
                total_steps: 1,
                is_ad_hoc: true,
                sample_action: None,
            });
        }
        let steps = self.current_steps();
        let step = steps.get(self.step_index)?;
        let step_num = self.step_index + 1;
        let total_steps = steps.len();
        let badge_label = if self.release_version.is_some() {
            format!("What's new · {step_num} of {total_steps}")
        } else {
            format!("Step {step_num} of {total_steps}")
        };
        Some(ActiveTourCard {
            target_id: step.target_id.to_owned(),
            badge_label,
            title: step.title.to_owned(),
            body: step.body.to_owned(),
            step_num,
            total_steps,
            is_ad_hoc: false,
            sample_action: step.sample_action,
        })
    }
}

// ---------------------------------------------------------------------------
// 3. Setup Checklist (5 ordered milestones)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MilestoneStatus {
    Pending,
    Done,
    Skipped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChecklistMilestone {
    pub id: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub page: Page,
    pub settings_section: Option<SettingsSection>,
    pub spotlight_target: Option<&'static str>,
}

pub const CHECKLIST_MILESTONES: &[ChecklistMilestone] = &[
    ChecklistMilestone {
        id: "mic_quiz",
        title: "Test your mic (Mic Quiz)",
        subtitle: "Calibrate room noise floor & Quiet Mode in 30 seconds",
        page: Page::Dictate,
        settings_section: None,
        spotlight_target: None,
    },
    ChecklistMilestone {
        id: "first_dictation",
        title: "Try your first dictation",
        subtitle: "Hold your hotkey or test the mic on Home",
        page: Page::Dictate,
        settings_section: None,
        spotlight_target: Some("dictate.puck"),
    },
    ChecklistMilestone {
        id: "local_ai",
        title: "Set up Built-in AI (optional)",
        subtitle: "Enable 0-VRAM-idle local polish, transforms & meeting Q&A",
        page: Page::Settings,
        settings_section: Some(SettingsSection::VoiceAi),
        spotlight_target: Some("settings.local_ai"),
    },
    ChecklistMilestone {
        id: "dict_or_snippet",
        title: "Add a Dictionary word or Snippet",
        subtitle: "Teach Draftr custom spellings or voice shortcuts",
        page: Page::Dictionary,
        settings_section: None,
        spotlight_target: Some("dictionary.add"),
    },
    ChecklistMilestone {
        id: "meeting_or_lab",
        title: "Try a Meeting or Prompt Lab",
        subtitle: "Record bot-free meeting notes or refine a draft in Lab",
        page: Page::Meetings,
        settings_section: None,
        spotlight_target: Some("meetings.record"),
    },
];

pub fn is_known_milestone_id(id: &str) -> bool {
    CHECKLIST_MILESTONES.iter().any(|m| m.id == id)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupChecklist {
    pub completed: HashSet<String>,
    pub skipped: HashSet<String>,
    pub dismissed: bool,
}

impl SetupChecklist {
    pub fn from_settings(settings: &Settings) -> Self {
        let mut completed = HashSet::new();
        for id in &settings.checklist_completed {
            if is_known_milestone_id(id) {
                completed.insert(id.clone());
            }
        }
        let mut skipped = HashSet::new();
        for id in &settings.checklist_skipped {
            if is_known_milestone_id(id) && !completed.contains(id) {
                skipped.insert(id.clone());
            }
        }
        Self {
            completed,
            skipped,
            dismissed: settings.checklist_dismissed,
        }
    }

    pub fn sync_to_settings(&self, settings: &mut Settings) {
        let mut comp: Vec<String> = CHECKLIST_MILESTONES
            .iter()
            .filter(|m| self.completed.contains(m.id))
            .map(|m| m.id.to_owned())
            .collect();
        comp.dedup();
        let mut skip: Vec<String> = CHECKLIST_MILESTONES
            .iter()
            .filter(|m| self.skipped.contains(m.id) && !self.completed.contains(m.id))
            .map(|m| m.id.to_owned())
            .collect();
        skip.dedup();
        settings.checklist_completed = comp;
        settings.checklist_skipped = skip;
        settings.checklist_dismissed = self.dismissed;
    }

    pub fn status(&self, id: &str) -> MilestoneStatus {
        if self.completed.contains(id) {
            MilestoneStatus::Done
        } else if self.skipped.contains(id) {
            MilestoneStatus::Skipped
        } else {
            MilestoneStatus::Pending
        }
    }

    pub fn mark_done(&mut self, id: &str) -> bool {
        if !is_known_milestone_id(id) {
            return false;
        }
        self.skipped.remove(id);
        self.completed.insert(id.to_owned())
    }

    pub fn mark_skipped(&mut self, id: &str) -> bool {
        if !is_known_milestone_id(id) {
            return false;
        }
        self.completed.remove(id);
        self.skipped.insert(id.to_owned())
    }

    pub fn undo(&mut self, id: &str) -> bool {
        let a = self.completed.remove(id);
        let b = self.skipped.remove(id);
        a || b
    }

    pub fn dismiss(&mut self) {
        self.dismissed = true;
    }

    pub fn restore(&mut self) {
        self.dismissed = false;
    }

    pub fn completed_count(&self) -> usize {
        CHECKLIST_MILESTONES
            .iter()
            .filter(|m| self.completed.contains(m.id))
            .count()
    }

    pub fn skipped_count(&self) -> usize {
        CHECKLIST_MILESTONES
            .iter()
            .filter(|m| self.skipped.contains(m.id) && !self.completed.contains(m.id))
            .count()
    }

    pub fn resolved_count(&self) -> usize {
        self.completed_count() + self.skipped_count()
    }

    pub fn total_count(&self) -> usize {
        CHECKLIST_MILESTONES.len()
    }

    pub fn progress_fraction(&self) -> f32 {
        let total = self.total_count().max(1) as f32;
        (self.resolved_count() as f32 / total).clamp(0.0, 1.0)
    }

    /// True once all 5 milestones are resolved (done or skipped) and at least one is completed.
    pub fn is_celebration(&self) -> bool {
        !self.dismissed
            && self.resolved_count() == self.total_count()
            && self.completed_count() > 0
    }

    pub fn next_pending(&self) -> Option<&'static ChecklistMilestone> {
        CHECKLIST_MILESTONES
            .iter()
            .find(|m| self.status(m.id) == MilestoneStatus::Pending)
    }
}

// ---------------------------------------------------------------------------
// 4. 3-step Interactive Mic / Quiet-Room Calibration Quiz
// ---------------------------------------------------------------------------

pub const NOISE_FLOOR_DURATION_SECS: f32 = 2.0;
pub const WHISPER_TEST_MAX_SECS: f32 = 25.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MicQuizStep {
    #[default]
    NoiseFloor,
    WhisperTest,
    Recommendations,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MicQuizState {
    pub open: bool,
    pub step: MicQuizStep,
    pub selected_mic: String,
    pub sampling: bool,
    pub elapsed_secs: f32,
    pub noise_samples: Vec<f32>,
    pub speech_samples: Vec<f32>,
    pub noise_floor_rms: f32,
    pub speech_peak_rms: f32,
    pub recommended_quiet_mode: bool,
    pub recommendation_summary: String,
    pub error: Option<String>,
    pub applied: bool,
}

impl MicQuizState {
    pub fn open_with_mic(&mut self, mic: String) {
        self.open = true;
        self.step = MicQuizStep::NoiseFloor;
        self.selected_mic = mic;
        self.sampling = false;
        self.elapsed_secs = 0.0;
        self.noise_samples.clear();
        self.speech_samples.clear();
        self.noise_floor_rms = 0.0;
        self.speech_peak_rms = 0.0;
        self.recommended_quiet_mode = false;
        self.recommendation_summary.clear();
        self.error = None;
        self.applied = false;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.sampling = false;
        self.error = None;
    }

    pub fn begin_noise_floor(&mut self) {
        self.step = MicQuizStep::NoiseFloor;
        self.sampling = true;
        self.elapsed_secs = 0.0;
        self.noise_samples.clear();
        self.noise_floor_rms = 0.0;
        self.error = None;
    }

    pub fn begin_whisper_test(&mut self) {
        self.step = MicQuizStep::WhisperTest;
        self.sampling = true;
        self.elapsed_secs = 0.0;
        self.speech_samples.clear();
        self.speech_peak_rms = 0.0;
        self.error = None;
    }

    /// Feed a live RMS level sample (`0.0..=1.0`) with frame delta `dt_secs`.
    /// Automatically completes Step 1 (Noise Floor) once `NOISE_FLOOR_DURATION_SECS` elapses.
    pub fn push_rms_sample(&mut self, rms: f32, dt_secs: f32) {
        if !self.open || !self.sampling {
            return;
        }
        let clean = rms.clamp(0.0, 1.0);
        self.elapsed_secs += dt_secs.max(0.0);
        match self.step {
            MicQuizStep::NoiseFloor => {
                self.noise_samples.push(clean);
                if self.elapsed_secs >= NOISE_FLOOR_DURATION_SECS {
                    self.finish_noise_floor();
                }
            }
            MicQuizStep::WhisperTest => {
                self.speech_samples.push(clean);
                if clean > self.speech_peak_rms {
                    self.speech_peak_rms = clean;
                }
                if self.elapsed_secs >= WHISPER_TEST_MAX_SECS {
                    self.finish_whisper_test();
                }
            }
            MicQuizStep::Recommendations => {
                self.sampling = false;
            }
        }
    }

    pub fn finish_noise_floor(&mut self) {
        self.sampling = false;
        if self.noise_samples.is_empty() {
            self.noise_floor_rms = 0.002;
        } else {
            let sum: f32 = self.noise_samples.iter().copied().sum();
            self.noise_floor_rms = (sum / self.noise_samples.len() as f32).clamp(0.0001, 1.0);
        }
        self.step = MicQuizStep::WhisperTest;
        self.elapsed_secs = 0.0;
    }

    pub fn finish_whisper_test(&mut self) {
        self.sampling = false;
        if self.speech_peak_rms <= 0.0 && !self.speech_samples.is_empty() {
            self.speech_peak_rms = self
                .speech_samples
                .iter()
                .copied()
                .fold(0.0_f32, f32::max);
        }
        self.compute_recommendations();
        self.step = MicQuizStep::Recommendations;
    }

    pub fn noise_floor_db(&self) -> f32 {
        rms_to_dbfs(self.noise_floor_rms.max(0.0001))
    }

    pub fn speech_peak_db(&self) -> f32 {
        rms_to_dbfs(self.speech_peak_rms.max(0.0001))
    }

    pub fn snr_db(&self) -> f32 {
        (self.speech_peak_db() - self.noise_floor_db()).max(0.0)
    }

    pub fn compute_recommendations(&mut self) {
        let floor = self.noise_floor_rms.max(0.0001);
        let peak = self.speech_peak_rms;
        let snr = self.snr_db();

        if peak < 0.005 {
            self.recommended_quiet_mode = true;
            self.recommendation_summary =
                "Very soft signal detected — Quiet Mode ON is recommended, and check your microphone input level in Windows Sound settings."
                    .into();
        } else if peak < 0.032 && floor < 0.012 {
            self.recommended_quiet_mode = true;
            self.recommendation_summary = format!(
                "Quiet room ({:.0} dBFS floor) with soft speech ({:.0} dB SNR) — Quiet Mode ON will give crisp whisper transcription.",
                self.noise_floor_db(),
                snr
            );
        } else if floor >= 0.025 && snr < 12.0 {
            self.recommended_quiet_mode = false;
            self.recommendation_summary = format!(
                "Elevated background noise ({:.0} dBFS) — keep Quiet Mode OFF and position the microphone closer for cleaner separation.",
                self.noise_floor_db()
            );
        } else {
            self.recommended_quiet_mode = false;
            self.recommendation_summary = format!(
                "Clean voice signal ({:.0} dB SNR, {:.0} dBFS noise floor) — standard dictation mode is ready to go.",
                snr,
                self.noise_floor_db()
            );
        }
    }
}

fn rms_to_dbfs(rms: f32) -> f32 {
    20.0 * rms.clamp(1e-5, 1.0).log10()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_minute_single_shortcut_tip_does_not_promise_another_step() {
        let mut tour = TourState::default();
        let step = &release_tour_steps("1.20.2").unwrap()[0];
        tour.spotlight_step(step, Some("1.20.2"));
        let card = tour.active_card().unwrap();
        assert!(!card.body.contains("Next"));
        assert!(tour.next().is_none());
        assert!(tour.start_release_tour("1.20.2").is_some());
        assert_eq!(tour.next().unwrap().reveal_target, Some("settings.update_library"));
        assert!(HOME_MIC_GUIDE.contains("text box"));
        assert!(HOME_MIC_GUIDE.contains("Discard"));
    }

    #[test]
    fn home_mic_explains_practice_and_history_in_tour_and_help() {
        let tip = BUILT_IN_TOUR_STEPS.iter().find(|step| step.target_id == "dictate.puck").unwrap();
        assert!(tip.body.contains("voice test") && tip.body.contains("History"));
        assert_eq!(tip.body, crate::ui::help::FEATURE_JUMP_DIRECTORY[0].body);
    }

    #[test]
    fn tour_registry_tracks_and_clears_per_frame_while_preserving_reveal() {
        let reg = TourRegistry::new();
        reg.request_reveal("dictate.puck");
        assert_eq!(reg.requested_reveal(), Some("dictate.puck"));

        let rect = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(80.0, 40.0));
        reg.register("dictate.puck", rect);
        assert_eq!(reg.rect_of("dictate.puck"), Some(rect));
        assert_eq!(reg.len(), 1);

        reg.begin_frame();
        assert!(reg.is_empty());
        assert_eq!(reg.requested_reveal(), Some("dictate.puck"));
    }

    #[test]
    fn tour_registry_tracks_just_revealed_for_reduced_motion_repaint() {
        let reg = TourRegistry::new();
        assert!(!reg.take_just_revealed());

        reg.request_reveal("dictate.puck");
        assert!(!reg.take_just_revealed());

        let ctx = egui::Context::default();
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(300.0, 200.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let other = ui.button("Other");
                    reg.track("other.target", &other);
                });
            },
        );
        assert!(
            !reg.take_just_revealed(),
            "unrelated widget must not trigger just_revealed"
        );
        assert_eq!(reg.requested_reveal(), Some("dictate.puck"));

        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(300.0, 200.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let puck = ui.button("Puck");
                    reg.track("dictate.puck", &puck);
                });
            },
        );
        assert!(reg.requested_reveal().is_none());
        assert!(
            reg.take_just_revealed(),
            "matching track() must set just_revealed = true"
        );
        assert!(
            !reg.take_just_revealed(),
            "take_just_revealed() must clear flag after returning true"
        );

        reg.request_reveal("dictate.puck");
        reg.clear_reveal();
        assert!(!reg.take_just_revealed());
    }

    #[test]
    fn guided_tour_navigates_all_9_steps_forward_backward_and_completes() {
        assert_eq!(BUILT_IN_TOUR_STEPS.len(), 9);
        let mut tour = TourState::default();
        let nav0 = tour.start_guided();
        assert!(tour.active);
        assert_eq!(nav0.page, Some(Page::Dictate));
        assert_eq!(nav0.reveal_target, Some("dictate.puck"));
        assert_eq!(tour.active_card().unwrap().step_num, 1);
        assert_eq!(tour.active_card().unwrap().total_steps, 9);

        // Prev at step 0 is a no-op.
        assert!(tour.prev().is_none());

        // Advance through remaining 8 steps.
        let mut visited_pages = vec![nav0.page.unwrap()];
        for expected_step in 2..=9 {
            let nav = tour.next().expect("expected next tour step");
            visited_pages.push(nav.page.unwrap());
            let card = tour.active_card().unwrap();
            assert_eq!(card.step_num, expected_step);
            assert_eq!(card.total_steps, 9);
        }
        assert_eq!(visited_pages.last(), Some(&Page::Settings));

        // Step back once from 9 -> 8.
        let back = tour.prev().expect("expected step 8");
        assert_eq!(back.page, Some(Page::Dictionary));
        assert_eq!(tour.active_card().unwrap().step_num, 8);

        // Advance 8 -> 9 -> finish.
        assert!(tour.next().is_some());
        assert!(tour.next().is_none());
        assert!(!tour.active);
        assert!(tour.completed_once);
    }

    #[test]
    fn ad_hoc_spotlight_maps_known_targets_and_dismisses_on_next() {
        let mut tour = TourState::default();
        let nav = tour.spotlight_target("settings.local_ai");
        assert!(tour.active);
        assert_eq!(nav.page, Some(Page::Settings));
        assert_eq!(nav.settings_section, Some(SettingsSection::VoiceAi));
        assert_eq!(nav.reveal_target, Some("settings.local_ai"));
        let card = tour.active_card().unwrap();
        assert!(card.is_ad_hoc);
        assert_eq!(card.target_id, "settings.local_ai");

        assert!(tour.next().is_none());
        assert!(!tour.active);
    }

    #[test]
    fn setup_checklist_supports_done_skip_undo_dismiss_celebration_and_settings_sync() {
        let mut settings = Settings::default();
        let mut cl = SetupChecklist::from_settings(&settings);
        assert_eq!(cl.total_count(), 5);
        assert_eq!(cl.completed_count(), 0);
        assert_eq!(cl.progress_fraction(), 0.0);
        assert!(!cl.is_celebration());
        assert_eq!(cl.next_pending().map(|m| m.id), Some("mic_quiz"));

        assert!(cl.mark_done("mic_quiz"));
        assert!(cl.mark_skipped("local_ai"));
        assert_eq!(cl.status("mic_quiz"), MilestoneStatus::Done);
        assert_eq!(cl.status("local_ai"), MilestoneStatus::Skipped);
        assert_eq!(cl.completed_count(), 1);
        assert_eq!(cl.skipped_count(), 1);
        assert_eq!(cl.resolved_count(), 2);
        assert!((cl.progress_fraction() - 0.4).abs() < 1e-4);

        // Undo clears skipped/done cleanly.
        assert!(cl.undo("local_ai"));
        assert_eq!(cl.status("local_ai"), MilestoneStatus::Pending);

        // Complete all remaining -> celebration triggers.
        for m in CHECKLIST_MILESTONES {
            cl.mark_done(m.id);
        }
        assert!(cl.is_celebration());
        assert_eq!(cl.progress_fraction(), 1.0);
        assert!(cl.next_pending().is_none());

        cl.sync_to_settings(&mut settings);
        assert_eq!(settings.checklist_completed.len(), 5);
        assert!(settings.checklist_skipped.is_empty());

        cl.dismiss();
        assert!(!cl.is_celebration());
        cl.sync_to_settings(&mut settings);
        assert!(settings.checklist_dismissed);

        let reloaded = SetupChecklist::from_settings(&settings);
        assert_eq!(reloaded, cl);
    }

    #[test]
    fn mic_quiz_calibrates_noise_floor_whisper_and_standard_profiles() {
        let mut quiz = MicQuizState::default();
        quiz.open_with_mic("USB Studio Mic".into());
        quiz.begin_noise_floor();
        for _ in 0..20 {
            quiz.push_rms_sample(0.002, 0.1);
        }
        assert_eq!(quiz.step, MicQuizStep::WhisperTest);
        assert!(!quiz.sampling);
        assert!((quiz.noise_floor_rms - 0.002).abs() < 0.0005);

        // Soft whisper speech in a quiet room -> recommends Quiet Mode ON.
        quiz.begin_whisper_test();
        quiz.push_rms_sample(0.015, 0.1);
        quiz.push_rms_sample(0.022, 0.1);
        quiz.finish_whisper_test();
        assert_eq!(quiz.step, MicQuizStep::Recommendations);
        assert!(quiz.recommended_quiet_mode);
        assert!(quiz.snr_db() > 15.0);

        // Strong normal speech -> recommends Quiet Mode OFF.
        quiz.open_with_mic("USB Studio Mic".into());
        quiz.noise_floor_rms = 0.003;
        quiz.begin_whisper_test();
        quiz.push_rms_sample(0.12, 0.1);
        quiz.finish_whisper_test();
        assert!(!quiz.recommended_quiet_mode);
        assert!(quiz.recommendation_summary.contains("Clean voice signal"));
    }

    #[test]
    fn release_walkthrough_steps_navigate_offer_sample_and_preserve_onboarding_flag() {
        let ver = crate::release_notes::current().version;
        assert_eq!(
            release_tour_steps(ver).is_some(),
            crate::release_notes::has_release_walkthrough(ver)
        );
        let steps = release_tour_steps("1.14.3").expect("v1.14.3 release tour steps");
        assert_eq!(steps.len(), 4);

        let mut tour = TourState::default();
        let nav = tour
            .start_release_tour("v1.14.3")
            .expect("v1.14.3 walkthrough must start");
        assert!(tour.active);
        assert_eq!(nav.page, Some(Page::Lab));
        assert_eq!(nav.reveal_target, Some("lab.models"));

        let c1 = tour.active_card().unwrap();
        assert_eq!(c1.badge_label, "What's new · 1 of 4");
        assert_eq!(c1.target_id, "lab.models");
        assert_eq!(c1.sample_action, None);

        let nav2 = tour.next().unwrap();
        assert_eq!(nav2.reveal_target, Some("lab.draft"));
        let c2 = tour.active_card().unwrap();
        assert_eq!(c2.badge_label, "What's new · 2 of 4");
        assert_eq!(c2.sample_action, Some(TourSampleAction::LoadLabSamplePrompt));

        let nav3 = tour.next().unwrap();
        assert_eq!(nav3.reveal_target, Some("lab.engineer"));
        assert_eq!(
            tour.active_card().unwrap().sample_action,
            Some(TourSampleAction::LoadLabSamplePrompt)
        );

        let back2 = tour.prev().unwrap();
        assert_eq!(back2.reveal_target, Some("lab.draft"));
        tour.next().unwrap();
        let nav4 = tour.next().unwrap();
        assert_eq!(nav4.reveal_target, Some("lab.more"));
        assert!(tour.next().is_none());
        assert!(!tour.active);
        assert!(
            !tour.completed_once,
            "completing a What's New walkthrough must not mark onboarding completed_once"
        );
    }

    #[test]
    fn v1150_settings_walkthrough_navigates_settings_targets_without_marking_onboarding() {
        let steps = release_tour_steps("1.15.0").expect("v1.15.0 release tour steps");
        assert_eq!(steps.len(), 3);

        let mut tour = TourState::default();
        let nav1 = tour
            .start_release_tour("v1.15.0")
            .expect("v1.15.0 walkthrough must start");
        assert_eq!(nav1.page, Some(Page::Settings));
        assert_eq!(nav1.settings_section, Some(SettingsSection::General));
        assert_eq!(nav1.reveal_target, Some("settings.header"));

        let nav2 = tour.next().expect("step 2");
        assert_eq!(nav2.page, Some(Page::Settings));
        assert_eq!(nav2.settings_section, Some(SettingsSection::VoiceAi));
        assert_eq!(nav2.reveal_target, Some("settings.local_ai"));

        let nav3 = tour.next().expect("step 3");
        assert_eq!(nav3.page, Some(Page::Settings));
        assert_eq!(nav3.settings_section, Some(SettingsSection::Appearance));
        assert_eq!(nav3.reveal_target, Some("settings.theme_deck"));

        assert!(tour.next().is_none());
        assert!(!tour.active);
        assert!(!tour.completed_once);
    }

    #[test]
    fn v1160_meetings_walkthrough_navigates_meetings_targets_without_marking_onboarding() {
        let steps = release_tour_steps("1.16.0").expect("v1.16.0 release tour steps");
        assert_eq!(steps.len(), 4);

        let mut tour = TourState::default();
        let nav1 = tour
            .start_release_tour("v1.16.0")
            .expect("v1.16.0 walkthrough must start");
        assert_eq!(nav1.page, Some(Page::Meetings));
        assert_eq!(nav1.reveal_target, Some("meetings.record"));

        let nav2 = tour.next().expect("step 2");
        assert_eq!(nav2.page, Some(Page::Meetings));
        assert_eq!(nav2.reveal_target, Some("meetings.list"));

        let nav3 = tour.next().expect("step 3");
        assert_eq!(nav3.page, Some(Page::Meetings));
        assert_eq!(nav3.reveal_target, Some("meetings.reader"));
        let nav4 = tour.next().expect("call detection");
        assert_eq!(nav4.page, Some(Page::Meetings));
        assert_eq!(nav4.settings_section, None);
        assert_eq!(nav4.reveal_target, Some("settings.calls"));

        assert!(tour.next().is_none());
        assert!(!tour.active);
        assert!(!tour.completed_once);
    }

    #[test]
    fn v1170_workspace_walkthrough_navigates_scratchpad_tasks_and_insights_without_marking_onboarding() {
        let steps = release_tour_steps("1.17.0").expect("v1.17.0 release tour steps");
        assert_eq!(steps.len(), 3);

        let mut tour = TourState::default();
        let nav1 = tour
            .start_release_tour("v1.17.0")
            .expect("v1.17.0 walkthrough must start");
        assert_eq!(nav1.page, Some(Page::Scratchpad));
        assert_eq!(nav1.reveal_target, Some("scratchpad.dictate"));

        let nav2 = tour.next().expect("step 2");
        assert_eq!(nav2.page, Some(Page::Tasks));
        assert_eq!(nav2.reveal_target, Some("tasks.add"));

        let nav3 = tour.next().expect("step 3");
        assert_eq!(nav3.page, Some(Page::Insights));
        assert_eq!(nav3.reveal_target, Some("insights.history"));

        assert!(tour.next().is_none());
        assert!(!tour.active);
        assert!(!tour.completed_once);
    }

    #[test]
    fn v1171_patch_release_inherits_workspace_walkthrough() {
        let steps = release_tour_steps("1.17.1").expect("v1.17.1 release tour steps");
        assert_eq!(steps.len(), 4);

        let mut tour = TourState::default();
        let nav1 = tour
            .start_release_tour("v1.17.1")
            .expect("v1.17.1 walkthrough must start");
        assert_eq!(nav1.page, Some(Page::Scratchpad));
        assert_eq!(nav1.reveal_target, Some("scratchpad.dictate"));

        let nav2 = tour.next().expect("step 2");
        assert_eq!(nav2.page, Some(Page::Tasks));
        assert_eq!(nav2.reveal_target, Some("tasks.add"));

        let nav3 = tour.next().expect("step 3");
        assert_eq!(nav3.page, Some(Page::Insights));
        assert_eq!(nav3.reveal_target, Some("insights.history"));
        let nav4 = tour.next().expect("theme deck");
        assert_eq!(nav4.settings_section, Some(SettingsSection::Appearance));
        assert_eq!(nav4.reveal_target, Some("settings.theme_deck"));

        assert!(tour.next().is_none());
        assert!(!tour.active);
        assert!(!tour.completed_once);
    }

    #[test]
    fn v1180_release_walkthrough_navigates_themes_updates_and_mcp() {
        let steps = release_tour_steps("1.18.0").expect("v1.18.0 release tour steps");
        assert_eq!(steps.len(), 3);

        let mut tour = TourState::default();
        let nav1 = tour
            .start_release_tour("v1.18.0")
            .expect("v1.18.0 walkthrough must start");
        assert_eq!(nav1.page, Some(Page::Settings));
        assert_eq!(nav1.settings_section, Some(SettingsSection::Appearance));
        assert_eq!(nav1.reveal_target, Some("settings.theme_deck"));

        let nav2 = tour.next().expect("step 2");
        assert_eq!(nav2.page, Some(Page::Settings));
        assert_eq!(nav2.settings_section, Some(SettingsSection::System));
        assert_eq!(nav2.reveal_target, Some("settings.updates"));

        let nav3 = tour.next().expect("step 3");
        assert_eq!(nav3.page, Some(Page::Settings));
        assert_eq!(nav3.settings_section, Some(SettingsSection::Integrations));
        assert_eq!(nav3.reveal_target, Some("settings.mcp_test"));

        assert!(tour.next().is_none());
        assert!(!tour.active);
        assert!(!tour.completed_once);
    }

    #[test]
    fn mic_quiz_whisper_test_auto_finishes_at_25s_ceiling() {
        let mut q = MicQuizState::default();
        q.open_with_mic(String::new());
        q.begin_whisper_test();
        assert!(q.sampling);
        q.push_rms_sample(0.02, 25.5);
        assert!(!q.sampling, "WhisperTest must auto-finish at ceiling so mic cannot stay open forever");
        assert_eq!(q.step, MicQuizStep::Recommendations);
    }
}
