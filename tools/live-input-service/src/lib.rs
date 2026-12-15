#![cfg(windows)]
#![allow(non_snake_case)]

mod editor;
mod protocol;

use editor::{FocusSink, Session, Ticket, APPLIED, ENDED, REJECTED};
use protocol::{decode, discovery, Command, Shortcuts, MAX_FRAME};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::ptr;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use windows::core::{implement, Error, IUnknown, Interface, Result, GUID, HRESULT, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, BOOL, CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, HANDLE,
    HINSTANCE, HMODULE, HWND, LPARAM, WPARAM, S_FALSE, S_OK,
};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::Pipes::{
    GetNamedPipeServerProcessId, PeekNamedPipe, SetNamedPipeHandleState, PIPE_NOWAIT,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThreadId, OpenProcess, OpenProcessToken,
    QueryFullProcessImageNameW, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::TextServices::*;
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId,
    KillTimer, SetTimer, GA_ROOT, GUITHREADINFO, GUI_INMENUMODE, GUI_INMOVESIZE,
    GUI_POPUPMENUMODE, GUI_SYSTEMMENUMODE,
};

const CLASS_ID: GUID = GUID::from_u128(0x366ef8f0_18a3_4ab6_b63b_21846a82cfc7);
const INSTALLED_CLASS: GUID = GUID::from_u128(0x2966ad96_a02f_4e62_87d6_b87777ae24bf);
const CONTROLLER_EXE: &str = "Draftr Live Input Trial.exe";
const CONFIG_FILE: &str = "live-input-pipe.txt";
const INSTALLED_CONFIG: &str = "live-input-production-pipe.txt";
const INSTALLED_STATE: &str = "live-input-installed.txt";
const SHORTCUT_READY: u8 = 3;
const PLAIN_APPLIED: u8 = 4;
const ACTIVATION_PROBE: &str = "live-input-activation-probe.txt";
const RETRY_INTERVAL: Duration = Duration::from_millis(150);
const REQUEST_LIMIT: Duration = Duration::from_secs(2);
const CLEAN_KEY_ID: GUID = GUID::from_u128(0xb2cd05d3_a552_4e66_b50d_02d96faa9012);
const PLAIN_KEY_ID: GUID = GUID::from_u128(0xab95c30a_1403_477c_9938_b39ed026d10a);
static MODULE: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static LIVE_OBJECTS: AtomicUsize = AtomicUsize::new(0);
static SERVER_LOCKS: AtomicUsize = AtomicUsize::new(0);
static CALLBACKS_REGISTERED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static ENDPOINTS: RefCell<HashMap<usize, Rc<RefCell<Endpoint>>>> = RefCell::new(HashMap::new());
}

#[no_mangle]
pub extern "system" fn DllMain(module: HINSTANCE, reason: u32, _: *mut c_void) -> BOOL {
    if reason == 1 {
        MODULE.store(module.0, Ordering::Relaxed);
    }
    BOOL(1)
}

#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(
    class: *const GUID,
    interface: *const GUID,
    result: *mut *mut c_void,
) -> HRESULT {
    if result.is_null() || class.is_null() || interface.is_null() {
        return E_POINTER;
    }
    *result = ptr::null_mut();
    let installed = *class == INSTALLED_CLASS;
    if *class != CLASS_ID && !installed {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    mark_activation("class-factory");
    let factory: IClassFactory = Factory {
        _lease: ComLease::new(),
        installed,
    }
    .into();
    factory.query(interface, result)
}

#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    // Once a supported editor receives callbacks, a queued edit or timer can
    // outlive deactivation. In other hosts no callback keeps the DLL resident.
    if CALLBACKS_REGISTERED.load(Ordering::SeqCst)
        || LIVE_OBJECTS.load(Ordering::SeqCst) != 0
        || SERVER_LOCKS.load(Ordering::SeqCst) != 0
    {
        S_FALSE
    } else {
        S_OK
    }
}

struct ComLease;

impl ComLease {
    fn new() -> Self {
        LIVE_OBJECTS.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for ComLease {
    fn drop(&mut self) {
        LIVE_OBJECTS.fetch_sub(1, Ordering::SeqCst);
    }
}

#[implement(IClassFactory)]
struct Factory {
    _lease: ComLease,
    installed: bool,
}

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Option<&IUnknown>,
        interface: *const GUID,
        result: *mut *mut c_void,
    ) -> Result<()> {
        if result.is_null() || interface.is_null() {
            return Err(Error::from_hresult(E_POINTER));
        }
        unsafe { *result = ptr::null_mut() };
        if outer.is_some() {
            return Err(Error::from_hresult(CLASS_E_NOAGGREGATION));
        }
        mark_activation(match unsafe { *interface } {
            ITfTextInputProcessor::IID => "create-base",
            ITfTextInputProcessorEx::IID => "create-ex",
            IUnknown::IID => "create-unknown",
            _ => "create-other",
        });
        let processor: ITfTextInputProcessorEx = Processor {
            timer: Cell::new(0),
            _lease: ComLease::new(),
            installed: self.installed,
        }
        .into();
        let query = unsafe { processor.query(interface, result).ok() };
        if query.is_err() {
            mark_activation("create-failed");
        }
        query
    }

    fn LockServer(&self, lock: BOOL) -> Result<()> {
        if lock.as_bool() {
            SERVER_LOCKS.fetch_add(1, Ordering::SeqCst);
        } else {
            let _ = SERVER_LOCKS.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |count| {
                count.checked_sub(1)
            });
        }
        Ok(())
    }
}

#[implement(ITfTextInputProcessorEx)]
struct Processor {
    timer: Cell<usize>,
    _lease: ComLease,
    installed: bool,
}

impl ITfTextInputProcessor_Impl for Processor_Impl {
    fn Activate(&self, manager: Option<&ITfThreadMgr>, client_id: u32) -> Result<()> {
        self.activate_from(manager, client_id, "activate-base")
    }

    fn Deactivate(&self) -> Result<()> {
        stop_timer(self.timer.replace(0));
        Ok(())
    }
}

impl ITfTextInputProcessorEx_Impl for Processor_Impl {
    fn ActivateEx(&self, manager: Option<&ITfThreadMgr>, client_id: u32, flags: u32) -> Result<()> {
        if flags & (TF_TMAE_SECUREMODE | TF_TMAE_COMLESS) != 0 {
            return self.Deactivate();
        }
        self.activate_from(manager, client_id, "activate-ex")
    }
}

impl Processor_Impl {
    fn activate_from(
        &self,
        manager: Option<&ITfThreadMgr>,
        client_id: u32,
        stage: &str,
    ) -> Result<()> {
        mark_activation(stage);
        self.activate_desktop(manager, client_id)
            .inspect_err(|_| mark_activation("activate-failed"))
    }

    fn activate_desktop(&self, manager: Option<&ITfThreadMgr>, client_id: u32) -> Result<()> {
        if self.timer.get() != 0
            || if self.installed { !installed_process_allowed() } else { !supported_process() }
        {
            return Ok(());
        }
        let manager = manager.ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let folder = module_path()
            .and_then(|path| path.parent().map(PathBuf::from))
            .ok_or_else(|| Error::from_hresult(E_FAIL))?;
        if self.installed && !folder.join(INSTALLED_STATE).is_file() {
            return Ok(());
        }
        let source: ITfSource = manager.cast()?;
        let session = Rc::new(Session::new(self.installed));
        let focus_sink: ITfThreadMgrEventSink = FocusSink(session.focus_epoch.clone()).into();
        CALLBACKS_REGISTERED.store(true, Ordering::SeqCst);
        let cookie = unsafe { source.AdviseSink(&ITfThreadMgrEventSink::IID, &focus_sink)? };
        let timer = unsafe { SetTimer(HWND::default(), 0, 25, Some(timer_tick)) };
        if timer == 0 {
            let _ = unsafe { source.UnadviseSink(cookie) };
            return Err(Error::from_win32());
        }
        ENDPOINTS.with(|slots| {
            slots.borrow_mut().insert(
                timer,
                Rc::new(RefCell::new(Endpoint {
                    manager: manager.clone(),
                    timer,
                    cookie,
                    source,
                    client_id,
                    config: folder.join(if self.installed { INSTALLED_CONFIG } else { CONFIG_FILE }),
                    controller: folder.join(if self.installed { "Draftr.exe" } else { CONTROLLER_EXE }),
                    installed: self.installed,
                    next_connection: Instant::now(),
                    session,
                    connection: None,
                    key_hook: None,
                })),
            );
        });
        self.timer.set(timer);
        mark_activation("activate-ready");
        Ok(())
    }
}

impl Drop for Processor {
    fn drop(&mut self) {
        stop_timer(self.timer.replace(0));
    }
}

fn stop_timer(id: usize) {
    if id == 0 {
        return;
    }
    let _ = unsafe { KillTimer(HWND::default(), id) };
    let removed = ENDPOINTS.try_with(|slots| slots.borrow_mut().remove(&id));
    drop(removed);
}

unsafe extern "system" fn timer_tick(_: HWND, _: u32, id: usize, _: u32) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let endpoint = ENDPOINTS.with(|slots| slots.borrow().get(&id).cloned());
        if let Some(endpoint) = endpoint {
            if let Ok(mut endpoint) = endpoint.try_borrow_mut() {
                endpoint.poll();
            }
        }
    }));
}

struct KeyHook {
    keys: ITfKeystrokeMgr,
    client_id: u32,
    registered: Vec<(&'static GUID, TF_PRESERVEDKEY)>,
    shortcuts: Shortcuts,
}

impl KeyHook {
    fn register(
        manager: &ITfThreadMgr,
        client_id: u32,
        timer: usize,
        shortcuts: Shortcuts,
    ) -> Result<Self> {
        let keys: ITfKeystrokeMgr = manager.cast()?;
        let sink: ITfKeyEventSink = KeySink(timer).into();
        // SAFETY: TSF owns a reference to the sink until it is unadvised.
        unsafe { keys.AdviseKeyEventSink(client_id, &sink, true)? };
        let mut hook = Self { keys, client_id, registered: Vec::new(), shortcuts };
        for (guid, shortcut) in [(&PLAIN_KEY_ID, shortcuts.plain), (&CLEAN_KEY_ID, shortcuts.clean)] {
            let Some(shortcut) = shortcut else { continue };
            let key = TF_PRESERVEDKEY { uVKey: shortcut.key, uModifiers: shortcut.modifiers };
            // On failure Drop releases any key acquired earlier in this attempt.
            unsafe { hook.keys.PreserveKey(client_id, guid, &key, &[])? };
            hook.registered.push((guid, key));
        }
        mark_activation("key-hook-ready");
        Ok(hook)
    }
}

impl Drop for KeyHook {
    fn drop(&mut self) {
        // SAFETY: This hook owns this registration and uses it on the same TSF thread.
        unsafe {
            for (guid, key) in &self.registered {
                let _ = self.keys.UnpreserveKey(*guid, key);
            }
            let _ = self.keys.UnadviseKeyEventSink(self.client_id);
        }
    }
}

#[implement(ITfKeyEventSink)]
struct KeySink(usize);

impl ITfKeyEventSink_Impl for KeySink_Impl {
    fn OnSetFocus(&self, _: BOOL) -> Result<()> {
        Ok(())
    }

    fn OnTestKeyDown(&self, _: Option<&ITfContext>, _: WPARAM, _: LPARAM) -> Result<BOOL> {
        Ok(false.into())
    }

    fn OnTestKeyUp(&self, _: Option<&ITfContext>, _: WPARAM, _: LPARAM) -> Result<BOOL> {
        Ok(false.into())
    }

    fn OnKeyDown(&self, _: Option<&ITfContext>, _: WPARAM, _: LPARAM) -> Result<BOOL> {
        Ok(false.into())
    }

    fn OnKeyUp(&self, _: Option<&ITfContext>, _: WPARAM, _: LPARAM) -> Result<BOOL> {
        Ok(false.into())
    }

    fn OnPreservedKey(&self, context: Option<&ITfContext>, key: *const GUID) -> Result<BOOL> {
        // SAFETY: TSF supplies the preserved-key GUID for the lifetime of this call.
        let plain = match unsafe { key.as_ref() } {
            Some(key) if *key == PLAIN_KEY_ID => true,
            Some(key) if *key == CLEAN_KEY_ID => false,
            _ => return Ok(false.into()),
        };
        let Some(context) = context else {
            return Ok(false.into());
        };
        let handled = catch_unwind(AssertUnwindSafe(|| {
            let endpoint = ENDPOINTS.with(|slots| slots.borrow().get(&self.0).cloned());
            endpoint
                .and_then(|slot| slot.try_borrow_mut().ok()?.begin_at_key(context, plain))
                .unwrap_or(false)
        }))
        .unwrap_or(false);
        Ok(handled.into())
    }
}

struct Endpoint {
    manager: ITfThreadMgr,
    timer: usize,
    source: ITfSource,
    cookie: u32,
    client_id: u32,
    config: PathBuf,
    controller: PathBuf,
    installed: bool,
    next_connection: Instant,
    session: Rc<Session>,
    connection: Option<Connection>,
    key_hook: Option<KeyHook>,
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        self.connection = None;
        self.session.detach(self.client_id);
        let _ = unsafe { self.source.UnadviseSink(self.cookie) };
    }
}

impl Endpoint {
    fn begin_at_key(&mut self, context: &ITfContext, plain: bool) -> Option<bool> {
        let connection = self.connection.as_mut()?;
        if foreground() != Some(connection.window) || !connection.connected() {
            return Some(false);
        }
        if connection.installed
            && (connection.begun || matches!(connection.key_result, Some(APPLIED | PLAIN_APPLIED)))
        {
            // The normal Draftr hotkey still observes this press to finish
            // recording. Keep the caret from moving before cleanup arrives.
            return Some(true);
        }
        let (armed, epoch) = connection.key_armed.take()?;
        if epoch != self.session.focus_epoch.get()
            || !connection.installed && armed.elapsed() >= REQUEST_LIMIT
        {
            return Some(false);
        }
        mark_activation("key-received");
        let status =
            self.session
                .begin_at_key(&self.manager, self.client_id, context, connection.window);
        connection.key_result = Some(if connection.installed && plain && status == APPLIED {
            PLAIN_APPLIED
        } else {
            status
        });
        Some(true)
    }

    fn poll(&mut self) {
        let now = Instant::now();
        let window = match foreground() {
            Some(window) => window,
            None => {
                self.close();
                return;
            }
        };
        if self.connection.is_none() && now >= self.next_connection {
            self.next_connection = now + RETRY_INTERVAL;
            self.connection = self.connect(window);
        }
        let Some(connection) = self.connection.as_mut() else {
            return;
        };
        if connection.window != window
            || connection
                .poll(now, &self.session, &self.manager, self.client_id)
                .is_err()
        {
            self.close();
        }
    }

    fn close(&mut self) {
        if self.connection.take().is_some() {
            self.session.detach(self.client_id);
        }
        self.key_hook = None;
    }

    fn connect(&mut self, window: ForegroundTarget) -> Option<Connection> {
        if self.installed && !self.config.with_file_name(INSTALLED_STATE).is_file() {
            return None;
        }
        let mut config = String::new();
        File::open(&self.config)
            .ok()?
            .take(160)
            .read_to_string(&mut config)
            .ok()?;
        if config.len() == 160 {
            return None;
        }
        let (name, shortcuts) = discovery(&config)?;
        if !self.installed && shortcuts.plain.is_some() {
            return None;
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .security_qos_flags(0) // SECURITY_ANONYMOUS: the server cannot impersonate the editor.
            .open(name)
            .ok()?;
        let handle = HANDLE(file.as_raw_handle());
        if !server_is_controller(handle, &self.controller) {
            return None;
        }
        unsafe { SetNamedPipeHandleState(handle, Some(&PIPE_NOWAIT), None, None) }.ok()?;
        if (self.installed || supported_editor() == Some(EditorKind::Codex))
            && self.key_hook.as_ref().map(|hook| hook.shortcuts) != Some(shortcuts)
        {
            self.key_hook = None;
            self.key_hook = KeyHook::register(&self.manager, self.client_id, self.timer, shortcuts)
                .inspect_err(|_| mark_activation("key-hook-failed"))
                .ok();
            self.key_hook.as_ref()?;
        }
        Some(Connection {
            file,
            window,
            buffer: vec![0; MAX_FRAME + 1],
            received: 0,
            frame_started: None,
            pending: None,
            key_armed: None,
            key_result: None,
            begun: false,
            terminal: false,
            installed: self.installed,
        })
    }
}

struct Connection {
    file: File,
    window: ForegroundTarget,
    buffer: Vec<u8>,
    received: usize,
    frame_started: Option<Instant>,
    pending: Option<Pending>,
    key_armed: Option<(Instant, u64)>,
    key_result: Option<u8>,
    begun: bool,
    terminal: bool,
    installed: bool,
}

struct Pending {
    ticket: Ticket,
    started: Instant,
    kind: FrameKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FrameKind {
    Begin,
    Update,
    Finish,
}

impl Connection {
    fn connected(&self) -> bool {
        let handle = HANDLE(self.file.as_raw_handle());
        // SAFETY: The existing pipe handle remains owned by self.
        unsafe { PeekNamedPipe(handle, None, 0, None, None, None) }.is_ok()
    }

    fn poll(
        &mut self,
        now: Instant,
        session: &Rc<Session>,
        manager: &ITfThreadMgr,
        client_id: u32,
    ) -> std::result::Result<(), ()> {
        if let Some(status) = self.key_result.take() {
            return self.acknowledge(status, FrameKind::Begin, session, client_id);
        }
        if let Some((armed, epoch)) = self.key_armed {
            if !self.connected() || epoch != session.focus_epoch.get()
                || !self.installed && now.duration_since(armed) >= REQUEST_LIMIT
            {
                return Err(());
            }
            return Ok(());
        }
        if let Some(pending) = &self.pending {
            let expired = now.duration_since(pending.started) >= REQUEST_LIMIT;
            let Some(status) = pending.ticket.result().or(expired.then_some(ENDED)) else {
                return Ok(());
            };
            let kind = pending.kind;
            self.pending = None;
            self.acknowledge(status, kind, session, client_id)?;
            return Ok(());
        }
        if self.terminal {
            return Err(());
        }
        let handle = HANDLE(self.file.as_raw_handle());
        let mut available = 0u32;
        unsafe { PeekNamedPipe(handle, None, 0, None, Some(&mut available), None) }
            .map_err(|_| ())?;
        if available == 0 {
            return if self
                .frame_started
                .is_some_and(|started| now.duration_since(started) >= REQUEST_LIMIT)
            {
                Err(())
            } else {
                Ok(())
            };
        }
        self.frame_started.get_or_insert(now);
        let remaining = self.buffer.len() - self.received;
        let limit = remaining.min(available as usize);
        if limit == 0
            || now.duration_since(*self.frame_started.as_ref().ok_or(())?) >= REQUEST_LIMIT
        {
            return Err(());
        }
        let end = self.received + limit;
        let count = self
            .file
            .read(&mut self.buffer[self.received..end])
            .map_err(|_| ())?;
        if count == 0 {
            return Err(());
        }
        self.received += count;
        let Some(command) = decode(&self.buffer[..self.received])? else {
            return Ok(());
        };
        self.received = 0;
        self.frame_started = None;
        let kind = match command {
            Command::Begin | Command::BeginAtKey | Command::ArmShortcut => FrameKind::Begin,
            Command::Update(_) => FrameKind::Update,
            Command::Finish(_) | Command::Cancel => FrameKind::Finish,
        };
        if self.begun == (kind == FrameKind::Begin) {
            return self.acknowledge(REJECTED, kind, session, client_id);
        }
        if matches!(command, Command::BeginAtKey | Command::ArmShortcut) {
            if !self.installed && supported_editor() != Some(EditorKind::Codex)
                || self.installed != matches!(command, Command::ArmShortcut)
                || self.installed && !session.can_arm_shortcut(manager, client_id, self.window)
            {
                return self.acknowledge(REJECTED, kind, session, client_id);
            }
            self.key_armed = Some((now, session.focus_epoch.get()));
            mark_activation("key-armed");
            if self.installed {
                self.file.write_all(&[SHORTCUT_READY]).map_err(|_| ())?;
            }
            return Ok(());
        }
        if self.installed && matches!(command, Command::Begin) {
            return self.acknowledge(REJECTED, kind, session, client_id);
        }
        let Some(ticket) = session.request(manager, client_id, self.window, command) else {
            let status = if self.begun { ENDED } else { REJECTED };
            return self.acknowledge(status, kind, session, client_id);
        };
        self.pending = Some(Pending {
            ticket,
            started: now,
            kind,
        });
        Ok(())
    }

    fn acknowledge(
        &mut self,
        status: u8,
        kind: FrameKind,
        session: &Session,
        client_id: u32,
    ) -> std::result::Result<(), ()> {
        let applied = status == APPLIED || status == PLAIN_APPLIED && kind == FrameKind::Begin;
        self.begun |= applied && kind == FrameKind::Begin;
        if !applied || kind == FrameKind::Finish {
            self.terminal = true;
            session.detach(client_id);
        }
        self.file.write_all(&[status]).map_err(|_| ())
    }
}

fn mark_activation(stage: &str) {
    if MODULE.load(Ordering::Relaxed).is_null() || !supported_process() {
        return;
    }
    let Some(module) = module_path() else {
        return;
    };
    let Some(folder) = module.parent() else {
        return;
    };
    if !folder.join(ACTIVATION_PROBE).is_file() {
        return;
    }
    // Fixed stages and the process ID are the only diagnostics written.
    let _ = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(folder.join(format!(
            "live-input-activation-{}-{stage}.probe",
            std::process::id()
        )));
}

fn module_path() -> Option<PathBuf> {
    let mut path = vec![0u16; 32_768];
    let length =
        unsafe { GetModuleFileNameW(HMODULE(MODULE.load(Ordering::Relaxed)), &mut path) } as usize;
    if length == 0 || length >= path.len() {
        return None;
    }
    Some(PathBuf::from(String::from_utf16(&path[..length]).ok()?))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditorKind {
    Notepad,
    Codex,
}

fn supported_process() -> bool {
    supported_editor().is_some()
}

fn supported_editor() -> Option<EditorKind> {
    let process_path = std::env::current_exe().ok()?;
    let exe = process_path.file_name()?.to_str()?;
    if exe.eq_ignore_ascii_case("notepad.exe") {
        Some(EditorKind::Notepad)
    } else if exe.eq_ignore_ascii_case("chatgpt.exe") || exe.eq_ignore_ascii_case("codex.exe") {
        Some(EditorKind::Codex)
    } else {
        None
    }
}

fn installed_process_allowed() -> bool {
    let Ok(path) = std::env::current_exe() else { return false };
    let Some(exe) = path.file_name().and_then(|name| name.to_str()) else { return false };
    if [
        "draftr.exe", "explorer.exe", "searchhost.exe", "startmenuexperiencehost.exe",
        "shellexperiencehost.exe", "textinputhost.exe", "logonui.exe", "credentialuibroker.exe",
        "consent.exe", "lockapp.exe",
    ].iter().any(|blocked| exe.eq_ignore_ascii_case(blocked)) {
        return false;
    }
    // SAFETY: OpenProcessToken writes an owned handle for the current process;
    // GetTokenInformation receives a correctly sized TOKEN_ELEVATION buffer.
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut returned = 0;
        let result = GetTokenInformation(
            token,
            TokenElevation,
            Some((&mut elevation as *mut TOKEN_ELEVATION).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        );
        let _ = CloseHandle(token);
        result.is_ok() && elevation.TokenIsElevated == 0
    }
}

fn previously_verified_editor() -> bool {
    // The established Codex composer can omit INPUTSCOPE. Keep its validated
    // behavior only for the packaged Codex app, not for arbitrary EXE names.
    let Ok(path) = std::env::current_exe() else { return false };
    let Some(app) = path.parent() else { return false };
    let Some(package) = app.parent() else { return false };
    app.file_name().is_some_and(|part| part.eq_ignore_ascii_case("app"))
        && package.file_name().and_then(|part| part.to_str()).is_some_and(|part| {
            let part = part.to_ascii_lowercase();
            part.starts_with("openai.codex_") && part.ends_with("__2p2nqsd0c76g0")
        })
        && package.parent().and_then(|part| part.file_name())
            .is_some_and(|part| part.eq_ignore_ascii_case("WindowsApps"))
        && supported_editor() == Some(EditorKind::Codex)
}

fn window_class(window: HWND) -> Option<String> {
    let mut class = [0; 256];
    let count = unsafe { GetClassNameW(window, &mut class) };
    if count <= 0 {
        return None;
    }
    String::from_utf16(class.get(..count as usize)?).ok()
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ForegroundTarget {
    window: HWND,
    control: HWND,
}

fn foreground() -> Option<ForegroundTarget> {
    let window = unsafe { GetForegroundWindow() };
    if window.0.is_null() {
        return None;
    }
    let mut process = 0;
    let window_thread = unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    if process != std::process::id() {
        return None;
    }
    let class = window_class(window)?;
    if matches!(class.as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Progman" | "WorkerW" | "#32768") {
        return None;
    }
    let mut gui = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetGUIThreadInfo(window_thread, &mut gui) }.ok()?;
    if gui.hwndFocus.0.is_null()
        || (gui.flags & (GUI_INMENUMODE | GUI_SYSTEMMENUMODE | GUI_POPUPMENUMODE | GUI_INMOVESIZE)).0 != 0
        || unsafe { GetAncestor(gui.hwndFocus, GA_ROOT) } != window
    {
        return None;
    }
    let focus_thread = unsafe { GetWindowThreadProcessId(gui.hwndFocus, None) };
    if focus_thread != unsafe { GetCurrentThreadId() } {
        return None;
    }
    Some(ForegroundTarget {
        window,
        control: gui.hwndFocus,
    })
}

fn server_is_controller(pipe: HANDLE, controller: &std::path::Path) -> bool {
    let Some(expected) = controller.to_str() else {
        return false;
    };
    let mut pid = 0;
    if unsafe { GetNamedPipeServerProcessId(pipe, &mut pid) }.is_err() {
        return false;
    }
    let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
    else {
        return false;
    };
    let mut path = vec![0u16; 32_768];
    let mut length = path.len() as u32;
    let queried = unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_FORMAT(0),
            PWSTR(path.as_mut_ptr()),
            &mut length,
        )
    };
    let _ = unsafe { CloseHandle(process) };
    if queried.is_err() {
        return false;
    }
    let Ok(actual) = String::from_utf16(&path[..length as usize]) else {
        return false;
    };
    normalized_path(&actual).eq_ignore_ascii_case(normalized_path(expected))
}

fn normalized_path(path: &str) -> &str {
    path.strip_prefix(r"\\?\").unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restricted_extended_activation_stops_an_existing_timer() {
        for flags in [
            TF_TMAE_SECUREMODE,
            TF_TMAE_COMLESS | TF_TMAE_UIELEMENTENABLEDONLY,
        ] {
            let timer = unsafe { SetTimer(HWND::default(), 0, 1000, None) };
            assert_ne!(timer, 0);
            let processor = windows::core::ComObject::new(Processor {
                timer: Cell::new(timer),
                _lease: ComLease::new(),
                installed: false,
            });
            let extended = processor.as_interface::<ITfTextInputProcessorEx>();
            unsafe { extended.ActivateEx(None::<&ITfThreadMgr>, 0, flags) }.unwrap();
            assert_eq!(processor.timer.get(), 0);
        }
    }

    #[test]
    fn production_class_factory_exposes_both_text_service_interfaces() {
        unsafe {
            let mut raw = ptr::null_mut();
            DllGetClassObject(&CLASS_ID, &IClassFactory::IID, &mut raw)
                .ok()
                .expect("registered class exposes its COM factory");
            assert!(!raw.is_null());
            let factory = IClassFactory::from_raw(raw);
            let base: ITfTextInputProcessor = factory
                .CreateInstance(None::<&IUnknown>)
                .expect("the original TSF text service interface");
            let extended: ITfTextInputProcessorEx = factory
                .CreateInstance(None::<&IUnknown>)
                .expect("the extended TSF text service interface");

            let extended_from_base = base.cast::<ITfTextInputProcessorEx>().unwrap();
            assert_eq!(
                base.cast::<IUnknown>().unwrap(),
                extended_from_base.cast::<IUnknown>().unwrap()
            );
            let base_from_extended = extended.cast::<ITfTextInputProcessor>().unwrap();
            assert_eq!(
                extended.cast::<IUnknown>().unwrap(),
                base_from_extended.cast::<IUnknown>().unwrap()
            );
        }
    }
}
