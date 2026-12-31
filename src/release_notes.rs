//! Bundled offline-first release highlights and signed manifest summaries.
//!
//! Shared by both the desktop app (`What's New` modal & upgrade detection) and `draftr-sign`
//! (default `--notes` summary for `update-manifest.json`), keeping user-facing release notes
//! strictly single-source-of-truth across builds.

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HighlightVisual {
    PasteRecovery,
    CompactLantern,
    ClassicDodge,
    LanternChase,
    AssistantDelay,
    LanternControls,
    DictationKeys,
    LiveSetup,
    AppUpdates,
    UpdateLibrary,
    McpTest,
    Generic,
    InsightsDrillDown,
    VocabTriage,
    StorageAndContrast,
    PromptLabFooterAndAi,
    PromptLabVoiceAndRecovery,
    PromptLabFocusAndSafety,
    SettingsCompactHeaderAndSearch,
    SettingsInPageDrillDowns,
    SettingsShaderJewels,
    MeetingsAdaptiveReader,
    MeetingsLiveNotepadStudio,
    MeetingsStrictCallDetect,
    ScratchpadSplitAndVoice,
    UnifiedTasksDueAndUndo,
    InsightsAndPrivateAskScreen,
    AskScreenSendsLast,
    ThreeStyles,
    WholeMeeting,
    NewPages,
    MicAndPasteSounds,
    RulesKeptGapsFilled,
    SpeechPicks,
    ScheduledTime,
    DownloadCarriesOn,
    SpeechSetup,
    OwnScript,
    KeepsEr,
    KeepsLike,
    HonestScores,
    MacPermissions,
    KeepsPermissions,
    SpeechRepair,
    AsksLess,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HighlightTarget {
    /// Use the same control and instructions as the selected release's walkthrough.
    Feature(&'static str),
    None,
    InsightsOverview,
    InsightsVocabulary,
    SettingsAppearance,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HighlightSpotlight {
    pub visual: HighlightVisual,
    pub cta_label: &'static str,
    pub target: HighlightTarget,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReleaseHighlight {
    pub title: &'static str,
    pub detail: &'static str,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReleaseEntry {
    pub version: &'static str,
    pub date: &'static str,
    pub summary: &'static str,
    pub highlights: &'static [ReleaseHighlight],
}

// Smart taps is a Windows-only control. Other platforms retain the shortcut picker.
pub(crate) const PRIMARY_SHORTCUT_TARGET: &str = if cfg!(windows) {
    "settings.smart_taps"
} else {
    "settings.dictation_keys"
};

// Windows and the Mac got different changes in v1.32.0, so each shows its own.
pub(crate) const ON_MAC: bool = cfg!(target_os = "macos");
pub(crate) const V1320_TARGET: &str = if ON_MAC {
    "settings.permissions"
} else {
    "settings.voice_recognition"
};

#[allow(dead_code)]
pub const RELEASES: &[ReleaseEntry] = &[
    ReleaseEntry {
        version: "1.32.0",
        date: "December 2026",
        summary: "Draftr can repair a speech model that won't start, and asks less. On a Mac, it says when macOS blocks your talk key, and updates keep your permissions.",
        highlights: if ON_MAC {
            &[
                ReleaseHighlight {
                    title: "Draftr says what macOS is blocking",
                    detail: "If your talk key, pasting or the microphone is off, Home now says so. A button opens the right page in System Settings, with the steps for your version of macOS. Before, the talk key just did nothing.",
                },
                ReleaseHighlight {
                    title: "Updates keep your permissions",
                    detail: "Draftr for Mac is now signed with its own key, so macOS can tell that an update is still Draftr. The key is new, so you have to allow Draftr once more after this update. Home shows you how. Later updates signed with the same key keep your permissions.",
                },
            ]
        } else {
            &[
                ReleaseHighlight {
                    title: "Repair a speech model that won't start",
                    detail: "If the model you dictate with doesn't start, Settings now shows a Repair button. It checks the model's file, and downloads it again only if it is damaged.",
                },
                ReleaseHighlight {
                    title: "Draftr asks less",
                    detail: "If you choose Not now in the speech setup, it stays closed when Draftr starts. Your talk key and the Set up speech button still open it. And a fan or other steady noise no longer makes Check for missing words show up.",
                },
            ]
        },
    },
    ReleaseEntry {
        version: "1.31.2",
        date: "December 2026",
        summary: "AI cleanup keeps \"like\" when you mean it and adds no emoji of its own, and writing-model scores are easier to trust.",
        highlights: &[
            ReleaseHighlight {
                title: "\"Like\" stays when you mean it",
                detail: "Tighten could take a real \"like\" for a filler, so \"I like it\" became \"I it\". Draftr now spots that and keeps your words. It also turns down an answer that adds an emoji or a code block you didn't say. Some extra \"like\"s will stay in too.",
            },
            ReleaseHighlight {
                title: "Scores you can compare",
                detail: "Writing-model scores now say when a test didn't finish, when a score can't be compared with the others, and when models tie. The test itself is fairer too, so older scores say \"Not comparable\" until you test the model again.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.31.1",
        date: "December 2026",
        summary: "AI cleanup keeps the German and Dutch word \"er\", and the speech setup shows each page at once in high contrast.",
        highlights: &[
            ReleaseHighlight {
                title: "\"Er\" stays in German and Dutch",
                detail: "AI cleanup could take out \"er\" because it sounds like a hesitation in English. In German it means \"he\", so that changed what you said. Draftr now keeps it when your speech language is German or Dutch.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.31.0",
        date: "December 2026",
        summary: "Model downloads carry on where they stopped, and Draftr helps you get speech working when a model is missing.",
        highlights: &[
            ReleaseHighlight {
                title: "Downloads carry on where they stopped",
                detail: "If the connection drops, a speech or built-in AI model download picks up from what it already saved. If you quit Draftr, start the download again and it uses the saved part. Draftr also checks for enough disk space. Pressing Cancel still removes the unfinished file.",
            },
            ReleaseHighlight {
                title: "Help when speech isn't set up",
                detail: "If Draftr finds no speech model, it asks which language you speak, offers a model that knows it, and lets you try your voice. New users see the same steps at their first launch. If speech already works for you, nothing changes.",
            },
            ReleaseHighlight {
                title: "See Japanese, Chinese and Korean words",
                detail: "When your speech language is set to one of these, Draftr's own windows now show your words with your computer's font for it. They used to show empty boxes. Text typed into your other apps was always fine.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.30.0",
        date: "December 2026",
        summary: "Draftr recommends a speech model for the language you speak, new downloads come with an open-source one, and a privacy policy lists what is sent.",
        highlights: &[
            ReleaseHighlight {
                title: "Find the speech model that suits you",
                detail: "On Windows, the speech model list now opens with a recommendation for your language, next to the model you use. It says when to keep yours. The scores come with Draftr, so nothing is sent, and nothing downloads or switches by itself. Updating keeps the model you have. New downloads come with Cohere, which is open source.",
            },
            ReleaseHighlight {
                title: "Long dictations keep more of your words",
                detail: "With Cohere, Draftr listens in longer pieces and tries again when a part comes back blank. If it still can't make out part of a dictation, you see Check for missing words. Times after a day or an event are written like 3:45, and AM or PM is only there if you say it.",
            },
            ReleaseHighlight {
                title: "See what Draftr sends, and when",
                detail: "The new privacy policy on Draftr's GitHub page lists everything Draftr sends. New installations show a summary first and send nothing until you choose Continue. Draftr looks for a new version when it opens, and you can turn that off.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.29.1",
        date: "December 2026",
        summary: "Prompt Lab no longer throws away good rewrites, and its rewrites now look for real gaps in your prompt.",
        highlights: &[
            ReleaseHighlight {
                title: "Prompt Lab keeps good rewrites",
                detail: "A rewrite is no longer thrown away because it moved or reworded one of your rules. The AI that scores it checks that rule instead. Rewrites also look for real gaps, like what to do when a step fails. One that plainly breaks a rule is still refused, and your text stays as it was.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.29.0",
        date: "December 2026",
        summary: "Command deck and The Line get their own pages, and make a sound only for your microphone and your text.",
        highlights: &[
            ReleaseHighlight {
                title: "New pages for Command deck and The Line",
                detail: "Every page is now drawn for these two styles, from Home to Settings, and Home shows your words in large text while you talk. Prefer the pages you had? In Settings, go to Style and set Pages to Classic. Original looks and works as before.",
            },
            ReleaseHighlight {
                title: "Sounds only when they tell you something",
                detail: "Command deck and The Line no longer make a sound when you click, change pages or pick a style. You still hear when the microphone starts or stops, and whether your text was pasted.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.28.0",
        date: "December 2026",
        summary: "Two new styles you can switch on, meeting notes that read the whole call, and Ask Screen that sends only when you finish.",
        highlights: &[
            ReleaseHighlight {
                title: "Two new styles: Command deck and The Line",
                detail: "Each one has its own floating bar, sounds, day and night colors, and a Home that shows your week at a glance. Every feature works in all three styles. Original is still the default, and you can switch back at any time in App Preferences → Look & Mode → Style.",
            },
            ReleaseHighlight {
                title: "Meeting notes read the whole call",
                detail: "Summaries, action items and follow-ups now use the full transcript of a long meeting. Recording follows you when you switch headphones or speakers and warns you if the sound stops, and you can keep dictating while a summary is written.",
            },
            ReleaseHighlight {
                title: "Ask Screen sends only when you finish",
                detail: "Gemini Live gets the picture and your voice only after you finish asking. Press Esc before then and nothing is sent. Draftr stops if another window would end up in the picture, and an answer that was cut off now says so.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.27.3",
        date: "December 2026",
        summary: "Speech engine v0.6.0 with auto-sync, Dictionary boosting, 3 optional speech models, list-first Dictionary & Snippets, and Quick Snippet Launcher.",
        highlights: &[
            ReleaseHighlight {
                title: "Speech engine v0.6.0 & optional local models",
                detail: "Upgrades the bundled Windows speech runtime to transcribe.cpp v0.6.0 with automatic post-update sync, priority Dictionary vocabulary boosting, GPU-to-CPU failover, and three optional in-app downloads in Settings → Voice & AI: Parakeet Ultra 0.6B (25 languages), Cohere Transcribe 2.0 Nano (14 languages), and Qwen3-ASR 1.7B (30+ languages, auto-unloads when idle).",
            },
            ReleaseHighlight {
                title: "List-first Dictionary & Snippets + Quick Snippet Launcher",
                detail: "Redesigns Dictionary & Snippets into a fast list-first workbench with inline Preset pack Undo, local repeated-phrase snippet suggestions, and a focus-restoring Quick Snippet Launcher accessible from the Lantern Action Pill, tray, and Command Palette.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.27.2",
        date: "December 2026",
        summary: "8 Tactile 3D Studio themes (4 Dark + 4 Light) with GPU-cached textures, studio backdrop art, and a dedicated High Contrast switch.",
        highlights: &[
            ReleaseHighlight {
                title: "8 Tactile 3D Studio themes (4 Dark + 4 Light)",
                detail: "Pick from Midnight beacon, Titanium black, Arctic fjord, and Walnut & brass in Dark mode or Gilded ledger, Rose quartz, Cotton press, and Kiln clay in Light mode, with cached procedural textures, subtle studio backdrop art, and WCAG AA & Lantern AAA contrast.",
            },
            ReleaseHighlight {
                title: "Dedicated High Contrast mode & ~33 MB updates",
                detail: "High Contrast now has its own 1-click Accessibility switch in App Preferences → Look & Mode (keeping all previously saved themes compatible), alongside v1.27.1 single-key dictation gestures and fast ~33 MB signed in-app updates.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.27.1",
        date: "December 2026",
        summary: "Single-key dictation and finish gestures out of the box, plus a triple-press Lantern Voice & Action Pill with Safe Reply Review.",
        highlights: &[
            ReleaseHighlight {
                title: "One key for dictation & finish gestures",
                detail: "Hold to talk, double-tap for hands-free, tap once to clean up or twice for raw words, and press Esc to discard on one customizable key (Right Ctrl by default), with a visual gesture sheet and live Pill preview.",
            },
            ReleaseHighlight {
                title: "Triple-press Lantern Voice & Action Pill",
                detail: "Triple-press your dictation key while idle to open a non-focus-stealing floating pill for Polish, Concise, Bullets, non-destructive Safe Reply Review, Ask Screen, and voice edits, with Windows Terminal Ctrl+C protection.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.27.0",
        date: "December 2026",
        summary: "Faster cold-start dictation with CPU-standby release, Prompt Lab intent fidelity, Dictionary & Snippets Presets, and safer saves and updates.",
        highlights: &[
            ReleaseHighlight {
                title: "Faster first dictation",
                detail: "Bundled English recognition uses the CPU while Vulkan GPU speech warms up, then closes the CPU standby automatically to save memory. With Smart taps, tap once to clean up or twice to keep spoken corrections.",
            },
            ReleaseHighlight {
                title: "Safer notes, tasks and updates",
                detail: "Meetings and Scratchpad preserve drafts across write errors, CLI and MCP task edits reject stale keys, privacy opt-outs verify disk saves, and updates verify Draftr.exe, draftr-cli.exe, and macOS DMGs.",
            },
            ReleaseHighlight {
                title: "Protect newer clipboard content",
                detail: "Draftr checks the clipboard again before pasting. If you copied something else, check the destination and use the Lantern to recover any missing text.",
            },
            ReleaseHighlight {
                title: "Prompt Lab fidelity & Presets",
                detail: "Prompt Lab now refines drafts without flipping exploratory intent or permissions using source-aware scoring, and Dictionary & Snippets adds an offline Presets library with safe standalone defaults.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.26.1",
        date: "December 2026",
        summary: "Recover missed pastes and resolve the clipboard directly in the Lantern, without deleting dictated text.",
        highlights: &[
            ReleaseHighlight {
                title: "Recover missed pastes in the Lantern",
                detail: "Copy one dictation, dismiss its notice, or clear all notices without removing kept text. Restore the previous clipboard or keep the current clipboard right in the Lantern.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.26.0",
        date: "December 2026",
        summary: "Choose cleaned or plain text when you finish dictating. Review meeting task changes together before saving.",
        highlights: &[
            ReleaseHighlight {
                title: "Choose your finish with Smart taps",
                detail: "Turn on Smart taps and double-tap your shortcut to start. Tap once for cleaned text or twice for plain text. Triple-tap while idle for the quick menu.",
            },
            ReleaseHighlight {
                title: "Review several meetings together",
                detail: "Check each meeting, task and proposed status. Apply all saves the reviewed changes together. Reject all declines the group.",
            },
            ReleaseHighlight {
                title: "Keep control of assistant requests",
                detail: "MCP starts read-only. Enable Allow MCP/CLI writes to receive task requests. If a meeting changes or 15 minutes pass, ask for a fresh request.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.25.0",
        date: "December 2026",
        summary: "Review assistant requests to mark meeting tasks done or reopen them. You decide what changes in Draftr.",
        highlights: &[
            ReleaseHighlight {
                title: "Review a meeting task before it changes",
                detail: "Choose Review request to see the meeting, the exact task and its proposed status. Only Apply saves the change.",
            },
            ReleaseHighlight {
                title: "Decide now or come back later",
                detail: "Cancel or press Esc to keep the request pending. Reject declines it. Requests expire after 15 minutes. If the meeting changes, ask for a new request.",
            },
            ReleaseHighlight {
                title: "Choose what your assistant can do",
                detail: "Allow MCP/CLI writes lets assistants request meeting task changes. Leave it off to block meeting task requests. An assistant cannot approve its own request.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.24.1",
        date: "December 2026",
        summary: "1-click problem reporting from Tray, History, and Ctrl+K with scrubbed on-device Flight Recorder receipts — zero dictated words ever recorded.",
        highlights: &[
            ReleaseHighlight {
                title: "1-click problem reporting (Tray, History & Ctrl+K)",
                detail: "Hit a paste miss, mic snag, or crash? Open Report a problem from the tray menu, any History row, the Help sidebar, or Ctrl+K — pick a symptom tag, inspect the exact scrubbed JSON receipt, and send or copy it in one click.",
            },
            ReleaseHighlight {
                title: "Privacy-first on-device Studio Flight Recorder",
                detail: "A bounded local ring buffer records only structural metadata (timestamps, engine timings, window classes, and paste/audio telemetry) with zero dictated text, zero audio, and zero clipboard contents ever captured.",
            },
            ReleaseHighlight {
                title: "Cross-platform parity & fast signed updates",
                detail: "Keeps full Windows x64 and macOS Apple Silicon support alongside ~30 MB Ed25519-verified in-app Windows updates that leave your local speech model intact.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.24.0",
        date: "December 2026",
        summary: "Zero-scroll per-window Options (Ctrl+,), quick Mic & AI switchers with per-window AI pins, and a calmer 3-tab App Preferences hub.",
        highlights: &[
            ReleaseHighlight {
                title: "Zero-scroll per-window Options (Ctrl+,)",
                detail: "Every feature window now owns a compact, zero-scroll Options inspector for its own settings — Capture, Tone, Lantern, Command Mode, Prompt Lab, Call Auto-Detect, Dictionary, and Insights.",
            },
            ReleaseHighlight {
                title: "Quick Mic & AI switchers + richer Lantern gear",
                detail: "Switch shared microphones or local AI models in place on Home, Rewrite, and Meetings, pin separate models for Rewrite or Meetings (0 MB idle GPU), and toggle Quiet or Sounds from Lantern's gear.",
            },
            ReleaseHighlight {
                title: "Slim 3-tab App Preferences & cross-window jumper",
                detail: "Settings is now 3 calm tabs (Look & Mode, Shortcuts & Engines, System & Connections) with a unified 4-hotkey conflict map and cross-window Find any setting search.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.23.1",
        date: "December 2026",
        summary: "Sub-second Built-in Qwen3-4B Clean Dictation (~503 ms warm), day-part & quantity self-corrections, and the Mycelium & Fractals Prism Trip sketchbook.",
        highlights: &[
            ReleaseHighlight {
                title: "Refined Prism Trip sketchbook & Compact polish",
                detail: "Prism Trip now pairs subtle mycelium, fractal, and consciousness margin sketches with automatic Lantern restoration on theme switch and crisp Compact 480×760 live-polishing headers.",
            },
            ReleaseHighlight {
                title: "Sub-second Built-in Local AI (~503 ms warm)",
                detail: "Prompt-lookup speculative decoding, warm system-prompt KV caching (0 MB startup VRAM), and day-part/quantity self-corrections cut warm Qwen3-4B Clean Dictation to ~503 ms (~362 ms Plain CPU).",
            },
            ReleaseHighlight {
                title: "Fast ~30 MB signed in-app updates",
                detail: "Normal in-app updates download only the Ed25519-verified executables (~30 MB) while keeping your installed 731 MB offline English speech model intact.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.23.0",
        date: "December 2026",
        summary: "10 signature themes (including Prism Trip + Kaleidoscope Lantern), faster live Clean Dictation with Matrix-cipher polish, and hesitant self-corrections.",
        highlights: &[
            ReleaseHighlight {
                title: "10 signature themes & Kaleidoscope Lantern",
                detail: "Settings → Appearance now showcases 10 curated dark, light, and psychedelic Prism Trip finishes with GPU-cached canvas craft and the new Kaleidoscope Liquid Light Lantern (saved classic themes stay supported).",
            },
            ReleaseHighlight {
                title: "Faster Clean Dictation & Matrix polish",
                detail: "Dictionary word-swap rules now pre-clean sentence-by-sentence while you talk, while live edited spans cipher-lock in amber beside the Amber Spark icon on the Lantern and Home with zero paste delay.",
            },
            ReleaseHighlight {
                title: "Natural “uh, actually…” corrections & ~30 MB updates",
                detail: "Resolves spoken corrections preceded by vocal hesitations (such as “uh, actually, that’s Sarah at 4 PM so everyone has the notes”) while keeping ~30 MB model-reusing in-app updates.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.22.1",
        date: "December 2026",
        summary: "Fix a Windows accessibility focus crash when opening To Writing or dismissing popups, while keeping v1.22.0 spoken corrections and History draft editing.",
        highlights: &[
            ReleaseHighlight {
                title: "Updates keep your local speech model",
                detail: "Normal in-app updates download only the updated executables (~30 MB) and keep your installed English speech model, History, and settings in place.",
            },
            ReleaseHighlight {
                title: "Reliable To Writing and popup focus",
                detail: "Choosing To Writing from Home or History and dismissing What's New or Settings dialogs now hand keyboard focus to Windows Accessibility after the next screen draws, fixing Issue #2.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.22.0",
        date: "December 2026",
        summary: "Resolve natural spoken corrections for names and times, edit a copy from History without losing your draft, and keep incomplete imports marked clearly.",
        highlights: &[
            ReleaseHighlight {
                title: "Natural corrections and lighter updates",
                detail: "Dictate, Clean & Paste now resolves conversational name and schedule corrections (such as “Actually, that’s Sarah at 4 PM”) and keeps interrupted file imports labeled Incomplete. Normal in-app updates reuse your local English speech model.",
            },
            ReleaseHighlight {
                title: "Edit a copy without losing your draft",
                detail: "Open History or Recent and choose Edit a copy to revise an older dictation in Writing. Return to your previous draft anytime with Undo kept separate.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.21.0",
        date: "December 2026",
        summary: "Finish or discard a recording, recover text when delivery fails and keep Scratchpad dictation in the note where you started.",
        highlights: &[
            ReleaseHighlight {
                title: "Finish or discard a recording",
                detail: "Hold your shortcut and release to finish, or tap to start and tap again to finish. On Home, choose Finish to keep a voice test or Discard to cancel. Esc also cancels.",
            },
            ReleaseHighlight {
                title: "Keep dictation in the right note",
                detail: "In Scratchpad, choose a note and select Dictate here. If you switch notes, your words still go to the first one. If Draftr can’t save them, check Kept on Home before quitting.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.20.2",
        date: "December 2026",
        summary: "Updated walkthroughs highlight the controls they explain. Replay them in Settings → System → Update library.",
        highlights: &[
            ReleaseHighlight {
                title: "See exactly where a feature lives",
                detail: "What’s New now points to the controls it describes. Try Show shortcuts to see both dictation hotkeys in your settings. Your shortcuts stay the same.",
            },
            ReleaseHighlight {
                title: "Replay an earlier walkthrough",
                detail: "Open the Update library in Settings → System. Choose a version, then select Walk me through it where available. Older guides explain what’s changed since that release.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.20.1",
        date: "December 2026",
        summary: "The compact Lantern stays put by default. Drag the six dots to move it or turn on Classic dodge.",
        highlights: &[
            ReleaseHighlight {
                title: "Drag the six dots to move the Lantern",
                detail: "The red Lantern stays put while you record. Live words and cleanup still appear in supported text boxes, without a second copy on the Lantern.",
            },
            ReleaseHighlight {
                title: "Bring back the original dodge",
                detail: "Open the gear and turn on Classic dodge to make the Lantern move aside and return like it did in 1.18. Turn it off for drag only. Draftr remembers your choice.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.20.0",
        date: "December 2026",
        summary: "Catch the red Lantern at a normal pace, set the delay after spoken replies and replay past updates",
        highlights: &[
            ReleaseHighlight {
                title: "How the Lantern moved in 1.20.0",
                detail: "This clip shows the earlier pointer chase. Today the Lantern stays put by default. Drag the six dots to move it, or turn on Classic dodge from the gear.",
            },
            ReleaseHighlight {
                title: "Two seconds after the last word",
                detail: "The Lantern stays up while Screen Assistant speaks. Use the gear on her reply to choose a delay of 1–5 seconds. The answer stays in Draftr after the Lantern closes.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.19.1",
        date: "December 2026",
        summary: "The red Lantern now appears during regular dictation with Edge Bounce and quick settings",
        highlights: &[
            ReleaseHighlight {
                title: "The original red Lantern",
                detail: "In 1.19.1 the Lantern bounced away from slow pointers. Today you can drag it by the six dots or turn on Classic dodge in its settings.",
            },
            ReleaseHighlight {
                title: "Steady controls as you speak",
                detail: "This release showed live words on the Lantern. Since 1.20.1, the Lantern shows recording controls only. Live words appear in supported text boxes.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.19.0",
        date: "December 2026",
        summary: "Optional live dictation and in-place cleanup for supported Windows text fields",
        highlights: &[
            ReleaseHighlight {
                title: "Live words from both dictation shortcuts",
                detail: "Choose your own keyboard shortcuts. With Windows live dictation set up, both can show words in supported fields. The cleanup shortcut also revises them there.",
            },
            ReleaseHighlight {
                title: "Set up Windows live dictation from Draftr",
                detail: "Choose Set up under Live dictation in text fields, then use Windows + Space to select Draftr Live Dictation. If you see Remove setup, it’s already installed.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.18.0",
        date: "December 2026",
        summary: "6 Textured Studio themes (Atelier Obsidian default), dual-signed draftr-cli updater, 8 GB GPU lease sharing, and hardened Settings & Integrations",
        highlights: &[
            ReleaseHighlight {
                title: "6 Textured Studio themes & 24-theme deck",
                detail: "Pick from six tactile studio finishes — Atelier Obsidian (new default), Cobalt, Spruce, Archival Vellum, Linen Press, and Limestone Studio — with verified WCAG AA contrast across all 24 themes.",
            },
            ReleaseHighlight {
                title: "Signed updates for both Draftr tools",
                detail: "Draftr checks the update signature before replacing the app and its command-line tool together. The two tools share access to local AI to limit graphics memory use.",
            },
            ReleaseHighlight {
                title: "Test a local assistant connection",
                detail: "Test MCP Handshake checks whether another app can connect to Draftr locally. You can run the test without letting that app change your data.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.17.1",
        date: "December 2026",
        summary: "Illuminated Spotlight walkthrough callout cards with matching focus rings, 2-pane Scratchpad & Unified Tasks, paginated History, and private Ask Screen",
        highlights: &[
            ReleaseHighlight {
                title: "Illuminated walkthrough cards & 2-pane Scratchpad",
                detail: "Keeps Guided Tour and What's New walkthrough instruction cards brightly lit above the spotlight backdrop with matching 2px focus halos, alongside 2-pane Scratchpad, Dictate here, and .md export.",
            },
            ReleaseHighlight {
                title: "Unified Tasks with due dates, inline edit & Undo",
                detail: "Track standalone tasks, Scratchpad checklists, and Meeting action items together with Overdue and Due today badges, inline editing, and 1-step Undo for delete and Clear completed.",
            },
            ReleaseHighlight {
                title: "Paginated History, Voice Profile & private Ask Screen",
                detail: "Browse large dictation histories smoothly by Day or App with full theme contrast, cancel Voice Profile or Ask Screen runs anytime with Esc, and keep Ask Screen strictly scoped to your active window.",
            },
            ReleaseHighlight {
                title: "6 Textured Studio themes (24-theme Shader Jewel deck)",
                detail: "Pick from six tactile studio finishes — Atelier Obsidian, Cobalt, Spruce, Archival Vellum, Linen Press, and Limestone Studio — with verified WCAG AA contrast across all 24 themes.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.17.0",
        date: "December 2026",
        summary: "2-pane Scratchpad & Unified Tasks with voice routing, due dates, and 1-step Undo, paginated Insights History, and private cancelable Ask Screen",
        highlights: &[
            ReleaseHighlight {
                title: "2-pane Scratchpad, voice routing & Markdown export",
                detail: "Browse and edit notes side by side (or 1-pane drill-down on Compact), click Dictate here to speak straight into your note, organize colored folders, export .md files, and undo deletes.",
            },
            ReleaseHighlight {
                title: "Unified Tasks with due dates, inline edit & Undo",
                detail: "Track standalone tasks, Scratchpad checklists, and Meeting action items together with Overdue and Due today badges, inline editing, and 1-step Undo for delete and Clear completed.",
            },
            ReleaseHighlight {
                title: "Paginated History, Voice Profile & private Ask Screen",
                detail: "Browse large dictation histories smoothly by Day or App with full 18-theme contrast, cancel Voice Profile or Ask Screen runs anytime with Esc, and keep Ask Screen strictly scoped to your active window.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.16.0",
        date: "December 2026",
        summary: "Adaptive Split Meetings reader & Live Notepad Studio, mid-call voice dictation without leaking into transcripts, and strict mic-verified call detection",
        highlights: &[
            ReleaseHighlight {
                title: "Adaptive Split Reader & 1-pane Compact",
                detail: "Auto-slims the sidebar for a roomy 2-pane Split List + Reader on desktop, switches cleanly to 1-pane drill-down on Compact, and adds 1-step Undo delete.",
            },
            ReleaseHighlight {
                title: "Live Notepad Studio & mid-call dictation",
                detail: "Take live notes with dual Mic and System meters during calls, and dictate into other apps mid-meeting while Draftr mutes your mic inside the meeting track.",
            },
            ReleaseHighlight {
                title: "Call detection and summary controls",
                detail: "Call Auto-Detect checks for microphone activity to reduce unwanted prompts. You can also cancel local AI summaries while they run.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.15.0",
        date: "December 2026",
        summary: "Redesigned Settings with a compact 48px header, one-click search jumps, in-page drill-downs, and an interactive 18-theme Shader Jewel deck",
        highlights: &[
            ReleaseHighlight {
                title: "Compact 48px Settings bar & 1-click search",
                detail: "Replaces stacked narrow-window tabs with a slim 48px bar, a slide-down section menu, and search results that jump straight to any setting.",
            },
            ReleaseHighlight {
                title: "In-page drill-downs with live breadcrumbs",
                detail: "Speech models, AI cleanup models, writing preferences, and integrations open cleanly inside Settings with back breadcrumbs and full keyboard support.",
            },
            ReleaseHighlight {
                title: "18-theme Shader Jewel deck with symbol filters",
                detail: "Compare all 18 themes using diagonal 3-color Shader Jewel previews and quick symbol-first All, Dark, and Light filters.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.14.4",
        date: "December 2026",
        summary: "Animated What's New previews and a one-click 4-step live Prompt Lab walkthrough with an opt-in sample prompt so every update shows where to try changes",
        highlights: &[
            ReleaseHighlight {
                title: "Pinned Prompt Lab footer & honest AI status",
                detail: "Prompt Lab keeps Engineer prompt pinned in Sidebar and Compact layouts, shows real local AI availability, and now previews changes live with a 4-step walkthrough.",
            },
            ReleaseHighlight {
                title: "One-click Recovery Load, Undo & safer speech append",
                detail: "Load a rescued draft back into Prompt Lab in one click, press Undo if you need to step back, and dictate directly into Draft even when it is unfocused.",
            },
            ReleaseHighlight {
                title: "Cleaner Paste & sharper keyboard focus",
                detail: "Paste only replaces text when an active selection exists, modal shortcuts stay scoped safely, and workspace folders/icons follow hardened Windows paths.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.14.3",
        date: "December 2026",
        summary: "Prompt Lab polish: pinned Sidebar/Compact footer, Built-in AI status honesty, Recovery Load & Undo, unfocused Draft dictation, and path hardening",
        highlights: &[
            ReleaseHighlight {
                title: "Clean Sidebar & Compact footer and honest Built-in AI",
                detail: "Pinned Prompt Lab's action footer when Draft and Annotations stack, anchored Compact drawers cleanly, and matched Built-in AI model status without false Ollama warnings.",
            },
            ReleaseHighlight {
                title: "Zero-loss Recovery Load, 1-step Undo, & Draft dictation",
                detail: "Added Load into draft on recovery items, 1-step Undo for deleted archives or dismissed recovery, atomic Step 2 retention, and unfocused hotkey dictation straight into Draft.",
            },
            ReleaseHighlight {
                title: "Keyboard ergonomics & folder safety hardening",
                detail: "Wired Esc to close diffs or cancel busy passes, shielded folder/name inputs from shortcuts, and blocked symlinks, mixed-slash network paths, and truncated private keys.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.14.2",
        date: "December 2026",
        summary: "Redesigned Precision Instrument Home screen with inline drawers & open Recent rows, plus dual local-only dictation shortcuts and honest local AI status",
        highlights: &[
            ReleaseHighlight {
                title: "Precision Instrument Home screen",
                detail: "Unified the hero controls into one bottom rail with expandable Voice test and Audio file drawers, open Recent rows with Copy and To Writing, and a slim single-line tip bar.",
            },
            ReleaseHighlight {
                title: "Dual local-only dictation shortcuts",
                detail: "Keep Dictate & Paste fast with plain speech while optionally binding a second Dictate, Clean & Paste shortcut for strictly local AI cleanup and 4-slot conflict checks.",
            },
            ReleaseHighlight {
                title: "Honest local AI status & passive refresh",
                detail: "Added an accessible local-model refresh button, separated Ollama offline from no models installed, and aligned Auto backend display with actual runtime routing.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.14.1",
        date: "December 2026",
        summary: "Fixes auto-paste target loss under heavy CPU load for custom shortcuts and stops manual-paste clipboard recovery from restoring early",
        highlights: &[
            ReleaseHighlight {
                title: "Reliable auto-paste under heavy load",
                detail: "Wakes the shortcut listener immediately and tolerates Windows clock jitter so custom key combos like Ctrl+Left Arrow keep your target window.",
            },
            ReleaseHighlight {
                title: "Safer manual-paste clipboard recovery",
                detail: "Waits for an actual paste shortcut (Ctrl+V, Ctrl+Shift+V, or Shift+Insert) before restoring your previous clipboard, even if another app peeks first.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.14.0",
        date: "December 2026",
        summary: "Always-on Toolbox context for Prompt Lab alongside any project folder, plus deterministic spoken command expansion in coding apps",
        highlights: &[
            ReleaseHighlight {
                title: "Always-on Tools & Commands in Prompt Lab",
                detail: "Attach one Toolbox cheat sheet of your plugins, skills, and commands so Prompt Lab uses it alongside any project folder or on its own.",
            },
            ReleaseHighlight {
                title: "Spoken command expansion in coding apps",
                detail: "Deterministically expands spoken multi-word slash commands and custom say-triggers in coding editors (including Antigravity and Paseo) at 0 MB VRAM.",
            },
            ReleaseHighlight {
                title: "Integrations setup & clickable Prompt Lab badge",
                detail: "Manage your Toolbox file with Browse, Create starter, and Reload under Settings -> Integrations, or jump straight there from Prompt Lab.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.13.2",
        date: "December 2026",
        summary: "Clearer clickable Writing tabs (Rewrite text & Prompt Lab) with icons, a dedicated Writing title, and a clickable AI model chip",
        highlights: &[
            ReleaseHighlight {
                title: "Unmistakable clickable Writing tabs",
                detail: "Added a dedicated Writing title beside a framed recessed switch bar with icons, hover fills, and Left/Right arrow navigation for Rewrite text and Prompt Lab.",
            },
            ReleaseHighlight {
                title: "Cleaner Prompt Lab top bar",
                detail: "Removed the duplicate Prompt Lab heading beneath the tabs so Models and New draft sit cleanly in one row across Desktop, Sidebar, and Compact.",
            },
            ReleaseHighlight {
                title: "Clickable AI model chip",
                detail: "Upgraded the bare AI model line below Rewrite text into a bordered pill chip with a sparkle icon and chevron that opens Voice & AI settings.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.13.1",
        date: "December 2026",
        summary: "More reliable clipboard paste & recovery, sharper dictation cleanup (apostrophes, pauses, stray capitals), and accent-preserving Gemini Live voices",
        highlights: &[
            ReleaseHighlight {
                title: "Reliable clipboard paste & recovery",
                detail: "Prevented slow or pre-rendered targets from leaving clipboard recovery stuck, and ensured failed pastes always preserve your original clipboard.",
            },
            ReleaseHighlight {
                title: "Sharper dictation cleanup",
                detail: "Clean and Tighten modes now keep possessive apostrophes, fix missed pauses before 'and'/'or'/'but', and catch stray mid-sentence capitals.",
            },
            ReleaseHighlight {
                title: "Accent-preserving Gemini Live voices",
                detail: "Live Screen Assistant now keeps your chosen online voice's natural accent during real sessions and previews locale voices cleanly.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.13.0",
        date: "December 2026",
        summary: "Local Zonos voice, Gemini 4 Live & 30 voices, 3-tier Home, Dictionary & Snippets overhaul, Rewrite/Command Mode, Tighten stumbles, and inline progress",
        highlights: &[
            ReleaseHighlight {
                title: "Local Zonos voice & Gemini 4 Live Assistant",
                detail: "Add opt-in local Zonos speech (0 MB idle VRAM, voice/tone/speed controls) plus a Gemini 4 Live model picker, 30 studio voices, and online voice lookup.",
            },
            ReleaseHighlight {
                title: "Dictionary, Snippets & Smarter Tighten Cleanup",
                detail: "Cross-process safe Dictionary & Snippets with 1-step Undo, safer rich HTML pastes, and upgraded Tighten mode that cleans up mid-sentence stumbles automatically.",
            },
            ReleaseHighlight {
                title: "3-tier Home, Rewrite Text & Inline Progress",
                detail: "Streamlined Home with cancelable audio import, hardened Rewrite Text & Command Mode (Pinned recipes, Dictate edit), and compact inline model download/benchmark progress.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.12.1",
        date: "December 2026",
        summary: "Animated What's New carousel, color-coded System ribbon, live Mic Quiz calibration, accurate Vocabulary Triage counts, and Dictation Only hardening",
        highlights: &[
            ReleaseHighlight {
                title: "Color-coded System ribbon & interactive charts",
                detail: "Scan model storage, turnaround, and active streaks at a glance in the compact System strip, and click any chart bar or day square to jump straight into History.",
            },
            ReleaseHighlight {
                title: "Accurate Vocabulary Triage counts & live review",
                detail: "The review badge and 1/N counter now reflect every pending suggestion and update immediately as you press Y to save, N to skip, or Z to undo.",
            },
            ReleaseHighlight {
                title: "Live Mic Quiz, animated What's New & sharper storage bar",
                detail: "Calibrate your mic with live audio levels, preview features right inside What's New, and inspect crisp 3-segment storage bars across all 18 themes.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.12.0",
        date: "December 2026",
        summary: "2-tier Insights cockpit with 7d/30d/All drill-downs, one-at-a-time Vocabulary Triage card, unified dictionary sync, and 18-theme AA badge contrast",
        highlights: &[
            ReleaseHighlight {
                title: "Click any chart bar to inspect that day",
                detail: "Insights opens clean with your top 4 stats and an All 8 charts toggle. Click any bar or square to jump straight to those dictations in History.",
            },
            ReleaseHighlight {
                title: "Clean up your dictionary in seconds",
                detail: "Review one new or corrected word at a time right inside Insights. Press Y to save or N to skip - everything stays in sync.",
            },
            ReleaseHighlight {
                title: "Clearer visuals across all 18 themes",
                detail: "Storage bars, status badges, and the System strip are color-coded and easy to scan in every light and dark theme.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.11.0",
        date: "December 2026",
        summary: "Attach local project folders to Prompt Lab with live context preview, theme-tinted brand icons, and a cleaner collapsed sidebar",
        highlights: &[
            ReleaseHighlight {
                title: "Project-folder context in Prompt Lab",
                detail: "Attach any folder via Browse, drag-and-drop, pasted path, recent folders, or Ctrl+K so Engineer, Refine, Rebuild, and Check ground prompts in real project files, commands, and stack conventions.",
            },
            ReleaseHighlight {
                title: "Privacy-first context preview and 8K fitting",
                detail: "Nested .gitignore rules, secret-file exclusions, inline secret scrubbing, XML boundary isolation, Write/Check destination labels, and evidence-first Step 2 fitting protect sensitive data.",
            },
            ReleaseHighlight {
                title: "Theme-tinted brand mark and cleaner collapsed sidebar",
                detail: "The Draftr icon adapts immediately when switching themes, and collapsing the sidebar centers a clean expand button (including instant toggles under Windows Reduced Motion).",
            },
        ],
    },
    ReleaseEntry {
        version: "1.10.2",
        date: "December 2026",
        summary: "Diagnostics privacy fix (fixed codes only), RFC 9110 Retry-After HTTP-dates, 503 long-wait fail-fast, and clearer unsaved recovery warning",
        highlights: &[
            ReleaseHighlight {
                title: "Zero provider prose in diagnostics logs",
                detail: "Cloud AI diagnostic entries now record only provider, HTTP status, and Draftr reason codes so provider-quoted draft text can never enter diagnostics-log.txt or Copy diagnostics.",
            },
            ReleaseHighlight {
                title: "Retry-After HTTP-dates, 503 fast-fail, and safer reads",
                detail: "Added RFC 9110 HTTP-date Retry-After parsing, fail-fast on 503/529 waits over 15 seconds, tighter 429 hard-cap matching, and deadline/cancel-checked error-body reads.",
            },
            ReleaseHighlight {
                title: "Honest unsaved Step 2 recovery warning",
                detail: "When a Step 2 checking failure leaves a rewrite open in memory because disk saving failed, the error banner now warns you to copy it before closing.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.10.1",
        date: "December 2026",
        summary: "Clearer cloud AI 429 limit errors, smarter Gemini retry handling, one-click Prompt Lab recovery, and cloud failure diagnostics",
        highlights: &[
            ReleaseHighlight {
                title: "Clearer spending, quota, and rate-limit errors",
                detail: "HTTP 429 responses now distinguish spending or quota caps from temporary rate limits and include the sanitized first sentence of the provider's explanation.",
            },
            ReleaseHighlight {
                title: "Fail-fast caps and Gemini retryDelay support",
                detail: "Hard spending caps and waits over 15 seconds fail immediately instead of wasting retries, while short rate limits honor HTTP Retry-After and Gemini JSON retryDelay.",
            },
            ReleaseHighlight {
                title: "One-click Recovery and cloud diagnostics",
                detail: "Prompt Lab error banners now include a direct View recovery button when a Step 1 draft was saved, and cloud AI failures record sanitized entries in diagnostics-log.txt.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.10.0",
        date: "December 2026",
        summary: "Unified Voice & AI writing preferences with live tone preview, AI comparison, fine-tune toggles, and app exceptions",
        highlights: &[
            ReleaseHighlight {
                title: "Live tone preview and AI comparison",
                detail: "Pick a writing context in Settings → Voice & AI, inspect live formatting highlights as you switch or hover tones, or compare all five tones with your local AI.",
            },
            ReleaseHighlight {
                title: "Fine-tune formatting and writing samples",
                detail: "Expand Fine-tune to customize capitalization, trailing periods, contractions, and filler removal, and manage saved writing samples in the same view.",
            },
            ReleaseHighlight {
                title: "AI rewording and per-app tone exceptions",
                detail: "Switch between Keep words and Tighten in Voice & AI, manage custom app tone rules inline, and jump straight from History to the matching context.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.9.1",
        date: "December 2026",
        summary: "Cycle Lantern voice animations with prev/next buttons, preview click, or hover scroll wheel",
        highlights: &[
            ReleaseHighlight {
                title: "Lantern style stepper buttons",
                detail: "Step backward or forward through all seven Lantern voice animations right beside the dropdown, with an X/7 position pill.",
            },
            ReleaseHighlight {
                title: "Click preview or hover-scroll",
                detail: "Click the live preview box to advance, or hover over the preview or picker row and scroll the mouse wheel without jumping the page.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.9.0",
        date: "December 2026",
        summary: "Rewrite text and Prompt Lab share the Writing workspace, and narrow windows widen when the sidebar opens",
        highlights: &[
            ReleaseHighlight {
                title: "Writing workspace",
                detail: "Switch between Rewrite text and Prompt Lab while keeping both drafts. Try sample loads a selected passage so you can open the recipe menu.",
            },
            ReleaseHighlight {
                title: "Writing preferences in Voice & AI",
                detail: "Find saved writing samples, formatting, cleanup, and the Dictionary link in Settings. Dictation Only keeps its own Dictionary tab.",
            },
            ReleaseHighlight {
                title: "Sidebar and Windows icons",
                detail: "Expand the sidebar to widen a narrow window. The Classic Voice Ring and theme-colored icons are available in Appearance.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.8.0",
        date: "December 2026",
        summary: "Compare five dictation tones in Settings and preview your own text with your selected local model",
        highlights: &[
            ReleaseHighlight {
                title: "Dictation tone in Voice & AI",
                detail: "See five preset examples together and select one for each writing context in Settings.",
            },
            ReleaseHighlight {
                title: "Compare your own text",
                detail: "Paste a short sample and start a comparison of all five presets with your selected local model. The comparison leaves your selected tone in place and keeps the sample in memory.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.7.0",
        date: "December 2026",
        summary: "Inline Transforms editing, editable recipes, revised preset instructions, and improved punctuation around dictation pauses",
        highlights: &[
            ReleaseHighlight {
                title: "Edit a selection in place",
                detail: "Highlight a passage in Transforms and right-click to open the editing toolbar. Review the edit in the same draft.",
            },
            ReleaseHighlight {
                title: "Editable recipes and revised presets",
                detail: "Edit built-in and custom recipes from Manage recipes. The eight revised defaults keep saved recipe edits and assignments. Technical Spec separates requirements from open questions, and Fix Grammar Only aims for minimal corrections.",
            },
            ReleaseHighlight {
                title: "Punctuation around dictation pauses",
                detail: "Improves how Draftr handles some thinking pauses that could split a sentence too early.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.6.4",
        date: "December 2026",
        summary: "Prompt Lab Active models panel fix, accessible Target segmented control, and responsive header/banner polish",
        highlights: &[
            ReleaseHighlight {
                title: "Fixed Prompt Lab Active models overlap",
                detail: "Replaced overlapping header pills and Configure in Settings button with a clean two-band layout, inline role warnings, and More settings… navigation.",
            },
            ReleaseHighlight {
                title: "Accessible Target segmented control across all 18 themes",
                detail: "Added a framed Auto / Coding / General segmented control with crisp inside focus rings and WCAG-AA active contrast on every light, dark, and high-contrast theme.",
            },
            ReleaseHighlight {
                title: "Responsive Prompt Lab header and banner hardening",
                detail: "Clamps long model names in the Prompt Lab header and keeps Library undo and recovery banners free of overlap down to Compact 480 px and zoomed widths.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.6.3",
        date: "December 2026",
        summary: "Gemini Prompt Lab output-limit fix, OpenAI gpt-4.1 compatibility, and leaner Prompt Lab backend",
        highlights: &[
            ReleaseHighlight {
                title: "Fixed Gemini output-limit errors in Prompt Lab",
                detail: "Gives Gemini dedicated output ceilings (8K scoring, 16K rewriting, 4K Screen Assistant) and drops temperature: 0 on Gemini 3+ models to prevent MAX_TOKENS loops.",
            },
            ReleaseHighlight {
                title: "Fixed OpenAI gpt-4.1 reasoning compatibility",
                detail: "Sends minimal reasoning effort only for supported GPT-5 models so gpt-4.1, o-series, and chat-latest snapshots work cleanly without HTTP 400 errors.",
            },
            ReleaseHighlight {
                title: "Leaner Prompt Lab backend",
                detail: "Removes ~416 lines of dead legacy workspace code and commits accepted rewrites directly while preserving workspace.json compatibility and Recovery safety.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.6.2",
        date: "December 2026",
        summary: "Bottom-border Settings summary cards with centered values and DPI border polish",
        highlights: &[
            ReleaseHighlight {
                title: "Bottom-border Settings summary cards",
                detail: "Centers card titles cleanly along a notched bottom border while centering keycaps and active values inside each quick-summary chip.",
            },
            ReleaseHighlight {
                title: "Crisp DPI border alignment & Compact spacing",
                detail: "Pixel-snaps card fills to notched strokes for sharp 1px lines at 125%/150% DPI and reserves clean descender clearance in 2×2 Compact mode.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.6.1",
        date: "December 2026",
        summary: "In-app What's New highlights modal and signed pre-update release summaries",
        highlights: &[
            ReleaseHighlight {
                title: "Post-update What's New highlights",
                detail: "Automatically shows a clean offline summary of what changed after updating, with one-click access to the full GitHub release notes.",
            },
            ReleaseHighlight {
                title: "Re-open anytime from Settings or Ctrl+K",
                detail: "Click What's new in Settings → System → App updates or search What's new in the Command Palette whenever you want a refresher.",
            },
            ReleaseHighlight {
                title: "Signed pre-update release summaries",
                detail: "Update banners now include a verified one-line summary of what's in the next release before you click Update & restart.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.6.0",
        date: "December 2026",
        summary: "Dictation Only mode, live voice previews, Wispr keycaps, and (?) hover help",
        highlights: &[
            ReleaseHighlight {
                title: "Dictation Only mode & quiet launch",
                detail: "Switch anytime between focused dictation and Full Workspace without losing data, or start minimized in the system tray.",
            },
            ReleaseHighlight {
                title: "Voice picker & live voice previews",
                detail: "Compare Windows SAPI, ElevenLabs, and Gemini Live voices right inside the dropdown with instant Play/Stop previews.",
            },
            ReleaseHighlight {
                title: "Wispr-style keycaps & (?) hover help",
                detail: "Every shortcut renders individual rounded keycaps with vector arrows and Win icons, plus uncluttered single-line labels with hoverable (?) tips.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.5.7",
        date: "December 2026",
        summary: "Warm persistent Whisper server, Voice & AI benchmarks, and leaner history",
        highlights: &[
            ReleaseHighlight {
                title: "Fast persistent local Whisper server",
                detail: "Keeps a dedicated local whisper-server warm on 127.0.0.1 with fixed context and automatic cleanup so Whisper dictations return in seconds.",
            },
            ReleaseHighlight {
                title: "Voice & AI benchmarks",
                detail: "Compare speech and local cleanup models side by side directly inside Voice & AI settings.",
            },
            ReleaseHighlight {
                title: "Leaner history icon storage",
                detail: "Deduplicates captured app icons into app-icons.json instead of repeating image bytes on every history row.",
            },
        ],
    },
    ReleaseEntry {
        version: "1.5.6",
        date: "December 2026",
        summary: "Tighten punctuation accuracy and stale clipboard recovery fixes",
        highlights: &[
            ReleaseHighlight {
                title: "Tighten comma-break accuracy",
                detail: "Preserves natural clauses and avoids unwanted comma splits during AI cleanup.",
            },
            ReleaseHighlight {
                title: "Stale clipboard recovery fixes",
                detail: "Reconciles untouched pending recovery entries automatically so one missed paste never blocks future dictations.",
            },
        ],
    },
];

#[allow(dead_code)]
pub fn for_version(version: &str) -> Option<&'static ReleaseEntry> {
    let clean = version.trim().trim_start_matches('v');
    RELEASES.iter().find(|r| r.version == clean)
}

#[allow(dead_code)]
pub fn current() -> &'static ReleaseEntry {
    for_version(env!("CARGO_PKG_VERSION")).unwrap_or(&RELEASES[0])
}

#[allow(dead_code)]
pub fn has_release_walkthrough(version: &str) -> bool {
    let clean = version.trim().trim_start_matches('v');
    matches!(clean, "1.32.0" | "1.31.2" | "1.31.1" | "1.31.0" | "1.30.0" | "1.29.1" | "1.29.0" | "1.28.0" | "1.27.3" | "1.27.2" | "1.27.1" | "1.27.0" | "1.26.1" | "1.26.0" | "1.25.0" | "1.24.1" | "1.24.0" | "1.23.1" | "1.23.0" | "1.22.1" | "1.22.0" | "1.21.0" | "1.20.2" | "1.20.1" | "1.20.0" | "1.19.1" | "1.19.0" | "1.18.0" | "1.17.1" | "1.17.0" | "1.16.0" | "1.15.0" | "1.14.4" | "1.14.3")
}

#[allow(dead_code)]
pub fn spotlight_for(version: &str, idx: usize) -> HighlightSpotlight {
    let clean = version.trim().trim_start_matches('v');
    match (clean, idx) {
        ("1.32.0", 0) => HighlightSpotlight {
            visual: if ON_MAC { HighlightVisual::MacPermissions } else { HighlightVisual::SpeechRepair },
            cta_label: if ON_MAC { "Show Mac permissions" } else { "Show speech models" },
            target: HighlightTarget::Feature(V1320_TARGET),
        },
        ("1.32.0", 1) => HighlightSpotlight {
            visual: if ON_MAC { HighlightVisual::KeepsPermissions } else { HighlightVisual::AsksLess },
            cta_label: if ON_MAC { "Show Mac permissions" } else { "Show voice settings" },
            target: HighlightTarget::Feature(V1320_TARGET),
        },
        ("1.31.2", 0) => HighlightSpotlight {
            visual: HighlightVisual::KeepsLike,
            cta_label: "Show cleanup settings",
            target: HighlightTarget::Feature("settings.local_ai"),
        },
        ("1.31.2", 1) => HighlightSpotlight {
            visual: HighlightVisual::HonestScores,
            cta_label: "Show AI models",
            target: HighlightTarget::Feature("settings.local_ai"),
        },
        ("1.31.1", 0) => HighlightSpotlight {
            visual: HighlightVisual::KeepsEr,
            cta_label: "Show voice settings",
            target: HighlightTarget::Feature("settings.voice_recognition"),
        },
        ("1.31.0", 0) => HighlightSpotlight {
            visual: HighlightVisual::DownloadCarriesOn,
            cta_label: "Show speech models",
            target: HighlightTarget::Feature("settings.voice_recognition"),
        },
        ("1.31.0", 1) => HighlightSpotlight {
            visual: HighlightVisual::SpeechSetup,
            cta_label: "Show voice settings",
            target: HighlightTarget::Feature("settings.voice_recognition"),
        },
        ("1.31.0", 2) => HighlightSpotlight {
            visual: HighlightVisual::OwnScript,
            cta_label: "Show voice settings",
            target: HighlightTarget::Feature("settings.voice_recognition"),
        },
        ("1.30.0", 0) => HighlightSpotlight {
            visual: HighlightVisual::SpeechPicks,
            cta_label: "Show speech models",
            target: HighlightTarget::Feature("settings.voice_recognition"),
        },
        ("1.30.0", 1) => HighlightSpotlight {
            visual: HighlightVisual::ScheduledTime,
            cta_label: "Show voice settings",
            target: HighlightTarget::Feature("settings.voice_recognition"),
        },
        ("1.30.0", 2) => HighlightSpotlight {
            visual: HighlightVisual::AppUpdates,
            cta_label: "Show update settings",
            target: HighlightTarget::Feature("settings.updates"),
        },
        ("1.29.1", 0) => HighlightSpotlight {
            visual: HighlightVisual::RulesKeptGapsFilled,
            cta_label: "Open Prompt Lab",
            target: HighlightTarget::Feature("lab.engineer"),
        },
        ("1.29.0", 0) => HighlightSpotlight {
            visual: HighlightVisual::NewPages,
            cta_label: "Choose a style",
            target: HighlightTarget::Feature("settings.look"),
        },
        ("1.29.0", 1) => HighlightSpotlight {
            visual: HighlightVisual::MicAndPasteSounds,
            cta_label: "Show the styles",
            target: HighlightTarget::Feature("settings.look"),
        },
        ("1.28.0", 0) => HighlightSpotlight {
            visual: HighlightVisual::ThreeStyles,
            cta_label: "Choose a style",
            target: HighlightTarget::Feature("settings.look"),
        },
        ("1.28.0", 1) => HighlightSpotlight {
            visual: HighlightVisual::WholeMeeting,
            cta_label: "Open Meetings",
            target: HighlightTarget::Feature("meetings.record"),
        },
        ("1.28.0", 2) => HighlightSpotlight {
            visual: HighlightVisual::AskScreenSendsLast,
            cta_label: "Show assistant engine",
            target: HighlightTarget::Feature("settings.assistant_engine"),
        },
        ("1.27.3", 0) => HighlightSpotlight {
            visual: HighlightVisual::AppUpdates,
            cta_label: "Open Voice & AI",
            target: HighlightTarget::Feature("settings.voice_recognition"),
        },
        ("1.27.3", 1) => HighlightSpotlight {
            visual: HighlightVisual::VocabTriage,
            cta_label: "Open Dictionary & Snippets",
            target: HighlightTarget::Feature("dictionary.add"),
        },
        ("1.27.2", 0) => HighlightSpotlight {
            visual: HighlightVisual::SettingsShaderJewels,
            cta_label: "Show themes",
            target: HighlightTarget::Feature("settings.theme_deck"),
        },
        ("1.27.2", 1) => HighlightSpotlight {
            visual: HighlightVisual::AppUpdates,
            cta_label: "Show updates",
            target: HighlightTarget::Feature("settings.updates"),
        },
        ("1.27.1", 0) => HighlightSpotlight {
            visual: HighlightVisual::DictationKeys,
            cta_label: "Show single-key setup",
            target: HighlightTarget::Feature(PRIMARY_SHORTCUT_TARGET),
        },
        ("1.27.1", 1) => HighlightSpotlight {
            visual: HighlightVisual::CompactLantern,
            cta_label: "Open Capture options",
            target: HighlightTarget::Feature("home.options"),
        },
        ("1.27.0", 2) | ("1.26.1", 0) => HighlightSpotlight {
            visual: HighlightVisual::PasteRecovery,
            cta_label: "Open Lantern options",
            target: HighlightTarget::Feature("home.options"),
        },
        ("1.27.0" | "1.26.0", 0) => HighlightSpotlight {
            visual: HighlightVisual::DictationKeys,
            cta_label: "Show Smart taps",
            target: HighlightTarget::Feature(PRIMARY_SHORTCUT_TARGET),
        },
        ("1.27.0", 1) => HighlightSpotlight {
            visual: HighlightVisual::AppUpdates,
            cta_label: "Show updates",
            target: HighlightTarget::Feature("settings.updates"),
        },
        ("1.27.0", 3) => HighlightSpotlight {
            visual: HighlightVisual::PromptLabFooterAndAi,
            cta_label: "Open Prompt Lab",
            target: HighlightTarget::Feature("lab.engineer"),
        },
        ("1.26.0", 1) | ("1.25.0", 0) => HighlightSpotlight {
            visual: HighlightVisual::MeetingsAdaptiveReader,
            cta_label: "Open Meetings",
            target: HighlightTarget::Feature("meetings.reader"),
        },
        ("1.25.0", 1) => HighlightSpotlight {
            visual: HighlightVisual::UnifiedTasksDueAndUndo,
            cta_label: "Open Tasks",
            target: HighlightTarget::Feature("tasks.add"),
        },
        ("1.26.0" | "1.25.0", 2) => HighlightSpotlight {
            visual: HighlightVisual::McpTest,
            cta_label: "Open Integrations",
            target: HighlightTarget::Feature("settings.integrations"),
        },
        ("1.24.1", 0) => HighlightSpotlight {
            visual: HighlightVisual::InsightsAndPrivateAskScreen,
            cta_label: "Open History",
            target: HighlightTarget::Feature("insights.history"),
        },
        ("1.24.1", 1) => HighlightSpotlight {
            visual: HighlightVisual::SettingsCompactHeaderAndSearch,
            cta_label: "Open Help & Tour",
            target: HighlightTarget::Feature("sidebar.checklist"),
        },
        ("1.24.1", 2) => HighlightSpotlight {
            visual: HighlightVisual::CompactLantern,
            cta_label: "Show Options",
            target: HighlightTarget::Feature("home.options"),
        },
        ("1.24.0", 0) => HighlightSpotlight {
            visual: HighlightVisual::SettingsCompactHeaderAndSearch,
            cta_label: "Show Options",
            target: HighlightTarget::Feature("home.options"),
        },
        ("1.24.0", 1) => HighlightSpotlight {
            visual: HighlightVisual::SettingsInPageDrillDowns,
            cta_label: "Show AI models",
            target: HighlightTarget::Feature("settings.local_ai"),
        },
        ("1.24.0", 2) => HighlightSpotlight {
            visual: HighlightVisual::SettingsCompactHeaderAndSearch,
            cta_label: "Show App Preferences",
            target: HighlightTarget::Feature("settings.header"),
        },
        ("1.20.2", 1) => HighlightSpotlight {
            visual: HighlightVisual::UpdateLibrary,
            cta_label: "Show library button",
            target: HighlightTarget::Feature("settings.update_library"),
        },
        ("1.20.1", 0) => HighlightSpotlight {
            visual: HighlightVisual::CompactLantern,
            cta_label: "Show floating card",
            target: HighlightTarget::Feature("settings.floating_card"),
        },
        ("1.20.1", 1) => HighlightSpotlight {
            visual: HighlightVisual::ClassicDodge,
            cta_label: "Show classic dodge",
            target: HighlightTarget::Feature("settings.lantern_dodge"),
        },
        ("1.20.0", 0) | ("1.19.1", 0 | 1) => HighlightSpotlight {
            visual: if clean == "1.20.0" { HighlightVisual::LanternChase } else { HighlightVisual::LanternControls },
            cta_label: "Show floating card",
            target: HighlightTarget::Feature("settings.floating_card"),
        },
        ("1.20.0", 1) => HighlightSpotlight {
            visual: HighlightVisual::AssistantDelay,
            cta_label: "Set reply delay",
            target: HighlightTarget::Feature("settings.reply_delay"),
        },
        ("1.23.1" | "1.23.0", 1) | ("1.21.0" | "1.20.2" | "1.19.0", 0) => HighlightSpotlight {
            visual: HighlightVisual::DictationKeys,
            cta_label: "Show shortcuts",
            target: HighlightTarget::Feature("settings.dictation_keys"),
        },
        ("1.19.0", 1) => HighlightSpotlight {
            visual: HighlightVisual::LiveSetup,
            cta_label: "Show setup",
            target: HighlightTarget::Feature("settings.live_setup"),
        },
        ("1.23.1" | "1.23.0", 0) | ("1.18.0", 0) => HighlightSpotlight {
            visual: HighlightVisual::SettingsShaderJewels,
            cta_label: "Show themes",
            target: HighlightTarget::Feature("settings.theme_deck"),
        },
        ("1.23.1" | "1.23.0", 2) | ("1.22.1", 0) | ("1.22.0", 0) | ("1.18.0", 1) => HighlightSpotlight {
            visual: HighlightVisual::AppUpdates,
            cta_label: "Show updates",
            target: HighlightTarget::Feature("settings.updates"),
        },
        ("1.18.0", 2) => HighlightSpotlight {
            visual: HighlightVisual::McpTest,
            cta_label: "Show MCP test",
            target: HighlightTarget::Feature("settings.mcp_test"),
        },
        ("1.21.0", 1) | ("1.17.1" | "1.17.0", 0) => HighlightSpotlight {
            visual: HighlightVisual::ScratchpadSplitAndVoice,
            cta_label: "Open Scratchpad",
            target: HighlightTarget::Feature("scratchpad.dictate"),
        },
        ("1.17.1" | "1.17.0", 1) => HighlightSpotlight {
            visual: HighlightVisual::UnifiedTasksDueAndUndo,
            cta_label: "Open Tasks",
            target: HighlightTarget::Feature("tasks.add"),
        },
        ("1.22.1", 1) | ("1.22.0", 1) | ("1.17.1" | "1.17.0", 2) => HighlightSpotlight {
            visual: HighlightVisual::InsightsAndPrivateAskScreen,
            cta_label: "Open History",
            target: HighlightTarget::Feature("insights.history"),
        },
        ("1.17.1", 3) => HighlightSpotlight {
            visual: HighlightVisual::SettingsShaderJewels,
            cta_label: "Show themes",
            target: HighlightTarget::Feature("settings.theme_deck"),
        },
        ("1.16.0", 0) => HighlightSpotlight {
            visual: HighlightVisual::MeetingsAdaptiveReader,
            cta_label: "Show reader",
            target: HighlightTarget::Feature("meetings.reader"),
        },
        ("1.16.0", 1) => HighlightSpotlight {
            visual: HighlightVisual::MeetingsLiveNotepadStudio,
            cta_label: "Show recording",
            target: HighlightTarget::Feature("meetings.record"),
        },
        ("1.16.0", 2) => HighlightSpotlight {
            visual: HighlightVisual::MeetingsStrictCallDetect,
            cta_label: "Show call detection",
            target: HighlightTarget::Feature("settings.calls"),
        },
        ("1.15.0", 0) => HighlightSpotlight {
            visual: HighlightVisual::SettingsCompactHeaderAndSearch,
            cta_label: "Show search",
            target: HighlightTarget::Feature("settings.header"),
        },
        ("1.15.0", 1) => HighlightSpotlight {
            visual: HighlightVisual::SettingsInPageDrillDowns,
            cta_label: "Show AI model",
            target: HighlightTarget::Feature("settings.local_ai"),
        },
        ("1.15.0", 2) => HighlightSpotlight {
            visual: HighlightVisual::SettingsShaderJewels,
            cta_label: "Show themes",
            target: HighlightTarget::Feature("settings.theme_deck"),
        },
        ("1.14.4" | "1.14.3", 0) => HighlightSpotlight {
            visual: HighlightVisual::PromptLabFooterAndAi,
            cta_label: "Show prompt actions",
            target: HighlightTarget::Feature("lab.engineer"),
        },
        ("1.14.4" | "1.14.3", 1) => HighlightSpotlight {
            visual: HighlightVisual::PromptLabVoiceAndRecovery,
            cta_label: "Show draft menu",
            target: HighlightTarget::Feature("lab.more"),
        },
        ("1.14.4" | "1.14.3", 2) => HighlightSpotlight {
            visual: HighlightVisual::PromptLabFocusAndSafety,
            cta_label: "Show Draft",
            target: HighlightTarget::Feature("lab.draft"),
        },
        // These two earlier releases have interactive slides but no guided tour.
        ("1.12.1" | "1.12.0", 0) => HighlightSpotlight {
            visual: HighlightVisual::InsightsDrillDown,
            cta_label: "Try it in Insights",
            target: HighlightTarget::InsightsOverview,
        },
        ("1.12.1" | "1.12.0", 1) => HighlightSpotlight {
            visual: HighlightVisual::VocabTriage,
            cta_label: "Review words now",
            target: HighlightTarget::InsightsVocabulary,
        },
        ("1.12.1" | "1.12.0", 2) => HighlightSpotlight {
            visual: HighlightVisual::StorageAndContrast,
            cta_label: "Show themes",
            target: HighlightTarget::SettingsAppearance,
        },
        _ => HighlightSpotlight {
            visual: HighlightVisual::Generic,
            cta_label: "",
            target: HighlightTarget::None,
        },
    }
}

#[allow(dead_code)]
pub fn release_url(version: &str) -> String {
    let clean = version.trim().trim_start_matches('v');
    format!("https://github.com/Sczitzo/draftr/releases/tag/v{clean}")
}

#[allow(dead_code)]
pub fn should_show_whats_new(
    is_fresh_install: bool,
    after_update: bool,
    last_seen_version: &str,
    current_version: &str,
) -> bool {
    if after_update {
        return true;
    }
    if is_fresh_install {
        return false;
    }
    last_seen_version.trim() != current_version.trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_version_has_valid_release_notes_and_bounded_summary() {
        let cur = for_version(env!("CARGO_PKG_VERSION"))
            .expect("RELEASES must include the current package version");
        assert_eq!(cur.version, current().version);

        for entry in RELEASES {
            assert!(!entry.highlights.is_empty(), "empty highlights for {}", entry.version);
            assert!(!entry.summary.trim().is_empty(), "empty summary for {}", entry.version);
            assert!(
                entry.summary.chars().count() <= 160,
                "summary for {} exceeds 160 chars",
                entry.version
            );
            assert!(
                !entry.summary.chars().any(|c| c.is_control()),
                "summary for {} contains control chars",
                entry.version
            );
            let url = release_url(entry.version);
            assert!(
                url.starts_with("https://github.com/Sczitzo/draftr/releases/tag/v"),
                "unexpected release URL: {url}"
            );
        }
    }

    #[test]
    fn archived_shortcuts_never_display_unrelated_vocabulary_or_theme_demos() {
        for version in ["1.14.2", "1.13.1"] {
            let old = spotlight_for(version, 1);
            assert_eq!(old.visual, HighlightVisual::Generic);
            assert_eq!(old.target, HighlightTarget::None);
        }
        assert_eq!(spotlight_for("1.19.1", 0).visual, HighlightVisual::LanternControls);
        assert_eq!(spotlight_for("1.20.0", 0).visual, HighlightVisual::LanternChase);
        assert_eq!(spotlight_for("1.20.0", 1).visual, HighlightVisual::AssistantDelay);
    }

    #[test]
    fn whats_new_trigger_handles_fresh_upgrade_and_after_update() {
        // Fresh installs skip What's New even when last_seen_version is empty.
        assert!(!should_show_whats_new(true, false, "", "1.6.0"));
        // Existing users who already dismissed this version stay quiet.
        assert!(!should_show_whats_new(false, false, "1.6.0", "1.6.0"));
        // Existing users upgrading from an older version (or pre-v1.6.0 with "") see it.
        assert!(should_show_whats_new(false, false, "1.5.7", "1.6.0"));
        assert!(should_show_whats_new(false, false, "", "1.6.0"));
        // Explicit --after-update relaunch always shows What's New.
        assert!(should_show_whats_new(false, true, "1.6.0", "1.6.0"));
        assert!(should_show_whats_new(true, true, "", "1.6.0"));
    }

    #[test]
    fn current_version_has_custom_visuals_and_walkthrough() {
        let cur = current();
        for (idx, item) in cur.highlights.iter().enumerate() {
            let sp = spotlight_for(cur.version, idx);
            assert_ne!(
                sp.visual,
                HighlightVisual::Generic,
                "slide {idx} ({}) for v{} must use a bespoke animated visual",
                item.title,
                cur.version
            );
            assert_ne!(
                sp.target,
                HighlightTarget::None,
                "slide {idx} ({}) for v{} must link to a real app target",
                item.title,
                cur.version
            );
            assert!(
                !sp.cta_label.trim().is_empty(),
                "slide {idx} for v{} must set a non-empty cta_label",
                cur.version
            );
        }
        assert!(
            has_release_walkthrough(cur.version),
            "v{} must ship an interactive release walkthrough",
            cur.version
        );
    }
}
