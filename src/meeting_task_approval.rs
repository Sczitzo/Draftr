//! Single pending meeting-task request. The GUI must render the loaded snapshot before resolving it.
use super::*;
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use std::io::Read;

const FILE: &str = "meeting-task-approval.json";
const MAX_BYTES: u64 = 32 * 1024;
const LIFETIME_SECS: u64 = 15 * 60;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MeetingTaskProposal {
    nonce: [u8; 16],
    created_unix: u64,
    meeting_id: u64,
    item_index: usize,
    revision: [u8; 32],
    pub(crate) meeting_title: String,
    pub(crate) meeting_date: String,
    pub(crate) task_text: String,
    pub(crate) current_done: bool,
    pub(crate) desired_done: bool,
}

impl MeetingTaskProposal {
    pub(crate) fn meeting_number(&self) -> u64 { self.meeting_id }
    pub(crate) fn task_number(&self) -> usize { self.item_index.saturating_add(1) }
    pub(crate) fn has_expired(&self) -> bool {
        !storage::now_unix().checked_sub(self.created_unix).is_some_and(|age| age < LIFETIME_SECS)
    }
}

fn valid_review_text(text: &str) -> bool {
    // Do not let embedded directional overrides or controls impersonate the native
    // review labels/buttons. Ordinary multilingual text and line breaks remain valid.
    text.len() <= 4096 && !text.chars().any(|c| {
        (c.is_control() && c != '\n' && c != '\t')
            || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    })
}

fn remove_pending(dir: &Path) -> Result<(), String> {
    std::fs::remove_file(dir.join(FILE))
        .map_err(|e| format!("Could not consume meeting task approval: {e}"))
}

// Readers use the atomic file snapshot. Only callers holding the data lock may remove expiry.
fn read_pending(dir: &Path, remove_expired: bool) -> Result<Option<MeetingTaskProposal>, String> {
    let file = match std::fs::File::open(dir.join(FILE)) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Could not read meeting task approval: {e}")),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Could not read meeting task approval: {e}"))?;
    let proposal = (bytes.len() as u64 <= MAX_BYTES)
        .then(|| serde_json::from_slice::<MeetingTaskProposal>(&bytes).ok())
        .flatten()
        .filter(|p| [&p.meeting_title, &p.meeting_date, &p.task_text]
            .iter().all(|text| valid_review_text(text)));
    let Some(proposal) = proposal else {
        // Only the locked writer may discard a malformed record. Actual I/O
        // failures above still propagate, and an invalid request can never apply.
        if remove_expired {
            remove_pending(dir)?;
            return Ok(None);
        }
        return Err("Invalid meeting task approval record.".into());
    };
    if proposal.has_expired() {
        if !remove_expired {
            // Polling is normally lock-free. Re-read under the writer lock before
            // removing anything in case another process just staged a replacement.
            let _lock = DataWriteLock::acquire_with_timeout(0)?;
            return read_pending(dir, true);
        }
        remove_pending(dir)?;
        return Ok(None);
    }
    Ok(Some(proposal))
}

// Called under the same write lock as the deletion.
pub(crate) fn discard_removed_meeting_request(dir: &Path, remaining: &[MeetingNote]) -> Result<(), String> {
    if let Some(request) = read_pending(dir, true)? {
        if !remaining.iter().any(|note| note.id == request.meeting_id) {
            remove_pending(dir)?;
        }
    }
    Ok(())
}

pub(crate) fn pending_meeting_task_proposal(
    dir: &Path,
) -> Result<Option<MeetingTaskProposal>, String> {
    read_pending(dir, false)
}

struct Snapshot {
    records: Vec<Value>,
    index: usize,
    meeting: MeetingNote,
    effective: Vec<bool>,
    revision: [u8; 32],
}

fn snapshot(dir: &Path, id: u64, item_idx: usize) -> Result<Snapshot, String> {
    // Use raw records to preserve the other meetings, the original array length/order, and
    // unrecognized fields, while decoding this one record with the same types as Draftr.
    let raw = std::fs::read(dir.join("meetings.json"))
        .map_err(|e| format!("Could not read saved meetings: {e}"))?;
    let records: Vec<Value> =
        serde_json::from_slice(&raw).map_err(|_| "Saved meetings are invalid.".to_owned())?;
    let mut matching = records
        .iter()
        .enumerate()
        .filter(|(_, m)| m["id"].as_u64() == Some(id));
    let (index, record) = matching.next().ok_or("Saved meeting was not found.")?;
    if matching.next().is_some() {
        return Err("Saved meeting is ambiguous.".into());
    }
    if index >= crate::meeting::MAX_MEETINGS {
        return Err("This meeting is outside the saved list available in Draftr.".into());
    }
    let meeting: MeetingNote = serde_json::from_value(record.clone())
        .map_err(|_| "Saved meeting record is invalid.".to_owned())?;
    let task = meeting
        .action_items
        .get(item_idx)
        .ok_or("Saved meeting task was not found.")?;
    let label = task.trim().to_lowercase();
    if label.is_empty()
        || meeting
            .action_items
            .iter()
            .filter(|item| item.trim().to_lowercase() == label)
            .count()
            != 1
    {
        return Err("Saved meeting task is empty or ambiguous.".into());
    }
    for display in [&meeting.title, &meeting.ts, task] {
        if !valid_review_text(display) {
            return Err("Saved meeting task cannot be displayed safely for review.".into());
        }
    }
    let tasks = tasks::load_tasks_from_strict(&dir.join("tasks.json"))?;
    let effective: Vec<bool> = meeting
        .action_items
        .iter()
        .enumerate()
        .map(|(idx, _)| {
            meeting
                .completed_action_items
                .get(idx)
                .copied()
                .unwrap_or_else(|| tasks.is_meeting_item_done(id, idx))
        })
        .collect();
    // Include all fields in the saved meeting plus ordered effective task states including
    // any legacy completion data. Persist only a fingerprint, not the transcript or notes.
    let canonical = serde_json::to_vec(&(record, &effective))
        .map_err(|_| "Could not check saved meeting revision.".to_owned())?;
    let revision = digest::digest(&digest::SHA256, &canonical)
        .as_ref()
        .try_into()
        .expect("SHA-256 output is always 32 bytes");
    Ok(Snapshot {
        records,
        index,
        meeting,
        effective,
        revision,
    })
}

pub(super) fn propose(
    ctx: &AutomationContext,
    task_key: &str,
    desired_done: bool,
) -> Result<Value, ToolError> {
    let mut parts = task_key.split(':');
    let (Some("meeting"), Some(id), Some(index), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(ToolError::InvalidParams(
            "Expected meeting:<meeting_id>:<item_index>.".into(),
        ));
    };
    let (id, index): (u64, usize) = (
        id.parse()
            .map_err(|_| ToolError::InvalidParams("Invalid meeting id.".into()))?,
        index
            .parse()
            .map_err(|_| ToolError::InvalidParams("Invalid task index.".into()))?,
    );
    if task_key != format!("meeting:{id}:{index}") {
        return Err(ToolError::InvalidParams(
            "Use the exact task key returned by list_tasks.".into(),
        ));
    }
    let dir = &ctx.data_dir;
    // Called under DataWriteLock. Unlike ordinary CLI writes, proposals also
    // require durable opt-in so a disabled integration cannot queue a new review.
    if !load_settings_in(dir)?.mcp_allow_writes {
        return Err(ToolError::Execution(
            "Meeting task requests are off. Enable Allow MCP/CLI writes in Draftr Settings -> Integrations.".into(),
        ));
    }
    if read_pending(dir, true).map_err(ToolError::Execution)?.is_some() {
        return Err(ToolError::Execution(
            "Review or reject the pending meeting task change in Draftr first.".into(),
        ));
    }
    let snap = snapshot(dir, id, index).map_err(ToolError::Execution)?;
    if snap.effective[index] == desired_done {
        return Ok(json!({
            "status": "already_in_requested_state", "task_key": task_key,
            "task_changed": false, "done": desired_done
        }));
    }
    let mut nonce = [0; 16];
    SystemRandom::new()
        .fill(&mut nonce)
        .map_err(|_| ToolError::Execution("Could not create meeting task request ID.".into()))?;
    let proposal = MeetingTaskProposal {
        nonce,
        created_unix: storage::now_unix(),
        meeting_id: id,
        item_index: index,
        revision: snap.revision,
        meeting_title: snap.meeting.title,
        meeting_date: snap.meeting.ts,
        task_text: snap.meeting.action_items[index].clone(),
        current_done: snap.effective[index],
        desired_done,
    };
    let bytes = serde_json::to_vec(&proposal)
        .map_err(|_| ToolError::Execution("Could not encode meeting task request.".into()))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(ToolError::Execution(
            "Meeting task request is too large to review.".into(),
        ));
    }
    storage::atomic_write(&dir.join(FILE), &bytes)
        .map_err(|e| ToolError::Execution(format!("Could not stage meeting task request: {e}")))?;
    // The GUI reads its own profile's pending slot; do not broadcast this local request.
    Ok(json!({
        "status": "pending_approval", "task_changed": false, "task_key": task_key,
        "meeting_title": proposal.meeting_title, "meeting_date": proposal.meeting_date,
        "task_text": proposal.task_text, "current_done": proposal.current_done,
        "desired_done": proposal.desired_done, "expires_in_seconds": LIFETIME_SECS,
        "message": "No task changed. Review this request in Draftr."
    }))
}

// GUI-only caller. No command or MCP tool dispatches this. Consume first to fail closed across
// crashes or write failures, rather than leave an approval that can be applied again.
pub(crate) fn resolve_meeting_task_proposal(
    dir: &Path,
    proposal: &MeetingTaskProposal,
    approved: bool,
) -> Result<(), String> {
    let _lock = DataWriteLock::acquire()?;
    let pending = read_pending(dir, true)?.ok_or("This meeting task request is no longer pending.")?;
    if &pending != proposal {
        return Err("A different meeting task request is pending. Review it first.".into());
    }
    remove_pending(dir)?;
    if !approved {
        return Ok(());
    }
    // Recheck the durable write preference inside the serialization boundary. A
    // request staged before the user turned writes off is no longer applicable.
    if !load_settings_in(dir).map_err(|e| e.message().to_owned())?.mcp_allow_writes {
        return Err("MCP writes are now off. No meeting task was changed.".into());
    }
    let mut snap = snapshot(dir, pending.meeting_id, pending.item_index)?;
    let index = pending.item_index;
    if snap.revision != pending.revision
        || snap.effective[index] != pending.current_done
        || snap.meeting.title != pending.meeting_title
        || snap.meeting.ts != pending.meeting_date
        || snap.meeting.action_items[index] != pending.task_text
        || pending.current_done == pending.desired_done
    {
        return Err("The saved meeting changed. No task changed; request a fresh review.".into());
    }
    let mut done = snap.meeting.completed_action_items;
    // Only fill positions needed to represent this change; preserve legacy sibling states.
    if done.len() <= index {
        done.extend_from_slice(&snap.effective[done.len()..=index]);
    }
    done[index] = pending.desired_done;
    snap.records[snap.index]["completed_action_items"] = json!(done);
    let bytes = serde_json::to_vec_pretty(&snap.records)
        .map_err(|_| "Could not encode saved meetings.".to_owned())?;
    storage::atomic_write(&dir.join("meetings.json"), &bytes)
        .map_err(|e| format!("Could not save the approved meeting task: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static COUNT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "draftr-approval-{}-{}-{}",
                std::process::id(),
                storage::now_unix(),
                COUNT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&dir).unwrap();
            let fixture = Self(dir);
            std::fs::write(fixture.0.join("settings.json"), br#"{"mcp_allow_writes":true}"#).unwrap();
            let meeting = |id, title| {
                json!({
                    "id": id, "ts": "2026-12-18 13:30", "title": title, "duration_secs": 40,
                    "loopback_used": false, "transcript": "Fictional meeting notes",
                    "summary": "Review duties", "action_items": ["Send the draft", "Check captions"],
                    "my_notes": "Keep unchanged", "future_field": {"stays": true}
                })
            };
            fixture.save(&json!([
                meeting(101, "Review sync"),
                meeting(102, "Review prep")
            ]));
            fixture
        }

        fn path(&self) -> PathBuf {
            self.0.join("meetings.json")
        }
        fn bytes(&self) -> Vec<u8> {
            std::fs::read(self.path()).unwrap()
        }
        fn meetings(&self) -> Value {
            serde_json::from_slice(&self.bytes()).unwrap()
        }
        fn save(&self, records: &Value) {
            std::fs::write(self.path(), serde_json::to_vec(records).unwrap()).unwrap();
        }

        fn call(&self, action: &str, id: u64, idx: usize) -> Result<Value, ToolError> {
            let ctx = AutomationContext::for_dir(self.0.clone(), Some(true));
            execute_tool(
                &ctx,
                "manage_task",
                &json!({
                    "action": action, "task_key": format!("meeting:{id}:{idx}")
                }),
            )
        }

        fn pending(&self) -> MeetingTaskProposal {
            pending_meeting_task_proposal(&self.0).unwrap().unwrap()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn meeting_task_approval_stops_if_write_permission_is_withdrawn() {
        let fx = Fixture::new();
        let before = fx.bytes();
        let ctx = AutomationContext::for_dir(fx.0.clone(), Some(true));
        let _ = execute_tool(&ctx, "manage_task", &json!({
            "action": "set_done", "task_key": "meeting:101:0"
        })).unwrap();
        let pending = pending_meeting_task_proposal(&fx.0).unwrap().unwrap();
        std::fs::write(fx.0.join("settings.json"), br#"{"mcp_allow_writes":false}"#).unwrap();
        assert!(resolve_meeting_task_proposal(&fx.0, &pending, true).is_err());
        assert_eq!(fx.bytes(), before);
        assert!(pending_meeting_task_proposal(&fx.0).unwrap().is_none());
    }

    #[test]
    fn approval_is_local_one_shot_and_does_not_change_other_meetings_or_legacy_tasks() {
        let fx = Fixture::new();
        let mut legacy = TaskStore::default();
        legacy.set_meeting_item_done(101, 0, true);
        let legacy_path = fx.0.join("tasks.json");
        tasks::save_tasks_to(&legacy_path, &legacy).unwrap();
        let prior_tasks = std::fs::read(&legacy_path).unwrap();
        let original = fx.bytes();

        let res = fx.call("set_done", 101, 1).unwrap();
        assert_eq!(res["status"], "pending_approval");
        assert_eq!(res["task_changed"], false);
        assert_eq!(res["task_text"], "Check captions");
        assert_eq!(res["meeting_title"], "Review sync");
        assert_eq!(res["meeting_date"], "2026-12-18 13:30");
        assert!(fx.call("set_done", 102, 1).is_err());
        assert_eq!(fx.bytes(), original);
        let pending = fx.pending();

        resolve_meeting_task_proposal(&fx.0, &pending, true).unwrap();
        assert!(resolve_meeting_task_proposal(&fx.0, &pending, true).is_err());
        let mut expected: Value = serde_json::from_slice(&original).unwrap();
        expected[0]["completed_action_items"] = json!([true, true]);
        assert_eq!(fx.meetings(), expected);
        assert_eq!(std::fs::read(legacy_path).unwrap(), prior_tasks);

        let res = fx.call("set_done", 101, 1).unwrap();
        assert_eq!(res["status"], "already_in_requested_state");
        assert!(pending_meeting_task_proposal(&fx.0).unwrap().is_none());
        fx.call("set_open", 101, 1).unwrap();
        let reopen = fx.pending();
        assert!(resolve_meeting_task_proposal(&fx.0, &pending, true).is_err());
        resolve_meeting_task_proposal(&fx.0, &reopen, true).unwrap();
        expected[0]["completed_action_items"] = json!([true, false]);
        assert_eq!(fx.meetings(), expected);
    }

    #[test]
    fn invalid_approval_does_not_lock_meeting_deletion() {
        for invalid in [b"{".to_vec(), vec![b'x'; MAX_BYTES as usize + 1]] {
            let fx = Fixture::new();
            std::fs::write(fx.0.join(FILE), invalid).unwrap();
            meeting::mutate_meetings_locked_at(&fx.0, |notes| {
                notes.remove(0);
                true
            }).unwrap();
            assert!(!fx.0.join(FILE).exists());
            assert_eq!(fx.meetings()[0]["id"], 102);
        }
    }

    #[test]
    fn approval_removed_when_meeting_falls_out_of_saved_history() {
        let fx = Fixture::new();
        fx.call("set_done", 101, 0).unwrap();
        let mut notes = meeting::load_meetings_from_strict(&fx.path()).unwrap();
        let old = notes.remove(0);
        notes.resize(meeting::MAX_MEETINGS, notes[0].clone());
        for (i, note) in notes.iter_mut().enumerate() { note.id = 102 + i as u64; }
        notes.push(old);
        let _lock = DataWriteLock::acquire().unwrap();
        meeting::save_meetings_to(&fx.path(), &notes).unwrap();
        assert!(!fx.0.join(FILE).exists());
        assert_eq!(fx.meetings().as_array().unwrap().len(), meeting::MAX_MEETINGS);
    }

    #[test]
    fn denied_or_expired_approval_does_not_save_meetings() {
        let fx = Fixture::new();
        let original = fx.bytes();
        assert!(fx.call("toggle", 101, 0).is_err());
        fx.call("set_done", 101, 0).unwrap();
        let pending = fx.pending();
        resolve_meeting_task_proposal(&fx.0, &pending, false).unwrap();
        assert!(resolve_meeting_task_proposal(&fx.0, &pending, true).is_err());
        fx.call("set_done", 101, 0).unwrap();
        let mut expired = fx.pending();
        expired.created_unix = 1;
        // The poll never waits on a competing writer. Reserve the shared mutex
        // for this deterministic cleanup check while other tests write.
        let _lock = DataWriteLock::acquire().unwrap();
        std::fs::write(fx.0.join(FILE), serde_json::to_vec(&expired).unwrap()).unwrap();
        assert!(pending_meeting_task_proposal(&fx.0).unwrap().is_none());
        assert!(!fx.0.join(FILE).exists(), "expired task text must leave disk on refresh");
        assert!(resolve_meeting_task_proposal(&fx.0, &expired, true).is_err());
        assert_eq!(fx.bytes(), original);
    }

    #[test]
    fn changed_reordered_missing_and_ambiguous_meetings_require_fresh_review() {
        for mutate in [
            |v: &mut Value| v[0]["action_items"] = json!(["Check captions", "Send the draft"]),
            |v: &mut Value| v[0]["action_items"] = json!(["Changed task", "Check captions"]),
            |v: &mut Value| v[0]["transcript"] = json!("Changed full meeting revision"),
            |v: &mut Value| v[0]["action_items"] = json!([]),
            |v: &mut Value| v[1]["id"] = json!(101),
        ] {
            let fx = Fixture::new();
            fx.call("set_done", 101, 0).unwrap();
            let pending = fx.pending();
            let mut records = fx.meetings();
            mutate(&mut records);
            fx.save(&records);
            let changed = fx.bytes();
            assert!(resolve_meeting_task_proposal(&fx.0, &pending, true).is_err());
            assert_eq!(fx.bytes(), changed);
            assert!(pending_meeting_task_proposal(&fx.0).unwrap().is_none());
        }
        let fx = Fixture::new();
        let mut records = fx.meetings();
        records[0]["action_items"] = json!(["Send the draft", "  send the Draft "]);
        fx.save(&records);
        assert!(fx.call("set_done", 101, 0).is_err());
        assert!(pending_meeting_task_proposal(&fx.0).unwrap().is_none());
    }
}
