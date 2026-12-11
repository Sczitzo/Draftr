#![cfg(windows)]
#![allow(non_snake_case)]

mod editor;
mod protocol;

use editor::{FocusSink, Session, Ticket, APPLIED, ENDED, REJECTED};
use protocol::{decode, pipe_name, Command, MAX_FRAME};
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
    HINSTANCE, HMODULE, HWND, S_FALSE, S_OK,
};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::Pipes::{
    GetNamedPipeServerProcessId, PeekNamedPipe, SetNamedPipeHandleState, PIPE_NOWAIT,
};
use windows::Win32::System::Threading::{
    GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::TextServices::*;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, KillTimer, SetTimer,
    GUITHREADINFO,
};

const CLASS_ID: GUID = GUID::from_u128(0x5ff2bff0_538c_49d0_b162_8c853f4378f8);
const CONTROLLER_EXE: &str = "Draftr Live Input Trial.exe";
const CONFIG_FILE: &str = "live-input-pipe.txt";
const RETRY_INTERVAL: Duration = Duration::from_millis(150);
const REQUEST_LIMIT: Duration = Duration::from_secs(2);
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
    if *class != CLASS_ID {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let factory: IClassFactory = Factory {
        _lease: ComLease::new(),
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
        let processor: ITfTextInputProcessor = Processor {
            timer: Cell::new(0),
            _lease: ComLease::new(),
        }
        .into();
        unsafe { processor.query(interface, result).ok() }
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

#[implement(ITfTextInputProcessor)]
struct Processor {
    timer: Cell<usize>,
    _lease: ComLease,
}

impl ITfTextInputProcessor_Impl for Processor_Impl {
    fn Activate(&self, manager: Option<&ITfThreadMgr>, client_id: u32) -> Result<()> {
        if self.timer.get() != 0 || !supported_process() {
            return Ok(());
        }
        let manager = manager.ok_or_else(|| Error::from_hresult(E_POINTER))?;
        let folder = module_path()
            .and_then(|path| path.parent().map(PathBuf::from))
            .ok_or_else(|| Error::from_hresult(E_FAIL))?;
        let source: ITfSource = manager.cast()?;
        let session = Rc::new(Session::default());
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
                    cookie,
                    source,
                    client_id,
                    config: folder.join(CONFIG_FILE),
                    controller: folder.join(CONTROLLER_EXE),
                    next_connection: Instant::now(),
                    session,
                    connection: None,
                })),
            );
        });
        self.timer.set(timer);
        Ok(())
    }

    fn Deactivate(&self) -> Result<()> {
        stop_timer(self.timer.replace(0));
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

struct Endpoint {
    manager: ITfThreadMgr,
    source: ITfSource,
    cookie: u32,
    client_id: u32,
    config: PathBuf,
    controller: PathBuf,
    next_connection: Instant,
    session: Rc<Session>,
    connection: Option<Connection>,
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        self.connection = None;
        self.session.detach(self.client_id);
        let _ = unsafe { self.source.UnadviseSink(self.cookie) };
    }
}

impl Endpoint {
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
    }

    fn connect(&self, window: ForegroundTarget) -> Option<Connection> {
        let mut config = String::new();
        File::open(&self.config)
            .ok()?
            .take(160)
            .read_to_string(&mut config)
            .ok()?;
        if config.len() == 160 {
            return None;
        }
        let name = pipe_name(&config)?;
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
        Some(Connection {
            file,
            window,
            buffer: vec![0; MAX_FRAME + 1],
            received: 0,
            frame_started: None,
            pending: None,
            begun: false,
            terminal: false,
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
    begun: bool,
    terminal: bool,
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
    fn poll(
        &mut self,
        now: Instant,
        session: &Rc<Session>,
        manager: &ITfThreadMgr,
        client_id: u32,
    ) -> std::result::Result<(), ()> {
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
            Command::Begin => FrameKind::Begin,
            Command::Update(_) => FrameKind::Update,
            Command::Finish(_) | Command::Cancel => FrameKind::Finish,
        };
        if self.begun == (kind == FrameKind::Begin) {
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
        self.begun |= status == APPLIED && kind == FrameKind::Begin;
        if status != APPLIED || kind == FrameKind::Finish {
            self.terminal = true;
            session.detach(client_id);
        }
        self.file.write_all(&[status]).map_err(|_| ())
    }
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

fn supported_process() -> bool {
    let Ok(path) = std::env::current_exe() else {
        return false;
    };
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            ["notepad.exe", "codex.exe", "chatgpt.exe"]
                .iter()
                .any(|exe| name.eq_ignore_ascii_case(exe))
        })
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
    let mut gui = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetGUIThreadInfo(window_thread, &mut gui) }.ok()?;
    if gui.hwndFocus.0.is_null() {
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
