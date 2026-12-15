//! Windows transport shared by live dictation and the isolated input trials.
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    ffi::{OsStr, OsString},
    fs::{self, OpenOptions},
    io::{self, Write},
    os::windows::{ffi::OsStrExt, io::{AsRawHandle, FromRawHandle, OwnedHandle}},
    path::{Component, Path, PathBuf, Prefix},
    ptr::{null, null_mut},
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE, HANDLE,
        INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    Security::{AddAccessAllowedAce, GetTokenInformation, InitializeAcl,
        InitializeSecurityDescriptor, SetSecurityDescriptorDacl, TokenElevation, TokenUser,
        ACL_REVISION, SECURITY_ATTRIBUTES, SECURITY_DESCRIPTOR, TOKEN_ELEVATION, TOKEN_QUERY,
        TOKEN_USER},
    Storage::FileSystem::{ReadFile, WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED,
        PIPE_ACCESS_DUPLEX, SYNCHRONIZE},
    System::{
        Pipes::{ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, PeekNamedPipe,
            PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT},
        Threading::{CreateEventW, GetCurrentProcess, OpenProcess, OpenProcessToken,
            QueryFullProcessImageNameW, WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION},
        IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
    },
    UI::WindowsAndMessaging::{GetAncestor, GetForegroundWindow, GetGUIThreadInfo,
        GetWindowThreadProcessId, GA_ROOT, GUITHREADINFO, GUI_INMENUMODE, GUI_POPUPMENUMODE,
        GUI_SYSTEMMENUMODE},
};

pub(crate) const PIPE_PREFIX: &str = r"\\.\pipe\Draftr.LiveInput.Trial.";
pub(crate) const MAX_TEXT_BYTES: usize = 32_768;
pub(crate) const PIPE_TIMEOUT: Duration = Duration::from_millis(1200);
const KEY_WAIT: Duration = Duration::from_millis(2300);

#[repr(u8)]
#[derive(Clone, Copy)]
pub(crate) enum Op {
    Begin = b'B',
    BeginAtKey = b'K',
    Arm = b'R',
    Update = b'U',
    Finalize = b'F',
    Cancel = b'C',
}

pub(crate) fn frame(op: Op, text: &str) -> Option<Vec<u8>> {
    if text.len() > MAX_TEXT_BYTES
        || matches!(op, Op::Begin | Op::BeginAtKey | Op::Arm | Op::Cancel) && !text.is_empty()
    {
        return None;
    }
    let mut bytes = Vec::with_capacity(5 + text.len());
    bytes.push(op as u8);
    bytes.extend_from_slice(&(text.len() as u32).to_le_bytes());
    bytes.extend_from_slice(text.as_bytes());
    Some(bytes)
}

pub(crate) fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

fn owned_handle(handle: HANDLE) -> io::Result<OwnedHandle> {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: The successful Win32 call transfers the handle to this owner.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

pub(crate) fn local_absolute(path: &Path) -> bool {
    matches!(
        path.components().next(),
        Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
    ) && path.is_absolute()
}

fn same_path(left: &Path, right: &Path) -> bool {
    left.to_string_lossy()
        .eq_ignore_ascii_case(&right.to_string_lossy())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum App {
    Codex,
    Notepad,
    Other,
}

impl App {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Notepad => "notepad",
            Self::Other => "editor",
        }
    }

    pub(crate) fn from_image(image: &Path, program_files: &Path, system: &Path) -> Option<Self> {
        if same_path(image, &system.join("notepad.exe")) {
            return Some(Self::Notepad);
        }

        let expected_root = program_files.join("WindowsApps");
        let mut parent = image.parent()?;
        let name = image.file_name()?.to_str()?;
        let app_subdir = parent.file_name()?.to_str()?;
        if app_subdir.eq_ignore_ascii_case("app") || app_subdir.eq_ignore_ascii_case("Notepad") {
            parent = parent.parent()?;
        }
        if !same_path(parent.parent()?, &expected_root) {
            return None;
        }
        let package = parent.file_name()?.to_str()?.to_ascii_lowercase();
        if package.starts_with("openai.codex_")
            && package.ends_with("__2p2nqsd0c76g0")
            && app_subdir.eq_ignore_ascii_case("app")
            && (name.eq_ignore_ascii_case("ChatGPT.exe") || name.eq_ignore_ascii_case("codex.exe"))
        {
            return Some(Self::Codex);
        }
        if package.starts_with("microsoft.windowsnotepad_")
            && package.ends_with("__8wekyb3d8bbwe")
            && name.eq_ignore_ascii_case("notepad.exe")
        {
            return Some(Self::Notepad);
        }
        None
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Focus {
    root: usize,
    focus: usize,
    pid: u32,
    thread: u32,
}

impl Focus {
    pub(crate) fn current() -> Option<Self> {
        // SAFETY: Window handles are observed, never dereferenced, and Win32 initializes gui.
        unsafe {
            let root = GetForegroundWindow();
            if root.is_null() {
                return None;
            }
            let mut pid = 0;
            let thread = GetWindowThreadProcessId(root, &mut pid);
            let mut gui: GUITHREADINFO = std::mem::zeroed();
            gui.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
            if thread == 0
                || GetGUIThreadInfo(thread, &mut gui) == 0
                || gui.hwndFocus.is_null()
                || gui.flags & (GUI_INMENUMODE | GUI_SYSTEMMENUMODE | GUI_POPUPMENUMODE) != 0
                || GetAncestor(gui.hwndFocus, GA_ROOT) != root
            {
                return None;
            }
            let mut focused_pid = 0;
            GetWindowThreadProcessId(gui.hwndFocus, &mut focused_pid);
            (pid != 0 && focused_pid == pid).then_some(Self {
                root: root as usize,
                focus: gui.hwndFocus as usize,
                pid,
                thread,
            })
        }
    }
}

pub(crate) struct Target {
    pub(crate) app: App,
    focus: Focus,
    process: OwnedHandle,
}

impl Target {
    pub(crate) fn matches_editor(&self, target: crate::winput::Target) -> bool {
        let focus = self.focus;
        (focus.root, focus.pid, focus.focus, focus.thread) == target.native_editor_identity()
    }

    pub(crate) fn admitted(focus: Focus, program_files: &Path, system: &Path) -> Option<Self> {
        Self::admit(focus, |process| {
            let mut buffer = vec![0_u16; 32768];
            let mut len = buffer.len() as u32;
            // SAFETY: The process handle and output storage are valid for this call.
            if unsafe { QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut len) }
                == 0
            {
                return None;
            }
            use std::os::windows::ffi::OsStringExt;
            let image = PathBuf::from(OsString::from_wide(&buffer[..len as usize]));
            App::from_image(&image, program_files, system)
        })
    }

    pub(crate) fn admitted_editor(focus: Focus) -> Option<Self> {
        if focus.pid == std::process::id() {
            return None;
        }
        // Windows must connect and arm the exact same foreground field before
        // the app will yield a key. An executable name alone is not eligibility.
        Self::admit(focus, |_| Some(App::Other))
    }

    fn admit(focus: Focus, classify: impl FnOnce(HANDLE) -> Option<App>) -> Option<Self> {
        // SAFETY: The PID comes from GetWindowThreadProcessId and the token output is writable.
        unsafe {
            let process = owned_handle(OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE,
                0,
                focus.pid,
            ))
            .ok()?;
            let token = process_token(process.as_raw_handle()).ok()?;
            let mut elevation: TOKEN_ELEVATION = std::mem::zeroed();
            let mut token_len = 0;
            if GetTokenInformation(
                token.as_raw_handle(),
                TokenElevation,
                (&mut elevation as *mut TOKEN_ELEVATION).cast(),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut token_len,
            ) == 0
                || elevation.TokenIsElevated != 0
            {
                return None;
            }
            let app = classify(process.as_raw_handle())?;
            let target = Self {
                app,
                focus,
                process,
            };
            target.still_focused().then_some(target)
        }
    }

    pub(crate) fn still_focused(&self) -> bool {
        // SAFETY: We own the process handle, retaining the original process object for this session.
        (unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) }) == WAIT_TIMEOUT
            && Focus::current() == Some(self.focus)
    }
}

fn process_token(process: HANDLE) -> io::Result<OwnedHandle> {
    let mut token = null_mut();
    // SAFETY: The caller supplies a live process or its pseudo handle. The output is initialized.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    owned_handle(token)
}

pub(crate) fn current_user_pipe(name: &[u16]) -> io::Result<OwnedHandle> {
    // SAFETY: The stack buffers provide aligned storage and remain live during CreateNamedPipeW.
    unsafe {
        let token = process_token(GetCurrentProcess())?;
        let mut user = [0_usize; 32];
        let mut user_len = 0;
        if GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            user.as_mut_ptr().cast(),
            std::mem::size_of_val(&user) as u32,
            &mut user_len,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let sid = (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let mut acl_buffer = [0_u32; 32];
        let acl = acl_buffer.as_mut_ptr().cast();
        let mut descriptor: SECURITY_DESCRIPTOR = std::mem::zeroed();
        let descriptor_ptr = (&mut descriptor as *mut SECURITY_DESCRIPTOR).cast();
        if InitializeAcl(acl, std::mem::size_of_val(&acl_buffer) as u32, ACL_REVISION) == 0
            || AddAccessAllowedAce(acl, ACL_REVISION, GENERIC_READ | GENERIC_WRITE, sid) == 0
            || InitializeSecurityDescriptor(descriptor_ptr, 1) == 0
            || SetSecurityDescriptorDacl(descriptor_ptr, 1, acl, 0) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let security = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor_ptr,
            bInheritHandle: 0,
        };
        owned_handle(CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            1,
            (5 + MAX_TEXT_BYTES) as u32,
            PIPE_TIMEOUT.as_millis() as u32,
            &security,
        ))
    }
}

pub(crate) struct Pipe(OwnedHandle);

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Reply {
    Applied,
    Rejected,
    Ended,
}

impl Pipe {
    pub(crate) fn listen(name: &[u16]) -> io::Result<Self> {
        let pipe = Self(current_user_pipe(name)?);
        pipe.io(|handle, overlapped| {
            // SAFETY: A valid overlapped named pipe and live OVERLAPPED are supplied.
            if unsafe { ConnectNamedPipe(handle, overlapped) } != 0 {
                return Ok(false);
            }
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(ERROR_PIPE_CONNECTED as i32) {
                return Ok(true);
            }
            Err(error)
        })?;
        Ok(pipe)
    }

    pub(crate) fn check_peer(&self, target: &Target) -> bool {
        let mut pid = 0;
        // SAFETY: The pipe is live and the process ID output is writable.
        (unsafe { GetNamedPipeClientProcessId(self.0.as_raw_handle(), &mut pid) }) != 0
            && pid == target.focus.pid
            && target.still_focused()
    }

    pub(crate) fn send(&self, target: &Target, op: Op, text: &str) -> Reply {
        let Some(bytes) = frame(op, text) else {
            return Reply::Rejected;
        };
        if !self.check_peer(target) {
            return Reply::Ended;
        }
        let timeout = if matches!(op, Op::BeginAtKey) {
            KEY_WAIT
        } else {
            PIPE_TIMEOUT
        };
        self.exchange_with_timeout(&bytes, timeout)
    }

    pub(crate) fn exchange_with_timeout(&self, bytes: &[u8], reply_timeout: Duration) -> Reply {
        if !self.write(bytes) {
            return Reply::Ended;
        }
        // A successful final edit counts even when the user leaves the field right after it.
        // Before another edit, check_peer must revalidate the current target.
        match self.read_byte(reply_timeout) {
            Some(0) => Reply::Applied,
            Some(1) => Reply::Rejected,
            _ => Reply::Ended,
        }
    }

    pub(crate) fn write(&self, bytes: &[u8]) -> bool {
        self.io(|handle, overlapped| {
            // SAFETY: The input buffer and OVERLAPPED survive until io returns.
            match unsafe {
                WriteFile(
                    handle,
                    bytes.as_ptr(),
                    bytes.len() as u32,
                    null_mut(),
                    overlapped,
                )
            } {
                0 => Err(io::Error::last_os_error()),
                _ => Ok(false),
            }
        }).ok() == Some(bytes.len() as u32)
    }

    pub(crate) fn read_byte(&self, timeout: Duration) -> Option<u8> {
        let mut status = 2;
        let read = self.io_with_timeout(timeout, |handle, overlapped| {
            // SAFETY: The output byte and OVERLAPPED survive until io returns.
            match unsafe { ReadFile(handle, &mut status, 1, null_mut(), overlapped) } {
                0 => Err(io::Error::last_os_error()),
                _ => Ok(false),
            }
        });
        (read.ok() == Some(1)).then_some(status)
    }

    pub(crate) fn reply_available(&self) -> Option<bool> {
        let mut available = 0;
        // SAFETY: The pipe is open and available is a writable DWORD.
        (unsafe { PeekNamedPipe(self.0.as_raw_handle(), null_mut(), 0, null_mut(), &mut available, null_mut()) } != 0)
            .then_some(available > 0)
    }

    fn io(
        &self,
        start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> io::Result<bool>,
    ) -> io::Result<u32> {
        self.io_with_timeout(PIPE_TIMEOUT, start)
    }

    fn io_with_timeout(
        &self,
        timeout: Duration,
        start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> io::Result<bool>,
    ) -> io::Result<u32> {
        // SAFETY: Pending I/O is completed or canceled and drained before any pointers expire.
        unsafe {
            let handle = self.0.as_raw_handle();
            let event = owned_handle(CreateEventW(null(), 1, 0, null()))?;
            let mut overlapped: OVERLAPPED = std::mem::zeroed();
            overlapped.hEvent = event.as_raw_handle();
            match start(handle, &mut overlapped) {
                Ok(true) => return Ok(0),
                Ok(false) => {}
                Err(error) if error.raw_os_error() == Some(ERROR_IO_PENDING as i32) => {
                    if WaitForSingleObject(overlapped.hEvent, timeout.as_millis() as u32)
                        != WAIT_OBJECT_0
                    {
                        CancelIoEx(handle, &overlapped);
                        let mut ignored = 0;
                        GetOverlappedResult(handle, &overlapped, &mut ignored, 1);
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "pipe request timed out",
                        ));
                    }
                }
                Err(error) => return Err(error),
            }
            let mut transferred = 0;
            if GetOverlappedResult(handle, &overlapped, &mut transferred, 0) == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(transferred)
        }
    }
}

pub(crate) struct Discovery {
    path: PathBuf,
    name: String,
    contents: String,
}

impl Discovery {
    pub(crate) fn create(path: PathBuf, shortcut: Option<(u32, u32)>) -> Result<Self, String> {
        let state = Self::new(path, shortcut)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&state.path)
            .map_err(|_| "Could not create the trial's pipe discovery file.".to_owned())?;
        file.write_all(state.contents.as_bytes())
            .map_err(|_| "Could not write the trial's pipe discovery file.".to_owned())?;
        Ok(state)
    }

    pub(crate) fn for_app(path: PathBuf, bindings: crate::live_editor::Bindings) -> Result<Self, String> {
        let mut state = Self::new(path, None)?;
        for (role, shortcut) in ["plain", "clean"].into_iter().zip(bindings) {
            if let Some((key, modifiers)) = shortcut {
                state.contents.push_str(&format!("{role}:{key}:{modifiers}\n"));
            }
        }
        crate::storage::atomic_write(&state.path, state.contents.as_bytes())
            .map_err(|_| "Could not publish the installed input connection.".to_owned())?;
        Ok(state)
    }

    fn new(path: PathBuf, shortcut: Option<(u32, u32)>) -> Result<Self, String> {
        let mut random = [0_u8; 16];
        SystemRandom::new()
            .fill(&mut random)
            .map_err(|_| "Could not create a private pipe name.".to_owned())?;
        let token: String = random.iter().map(|value| format!("{value:02x}")).collect();
        let name = format!("{PIPE_PREFIX}{token}");
        let mut contents = format!("{name}\n");
        if let Some((key, modifiers)) = shortcut {
            contents.push_str(&format!("{key}:{modifiers}\n"));
        }
        Ok(Self { path, name, contents })
    }

    pub(crate) fn pipe_name(&self) -> Vec<u16> {
        wide(OsStr::new(&self.name))
    }
}

impl Drop for Discovery {
    fn drop(&mut self) {
        if fs::read_to_string(&self.path).is_ok_and(|contents| contents == self.contents) {
            let _ = fs::remove_file(&self.path);
        }
    }
}
