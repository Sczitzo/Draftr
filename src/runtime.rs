//! Non-rendering application state. The native shell drives this on the UI thread.
use crate::{
    cleanup,
    engine::{Core, UiEvent},
    meeting::MeetingNote,
    meeting_qa::{self, MeetingSkill, SkillStop},
    models,
    project_context::{self, ProjectFolderIndex},
    storage::{self, PromptProvider, Settings},
    tray::{Tray, TrayAction},
    updater,
    workspace::{LocalRequest, StageKind, Workspace},
};
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RetainedSource {
    App(usize),
    Workspace(u64),
}

#[derive(PartialEq, Eq)]
pub(crate) enum KeptRemoval {
    TemporaryOnly,
    WorkspaceChanged,
}

pub(crate) struct ActiveLabJob {
    pub(crate) id: u64,
    pub(crate) stage: StageKind,
    pub(crate) provider: PromptProvider,
    pub(crate) model: String,
    pub(crate) started_at: Instant,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) stream_chars: Arc<AtomicUsize>,
    pub(crate) json_output: bool,
}

pub(crate) enum ScanError {
    Invalid(&'static str),
    Spawn,
}

pub(crate) struct DraftrRuntime {
    pub(crate) skills: MeetingSkills,
    pub(crate) active_lab_job: Option<ActiveLabJob>,
    #[cfg(test)]
    pub(crate) lab_test_dispatches: Option<Vec<(PromptProvider, StageKind, bool)>>,
    pub(crate) lab_project_index: Option<ProjectFolderIndex>,
    pub(crate) lab_project_scan_gen: u64,
    pub(crate) workspace: Workspace,
    pub(crate) installer: Arc<models::InstallManager>,
    pub(crate) benchmarker: Arc<models::BenchmarkManager>,
    pub(crate) updater: Arc<updater::UpdateManager>,
    pub(crate) tray: Option<Tray>,
    pub(crate) retained: Vec<(String, String)>,
    pub(crate) retained_ids: Vec<u64>,
    next_retained_id: u64,
    pub(crate) workspace_retained: Vec<(u64, String, String)>,
}

impl DraftrRuntime {
    pub(crate) fn new(
        workspace: Workspace,
        updater: Arc<updater::UpdateManager>,
        tray: Option<Tray>,
    ) -> Self {
        Self {
            workspace,
            active_lab_job: None,
            skills: MeetingSkills::default(),
            #[cfg(test)]
            lab_test_dispatches: None,
            lab_project_index: None,
            lab_project_scan_gen: 0,
            installer: Arc::new(models::InstallManager::new()),
            benchmarker: Arc::new(models::BenchmarkManager::new()),
            updater,
            tray,
            retained: Vec::new(),
            retained_ids: Vec::new(),
            next_retained_id: 1,
            workspace_retained: Vec::new(),
        }
    }

    pub(crate) fn start_lab_project_scan(
        &mut self,
        core: Arc<Core>,
        trimmed: &str,
    ) -> Result<(), ScanError> {
        if project_context::is_disallowed_network_or_device_path(trimmed)
            || project_context::path_has_reserved_device_segment(trimmed)
        {
            return Err(ScanError::Invalid(
                "Network and device paths are not supported for project folders.",
            ));
        }
        self.lab_project_scan_gen = self.lab_project_scan_gen.wrapping_add(1);
        let gen = self.lab_project_scan_gen;
        let p_buf = PathBuf::from(trimmed);
        match std::fs::symlink_metadata(&p_buf) {
            Ok(meta) if project_context::is_reparse_or_symlink(&meta) => {
                return Err(ScanError::Invalid(
                    "Symlinked or junctioned folders cannot be attached as project folders.",
                ));
            }
            Ok(meta) if meta.is_dir() => {}
            _ => return Err(ScanError::Invalid("That folder could not be found.")),
        }
        let path_owned = trimmed.to_owned();
        std::thread::Builder::new()
            .name("lab-project-scan".into())
            .spawn(move || {
                let result = ProjectFolderIndex::scan_folder(&p_buf);
                core.emit(UiEvent::LabProjectScanned {
                    path: path_owned,
                    generation: gen,
                    result,
                });
            })
            .map(|_| ())
            .map_err(|_| ScanError::Spawn)
    }

    pub(crate) fn cancel_lab_job(&mut self) -> Option<ActiveLabJob> {
        let job = self.active_lab_job.take()?;
        job.cancel.store(true, Ordering::Release);
        self.workspace.cancel_local(job.id);
        Some(job)
    }

    pub(crate) fn run_workspace_stage(
        &mut self,
        core: Arc<Core>,
        request: LocalRequest,
        settings: Settings,
        provider: PromptProvider,
        model: String,
        draft_stamp: u64,
    ) -> std::io::Result<()> {
        let id = request.id;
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
        #[cfg(test)]
        if let Some(dispatches) = self.lab_test_dispatches.as_mut() {
            dispatches.push((provider, request.stage, settings.cloud_enabled));
            return Ok(());
        }
        let started = std::thread::Builder::new()
            .name("prompt-lab".into())
            .spawn(move || {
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
        started.map(|_| ())
    }

    // Final exit is separate from a refused quit and a pending updater restart.
    pub(crate) fn cancel_exit_jobs(&self, feedback: Option<Arc<AtomicBool>>) {
        self.installer.stop_for_exit();
        self.benchmarker.cancel();
        if let Some(cancel) = feedback {
            cancel.store(true, Ordering::Release);
        }
    }

    // Called after the shell has stopped the microphone monitor.
    pub(crate) fn shutdown_services(
        core: &Core,
        call_detect_stop: &AtomicBool,
        uninstall_ipc: impl FnOnce(),
    ) {
        core.stop_tts();
        core.live.shutdown();
        call_detect_stop.store(true, Ordering::Release);
        uninstall_ipc();
        core.shutdown_media_duck();
        crate::local_llm::supervisor().shutdown_blocking();
        crate::zonos::supervisor().shutdown_blocking();
        crate::winput::shutdown_clipboard();
        core.shutdown_speech();
    }

    pub(crate) fn poll_tray(&self) -> Option<Vec<TrayAction>> {
        self.tray.as_ref().map(Tray::poll)
    }

    pub(crate) const WORKSPACE_STACK_ID_BIT: u64 = 1_u64 << 63;

    pub(crate) fn refresh_workspace_retained(&mut self) {
        self.workspace_retained.clear();
        if let Some(Value::Array(rows)) = self.workspace.call("get_retained", &[]) {
            for row in rows {
                if let (Some(id), Some(text), Some(msg)) = (
                    row.get("id").and_then(Value::as_u64),
                    row.get("text").and_then(Value::as_str),
                    row.get("message").and_then(Value::as_str),
                ) {
                    self.workspace_retained
                        .push((id, text.to_owned(), msg.to_owned()));
                }
            }
        }
    }

    pub(crate) fn remove_kept(
        &mut self,
        ids: &[u64],
        previous_draft: &mut Option<u64>,
    ) -> Option<KeptRemoval> {
        if ids.is_empty() {
            return None;
        }
        let mut app = Vec::new();
        let mut workspace = Vec::new();
        for (i, id) in ids.iter().enumerate() {
            if ids[..i].contains(id) {
                return None;
            }
            match self.resolve_recovery_stack_id(*id) {
                Some((RetainedSource::App(idx), _)) => app.push(idx),
                Some((RetainedSource::Workspace(id), _)) => workspace.push(id),
                None => return None,
            }
        }
        // Disk can fail. Only drop the temporary copies after the whole write succeeds.
        if !self.workspace.remove_kept(&workspace) {
            return None;
        }
        app.sort_unstable();
        for idx in app.into_iter().rev() {
            self.remove_retained_at(idx, previous_draft);
        }
        Some(if workspace.is_empty() {
            KeptRemoval::TemporaryOnly
        } else {
            KeptRemoval::WorkspaceChanged
        })
    }

    pub(crate) fn sync_retained_ids(&mut self) {
        if self.retained_ids.len() > self.retained.len() {
            self.retained_ids.truncate(self.retained.len());
        }
        while self.retained_ids.len() < self.retained.len() {
            let id = self.next_retained_id.max(1) & !Self::WORKSPACE_STACK_ID_BIT;
            let id = if id == 0 { 1 } else { id };
            self.next_retained_id = (id.wrapping_add(1) & !Self::WORKSPACE_STACK_ID_BIT).max(1);
            self.retained_ids.push(id);
        }
    }

    pub(crate) fn remove_retained_at(
        &mut self,
        idx: usize,
        previous_draft: &mut Option<u64>,
    ) -> Option<(String, String)> {
        self.sync_retained_ids();
        if idx >= self.retained.len() {
            return None;
        }
        let removed_id = self.retained_ids.remove(idx);
        if *previous_draft == Some(removed_id) {
            *previous_draft = None;
        }
        Some(self.retained.remove(idx))
    }

    pub(crate) fn resolve_recovery_stack_id(
        &mut self,
        stack_id: u64,
    ) -> Option<(RetainedSource, String)> {
        self.sync_retained_ids();
        if stack_id & Self::WORKSPACE_STACK_ID_BIT != 0 {
            let ws_id = stack_id & !Self::WORKSPACE_STACK_ID_BIT;
            return self
                .workspace_retained
                .iter()
                .find(|(id, _, _)| *id == ws_id)
                .map(|(id, text, _)| (RetainedSource::Workspace(*id), text.clone()));
        }
        self.retained_ids
            .iter()
            .position(|id| *id == stack_id)
            .and_then(|idx| {
                self.retained
                    .get(idx)
                    .map(|(text, _)| (RetainedSource::App(idx), text.clone()))
            })
    }

    /// Newest temporary copies first, followed by saved workspace entries.
    pub(crate) fn recovery_stack_items(
        &mut self,
        previous_draft: Option<u64>,
        limit: usize,
    ) -> Vec<(u64, &str, &str)> {
        self.sync_retained_ids();
        let temporary = self
            .retained_ids
            .iter()
            .zip(&self.retained)
            .rev()
            .filter(|(id, _)| Some(**id) != previous_draft)
            .map(|(id, (text, reason))| (*id, text.as_str(), reason.as_str()));
        let saved = self
            .workspace_retained
            .iter()
            .rev()
            .map(|(id, text, reason)| {
                (
                    Self::WORKSPACE_STACK_ID_BIT | *id,
                    text.as_str(),
                    reason.as_str(),
                )
            });
        temporary
            .chain(saved)
            .filter(|(_, text, _)| !text.trim().is_empty())
            .take(limit)
            .collect()
    }
}

/// Captures the pre-mutation `Settings` baseline BEFORE applying first-launch transitions
/// (`last_seen_version` and clearing `pending_first_gui_launch`) so `persist_settings_rmw_at`'s
/// 3-way JSON merge recognizes and persists both transitions to disk.
pub(crate) fn prepare_startup_settings_baseline(
    settings: &mut Settings,
    is_fresh_install: bool,
    preview: bool,
) -> Settings {
    let saved_baseline = settings.clone();
    if is_fresh_install && !preview && settings.last_seen_version.is_empty() {
        settings.last_seen_version = updater::CURRENT_VERSION.to_owned();
    }
    if !preview && settings.pending_first_gui_launch {
        settings.pending_first_gui_launch = false;
    }
    if is_fresh_install && !preview {
        settings.privacy_notice_pending = true;
    }
    // Also for someone who left 1.30.0 at its privacy notice. It stays until the first launch is done.
    settings.first_launch_pending |= settings.privacy_notice_pending && !preview;
    saved_baseline
}

/// Whether the first launch, or only its speech part, opens by itself.
pub(crate) fn opens_first_launch(settings: &Settings, newcomer: bool, no_speech: bool) -> bool {
    newcomer || (no_speech && !settings.speech_setup_declined)
}

pub(crate) fn persist_settings_rmw_at(
    path: &std::path::Path,
    settings: &mut Settings,
    saved: &mut Settings,
) -> Result<(), String> {
    let desired = settings.clone();
    let baseline = saved.clone();
    let desired_val = serde_json::to_value(&desired).ok();
    let baseline_val = serde_json::to_value(&baseline).ok();
    let merged = storage::mutate_settings_locked_at(path, |disk| {
        let mut out = if let (
            Some(Value::Object(d_map)),
            Some(Value::Object(b_map)),
            Ok(Value::Object(mut disk_map)),
        ) = (
            desired_val.clone(),
            baseline_val.clone(),
            serde_json::to_value(&*disk),
        ) {
            // 3-way top-level JSON merge: apply only keys the GUI actually modified relative
            // to `baseline` so concurrent external writes (MCP/CLI/unknown future fields) survive.
            for (k, dv) in &d_map {
                if b_map.get(k) != Some(dv) {
                    disk_map.insert(k.clone(), dv.clone());
                }
            }
            for k in b_map.keys() {
                if !d_map.contains_key(k) {
                    disk_map.remove(k);
                }
            }
            serde_json::from_value::<Settings>(Value::Object(disk_map))
                .unwrap_or_else(|_| desired.clone())
        } else {
            let mut fallback = desired.clone();
            if desired.snippets == baseline.snippets {
                fallback.snippets = disk.snippets.clone();
            }
            if desired.vocab == baseline.vocab {
                fallback.vocab = disk.vocab.clone();
            }
            if desired.checklist_completed == baseline.checklist_completed {
                fallback.checklist_completed = disk.checklist_completed.clone();
            }
            fallback
        };
        if desired.checklist_completed != baseline.checklist_completed
            && disk
                .checklist_completed
                .iter()
                .any(|id| id == "dict_or_snippet")
            && !baseline
                .checklist_completed
                .iter()
                .any(|id| id == "dict_or_snippet")
            && !out
                .checklist_completed
                .iter()
                .any(|id| id == "dict_or_snippet")
        {
            out.checklist_completed.push("dict_or_snippet".into());
        }
        *disk = out;
    })?;
    *settings = merged.clone();
    *saved = merged;
    Ok(())
}

type SkillReply = (u64, u64, String, Result<String, String>);

#[derive(Default)]
pub(crate) struct MeetingSkills {
    seq: u64,
    active: Option<(Arc<AtomicBool>, Receiver<SkillReply>)>,
    /// `(part, parts)` while a long meeting is read, `(0, parts)` while the result is written.
    progress: Arc<Mutex<Option<(usize, usize)>>>,
}

impl MeetingSkills {
    pub(crate) fn is_running(&self) -> bool {
        self.active.is_some()
    }

    pub(crate) fn progress(&self) -> Option<(usize, usize)> {
        self.active.as_ref()?;
        *self.progress.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn cancel(&mut self) {
        if let Some((cancel, _)) = self.active.take() {
            cancel.store(true, Ordering::Release);
        }
    }

    fn begin(&mut self) -> (u64, Arc<AtomicBool>, SyncSender<SkillReply>) {
        self.cancel();
        self.seq = self.seq.wrapping_add(1).max(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::sync_channel(1);
        self.active = Some((cancel.clone(), rx));
        // A new cell per run, so a run that was replaced cannot report into this one.
        self.progress = Arc::default();
        (self.seq, cancel, tx)
    }

    pub(crate) fn start(
        &mut self,
        skill: &MeetingSkill,
        included_notes: Vec<MeetingNote>,
        note_id: u64,
        settings: &Settings,
        dictating: Arc<dyn Fn() -> bool + Send + Sync>,
        wake: crate::ui_wake::UiWake,
    ) {
        let settings = settings.with_meetings_ai_override();
        let skill = skill.clone();
        let (run, cancel, tx) = self.begin();
        let progress = self.progress.clone();
        let _ = std::thread::Builder::new()
            .name("meeting-skill".into())
            .spawn(move || {
                let result = meeting_qa::run_skill(
                    &skill,
                    &included_notes,
                    |part, parts| {
                        *progress.lock().unwrap_or_else(|e| e.into_inner()) = Some((part, parts));
                        wake();
                    },
                    |prompt| {
                        let canceled = SkillStop::GiveUp("Canceled.".into());
                        cleanup::run_between_dictations(&cancel, &*dictating, canceled, Some(SkillStop::Interrupted), |stop| {
                            let ai = match cleanup::resolve_local_endpoint_unless_cancelled(&settings, None, Some(stop)) {
                                cleanup::ResolvedLocalEndpoint::DeterministicFallback { reason } => {
                                    return Err(SkillStop::GiveUp(no_local_ai_message(&reason)));
                                }
                                ai => ai,
                            };
                            cleanup::run_resolved_local_chat(
                                &ai,
                                &prompt.system,
                                &prompt.user,
                                cleanup::MEETING_STEP_TIMEOUT,
                                meeting_qa::SKILL_MAX_TOKENS,
                                None,
                                true,
                                Some(stop),
                                None,
                            )
                            .map_err(SkillStop::ReadLess)
                        })
                    },
                );
                if !cancel.load(Ordering::Acquire) {
                    let _ = tx.send((run, note_id, skill.name, result));
                    wake();
                }
            });
    }

    pub(crate) fn poll(&mut self) -> Option<(u64, String, Result<String, String>)> {
        let (_, rx) = self.active.as_ref()?;
        let reply = match rx.try_recv() {
            Ok((run, note_id, name, result)) if run == self.seq => Some((note_id, name, result)),
            Err(TryRecvError::Disconnected) => None,
            _ => return None,
        };
        self.active = None;
        reply
    }
}

fn no_local_ai_message(reason: &str) -> String {
    if reason.trim().is_empty() {
        "No local AI model is ready. Open Settings -> Voice & AI to set up Built-in local AI or Ollama.".into()
    } else {
        reason.to_owned()
    }
}

pub(crate) fn run_local_text_prompt_with_model(
    settings: &Settings,
    system: &str,
    user: &str,
    max_tokens: u32,
    timeout: Duration,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<(String, String), String> {
    let resolved = cleanup::resolve_local_endpoint_for_settings(settings, None);
    let model_label = match &resolved {
        cleanup::ResolvedLocalEndpoint::BuiltIn(ep) => {
            crate::local_llm::find_catalog_entry(&ep.model_id)
                .map_or_else(|| ep.model_id.clone(), |e| e.name.to_owned())
        }
        cleanup::ResolvedLocalEndpoint::Ollama { model, .. } => model.clone(),
        cleanup::ResolvedLocalEndpoint::DeterministicFallback { reason } => {
            return Err(no_local_ai_message(reason));
        }
    };
    let text = cleanup::run_resolved_local_chat(
        &resolved, system, user, timeout, max_tokens, None, true, cancel, None,
    )?;
    Ok((model_label, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real local AI, real skills: facts said at the start, middle and end of a 45-minute call.
    #[test]
    #[ignore = "requires the built-in local AI and a disposable APPDATA profile; DRAFTR_TEST_LLM picks the model"]
    fn live_skills_find_facts_across_a_whole_long_call() {
        use crate::meeting::{Speaker, TranscriptSegment};
        let model = std::env::var("DRAFTR_TEST_LLM").expect("set DRAFTR_TEST_LLM");
        let openers = ["Yeah, ", "Right, ", "Honestly, ", "Hmm, ", "So ", "I mean, ", "Well, "];
        let topics = [
            "the setup screen", "the spring report", "the support queue", "the new color set",
            "the customer survey", "the old printer", "the welcome email", "the pricing page",
            "the phone layout", "the search box", "the partner demo", "the help section",
            "the chart legend", "the sign-up form", "the office move",
        ];
        let remarks = [
            "looked a lot better than it did last month.",
            "came up twice when I was talking with the sales folks.",
            "is the part people mention first, and I never expected that.",
            "took most of my morning, but it was kind of fun.",
            "still feels slow on my laptop, though it is fine at home.",
            "got a laugh out of everybody in the room on Tuesday.",
            "reminds me of how we worked at my last company.",
            "has been quiet since the holidays, which is nice.",
            "was easier to read once the text got bigger.",
            "is something my sister noticed too, and she never uses this stuff.",
            "went the way it always goes, a bit messy and then fine.",
            "seems to matter more to new people than to the regulars.",
            "had about four hundred replies, and half of them were one word.",
            "was on my mind during the drive in, with all that rain.",
            "is close to what I pictured, just a little heavier.",
            "was a headache in the summer, and it has been calm since.",
            "gets compared with the other app a lot, mostly kindly.",
            "looks fine to me, and I have stared at it for weeks.",
        ];
        let said = [
            (12, "Priya here. I will send the revised budget to Marcus by Thursday."),
            (70, "So that is settled, we are going with the annual plan and dropping the monthly one."),
            (135, "I will book the Denver venue before January ninth, that one is on me."),
            (200, "Does anyone know whether legal has signed off on the new contract? Nobody could answer that today."),
            (266, "One last thing. I will call the insurance broker about the flood policy on Monday."),
        ];
        let segments: Vec<TranscriptSegment> = (0..270usize)
            .map(|i| TranscriptSegment {
                speaker: if i % 2 == 0 { Speaker::Microphone } else { Speaker::SystemAudio },
                speaker_id: None,
                start_ms: i as u64 * 10_000,
                end_ms: i as u64 * 10_000 + 9_500,
                text: said.iter().find(|(at, _)| *at == i).map_or_else(
                    || format!("{}{} {}", openers[i % 7], topics[i % 15], remarks[(i / 15 + i) % 18]),
                    |(_, text)| (*text).to_owned(),
                ),
            })
            .collect();
        let note = MeetingNote {
            id: 7,
            ts: "2026-12-01 10:00".into(),
            title: "Launch planning".into(),
            duration_secs: 2_700,
            segments,
            ..Default::default()
        };
        let settings = Settings {
            local_ai_backend: crate::storage::LocalAiBackend::BuiltIn,
            local_ai_model_id: model.clone(),
            ..Default::default()
        };
        let (mut missed, mut wrong_times) = (Vec::new(), Vec::new());
        for (id, facts) in [
            ("action-items", &[("budget", "02:00"), ("venue", "22:30"), ("broker", "44:20")][..]),
            ("decision-log", &[("annual", "11:40")][..]),
            ("open-questions", &[("contract", "33:20")][..]),
        ] {
            let skill = meeting_qa::builtin_skills().into_iter().find(|s| s.id == id).unwrap();
            let mut skills = MeetingSkills::default();
            let started = Instant::now();
            skills.start(&skill, vec![note.clone()], 7, &settings, Arc::new(|| false), Arc::new(|| {}));
            let (_, _, result) = loop {
                if let Some(reply) = skills.poll() {
                    break reply;
                }
                assert!(started.elapsed() < Duration::from_secs(400), "too slow");
                std::thread::sleep(Duration::from_millis(50));
            };
            let answer = result.unwrap_or_else(|error| format!("ERROR: {error}"));
            println!("## {model} {id} took {:.1}s\n{answer}\n", started.elapsed().as_secs_f32());
            for (word, time) in facts {
                if !answer.to_lowercase().contains(word) {
                    missed.push(format!("{id}: no {word}"));
                } else if !answer.contains(time) {
                    wrong_times.push(format!("{id}: {word} without {time}"));
                }
            }
        }
        // Small models still miss or misread a time now and then, so those are listed, not failed.
        println!("{model}: times to improve: {wrong_times:?}");
        assert!(missed.is_empty(), "{model}: {missed:?}");
    }

    /// Real local AI: a canceled long request must free it, because it answers one at a time.
    #[test]
    #[ignore = "requires the built-in local AI and a disposable APPDATA profile; DRAFTR_TEST_LLM picks the model"]
    fn live_a_canceled_request_frees_the_local_ai_for_dictation() {
        let settings = Settings {
            local_ai_backend: crate::storage::LocalAiBackend::BuiltIn,
            local_ai_model_id: std::env::var("DRAFTR_TEST_LLM").expect("set DRAFTR_TEST_LLM"),
            ..Default::default()
        };
        let ask = |prompt: &str, max_tokens: u32, stream: bool, cancel: Option<&Arc<AtomicBool>>| {
            let started = Instant::now();
            let ai = cleanup::resolve_local_endpoint_for_settings(&settings, None);
            let result = cleanup::run_resolved_local_chat(
                &ai, "You are a helpful writer.", prompt, Duration::from_secs(120), max_tokens, None, stream, cancel, None,
            );
            (started.elapsed(), result)
        };
        let short = "Reply with the single word: ready.";
        ask(short, 16, true, None).1.expect("the local AI must answer");
        let (alone, _) = ask(short, 16, true, None);
        let long = "Write a long story about a lighthouse, with many chapters. ".repeat(250);
        for (wait, stream) in [(300, true), (4_000, true), (300, false), (4_000, false)] {
            let cancel = Arc::new(AtomicBool::new(false));
            let later = cancel.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(wait));
                later.store(true, Ordering::Release);
            });
            let (canceled_after, result) = ask(&long, 2_000, stream, Some(&cancel));
            assert_eq!(result.unwrap_err(), "Request canceled.");
            let (next, answer) = ask(short, 16, true, None);
            println!("bit by bit: {stream}, canceled at {wait} ms: back after {canceled_after:?}, next answer {next:?} (alone {alone:?})");
            answer.expect("the next request must work");
            assert!(canceled_after < Duration::from_millis(wait + 1_000), "canceling took {canceled_after:?}");
            assert!(next < alone + Duration::from_secs(2), "the canceled request was still running: {next:?}");
        }
    }

    #[test]
    fn meeting_skills_use_the_model_picked_for_meetings() {
        let note = MeetingNote { id: 7, transcript: "We ship on Friday.".into(), ..Default::default() };
        let settings = Settings {
            local_ai_backend: crate::storage::LocalAiBackend::Ollama,
            ollama_url: "http://192.0.2.1:11434".into(),
            meetings_ai_model_override: Some("no-such-meeting-model".into()),
            ..Default::default()
        };
        let mut skills = MeetingSkills::default();
        skills.start(
            &meeting_qa::builtin_skills()[0],
            vec![note],
            7,
            &settings,
            Arc::new(|| false),
            Arc::new(|| {}),
        );
        let started = std::time::Instant::now();
        let reply = loop {
            if let Some(reply) = skills.poll() {
                break reply;
            }
            assert!(started.elapsed() < Duration::from_secs(20), "the skill never answered");
            std::thread::sleep(Duration::from_millis(10));
        };
        let err = reply.2.unwrap_err();
        assert!(err.contains("no-such-meeting-model"), "used another model: {err}");
    }

    #[test]
    fn runtime_meeting_skill_replacement_drops_old_results_and_disconnects_cleanly() {
        let mut skills = MeetingSkills::default();
        let (a, cancel_a, send_a) = skills.begin();
        let (b, _, send_b) = skills.begin();
        assert!(cancel_a.load(Ordering::Acquire));
        assert!(send_a
            .send((a, 1, "old".into(), Ok("late".into())))
            .is_err());
        assert!(skills.poll().is_none());
        assert!(skills.is_running());
        send_b
            .send((b, 2, "new".into(), Err("failed".into())))
            .unwrap();
        assert_eq!(skills.poll(), Some((2, "new".into(), Err("failed".into()))));
        assert!(!skills.is_running());
        let (_, _, worker) = skills.begin();
        drop(worker);
        assert!(skills.poll().is_none());
        assert!(!skills.is_running());
    }
}
