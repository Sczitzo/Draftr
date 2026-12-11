use crate::protocol::Command;
use crate::{foreground, ForegroundTarget};
use std::cell::{Cell, RefCell};
use std::mem::ManuallyDrop;
use std::rc::Rc;
use windows::core::{implement, IUnknown, Interface, Result};
use windows::Win32::Foundation::BOOL;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::TextServices::*;

pub const APPLIED: u8 = 0;
pub const REJECTED: u8 = 1;
pub const ENDED: u8 = 2;

#[derive(Default)]
pub struct Session {
    owned: RefCell<Option<Owned>>,
    pub focus_epoch: Rc<Cell<u64>>,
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
    pub fn request(
        self: &Rc<Self>,
        manager: &ITfThreadMgr,
        client_id: u32,
        window: ForegroundTarget,
        command: Command,
    ) -> Option<Ticket> {
        let context = match command {
            Command::Begin => unsafe { manager.GetFocus().ok()?.GetTop().ok()? },
            _ => self.owned.try_borrow().ok()?.as_ref()?.context.clone(),
        };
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
        let status =
            unsafe { context.RequestEditSession(client_id, &edit, TF_ES_ASYNC | TF_ES_READWRITE) }
                .ok()?;
        status.ok().ok()?;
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
                self.result
                    .set(Some(unsafe { self.apply(cookie, command) }));
            }
        }
        Ok(())
    }
}

impl Edit {
    unsafe fn apply(&self, cookie: u32, command: Command) -> u8 {
        let begin = matches!(command, Command::Begin);
        let failure = if begin { REJECTED } else { ENDED };
        if foreground() != Some(self.window) || self.focus_epoch != self.owner.focus_epoch.get() {
            return failure;
        }
        if self
            .manager
            .GetFocus()
            .and_then(|doc| doc.GetTop())
            .as_ref()
            != Ok(&self.context)
        {
            return failure;
        }
        let Ok(mut owned) = self.owner.owned.try_borrow_mut() else {
            return failure;
        };
        let Some(caret) = collapsed_selection(&self.context, cookie) else {
            return failure;
        };
        if self
            .context
            .GetStatus()
            .map_or(true, |status| status.dwDynamicFlags & TF_SD_READONLY != 0)
            || protected_input(&self.context, cookie, &caret)
        {
            return failure;
        }
        if begin {
            if owned.is_some() {
                return ENDED;
            }
            if !test_field_is_armed(cookie, &caret) {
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
            return APPLIED;
        }
        let Some(active) = owned.as_mut() else {
            return ENDED;
        };
        if active.context != self.context
            || active.window != self.window
            || active.focus_epoch != self.focus_epoch
            || active.terminated.get()
        {
            return ENDED;
        }
        if active.composition.is_none() && !test_field_is_armed(cookie, &caret) {
            return ENDED;
        }
        let (text, finish) = match command {
            Command::Update(text) => (text, false),
            Command::Finish(text) => (text, true),
            Command::Cancel => (String::new(), true),
            Command::Begin => unreachable!(),
        };
        let outcome = active.replace(cookie, &caret, text.encode_utf16().collect(), finish);
        if outcome == APPLIED && finish {
            *owned = None;
        }
        outcome
    }
}

impl Owned {
    unsafe fn replace(
        &mut self,
        cookie: u32,
        caret: &ITfRange,
        text: Vec<u16>,
        finish: bool,
    ) -> u8 {
        let range = if let Some(composition) = &self.composition {
            let Ok(range) = composition.GetRange() else {
                return ENDED;
            };
            if !caret_matches(cookie, caret, &range) || !text_matches(cookie, &range, &self.text) {
                return ENDED;
            }
            range
        } else {
            if !matches!(self.anchor.IsEmpty(cookie), Ok(empty) if empty.as_bool())
                || !caret_matches(cookie, caret, &self.anchor)
            {
                return ENDED;
            }
            if text.is_empty() {
                return APPLIED;
            }
            let Ok(context) = self.context.cast::<ITfContextComposition>() else {
                return REJECTED;
            };
            let sink: ITfCompositionSink = CompositionSink(self.terminated.clone()).into();
            let Ok(composition) = context.StartComposition(cookie, caret, &sink) else {
                return REJECTED;
            };
            let range_result = composition.GetRange();
            self.composition = Some(composition);
            let Ok(range) = range_result else {
                return ENDED;
            };
            if self.terminated.get()
                || !matches!(range.IsEmpty(cookie), Ok(empty) if empty.as_bool())
            {
                return ENDED;
            }
            range
        };
        if self.text != text {
            if range.SetText(cookie, 0, &text).is_err() || self.terminated.get() {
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
            if updated.is_err() {
                return ENDED;
            }
            self.text = text;
        }
        if finish {
            if let Some(composition) = &self.composition {
                if composition.EndComposition(cookie).is_err() {
                    return ENDED;
                }
            }
        }
        APPLIED
    }
}

// An unknown Windows input scope is acceptable only for an explicitly prepared
// scratch field. Read the two small markers under the same lock as the write.
unsafe fn test_field_is_armed(cookie: u32, caret: &ITfRange) -> bool {
    let before: Vec<u16> = "DRAFTR-BEFORE ".encode_utf16().collect();
    let after: Vec<u16> = " DRAFTR-AFTER".encode_utf16().collect();
    let (Ok(left), Ok(right)) = (caret.Clone(), caret.Clone()) else {
        return false;
    };
    let mut moved_left = 0;
    let mut moved_right = 0;
    left.ShiftStart(
        cookie,
        -(before.len() as i32),
        &mut moved_left,
        std::ptr::null(),
    )
    .is_ok()
        && moved_left == -(before.len() as i32)
        && text_matches(cookie, &left, &before)
        && right
            .ShiftEnd(
                cookie,
                after.len() as i32,
                &mut moved_right,
                std::ptr::null(),
            )
            .is_ok()
        && moved_right == after.len() as i32
        && text_matches(cookie, &right, &after)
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
    let range = ManuallyDrop::take(&mut selection.range)?;
    if result.is_err() || fetched != 1 || !range.IsEmpty(cookie).ok()?.as_bool() {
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

unsafe fn protected_input(context: &ITfContext, cookie: u32, range: &ITfRange) -> bool {
    let Ok(value) = context
        .GetAppProperty(&GUID_PROP_INPUTSCOPE)
        .and_then(|property| property.GetValue(cookie, range))
    else {
        return false;
    };
    let Ok(scope) = IUnknown::try_from(&value).and_then(|unknown| unknown.cast::<ITfInputScope>())
    else {
        return false;
    };
    let mut scopes = std::ptr::null_mut();
    let mut count = 0;
    let query = scope.GetInputScopes(&mut scopes, &mut count);
    if scopes.is_null() {
        return false;
    }
    let sensitive = query.is_ok()
        && std::slice::from_raw_parts(scopes, count as usize)
            .iter()
            .any(|scope| {
                matches!(
                    *scope,
                    IS_PASSWORD
                        | IS_NUMERIC_PASSWORD
                        | IS_NUMERIC_PIN
                        | IS_ALPHANUMERIC_PIN
                        | IS_ALPHANUMERIC_PIN_SET
                )
            });
    CoTaskMemFree(Some(scopes.cast()));
    sensitive
}
