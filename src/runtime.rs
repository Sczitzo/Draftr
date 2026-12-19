//! Non-rendering application state. The native shell drives this on the UI thread.
use crate::{
    models,
    storage::{self, Settings},
    tray::{Tray, TrayAction},
    updater,
    workspace::Workspace,
};
use serde_json::Value;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RetainedSource {
    App(usize),
    Workspace(u64),
}

pub(crate) struct DraftrRuntime {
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

    pub(crate) fn poll_tray(&self) -> Option<Vec<TrayAction>> {
        self.tray.as_ref().map(Tray::poll)
    }

    pub(crate) const WORKSPACE_STACK_ID_BIT: u64 = 1_u64 << 63;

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
