//! Meet as drawn for the two redesigns: every feature Original has is there and does its job, and
//! nothing overlaps in any window.
use super::look_home_tests::{Seen, Stage, LOOKS, WINDOWS};
use super::*;
use crate::look_style::{Look, LookPages};
use crate::meeting::{MeetingNote, Speaker, TranscriptSegment};
use crate::scratchpad::FolderScope;
use crate::theme::LayoutId;
use crate::ui::{FeatureWindow, MeetPart};
use eframe::egui::{Event, Key};

const CALL: u64 = 7;

fn said(speaker: Speaker, id: Option<u8>, start: u64, end: u64, text: &str) -> TranscriptSegment {
    TranscriptSegment { speaker, speaker_id: id, start_ms: start * 1000, end_ms: end * 1000, text: text.into() }
}

fn calls() -> Vec<MeetingNote> {
    let day = storage::local_today_ymd();
    vec![
        MeetingNote {
            id: CALL,
            ts: format!("{:04}-{:02}-{:02} 10:00", day.0, day.1, day.2),
            title: "Team call".into(),
            duration_secs: 2520,
            loopback_used: true,
            summary: "We approved the new onboarding checklist and moved the launch to Thursday.".into(),
            action_items: vec!["Send the checklist to Dana".into(), "Book the room".into()],
            transcript: "Shall we move the launch? Yes, Thursday works better. Then I will tell everyone.".into(),
            segments: vec![
                said(Speaker::Microphone, None, 2, 9, "Shall we move the launch?"),
                said(Speaker::SystemAudio, Some(1), 62, 70, "Yes, Thursday works better."),
                said(Speaker::Microphone, None, 75, 80, "Then I will tell everyone."),
            ],
            ..Default::default()
        },
        MeetingNote { id: 8, ts: "2025-11-25 16:30".into(), title: "Budget".into(), duration_secs: 40, summary: "Kept it the same.".into(), incomplete: true, ..Default::default() },
    ]
}

fn meet(label: &str) -> (std::path::PathBuf, DraftrApp) {
    let path = close_policy_tests::test_profile(label);
    let mut app = close_policy_tests::make_test_app(&path);
    app.meeting_ui.notes = calls();
    app.folders.create_folder("Clients", FolderScope::Meetings, 1).unwrap();
    let own = crate::meeting_qa::MeetingTemplate { id: "mine".into(), name: "Sprint review".into(), sections: vec!["Wins".into()], ..Default::default() };
    app.meeting_templates.push(own);
    (path, app)
}

fn windows() -> impl Iterator<Item = (LayoutId, bool, f32, f32)> {
    WINDOWS.into_iter().filter(|w| !w.1)
}

/// Opens the first call the way a person would.
fn open(stage: &Stage, app: &mut DraftrApp) {
    if !stage.run(app, vec![]).says("Make something") {
        stage.click(app, "Team call.");
    }
}

#[track_caller]
fn has(does: &[UiAction], right: impl Fn(&UiAction) -> bool, at: &str) {
    assert!(does.iter().any(right), "{at} did not do its job");
}

fn fresh(app: &mut DraftrApp) {
    app.meeting_ui = crate::ui::MeetingUiState { notes: calls(), include_system_audio: true, selected_template_id: "general-sync".into(), ..Default::default() };
    app.meeting_qa = Default::default();
}

#[test]
fn everything_before_a_call_is_still_in_reach() {
    let (path, mut app) = meet("look-meet-start");
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            fresh(&mut app);
            let stage = Stage::at(&mut app, look, window, Page::Meetings);
            has(&stage.click(&mut app, "Meeting options"), |a| matches!(a, UiAction::OpenFeatureOptions { window: FeatureWindow::Meetings, .. }), &at);
            has(&stage.click(&mut app, "Start meeting"), |a| matches!(a, UiAction::MeetingStart), &at);
            has(&stage.click(&mut app, "Computer sound is on"), |a| matches!(a, UiAction::MeetingToggleSystemAudio(false)), &at);
            stage.click(&mut app, "Computer sound is off");
            stage.click(&mut app, "Summary template: General Sync");
            stage.click(&mut app, "Sprint review");
            assert_eq!(app.meeting_ui.selected_template_id, "mine", "{at}");
            // The microphone is on the page only where the side menu doesn't show it.
            let seen = stage.run(&mut app, vec![]);
            assert_eq!(seen.named.iter().filter(|(n, _)| n.starts_with("Mic: ")).count(), 1, "{at}");

            app.meeting_ui.status_text = "Summary failed: the local AI is not running.".into();
            has(&stage.click(&mut app, "Open speech and AI settings"), |a| matches!(a, UiAction::GoSettingsSection(crate::ui::SettingsSection::VoiceAi)), &at);
            app.meeting_ui.status_text.clear();

            // Finding a call.
            app.meeting_ui.filter = "budget".into();
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("1 of 2 calls") && !seen.named.iter().any(|(n, _)| n.starts_with("Team call.")), "{at}");
            app.meeting_ui.filter = "nothing like this".into();
            assert!(stage.run(&mut app, vec![]).says("No call has"), "{at}");
            stage.click(&mut app, "Clear the search");
            assert!(app.meeting_ui.filter.is_empty(), "{at}");
            stage.click(&mut app, "Show calls in: All folders");
            stage.click(&mut app, "Clients (0)");
            assert!(stage.run(&mut app, vec![]).says("No calls in this folder yet."), "{at}");
            stage.click(&mut app, "Show all folders");
            stage.click(&mut app, "Show calls in: All folders");
            stage.click(&mut app, "New folder");
            stage.click(&mut app, "Folder name");
            stage.run(&mut app, vec![Event::Text("Family".into())]);
            stage.click(&mut app, "Color 3");
            has(&stage.click(&mut app, "Add folder"), |a| matches!(a, UiAction::FolderCreate { name, scope: FolderScope::Meetings, color_slot: 2 } if name == "Family"), &at);

            for anchor in ["meetings.record", "meetings.list"] {
                assert!(app.tour_registry.rect_of(anchor).is_some(), "{at}: the tour can't find {anchor}");
            }
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn everything_about_a_call_is_still_in_reach() {
    let (path, mut app) = meet("look-meet-call");
    let clients = app.folders.folders_for_scope(FolderScope::Meetings)[0].id.clone();
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            fresh(&mut app);
            let stage = Stage::at(&mut app, look, window, Page::Meetings);
            open(&stage, &mut app);
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("Today, 10:00") && seen.says("42 min") && seen.says("your mic") && seen.says("0 of 2 done"), "{at}");
            has(&stage.click(&mut app, "Delete call"), |a| matches!(a, UiAction::MeetingDelete(id) if id == "7"), &at);

            // Its name.
            stage.click(&mut app, "Call name");
            stage.run(&mut app, vec![Event::Text(" with Dana".into())]);
            let does = stage.run(&mut app, vec![key(Key::Enter)]).actions;
            has(&does, |a| matches!(a, UiAction::MeetingRenameTitle { note_id: CALL, title } if title.contains("with Dana") && title.contains("Team call")), &at);

            stage.click(&mut app, "Folder: No folder");
            has(&stage.click(&mut app, "Clients"), |a| matches!(a, UiAction::MeetingSetFolder { folder_id: Some(id), .. } if *id == clients), &at);

            // Summary and tasks.
            has(&stage.click(&mut app, "Copy summary"), |a| matches!(a, UiAction::CopyText(t, _) if t.contains("onboarding checklist") && t.contains("Book the room")), &at);
            has(&stage.click(&mut app, "Summarize again"), |a| matches!(a, UiAction::MeetingResummarize(CALL)), &at);
            has(&stage.click(&mut app, "Book the room"), |a| matches!(a, UiAction::MeetingToggleActionItem { note_id: CALL, item_index: 1 }), &at);
            has(&stage.click(&mut app, "Copy tasks"), |a| matches!(a, UiAction::CopyText(t, _) if t.contains("- Book the room")), &at);
            stage.click(&mut app, "Template for this call: General Sync");
            let does = stage.click(&mut app, "Sprint review");
            has(&does, |a| matches!(a, UiAction::MeetingSetTemplate { note_id: CALL, template_id } if template_id == "mine"), &at);
            assert!(stage.run(&mut app, vec![]).says("You picked Sprint review"), "{at}");

            // My notes are saved when you leave the box.
            stage.click(&mut app, "My notes");
            stage.click(&mut app, "My notes on this call");
            stage.run(&mut app, vec![Event::Text("Ask about parking".into())]);
            assert!(app.meeting_ui.dirty_my_notes.is_some(), "{at}");
            has(&stage.click(&mut app, "Call name"), |a| matches!(a, UiAction::MeetingSetMyNotes { note_id: CALL, my_notes } if my_notes == "Ask about parking"), &at);
            app.meeting_ui.dirty_my_notes = Some((8, "Typed on the other call".into(), Instant::now()));
            stage.click(&mut app, "My notes on this call");
            let does = stage.run(&mut app, vec![Event::Text("!".into())]).actions;
            has(&does, |a| matches!(a, UiAction::MeetingSetMyNotes { note_id: 8, my_notes } if my_notes == "Typed on the other call"), &at);
            app.meeting_ui.dirty_my_notes = None;
            stage.click(&mut app, "Transcript");

            // The transcript and who said it.
            has(&stage.click(&mut app, "Copy transcript"), |a| matches!(a, UiAction::CopyText(t, _) if t.contains("Thursday works better")), &at);
            stage.click(&mut app, "Change speaker for this turn, Speaker 1");
            has(&stage.click(&mut app, "Speaker 2"), |a| matches!(a, UiAction::MeetingChangeSpeaker(e) if e.target == Some(2) && e.original.len() == 1), &at);
            stage.click(&mut app, "Name for Speaker 1");
            stage.run(&mut app, vec![Event::Text("Alex".into())]);
            has(&stage.click(&mut app, "Rename everywhere"), |a| matches!(a, UiAction::MeetingRenameSpeaker { default_label, display_name, .. } if default_label == "Speaker 1" && display_name == "Alex"), &at);
            assert!(app.meeting_ui.speaker_picker.is_none(), "{at}");
            app.meeting_ui.undo_speaker_rename = Some((CALL, "Speaker 1".into(), None));
            has(&stage.click(&mut app, "Undo"), |a| matches!(a, UiAction::MeetingUndoSpeakerRename), &at);
            app.meeting_ui.undo_speaker_rename = None;
            app.meeting_ui.undo_speaker = Some(crate::meeting::SpeakerChange { note_id: CALL, original: vec![], names: Default::default(), target: None });
            has(&stage.click(&mut app, "Undo"), |a| matches!(a, UiAction::MeetingChangeSpeaker(_)), &at);
            app.meeting_ui.undo_speaker = None;

            app.meeting_ui.last_deleted_note = Some(calls().remove(1));
            assert!(stage.run(&mut app, vec![]).says("Deleted Budget"), "{at}");
            has(&stage.click(&mut app, "Undo"), |a| matches!(a, UiAction::MeetingUndoDelete), &at);
            stage.click(&mut app, "Dismiss");
            assert!(app.meeting_ui.last_deleted_note.is_none(), "{at}");
            app.meeting_ui.ready_banner_note_id = Some(8);
            stage.click(&mut app, "Read it");
            assert_eq!((app.meeting_ui.selected_meeting_id, app.meeting_ui.ready_banner_note_id), (Some(8), None), "{at}");
            assert!(stage.run(&mut app, vec![]).says(crate::file_import::INCOMPLETE_WARNING.split('.').next().unwrap()), "{at}");
            assert!(app.tour_registry.rect_of("meetings.reader").is_some(), "{at}");
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

fn key(key: Key) -> Event {
    Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }
}

#[test]
fn asking_and_making_something_work_from_a_call() {
    let (path, mut app) = meet("look-meet-ask");
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            fresh(&mut app);
            let stage = Stage::at(&mut app, look, window, Page::Meetings);
            open(&stage, &mut app);
            app.meeting_ui.ask_input = "what did we decide?".into();
            has(&stage.click(&mut app, "Ask"), |a| matches!(a, UiAction::MeetingAsk { meeting_id: Some(CALL), question } if question == "what did we decide?"), &at);
            stage.click(&mut app, "Search all my calls");
            has(&stage.click(&mut app, "Ask"), |a| matches!(a, UiAction::MeetingAsk { meeting_id: None, .. }), &at);

            app.meeting_qa.running = true;
            has(&stage.click(&mut app, "Cancel"), |a| matches!(a, UiAction::MeetingCancelAsk), &at);
            app.meeting_qa = crate::engine::MeetingQaState {
                version: 3,
                meeting_id: Some(CALL),
                question: "What about the launch?".into(),
                answer: "It moved to Thursday [01:02].".into(),
                used_llm: true,
                ..Default::default()
            };
            assert!(stage.run(&mut app, vec![]).says("What about the launch?"), "{at}");
            has(&stage.click(&mut app, "Copy answer"), |a| matches!(a, UiAction::CopyText(t, _) if t.starts_with("It moved to Thursday")), &at);
            stage.click(&mut app, "Go to 01:02");
            assert_eq!(app.meeting_ui.jump_to_timestamp_secs, Some(62), "{at}");
            assert!(stage.run(&mut app, vec![]).says("Yes, Thursday works better."), "{at}");
            stage.click(&mut app, "Stop showing 01:02");
            assert_eq!(app.meeting_ui.jump_to_timestamp_secs, None, "{at}");
            stage.click(&mut app, "Close answer");
            assert!(!stage.run(&mut app, vec![]).says("It moved to Thursday"), "{at}");
            app.meeting_qa = crate::engine::MeetingQaState { version: 4, error: Some("The AI stopped.".into()), ..Default::default() };
            assert!(stage.run(&mut app, vec![]).says("The AI stopped."), "{at}: a new problem has to show after the last answer was closed");
            app.meeting_qa = Default::default();

            // Everything Draftr can make, on its own page.
            stage.click(&mut app, "Make something");
            let seen = stage.run(&mut app, vec![]);
            for skill in &app.meeting_skills {
                assert!(seen.named.iter().any(|(n, _)| *n == format!("Make {}", skill.name)), "{at}: {}", skill.name);
            }
            assert_eq!(app.meeting_skills.len(), 12, "{at}");
            let skill = app.meeting_skills[3].clone();
            has(&stage.click(&mut app, &format!("Make {}", skill.name)), |a| matches!(a, UiAction::MeetingRunSkill { note_id: CALL, skill_id } if *skill_id == skill.id), &at);
            assert_eq!(app.meeting_ui.part, MeetPart::Calls, "{at}");
            app.meeting_ui.skill_running = true;
            app.meeting_ui.skill_progress = Some((2, 5));
            assert!(stage.run(&mut app, vec![]).says("part 2 of 5"), "{at}");
            has(&stage.click(&mut app, "Cancel"), |a| matches!(a, UiAction::MeetingCancelSkill), &at);
            app.meeting_ui.skill_running = false;
            app.meeting_ui.skill_error = Some("The local AI is not running.".into());
            has(&stage.click(&mut app, "Open speech and AI settings"), |a| matches!(a, UiAction::GoSettingsSection(_)), &at);
            stage.click(&mut app, "Close");
            assert!(app.meeting_ui.skill_error.is_none(), "{at}");
            app.meeting_ui.skill_output = Some((skill.name.clone(), "Launch is Thursday [01:02].".into()));
            app.meeting_ui.skill_note_id = Some(CALL);
            has(&stage.click(&mut app, "Copy"), |a| matches!(a, UiAction::CopyText(t, _) if t.contains("Launch is Thursday")), &at);
            has(&stage.click(&mut app, "Send to Prompt Lab"), |a| matches!(a, UiAction::TransformSendToLab(t) if t.contains("Launch is Thursday")), &at);
            stage.click(&mut app, "Go to 01:02");
            assert_eq!(app.meeting_ui.jump_to_timestamp_secs, Some(62), "{at}");
            stage.click(&mut app, "Close");
            assert!(app.meeting_ui.skill_output.is_none(), "{at}");
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn templates_can_be_added_and_deleted() {
    let (path, mut app) = meet("look-meet-templates");
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            fresh(&mut app);
            let stage = Stage::at(&mut app, look, window, Page::Meetings);
            stage.click(&mut app, "Summary template: General Sync");
            stage.click(&mut app, "Add or delete templates");
            let seen = stage.run(&mut app, vec![]);
            for t in &app.meeting_templates {
                assert!(seen.says(&t.name), "{at}: {}", t.name);
            }
            has(&stage.click(&mut app, "Delete Sprint review"), |a| matches!(a, UiAction::MeetingDeleteCustomTemplate(id) if id == "mine"), &at);
            stage.click(&mut app, "New template");
            assert!(!stage.click(&mut app, "Save template").iter().any(|a| matches!(a, UiAction::MeetingAddCustomTemplate { .. })), "{at}: it needs a name");
            app.meeting_ui.custom_template_name = "Retro".into();
            app.meeting_ui.custom_template_sections = "Wins, , Blockers ".into();
            has(&stage.click(&mut app, "Save template"), |a| matches!(a, UiAction::MeetingAddCustomTemplate { name, sections, .. } if name == "Retro" && sections == &["Wins", "Blockers"]), &at);
            stage.click(&mut app, "Cancel");
            stage.click(&mut app, "Back to Meet");
            assert!(stage.run(&mut app, vec![]).says("Remember the whole call"), "{at}");
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

fn recording(app: &mut DraftrApp) {
    fresh(app);
    app.meeting_ui.active = true;
    app.meeting_ui.elapsed_secs = 723.0;
    (app.meeting_ui.mic_level, app.meeting_ui.system_level) = (0.1, 0.05);
    app.meeting_ui.live_segments = calls().remove(0).segments;
}

#[test]
fn a_running_call_can_be_stopped_noted_and_thrown_away_only_on_purpose() {
    let (path, mut app) = meet("look-meet-live");
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            recording(&mut app);
            let stage = Stage::at(&mut app, look, window, Page::Meetings);
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("12:03") && seen.says("Yes, Thursday works better.") && seen.says("Your mic") && seen.says("Computer sound"), "{at}");
            has(&stage.click(&mut app, "Stop and summarize"), |a| matches!(a, UiAction::MeetingStopAndSummarize), &at);
            stage.click(&mut app, "Your notes");
            has(&stage.run(&mut app, vec![Event::Text("Parking".into())]).actions, |a| matches!(a, UiAction::MeetingSetLiveNotes(t) if t == "Parking"), &at);
            app.meeting_ui.mic_muted_for_dictation = true;
            assert!(stage.run(&mut app, vec![]).says("You're dictating"), "{at}");

            // The menu doesn't repeat the clock and Stop next to this page. On other pages it has them.
            if window.0 == LayoutId::Sidebar && window.2 >= 1000.0 {
                assert_eq!(seen.texts.iter().filter(|(t, _)| t.contains("12:03")).count(), 1, "{at}");
                app.page = Page::Scratchpad;
                assert!(stage.run(&mut app, vec![]).says("12:03"), "{at}");
                app.page = Page::Meetings;
            }

            // Cancel asks first.
            assert!(stage.click(&mut app, "Cancel this recording").is_empty(), "{at}: Cancel must ask first");
            assert!(stage.run(&mut app, vec![]).says("Throw this recording away?"), "{at}");
            assert!(stage.click(&mut app, "Keep recording").is_empty(), "{at}");
            stage.click(&mut app, "Cancel this recording");
            has(&stage.click(&mut app, "Throw it away"), |a| matches!(a, UiAction::MeetingCancel), &at);

            // Past calls stay readable, with the way back on top.
            stage.click(&mut app, "Look at past calls");
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("Recording, 12:03") && !seen.says("Start meeting"), "{at}");
            has(&stage.click(&mut app, "Stop and summarize"), |a| matches!(a, UiAction::MeetingStopAndSummarize), &at);
            stage.click(&mut app, "Look at past calls");
            stage.click(&mut app, "Back to the recording");
            assert!(!app.meeting_ui.browse_archive_during_live, "{at}");

            app.meeting_ui.active = false;
            app.meeting_ui.summarizing = true;
            assert!(stage.run(&mut app, vec![]).says("Writing your summary"), "{at}");
            has(&stage.click(&mut app, "Stop writing the summary"), |a| matches!(a, UiAction::MeetingCancel), &at);
            for anchor in ["meetings.record", "meetings.busy"] {
                assert!(app.tour_registry.rect_of(anchor).is_some(), "{at}: the tour can't find {anchor}");
            }
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

/// The page as it is after the recorder reports this state.
fn recorder_says(app: &mut DraftrApp, set: impl FnOnce(&mut crate::engine::MeetingState)) {
    set(&mut app.core.meeting.lock().unwrap());
    super::sync_meeting_ui_from_core(&mut app.meeting_ui, &mut Some(0), &app.core);
}

#[test]
fn a_call_recorded_without_the_computers_sound_says_so() {
    let (path, mut app) = meet("look-meet-mic-only");
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            recording(&mut app);
            let stage = Stage::at(&mut app, look, window, Page::Meetings);
            recorder_says(&mut app, |m| {
                m.active = true;
                m.loopback_active = true;
                m.loopback_warning = None;
                m.status = crate::audio::meeting_status_text("Desk mic", Some("Speakers"));
            });
            let seen = stage.run(&mut app, vec![]);
            assert!(!seen.says("I can't hear the computer's sound") && !seen.says("Computer sound is off"), "{at}");
            recorder_says(&mut app, |m| {
                m.loopback_active = false;
                m.loopback_warning = Some("system audio loopback unavailable: no device".into());
                m.status = crate::audio::meeting_status_text("Desk mic", None);
            });
            let seen = stage.run(&mut app, vec![]);
            // In a small window the sentence goes over several lines, and each line is a text of its own.
            let words = seen.texts.iter().map(|t| t.0.trim()).collect::<Vec<_>>().join(" ");
            assert!(words.contains("I can't hear the computer's sound, so other people are not being recorded."), "{at}: {words}");
            assert!(seen.says("Computer sound is off"), "{at}");
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn cancel_asks_first_until_the_whole_call_is_written_down() {
    let (path, mut app) = meet("look-meet-last-words");
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            recording(&mut app);
            let stage = Stage::at(&mut app, look, window, Page::Meetings);
            recorder_says(&mut app, |m| {
                (m.active, m.transcribing, m.summarizing) = (false, true, false);
                m.status = "Transcribing remaining audio…".into();
            });
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("Writing the last words") && !seen.says("Writing your summary"), "{at}");
            assert!(!seen.says("Everything that was said is kept"), "{at}: the end isn't kept yet");
            assert!(stage.click(&mut app, "Stop now").is_empty(), "{at}: Cancel must ask first");
            assert!(stage.run(&mut app, vec![]).says("The end of the call isn't written down yet."), "{at}");
            assert!(stage.click(&mut app, "Keep going").is_empty(), "{at}");
            stage.click(&mut app, "Stop now");
            has(&stage.click(&mut app, "Stop and lose it"), |a| matches!(a, UiAction::MeetingCancel), &at);

            // Once everything is written down, only the summary can be stopped, and nothing is lost.
            stage.click(&mut app, "Stop now");
            recorder_says(&mut app, |m| {
                m.summarizing = true;
                m.status = "Summarizing meeting…".into();
            });
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("Writing your summary") && seen.says("Everything that was said is kept") && !seen.says("Stop and lose it"), "{at}");
            has(&stage.click(&mut app, "Stop writing the summary"), |a| matches!(a, UiAction::MeetingCancel), &at);
            recorder_says(&mut app, |m| (m.transcribing, m.summarizing) = (false, false));
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn a_question_about_throwing_away_never_outlives_the_recording() {
    let (path, mut app) = meet("look-meet-confirm");
    recording(&mut app);
    let stage = Stage::at(&mut app, Look::Line, WINDOWS[0], Page::Meetings);
    stage.click(&mut app, "Cancel this recording");
    app.meeting_ui.active = false;
    stage.run(&mut app, vec![]);
    app.meeting_ui.active = true;
    assert!(!stage.run(&mut app, vec![]).says("Throw this recording away?"));

    // The same when the next recording starts before this page is seen again.
    stage.click(&mut app, "Cancel this recording");
    recorder_says(&mut app, |m| m.active = false);
    recorder_says(&mut app, |m| m.active = true);
    assert!(!stage.run(&mut app, vec![]).says("Throw this recording away?"));
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn bars_show_who_spoke_and_a_click_goes_there() {
    let (path, mut app) = meet("look-meet-bars");
    for look in LOOKS {
        fresh(&mut app);
        let stage = Stage::at(&mut app, look, WINDOWS[0], Page::Meetings);
        stage.click(&mut app, "Transcript");
        let seen = stage.run(&mut app, vec![]);
        let lane = |name: &str| seen.named.iter().find(|(n, _)| n.starts_with(name)).unwrap_or_else(|| panic!("{look:?}: no {name}")).1;
        let (you, them) = (lane("When You spoke, 2 times"), lane("When Speaker 1 spoke, 1 time"));
        // The other voice spoke at 1:02 of a transcript that ends at 1:20.
        stage.press(&mut app, pos2(you.right() - 4.0, you.center().y));
        assert_eq!(app.meeting_ui.jump_to_timestamp_secs, Some(75), "{look:?}");
        stage.press(&mut app, pos2(you.left() + 100.0, you.center().y));
        assert_eq!(app.meeting_ui.jump_to_timestamp_secs, Some(2), "{look:?}");
        stage.press(&mut app, them.center());
        assert_eq!(app.meeting_ui.jump_to_timestamp_secs, Some(62), "{look:?}");
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn the_list_stays_beside_the_open_call_and_can_be_hidden() {
    let (path, mut app) = meet("look-meet-list");
    for look in LOOKS {
        fresh(&mut app);
        let stage = Stage::at(&mut app, look, WINDOWS[0], Page::Meetings);
        stage.click(&mut app, "Budget.");
        let seen = stage.run(&mut app, vec![]);
        assert!(seen.says("Kept it the same.") && seen.says("Team call"), "{look:?}: one click opens any call");
        assert!(!seen.says("All calls"), "{look:?}");
        stage.click(&mut app, "Hide list");
        assert!(!stage.run(&mut app, vec![]).says("Team call"), "{look:?}");
        stage.click(&mut app, "Show list");
        // A small window shows one at a time.
        fresh(&mut app);
        let stage = Stage::at(&mut app, look, WINDOWS[5], Page::Meetings);
        assert!(!stage.run(&mut app, vec![]).says("Make something"), "{look:?}");
        stage.click(&mut app, "Budget.");
        assert!(!stage.run(&mut app, vec![]).says("Start meeting"), "{look:?}");
        stage.click(&mut app, "All calls");
        assert!(stage.run(&mut app, vec![]).says("Start meeting"), "{look:?}");
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn escape_closes_one_thing_at_a_time() {
    let (path, mut app) = meet("look-meet-escape");
    recording(&mut app);
    let stage = Stage::at(&mut app, Look::CommandDeck, WINDOWS[5], Page::Meetings);
    let escape = |app: &mut DraftrApp| {
        stage.ctx.begin_pass(egui::RawInput { events: vec![key(Key::Escape)], ..Default::default() });
        app.shortcuts(&stage.ctx);
        let _ = stage.ctx.end_pass();
    };
    app.meeting_ui.confirm_discard = true;
    escape(&mut app);
    assert!(!app.meeting_ui.confirm_discard && app.meeting_ui.active);
    app.meeting_ui.active = false;
    app.meeting_ui.compact_detail_open = true;
    app.meeting_ui.part = MeetPart::Make;
    escape(&mut app);
    assert!(app.meeting_ui.part == MeetPart::Calls && app.meeting_ui.compact_detail_open);
    escape(&mut app);
    assert!(!app.meeting_ui.compact_detail_open);
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn meet_text_never_runs_into_other_text_or_off_the_window() {
    let (path, mut app) = meet("look-meet-overlap");
    app.storage_warnings = vec!["Your notes could not be saved. Check that the disk is not full.".into()];
    let mut wrong = Vec::new();
    for look in LOOKS {
        for window in windows() {
            for state in ["empty", "start", "status", "folder", "summary", "transcript", "voice", "notes", "answer", "made", "make", "templates", "new template", "live", "sure", "mic only", "last words", "lose it", "writing", "browsing", "none found"] {
                let at = format!("{look:?} {window:?} {state}");
                fresh(&mut app);
                app.meeting_ui.notes[0].title = "Weekly planning with the design, sales and support teams".into();
                let stage = Stage::at(&mut app, look, window, Page::Meetings);
                match state {
                    "empty" => app.meeting_ui.notes.clear(),
                    "start" => {}
                    "status" => app.meeting_ui.status_text = "I can't hear the computer's sound, so only your mic is recorded. Check the local AI too.".into(),
                    "folder" => {
                        stage.click(&mut app, "Show calls in: All folders");
                        stage.click(&mut app, "New folder");
                    }
                    "none found" => app.meeting_ui.filter = "zebra crossing".into(),
                    "live" | "sure" => {
                        recording(&mut app);
                        app.meeting_ui.confirm_discard = state == "sure";
                        app.meeting_ui.include_system_audio = state == "sure";
                    }
                    "mic only" => {
                        recording(&mut app);
                        app.meeting_ui.system_sound_failed = true;
                    }
                    "last words" | "lose it" => {
                        (app.meeting_ui.summarizing, app.meeting_ui.last_words) = (true, true);
                        app.meeting_ui.confirm_discard = state == "lose it";
                    }
                    "writing" => app.meeting_ui.summarizing = true,
                    "browsing" => {
                        recording(&mut app);
                        app.meeting_ui.browse_archive_during_live = true;
                    }
                    "templates" => app.meeting_ui.part = MeetPart::Templates,
                    "new template" => {
                        app.meeting_ui.part = MeetPart::Templates;
                        app.meeting_ui.custom_template_open = true;
                    }
                    _ => {
                        app.meeting_ui.compact_detail_open = true;
                        app.meeting_ui.undo_speaker_rename = Some((CALL, "Speaker 1".into(), None));
                        stage.run(&mut app, vec![]);
                        match state {
                            "make" => app.meeting_ui.part = MeetPart::Make,
                            "notes" => _ = stage.click(&mut app, "My notes"),
                            "answer" => {
                                app.meeting_qa = crate::engine::MeetingQaState { version: 9, meeting_id: Some(8), question: "What about the launch?".into(), answer: "It moved to Thursday [01:02], and Dana gets the checklist [01:15].".into(), ..Default::default() };
                            }
                            "made" => app.meeting_ui.skill_output = Some(("Follow-up email".into(), "Hi all, the launch is on Thursday [01:02].".into())),
                            "transcript" => _ = stage.click(&mut app, "Transcript"),
                            "voice" => {
                                stage.click(&mut app, "Transcript");
                                stage.click(&mut app, "Change speaker for this turn");
                            }
                            _ => {}
                        }
                    }
                }
                stage.run(&mut app, vec![]);
                let mut seen = stage.run(&mut app, vec![]);
                // During a call the narrowest Desk bar scrolls sideways, in Original too.
                seen.cut.retain(|t| window.0 != LayoutId::Desk || !["Settings", "More"].contains(&t.as_str()));
                assert!(seen.texts.len() > 10, "{at}: only {} texts", seen.texts.len());
                wrong.extend(seen.untidy(&at));
            }
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

fn bottom(seen: &Seen, name: &str) -> f32 {
    seen.named.iter().find(|(n, _)| n.starts_with(name)).unwrap_or_else(|| panic!("{name} is on the page")).1.bottom()
}

#[test]
fn the_next_step_shows_without_scrolling() {
    let (path, mut app) = meet("look-meet-fold");
    for look in LOOKS {
        for (window, dock) in [(WINDOWS[5], 56.0), (WINDOWS[2], 0.0)] {
            for (state, names) in [("start", ["Start meeting", "Your question"]), ("live", ["Stop and summarize", "Your notes"])] {
                if state == "live" { recording(&mut app) } else { fresh(&mut app) }
                let mut stage = Stage::at(&mut app, look, window, Page::Meetings);
                stage.size.y = window.3;
                stage.run(&mut app, vec![]);
                let seen = stage.run(&mut app, vec![]);
                for name in names {
                    let at = bottom(&seen, name);
                    assert!(at <= window.3 - dock, "{look:?} {window:?} {state}: {name} ends at {at}");
                }
            }
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn both_names_find_meet() {
    let (path, mut app) = meet("look-meet-names");
    for look in LOOKS {
        fresh(&mut app);
        let stage = Stage::at(&mut app, look, WINDOWS[0], Page::Meetings);
        let seen = stage.run(&mut app, vec![]);
        for name in ["Remember the whole call", "Meetings"] {
            assert_eq!(seen.texts.iter().filter(|(t, _)| t == name).count(), 1, "{look:?}: {name}");
        }
        for query in ["whole call", "meetings"] {
            assert!(app.build_palette_commands().iter().any(|(_, name, cmd)| matches!(cmd, PCmd::Go(Page::Meetings)) && name.to_lowercase().contains(query)), "{look:?}: {query}");
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn classic_and_original_keep_their_meetings_page() {
    let (path, mut app) = meet("look-meet-classic");
    for look in Look::ALL {
        fresh(&mut app);
        app.settings.look_pages = LookPages::Classic;
        let stage = Stage::at(&mut app, look, WINDOWS[0], Page::Meetings);
        let seen = stage.run(&mut app, vec![]);
        assert!(seen.says("Ask all meetings") && !seen.says("Remember the whole call"), "{look:?}");
        app.settings.look_pages = LookPages::New;
        assert_eq!(stage.run(&mut app, vec![]).says("Remember the whole call"), look != Look::Original, "{look:?}");
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

/// Every action the page Original draws can send. The new page has to be able to send it too.
pub(super) fn actions_in(code: &str) -> std::collections::BTreeSet<&str> {
    code.split("UiAction::").skip(1).map(|t| t.split(|c: char| !c.is_alphanumeric()).next().unwrap()).filter(|t| !t.is_empty()).collect()
}

#[test]
fn the_new_page_can_do_all_that_the_old_one_can() {
    let old = include_str!("../ui/meetings_history.rs");
    let old = &old[old.find("pub fn render_meetings(").unwrap()..old.find("pub fn render_history(").unwrap()];
    let new = actions_in(include_str!("../ui/meetings_history/page.rs"));
    let missing: Vec<_> = actions_in(old).into_iter().filter(|a| !new.contains(a)).collect();
    assert!(missing.is_empty(), "the new Meet page can't do {missing:?}");
}
