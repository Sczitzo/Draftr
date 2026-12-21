//! One pending review, consumed before applying all approved edits in one atomic write.
use super::*;
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use std::io::Read;

const FILE: &str = "meeting-task-approval.json";
const MAX_EDITS: usize = 20;
const MAX_BYTES: u64 = 32 * 1024 * MAX_EDITS as u64;
const LIFETIME_SECS: u64 = 15 * 60;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MeetingTaskProposal {
    nonce: [u8; 16],
    created_unix: u64,
    edits: Vec<MeetingTaskEdit>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MeetingTaskEdit {
    meeting_id: u64,
    item_index: usize,
    revision: [u8; 32],
    pub(crate) meeting_title: String,
    pub(crate) meeting_date: String,
    pub(crate) task_text: String,
    pub(crate) current_done: bool,
    pub(crate) desired_done: bool,
}

impl MeetingTaskEdit {
    pub(crate) fn meeting_number(&self) -> u64 { self.meeting_id }
    pub(crate) fn task_number(&self) -> usize { self.item_index.saturating_add(1) }
    fn key(&self) -> (u64, usize) { (self.meeting_id, self.item_index) }
    fn summary(&self) -> Value {
        json!({
            "task_key": format!("meeting:{}:{}", self.meeting_id, self.item_index),
            "meeting_title": self.meeting_title, "meeting_date": self.meeting_date,
            "task_text": self.task_text, "current_done": self.current_done,
            "desired_done": self.desired_done,
        })
    }
}

impl MeetingTaskProposal {
    pub(crate) fn edits(&self) -> impl ExactSizeIterator<Item = &MeetingTaskEdit> {
        self.edits.iter()
    }

    fn valid(&self) -> bool {
        (1..=MAX_EDITS).contains(&self.edits.len())
            && self.edits.windows(2).all(|pair| {
                let (a, b) = (&pair[0], &pair[1]);
                a.key() < b.key()
                    && (a.meeting_id != b.meeting_id
                        || (a.meeting_title == b.meeting_title
                            && a.meeting_date == b.meeting_date
                            && a.revision == b.revision))
            })
            && self.edits().all(|edit| {
                edit.current_done != edit.desired_done
                    && !edit.task_text.trim().is_empty()
                    && [&edit.meeting_title, &edit.meeting_date, &edit.task_text]
                        .iter().all(|text| valid_review_text(text))
            })
    }

    pub(crate) fn has_expired(&self) -> bool {
        !storage::now_unix().checked_sub(self.created_unix).is_some_and(|age| age < LIFETIME_SECS)
    }
}

// v1.25.0 saved a single edit directly alongside its request metadata.
fn decode_request(bytes: &[u8]) -> Option<MeetingTaskProposal> {
    #[derive(Deserialize)]
    struct LegacySingle {
        nonce: [u8; 16],
        created_unix: u64,
        #[serde(flatten)]
        edit: MeetingTaskEdit,
    }

    serde_json::from_slice::<MeetingTaskProposal>(bytes).ok().or_else(|| {
        let old: LegacySingle = serde_json::from_slice(bytes).ok()?;
        Some(MeetingTaskProposal {
            nonce: old.nonce,
            created_unix: old.created_unix,
            edits: vec![old.edit],
        })
    }).filter(MeetingTaskProposal::valid)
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
        .then(|| decode_request(&bytes)).flatten();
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
        if request.edits().any(|edit| !remaining.iter().any(|note| note.id == edit.meeting_id)) {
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

struct Change {
    meeting_id: u64,
    item_index: usize,
    desired_done: bool,
}

fn parse_change(task_key: &str, desired_done: bool) -> Result<Change, ToolError> {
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
    Ok(Change { meeting_id: id, item_index: index, desired_done })
}

pub(super) fn propose(
    ctx: &AutomationContext,
    task_key: &str,
    desired_done: bool,
) -> Result<Value, ToolError> {
    stage(ctx, &[parse_change(task_key, desired_done)?])
}

pub(super) fn propose_batch(ctx: &AutomationContext, changes: &Value) -> Result<Value, ToolError> {
    let changes = changes.as_array().filter(|a| (2..=MAX_EDITS).contains(&a.len()))
        .ok_or_else(|| ToolError::InvalidParams(format!("Expected 2 to {MAX_EDITS} task changes.")))?;
    let mut parsed = Vec::with_capacity(changes.len());
    for change in changes {
        if change.as_object().map(|obj| obj.len()) != Some(2) {
            return Err(ToolError::InvalidParams("Each change requires only task_key and action.".into()));
        }
        let desired_done = match req_str(change, "action")? {
            "set_done" => true,
            "set_open" => false,
            _ => return Err(ToolError::InvalidParams("Expected set_done or set_open.".into())),
        };
        parsed.push(parse_change(req_str(change, "task_key")?, desired_done)?);
    }
    parsed.sort_unstable_by_key(|c| (c.meeting_id, c.item_index));
    if parsed.windows(2).any(|p| p[0].meeting_id == p[1].meeting_id && p[0].item_index == p[1].item_index) {
        return Err(ToolError::InvalidParams("Each task can appear only once.".into()));
    }
    stage(ctx, &parsed)
}

// Read each store once, keeping unrecognized fields and the original meeting order.
// The same plan is reconstructed at approval and compared in full before any save.
struct Plan {
    records: Vec<Value>,
    edits: Vec<MeetingTaskEdit>,
}

fn plan(dir: &Path, changes: &[Change]) -> Result<Plan, String> {
    let raw = std::fs::read(dir.join("meetings.json"))
        .map_err(|e| format!("Could not read saved meetings: {e}"))?;
    let mut records: Vec<Value> =
        serde_json::from_slice(&raw).map_err(|_| "Saved meetings are invalid.".to_owned())?;
    let tasks = tasks::load_tasks_from_strict(&dir.join("tasks.json"))?;
    let mut edits = Vec::with_capacity(changes.len());
    for group in changes.chunk_by(|a,b| a.meeting_id == b.meeting_id) {
        let id = group[0].meeting_id;
        let mut matching = records.iter_mut().enumerate()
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
        let mut done = meeting.completed_action_items;
        let effective: Vec<bool> = (0..meeting.action_items.len())
            .map(|idx| done.get(idx).copied().unwrap_or_else(|| tasks.is_meeting_item_done(id, idx)))
            .collect();
        // Bind consent to all meeting fields and effective legacy task states without
        // storing transcripts in the approval file.
        let canonical = serde_json::to_vec(&(&*record, &effective))
            .map_err(|_| "Could not check saved meeting revision.".to_owned())?;
        let revision = digest::digest(&digest::SHA256, &canonical)
            .as_ref().try_into().expect("SHA-256 output is always 32 bytes");
        for change in group {
            let item_index = change.item_index;
            let task = meeting.action_items.get(item_index).ok_or("Saved meeting task was not found.")?;
            let label = task.trim().to_lowercase();
            if label.is_empty() || meeting.action_items.iter()
                .filter(|item| item.trim().to_lowercase() == label).count() != 1 {
                return Err("Saved meeting task is empty or ambiguous.".into());
            }
            if ![&meeting.title, &meeting.ts, task].iter().all(|text| valid_review_text(text)) {
                return Err("Saved meeting task cannot be displayed safely for review.".into());
            }
            edits.push(MeetingTaskEdit {
                meeting_id: id,
                item_index,
                revision,
                meeting_title: meeting.title.clone(),
                meeting_date: meeting.ts.clone(),
                task_text: task.clone(),
                current_done: effective[item_index],
                desired_done: change.desired_done,
            });
            // Extend only as far as needed and preserve legacy sibling states.
            if done.len() <= item_index {
                done.extend_from_slice(&effective[done.len()..=item_index]);
            }
            done[item_index] = change.desired_done;
        }
        record["completed_action_items"] = json!(done);
    }
    Ok(Plan { records, edits })
}

// Called under DataWriteLock. CLI overrides cannot bypass the durable opt-in.
fn stage(ctx: &AutomationContext, changes: &[Change]) -> Result<Value, ToolError> {
    let dir = &ctx.data_dir;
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
    let edits = plan(dir, changes).map_err(ToolError::Execution)?.edits;
    if let Some(edit) = edits.iter().find(|e| e.current_done == e.desired_done) {
        if edits.len() > 1 {
            return Err(ToolError::InvalidParams("A task already has the requested status. No changes staged.".into()));
        }
        return Ok(json!({
            "status": "already_in_requested_state",
            "task_key": format!("meeting:{}:{}", edit.meeting_id, edit.item_index),
            "task_changed": false, "done": edit.desired_done
        }));
    }
    let mut nonce = [0; 16];
    SystemRandom::new()
        .fill(&mut nonce)
        .map_err(|_| ToolError::Execution("Could not create meeting task request ID.".into()))?;
    let proposal = MeetingTaskProposal { nonce, created_unix: storage::now_unix(), edits };
    let bytes = serde_json::to_vec(&proposal)
        .map_err(|_| ToolError::Execution("Could not encode meeting task request.".into()))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(ToolError::Execution(
            "Meeting task request is too large to review.".into(),
        ));
    }
    storage::atomic_write(&dir.join(FILE), &bytes)
        .map_err(|e| ToolError::Execution(format!("Could not stage meeting task request: {e}")))?;
    let mut response = if let [single] = proposal.edits.as_slice() {
        single.summary()
    } else {
        json!({
            "changes": proposal.edits().map(MeetingTaskEdit::summary).collect::<Vec<_>>(),
            "change_count": proposal.edits.len(),
            "meeting_count": proposal.edits.chunk_by(|a,b| a.meeting_id == b.meeting_id).count(),
        })
    };
    response["status"] = json!("pending_approval");
    response["task_changed"] = json!(false);
    response["expires_in_seconds"] = json!(LIFETIME_SECS);
    response["message"] = json!("No task changed. Review this request in Draftr.");
    Ok(response)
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
        return Err("MCP/CLI writes are now off. No meeting task was changed.".into());
    }
    let changes: Vec<_> = pending.edits().map(|e| Change {
        meeting_id: e.meeting_id, item_index: e.item_index, desired_done: e.desired_done,
    }).collect();
    let prepared = plan(dir, &changes)?;
    if prepared.edits != pending.edits {
        return Err("The saved meeting changed. No task changed; request a fresh review.".into());
    }
    let bytes = serde_json::to_vec_pretty(&prepared.records)
        .map_err(|_| "Could not encode saved meetings.".to_owned())?;
    if pending.has_expired() {
        return Err("The request expired. No task changed.".into());
    }
    storage::atomic_write(&dir.join("meetings.json"), &bytes)
        .map_err(|e| format!("Could not save the approved meeting task changes: {e}"))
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

        fn batch(&self, changes: Value) -> Result<Value, ToolError> {
            let ctx = AutomationContext::for_dir(self.0.clone(), Some(true));
            let _lock = DataWriteLock::acquire().unwrap();
            propose_batch(&ctx, &changes)
        }
    }

    fn changes() -> Value {
        json!([
            {"task_key":"meeting:102:1","action":"set_done"},
            {"task_key":"meeting:101:0","action":"set_done"}
        ])
    }

    #[test]
    fn batch_review_orders_every_edit_and_applies_exactly_once() {
        let fx = Fixture::new();
        let mut legacy = TaskStore::default();
        legacy.set_meeting_item_done(101, 1, true);
        legacy.set_meeting_item_done(102, 0, true);
        let path = fx.0.join("tasks.json");
        tasks::save_tasks_to(&path, &legacy).unwrap();
        let prior_tasks = std::fs::read(&path).unwrap();
        let original = fx.bytes();
        let mut edits = changes();
        edits.as_array_mut().unwrap().push(json!({"task_key":"meeting:101:1","action":"set_open"}));
        let result = fx.batch(edits).unwrap();
        assert_eq!(result["status"], "pending_approval");
        assert_eq!(result["task_changed"], false);
        assert_eq!(result["meeting_count"], 2);
        assert_eq!(result["change_count"], 3);
        assert_eq!(result["changes"][1]["task_key"], "meeting:101:1");
        assert_eq!(result["changes"][1]["desired_done"], false);
        assert!(!result.to_string().contains("Fictional meeting notes"));
        let pending = fx.pending();
        assert_eq!(pending.edits().map(|e| (
            e.meeting_number(), e.task_number(), e.meeting_title.as_str(),
            e.task_text.as_str(), e.current_done, e.desired_done
        )).collect::<Vec<_>>(), [
            (101, 1, "Review sync", "Send the draft", false, true),
            (101, 2, "Review sync", "Check captions", true, false),
            (102, 2, "Review prep", "Check captions", false, true),
        ]);
        assert!(fx.call("set_done", 101, 0).is_err());
        assert!(fx.batch(changes()).is_err());
        assert_eq!(fx.bytes(), original);
        resolve_meeting_task_proposal(&fx.0, &pending, true).unwrap();
        assert!(resolve_meeting_task_proposal(&fx.0, &pending, true).is_err());
        let mut expected: Value = serde_json::from_slice(&original).unwrap();
        expected[0]["completed_action_items"] = json!([true, false]);
        expected[1]["completed_action_items"] = json!([true, true]);
        assert_eq!(fx.meetings(), expected);
        assert_eq!(std::fs::read(path).unwrap(), prior_tasks);
    }

    #[test]
    fn batch_invalid_changes_never_stage_a_subset() {
        let fx = Fixture::new();
        let original = fx.bytes();
        let first = changes()[0].clone();
        for edits in [
            json!(null), json!([]), json!([first]), json!([first, first]),
            json!([first, {"task_key":"meeting:102:1","action":"set_open"}]),
            json!([first, {"task_key":"meeting:101:0","action":"set_open"}]),
            json!([first, {"task_key":"meeting:101:0","action":"toggle"}]),
            json!([first, {"task_key":"meeting:101:0","action":"set_done","approved":true}]),
            json!([first, {"task_key":"meeting:101:00","action":"set_done"}]),
            json!([first, {"task_key":"manual:1","action":"set_done"}]),
            json!([first, {"task_key":"meeting:101:8","action":"set_done"}]),
        ] {
            assert!(fx.batch(edits.clone()).is_err(), "{edits}");
            assert!(!fx.0.join(FILE).exists());
            assert_eq!(fx.bytes(), original);
        }
        std::fs::write(fx.0.join("settings.json"), b"{}").unwrap();
        assert!(fx.batch(changes()).is_err());
        assert!(!fx.0.join(FILE).exists());
    }

    #[test]
    fn batch_maximum_is_twenty_distinct_edits() {
        let fx = Fixture::new();
        let mut notes = fx.meetings();
        notes[0]["action_items"] = json!((0..21).map(|i| format!("Task {i}")).collect::<Vec<_>>());
        fx.save(&notes);
        let mut edits: Vec<_> = (0..21).map(|i| json!({
            "task_key":format!("meeting:101:{i}"), "action":"set_done"
        })).collect();
        assert!(fx.batch(json!(edits)).is_err());
        assert!(!fx.0.join(FILE).exists());
        edits.pop();
        fx.batch(json!(edits)).unwrap();
        assert_eq!(fx.pending().edits().len(), 20);
        assert_eq!(fx.meetings(), notes);
    }

    #[test]
    fn batch_tampering_rejects_unknown_fields_and_invalid_review_data() {
        let fx = Fixture::new();
        let before = fx.bytes();
        fx.batch(changes()).unwrap();
        let original = fx.pending();
        let saved = serde_json::to_value(&original).unwrap();
        for mutate in [
            |v: &mut Value| v["edits"][1]["task_text"] = json!("\u{202e}"),
            |v: &mut Value| v["edits"][1]["approved"] = json!(true),
            |v: &mut Value| v["edits"][1] = v["edits"][0].clone(),
            |v: &mut Value| v["edits"][1]["meeting_id"] = json!(101),
            |v: &mut Value| v["edits"][1]["current_done"] = json!(true),
            |v: &mut Value| v["edits"] = json!([]),
        ] {
            let mut changed = saved.clone();
            mutate(&mut changed);
            std::fs::write(fx.0.join(FILE), serde_json::to_vec(&changed).unwrap()).unwrap();
            assert!(pending_meeting_task_proposal(&fx.0).is_err());
            assert!(resolve_meeting_task_proposal(&fx.0, &original, true).is_err());
            assert_eq!(fx.bytes(), before);
        }
        // Even a well-formed replacement with a convincing but incorrect label
        // cannot use either the previous review or a fresh one to write changes.
        let mut forged = saved;
        forged["edits"][1]["task_text"] = json!("A different task");
        std::fs::write(fx.0.join(FILE), serde_json::to_vec(&forged).unwrap()).unwrap();
        assert!(resolve_meeting_task_proposal(&fx.0, &original, true).is_err());
        let reread = fx.pending();
        assert!(resolve_meeting_task_proposal(&fx.0, &reread, true).is_err());
        assert!(!fx.0.join(FILE).exists());
        assert_eq!(fx.bytes(), before);
    }

    #[test]
    fn legacy_flat_request_still_requires_matching_review() {
        let fx = Fixture::new();
        fx.call("set_done", 101, 0).unwrap();
        let pending = fx.pending();
        let mut flat = serde_json::to_value(pending.edits().next().unwrap()).unwrap();
        flat["created_unix"] = json!(pending.created_unix);
        flat["nonce"] = json!(pending.nonce);
        std::fs::write(fx.0.join(FILE), serde_json::to_vec(&flat).unwrap()).unwrap();
        assert_eq!(fx.pending(), pending);
        resolve_meeting_task_proposal(&fx.0, &pending, true).unwrap();
        assert_eq!(fx.meetings()[0]["completed_action_items"], json!([true]));
    }

    #[test]
    fn batch_rejection_replacement_and_expiration_write_nothing() {
        let fx = Fixture::new();
        let original = fx.bytes();
        fx.batch(changes()).unwrap();
        let rejected = fx.pending();
        resolve_meeting_task_proposal(&fx.0, &rejected, false).unwrap();
        fx.batch(changes()).unwrap();
        assert!(resolve_meeting_task_proposal(&fx.0, &rejected, true).is_err());
        let mut replacement = fx.pending();
        replacement.created_unix = 1;
        std::fs::write(fx.0.join(FILE), serde_json::to_vec(&replacement).unwrap()).unwrap();
        assert!(resolve_meeting_task_proposal(&fx.0, &replacement, true).is_err());
        assert!(!fx.0.join(FILE).exists());
        assert_eq!(fx.bytes(), original);
    }

    #[test]
    fn batch_late_failure_or_stale_second_meeting_consumes_without_partial_save() {
        for scenario in ["stale", "legacy", "off", "invalid", "missing"] {
            let fx = Fixture::new();
            fx.batch(changes()).unwrap();
            let pending = fx.pending();
            match scenario {
                "stale" => {
                    let mut notes = fx.meetings();
                    notes[1]["transcript"] = json!("Updated");
                    fx.save(&notes);
                }
                "legacy" => {
                    let mut tasks = TaskStore::default();
                    tasks.set_meeting_item_done(102, 0, true);
                    tasks::save_tasks_to(&fx.0.join("tasks.json"), &tasks).unwrap();
                }
                "off" => std::fs::write(fx.0.join("settings.json"), b"{}").unwrap(),
                "invalid" => std::fs::write(fx.path(), b"{").unwrap(),
                "missing" => fx.save(&json!([fx.meetings()[0]])),
                _ => unreachable!(),
            }
            let before = fx.bytes();
            assert!(resolve_meeting_task_proposal(&fx.0, &pending, true).is_err(), "{scenario}");
            assert_eq!(fx.bytes(), before);
            assert!(!fx.0.join(FILE).exists());
        }
    }

    #[test]
    fn batch_deleting_second_meeting_or_clearing_discards_all_edits() {
        for clear in [false, true] {
            let fx = Fixture::new();
            fx.batch(changes()).unwrap();
            let pending = fx.pending();
            meeting::mutate_meetings_locked_at(&fx.0, |notes| {
                notes.truncate(if clear { 0 } else { 1 });
                true
            }).unwrap();
            assert!(!fx.0.join(FILE).exists());
            assert!(resolve_meeting_task_proposal(&fx.0, &pending, true).is_err());
        }
    }

    #[cfg(windows)]
    #[test]
    fn batch_atomic_replace_denied_leaves_no_changes_or_replay() {
        use std::os::windows::fs::OpenOptionsExt;
        let fx = Fixture::new();
        let before = fx.bytes();
        fx.batch(changes()).unwrap();
        let pending = fx.pending();
        // Permit reads, deny delete sharing so Windows refuses the final rename.
        let guard = std::fs::OpenOptions::new().read(true).share_mode(1).open(fx.path()).unwrap();
        let error = resolve_meeting_task_proposal(&fx.0, &pending, true).unwrap_err();
        assert!(error.contains("Could not save"), "{error}");
        drop(guard);
        assert!(!fx.0.join(FILE).exists());
        assert!(resolve_meeting_task_proposal(&fx.0, &pending, true).is_err());
        assert_eq!(fx.bytes(), before);
        assert!(std::fs::read_dir(&fx.0).unwrap().all(|entry|
            !entry.unwrap().file_name().to_string_lossy().ends_with(".tmp")));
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
