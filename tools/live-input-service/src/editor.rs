use crate::protocol::Command;
use crate::{
    foreground, mark_activation, previously_verified_editor, supported_editor, window_class,
    EditorKind, ForegroundTarget,
};
use std::cell::{Cell, RefCell};
use std::mem::ManuallyDrop;
use std::rc::Rc;
use windows::core::{implement, IUnknown, Interface, Result};
use windows::Win32::Foundation::BOOL;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::TextServices::*;
use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongW, ES_PASSWORD, ES_READONLY, GWL_STYLE};

pub const APPLIED: u8 = 0;
pub const REJECTED: u8 = 1;
pub const ENDED: u8 = 2;

#[derive(Default)]
pub struct Session {
    owned: RefCell<Option<Owned>>,
    pub focus_epoch: Rc<Cell<u64>>,
    installed: bool,
}

struct Owned {
    context: ITfContext,
    window: ForegroundTarget,
    focus_epoch: u64,
    anchor: ITfRange,
    composition: Option<ITfComposition>,
    terminated: Rc<Cell<bool>>,
    text: Vec<u16>,
}

#[implement(ITfCompositionSink)]
struct CompositionSink(Rc<Cell<bool>>);

impl ITfCompositionSink_Impl for CompositionSink_Impl {
    fn OnCompositionTerminated(&self, _: u32, _: Option<&ITfComposition>) -> Result<()> {
        self.0.set(true);
        Ok(())
    }
}

#[implement(ITfThreadMgrEventSink)]
pub struct FocusSink(pub Rc<Cell<u64>>);

impl ITfThreadMgrEventSink_Impl for FocusSink_Impl {
    fn OnInitDocumentMgr(&self, _: Option<&ITfDocumentMgr>) -> Result<()> {
        Ok(())
    }

    fn OnUninitDocumentMgr(&self, _: Option<&ITfDocumentMgr>) -> Result<()> {
        Ok(())
    }

    fn OnSetFocus(
        &self,
        new: Option<&ITfDocumentMgr>,
        previous: Option<&ITfDocumentMgr>,
    ) -> Result<()> {
        if new != previous {
            self.0.set(self.0.get().wrapping_add(1));
        }
        Ok(())
    }

    fn OnPushContext(&self, _: Option<&ITfContext>) -> Result<()> {
        self.0.set(self.0.get().wrapping_add(1));
        Ok(())
    }

    fn OnPopContext(&self, _: Option<&ITfContext>) -> Result<()> {
        self.0.set(self.0.get().wrapping_add(1));
        Ok(())
    }
}

pub struct Ticket {
    result: Rc<Cell<Option<u8>>>,
    valid: Rc<Cell<bool>>,
}

impl Ticket {
    pub fn result(&self) -> Option<u8> {
        self.result.get()
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.valid.set(false);
    }
}

impl Session {
    pub fn new(installed: bool) -> Self {
        Self { installed, ..Self::default() }
    }

    pub fn can_arm_shortcut(
        self: &Rc<Self>,
        manager: &ITfThreadMgr,
        client_id: u32,
        window: ForegroundTarget,
    ) -> bool {
        unsafe { focused_context(manager) }
            .and_then(|context| {
                self.request_on(
                    manager, client_id, context, window, Command::ArmShortcut,
                    TF_ES_SYNC | TF_ES_READ,
                )
            })
            .and_then(|ticket| ticket.result())
            == Some(APPLIED)
    }

    pub fn request(
        self: &Rc<Self>,
        manager: &ITfThreadMgr,
        client_id: u32,
        window: ForegroundTarget,
        command: Command,
    ) -> Option<Ticket> {
        let context = match command {
            Command::Begin => unsafe { focused_context(manager)? },
            Command::BeginAtKey | Command::ArmShortcut => return None,
            _ => {
                let owned = self.owned.try_borrow().ok().or_else(|| {
                    mark_activation("edit-request-state-busy");
                    None
                })?;
                let Some(active) = owned.as_ref() else {
                    mark_activation("edit-request-no-owned-context");
                    return None;
                };
                active.context.clone()
            }
        };
        self.request_on(manager, client_id, context, window, command, TF_ES_ASYNC | TF_ES_READWRITE)
    }

    pub fn begin_at_key(
        self: &Rc<Self>,
        manager: &ITfThreadMgr,
        client_id: u32,
        context: &ITfContext,
        window: ForegroundTarget,
    ) -> u8 {
        self.request_on(
            manager,
            client_id,
            context.clone(),
            window,
            Command::BeginAtKey,
            TF_ES_SYNC | TF_ES_READWRITE,
        )
        .and_then(|ticket| ticket.result())
        .unwrap_or(REJECTED)
    }

    fn request_on(
        self: &Rc<Self>,
        manager: &ITfThreadMgr,
        client_id: u32,
        context: ITfContext,
        window: ForegroundTarget,
        command: Command,
        flags: TF_CONTEXT_EDIT_CONTEXT_FLAGS,
    ) -> Option<Ticket> {
        let ticket = Ticket {
            result: Rc::new(Cell::new(None)),
            valid: Rc::new(Cell::new(true)),
        };
        let edit: ITfEditSession = Edit {
            manager: manager.clone(),
            context: context.clone(),
            window,
            owner: self.clone(),
            focus_epoch: self.focus_epoch.get(),
            command: RefCell::new(Some(command)),
            result: ticket.result.clone(),
            valid: ticket.valid.clone(),
        }
        .into();
        let status = diagnostic_result(
            unsafe { context.RequestEditSession(client_id, &edit, flags) },
            "edit-session-api",
        )?;
        diagnostic_result(status.ok(), "edit-session-result")?;
        Some(ticket)
    }

    pub fn detach(&self, client_id: u32) {
        let Some(owned) = self
            .owned
            .try_borrow_mut()
            .ok()
            .and_then(|mut owned| owned.take())
        else {
            return;
        };
        if let Some(composition) = owned.composition.filter(|_| !owned.terminated.get()) {
            let edit: ITfEditSession = EndEdit(composition).into();
            let _ = unsafe {
                owned
                    .context
                    .RequestEditSession(client_id, &edit, TF_ES_ASYNC | TF_ES_READWRITE)
            };
        }
    }
}

#[implement(ITfEditSession)]
struct EndEdit(ITfComposition);

impl ITfEditSession_Impl for EndEdit_Impl {
    fn DoEditSession(&self, cookie: u32) -> Result<()> {
        // The range may have been edited or moved. Releasing the marker preserves its text.
        unsafe { self.0.EndComposition(cookie) }
    }
}

#[implement(ITfEditSession)]
struct Edit {
    manager: ITfThreadMgr,
    context: ITfContext,
    window: ForegroundTarget,
    owner: Rc<Session>,
    focus_epoch: u64,
    command: RefCell<Option<Command>>,
    result: Rc<Cell<Option<u8>>>,
    valid: Rc<Cell<bool>>,
}

impl ITfEditSession_Impl for Edit_Impl {
    fn DoEditSession(&self, cookie: u32) -> Result<()> {
        if self.valid.get() {
            if let Some(command) = self.command.borrow_mut().take() {
                let phase = match &command {
                    Command::Begin => "begin",
                    Command::BeginAtKey => "key-begin",
                    Command::ArmShortcut => "shortcut-probe",
                    Command::Update(_) => "update",
                    Command::Finish(_) => "finish",
                    Command::Cancel => "cancel",
                };
                let status = unsafe { self.apply(cookie, command) };
                let outcome = match status {
                    APPLIED => "applied",
                    REJECTED => "rejected",
                    _ => "ended",
                };
                mark_activation(&format!("edit-{phase}-{outcome}"));
                self.result.set(Some(status));
            }
        }
        Ok(())
    }
}

impl Edit {
    unsafe fn apply(&self, cookie: u32, command: Command) -> u8 {
        let key_begin = matches!(command, Command::BeginAtKey);
        let begin = key_begin || matches!(command, Command::Begin);
        let probing = matches!(command, Command::ArmShortcut);
        let failure = if begin || probing { REJECTED } else { ENDED };
        if foreground() != Some(self.window) {
            mark_activation("edit-foreground-changed");
            return failure;
        }
        if self.focus_epoch != self.owner.focus_epoch.get() {
            mark_activation("edit-focus-epoch-changed");
            return failure;
        }
        let Some(context) = focused_context(&self.manager) else {
            return failure;
        };
        if context != self.context {
            mark_activation("edit-context-changed");
            return failure;
        }
        let Some(caret) = collapsed_selection(&self.context, cookie) else {
            return failure;
        };
        let Some(status) = diagnostic_result(self.context.GetStatus(), "edit-field-status") else {
            return failure;
        };
        if status.dwDynamicFlags & (TF_SD_READONLY | TF_SD_LOADING) != 0 {
            mark_activation("edit-read-only");
            return failure;
        }
        if !can_edit_field(&self.context, cookie, &caret, self.window, self.owner.installed) {
            mark_activation("edit-unsupported-field");
            return failure;
        }
        if probing {
            // This read-only probe never opens or modifies a composition.
            return APPLIED;
        }
        let Ok(mut owned) = self.owner.owned.try_borrow_mut() else {
            mark_activation("edit-state-busy");
            return failure;
        };
        if begin {
            if owned.is_some() {
                mark_activation("edit-begin-existing-state");
                return ENDED;
            }
            if !key_begin && !test_field_is_armed(&self.context, cookie, &caret) {
                return REJECTED;
            }
            *owned = Some(Owned {
                context: self.context.clone(),
                window: self.window,
                focus_epoch: self.focus_epoch,
                anchor: caret,
                composition: None,
                terminated: Rc::new(Cell::new(false)),
                text: Vec::new(),
            });
            if key_begin {
                // The Windows key callback identifies the actual editor.
                let active = owned.as_mut().expect("the caret was just reserved");
                let caret = active.anchor.clone();
                if active.start_composition(cookie, &caret).is_none() {
                    return REJECTED;
                }
            }
            return APPLIED;
        }
        let Some(active) = owned.as_mut() else {
            mark_activation("edit-no-active-state");
            return ENDED;
        };
        if active.context != self.context
            || active.window != self.window
            || active.focus_epoch != self.focus_epoch
        {
            mark_activation("edit-owned-focus-changed");
            return ENDED;
        }
        if active.terminated.get() {
            mark_activation("edit-composition-already-terminated");
            return ENDED;
        }
        if active.composition.is_none() && !test_field_is_armed(&self.context, cookie, &caret) {
            return ENDED;
        }
        let (text, finish) = match command {
            Command::Update(text) => (text, false),
            Command::Finish(text) => (text, true),
            Command::Cancel => (String::new(), true),
            Command::Begin | Command::BeginAtKey | Command::ArmShortcut => unreachable!(),
        };
        let outcome = active.replace(cookie, &caret, text.encode_utf16().collect(), finish);
        if outcome == APPLIED && finish {
            *owned = None;
        }
        outcome
    }
}

impl Owned {
    unsafe fn start_composition(&mut self, cookie: u32, caret: &ITfRange) -> Option<ITfRange> {
        let context = diagnostic_result(
            self.context.cast::<ITfContextComposition>(),
            "edit-composition-interface",
        )?;
        let sink: ITfCompositionSink = CompositionSink(self.terminated.clone()).into();
        let composition = diagnostic_result(
            context.StartComposition(cookie, caret, &sink),
            "edit-start-composition",
        )?;
        // Windows can return success with a null composition when the editor
        // refuses it. windows-rs treats a null interface as an error.
        let range = composition.GetRange();
        self.composition = Some(composition);
        let range = diagnostic_result(range, "edit-first-composition-range")?;
        if self.terminated.get()
            || !matches!(range.IsEmpty(cookie), Ok(empty) if empty.as_bool())
            || !caret_matches(cookie, caret, &range)
        {
            mark_activation("edit-first-composition-invalid");
            return None;
        }
        mark_activation("edit-composition-started");
        Some(range)
    }

    unsafe fn replace(
        &mut self,
        cookie: u32,
        caret: &ITfRange,
        text: Vec<u16>,
        finish: bool,
    ) -> u8 {
        let range = if let Some(composition) = &self.composition {
            let Some(range) = diagnostic_result(composition.GetRange(), "edit-composition-range")
            else {
                return ENDED;
            };
            if !caret_matches(cookie, caret, &range) {
                mark_activation("edit-composition-caret-mismatch");
                return ENDED;
            }
            if !text_matches(cookie, &range, &self.text) {
                mark_activation("edit-composition-text-mismatch");
                return ENDED;
            }
            range
        } else {
            if !matches!(self.anchor.IsEmpty(cookie), Ok(empty) if empty.as_bool())
                || !caret_matches(cookie, caret, &self.anchor)
            {
                mark_activation("edit-first-caret-mismatch");
                return ENDED;
            }
            if text.is_empty() {
                return APPLIED;
            }
            let Some(range) = self.start_composition(cookie, caret) else {
                return REJECTED;
            };
            range
        };
        if self.text != text {
            if diagnostic_result(range.SetText(cookie, 0, &text), "edit-set-text").is_none() {
                return ENDED;
            }
            if self.terminated.get() {
                mark_activation("edit-terminated-during-set-text");
                return ENDED;
            }
            let composition = self
                .composition
                .as_ref()
                .expect("the range belongs to a composition");
            let updated = composition.GetRange().and_then(|range| {
                range.Collapse(cookie, TF_ANCHOR_END)?;
                set_caret(&self.context, cookie, range)
            });
            if diagnostic_result(updated, "edit-set-caret").is_none() {
                return ENDED;
            }
            self.text = text;
        }
        if finish {
            if let Some(composition) = &self.composition {
                if diagnostic_result(composition.EndComposition(cookie), "edit-end-composition")
                    .is_none()
                {
                    return ENDED;
                }
            }
        }
        APPLIED
    }
}

// An unknown Windows input scope is acceptable only for an explicitly prepared
// scratch field. Read the two small markers under the same lock as the write.
unsafe fn test_field_is_armed(context: &ITfContext, cookie: u32, caret: &ITfRange) -> bool {
    let Some(editor) = supported_editor() else {
        mark_activation("edit-marker-editor-unavailable");
        return false;
    };
    let (before, after) = scratch_markers(editor);
    let before: Vec<u16> = before.encode_utf16().collect();
    let after: Vec<u16> = after.encode_utf16().collect();
    let result = match marker_matches(cookie, caret, &before, true) {
        MarkerMatch::Exact => marker_matches(cookie, caret, &after, false),
        other => other,
    };
    match result {
        MarkerMatch::Exact if editor == EditorKind::Notepad => true,
        MarkerMatch::Exact | MarkerMatch::Clamped => {
            bounded_scratch_ranges_match(context, cookie, caret, &before, &after).unwrap_or(false)
        }
        MarkerMatch::Rejected => false,
    }
}

fn scratch_markers(editor: EditorKind) -> (&'static str, &'static str) {
    match editor {
        EditorKind::Notepad => ("DRAFTR-BEFORE ", " DRAFTR-AFTER"),
        EditorKind::Codex => ("DRAFTR-BEFORE[", "]DRAFTR-AFTER"),
    }
}

enum MarkerMatch {
    Exact,
    Clamped,
    Rejected,
}

unsafe fn marker_matches(
    cookie: u32,
    caret: &ITfRange,
    expected: &[u16],
    before: bool,
) -> MarkerMatch {
    let side = if before { "before" } else { "after" };
    let Some(range) = diagnostic_result(caret.Clone(), &format!("edit-marker-{side}-clone")) else {
        return MarkerMatch::Rejected;
    };
    let mut moved = 0;
    let length = expected.len() as i32;
    let (shift, required) = if before {
        (
            range.ShiftStart(cookie, -length, &mut moved, std::ptr::null()),
            -length,
        )
    } else {
        (
            range.ShiftEnd(cookie, length, &mut moved, std::ptr::null()),
            length,
        )
    };
    if diagnostic_result(shift, &format!("edit-marker-{side}-shift")).is_none() {
        return MarkerMatch::Rejected;
    }
    if moved != required {
        mark_activation(&format!("edit-marker-{side}-short-shift"));
        return if (required.min(0)..=required.max(0)).contains(&moved) {
            MarkerMatch::Clamped
        } else {
            MarkerMatch::Rejected
        };
    }
    let mut actual = vec![0; expected.len() + 1];
    let mut count = 0;
    if diagnostic_result(
        range.GetText(cookie, 0, &mut actual, &mut count),
        &format!("edit-marker-{side}-read"),
    )
    .is_none()
    {
        return MarkerMatch::Rejected;
    }
    if count as usize != expected.len() {
        mark_activation(&format!("edit-marker-{side}-length"));
        return MarkerMatch::Rejected;
    }
    let actual = &actual[..count as usize];
    if actual == expected {
        return MarkerMatch::Exact;
    }
    let delimiter = if before { expected.len() - 1 } else { 0 };
    let difference = if only_nonbreaking_delimiter(actual, expected, delimiter) {
        "nonbreaking-delimiter"
    } else {
        "text-mismatch"
    };
    mark_activation(&format!("edit-marker-{side}-{difference}"));
    MarkerMatch::Rejected
}

unsafe fn bounded_scratch_ranges_match(
    context: &ITfContext,
    cookie: u32,
    caret: &ITfRange,
    before: &[u16],
    after: &[u16],
) -> Option<bool> {
    // Both ranges share the document start. The prefix ends exactly at the
    // collapsed caret, independently of a character shift's region limits.
    let start = diagnostic_result(context.GetStart(cookie), "edit-marker-bounded-start")?;
    let end = diagnostic_result(context.GetEnd(cookie), "edit-marker-bounded-end")?;
    let document = diagnostic_result(start.Clone(), "edit-marker-bounded-clone")?;
    let prefix = diagnostic_result(start.Clone(), "edit-marker-bounded-clone")?;
    diagnostic_result(
        document.ShiftEndToRange(cookie, &end, TF_ANCHOR_END),
        "edit-marker-bounded-document-shift",
    )?;
    diagnostic_result(
        prefix.ShiftEndToRange(cookie, caret, TF_ANCHOR_END),
        "edit-marker-bounded-prefix-shift",
    )?;
    if !matches!(
        document.CompareStart(cookie, &start, TF_ANCHOR_START),
        Ok(0)
    ) || !matches!(document.CompareEnd(cookie, &end, TF_ANCHOR_END), Ok(0))
        || !matches!(prefix.CompareStart(cookie, &start, TF_ANCHOR_START), Ok(0))
        || !matches!(prefix.CompareEnd(cookie, caret, TF_ANCHOR_END), Ok(0))
    {
        mark_activation("edit-marker-bounded-anchor-mismatch");
        return None;
    }

    let document_text = read_scratch_range(cookie, &document, before.len() + after.len())?;
    let prefix_text = read_scratch_range(cookie, &prefix, before.len())?;
    let exact = scratch_ranges_are_exact(&document_text, &prefix_text, before, after);
    mark_activation(if exact {
        "edit-marker-bounded-applied"
    } else if prefix_text != before {
        mismatched_prefix_stage(&prefix_text, before)
    } else {
        "edit-marker-bounded-document-mismatch"
    });
    Some(exact)
}

unsafe fn read_scratch_range(
    cookie: u32,
    range: &ITfRange,
    expected_len: usize,
) -> Option<Vec<u16>> {
    // These are temporary verification ranges, so a read can advance their
    // starts. Requiring the read to reach the end rules out partial text.
    let mut text = vec![0; expected_len + 1];
    let mut count = 0;
    diagnostic_result(
        range.GetText(cookie, TF_TF_MOVESTART, &mut text, &mut count),
        "edit-marker-bounded-read",
    )?;
    if count as usize > text.len()
        || !diagnostic_result(range.IsEmpty(cookie), "edit-marker-bounded-read-end")?.as_bool()
    {
        mark_activation("edit-marker-bounded-incomplete-read");
        return None;
    }
    text.truncate(count as usize);
    Some(text)
}

fn scratch_ranges_are_exact(
    document: &[u16],
    prefix: &[u16],
    before: &[u16],
    after: &[u16],
) -> bool {
    prefix == before && document.strip_prefix(before) == Some(after)
}

fn mismatched_prefix_stage(actual: &[u16], before: &[u16]) -> &'static str {
    if actual.is_empty() {
        "edit-marker-bounded-prefix-empty"
    } else if actual.iter().all(|unit| *unit == 0x00A0) {
        "edit-marker-bounded-prefix-nbsp-only"
    } else if only_nonbreaking_delimiter(actual, before, before.len() - 1) {
        "edit-marker-bounded-prefix-nonbreaking-delimiter"
    } else {
        "edit-marker-bounded-prefix-mismatch"
    }
}

fn only_nonbreaking_delimiter(actual: &[u16], expected: &[u16], delimiter: usize) -> bool {
    const ASCII_SPACE: u16 = 0x0020;
    const NONBREAKING_SPACE: u16 = 0x00A0;
    actual.len() == expected.len()
        && actual.get(delimiter) == Some(&NONBREAKING_SPACE)
        && expected.get(delimiter) == Some(&ASCII_SPACE)
        && actual[..delimiter] == expected[..delimiter]
        && actual[delimiter + 1..] == expected[delimiter + 1..]
}

unsafe fn focused_context(manager: &ITfThreadMgr) -> Option<ITfContext> {
    let document = diagnostic_result(manager.GetFocus(), "edit-get-focus")?;
    diagnostic_result(document.GetTop(), "edit-get-context")
}

fn diagnostic_result<T>(result: Result<T>, stage: &str) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(error) => {
            mark_activation(&format!("{stage}-{:08X}", error.code().0 as u32));
            None
        }
    }
}

unsafe fn collapsed_selection(context: &ITfContext, cookie: u32) -> Option<ITfRange> {
    let mut selection = TF_SELECTION::default();
    let mut fetched = 0;
    let result = context.GetSelection(
        cookie,
        TF_DEFAULT_SELECTION,
        std::slice::from_mut(&mut selection),
        &mut fetched,
    );
    let range = ManuallyDrop::take(&mut selection.range);
    diagnostic_result(result, "edit-get-selection")?;
    if fetched != 1 {
        mark_activation("edit-selection-count");
        return None;
    }
    let Some(range) = range else {
        mark_activation("edit-no-selection-range");
        return None;
    };
    if !diagnostic_result(range.IsEmpty(cookie), "edit-selection-empty-query")?.as_bool() {
        mark_activation("edit-selection-not-collapsed");
        return None;
    }
    Some(range)
}

unsafe fn caret_matches(cookie: u32, caret: &ITfRange, range: &ITfRange) -> bool {
    matches!(caret.CompareStart(cookie, range, TF_ANCHOR_END), Ok(0))
}

unsafe fn text_matches(cookie: u32, range: &ITfRange, expected: &[u16]) -> bool {
    let mut actual = vec![0; expected.len() + 1];
    let mut count = 0;
    range.GetText(cookie, 0, &mut actual, &mut count).is_ok()
        && count as usize == expected.len()
        && actual.get(..count as usize) == Some(expected)
}

unsafe fn set_caret(context: &ITfContext, cookie: u32, range: ITfRange) -> Result<()> {
    let mut selection = TF_SELECTION {
        range: ManuallyDrop::new(Some(range)),
        style: TF_SELECTIONSTYLE {
            ase: TF_AE_NONE,
            fInterimChar: BOOL(0),
        },
    };
    let result = context.SetSelection(cookie, std::slice::from_ref(&selection));
    ManuallyDrop::drop(&mut selection.range);
    result
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FieldScope {
    Text,
    Protected,
    Unknown,
}

fn classify_scope(scopes: &[InputScope]) -> FieldScope {
    if scopes.iter().any(|scope| matches!(
        *scope,
        IS_PASSWORD | IS_PRIVATE | IS_LOGINNAME | IS_NUMERIC_PASSWORD | IS_NUMERIC_PIN
            | IS_ALPHANUMERIC_PIN | IS_ALPHANUMERIC_PIN_SET
    )) {
        FieldScope::Protected
    } else if scopes.iter().any(|scope| (IS_DEFAULT.0..=IS_CHAT_WITHOUT_EMOJI.0).contains(&scope.0)) {
        FieldScope::Text
    } else {
        FieldScope::Unknown
    }
}

fn native_edit_class(class: &str) -> bool {
    ["Edit", "RichEdit", "RichEdit20A", "RichEdit20W", "RichEdit50W", "RichEdit60W", "RichEditD2D", "RichEditD2DPT"]
        .iter().any(|name| class.eq_ignore_ascii_case(name))
}

unsafe fn can_edit_field(
    context: &ITfContext,
    cookie: u32,
    range: &ITfRange,
    window: ForegroundTarget,
    installed: bool,
) -> bool {
    let scope = field_scope(context, cookie, range);
    let native = window_class(window.control).is_some_and(|class| native_edit_class(&class));
    if native {
        let style = GetWindowLongW(window.control, GWL_STYLE);
        if style == 0 || style & (ES_PASSWORD | ES_READONLY) != 0 {
            return false;
        }
    }
    match scope {
        FieldScope::Protected => false,
        FieldScope::Text => true,
        FieldScope::Unknown => !installed || native || previously_verified_editor(),
    }
}

unsafe fn field_scope(context: &ITfContext, cookie: u32, range: &ITfRange) -> FieldScope {
    let Ok(value) = context
        .GetAppProperty(&GUID_PROP_INPUTSCOPE)
        .and_then(|property| property.GetValue(cookie, range))
    else {
        return FieldScope::Unknown;
    };
    let Ok(scope) = IUnknown::try_from(&value).and_then(|unknown| unknown.cast::<ITfInputScope>())
    else {
        return FieldScope::Unknown;
    };
    let mut scopes = std::ptr::null_mut();
    let mut count = 0;
    let query = scope.GetInputScopes(&mut scopes, &mut count);
    if scopes.is_null() {
        return FieldScope::Unknown;
    }
    let result = if query.is_ok() && count <= 64 {
        classify_scope(std::slice::from_raw_parts(scopes, count as usize))
    } else {
        FieldScope::Unknown
    };
    CoTaskMemFree(Some(scopes.cast()));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_and_private_scope_veto_other_editable_scopes() {
        assert_eq!(classify_scope(&[IS_DEFAULT, IS_PASSWORD]), FieldScope::Protected);
        assert_eq!(classify_scope(&[IS_PRIVATE]), FieldScope::Protected);
        assert_eq!(classify_scope(&[IS_LOGINNAME]), FieldScope::Protected);
        assert_eq!(classify_scope(&[IS_DEFAULT]), FieldScope::Text);
        assert_eq!(classify_scope(&[]), FieldScope::Unknown);
        assert_eq!(classify_scope(&[InputScope(777)]), FieldScope::Unknown);
        assert!(native_edit_class("RichEditD2DPT"));
        assert!(!native_edit_class("Chrome_WidgetWin_1"));
    }

    #[test]
    fn bounded_fallback_requires_the_exact_document_and_caret() {
        let before: Vec<u16> = "DRAFTR-BEFORE ".encode_utf16().collect();
        let after: Vec<u16> = " DRAFTR-AFTER".encode_utf16().collect();
        let document = [before.as_slice(), after.as_slice()].concat();

        assert!(scratch_ranges_are_exact(
            &document, &before, &before, &after
        ));
        assert!(!scratch_ranges_are_exact(
            &document,
            &document[..before.len() - 1],
            &before,
            &after
        ));
        assert!(!scratch_ranges_are_exact(
            &document,
            &document[..before.len() + 1],
            &before,
            &after
        ));
        let mut changed = document.clone();
        changed[before.len()] = 0x00A0;
        assert!(!scratch_ranges_are_exact(
            &changed, &before, &before, &after
        ));
        let mut extra = document.clone();
        extra.push(b'X' as u16);
        assert!(!scratch_ranges_are_exact(&extra, &before, &before, &after));
        assert!(!scratch_ranges_are_exact(
            &document[..document.len() - 1],
            &before,
            &before,
            &after
        ));
    }

    #[test]
    fn codex_requires_brackets_at_the_caret_without_changing_notepad_markers() {
        let (before, after) = scratch_markers(EditorKind::Codex);
        assert_eq!(format!("{before}{after}"), "DRAFTR-BEFORE[]DRAFTR-AFTER");
        let before: Vec<u16> = before.encode_utf16().collect();
        let after: Vec<u16> = after.encode_utf16().collect();
        let document = [before.as_slice(), after.as_slice()].concat();
        assert!(scratch_ranges_are_exact(
            &document, &before, &before, &after
        ));
        assert!(!scratch_ranges_are_exact(
            &document,
            &document[..before.len() + 1],
            &before,
            &after,
        ));
        let (notepad_before, notepad_after) = scratch_markers(EditorKind::Notepad);
        assert_eq!(
            (notepad_before, notepad_after),
            ("DRAFTR-BEFORE ", " DRAFTR-AFTER")
        );
        let notepad: Vec<u16> = format!("{notepad_before}{notepad_after}")
            .encode_utf16()
            .collect();
        assert!(!scratch_ranges_are_exact(
            &notepad, &before, &before, &after
        ));
    }

    #[test]
    fn bounded_prefix_probe_classifies_empty_and_nonbreaking_space_without_its_content() {
        let expected: Vec<u16> = "DRAFTR-BEFORE[".encode_utf16().collect();
        assert_eq!(
            mismatched_prefix_stage(&[], &expected),
            "edit-marker-bounded-prefix-empty"
        );
        assert_eq!(
            mismatched_prefix_stage(&[0x00A0], &expected),
            "edit-marker-bounded-prefix-nbsp-only"
        );
    }

    #[test]
    fn marker_probe_classifies_only_nonbreaking_delimiter_differences() {
        let expected: Vec<u16> = "DRAFTR-BEFORE ".encode_utf16().collect();
        let delimiter = expected.len() - 1;
        let mut actual = expected.clone();
        assert!(!only_nonbreaking_delimiter(&actual, &expected, delimiter));
        actual[delimiter] = 0x00A0;
        assert!(only_nonbreaking_delimiter(&actual, &expected, delimiter));
        actual[0] = b'X' as u16;
        assert!(!only_nonbreaking_delimiter(&actual, &expected, delimiter));
    }
}
