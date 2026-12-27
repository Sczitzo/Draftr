//! Help as drawn for Command deck and the Line: say what's wrong, and get a button that fixes it.
//!
//! What the buttons do is the same code Original's Help uses. This only arranges it.
use super::FEATURE_JUMP_DIRECTORY;
use crate::{
    diagnostics::{MAX_FEEDBACK_COMMENT_CHARS, MAX_FEEDBACK_CONTACT_CHARS},
    theme::{LayoutId, Palette},
    tour::{MilestoneStatus, BUILT_IN_TOUR_STEPS, CHECKLIST_MILESTONES},
    ui::{
        look_pages::{self as look, named_button, row_width, semibold, Kind, GAP},
        settings::page as settings,
        DictionaryTab, HelpUiState, InsightsTab, UiAction, UiView,
    },
    updater::CURRENT_VERSION,
};
use eframe::egui::{Align, Id, Rect, RichText, Ui};

/// How many questions show before you ask for more.
const FIRST: usize = 4;
/// How many settings a search shows before you ask for more.
const SETTINGS: usize = 6;
#[cfg(target_os = "macos")]
const FILES: &str = "~/Library/Application Support/Draftr";
#[cfg(not(target_os = "macos"))]
const FILES: &str = "%APPDATA%\\Draftr";

/// What is unfolded on the page.
#[derive(Clone, Debug, Default)]
pub struct PageState {
    pub(crate) more: bool,
    pub(crate) features: bool,
    settings: bool,
    pub(crate) writing: bool,
}

/// Something Help can answer, show or do, with the button for it.
struct Row {
    name: &'static str,
    small: String,
    /// Other words people use for it, for the search.
    words: [&'static str; 2],
    label: &'static str,
    does: UiAction,
}

fn row(name: &'static str, small: impl Into<String>, words: &'static str, label: &'static str, does: UiAction) -> Row {
    Row { name, small: small.into(), words: [words, ""], label, does }
}

fn doors() -> [Row; 4] {
    let stops = format!("{} stops, about 2 minutes", BUILT_IN_TOUR_STEPS.len());
    [
        row("Show me around", stops, "tour walkthrough guide start learn", "Start", UiAction::TourStart),
        row("Check my mic", "Half a minute", "microphone test quiz calibrate noise", "Start", UiAction::MicQuizOpen),
        row("Report a problem", "Never includes your words", "bug crash broken error diagnostics issue", "Report it", UiAction::OpenProblemReportLatest),
        row("What's new", format!("You have {CURRENT_VERSION}"), "version update release notes changes", "Open", UiAction::OpenWhatsNew),
    ]
}

fn questions(view: &UiView<'_>) -> Vec<Row> {
    let (kept, ai) = (!view.retained.is_empty(), view.local_llm_status);
    // Freeing memory in the middle of a job would lose that job.
    let free = ai.running && ai.in_flight == 0;
    let missing = if kept { ("See what I kept", UiAction::ReviewKept) } else { ("See my history", UiAction::GoInsightsTab(InsightsTab::History)) };
    let memory = if free { ("Free memory", UiAction::UnloadLocalAiNow) } else { ("See memory", UiAction::ShowSetting("memory")) };
    vec![
        row(
            "My words didn't show up",
            "When a paste fails, I keep your words on Talk until you remove them. History has a copy too. I can't type into apps that run as administrator.",
            "missing lost failed nowhere gone recover",
            missing.0,
            missing.1,
        ),
        row("It typed the wrong word", "Teach me the right spelling once, and I use it from then on.", "name mistake jargon dictionary correct fix", "Teach me a word", UiAction::GoDictionaryTab(DictionaryTab::Dictionary)),
        row("It typed in the wrong place", "I type where your cursor is. Click the text box first, then talk.", "window box app paste", "Report it", UiAction::OpenProblemReportLatest),
        row(
            "Can I say \"new line\"?",
            "Yes. \"New paragraph\" leaves a gap, and \"scratch that\" takes back what you just said. You can also say the name of a snippet.",
            "spoken voice command delete that punctuation break",
            "See my snippets",
            UiAction::GoDictionaryTab(DictionaryTab::Snippets),
        ),
        row("I stopped hearing you at all", "Restart my listening. It takes a few seconds, and nothing is lost.", "reload speech engine stuck frozen silent mic microphone deaf", "Restart it", UiAction::RestartListening),
        row(
            "My talk key does nothing",
            "Another app may be using it. Try a different key, a side button on your mouse, or an Xbox controller.",
            "hotkey shortcut broken gamepad",
            "Change my key",
            UiAction::ShowSetting("talk-key"),
        ),
        row("People can hear me", "Quiet Mode picks up soft speech. I can check your room first.", "whisper office quiet calibrate", "Set it up", UiAction::MicQuizOpen),
        row(
            "What leaves my PC?",
            "Your words stay here unless you turn on paid AI, or connect an AI assistant that sends what it reads to its maker. I also go online to look for updates, to download speech and AI parts, and to send a report or a comment when you choose to.",
            "privacy private cloud internet local telemetry safe",
            "See paid AI",
            UiAction::ShowSetting("cloud"),
        ),
        row(
            "My game or PC feels slow",
            "The AI that tidies your words lets go of graphics memory when it's idle, or when a full screen game starts. My hearing can keep some while it's ready.",
            "vram gpu lag",
            memory.0,
            memory.1,
        ),
        row(
            "Where are my files?",
            format!("In a folder on this PC, as plain files: {FILES}. Keys for paid AI are never in there."),
            "storage data backup json saved",
            "Copy the location",
            UiAction::CopyText(FILES.into(), "Copied the location"),
        ),
        row("Which keys can I use?", "Every shortcut, on one page.", "keyboard hotkey ctrl", "Show shortcuts", UiAction::ShowSetting("shortcuts")),
        row(
            "What is Draftr made of?",
            "Rust, and open source parts under MIT, Apache 2.0 and BSD licenses. The AI I can install is Qwen, under Apache 2.0. There is no web browser inside.",
            "licence electron webview architecture",
            "See the AI",
            UiAction::ShowSetting("tidies"),
        ),
    ]
}

/// What each line of Original's feature list is called here, and where it is.
const CAN: [(&str, &str); 10] = [
    ("Type what you say", "Talk. Click a text box, hold your key, speak and let go"),
    ("Shape a prompt for an AI", "Prompt Lab, in Write"),
    ("Take notes on a call", "Meetings, in Meet. No bot joins"),
    ("Keep your notes and tasks", "Notes and Tasks, in Keep"),
    ("Show how you talk", "Insights, in Teach. Words, time saved, and a search of all you said"),
    ("Rewrite text you have", "Rewrite, in Write"),
    ("Sound like you", "Style, in Teach"),
    ("Learn your words and snippets", "Words and Snippets, in Teach"),
    ("Tidy your words on this PC", "Speech and AI, in Settings. Free, and it works offline"),
    ("Work with your AI agent", "Connections, in Settings. Claude, Cursor and others can look things up"),
];

fn features() -> Vec<Row> {
    let mut all: Vec<Row> = FEATURE_JUMP_DIRECTORY
        .iter()
        .zip(CAN)
        .map(|(f, (name, small))| Row { name, small: small.into(), words: [f.title, f.body], label: "Show me", does: UiAction::TourSpotlight(f.anchor_id.into()) })
        .collect();
    all.extend([
        row("Write down a recording", "Audio files, on Talk", "transcribe import mp3 wav file", "Show me", UiAction::TourSpotlight("dictate.audio_drop".into())),
        row("Change text in any app", "Command Mode. Highlight text, press its key, and say what to change", "edit selection hotkey", "Show me", UiAction::ShowSetting("command-key")),
        row("Answer questions about your screen", "Ask Screen. I look once, when you press its key", "assistant picture vision gemini", "Show me", UiAction::ShowSetting("ask-key")),
    ]);
    all
}

/// The setup steps, in the order they are saved.
const STEPS: [(&str, &str); 5] = [
    ("Check my mic", "Half a minute. I learn how loud your room is"),
    ("Say something", "Hold your key, talk, and let go"),
    ("Pick what tidies your words", "Your choice. It can run on this PC"),
    ("Teach me a word", "A name I should spell right, or a snippet"),
    ("Try a call or a prompt", "Record a call, or shape a prompt for an AI"),
];

pub(super) fn render(ui: &mut Ui, p: &Palette, view: &UiView<'_>, st: &mut HelpUiState, out: &mut Vec<UiAction>) {
    look::head(ui, p, "How can I help?", "", &[]);
    ui.add_space(12.0);
    look::buttons(ui, |ui| {
        let looking = !st.search.is_empty();
        let clear = if looking { row_width(ui, &["Clear"]) + GAP } else { 0.0 };
        let width = (ui.available_width() - clear).max(120.0);
        let hint = if width > 360.0 { "Say what's wrong, or what you want to do" } else { "What do you want to do?" };
        if look::field(ui, p, Id::new(crate::ui::HELP_SEARCH_ID), &mut st.search, "Search Help", hint, width).changed() {
            st.page.settings = false;
        }
        if looking && named_button(ui, p, "Clear", "Clear the search", Kind::Plain, true, "Esc").clicked() {
            st.search.clear();
        }
    });
    if !st.search.trim().is_empty() {
        return found(ui, p, view, st, out);
    }
    ui.add_space(12.0);
    let doors = doors();
    look::doors(ui, doors.len(), 380.0, |ui, i, width| {
        let door = &doors[i];
        if look::door(ui, p, Id::new(("help door", door.name)), door.name, &door.small, "", width).clicked() {
            out.push(door.does.clone());
        }
    });

    look::part(ui, p, "Common questions");
    let asked = questions(view);
    let shown = if st.page.more { asked.len() } else { FIRST };
    rows(ui, p, &asked[..shown], out);
    ui.add_space(6.0);
    let label = if st.page.more { "Fewer answers" } else { "More answers" };
    if look::button(ui, p, label, Kind::Plain, true, "").clicked() {
        st.page.more ^= true;
    }

    look::part(ui, p, "Getting started");
    steps(ui, p, view, st, out);
    let away = view.settings.dismissed_banners.len();
    if away > 0 {
        look::item(ui, p, false, "My tips", &format!("{} put away", look::plural(away, "tip")), row_width(ui, &["Bring them back"]), |ui| {
            if look::button(ui, p, "Bring them back", Kind::Plain, true, "").clicked() {
                out.push(UiAction::RestoreAllInfoBanners);
            }
        });
    }
    let can = features();
    let label = if st.page.features { "Hide" } else { "Show" };
    look::item(ui, p, false, "Everything I can do", &format!("{}, and where each one is", look::plural(can.len(), "thing")), row_width(ui, &[label]), |ui| {
        if named_button(ui, p, label, &format!("{label} everything I can do"), Kind::Plain, true, "").clicked() {
            st.page.features ^= true;
        }
    });
    if st.page.features {
        look::boxed(ui, p, |ui| rows(ui, p, &can, out));
    }

    look::part(ui, p, "Tell the person who makes me");
    comment(ui, p, st, out);
    ui.add_space(20.0);
}

fn rows(ui: &mut Ui, p: &Palette, list: &[Row], out: &mut Vec<UiAction>) {
    for (i, r) in list.iter().enumerate() {
        look::item(ui, p, i == 0, r.name, &r.small, row_width(ui, &[r.label]), |ui| {
            if named_button(ui, p, r.label, &format!("{}: {}", r.label, r.name), Kind::Plain, true, "").clicked() {
                out.push(r.does.clone());
            }
        });
    }
}

/// The setup steps, folded to one line until you ask for them.
fn steps(ui: &mut Ui, p: &Palette, view: &UiView<'_>, st: &mut HelpUiState, out: &mut Vec<UiAction>) {
    let top = ui.cursor().min;
    let list = view.checklist;
    let label = if st.checklist_open { "Hide steps" } else { "Show steps" };
    look::item(ui, p, true, &format!("{} of {} steps finished", list.completed_count(), list.total_count()), "", row_width(ui, &[label]), |ui| {
        if look::button(ui, p, label, Kind::Plain, true, "").clicked() {
            st.checklist_open ^= true;
        }
    });
    if st.checklist_open {
        look::boxed(ui, p, |ui| {
            for (i, (m, (name, small))) in CHECKLIST_MILESTONES.iter().zip(STEPS).enumerate() {
                let (small, does) = match list.status(m.id) {
                    MilestoneStatus::Done => ("Done", ["Open", "Undo"]),
                    MilestoneStatus::Skipped => ("Skipped", ["Open", "Undo"]),
                    MilestoneStatus::Pending => (small, ["Do it", "Skip"]),
                };
                look::item(ui, p, i == 0, name, small, row_width(ui, &does), |ui| {
                    if named_button(ui, p, does[0], &format!("{}: {name}", does[0]), Kind::Plain, true, "").clicked() {
                        out.push(UiAction::ChecklistOpenItem(m.id.to_owned()));
                    }
                    if named_button(ui, p, does[1], &format!("{}: {name}", does[1]), Kind::Plain, true, "").clicked() {
                        out.push(if does[1] == "Skip" { UiAction::ChecklistSkip(m.id.to_owned()) } else { UiAction::ChecklistUndo(m.id.to_owned()) });
                    }
                });
            }
            ui.add_space(6.0);
            look::buttons(ui, |ui| {
                if look::button(ui, p, "Start over", Kind::Plain, true, "All five steps become undone").clicked() {
                    out.push(UiAction::ChecklistReset);
                }
                if list.dismissed && look::button(ui, p, "Show the steps in the left menu", Kind::Plain, true, "").clicked() {
                    out.push(UiAction::ChecklistRestore);
                }
            });
        });
        ui.add_space(11.0);
    }
    if view.settings.layout != LayoutId::Sidebar {
        view.tour_registry.track_rect("sidebar.checklist", ui, Rect::from_min_max(top, eframe::egui::pos2(ui.max_rect().right(), ui.cursor().top())));
    }
}

/// Small words that say nothing about what you are looking for.
const SMALL: [&str; 24] = ["a", "an", "and", "can", "do", "does", "for", "how", "i", "in", "is", "it", "me", "my", "of", "on", "or", "the", "to", "what", "where", "why", "you", "your"];

fn found(ui: &mut Ui, p: &Palette, view: &UiView<'_>, st: &mut HelpUiState, out: &mut Vec<UiAction>) {
    let mut words: Vec<String> = crate::ui::query_tokens(&st.search).iter().map(|w| w.trim_matches(|c: char| ".,?!\"".contains(c)).to_owned()).filter(|w| !w.is_empty()).collect();
    if words.iter().any(|w| !SMALL.contains(&w.as_str())) {
        words.retain(|w| !SMALL.contains(&w.as_str()));
    }
    let has = |text: String| {
        let text = text.to_lowercase();
        words.iter().all(|w| text.contains(w.as_str()))
    };
    let mut hits = questions(view);
    hits.extend(doors());
    hits.extend([
        row("Send a comment", "It goes privately to the person who makes Draftr", "feedback message contact developer note", "Write it", UiAction::FocusHelpFeedback),
        row("Suggest a feature on GitHub", "Opens a public draft in your browser", "request idea feedback", "Open GitHub", UiAction::OpenFeatureFeedback),
        row("My tips", "The ones you put away", "info cards banners restore", "Bring them back", UiAction::RestoreAllInfoBanners),
    ]);
    hits.extend(features());
    hits.retain(|r| has(format!("{} {} {} {}", r.name, r.small, r.label, r.words.join(" "))));
    let keys: Vec<_> = settings::shortcut_rows(view).into_iter().filter(|(key, does)| has(format!("{key} {does}"))).collect();
    let set: Vec<_> = settings::matching(&words.join(" "), view.settings.dictation_only).collect();
    let n = hits.len() + keys.len() + set.len();
    ui.add_space(10.0);
    if n == 0 {
        look::note(ui, p, "Nothing matches that.");
        ui.add_space(8.0);
        if look::button(ui, p, "Ask the person who makes me", Kind::Main, true, "").clicked() {
            out.push(UiAction::FocusHelpFeedback);
        }
        return;
    }
    look::note(ui, p, &if n == 1 { "1 match".to_owned() } else { format!("{n} matches") });
    rows(ui, p, &hits, out);
    if !keys.is_empty() {
        look::part(ui, p, "Shortcuts");
        for (i, (key, does)) in keys.iter().enumerate() {
            look::item(ui, p, i == 0, key, does, 0.0, |_| {});
        }
    }
    if !set.is_empty() {
        look::part(ui, p, "Settings");
        let shown = if st.page.settings { set.len() } else { SETTINGS.min(set.len()) };
        for (i, (id, title, group)) in set[..shown].iter().enumerate() {
            look::item(ui, p, i == 0, title, group, row_width(ui, &["Open"]), |ui| {
                if named_button(ui, p, "Open", &format!("Open: {title}"), Kind::Plain, true, "").clicked() {
                    out.push(UiAction::ShowSetting(id));
                }
            });
        }
        if shown < set.len() {
            ui.add_space(6.0);
            if look::button(ui, p, &format!("Show all {}", set.len()), Kind::Plain, true, "").clicked() {
                st.page.settings = true;
            }
        }
    }
    ui.add_space(20.0);
}

/// A private comment. Closing the box keeps what you wrote.
fn comment(ui: &mut Ui, p: &Palette, st: &mut HelpUiState, out: &mut Vec<UiAction>) {
    let asked = std::mem::take(&mut st.focus_feedback_requested);
    if asked {
        st.page.writing = true;
        if matches!(st.feedback_status, Some(Ok(_))) {
            st.feedback_status = None;
        }
    }
    if !st.page.writing && !st.feedback_sending {
        look::buttons(ui, |ui| {
            let label = if st.feedback_draft.trim().is_empty() { "Send a comment" } else { "Finish my comment" };
            if look::button(ui, p, label, Kind::Plain, true, "").clicked() {
                out.push(UiAction::FocusHelpFeedback);
            }
            if look::button(ui, p, "Suggest a feature on GitHub", Kind::Plain, true, "Opens a public draft in your browser").clicked() {
                out.push(UiAction::OpenFeatureFeedback);
            }
        });
        return;
    }
    look::boxed(ui, p, |ui| {
        if matches!(st.feedback_status, Some(Ok(_))) {
            ui.label(RichText::new("Sent. Thank you").font(semibold(15.0)).color(p.fg));
            ui.add_space(3.0);
            look::note(ui, p, "I passed your comment on.");
            ui.add_space(10.0);
            look::buttons(ui, |ui| {
                if look::button(ui, p, "Send another", Kind::Plain, true, "").clicked() {
                    out.push(UiAction::FocusHelpFeedback);
                }
                if look::button(ui, p, "Close", Kind::Plain, true, "").clicked() {
                    (st.page.writing, st.feedback_status) = (false, None);
                }
            });
            return;
        }
        let sending = st.feedback_sending;
        let id = Id::new(crate::ui::HELP_FEEDBACK_INPUT_ID);
        ui.add_enabled_ui(!sending, |ui| {
            ui.label(RichText::new("Your comment").font(semibold(15.0)).color(p.fg));
            ui.add_space(5.0);
            let text = look::lines(ui, p, id, &mut st.feedback_draft, "Your comment", "What works? What doesn't? Type it, or say it", 4);
            if asked {
                text.scroll_to_me(Some(Align::Center));
                if !sending {
                    text.request_focus();
                }
            }
            ui.add_space(5.0);
            look::note(ui, p, "It goes privately to the person who makes Draftr. It holds only what you type and your version. No account needed.");
            look::field_name(ui, p, "Want a reply? Leave an email or handle", "");
            let width = ui.available_width();
            look::field(ui, p, Id::new(crate::ui::HELP_FEEDBACK_CONTACT_ID), &mut st.feedback_contact, "Email or handle, if you want a reply", "Leave empty to stay anonymous", width);
        });
        ui.add_space(12.0);
        let (long, reply) = (st.feedback_draft.chars().count(), st.feedback_contact.chars().count());
        for (n, most, what) in [(long, MAX_FEEDBACK_COMMENT_CHARS, "Your comment"), (reply, MAX_FEEDBACK_CONTACT_CHARS, "The email or handle")] {
            if n > most {
                look::wrong(ui, p, &format!("{what} is too long. It has {n} letters, and {most} fit."));
                ui.add_space(8.0);
            }
        }
        if let Some(Err(why)) = &st.feedback_status {
            look::wrong(ui, p, "I couldn't send it. Your comment is still here.");
            look::note(ui, p, why);
            ui.add_space(8.0);
        }
        if sending {
            if look::working(ui, p, "Sending") {
                out.push(UiAction::CancelHelpFeedback);
            }
            return;
        }
        look::buttons(ui, |ui| {
            let ready = !st.feedback_draft.trim().is_empty() && long <= MAX_FEEDBACK_COMMENT_CHARS && reply <= MAX_FEEDBACK_CONTACT_CHARS;
            if look::button(ui, p, "Send comment", Kind::Main, ready, "").clicked() {
                out.push(UiAction::SubmitHelpFeedback);
            }
            if long + reply > 0 && look::button(ui, p, "Clear", Kind::Plain, true, "").clicked() {
                out.push(UiAction::ClearHelpFeedback);
            }
            if look::button(ui, p, "Close", Kind::Plain, true, "Keeps what you wrote").clicked() {
                st.page.writing = false;
            }
            if long > 0 {
                look::note(ui, p, &format!("{long} of {MAX_FEEDBACK_COMMENT_CHARS}"));
            }
        });
    });
}
