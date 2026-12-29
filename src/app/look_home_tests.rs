//! Home in the two redesigns: every feature is still there, each thing is said once, and nothing overlaps.
use super::*;
use crate::look_style::{Look, LookShade};
use crate::storage::HistoryEntry;
use crate::theme::LayoutId;
use crate::ui::{FeatureWindow, HomeDrawer, HomeOptionsTab, InsightsTab};
use eframe::egui::{Event, Rect};

const CHECK: &str = "Check the original app before pasting.";
pub(super) const LOOKS: [Look; 2] = [Look::CommandDeck, Look::Line];
/// Layout, dictation only, window width, window height.
pub(super) const WINDOWS: [(LayoutId, bool, f32, f32); 8] = [
    (LayoutId::Sidebar, false, 1180.0, 860.0),
    (LayoutId::Sidebar, false, 1000.0, 780.0),
    (LayoutId::Sidebar, false, 820.0, 560.0),
    (LayoutId::Desk, false, 1180.0, 860.0),
    (LayoutId::Desk, false, 760.0, 860.0),
    (LayoutId::Compact, false, 480.0, 760.0),
    (LayoutId::Compact, false, 420.0, 760.0),
    (LayoutId::Sidebar, true, 480.0, 760.0),
];

pub(super) struct Stage {
    pub ctx: egui::Context,
    pub size: egui::Vec2,
}

pub(super) struct Seen {
    pub actions: Vec<UiAction>,
    /// Every named control and where it is.
    pub named: Vec<(String, Rect)>,
    /// Plain words a screen reader can read out.
    read: Vec<String>,
    pub texts: Vec<(String, Rect)>,
    /// Words that lose their left or right end to the edge they are drawn in.
    pub cut: Vec<String>,
    /// Lines whose letters or words were pulled apart to fill the width.
    pub stretched: Vec<String>,
    /// Every filled box, for checking drawings.
    pub boxes: Vec<(Rect, egui::Color32)>,
}

impl Seen {
    /// No line of text sits on another one, and none is cut off by an edge.
    pub fn assert_tidy(&self, at: &str) {
        let wrong = self.untidy(at);
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    pub fn untidy(&self, at: &str) -> Vec<String> {
        let mut wrong = Vec::new();
        if !self.cut.is_empty() {
            wrong.push(format!("{at}: the edge cuts {:?}", self.cut));
        }
        if !self.stretched.is_empty() {
            wrong.push(format!("{at}: pulled apart to fill the width {:?}", self.stretched));
        }
        for (i, (a, ra)) in self.texts.iter().enumerate() {
            for (b, rb) in &self.texts[i + 1..] {
                let both = ra.intersect(*rb);
                if both.width() > 1.0 && both.height() > 4.0 {
                    wrong.push(format!("{at}: {a:?} {ra:?} runs into {b:?} {rb:?}"));
                }
            }
        }
        wrong
    }

    pub fn says(&self, words: &str) -> bool {
        self.texts.iter().any(|(t, _)| t.contains(words))
    }

    fn name(&self, start: &str) -> String {
        self.named.iter().map(|n| &n.0).find(|n| n.starts_with(start)).cloned().unwrap_or_default()
    }
}

impl Stage {
    fn new(app: &mut DraftrApp, look: Look, window: (LayoutId, bool, f32, f32)) -> Self {
        Self::at(app, look, window, Page::Dictate)
    }

    pub fn at(app: &mut DraftrApp, look: Look, window: (LayoutId, bool, f32, f32), page: Page) -> Self {
        app.settings.look = look;
        app.settings.look_shade = LookShade::Night;
        (app.settings.layout, app.settings.dictation_only) = (window.0, window.1);
        app.page = page;
        app.sync_look_room();
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        install_look_fonts(&ctx, look, None);
        // Tall enough that nothing has to scroll into view first.
        let stage = Self { ctx, size: vec2(window.2, window.3.max(1700.0)) };
        stage.run(app, vec![]);
        stage.run(app, vec![]);
        stage
    }

    pub fn run(&self, app: &mut DraftrApp, events: Vec<Event>) -> Seen {
        let mut actions = Vec::new();
        let screen_rect = Some(Rect::from_min_size(egui::Pos2::ZERO, self.size));
        // A pause after each click, so two clicks never count as a double click.
        let predicted_dt = if events.contains(&Event::PointerGone) { 0.5 } else { 1.0 / 60.0 };
        let out = self.ctx.run(egui::RawInput { screen_rect, events, predicted_dt, ..Default::default() }, |ctx| {
            let p = app.palette();
            app.tour_registry.begin_frame();
            actions = app.render_shell(ctx, &p);
        });
        let tree = out.platform_output.accesskit_update;
        let read = tree.iter().flat_map(|t| &t.nodes).filter_map(|(_, n)| n.value().map(str::to_owned)).collect();
        let named = tree.map_or(Vec::new(), |tree| {
            tree.nodes
                .iter()
                .filter_map(|(_, n)| {
                    let (name, b) = (n.label()?, n.bounds()?);
                    Some((name.to_owned(), Rect::from_min_max(pos2(b.x0 as f32, b.y0 as f32), pos2(b.x1 as f32, b.y1 as f32))))
                })
                .collect()
        });
        let mut seen = Seen { actions, named, read, texts: vec![], cut: vec![], stretched: vec![], boxes: vec![] };
        for shape in &out.shapes {
            collect(&shape.shape, shape.clip_rect, &mut seen);
        }
        seen
    }

    pub fn click(&self, app: &mut DraftrApp, name: &str) -> Vec<UiAction> {
        let seen = self.run(app, vec![]);
        let whole = seen.named.iter().find(|(n, _)| n == name);
        let at = whole.or_else(|| seen.named.iter().find(|(n, _)| n.starts_with(name))).unwrap_or_else(|| {
            panic!("no control called {name:?} at {:?}. There is: {:?}", self.size, seen.named.iter().map(|n| &n.0).collect::<Vec<_>>())
        });
        self.press(app, at.1.center())
    }

    pub fn press(&self, app: &mut DraftrApp, pos: egui::Pos2) -> Vec<UiAction> {
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut actions = self.run(app, vec![Event::PointerMoved(pos), button(true)]).actions;
        actions.extend(self.run(app, vec![button(false)]).actions);
        self.run(app, vec![Event::PointerGone]);
        actions
    }
}

fn collect(shape: &egui::Shape, clip: Rect, out: &mut Seen) {
    match shape {
        egui::Shape::Vec(list) => list.iter().for_each(|s| collect(s, clip, out)),
        egui::Shape::Text(t) if !t.galley.text().trim().is_empty() => {
            // Each row on its own, so a short last line doesn't claim the whole block.
            for row in &t.galley.rows {
                let whole = row.rect.translate(t.pos.to_vec2());
                let r = whole.intersect(clip);
                let words: String = row.glyphs.iter().map(|g| g.chr).collect();
                if whole.y_range().intersects(clip.y_range()) && (whole.left() < clip.left() - 1.0 || whole.right() > clip.right() + 1.0) {
                    out.cut.push(words.clone());
                }
                // Some letter pairs sit this far apart anyway, so only look where lines are made to fill the width.
                if t.galley.job.justify && row.glyphs.windows(2).any(|g| g[1].pos.x - g[0].pos.x - g[0].advance_width > 1.0) {
                    out.stretched.push(words.clone());
                }
                if r.is_positive() {
                    out.texts.push((words, r));
                }
            }
        }
        egui::Shape::Rect(r) if r.fill.a() > 0 => out.boxes.push((r.rect, r.fill)),
        // Command deck's boxes have cut corners.
        egui::Shape::Path(path) if path.closed && path.fill.a() > 0 => out.boxes.push((Rect::from_points(&path.points), path.fill)),
        _ => {}
    }
}

fn said(when: &str, text: &str, app_name: &str, outcome: &str) -> HistoryEntry {
    HistoryEntry {
        when: when.into(),
        raw: text.into(),
        cleaned: text.into(),
        seconds: 12.0,
        app_name: app_name.into(),
        outcome: outcome.into(),
        ..Default::default()
    }
}

fn home(label: &str) -> (std::path::PathBuf, DraftrApp) {
    let path = close_policy_tests::test_profile(label);
    let mut app = close_policy_tests::make_test_app(&path);
    app.history = vec![
        said("2026-12-22 16:02", "Move the review to Friday and tell Dana the numbers are ready before the call so that nobody has to look for them during the meeting.", "outlook", "paste confirmed"),
        said("2026-12-23 04:26", "Which I have customized.", "claude", "sent to Windows · paste not confirmed"),
    ];
    let now = 1_796_576_400;
    app.tasks_store.add_task_at("Call the printer", crate::tasks::TaskPriority::High, None, now, (2026, 12, 23)).unwrap();
    app.refresh_unified_tasks();
    app.cached_vocab_suggestions = Some(vec!["Antigravity".into(), "Lantern".into()]);
    (path, app)
}

#[test]
fn every_home_feature_is_still_one_click_away() {
    let (path, mut app) = home("look-home-features");
    for look in LOOKS {
        for window in WINDOWS {
            let only = window.1;
            let at = format!("{look:?} {window:?}");
            let stage = Stage::new(&mut app, look, window);
            let talk_key = app.hotkey_display_parts().0;
            let mut expect = |name: &str, right: &dyn Fn(&UiAction) -> bool| {
                let does = stage.click(&mut app, name);
                assert!(does.iter().any(right), "{at}: {name} did not do its job");
            };
            expect("Start voice test on Home", &|a| matches!(a, UiAction::StartDictation));
            // The talk key is Right Option on a Mac.
            expect(&talk_key, &|a| matches!(a, UiAction::OpenHotkeyPicker));
            expect("Home options", &|a| matches!(a, UiAction::OpenFeatureOptions { window: FeatureWindow::Home, .. }));
            expect("Microphone", &|a| matches!(a, UiAction::ToggleEnginePopover(FeatureWindow::Home)));
            // Which of the two depends on the AI, and other tests start it for a moment. See the trouble test.
            expect("AI cleanup", &|a| matches!(a, UiAction::OpenSettingsSection(SettingsSection::VoiceAi) | UiAction::ToggleEnginePopover(FeatureWindow::Home)));
            expect("Quiet mode", &|a| matches!(a, UiAction::SetQuietMode(true)));
            expect("Floating bar", &|a| matches!(a, UiAction::SetFloatingCard(false)));
            expect("Copy: Which I have", &|a| matches!(a, UiAction::CopyText(t, _) if t == "Which I have customized."));
            if !only {
                expect("To Writing: Which I have", &|a| matches!(a, UiAction::SendRecentToWriting(_)));
                expect("All history", &|a| matches!(a, UiAction::GoInsightsTab(InsightsTab::History)));
                expect("Last 7 days", &|a| matches!(a, UiAction::GoInsightsTab(InsightsTab::Overview)));
                expect("1 open task", &|a| matches!(a, UiAction::GoPage(Page::Tasks)));
            }

            // Tools open their panel right here, and close it again.
            for (tool, drawer, panel) in [
                ("Voice test", HomeDrawer::VoiceTest, "Voice test monitor"),
                ("Audio file", HomeDrawer::AudioFile, "Transcribe audio file"),
            ] {
                stage.click(&mut app, tool);
                assert_eq!(app.dictate_ui.active_drawer, drawer, "{at}: {tool}");
                let seen = stage.run(&mut app, vec![]);
                assert!(seen.texts.iter().any(|(t, _)| t.starts_with(panel)), "{at}: {tool} shows its panel");
                stage.click(&mut app, tool);
                assert_eq!(app.dictate_ui.active_drawer, HomeDrawer::None, "{at}: {tool} closes");
            }

            app.show_how = false;
            stage.click(&mut app, "How it works");
            assert!(app.show_how, "{at}: the explanation opens");
            app.show_how = false;

            // New words open the same card Original has, with its accept and dismiss buttons.
            if !only {
                stage.click(&mut app, "2 new words");
                let seen = stage.run(&mut app, vec![]);
                assert!(seen.texts.iter().any(|(t, _)| t == "Suggested vocabulary"), "{at}: the words can be accepted here");
                stage.click(&mut app, "2 new words");
                assert!(seen.texts.iter().any(|(t, _)| t.contains("TIP")), "{at}: tips stay at the bottom");
            }
            // The guided tour still has something to point at.
            for anchor in ["dictate.puck", "dictate.quiet", "dictate.sandbox", "dictate.audio_drop", "home.options"] {
                assert!(app.tour_registry.rect_of(anchor).is_some(), "{at}: the tour can't find {anchor}");
            }
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn home_text_never_runs_into_other_text_or_off_the_window() {
    let (path, mut app) = home("look-home-overlap");
    app.settings.microphone = "Microphone (Yeti Stereo Microphone, front left jack)".into();
    app.mics = vec![app.settings.microphone.clone()];
    use crate::look_style::LookPages::{Classic, New};
    for (look, pages) in LOOKS.into_iter().flat_map(|look| [(look, New), (look, Classic)]) {
        app.settings.look_pages = pages;
        for window in WINDOWS {
            for state in ["ready", "long shortcut", "talking", "tidying", "no microphone", "speech broken", "whole screen"] {
                app.settings.registered_hotkey = (state == "long shortcut").then(|| "ctrl+shift+arrow_right".to_owned());
                app.settings.assistant_capture_full_screen = state == "whole screen";
                app.dictate_ui.recording_mode = crate::engine::RecordingMode::Dictation;
                app.snap.phase = match state {
                    "talking" => Phase::Recording,
                    "tidying" => Phase::Working,
                    _ => Phase::Idle,
                };
                app.snap.engine = if state == "speech broken" {
                    crate::engine::EngineState::Unavailable("The speech model is missing.".into())
                } else {
                    crate::engine::EngineState::Ready("Parakeet".into())
                };
                app.mics = if state == "no microphone" { vec![] } else { vec![app.settings.microphone.clone()] };
                let stage = Stage::new(&mut app, look, window);
                let seen = stage.run(&mut app, vec![]);
                let texts = &seen.texts;
                let at = format!("{look:?} {pages:?} {window:?} {state}");
                // The new pages put your words in place of the dashboard, so there is less to read.
                let busy = pages == New && matches!(state, "talking" | "tidying");
                assert!(texts.len() > if busy { 10 } else { 20 }, "{at}: only {} texts", texts.len());
                assert_eq!(busy, seen.says("Keep going") || seen.says("One moment"), "{at}");
                assert!(seen.named.iter().any(|(n, _)| n.starts_with("Home options")), "{at}: options stay in reach");
                seen.assert_tidy(&at);
            }
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn home_says_each_thing_once() {
    let (path, mut app) = home("look-home-once");
    for look in LOOKS {
        let stage = Stage::new(&mut app, look, WINDOWS[1]);
        let texts = stage.run(&mut app, vec![]).texts;
        let count = |word: &str| texts.iter().filter(|(t, _)| t.to_lowercase().contains(word)).count();
        // Tips at the bottom may mention it too.
        assert_eq!(texts.iter().filter(|(t, _)| t.to_lowercase().starts_with("quiet mode")).count(), 1, "{look:?}");
        assert_eq!(count("default"), 1, "{look:?}: the microphone");
        assert!(count("ollama") <= 1, "{look:?}: only where you need it running");
        assert_eq!(count("voice & ai"), 0, "{look:?}");
        assert!(count("right ctrl") <= 2, "{look:?}: the character says it, and the key you can change shows it");
        // Any other page keeps those lines in the menu.
        app.page = Page::Tasks;
        let texts = stage.run(&mut app, vec![]).texts;
        assert!(texts.iter().any(|(t, _)| t == "Quiet mode off"), "{look:?}");
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn pointing_at_a_day_says_what_you_did() {
    let (path, mut app) = home("look-home-hover");
    let mut stats = crate::ui::HistoryStatsView::default();
    for (i, day) in stats.days.iter_mut().enumerate() {
        (day.words, day.count, day.seconds, day.weekday) = (100 * i, i, 40.0 * i as f64, i as u8);
    }
    for look in LOOKS {
        app.cached_history_stats = Some((current_date_key(), stats.clone()));
        let stage = Stage::new(&mut app, look, WINDOWS[1]);
        let seen = stage.run(&mut app, vec![]);
        let plate = seen.named.iter().find(|(n, _)| n.starts_with("Last 7 days: 2,100 words.")).expect("the week").1;
        assert!(seen.texts.iter().any(|(t, _)| t == "2,100"), "{look:?}: {:?}", seen.texts);
        // The third column, in the middle of the drawing.
        let at = pos2(plate.left() + 16.0 + (plate.width() - 32.0) * 2.5 / 7.0, plate.center().y + 20.0);
        stage.run(&mut app, vec![Event::PointerMoved(at)]);
        let mut said = Vec::new();
        for _ in 0..90 {
            said = stage.run(&mut app, vec![]).texts;
        }
        assert!(said.iter().any(|(t, _)| t == "Wednesday: 200 words in 2 dictations"), "{look:?}: {said:?}");
        stage.run(&mut app, vec![Event::PointerGone]);
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn a_recent_line_opens_to_everything_you_said() {
    let (path, mut app) = home("look-home-recent");
    for look in LOOKS {
        let stage = Stage::new(&mut app, look, WINDOWS[1]);
        let all = |seen: Seen| seen.texts.into_iter().map(|t| t.0).collect::<Vec<_>>().join(" ");
        let shut = all(stage.run(&mut app, vec![]));
        assert!(!shut.contains("during the meeting"), "{look:?}: one line until you ask for more");
        stage.click(&mut app, "Show all: Move the review");
        assert!(all(stage.run(&mut app, vec![])).contains("during the meeting"), "{look:?}: now all of it");
        stage.click(&mut app, "Show less: Move the review");
        assert!(!all(stage.run(&mut app, vec![])).contains("during the meeting"), "{look:?}: and back");
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn a_doubtful_paste_is_always_said_in_full() {
    let (path, mut app) = home("look-home-doubt");
    app.history[1].app_name = "Microsoft Outlook (Classic)".into();
    for look in LOOKS {
        for window in WINDOWS {
            let stage = Stage::new(&mut app, look, window);
            let seen = stage.run(&mut app, vec![]);
            let all = seen.texts.iter().map(|t| t.0.trim()).collect::<Vec<_>>().join(" ");
            assert!(all.contains(CHECK), "{look:?} {window:?}: {all}");
            // The same words reach a screen reader.
            assert!(seen.read.iter().any(|n| n.contains("Outlook") && n.contains(CHECK)), "{look:?} {window:?}: {:?}", seen.read);
            assert!(seen.read.iter().any(|n| n == "Which I have customized."), "{look:?} {window:?}: short words are read out too");
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn taller_bars_mean_more_words() {
    let (path, mut app) = home("look-home-bars");
    let mut stats = crate::ui::HistoryStatsView::default();
    let words = [100, 700, 0, 350, 1400, 50, 1050];
    for (day, words) in stats.days.iter_mut().zip(words) {
        (day.words, day.count) = (words, 1);
    }
    app.cached_history_stats = Some((current_date_key(), stats));
    let stage = Stage::new(&mut app, Look::CommandDeck, WINDOWS[1]);
    let seen = stage.run(&mut app, vec![]);
    let plate = seen.named.iter().find(|(n, _)| n.starts_with("Last 7 days")).expect("the week").1;
    let names: Vec<&(String, Rect)> = seen.texts.iter().filter(|(t, r)| plate.contains_rect(*r) && ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun", "Today"].contains(&t.as_str())).collect();
    assert_eq!(names.len(), 7, "{names:?}");
    let high = |i: usize| {
        let (x, foot) = (names[i].1.center().x, names[i].1.top());
        seen.boxes.iter().filter(|(r, _)| r.width() < 40.0 && r.x_range().contains(x) && plate.contains_rect(*r) && r.bottom() <= foot + 1.0).map(|(r, _)| r.height()).fold(0.0, f32::max)
    };
    let tallest = high(4);
    assert!(tallest > 40.0, "{tallest}");
    for (i, words) in words.into_iter().enumerate() {
        let want = tallest * words as f32 / 1400.0;
        assert!((high(i) - want).abs() < 4.0, "day {i}: {words} words drawn {} high, not {want}", high(i));
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn ask_screen_says_what_it_sees_who_gets_it_and_how_to_start() {
    let (path, mut app) = home("look-home-ask");
    app.ollama_available = true;
    app.models = vec!["qwen2.5vl:7b".into()];
    for look in LOOKS {
        // The window you're in: pressing it here could only ever look at Draftr, so it leads to its shortcut.
        app.settings.assistant_capture_full_screen = false;
        app.settings.assistant_provider = crate::storage::PromptProvider::Local;
        app.settings.assistant_use_elevenlabs = false;
        app.settings.assistant_hotkey = None;
        let stage = Stage::new(&mut app, look, WINDOWS[1]);
        assert!(stage.run(&mut app, vec![]).says("Choose its shortcut"), "{look:?}");
        let does = stage.click(&mut app, "Ask screen");
        assert!(does.iter().any(|a| matches!(a, UiAction::OpenFeatureOptions { home_tab: Some(HomeOptionsTab::LanternScreen), .. })), "{look:?}");
        assert!(!does.iter().any(|a| matches!(a, UiAction::StartScreenAssistant)), "{look:?}: that can only fail");
        app.settings.assistant_hotkey = Some(crate::storage::Hotkey::Pause);
        let seen = stage.run(&mut app, vec![]);
        let words = format!("Press {} in any app", crate::storage::Hotkey::Pause.label());
        assert!(seen.says(&words), "{look:?}: {:?}", seen.texts);
        assert!(seen.name("Ask screen").contains(&words), "{look:?}: a screen reader hears it too");

        // The whole screen starts right here, and every window size says so on the page.
        app.settings.assistant_capture_full_screen = true;
        for window in WINDOWS.into_iter().filter(|w| !w.1) {
            let stage = Stage::new(&mut app, look, window);
            assert!(stage.run(&mut app, vec![]).says("Ask screen - Full monitor"), "{look:?} {window:?}");
            let does = stage.click(&mut app, "Ask screen");
            assert!(does.iter().any(|a| matches!(a, UiAction::StartScreenAssistant)), "{look:?} {window:?}");
        }
        app.settings.assistant_capture_full_screen = false;

        // A paid voice is said on the page even when the thinking stays on this PC.
        app.settings.assistant_use_elevenlabs = true;
        app.settings.assistant_use_zonos = false;
        app.settings.assistant_speak_reply = true;
        app.settings.cloud_enabled = true;
        app.cached_elevenlabs_key = true;
        assert!(stage.run(&mut app, vec![]).says("ElevenLabs may receive the reply"), "{look:?}");

        // Your screen going to a company is said too, whatever the size.
        app.settings.assistant_use_elevenlabs = false;
        app.settings.assistant_provider = crate::storage::PromptProvider::Gemini;
        app.cached_api_keys = (false, false, true);
        assert!(stage.run(&mut app, vec![]).says("Gemini"), "{look:?}");
        app.settings.cloud_enabled = false;
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn trouble_is_said_plainly_and_can_be_fixed_from_home() {
    let (path, mut app) = home("look-home-trouble");
    let stage = Stage::new(&mut app, Look::CommandDeck, WINDOWS[1]);
    // Broken AI says so and goes straight to where it is set up. Another test may have it running for a moment.
    let fixed = (0..200).any(|_| {
        let says = stage.run(&mut app, vec![]).named.into_iter().find(|(n, _)| n.starts_with("AI cleanup")).expect("the AI switch").0;
        let does = stage.click(&mut app, "AI cleanup");
        std::thread::sleep(std::time::Duration::from_millis(if says == "AI cleanup: Not set up" { 0 } else { 50 }));
        says == "AI cleanup: Not set up" && does.iter().any(|a| matches!(a, UiAction::OpenSettingsSection(SettingsSection::VoiceAi)))
    });
    assert!(fixed, "AI that isn't set up leads to its settings");
    // Working AI opens the switcher, where the model can also be unloaded.
    app.models = vec!["qwen2.5:7b".into()];
    app.ollama_available = true;
    app.settings.local_model = "qwen2.5:7b".into();
    app.settings.local_ai_backend = crate::storage::LocalAiBackend::Ollama;
    let does = stage.click(&mut app, "AI cleanup");
    assert!(does.iter().any(|a| matches!(a, UiAction::ToggleEnginePopover(FeatureWindow::Home))));

    // Sending your screen to a company is said on the page, not only on hover.
    app.settings.assistant_provider = crate::storage::PromptProvider::Gemini;
    app.settings.cloud_enabled = true;
    app.cached_api_keys = (false, false, true);
    let texts = stage.run(&mut app, vec![]).texts;
    assert!(texts.iter().any(|(t, _)| t.contains("Gemini")), "{texts:?}");

    // No microphone keeps the full card, with its two ways out.
    app.mics.clear();
    let texts: Vec<String> = stage.run(&mut app, vec![]).texts.into_iter().map(|t| t.0).collect();
    for word in ["No microphone found", "Refresh mics", "Open General Settings", "Not found"] {
        assert!(texts.iter().any(|t| t == word), "{word}: {texts:?}");
    }
    let does = stage.click(&mut app, "Home options");
    assert!(does.iter().any(|a| matches!(a, UiAction::OpenFeatureOptions { .. })), "options stay in reach");
    app.mics = vec!["Another Microphone".into()];
    app.settings.microphone = "Desk Microphone".into();
    let texts: Vec<String> = stage.run(&mut app, vec![]).texts.into_iter().map(|t| t.0).collect();
    assert!(texts.iter().any(|t| t == "Not plugged in"), "{texts:?}");
    app.settings.microphone.clear();
    app.mics = vec!["Default Microphone".into()];

    // It never says "ready" while something else has the microphone or the engine.
    app.file_import.active = true;
    let texts: Vec<String> = stage.run(&mut app, vec![]).texts.into_iter().map(|t| t.0).collect();
    assert!(texts.iter().any(|t| t == "Turning your file into text"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "Ready when you are"), "{texts:?}");
    app.file_import.active = false;

    // Talking swaps the ready row for Finish and Discard.
    app.snap.phase = Phase::Recording;
    app.dictate_ui.recording_mode = crate::engine::RecordingMode::Dictation;
    assert!(stage.click(&mut app, "Finish").iter().any(|a| matches!(a, UiAction::FinishDictation)));
    assert!(stage.click(&mut app, "Home options").iter().any(|a| matches!(a, UiAction::OpenFeatureOptions { .. })));
    assert!(stage.click(&mut app, "Discard").iter().any(|a| matches!(a, UiAction::CancelDictation)));
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn you_can_talk_and_ask_while_a_meeting_summary_is_written() {
    let (path, mut app) = home("look-home-summary");
    app.settings.assistant_capture_full_screen = true;
    for look in LOOKS {
        let stage = Stage::new(&mut app, look, WINDOWS[0]);
        app.dictate_ui.active_drawer = HomeDrawer::AudioFile;
        for summary in [false, true] {
            let at = format!("{look:?}, only the summary is left: {summary}");
            {
                let mut m = app.core.meeting.lock().unwrap();
                (m.transcribing, m.summarizing) = (true, summary);
            }
            app.meeting_ui.summarizing = true;
            assert_eq!(stage.run(&mut app, vec![]).says("Working on your meeting"), !summary, "{at}");
            let talks = |a: &UiAction| matches!(a, UiAction::StartDictation);
            assert_eq!(stage.click(&mut app, "Start voice test on Home").iter().any(talks), summary, "{at}: microphone");
            let asks = |a: &UiAction| matches!(a, UiAction::StartScreenAssistant);
            assert_eq!(stage.click(&mut app, "Ask screen").iter().any(asks), summary, "{at}: Ask screen");
            // The engine still refuses a file until the summary is done.
            let opens = |a: &UiAction| matches!(a, UiAction::OpenAudioFilePicker);
            assert!(!stage.click(&mut app, "Open audio file").iter().any(opens), "{at}: audio file");
        }
        app.core.meeting.lock().unwrap().transcribing = false;
        app.meeting_ui.summarizing = false;
        let does = stage.click(&mut app, "Open audio file");
        assert!(does.iter().any(|a| matches!(a, UiAction::OpenAudioFilePicker)), "{look:?}: free again");
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn a_new_person_sees_how_to_start_and_no_made_up_numbers() {
    let (path, mut app) = home("look-home-new");
    app.history.clear();
    app.cached_history_stats = None;
    for look in LOOKS {
        for window in [WINDOWS[1], WINDOWS[5]] {
            let stage = Stage::new(&mut app, look, window);
            let texts: Vec<String> = stage.run(&mut app, vec![]).texts.into_iter().map(|t| t.0).collect();
            let all = texts.join(" ");
            assert!(all.contains("Click a text box in another app"), "{look:?} {window:?}: {all}");
            assert!(!all.contains("words a minute") && !all.contains("saved"), "{look:?} {window:?}: {all}");
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}
