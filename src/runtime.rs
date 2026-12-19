//! Non-rendering application state. The native shell drives this on the UI thread.
use crate::{
    cleanup,
    engine::{Core, UiEvent},
    project_context::{self, ProjectFolderIndex},
    storage::PromptProvider,
    workspace::{LocalRequest, StageKind},
};
use crate::{
    models,
    storage::{self, Settings},
    tray::{Tray, TrayAction},
    updater,
    workspace::Workspace,
};
use serde_json::Value;
use std::sync::Arc;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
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
    saved_baseline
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
