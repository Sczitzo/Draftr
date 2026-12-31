//! Settings as drawn for the two redesigns: every setting is there, each does its job, a search or a
//! link lands on it, and nothing overlaps in any window.
use super::look_home_tests::{Seen, Stage, LOOKS, WINDOWS};
use super::*;
use crate::look_style::{Look, LookPages, LookShade};
use crate::storage::{LocalAiBackend, SpeechChoice, Style};
use crate::theme::{LayoutId, ThemeId};
use crate::ui::settings::page;
use crate::ui::{AssistantTtsBackend, SettingsSection};
use eframe::egui::{Event, Key, Modifiers};

type Window = (LayoutId, bool, f32, f32);

const WIDE: Window = WINDOWS[0];
const SMALL: Window = WINDOWS[5];
const ONLY: Window = WINDOWS[7];

/// An app with everything on, so every row has something to show.
fn settings(label: &str) -> (std::path::PathBuf, DraftrApp) {
    let path = close_policy_tests::test_profile(label);
    let mut app = close_policy_tests::make_test_app(&path);
    app.mics = vec!["Desk Microphone".into(), "Headset (USB)".into()];
    app.settings.microphone = String::new();
    app.settings.cloud_enabled = true;
    app.settings.sounds = true;
    app.settings.style = Style::Clean;
    app.settings.floating_card = true;
    app.settings.auto_pause_media = true;
    app.settings.assistant_speak_reply = true;
    app.settings.assistant_provider = PromptProvider::Anthropic;
    app.settings.assistant_live_mode = false;
    app.settings.vibe_coding_enabled = true;
    app.settings.vibe_coding_roots = vec![r"C:\dev\my-project".into()];
    app.settings.toolbox_enabled = true;
    app.settings.toolbox_file_path = r"C:\dev\toolbox.md".into();
    app.cached_api_keys = (true, false, false);
    app.models = vec!["qwen3.5:4b".into()];
    app.ollama_available = true;
    (path, app)
}

fn key(key: Key) -> Event {
    Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }
}

fn words(seen: &Seen) -> String {
    seen.texts.iter().map(|t| t.0.trim()).collect::<Vec<_>>().join(" ")
}

fn esc(stage: &Stage, app: &mut DraftrApp) {
    let _ = stage.ctx.run(egui::RawInput { events: vec![key(Key::Escape)], ..Default::default() }, |ctx| app.shortcuts(ctx));
    stage.run(app, vec![]);
}

/// Does what the app does with a click.
fn go(stage: &Stage, app: &mut DraftrApp, does: Vec<UiAction>) -> String {
    app.handle_actions(&stage.ctx, does);
    app.toast = None;
    stage.run(app, vec![]);
    words(&stage.run(app, vec![]))
}

fn show(stage: &Stage, app: &mut DraftrApp, id: &'static str) -> String {
    go(stage, app, vec![UiAction::ShowSetting(id)])
}

/// Opens Settings on a tall page, so nothing has to scroll into view first.
fn open(app: &mut DraftrApp, look: Look, window: Window) -> Stage {
    let mut stage = Stage::at(app, look, window, Page::Settings);
    stage.size.y = 6000.0;
    go(&stage, app, vec![UiAction::GoPage(Page::Settings)]);
    stage
}

#[track_caller]
fn has(does: &[UiAction], right: impl Fn(&UiAction) -> bool, at: &str) {
    assert!(does.iter().any(right), "{at} did not do its job. It did: {does:?}");
}

#[test]
fn every_setting_can_be_shown_and_found_by_its_name() {
    let (path, mut app) = settings("look-settings-find");
    let all: Vec<_> = page::places(false).collect();
    assert_eq!(all.len(), all.iter().map(|p| p.0).collect::<std::collections::BTreeSet<_>>().len(), "two settings have the same id");
    app.dictate_ui.permissions = crate::permissions::demo("fine").filter(|_| crate::permissions::ON_MAC);
    let mut wrong = Vec::new();
    for look in LOOKS {
        for window in [WIDE, SMALL, ONLY] {
            app.settings.dictation_only = window.1;
            let mut stage = open(&mut app, look, window);
            for (id, title, group) in page::places(window.1) {
                let at = format!("{look:?} {window:?}: {id}");
                stage.size.y = window.3;
                app.handle_actions(&stage.ctx, vec![UiAction::GoPage(Page::Dictate), UiAction::ShowSetting(id)]);
                app.toast = None;
                for _ in 0..12 {
                    stage.run(&mut app, vec![]);
                }
                let seen = words(&stage.run(&mut app, vec![]));
                assert_eq!(app.page, Page::Settings, "{at}");
                let shown = match id {
                    "models" => "Claude model",
                    "coding" => "Spell code file names",
                    "toolbox" => "Use my toolbox file",
                    "tidy" => "Tidy my words inside",
                    "floating-bar" => "Show the floating bar",
                    "memory" => "Graphics memory I use",
                    "links" => "Open draftr:// links",
                    "updates" => "Draftr 1.",
                    "command-line" => "ommand line",
                    "permissions" => "Talk key and pasting",
                    _ => title,
                };
                if !seen.contains(shown) {
                    wrong.push(format!("{at}: {shown} is not on screen: {seen}"));
                }

                // The search shows the setting itself.
                stage.size.y = 6000.0;
                go(&stage, &mut app, vec![UiAction::GoPage(Page::Settings)]);
                app.settings_ui.filter = title.to_owned();
                let seen = words(&stage.run(&mut app, vec![]));
                assert!(seen.contains(" right here."), "{at}: {seen}");
                assert!(seen.contains(group), "{at}: {group} is not in {seen}");
            }
        }
    }
    // Help opens these too, and some only show in a search.
    app.settings.dictation_only = false;
    for look in LOOKS {
        for window in [WIDE, SMALL] {
            let stage = open(&mut app, look, window);
            let all: Vec<_> = page::matching("", false).collect();
            assert!(all.len() > page::places(false).count(), "some only show in a search");
            for (id, title, _) in all.into_iter().filter(|m| !page::places(false).any(|p| p.0 == m.0)) {
                app.handle_actions(&stage.ctx, vec![UiAction::GoPage(Page::Help)]);
                if !show(&stage, &mut app, id).contains(title) {
                    wrong.push(format!("{look:?} {window:?}: {id} opens, but {title} is not there"));
                }
                go(&stage, &mut app, vec![UiAction::GoPage(Page::Settings)]);
                stage.click(&mut app, "Find a setting");
                app.settings_ui.filter = title.to_owned();
                stage.run(&mut app, vec![key(Key::Enter)]);
                stage.run(&mut app, vec![]);
                if !words(&stage.run(&mut app, vec![])).contains(title) {
                    wrong.push(format!("{look:?} {window:?}: Enter on {title} goes somewhere without it"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn every_switch_and_choice_does_its_job() {
    let (path, mut app) = settings("look-settings-does");
    type Case = (&'static str, &'static str, fn(&UiAction) -> bool);
    let cases: &[Case] = &[
        // Look
        ("light", "Day or night: Day", |a| matches!(a, UiAction::SetLookShade(LookShade::Day))),
        ("light", "Day or night: High contrast", |a| matches!(a, UiAction::SetHighContrast(true))),
        ("style", "Original", |a| matches!(a, UiAction::SetLook(Look::Original))),
        ("style", "Pages: Classic", |a| matches!(a, UiAction::SetLookPages(LookPages::Classic))),
        ("fold-menu", "Keep the left menu folded", |a| matches!(a, UiAction::SetSidebarCollapsed(_))),
        ("animation", "Previous voice animation", |a| matches!(a, UiAction::SetLanternStyle(_))),
        ("animation", "Next voice animation", |a| matches!(a, UiAction::SetLanternStyle(_))),
        // Sound
        ("sounds", "Sounds", |a| matches!(a, UiAction::SetSounds(false))),
        // Talking
        ("microphone", "Look for microphones again", |a| matches!(a, UiAction::RefreshMics)),
        ("microphone", "Check my microphone", |a| matches!(a, UiAction::MicQuizOpen)),
        ("destination", "Where my words go: My Prompt Lab draft", |a| matches!(a, UiAction::SetDestination(Destination::Workspace))),
        ("quiet", "Quiet Mode", |a| matches!(a, UiAction::SetQuietMode(_))),
        ("floating-bar", "Show the floating bar", |a| matches!(a, UiAction::SetFloatingCard(false))),
        ("floating-bar", "Move out of the way", |a| matches!(a, UiAction::SetLanternDodge(_))),
        ("clipboard", "Put my old copy back", |a| matches!(a, UiAction::SetRestoreClipboard(_))),
        ("live-words", "Show words while I talk", |a| matches!(a, UiAction::SetLivePreview(_))),
        ("queue", "Talk again right away", |a| matches!(a, UiAction::SetStackedMessages(_))),
        ("music", "Pause my music while I talk", |a| matches!(a, UiAction::SetAutoPauseMedia(false))),
        ("music", "Start it again after", |a| matches!(a, UiAction::SetAutoResumeMedia(_))),
        ("learn", "Learn from my fixes", |a| matches!(a, UiAction::SetAutoLearnEdits(_))),
        // Shortcuts
        ("talk-key", "Change the talk key", |a| matches!(a, UiAction::OpenHotkeyPicker)),
        // Privacy, and App and updates
        ("screen-sharing", "Hide me from screen sharing", |a| matches!(a, UiAction::SetExcludeFromCapture(_))),
        ("dictation-only", "Dictation Only", |a| matches!(a, UiAction::SetDictationOnly(true))),
        ("updates", "Check now", |a| matches!(a, UiAction::CheckAppUpdates)),
        ("updates", "What's new", |a| matches!(a, UiAction::OpenWhatsNew)),
        ("updates", "Earlier versions", |a| matches!(a, UiAction::OpenUpdateLibrary)),
        ("auto-updates", "Look for updates when I start", |a| matches!(a, UiAction::SetAutoCheckUpdates(_))),
        ("start-hidden", "Start hidden", |a| matches!(a, UiAction::SetStartMinimizedToTray(_))),
        ("summary", "Copy a problem summary", |a| matches!(a, UiAction::CopyDiagnosticsReport)),
        ("summary", "Report a problem", |a| matches!(a, UiAction::OpenBugReport)),
        ("summary", "Leave a comment", |a| matches!(a, UiAction::FocusHelpFeedback)),
        // Speech and AI
        ("tidy", "Tidy my words inside Draftr", |a| matches!(a, UiAction::SetCleanup(_))),
        ("rewording", "How much I change: Tighten", |a| matches!(a, UiAction::SetStyle(Style::Tighten))),
        ("writing", "Open writing preferences", |a| matches!(a, UiAction::GoPage(Page::Style))),
        ("words", "Open words and snippets", |a| matches!(a, UiAction::GoPage(Page::Dictionary))),
        ("tests", "Test all that tidy", |a| matches!(a, UiAction::StartBenchmark)),
        ("tests", "Test: qwen3.5:4b", |a| matches!(a, UiAction::StartOllamaBenchmark(m) if m == "qwen3.5:4b")),
        // Ask Screen
        ("looks", "What I look at: The whole screen", |a| matches!(a, UiAction::SetAssistantCaptureFullScreen(true))),
        ("read", "Read answers aloud", |a| matches!(a, UiAction::SetAssistantSpeakReply(false))),
        ("voice", "Voice: Zonos", |a| matches!(a, UiAction::SetAssistantTtsBackend(AssistantTtsBackend::Zonos))),
        ("voice", "Voice: ElevenLabs", |a| matches!(a, UiAction::SetAssistantTtsBackend(AssistantTtsBackend::ElevenLabs))),
        // Paid AI
        ("cloud", "Allow paid AI", |a| matches!(a, UiAction::SetCloudEnabled(false))),
        ("keys", "Look for keys again", |a| matches!(a, UiAction::RefreshApiKeys)),
        // Connections
        ("agents", "Copy the setup for Claude", |a| matches!(a, UiAction::CopyMcpConfig(id) if id.contains("claude"))),
        ("agent-test", "Test the connection", |a| matches!(a, UiAction::TestMcpHandshake)),
        ("agent-changes", "Let agents make changes", |a| matches!(a, UiAction::SetMcpAllowWrites(_))),
        ("calls", "Tell me when a call starts", |a| matches!(a, UiAction::SetCallAutoDetect(_))),
        ("coding", "Spell code file names while I dictate", |a| matches!(a, UiAction::SetVibeCodingEnabled(false))),
        ("coding", "Browse for the project folder", |a| matches!(a, UiAction::BrowseVibeCodingRoot)),
        ("coding", r"Remove C:\dev\my-project", |a| matches!(a, UiAction::RemoveVibeCodingRoot(0))),
        ("coding", "Learn the names again", |a| matches!(a, UiAction::RefreshVibeIndex)),
        ("toolbox", "Use my toolbox file", |a| matches!(a, UiAction::SetToolboxEnabled(false))),
        ("toolbox", "Browse for the toolbox file", |a| matches!(a, UiAction::BrowseToolboxFile)),
        ("toolbox", "Make a starter toolbox file", |a| matches!(a, UiAction::CreateStarterToolboxFile)),
        ("toolbox", "Read the toolbox file again", |a| matches!(a, UiAction::RefreshToolboxIndex)),
        ("toolbox", "Stop using this toolbox file", |a| matches!(a, UiAction::ClearToolboxFilePath)),
        ("command-line", "Copy: where it is", |a| matches!(a, UiAction::CopyText(..))),
        ("links", "Open draftr:// links", |a| matches!(a, UiAction::SetDeeplinkRegistered(true))),
        ("links", "Try the Insights link", |a| matches!(a, UiAction::TestDeeplink(l) if l == "draftr://page/insights")),
        ("links", "Try the tour link", |a| matches!(a, UiAction::TestDeeplink(l) if l == "draftr://tour/start")),
    ];
    let mut wrong = Vec::new();
    for look in LOOKS {
        for window in [WIDE, SMALL] {
            let stage = open(&mut app, look, window);
            for (id, name, right) in cases {
                show(&stage, &mut app, id);
                let does = stage.click(&mut app, name);
                if !does.iter().any(right) {
                    wrong.push(format!("{look:?} {window:?}: {id}, {name} did {does:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn every_dropdown_picks_what_you_point_at() {
    let (path, mut app) = settings("look-settings-drop");
    app.settings.cloud_enabled = true;
    app.settings.speech_language = "fr".into();
    app.settings_ui.windows_voices = vec![crate::tts::WindowsVoiceInfo { id: "zira".into(), name: "Microsoft Zira".into() }];
    type Case = (&'static str, &'static str, &'static str, fn(&UiAction) -> bool);
    let cases: &[Case] = &[
        ("microphone", "Microphone", "Headset (USB)", |a| matches!(a, UiAction::SetMicrophone(m) if m == "Headset (USB)")),
        ("command-key", "Command Mode key", "Right Shift", |a| matches!(a, UiAction::SetCommandHotkey(Some(_)))),
        ("ask-key", "Ask Screen key", "Right Shift", |a| matches!(a, UiAction::SetAssistantHotkey(Some(_)))),
        ("animation", "Voice animation", "Phyllotaxis Golden Spiral", |a| matches!(a, UiAction::SetLanternStyle(_))),
        ("language", "Language I speak", "Spanish", |a| matches!(a, UiAction::SetSpeechLanguage(l) if l == "es")),
        ("memory", "Let go when idle", "After 5 minutes", |a| matches!(a, UiAction::SetLocalAiIdleUnloadSecs(300))),
        ("program", "Speech program", SpeechChoice::WhisperCli.label(), |a| matches!(a, UiAction::SetSpeechEngine(SpeechChoice::WhisperCli))),
        ("answers", "Who answers", "Gemini Live, talks back", |a| matches!(a, UiAction::SetAssistantEngine { provider: PromptProvider::Gemini, live_mode: true })),
        ("answers", "Who answers", "This PC, with Ollama", |a| matches!(a, UiAction::SetAssistantEngine { provider: PromptProvider::Local, live_mode: false })),
        ("hide", "Hide the answer after", "4 seconds", |a| matches!(a, UiAction::SetAssistantLanternSeconds(4))),
    ];
    for look in LOOKS {
        for window in [WIDE, SMALL] {
            let stage = open(&mut app, look, window);
            for (id, name, pick, right) in cases {
                show(&stage, &mut app, id);
                stage.click(&mut app, name);
                let does = stage.click(&mut app, pick);
                has(&does, right, &format!("{look:?} {window:?}: {id}, {pick}"));
            }
            // A company's model, from the list or by its name.
            show(&stage, &mut app, "models");
            stage.click(&mut app, "Claude model");
            let other = crate::storage::CLAUDE_MODEL_PRESETS.iter().find(|m| m.0 != app.settings.claude_model).unwrap();
            let does = stage.click(&mut app, other.1);
            has(&does, |a| matches!(a, UiAction::SetClaudeModel(id) if id == other.0), "a Claude model");
            has(&does, |a| matches!(a, UiAction::FlushClaudeModel), "a Claude model is kept");
            stage.click(&mut app, "OpenAI model");
            stage.click(&mut app, "Another one");
            stage.click(&mut app, "OpenAI model, by name");
            let does = stage.run(&mut app, vec![Event::Text("x".into())]).actions;
            has(&does, |a| matches!(a, UiAction::SetOpenAiModel(id) if id.contains('x')), "an OpenAI model by name");
            app.settings_ui.openai_custom_open = false;
            app.settings_ui.openai_model_input = app.settings.openai_model.clone();
            stage.ctx.memory_mut(|m| m.stop_text_input());
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn sounds_sizes_themes_and_typed_things_do_their_job() {
    let (path, mut app) = settings("look-settings-type");
    for look in LOOKS {
        for window in [WIDE, SMALL] {
            let at = format!("{look:?} {window:?}");
            app.settings.sounds = true;
            app.settings.zoom = 1.25;
            let stage = open(&mut app, look, window);

            // A pack by name. With sounds off, picking one turns them on.
            show(&stage, &mut app, "sound-pack");
            has(&stage.click(&mut app, "Which sounds: Soft"), |a| matches!(a, UiAction::SetSoundPack(_) | UiAction::SetLookSounds(_)), &at);
            app.settings.sounds = false;
            assert!(words(&stage.run(&mut app, vec![])).contains("Picking one turns them on"), "{at}");
            has(&stage.click(&mut app, "Which sounds: Soft"), |a| matches!(a, UiAction::SetSounds(true)), &at);
            app.settings.sounds = true;

            // Text size, layout and Original's themes.
            show(&stage, &mut app, "text-size");
            assert!(app.settings_ui.zoom_draft.is_none() && words(&stage.run(&mut app, vec![])).contains("125%"), "{at}");
            has(&stage.click(&mut app, "Reset the text size"), |a| matches!(a, UiAction::SetZoom(z) if *z == 1.0), &at);
            let slider = stage.run(&mut app, vec![]).named.iter().find(|n| n.0 == "Text size").unwrap().1;
            let mut does = stage.press(&mut app, pos2(slider.left() + 6.0, slider.center().y));
            does.extend(stage.run(&mut app, vec![]).actions);
            has(&does, |a| matches!(a, UiAction::SetZoom(z) if *z < 1.0), &at);
            app.settings_ui.zoom_draft = None;
            for layout in LayoutId::ALL.into_iter().filter(|l| *l != window.0) {
                has(&stage.click(&mut app, &format!("Window layout: {}", layout.label())), |a| matches!(a, UiAction::SetLayout(l) if *l == layout), &at);
            }
            let seen = words(&stage.run(&mut app, vec![]));
            assert!(!seen.contains(ThemeId::CURATED[0].label()) && seen.contains("Picking one takes you back to Original"), "{at}");
            stage.click(&mut app, "Show Original's color themes");
            for theme in ThemeId::CURATED {
                has(&stage.click(&mut app, &format!("{} (", theme.label())), |a| matches!(a, UiAction::SetTheme(t) if *t == theme), &at);
            }
            stage.click(&mut app, "Hide Original's color themes");

            // Folders, files and an Ollama model by name.
            show(&stage, &mut app, "coding");
            app.settings_ui.vibe_root_input.clear();
            stage.click(&mut app, "Project folder");
            stage.run(&mut app, vec![Event::Text(r"D:\code".into())]);
            has(&stage.click(&mut app, "Add: Project folder"), |a| matches!(a, UiAction::AddVibeCodingRoot(r) if r == r"D:\code"), &at);
            stage.click(&mut app, "Project folder");
            has(&stage.run(&mut app, vec![key(Key::Enter)]).actions, |a| matches!(a, UiAction::AddVibeCodingRoot(r) if r == r"D:\code"), &at);
            app.settings_ui.toolbox_path_input.clear();
            stage.click(&mut app, "Toolbox file");
            stage.run(&mut app, vec![Event::Text(r"D:\tools.md".into())]);
            has(&stage.click(&mut app, "Use it: Toolbox file"), |a| matches!(a, UiAction::SetToolboxFilePath(r) if r == r"D:\tools.md"), &at);

            show(&stage, &mut app, "tidies");
            app.settings_ui.custom_ollama_model_input.clear();
            app.settings.local_ai_backend = LocalAiBackend::Auto;
            stage.click(&mut app, "Change what tidies");
            has(&stage.click(&mut app, "Where it runs: Ollama only"), |a| matches!(a, UiAction::SetLocalAiBackend(LocalAiBackend::Ollama)), &at);
            has(&stage.click(&mut app, "Look for models again"), |a| matches!(a, UiAction::RefreshModels), &at);
            has(&stage.click(&mut app, "Install: Qwen 2.5"), |a| matches!(a, UiAction::InstallLocalLlm(_)), &at);
            stage.click(&mut app, "Another Ollama model");
            stage.run(&mut app, vec![Event::Text("llama3.2:3b".into())]);
            has(&stage.click(&mut app, "Get this Ollama model"), |a| matches!(a, UiAction::InstallCleanupModel(m) if m == "llama3.2:3b"), &at);
            app.settings_ui.custom_ollama_model_input = "not a name!".into();
            stage.click(&mut app, "Get this Ollama model");
            assert!(app.settings_ui.custom_ollama_model_error.is_some(), "{at}: a wrong name says why");
            app.settings_ui.custom_ollama_model_error = None;
            app.settings_ui.custom_ollama_model_input.clear();
            stage.click(&mut app, "Close what tidies");
            assert_eq!(app.settings_ui.voice_modal, 0, "{at}");

            show(&stage, &mut app, "listens");
            stage.click(&mut app, "Change what listens");
            has(&stage.click(&mut app, "Install: Whisper"), |a| matches!(a, UiAction::InstallSpeechModel(_)), &at);
            show(&stage, &mut app, "zonos");
            stage.click(&mut app, "Zonos server");
            stage.run(&mut app, vec![Event::Text("http://127.0.0.1:9000".into())]);
            has(&stage.run(&mut app, vec![key(Key::Enter)]).actions, |a| matches!(a, UiAction::SetAssistantZonosUrl(u) if u.contains("9000")), &at);
            app.settings_ui.zonos_url_input.clear();
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn a_key_is_typed_hidden_and_only_removed_after_a_yes() {
    let (path, mut app) = settings("look-settings-keys");
    for look in LOOKS {
        for window in [WIDE, SMALL] {
            let at = format!("{look:?} {window:?}");
            let stage = open(&mut app, look, window);
            show(&stage, &mut app, "keys");
            let var = |a: &UiAction, want: &str| matches!(a, UiAction::PasteApiKeyEnv { var_name } if var_name == want);
            has(&stage.click(&mut app, "Paste a key for OpenAI"), |a| var(a, "OPENAI_API_KEY"), &at);
            stage.click(&mut app, "Type it: OpenAI key");
            stage.click(&mut app, "OpenAI key");
            stage.run(&mut app, vec![Event::Text("made-up-test-value".into())]);
            assert!(!words(&stage.run(&mut app, vec![])).contains("made-up"), "{at}: a key never shows on its own");
            has(&stage.click(&mut app, "Save the OpenAI key"), |a| matches!(a, UiAction::SaveApiKeyEnv { var_name, value } if var_name == "OPENAI_API_KEY" && value == "made-up-test-value"), &at);
            stage.click(&mut app, "Show the OpenAI key");
            assert!(words(&stage.run(&mut app, vec![])).contains("made-up"), "{at}: Show shows it");
            stage.click(&mut app, "Close: OpenAI key");
            assert!(app.settings_ui.api_key_inputs[1].is_empty() && !app.settings_ui.api_key_reveal[1], "{at}");

            // Leaving the page forgets what you typed.
            app.settings_ui.api_key_inputs[1] = "made-up-test-value".into();
            app.settings_ui.api_key_editor_open[1] = true;
            app.sync_open_settings();
            assert!(!app.settings_ui.api_key_inputs[1].is_empty(), "{at}: it stays while you are here");
            stage.click(&mut app, "All settings");
            stage.run(&mut app, vec![]);
            app.sync_open_settings();
            assert!(app.settings_ui.api_key_inputs[1].is_empty(), "{at}: it is gone when you leave");

            // Removing asks first.
            show(&stage, &mut app, "keys");
            assert!(stage.click(&mut app, "Remove the Anthropic (Claude) key").is_empty(), "{at}: it must ask first");
            esc(&stage, &mut app);
            assert!(!words(&stage.run(&mut app, vec![])).contains("Remove your"), "{at}: Esc says no");
            stage.click(&mut app, "Remove the Anthropic (Claude) key");
            assert!(stage.click(&mut app, "Keep it").is_empty(), "{at}");
            stage.click(&mut app, "Remove the Anthropic (Claude) key");
            has(&stage.click(&mut app, "Remove it"), |a| matches!(a, UiAction::RemoveApiKeyEnv(v) if v == "ANTHROPIC_API_KEY"), &at);
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn clearing_and_quitting_ask_first() {
    let (path, mut app) = settings("look-settings-sure");
    type Case = (&'static str, &'static str, &'static str, fn(&UiAction) -> bool);
    let cases: &[Case] = &[
        ("clear-drafts", "Clear drafts and kept text", "Clear for good", |a| matches!(a, UiAction::ClearDrafts)),
        ("clear-history", "Clear history", "Clear for good", |a| matches!(a, UiAction::ClearHistory)),
        ("clear-logs", "Clear logs", "Clear for good", |a| matches!(a, UiAction::ClearLogs)),
        ("quit", "Quit Draftr", "Quit", |a| matches!(a, UiAction::RequestQuit)),
    ];
    for look in LOOKS {
        for window in [WIDE, SMALL] {
            let stage = open(&mut app, look, window);
            for (id, name, yes, right) in cases {
                let at = format!("{look:?} {window:?}: {id}");
                show(&stage, &mut app, id);
                assert!(stage.click(&mut app, name).is_empty(), "{at}: it must ask first");
                assert!(stage.click(&mut app, "Keep it").is_empty(), "{at}");
                stage.click(&mut app, name);
                esc(&stage, &mut app);
                assert!(!stage.run(&mut app, vec![]).says("Keep it"), "{at}: Esc says no");
                assert!(!stage.run(&mut app, vec![]).says("The basics"), "{at}: Esc takes one step at a time");
                stage.click(&mut app, name);
                let seen = stage.run(&mut app, vec![]);
                // The dock has a Quit too, so press the one beside "Keep it".
                let keep = seen.named.iter().find(|n| n.0 == "Keep it").unwrap().1;
                let press = seen.named.iter().find(|n| n.0 == *yes && (n.1.center().y - keep.center().y).abs() < 4.0).unwrap().1;
                has(&stage.press(&mut app, press.center()), right, &at);
            }
        }
    }
    // History can't be cleared while your words are still being written.
    let stage = open(&mut app, Look::Line, WIDE);
    show(&stage, &mut app, "clear-history");
    app.snap.phase = Phase::Working;
    let seen = words(&stage.run(&mut app, vec![]));
    assert!(seen.contains("I'm still working on your words."), "{seen}");
    stage.click(&mut app, "Clear history");
    assert!(!app.settings_ui.confirm_clear_history);
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn every_way_into_settings_lands_in_the_right_place() {
    let (path, mut app) = settings("look-settings-land");
    for look in LOOKS {
        for window in [WIDE, SMALL] {
            let at = format!("{look:?} {window:?}");
            let stage = open(&mut app, look, window);
            let home = |stage: &Stage, app: &mut DraftrApp| go(stage, app, vec![UiAction::GoPage(Page::Dictate)]);
            // The menu, a shortcut and the clock menu open the front page.
            for way in 0..3 {
                show(&stage, &mut app, "themes");
                home(&stage, &mut app);
                match way {
                    0 => app.handle_actions(&stage.ctx, vec![UiAction::GoPage(Page::Settings)]),
                    1 => app.open_settings(),
                    _ => app.run_palette_cmd(&stage.ctx, PCmd::Go(Page::Settings)),
                }
                let seen = words(&stage.run(&mut app, vec![]));
                assert!(seen.contains("The basics") && seen.contains("Everything else"), "{at}: way {way}: {seen}");
            }
            // Pressing Settings again while you are in a group goes back to the front page.
            show(&stage, &mut app, "themes");
            assert!(go(&stage, &mut app, vec![UiAction::GoPage(Page::Settings)]).contains("The basics"), "{at}");

            // Links to a part of Original's Settings.
            for (section, says) in [
                (SettingsSection::General, "The basics"),
                (SettingsSection::Appearance, "Keep the left menu folded"),
                (SettingsSection::VoiceAi, "What listens"),
                (SettingsSection::PromptLab, "Allow paid AI"),
                (SettingsSection::Integrations, "Let agents make changes"),
                (SettingsSection::System, "Look for updates when I start"),
            ] {
                for link in [UiAction::OpenSettingsSection(section), UiAction::GoSettingsSection(section)] {
                    home(&stage, &mut app);
                    let seen = go(&stage, &mut app, vec![link]);
                    assert!(seen.contains(says), "{at}: {section:?}: {seen}");
                }
            }
            home(&stage, &mut app);
            assert!(go(&stage, &mut app, vec![UiAction::OpenApiKeysSettings]).contains("ANTHROPIC_API_KEY"), "{at}");
            home(&stage, &mut app);
            assert!(go(&stage, &mut app, vec![UiAction::OpenScreenAssistantSettings]).contains("Who answers"), "{at}");
            home(&stage, &mut app);
            app.handle_deeplink_target(DeepLinkTarget::Settings("integrations".into()));
            assert!(words(&stage.run(&mut app, vec![])).contains("Let agents make changes"), "{at}: a draftr:// link");

            // The big search has each setting by its own name.
            let found: Vec<_> = app.build_palette_commands().into_iter().filter(|c| c.0 == "Settings").collect();
            assert!(found.len() > 40 && found.iter().all(|c| matches!(c.2, PCmd::Setting(_))), "{at}: {}", found.len());
            assert!(found.iter().any(|c| c.1 == "Quiet Mode · Talking"), "{at}");
            app.run_palette_cmd(&stage.ctx, PCmd::Setting("quiet"));
            assert!(words(&stage.run(&mut app, vec![])).contains("Picks up soft speech"), "{at}");
        }
    }
    // Original and the Classic pages keep their own list.
    app.settings.look = Look::Original;
    assert!(app.build_palette_commands().iter().filter(|c| c.0 == "Settings").all(|c| matches!(c.2, PCmd::SettingsSection(_))));
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn doors_search_and_esc_take_you_in_and_back() {
    let (path, mut app) = settings("look-settings-esc");
    for look in LOOKS {
        for window in WINDOWS {
            let at = format!("{look:?} {window:?}");
            app.settings.dictation_only = window.1;
            let stage = open(&mut app, look, window);
            let doors: Vec<String> = stage.run(&mut app, vec![]).named.into_iter().map(|n| n.0).filter(|n| n.matches(". ").count() >= 2).collect();
            assert_eq!(doors.len(), if window.1 { 7 } else { 10 }, "{at}: {doors:?}");
            for door in &doors {
                stage.click(&mut app, door);
                let seen = stage.run(&mut app, vec![]);
                let group = door.split(". ").next().unwrap();
                assert!(seen.says(group) && !seen.says("The basics"), "{at}: {group}");
                esc(&stage, &mut app);
                assert!(stage.run(&mut app, vec![]).says("The basics"), "{at}: Esc leaves {group}");
                let focus = stage.ctx.memory(|m| m.focused());
                assert!(focus.is_some(), "{at}: Esc puts you back on the door of {group}");
                stage.click(&mut app, door);
                stage.click(&mut app, "All settings");
                assert!(stage.run(&mut app, vec![]).says("The basics"), "{at}: All settings leaves {group}");
            }

            // Ctrl+F goes to the search from anywhere in Settings.
            show(&stage, &mut app, "sounds");
            let find = Event::Key { key: Key::F, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers { ctrl: true, command: true, ..Default::default() } };
            let _ = stage.ctx.run(egui::RawInput { events: vec![find], modifiers: Modifiers { ctrl: true, command: true, ..Default::default() }, ..Default::default() }, |ctx| app.shortcuts(ctx));
            stage.run(&mut app, vec![]);
            stage.run(&mut app, vec![Event::Text("whisper soft".into())]);
            assert_eq!(app.settings_ui.filter, "whisper soft", "{at}: Ctrl+F");
            assert!(words(&stage.run(&mut app, vec![])).contains("Quiet Mode"), "{at}");
            // Enter goes to the first one.
            stage.click(&mut app, "Find a setting");
            stage.run(&mut app, vec![key(Key::Enter)]);
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("Quiet Mode") && seen.says("All settings") && app.settings_ui.filter.is_empty(), "{at}: Enter");

            go(&stage, &mut app, vec![UiAction::GoPage(Page::Settings)]);
            app.settings_ui.filter = "zzzz".into();
            assert!(stage.run(&mut app, vec![]).says("No setting matches that."), "{at}");
            stage.click(&mut app, "privacy");
            assert!(app.settings_ui.filter == "privacy" && stage.run(&mut app, vec![]).says("Clear history"), "{at}");
            esc(&stage, &mut app);
            assert!(app.settings_ui.filter.is_empty(), "{at}: Esc clears the search");
            app.settings_ui.filter = "a".into();
            stage.run(&mut app, vec![]);
            stage.click(&mut app, "Show all");
            let all = stage.run(&mut app, vec![]);
            assert!(!all.named.iter().any(|n| n.0.starts_with("Show all")), "{at}");
            stage.click(&mut app, "Clear the search");
            assert!(app.settings_ui.filter.is_empty(), "{at}");
        }
    }
    // Esc closes an open list of models before it leaves the group.
    app.settings.dictation_only = false;
    let stage = open(&mut app, Look::CommandDeck, WIDE);
    show(&stage, &mut app, "listens");
    stage.click(&mut app, "Change what listens");
    esc(&stage, &mut app);
    assert_eq!(app.settings_ui.voice_modal, 0);
    assert!(stage.run(&mut app, vec![]).says("What listens"));
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn dictation_only_shows_what_it_can_do_and_says_what_is_missing() {
    let (path, mut app) = settings("look-settings-only");
    for look in LOOKS {
        let stage = open(&mut app, look, ONLY);
        let seen = words(&stage.run(&mut app, vec![]));
        for gone in ["Ask Screen", "Paid AI", "Connections"] {
            assert!(!seen.contains(gone), "{look:?}: {gone} is in {seen}");
        }
        assert!(app.page == Page::Settings && seen.contains("Talk key") && seen.contains("Dictation Only"), "{look:?}: {seen}");
        app.settings_ui.filter = "paid ai".into();
        let seen = words(&stage.run(&mut app, vec![]));
        assert!(seen.contains("when you turn off Dictation Only"), "{look:?}: {seen}");
        app.settings_ui.filter.clear();
        // Live typing works here too, so it has a place here.
        assert!(show(&stage, &mut app, "live-typing").contains("Live typing in text boxes"), "{look:?}");
        // A link to a part it doesn't have lands on the front page.
        for id in ["keys", "agents", "answers"] {
            go(&stage, &mut app, vec![UiAction::GoPage(Page::Dictate)]);
            assert!(!show(&stage, &mut app, id).contains("API_KEY"), "{look:?}: {id}");
        }
        assert!(page::places(true).all(|p| !["Ask Screen", "Paid AI", "Connections"].contains(&p.2)));
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn settings_never_run_into_each_other_or_off_the_window() {
    let (path, mut app) = settings("look-settings-tidy");
    let mut wrong = Vec::new();
    let mut check = |app: &mut DraftrApp, stage: &Stage, at: String| {
        app.toast = None;
        stage.run(app, vec![]);
        wrong.extend(stage.run(app, vec![]).untidy(&at));
    };
    for look in LOOKS {
        for window in WINDOWS {
            app.settings.dictation_only = window.1;
            let stage = open(&mut app, look, window);
            check(&mut app, &stage, format!("{look:?} {window:?} front"));
            // One setting behind "Show more" in each group opens the rest of them.
            let ids = if window.1 { &["animation", "queue", "shortcuts", "summary", "memory", "clear-history", "sounds"][..] } else { &["animation", "queue", "shortcuts", "summary", "memory", "clear-history", "sounds", "zonos", "models", "coding"][..] };
            for id in ids {
                show(&stage, &mut app, id);
                check(&mut app, &stage, format!("{look:?} {window:?} {id}"));
            }
            for (id, open) in [("themes", "Show Original's color themes"), ("listens", "Change what listens"), ("tidies", "Change what tidies"), ("clear-history", "Clear history"), ("quit", "Quit Draftr"), ("summary", "See it: the problem summary")] {
                show(&stage, &mut app, id);
                stage.click(&mut app, open);
                check(&mut app, &stage, format!("{look:?} {window:?} {id} open"));
            }
            if window.1 {
                continue;
            }
            for (id, open) in [("agents", "Show the setup text"), ("keys", "Remove the Anthropic"), ("keys", "Type it: OpenAI key")] {
                show(&stage, &mut app, id);
                stage.click(&mut app, open);
                check(&mut app, &stage, format!("{look:?} {window:?} {id} open"));
                app.settings_ui.clear_api_key_drafts();
            }
            for (provider, live, zonos, eleven, cloud) in [
                (PromptProvider::Gemini, true, false, true, true),
                (PromptProvider::Gemini, false, true, false, true),
                (PromptProvider::Local, false, false, true, true),
                (PromptProvider::OpenAi, false, false, true, false),
            ] {
                let s = &mut app.settings;
                (s.assistant_provider, s.assistant_live_mode, s.assistant_use_zonos, s.assistant_use_elevenlabs, s.cloud_enabled) = (provider, live, zonos, eleven, cloud);
                show(&stage, &mut app, "answers");
                check(&mut app, &stage, format!("{look:?} {window:?} Ask Screen with {provider:?} live {live} zonos {zonos} elevenlabs {eleven} cloud {cloud}"));
            }
            let s = &mut app.settings;
            (s.assistant_provider, s.assistant_live_mode, s.assistant_use_zonos, s.assistant_use_elevenlabs, s.cloud_enabled) = (PromptProvider::Anthropic, false, false, false, true);
            app.settings_ui.filter = "a".into();
            check(&mut app, &stage, format!("{look:?} {window:?} search"));
            app.settings_ui.filter = "zzzz".into();
            check(&mut app, &stage, format!("{look:?} {window:?} nothing found"));
            app.settings_ui.filter.clear();
        }
    }
    assert!(wrong.is_empty(), "{} wrong: {:#?}", wrong.len(), &wrong[..wrong.len().min(40)]);
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn the_tour_finds_every_settings_stop_on_the_new_page() {
    let (path, mut app) = settings("look-settings-tour");
    app.dictate_ui.permissions = crate::permissions::demo("fine").filter(|_| crate::permissions::ON_MAC);
    let (mut wrong, mut stops) = (Vec::new(), std::collections::BTreeSet::new());
    for look in LOOKS {
        for window in [WIDE, SMALL] {
            let mut stage = open(&mut app, look, window);
            stage.size.y = window.3;
            // The first tour, then the one of each version.
            let tours = std::iter::once((None, crate::tour::BUILT_IN_TOUR_STEPS)).chain(crate::release_notes::RELEASES.iter().filter_map(|r| Some((Some(r), crate::tour::release_tour_steps(r.version)?))));
            for (version, steps) in tours {
                if !steps.iter().any(|s| s.page == Page::Settings) {
                    continue;
                }
                app.handle_actions(&stage.ctx, vec![UiAction::GoPage(Page::Dictate)]);
                if version.is_some() {
                    app.show_whats_new = true;
                    app.updates.entry = version;
                    app.handle_actions(&stage.ctx, vec![UiAction::WhatsNewStartWalkthrough]);
                } else {
                    app.handle_actions(&stage.ctx, vec![UiAction::TourStart]);
                }
                for step in steps {
                    let stop = step.target_id;
                    if step.page == Page::Settings {
                        // Scrolling there takes up to a third of a second.
                        for _ in 0..24 {
                            stage.run(&mut app, vec![]);
                        }
                        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, stage.size);
                        let at = app.tour_registry.rect_of(stop);
                        let on = app.tour_state.active_card().is_some_and(|c| c.target_id == stop);
                        let card = stage.ctx.memory(|m| m.area_rect(egui::Id::new("draftr-tour-callout"))).unwrap_or(egui::Rect::NOTHING);
                        let seen = at.map_or(egui::Rect::NOTHING, |r| r.intersect(screen));
                        if !on || !seen.is_positive() || !screen.expand(1.0).contains_rect(card) || card.contains(seen.center_top() + vec2(0.0, 12.0)) {
                            wrong.push(format!("{look:?} {window:?} {:?}: {stop} at {at:?}, card {card:?}, tour on {on}", version.map(|v| v.version)));
                        }
                        stops.insert(stop);
                    }
                    app.handle_actions(&stage.ctx, vec![UiAction::TourNext]);
                }
                app.handle_actions(&stage.ctx, vec![UiAction::TourSkip]);
            }
        }
    }
    assert!(stops.len() > 8, "{stops:?}");
    assert!(wrong.is_empty(), "{wrong:#?}");
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn the_new_settings_can_do_all_that_the_old_ones_can() {
    let old = include_str!("../ui/settings.rs");
    let old = &old[..old.find("\nmod tests {").unwrap_or(old.len())];
    let options = include_str!("../ui/feature_options.rs");
    let options = &options[..options.find("\nmod tests {").unwrap_or(options.len())];
    let slim = &options[options.find("pub fn render_slim_app_preferences(").unwrap()..];
    let new: Vec<_> = [
        include_str!("../ui/settings/page.rs"),
        include_str!("../ui/settings/page/plain.rs"),
        include_str!("../ui/settings/page/speech.rs"),
        include_str!("../ui/settings/page/ask.rs"),
        include_str!("../ui/settings/page/links.rs"),
        include_str!("../ui/style_picker.rs"),
        old.split("fn pick_sounds(").nth(1).unwrap().split("\n}").next().unwrap(),
    ]
    .into_iter()
    .flat_map(look_meet_tests::actions_in)
    .collect();
    // Prompt Lab's own AI has one place, its Options, and a search here opens it. The window that
    // records a key is the same one for all pages. Going to the keys is a step inside this page.
    let elsewhere = ["SetPromptTarget", "SetPromptEngine", "SetPromptJudge", "SetEngineLocalModel", "SetJudgeLocalModel"];
    assert!(elsewhere.iter().all(|a| look_meet_tests::actions_in(options).contains(a)));
    let missing: std::collections::BTreeSet<_> = look_meet_tests::actions_in(old)
        .into_iter()
        .chain(look_meet_tests::actions_in(slim))
        .filter(|a| !new.contains(a) && !elsewhere.contains(a) && !a.starts_with("HotkeyModal") && *a != "OpenApiKeysSettings")
        .collect();
    assert!(missing.is_empty(), "the new Settings can't do {missing:?}");
}

/// The comparison of speech models fits every window of both redesigns, and never acts by itself.
#[cfg(not(target_os = "macos"))]
#[test]
fn the_speech_model_list_opens_with_a_recommendation() {
    use crate::models::{COHERE_NANO_ID, PARAKEET_ID};
    let (path, mut app) = settings("look-settings-picks");
    app.settings.dictation_only = false;
    // As if someone had chosen this model's file.
    let speech = |app: &mut DraftrApp, active: &str, language: &str| {
        let file = format!("C:\\models\\{}", crate::models::find_speech_entry(active).unwrap().filename);
        app.settings.speech_language = language.into();
        if active.starts_with("whisper:") {
            (app.settings.speech_engine, app.settings.whisper_model) = (SpeechChoice::WhisperCli, file);
        } else {
            (app.settings.speech_engine, app.settings.speech_model) = (SpeechChoice::Transcribe, file);
        }
        let disk = app.cached_disk_models.as_mut().unwrap();
        disk.installed_speech_ids = [active.to_owned()].into();
        disk.installed_whisper_ids = [active.to_owned()].into();
        disk.parakeet_installed = active == PARAKEET_ID;
        app.cached_model_status = None;
    };
    for look in LOOKS {
        for window in [WIDE, SMALL, ONLY] {
            let at = format!("{look:?} {window:?}");
            let stage = open(&mut app, look, window);
            show(&stage, &mut app, "listens");
            app.settings_ui.voice_modal = 1;
            let read = |app: &mut DraftrApp, active: &str, language: &str| {
                speech(app, active, language);
                stage.run(app, vec![]);
                let seen = stage.run(app, vec![]);
                assert!(seen.actions.is_empty(), "{at}: it only gives advice, got {:?}", seen.actions);
                words(&seen)
            };
            let cohere = read(&mut app, COHERE_NANO_ID, "en");
            assert!(cohere.contains("Keep Cohere Transcribe 2.0 Nano"), "{at}: {cohere}");
            assert!(cohere.contains("just as accurate and shows words while you speak"), "{at}");
            assert!(cohere.contains("License: NVIDIA Open Model License"), "{at}: the licence stands by its Install button");
            assert!(cohere.contains("Nothing is sent"), "{at}");
            assert!(read(&mut app, PARAKEET_ID, "en").contains("Keep Parakeet Unified English 0.6B"), "{at}");
            assert!(read(&mut app, "whisper:ggml-small.en-q5_1.bin", "en").contains("For English, try Cohere"), "{at}");
            assert!(read(&mut app, PARAKEET_ID, "de").contains("For German, try Cohere"), "{at}");
            assert!(read(&mut app, COHERE_NANO_ID, "auto").contains("Choose the one you speak"), "{at}");
            // Chosen, but its file is gone: there is nothing to keep.
            app.cached_disk_models.as_mut().unwrap().installed_speech_ids.clear();
            app.settings.speech_language = "en".into();
            app.cached_model_status = None;
            assert!(words(&stage.run(&mut app, vec![])).contains("For English, try Cohere"), "{at}");
            // A language typed into the settings file that the tests don't cover.
            let other = read(&mut app, COHERE_NANO_ID, "sv");
            assert!(!other.contains("Keep Cohere") && !other.contains("mistakes in 100"), "{at}: {other}");
            app.settings_ui.voice_modal = 0;
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

/// A speech model that is here but doesn't start can be repaired from its row and from the list. One
/// that works, or a file someone chose themselves, has no Repair button.
#[cfg(not(target_os = "macos"))]
#[test]
fn a_speech_model_that_does_not_start_can_be_repaired() {
    use crate::engine::EngineState;
    use crate::models::{COHERE_NANO_ID, PARAKEET_ID};
    let (path, mut app) = settings("look-settings-repair");
    app.settings.dictation_only = false;
    let down = || EngineState::Unavailable("couldn't load the model: status 3".into());
    let set = |app: &mut DraftrApp, active: &str, file: &str, engine: EngineState| {
        (app.settings.speech_engine, app.settings.speech_model) = (SpeechChoice::Transcribe, file.to_owned());
        app.snap.engine = engine;
        let disk = app.cached_disk_models.as_mut().unwrap();
        disk.installed_speech_ids = [active.to_owned()].into();
        disk.parakeet_installed = active == PARAKEET_ID;
        app.cached_model_status = None;
    };
    let cohere = "C:/models/cohere-transcribe-2.0-nano-Q8_0.gguf";
    let repairs = |id: &'static str| move |a: &UiAction| matches!(a, UiAction::RepairSpeechModel(to) if to == id);
    for look in LOOKS {
        for window in [WIDE, SMALL, ONLY] {
            let at = format!("{look:?} {window:?}");
            let stage = open(&mut app, look, window);
            show(&stage, &mut app, "listens");
            set(&mut app, COHERE_NANO_ID, cohere, down());
            has(&stage.click(&mut app, "Repair what listens"), repairs(COHERE_NANO_ID), &at);
            app.settings_ui.voice_modal = 1;
            stage.run(&mut app, vec![]);
            assert!(stage.run(&mut app, vec![]).says("Repair checks its file"), "{at}");
            has(&stage.click(&mut app, "Repair: Cohere"), repairs(COHERE_NANO_ID), &at);
            set(&mut app, PARAKEET_ID, "", down());
            has(&stage.click(&mut app, "Repair: Parakeet"), repairs(PARAKEET_ID), &at);
            for (active, file, engine) in [
                (COHERE_NANO_ID, cohere, EngineState::Ready("Cohere".into())),
                (COHERE_NANO_ID, cohere, EngineState::Loading),
                (PARAKEET_ID, "C:/models/my-own-model.gguf", down()),
            ] {
                set(&mut app, active, file, engine);
                stage.run(&mut app, vec![]);
                let seen = stage.run(&mut app, vec![]);
                assert!(!seen.named.iter().any(|n| n.0.starts_with("Repair")), "{at}: {active} {file}");
            }
            app.settings_ui.voice_modal = 0;
        }
    }
    // Original and the Classic pages have their own list.
    app.settings.look = Look::Original;
    set(&mut app, COHERE_NANO_ID, cohere, down());
    app.settings_ui.section = SettingsSection::VoiceAi;
    app.settings_ui.voice_modal = 1;
    let mut stage = Stage::at(&mut app, Look::Original, WIDE, Page::Settings);
    stage.size.y = 3000.0;
    stage.run(&mut app, vec![]);
    let seen = stage.run(&mut app, vec![]);
    let repair = seen.texts.iter().find(|t| t.0 == "Repair").unwrap_or_else(|| panic!("no Repair: {}", words(&seen)));
    has(&stage.press(&mut app, repair.1.center()), repairs(COHERE_NANO_ID), "Original");
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

/// A writing score that would mislead says why, and equal best scores are a tie.
#[test]
fn writing_scores_are_honest_on_the_new_page() {
    use crate::models::BenchmarkRecord;
    let (path, mut app) = settings("look-settings-scores");
    app.settings.dictation_only = false;
    app.settings.local_ai_backend = LocalAiBackend::Ollama;
    let rec = |passed, failed, style: &str| BenchmarkRecord {
        passed,
        cases: crate::models::writing_samples(),
        failed_cases: failed,
        style: style.into(),
        task: "writing".into(),
        recorded: "2026-12-02".into(),
        ..Default::default()
    };
    let all = [("errored:1b", rec(4, crate::models::writing_samples() - 4, "clean")), ("other:1b", rec(11, 0, "tighten")), ("tied:1b", rec(10, 0, "clean")), ("tied:2b", rec(10, 0, "clean"))];
    app.models = all.iter().map(|(n, _)| (*n).to_owned()).collect();
    for look in LOOKS {
        for window in [WIDE, SMALL] {
            let at = format!("{look:?} {window:?}");
            let stage = open(&mut app, look, window);
            let disk = app.cached_disk_models.as_mut().unwrap();
            disk.saved_benchmarks.results = all.iter().map(|(n, r)| ((*n).to_owned(), r.clone())).collect();
            app.cached_model_status = None;
            let seen = show(&stage, &mut app, "tests");
            assert!(seen.contains("Incomplete: 4 of 4 answered samples passed"), "{at}: {seen}");
            assert!(seen.contains("Not comparable: tested with a different cleanup style"), "{at}: {seen}");
            assert!(!seen.contains("4 of 14 right"), "{at}: {seen}");
            show(&stage, &mut app, "tidies");
            app.settings_ui.voice_modal = 2;
            stage.run(&mut app, vec![]);
            let seen = words(&stage.run(&mut app, vec![]));
            assert_eq!(seen.matches("Tied for best in your speed tests").count(), 2, "{at}: {seen}");
            app.settings_ui.voice_modal = 0;
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}
