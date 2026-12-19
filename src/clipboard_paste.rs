//! Safe Windows clipboard paste transaction with delayed-render receipt and automatic
//! restoration of the user's previous clipboard. Modeled on the desktop voice dictation workflow's
//! `paste_windows.py` and `multiline_delivery.py`.

use super::{Delivery, DeliveryError, PasteFlightTelemetry, Target};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{GetLastError, SetLastError, HGLOBAL, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, VK_CONTROL, VK_V,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetAncestor, GetForegroundWindow,
    GetGUIThreadInfo, GetMessageW, GetWindowThreadProcessId, PostMessageW, PostQuitMessage,
    RegisterClassW, TranslateMessage, GA_ROOT, GUITHREADINFO, HWND_MESSAGE, MSG, WM_CLOSE,
    WM_DESTROY, WNDCLASSW,
};

const CF_TEXT: u32 = 1;
const CF_BITMAP: u32 = 2;
const CF_OEMTEXT: u32 = 7;
const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
const CF_LOCALE: u32 = 16;
const CF_DIBV5: u32 = 17;

const WM_RENDERFORMAT: u32 = 0x0305;
const WM_RENDERALLFORMATS: u32 = 0x0306;
const WM_DESTROYCLIPBOARD: u32 = 0x0307;
const WM_TIMER: u32 = 0x0113;
const WM_APP_MANUAL_PASTE_GESTURE: u32 = 0x8001;
const TIMER_MANUAL_RESTORE: usize = 1;
const MANUAL_RESTORE_SETTLE_MS: u32 = 300;
const MANUAL_RESTORE_PRE_RENDERED_SETTLE_MS: u32 = 450;
const USER_PASTE_GESTURE_WINDOW_US: u64 = 2_000_000;
const MANUAL_RESTORE_RETRY_MS: u32 = 80;
const MANUAL_RESTORE_MAX_RETRIES: u8 = 25;
const GMEM_MOVEABLE: u32 = 0x0002;
const MAX_SNAPSHOT_BYTES: usize = 64 * 1024 * 1024;
const RECEIPT_TIMEOUT: Duration = Duration::from_millis(1000);
const PRE_RENDERED_PASTE_SETTLE: Duration = Duration::from_millis(450);
const NULL_READER_SETTLE: Duration = Duration::from_millis(25);
const MULTI_FORMAT_SETTLE: Duration = Duration::from_millis(45);

fn receipt_settle(top: &str, html: bool) -> Duration {
    // Chromium can fire paste before the renderer fetches the text. Keep
    // formats available through that second read. Never resend the shortcut.
    if top.starts_with("Chrome_WidgetWin_") {
        Duration::from_millis(120)
    } else if html {
        MULTI_FORMAT_SETTLE
    } else {
        Duration::ZERO
    }
}

const CP_ACP: u32 = 0;
const CP_OEMCP: u32 = 1;

#[link(name = "user32")]
extern "system" {
    fn OpenClipboard(hwnd_new_owner: HWND) -> i32;
    fn CloseClipboard() -> i32;
    fn EmptyClipboard() -> i32;
    fn EnumClipboardFormats(format: u32) -> u32;
    fn GetClipboardData(format: u32) -> HGLOBAL;
    fn SetClipboardData(format: u32, mem: HGLOBAL) -> HGLOBAL;
    fn GetClipboardSequenceNumber() -> u32;
    fn GetClipboardOwner() -> HWND;
    fn GetOpenClipboardWindow() -> HWND;
    fn RegisterClipboardFormatW(name: *const u16) -> u32;
    fn GetClipboardFormatNameW(format: u32, name: *mut u16, max_count: i32) -> i32;
    fn SetTimer(hwnd: HWND, id_event: usize, elapse: u32, timer_func: *const c_void) -> usize;
    fn KillTimer(hwnd: HWND, id_event: usize) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GlobalAlloc(flags: u32, bytes: usize) -> HGLOBAL;
    fn GlobalLock(mem: HGLOBAL) -> *mut c_void;
    fn GlobalUnlock(mem: HGLOBAL) -> i32;
    fn GlobalSize(mem: HGLOBAL) -> usize;
    fn GlobalFree(mem: HGLOBAL) -> HGLOBAL;
    fn GetThreadLocale() -> u32;
    fn WideCharToMultiByte(
        code_page: u32,
        flags: u32,
        wide_str: *const u16,
        wide_len: i32,
        multi_byte_str: *mut u8,
        cb_multi_byte: i32,
        default_char: *const u8,
        used_default_char: *mut i32,
    ) -> i32;
}

type Snapshot = Vec<(u32, Vec<u8>)>;

/// Opaque snapshot of the user's clipboard taken right before Command Mode's `Ctrl+C` capture.
pub(crate) struct CommandClipboardSnapshot {
    saved: Snapshot,
}

#[derive(Clone)]
struct ActiveDelivery {
    utf16: Vec<u8>,
    ansi: Vec<u8>,
    oem: Vec<u8>,
    html: Option<(u32, Vec<u8>)>,
    target_window: isize,
    target_pid: u32,
    focus_pid: u32,
    sent_paste: bool,
    pre_paste_rendered: bool,
    manual_restore: bool,
    staged_at_us: u64,
    target_read: bool,
    null_reader_read_at: Option<Instant>,
    render_error: bool,
    sequence: u32,
}

impl ActiveDelivery {
    fn format_bytes(&self, format: u32) -> Option<&[u8]> {
        if let Some((html_fmt, ref bytes)) = self.html {
            if format == html_fmt {
                return Some(bytes);
            }
        }
        match format {
            CF_UNICODETEXT => Some(&self.utf16),
            CF_TEXT => Some(&self.ansi),
            CF_OEMTEXT => Some(&self.oem),
            _ => None,
        }
    }
}

struct PendingRecovery {
    saved: Snapshot,
    delivery_seq: u32,
    require_owner: bool,
}

struct ManualRestore {
    saved: Snapshot,
    sequence: u32,
    rendered: bool,
    retries: u8,
}

struct OwnerState {
    hwnd: isize,
    thread: Option<std::thread::JoinHandle<()>>,
}

static TRANSACTION_LOCK: Mutex<()> = Mutex::new(());
static MANUAL_RESTORE: Mutex<Option<ManualRestore>> = Mutex::new(None);
static LAST_SELF_RESTORE_SEQ: Mutex<Option<u32>> = Mutex::new(None);
static ACTIVE: Mutex<Option<ActiveDelivery>> = Mutex::new(None);
static PENDING: Mutex<Option<PendingRecovery>> = Mutex::new(None);
static OWNER: Mutex<Option<OwnerState>> = Mutex::new(None);
static PRIVACY_FORMATS: OnceLock<Option<[u32; 3]>> = OnceLock::new();
static CF_HTML_FORMAT: OnceLock<Option<u32>> = OnceLock::new();
static OBSERVER_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static LAST_PASTE_TELEMETRY: Mutex<Option<PasteFlightTelemetry>> = Mutex::new(None);

pub(super) fn record_paste_telemetry(t: PasteFlightTelemetry) {
    *LAST_PASTE_TELEMETRY.lock().unwrap_or_else(|e| e.into_inner()) = Some(t);
}

pub(super) fn take_last_paste_telemetry() -> Option<PasteFlightTelemetry> {
    LAST_PASTE_TELEMETRY.lock().unwrap_or_else(|e| e.into_inner()).take()
}

fn cf_html_format() -> Option<u32> {
    *CF_HTML_FORMAT.get_or_init(|| {
        let w = wide("HTML Format");
        let id = unsafe { RegisterClipboardFormatW(w.as_ptr()) };
        (id != 0).then_some(id)
    })
}

/// Builds a spec-compliant Windows `CF_HTML` (`HTML Format`) payload with exact 10-digit
/// UTF-8 byte offsets for `StartHTML`, `EndHTML`, `StartFragment`, and `EndFragment`.
pub fn format_cf_html(fragment: &str) -> String {
    const HEADER_TEMPLATE: &str = "Version:0.9\r\n\
StartHTML:0000000000\r\n\
EndHTML:0000000000\r\n\
StartFragment:0000000000\r\n\
EndFragment:0000000000\r\n";
    const HTML_PREFIX: &str = "<html><body>\r\n<!--StartFragment-->";
    const HTML_SUFFIX: &str = "<!--EndFragment-->\r\n</body></html>";

    let clean = if fragment.contains('\0') {
        std::borrow::Cow::Owned(fragment.replace('\0', ""))
    } else {
        std::borrow::Cow::Borrowed(fragment)
    };
    let start_html = HEADER_TEMPLATE.len();
    let start_fragment = start_html + HTML_PREFIX.len();
    let end_fragment = start_fragment + clean.len();
    let end_html = end_fragment + HTML_SUFFIX.len();

    let mut out = String::with_capacity(end_html);
    out.push_str(&format!(
        "Version:0.9\r\n\
StartHTML:{start_html:010}\r\n\
EndHTML:{end_html:010}\r\n\
StartFragment:{start_fragment:010}\r\n\
EndFragment:{end_fragment:010}\r\n"
    ));
    out.push_str(HTML_PREFIX);
    out.push_str(&clean);
    out.push_str(HTML_SUFFIX);
    out
}

static MONOTONIC_EPOCH: OnceLock<Instant> = OnceLock::new();
static LAST_USER_PASTE_US: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static OWNER_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static MANUAL_PRE_RENDERED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn monotonic_now_us() -> u64 {
    let epoch = MONOTONIC_EPOCH.get_or_init(Instant::now);
    (epoch.elapsed().as_micros() as u64).saturating_add(1)
}

pub(super) fn record_user_paste_gesture() {
    LAST_USER_PASTE_US.store(monotonic_now_us(), std::sync::atomic::Ordering::Release);
    if MANUAL_PRE_RENDERED.load(std::sync::atomic::Ordering::Acquire) {
        let hwnd = OWNER_HWND.load(std::sync::atomic::Ordering::Acquire);
        if hwnd != 0 {
            unsafe { PostMessageW(hwnd as HWND, WM_APP_MANUAL_PASTE_GESTURE, 0, 0) };
        }
    }
}

fn arm_pre_rendered_manual_restore_if_ready(now_us: u64, last_paste_us: u64) -> bool {
    if !MANUAL_PRE_RENDERED.load(std::sync::atomic::Ordering::Acquire) {
        return false;
    }
    let staged_matches = {
        let guard = ACTIVE.lock().unwrap();
        guard
            .as_ref()
            .is_some_and(|d| d.manual_restore && is_recent_user_paste(last_paste_us, d.staged_at_us, now_us))
    };
    if !staged_matches {
        return false;
    }
    let mut mr_guard = MANUAL_RESTORE.lock().unwrap();
    let Some(mr) = mr_guard.as_mut() else {
        MANUAL_PRE_RENDERED.store(false, std::sync::atomic::Ordering::Release);
        return false;
    };
    if mr.rendered {
        MANUAL_PRE_RENDERED.store(false, std::sync::atomic::Ordering::Release);
        return false;
    }
    mr.rendered = true;
    mr.retries = 0;
    MANUAL_PRE_RENDERED.store(false, std::sync::atomic::Ordering::Release);
    true
}

fn is_recent_user_paste(last_paste_us: u64, staged_at_us: u64, now_us: u64) -> bool {
    last_paste_us != 0
        && last_paste_us > staged_at_us
        && now_us >= last_paste_us
        && now_us - last_paste_us <= USER_PASTE_GESTURE_WINDOW_US
}

fn should_trigger_manual_restore(
    manual_restore: bool,
    reader_pid: u32,
    own_pid: u32,
    reader_matches_foreground: bool,
    recent_user_paste: bool,
) -> bool {
    manual_restore
        && recent_user_paste
        && (reader_pid == 0 || (reader_pid != own_pid && reader_matches_foreground))
}

fn can_inject_paste_clipboard(
    still_owner: bool,
    current_seq: u32,
    active_seq: u32,
    pre_paste_rendered: bool,
) -> bool {
    still_owner && (current_seq == active_seq || pre_paste_rendered)
}

fn clear_manual_active() {
    MANUAL_PRE_RENDERED.store(false, std::sync::atomic::Ordering::Release);
    let mut guard = ACTIVE.lock().unwrap();
    if guard.as_ref().is_some_and(|d| d.manual_restore) {
        *guard = None;
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn privacy_formats() -> Option<[u32; 3]> {
    *PRIVACY_FORMATS.get_or_init(|| {
        let names = [
            "CanIncludeInClipboardHistory",
            "CanUploadToCloudClipboard",
            "ExcludeClipboardContentFromMonitorProcessing",
        ];
        let mut out = [0u32; 3];
        for (slot, name) in out.iter_mut().zip(names) {
            let w = wide(name);
            let id = unsafe { RegisterClipboardFormatW(w.as_ptr()) };
            if id == 0 {
                return None;
            }
            *slot = id;
        }
        Some(out)
    })
}

fn encode_multibyte(code_page: u32, wide_with_nul: &[u16]) -> Vec<u8> {
    let needed = unsafe {
        WideCharToMultiByte(
            code_page,
            0,
            wide_with_nul.as_ptr(),
            wide_with_nul.len() as i32,
            null_mut(),
            0,
            null(),
            null_mut(),
        )
    };
    if needed <= 0 {
        return vec![0];
    }
    let mut out = vec![0u8; needed as usize];
    let written = unsafe {
        WideCharToMultiByte(
            code_page,
            0,
            wide_with_nul.as_ptr(),
            wide_with_nul.len() as i32,
            out.as_mut_ptr(),
            needed,
            null(),
            null_mut(),
        )
    };
    if written <= 0 {
        return vec![0];
    }
    out.truncate(written as usize);
    if out.last() != Some(&0) {
        out.push(0);
    }
    out
}

fn should_attribute_reader(
    sent_paste: bool,
    reader_is_null: bool,
    reader_pid: u32,
    reader_root: isize,
    target_pid: u32,
    focus_pid: u32,
    target_window: isize,
) -> bool {
    if !sent_paste {
        return false;
    }
    // Apps using `arboard` / `clipboard-win` (such as egui / Craft Anything) call
    // `OpenClipboard(NULL)`, leaving `GetOpenClipboardWindow() == NULL`.
    // Electron / Chromium matches `target_pid`; WebView2 (`msedgewebview2.exe`) and UWP
    // (`ApplicationFrameHost.exe` child) match `focus_pid` or `target_window` ancestor.
    reader_is_null
        || (reader_pid != 0 && (reader_pid == target_pid || reader_pid == focus_pid))
        || (reader_root != 0 && reader_root == target_window)
}

fn should_skip_registered_format(format_name: &str) -> bool {
    // Skip only OLE-internal formats that cannot be round-tripped via HGLOBAL.
    // Never skip Windows privacy markers (CanIncludeInClipboardHistory, etc.) so password
    // manager secrets remain excluded from Clipboard History / Cloud Clipboard when restored.
    matches!(
        format_name,
        "DataObject"
            | "Ole Private Data"
            | "Object Descriptor"
            | "Link Source"
            | "Link Source Descriptor"
            | "OwnerLink"
            | "Embed Source"
            | "Embedded Object"
    )
}

fn alloc_global(bytes: &[u8]) -> Option<HGLOBAL> {
    if bytes.is_empty() {
        return None;
    }
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if mem.is_null() {
            return None;
        }
        let ptr = GlobalLock(mem);
        if ptr.is_null() {
            GlobalFree(mem);
            return None;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast::<u8>(), bytes.len());
        GlobalUnlock(mem);
        Some(mem)
    }
}

unsafe extern "system" fn owner_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_RENDERFORMAT => {
            let format = wparam as u32;
            let data = {
                let guard = ACTIVE.lock().unwrap();
                guard.as_ref().and_then(|d| {
                    d.format_bytes(format).map(|b| {
                        (
                            b.to_vec(),
                            d.sent_paste,
                            d.manual_restore,
                            d.target_pid,
                            d.focus_pid,
                            d.target_window,
                        )
                    })
                })
            };
            if let Some((bytes, sent_paste, manual_restore, target_pid, focus_pid, target_window)) = data {
                let reader = unsafe { GetOpenClipboardWindow() };
                let mut reader_pid = 0u32;
                let reader_root = if !reader.is_null() {
                    unsafe {
                        GetWindowThreadProcessId(reader, &mut reader_pid);
                        GetAncestor(reader, GA_ROOT) as isize
                    }
                } else {
                    0
                };
                let reader_matches_foreground = if reader_pid != 0 {
                    let fg = unsafe { GetForegroundWindow() };
                    if fg.is_null() {
                        false
                    } else if reader_root == fg as isize {
                        true
                    } else {
                        let mut fg_pid = 0u32;
                        let fg_thread = unsafe { GetWindowThreadProcessId(fg, &mut fg_pid) };
                        if fg_pid != 0 && reader_pid == fg_pid {
                            true
                        } else if fg_thread != 0 {
                            let mut info: GUITHREADINFO = unsafe { std::mem::zeroed() };
                            info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
                            let mut focus_pid = 0u32;
                            if unsafe { GetGUIThreadInfo(fg_thread, &mut info) } != 0
                                && !info.hwndFocus.is_null()
                            {
                                unsafe { GetWindowThreadProcessId(info.hwndFocus, &mut focus_pid) };
                            }
                            if focus_pid == 0 {
                                let mut fg_info: GUITHREADINFO = unsafe { std::mem::zeroed() };
                                fg_info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
                                if unsafe { GetGUIThreadInfo(0, &mut fg_info) } != 0
                                    && !fg_info.hwndFocus.is_null()
                                {
                                    unsafe {
                                        GetWindowThreadProcessId(fg_info.hwndFocus, &mut focus_pid)
                                    };
                                }
                            }
                            focus_pid != 0 && reader_pid == focus_pid
                        } else {
                            false
                        }
                    }
                } else {
                    false
                };
                let ok = if let Some(mem) = alloc_global(&bytes) {
                    let set = unsafe { SetClipboardData(format, mem) };
                    if set.is_null() {
                        unsafe { GlobalFree(mem) };
                        false
                    } else {
                        true
                    }
                } else {
                    false
                };
                let seq = unsafe { GetClipboardSequenceNumber() };
                let attributed = should_attribute_reader(
                    sent_paste,
                    reader.is_null(),
                    reader_pid,
                    reader_root,
                    target_pid,
                    focus_pid,
                    target_window,
                );
                let mut trigger_manual = false;
                let mut rendered_ok = false;
                {
                    let mut guard = ACTIVE.lock().unwrap();
                    if let Some(delivery) = guard.as_mut() {
                        if ok {
                            rendered_ok = true;
                            delivery.sequence = seq;
                            if !sent_paste && !manual_restore {
                                delivery.pre_paste_rendered = true;
                            }
                            if attributed {
                                delivery.target_read = true;
                                if reader.is_null() && delivery.null_reader_read_at.is_none() {
                                    delivery.null_reader_read_at = Some(Instant::now());
                                }
                            }
                            let recent_user_paste = is_recent_user_paste(
                                LAST_USER_PASTE_US.load(std::sync::atomic::Ordering::Acquire),
                                delivery.staged_at_us,
                                monotonic_now_us(),
                            );
                            if should_trigger_manual_restore(
                                delivery.manual_restore,
                                reader_pid,
                                std::process::id(),
                                reader_matches_foreground,
                                recent_user_paste,
                            ) {
                                trigger_manual = true;
                            }
                        } else {
                            delivery.render_error = true;
                        }
                    }
                }
                if rendered_ok && manual_restore {
                    if let Some(mr) = MANUAL_RESTORE.lock().unwrap().as_mut() {
                        mr.sequence = seq;
                        if trigger_manual {
                            mr.rendered = true;
                            mr.retries = 0;
                        }
                    }
                    if trigger_manual {
                        MANUAL_PRE_RENDERED.store(false, std::sync::atomic::Ordering::Release);
                        unsafe {
                            SetTimer(hwnd, TIMER_MANUAL_RESTORE, MANUAL_RESTORE_SETTLE_MS, null());
                        }
                    } else {
                        MANUAL_PRE_RENDERED.store(true, std::sync::atomic::Ordering::Release);
                    }
                }
            }
            0
        }
        WM_APP_MANUAL_PASTE_GESTURE => {
            if arm_pre_rendered_manual_restore_if_ready(
                monotonic_now_us(),
                LAST_USER_PASTE_US.load(std::sync::atomic::Ordering::Acquire),
            ) {
                unsafe {
                    SetTimer(
                        hwnd,
                        TIMER_MANUAL_RESTORE,
                        MANUAL_RESTORE_PRE_RENDERED_SETTLE_MS,
                        null(),
                    );
                }
            }
            0
        }
        WM_TIMER if wparam == TIMER_MANUAL_RESTORE => {
            unsafe { KillTimer(hwnd, TIMER_MANUAL_RESTORE) };
            let Ok(_tx_guard) = TRANSACTION_LOCK.try_lock() else {
                unsafe { SetTimer(hwnd, TIMER_MANUAL_RESTORE, MANUAL_RESTORE_RETRY_MS, null()) };
                return 0;
            };
            struct TimerClip(bool);
            impl Drop for TimerClip {
                fn drop(&mut self) {
                    if self.0 {
                        unsafe { CloseClipboard() };
                    }
                }
            }
            let action = finish_manual_restore_timer_with(
                |seq| unsafe {
                    GetClipboardOwner() == hwnd && GetClipboardSequenceNumber() == seq
                },
                || !unsafe { GetOpenClipboardWindow() }.is_null(),
                || (unsafe { OpenClipboard(hwnd) } != 0).then_some(TimerClip(true)),
                write_snapshot_open_clipboard,
                || unsafe { GetClipboardSequenceNumber() },
            );
            if action == 1 {
                clear_manual_active();
            } else if action == 2 {
                unsafe { SetTimer(hwnd, TIMER_MANUAL_RESTORE, MANUAL_RESTORE_RETRY_MS, null()) };
            }
            0
        }
        WM_DESTROYCLIPBOARD => {
            if unsafe { GetClipboardOwner() } != hwnd {
                unsafe { KillTimer(hwnd, TIMER_MANUAL_RESTORE) };
                MANUAL_PRE_RENDERED.store(false, std::sync::atomic::Ordering::Release);
                *MANUAL_RESTORE.lock().unwrap() = None;
                clear_manual_active();
            }
            0
        }
        WM_RENDERALLFORMATS => {
            if let Some(mr) = MANUAL_RESTORE.lock().unwrap().take() {
                unsafe { KillTimer(hwnd, TIMER_MANUAL_RESTORE) };
                MANUAL_PRE_RENDERED.store(false, std::sync::atomic::Ordering::Release);
                clear_manual_active();
                if unsafe { OpenClipboard(hwnd) } != 0 {
                    if unsafe { GetClipboardOwner() } == hwnd
                        && unsafe { GetClipboardSequenceNumber() } == mr.sequence
                    {
                        let _ = write_snapshot_open_clipboard(&mr.saved);
                    }
                    unsafe { CloseClipboard() };
                }
                return 0;
            }
            let payload = {
                let guard = ACTIVE.lock().unwrap();
                guard
                    .as_ref()
                    .map(|d| (d.utf16.clone(), d.ansi.clone(), d.oem.clone(), d.html.clone()))
            };
            if let Some((utf16, ansi, oem, html)) = payload {
                if unsafe { OpenClipboard(hwnd) } != 0 {
                    if unsafe { GetClipboardOwner() } == hwnd {
                        for (fmt, bytes) in [(CF_UNICODETEXT, &utf16), (CF_TEXT, &ansi), (CF_OEMTEXT, &oem)] {
                            if let Some(mem) = alloc_global(bytes) {
                                if unsafe { SetClipboardData(fmt, mem) }.is_null() {
                                    unsafe { GlobalFree(mem) };
                                }
                            }
                        }
                        if let Some((html_fmt, ref bytes)) = html {
                            if let Some(mem) = alloc_global(bytes) {
                                if unsafe { SetClipboardData(html_fmt, mem) }.is_null() {
                                    unsafe { GlobalFree(mem) };
                                }
                            }
                        }
                    }
                    unsafe { CloseClipboard() };
                }
            }
            0
        }
        WM_DESTROY => {
            OWNER_HWND.store(0, std::sync::atomic::Ordering::Release);
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn ensure_owner() -> Option<HWND> {
    let mut guard = OWNER.lock().unwrap();
    if let Some(state) = guard.as_ref() {
        if state.hwnd != 0 {
            return Some(state.hwnd as HWND);
        }
    }
    let (tx, rx) = std::sync::mpsc::sync_channel::<isize>(1);
    let thread = std::thread::Builder::new()
        .name("clipboard-owner".into())
        .spawn(move || unsafe {
            let class_name = wide("DraftrClipboardOwner");
            let instance = GetModuleHandleW(null());
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(owner_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: instance,
                hIcon: null_mut(),
                hCursor: null_mut(),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: class_name.as_ptr(),
            };
            let _ = RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                wide("").as_ptr(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                instance,
                null(),
            );
            let _ = tx.send(hwnd as isize);
            if hwnd.is_null() {
                return;
            }
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        })
        .ok()?;
    let hwnd = rx.recv_timeout(Duration::from_secs(2)).ok().filter(|&h| h != 0)?;
    OWNER_HWND.store(hwnd, std::sync::atomic::Ordering::Release);
    *guard = Some(OwnerState { hwnd, thread: Some(thread) });
    Some(hwnd as HWND)
}

// Retry only acquisition, before touching clipboard data or sending any keys.
// Fast readers typically release quickly. Bound longer contention to 246 ms
// of scheduled sleeps and stop on a changed destination or held modifier.
fn acquire_for_paste<T>(
    mut open: impl FnMut() -> Option<T>,
    mut ready: impl FnMut() -> Result<(), DeliveryError>,
    mut wait: impl FnMut(u64),
) -> Result<Option<T>, DeliveryError> {
    if let Some(clip) = open() {
        return Ok(Some(clip));
    }
    for delay in [2, 4, 8, 12, 16, 24, 30, 30, 30, 30, 30, 30] {
        wait(delay);
        ready()?;
        if let Some(clip) = open() {
            return Ok(Some(clip));
        }
    }
    Ok(None)
}

struct OpenClip;

impl OpenClip {
    fn acquire(owner: HWND) -> Option<Self> {
        for _ in 0..8 {
            if unsafe { OpenClipboard(owner) } != 0 {
                return Some(Self);
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        None
    }
}

impl Drop for OpenClip {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SnapshotError {
    Protected,
    Unsupported(&'static str),
}

fn is_safe_standard_format(fmt: u32) -> bool {
    matches!(fmt, CF_TEXT | CF_OEMTEXT | CF_DIB | CF_UNICODETEXT | CF_HDROP | CF_LOCALE | CF_DIBV5)
}

fn is_privacy_format_name(format_name: &str) -> bool {
    format_name.eq_ignore_ascii_case("ExcludeClipboardContentFromMonitorProcessing")
        || format_name.eq_ignore_ascii_case("Clipboard Viewer Ignore")
        || format_name.eq_ignore_ascii_case("CanIncludeInClipboardHistory")
        || format_name.eq_ignore_ascii_case("CanUploadToCloudClipboard")
}

fn classify_privacy_format(format_name: &str, data: Option<&[u8]>) -> bool {
    if format_name.eq_ignore_ascii_case("ExcludeClipboardContentFromMonitorProcessing")
        || format_name.eq_ignore_ascii_case("Clipboard Viewer Ignore")
    {
        // Presence alone signals privacy exclusion (even when handle is NULL or 0-byte).
        return true;
    }
    if format_name.eq_ignore_ascii_case("CanIncludeInClipboardHistory")
        || format_name.eq_ignore_ascii_case("CanUploadToCloudClipboard")
    {
        // Per Windows Clipboard spec, DWORD == 0 disables history/cloud; DWORD == 1 explicitly allows.
        // Missing/unreadable/0-byte data fails closed.
        return match data {
            Some(bytes) if bytes.len() >= 4 => {
                u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) != 1
            }
            _ => true,
        };
    }
    false
}

fn is_foreign_private_clipboard_open(owner: HWND) -> bool {
    if !owner.is_null() && unsafe { GetClipboardOwner() } == owner {
        return false;
    }
    let mut fmt = 0u32;
    loop {
        unsafe { SetLastError(0) };
        fmt = unsafe { EnumClipboardFormats(fmt) };
        if fmt == 0 {
            if unsafe { GetLastError() } != 0 {
                return true;
            }
            break;
        }
        if fmt < 0xC000 {
            continue;
        }
        let mut name = [0u16; 256];
        let len = unsafe { GetClipboardFormatNameW(fmt, name.as_mut_ptr(), name.len() as i32) };
        if len <= 0 {
            continue;
        }
        let format_name = String::from_utf16_lossy(&name[..len as usize]);
        if !is_privacy_format_name(&format_name) {
            continue;
        }
        let handle = unsafe { GetClipboardData(fmt) };
        let private = if handle.is_null() {
            classify_privacy_format(&format_name, None)
        } else {
            let size = unsafe { GlobalSize(handle) };
            if size == 0 || size > MAX_SNAPSHOT_BYTES {
                classify_privacy_format(&format_name, None)
            } else {
                let ptr = unsafe { GlobalLock(handle) };
                if ptr.is_null() {
                    classify_privacy_format(&format_name, None)
                } else {
                    let bytes =
                        unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), size.min(16)) };
                    let res = classify_privacy_format(&format_name, Some(bytes));
                    unsafe { GlobalUnlock(handle) };
                    res
                }
            }
        };
        if private {
            return true;
        }
    }
    false
}

fn extract_utf16_text_from_snapshot(snap: &[(u32, Vec<u8>)]) -> Option<String> {
    let (_, bytes) = snap.iter().find(|(fmt, _)| *fmt == CF_UNICODETEXT)?;
    if bytes.len() < 2 {
        return None;
    }
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for &pair in bytes.as_chunks::<2>().0 {
        let u = u16::from_le_bytes(pair);
        if u == 0 {
            break;
        }
        units.push(u);
    }
    let mut text = String::new();
    for res in std::char::decode_utf16(units) {
        let c = res.unwrap_or('\u{FFFD}');
        if (c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
            || matches!(c, '\u{2028}' | '\u{2029}')
        {
            continue;
        }
        if text.len() + c.len_utf8() > 16 * 1024 {
            break;
        }
        text.push(c);
    }
    Some(text)
}

fn snapshot_open_clipboard(owner: HWND) -> Result<Snapshot, SnapshotError> {
    if is_foreign_private_clipboard_open(owner) {
        return Err(SnapshotError::Protected);
    }
    let mut formats = Vec::new();
    let mut fmt = 0u32;
    loop {
        unsafe { SetLastError(0) };
        fmt = unsafe { EnumClipboardFormats(fmt) };
        if fmt == 0 {
            if unsafe { GetLastError() } != 0 {
                return Err(SnapshotError::Unsupported("Cannot enumerate clipboard formats."));
            }
            break;
        }
        formats.push(fmt);
    }
    let has_dib = formats.contains(&CF_DIB) || formats.contains(&CF_DIBV5);
    let mut total = 0usize;
    let mut out = Vec::with_capacity(formats.len());
    for fmt in formats {
        // Windows synthesizes CF_BITMAP from CF_DIB/CF_DIBV5; bitmap handles are not HGLOBAL.
        if fmt == CF_BITMAP && has_dib {
            continue;
        }
        let is_registered = !is_safe_standard_format(fmt);
        if is_registered {
            if fmt < 0xC000 {
                return Err(SnapshotError::Unsupported("Unsupported non-memory clipboard format."));
            }
            let mut name = [0u16; 256];
            let len = unsafe { GetClipboardFormatNameW(fmt, name.as_mut_ptr(), name.len() as i32) };
            if len == 0 {
                return Err(SnapshotError::Unsupported("Unknown clipboard format."));
            }
            let format_name = String::from_utf16_lossy(&name[..len as usize]);
            if should_skip_registered_format(&format_name) {
                continue;
            }
        }
        let handle = unsafe { GetClipboardData(fmt) };
        if handle.is_null() {
            if is_registered {
                continue;
            }
            return Err(SnapshotError::Unsupported("Clipboard data unavailable."));
        }
        let size = unsafe { GlobalSize(handle) };
        if size == 0 {
            if is_registered {
                continue;
            }
            return Err(SnapshotError::Unsupported("Clipboard data unavailable."));
        }
        if size > MAX_SNAPSHOT_BYTES || total.saturating_add(size) > MAX_SNAPSHOT_BYTES {
            return Err(SnapshotError::Unsupported("Clipboard data exceeds restore limit."));
        }
        let ptr = unsafe { GlobalLock(handle) };
        if ptr.is_null() {
            if is_registered {
                continue;
            }
            return Err(SnapshotError::Unsupported("Cannot lock clipboard data."));
        }
        let bytes = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), size) }.to_vec();
        unsafe { GlobalUnlock(handle) };
        total += bytes.len();
        out.push((fmt, bytes));
    }
    Ok(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WriteSnapshotError {
    reason: &'static str,
    emptied: bool,
}

impl WriteSnapshotError {
    const fn before_empty(reason: &'static str) -> Self {
        Self { reason, emptied: false }
    }

    const fn after_empty(reason: &'static str) -> Self {
        Self { reason, emptied: true }
    }
}

fn write_snapshot_open_clipboard(entries: &[(u32, Vec<u8>)]) -> Result<(), WriteSnapshotError> {
    let mut allocated = Vec::with_capacity(entries.len());
    for (fmt, bytes) in entries {
        let Some(mem) = alloc_global(bytes) else {
            for (_, h) in allocated {
                unsafe { GlobalFree(h) };
            }
            return Err(WriteSnapshotError::before_empty(
                "Cannot allocate clipboard memory.",
            ));
        };
        allocated.push((*fmt, mem));
    }
    if unsafe { EmptyClipboard() } == 0 {
        for (_, h) in allocated {
            unsafe { GlobalFree(h) };
        }
        return Err(WriteSnapshotError::before_empty(
            "Cannot clear clipboard.",
        ));
    }
    let mut iter = allocated.into_iter();
    while let Some((fmt, mem)) = iter.next() {
        if unsafe { SetClipboardData(fmt, mem) }.is_null() {
            unsafe { GlobalFree(mem) };
            for (_, rest) in iter {
                unsafe { GlobalFree(rest) };
            }
            return Err(WriteSnapshotError::after_empty(
                "Cannot restore clipboard format.",
            ));
        }
    }
    Ok(())
}

/// Materializes all delayed text formats only while `owner` still owns the clipboard.
/// Returns `Some(updated_seq)` if we still owned the clipboard and materialized cleanly,
/// or `None` if another app already took ownership or materialization failed.
fn materialize_if_owned(owner: HWND, delivery: &ActiveDelivery) -> Option<u32> {
    if unsafe { GetClipboardOwner() } != owner {
        return None;
    }
    for (fmt, bytes) in [
        (CF_UNICODETEXT, &delivery.utf16),
        (CF_TEXT, &delivery.ansi),
        (CF_OEMTEXT, &delivery.oem),
    ] {
        let mem = alloc_global(bytes)?;
        if unsafe { SetClipboardData(fmt, mem) }.is_null() {
            unsafe { GlobalFree(mem) };
            return None;
        }
    }
    if let Some((html_fmt, ref bytes)) = delivery.html {
        let mem = alloc_global(bytes)?;
        if unsafe { SetClipboardData(html_fmt, mem) }.is_null() {
            unsafe { GlobalFree(mem) };
            return None;
        }
    }
    Some(unsafe { GetClipboardSequenceNumber() })
}

#[cfg(test)]
fn build_active(text: &str, target: Target) -> ActiveDelivery {
    build_active_full(text, None, target, false)
}

#[cfg(test)]
fn build_active_with_manual(text: &str, target: Target, manual_restore: bool) -> ActiveDelivery {
    build_active_full(text, None, target, manual_restore)
}

fn build_active_full(
    text: &str,
    html_fragment: Option<&str>,
    target: Target,
    manual_restore: bool,
) -> ActiveDelivery {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n").replace('\n', "\r\n");
    let wide_units: Vec<u16> = normalized.encode_utf16().chain(std::iter::once(0)).collect();
    let mut utf16 = Vec::with_capacity(wide_units.len() * 2);
    for unit in &wide_units {
        utf16.extend_from_slice(&unit.to_le_bytes());
    }
    let ansi = encode_multibyte(CP_ACP, &wide_units);
    let oem = encode_multibyte(CP_OEMCP, &wide_units);
    let html = html_fragment
        .filter(|frag| !frag.is_empty())
        .and_then(|frag| {
            let fmt = cf_html_format()?;
            let cf = format_cf_html(frag);
            let mut bytes = cf.into_bytes();
            bytes.push(0);
            Some((fmt, bytes))
        });
    ActiveDelivery {
        utf16,
        ansi,
        oem,
        html,
        target_window: target.window,
        target_pid: target.pid,
        focus_pid: target.focus_pid,
        sent_paste: false,
        pre_paste_rendered: false,
        manual_restore,
        staged_at_us: monotonic_now_us(),
        target_read: false,
        null_reader_read_at: None,
        render_error: false,
        sequence: 0,
    }
}

fn send_ctrl_v(target_window: isize) -> u32 {
    let ctrl_scan = unsafe { MapVirtualKeyW(u32::from(VK_CONTROL), MAPVK_VK_TO_VSC) as u16 };
    let v_scan = unsafe { MapVirtualKeyW(u32::from(VK_V), MAPVK_VK_TO_VSC) as u16 };
    let key = |vk, scan, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    };
    let keys = [
        key(VK_CONTROL, ctrl_scan, 0),
        key(VK_V, v_scan, 0),
        key(VK_V, v_scan, KEYEVENTF_KEYUP),
        key(VK_CONTROL, ctrl_scan, KEYEVENTF_KEYUP),
    ];
    // Final hardware-level guard right before SendInput.
    if unsafe { GetForegroundWindow() } != target_window as HWND {
        return 0;
    }
    let send = |slice: &[INPUT]| unsafe {
        SendInput(slice.len() as u32, slice.as_ptr(), std::mem::size_of::<INPUT>() as i32)
    };
    let count = send(&keys);
    if (1..4).contains(&count) {
        // Release only injected keys. Never retry the paste on partial input.
        send(if count == 2 { &keys[2..] } else { &keys[3..] });
    }
    count
}

fn down(vk: i32) -> bool {
    unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
}

fn active_sequence() -> u32 {
    ACTIVE.lock().unwrap().as_ref().map_or(0, |d| d.sequence)
}

fn record_pending_with_owner(saved: Option<Snapshot>, delivery_seq: u32, require_owner: bool) {
    if let Some(snap) = saved {
        if !snap.is_empty() {
            *PENDING.lock().unwrap() = Some(PendingRecovery {
                saved: snap,
                delivery_seq,
                require_owner,
            });
        }
    }
}

fn record_pending(saved: Option<Snapshot>, delivery_seq: u32) {
    record_pending_with_owner(saved, delivery_seq, true);
}

fn rollback_open_clipboard(owner: HWND, saved: Option<Snapshot>) {
    let outcome = saved.as_ref().map(|snap| write_snapshot_open_clipboard(snap));
    let restored = matches!(outcome, Some(Ok(())));
    let emptied = matches!(outcome, Some(Err(err)) if err.emptied);
    if restored || emptied || unsafe { GetClipboardOwner() } != owner {
        *ACTIVE.lock().unwrap() = None;
    }
    if !restored && unsafe { GetClipboardOwner() } == owner {
        let active_seq = active_sequence();
        let seq = if !emptied && active_seq != 0 {
            active_seq
        } else {
            unsafe { GetClipboardSequenceNumber() }
        };
        record_pending(saved, seq);
    }
}

fn take_manual_restore_if_owned<F>(kill_timer: impl FnOnce(), is_owned_at: F) -> Option<Snapshot>
where
    F: FnOnce(u32) -> bool,
{
    MANUAL_PRE_RENDERED.store(false, std::sync::atomic::Ordering::Release);
    let mr = MANUAL_RESTORE.lock().unwrap().take()?;
    kill_timer();
    clear_manual_active();
    is_owned_at(mr.sequence).then_some(mr.saved)
}

fn take_manual_restore_open(owner: HWND) -> Option<Snapshot> {
    take_manual_restore_if_owned(
        || unsafe {
            KillTimer(owner, TIMER_MANUAL_RESTORE);
        },
        |seq| unsafe {
            GetClipboardOwner() == owner && GetClipboardSequenceNumber() == seq
        },
    )
}

fn finish_manual_restore_timer_with<C, B, G, A, W, S>(
    still_owned: C,
    reader_busy: B,
    acquire: A,
    write_snapshot: W,
    seq_after_close: S,
) -> u8
where
    C: Fn(u32) -> bool,
    B: FnOnce() -> bool,
    A: FnOnce() -> Option<G>,
    W: FnOnce(&[(u32, Vec<u8>)]) -> Result<(), WriteSnapshotError>,
    S: FnOnce() -> u32,
{
    let mut mr_guard = MANUAL_RESTORE.lock().unwrap();
    let Some(mr) = mr_guard.as_mut() else {
        return 0;
    };
    if !mr.rendered {
        return 0;
    }
    if !still_owned(mr.sequence) {
        *mr_guard = None;
        return 1;
    }
    let clip = if reader_busy() {
        None
    } else {
        acquire()
    };
    let Some(clip) = clip else {
        if mr.retries < MANUAL_RESTORE_MAX_RETRIES {
            mr.retries += 1;
            return 2;
        }
        let mr = mr_guard.take().unwrap();
        drop(mr_guard);
        clear_manual_active();
        record_pending(Some(mr.saved), mr.sequence);
        return 0;
    };
    let still_ours = still_owned(mr.sequence);
    let mr = mr_guard.take().unwrap();
    drop(mr_guard);
    if still_ours {
        let ok = write_snapshot(&mr.saved).is_ok();
        drop(clip);
        clear_manual_active();
        let seq = seq_after_close();
        if ok {
            *LAST_SELF_RESTORE_SEQ.lock().unwrap() = Some(seq);
        } else {
            record_pending(Some(mr.saved), seq);
        }
    } else {
        drop(clip);
        clear_manual_active();
    }
    0
}

fn publish_delayed_clipboard_open(
    owner: HWND,
    privacy: [u32; 3],
    active: ActiveDelivery,
    saved: &Option<Snapshot>,
) -> Result<u32, ()> {
    MANUAL_PRE_RENDERED.store(false, std::sync::atomic::Ordering::Release);
    let locale_bytes = unsafe { GetThreadLocale() }.to_le_bytes().to_vec();
    let mut metadata = vec![(CF_LOCALE, locale_bytes)];
    for fmt in privacy {
        metadata.push((fmt, vec![0, 0, 0, 0]));
    }
    if write_snapshot_open_clipboard(&metadata).is_err() {
        rollback_open_clipboard(owner, saved.clone());
        return Err(());
    }
    let html_fmt = active.html.as_ref().map(|&(fmt, _)| fmt);
    // Set ACTIVE after EmptyClipboard() inside write_snapshot_open_clipboard() so a
    // synchronous WM_DESTROYCLIPBOARD from replacing our own prior ownership cannot wipe it.
    *ACTIVE.lock().unwrap() = Some(active);
    let mut publish_ok = true;
    for fmt in [CF_UNICODETEXT, CF_TEXT, CF_OEMTEXT] {
        unsafe { SetLastError(0) };
        let _ = unsafe { SetClipboardData(fmt, null_mut()) };
        if unsafe { GetLastError() } != 0 {
            publish_ok = false;
            break;
        }
    }
    if publish_ok {
        if let Some(fmt) = html_fmt {
            unsafe { SetLastError(0) };
            let _ = unsafe { SetClipboardData(fmt, null_mut()) };
            if unsafe { GetLastError() } != 0 {
                publish_ok = false;
            }
        }
    }
    if !publish_ok {
        rollback_open_clipboard(owner, saved.clone());
        return Err(());
    }
    let seq = unsafe { GetClipboardSequenceNumber() };
    if let Some(d) = ACTIVE.lock().unwrap().as_mut() {
        d.sequence = seq;
    }
    Ok(seq)
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn stage_manual_paste_with<G, A, K, O, S, Q, P>(
    text: &str,
    start_seq: Option<u32>,
    restore_clipboard: bool,
    acquire: A,
    kill_timer: K,
    owned_at: O,
    snapshot: S,
    current_seq: Q,
    publish: P,
) -> bool
where
    A: FnOnce() -> Option<G>,
    K: FnOnce(),
    O: FnOnce(u32) -> bool,
    S: FnOnce() -> Result<Snapshot, SnapshotError>,
    Q: Fn() -> u32,
    P: FnOnce(ActiveDelivery, &Option<Snapshot>) -> Result<u32, ()>,
{
    let seq_ref = &current_seq;
    stage_manual_paste_with_html_impl(
        text,
        None,
        start_seq,
        restore_clipboard,
        acquire,
        kill_timer,
        owned_at,
        || {
            let mut pending_guard = PENDING.lock().unwrap();
            let dummy_owner = 1usize as HWND;
            reconcile_pending_for_new_paste(
                &mut pending_guard,
                dummy_owner,
                dummy_owner,
                seq_ref(),
                active_sequence(),
            )
        },
        snapshot,
        seq_ref,
        publish,
    )
}

#[allow(clippy::too_many_arguments)]
fn stage_manual_paste_with_html_impl<G, A, K, O, R, S, Q, P>(
    text: &str,
    html_fragment: Option<&str>,
    start_seq: Option<u32>,
    restore_clipboard: bool,
    acquire: A,
    kill_timer: K,
    owned_at: O,
    reconcile_pending: R,
    snapshot: S,
    current_seq: Q,
    publish: P,
) -> bool
where
    A: FnOnce() -> Option<G>,
    K: FnOnce(),
    O: FnOnce(u32) -> bool,
    R: FnOnce() -> Option<Snapshot>,
    S: FnOnce() -> Result<Snapshot, SnapshotError>,
    Q: FnOnce() -> u32,
    P: FnOnce(ActiveDelivery, &Option<Snapshot>) -> Result<u32, ()>,
{
    if !restore_clipboard || text.is_empty() || text.contains('\0') {
        return false;
    }
    let _tx_guard = TRANSACTION_LOCK.lock().unwrap();
    let self_restore_seq = LAST_SELF_RESTORE_SEQ.lock().unwrap().take();
    let Some(_clip) = acquire() else {
        return false;
    };
    let carried = take_manual_restore_if_owned(kill_timer, owned_at);
    let saved = if let Some(prev) = carried {
        *PENDING.lock().unwrap() = None;
        prev
    } else if let Some(prev) = reconcile_pending() {
        prev
    } else if PENDING.lock().unwrap().is_some() {
        return false;
    } else {
        if let Some(expected_start) = start_seq {
            let cur_seq = current_seq();
            let unchanged =
                cur_seq == expected_start || self_restore_seq.is_some_and(|s| cur_seq == s);
            if !unchanged {
                return false;
            }
        }
        let Ok(snap) = snapshot() else {
            return false;
        };
        snap
    };
    let dummy_target = Target {
        window: 0,
        pid: 0,
        focus_pid: 0,
        thread: 0,
        focus: 0,
    };
    let active = build_active_full(text, html_fragment, dummy_target, true);
    let saved_opt = Some(saved.clone());
    let Ok(seq) = publish(active, &saved_opt) else {
        return false;
    };
    *MANUAL_RESTORE.lock().unwrap() = Some(ManualRestore {
        saved,
        sequence: seq,
        rendered: false,
        retries: 0,
    });
    true
}

fn reconcile_pending_for_new_paste(
    pending: &mut Option<PendingRecovery>,
    owner: HWND,
    current_owner: HWND,
    current_seq: u32,
    active_seq: u32,
) -> Option<Snapshot> {
    let item = pending.take()?;
    if is_pending_still_live(&item, Some(owner), current_owner, current_seq, active_seq) {
        Some(item.saved)
    } else {
        None
    }
}

fn is_pending_still_live(
    item: &PendingRecovery,
    owner: Option<HWND>,
    current_owner: HWND,
    current_seq: u32,
    active_seq: u32,
) -> bool {
    let owned_by_us = owner.is_some_and(|o| current_owner == o);
    let seq_matches =
        current_seq == item.delivery_seq || (active_seq != 0 && current_seq == active_seq && owned_by_us);
    let owner_matches = !item.require_owner || owned_by_us;
    seq_matches && owner_matches
}

fn should_defer_stale_clear(
    owner: Option<HWND>,
    current_owner: HWND,
    has_active: bool,
    clipboard_open_now: bool,
) -> bool {
    owner.is_some_and(|o| current_owner == o) && (has_active || clipboard_open_now)
}

fn failed_restore_state(
    emptied: bool,
    expected_seq: u32,
    post_close_seq: u32,
    still_owned_by_us: bool,
) -> (bool, u32) {
    if emptied {
        let seq = if still_owned_by_us {
            post_close_seq
        } else {
            expected_seq
        };
        (false, seq)
    } else {
        (true, expected_seq)
    }
}

fn clear_stale_pending_locked(
    pending: &mut Option<PendingRecovery>,
    owner: Option<HWND>,
    current_owner: HWND,
    current_seq: u32,
    active_seq: u32,
) -> bool {
    let Some(item) = pending.as_ref() else {
        return false;
    };
    if is_pending_still_live(item, owner, current_owner, current_seq, active_seq) {
        true
    } else {
        *pending = None;
        false
    }
}

fn check_and_clear_stale_pending_locked() -> bool {
    let mut pending_guard = PENDING.lock().unwrap();
    if pending_guard.is_none() {
        return false;
    }
    let owner = OWNER
        .lock()
        .unwrap()
        .as_ref()
        .map(|s| s.hwnd as HWND)
        .filter(|h| !h.is_null());
    let current_owner = unsafe { GetClipboardOwner() };
    let has_active = ACTIVE.lock().unwrap().is_some();
    let clipboard_open_now = !unsafe { GetOpenClipboardWindow() }.is_null();
    // Avoid racing WM_RENDERFORMAT between SetClipboardData() and delivery.sequence update.
    if should_defer_stale_clear(owner, current_owner, has_active, clipboard_open_now) {
        return true;
    }
    let current_seq = unsafe { GetClipboardSequenceNumber() };
    let active_seq = active_sequence();
    let live = clear_stale_pending_locked(
        &mut pending_guard,
        owner,
        current_owner,
        current_seq,
        active_seq,
    );
    if !live {
        *ACTIVE.lock().unwrap() = None;
    }
    live
}

/// Stage `text` on the clipboard for manual `Ctrl+V` pasting while preserving the user's
/// pre-existing clipboard in memory so it can be restored automatically after the user pastes.
/// Returns `false` (leaving the clipboard untouched) when `restore_clipboard` is `false`,
/// `PENDING` recovery is active, another copy happened since `start_seq`, or the clipboard
/// contains an unsnapshottable/oversized format.
pub(super) fn stage_manual_paste_with_html(
    text: &str,
    html_fragment: Option<&str>,
    start_seq: Option<u32>,
    restore_clipboard: bool,
) -> bool {
    let _ = has_pending();
    let Some(owner) = ensure_owner() else {
        return false;
    };
    let Some(privacy) = privacy_formats() else {
        return false;
    };
    stage_manual_paste_with_html_impl(
        text,
        html_fragment,
        start_seq,
        restore_clipboard,
        || OpenClip::acquire(owner),
        || unsafe {
            KillTimer(owner, TIMER_MANUAL_RESTORE);
        },
        |seq| unsafe {
            GetClipboardOwner() == owner && GetClipboardSequenceNumber() == seq
        },
        || {
            let mut pending_guard = PENDING.lock().unwrap();
            reconcile_pending_for_new_paste(
                &mut pending_guard,
                owner,
                unsafe { GetClipboardOwner() },
                unsafe { GetClipboardSequenceNumber() },
                active_sequence(),
            )
        },
        || snapshot_open_clipboard(owner),
        || unsafe { GetClipboardSequenceNumber() },
        |active, saved_opt| publish_delayed_clipboard_open(owner, privacy, active, saved_opt),
    )
}

/// Perform one verified Ctrl+V paste via delayed clipboard rendering and restore the user's
/// previous clipboard automatically once the target app finishes reading the text.
pub(super) fn deliver(
    text: &str,
    target: Target,
    restore_clipboard: bool,
    ready: impl Fn() -> Result<(), DeliveryError>,
) -> Result<Delivery, DeliveryError> {
    deliver_with_html(text, None, target, restore_clipboard, ready)
}

/// Perform one verified Ctrl+V paste publishing both Windows `CF_HTML` (`HTML Format`) and
/// `CF_UNICODETEXT`/`CF_TEXT`/`CF_OEMTEXT` via delayed rendering, preserving automatic
/// clipboard snapshot and restore safety.
pub(super) fn paste_rich_html_and_restore(
    plain_text: &str,
    html_fragment: &str,
    target: Target,
    restore_clipboard: bool,
    ready: impl Fn() -> Result<(), DeliveryError>,
) -> Result<Delivery, DeliveryError> {
    deliver_with_html(plain_text, Some(html_fragment), target, restore_clipboard, ready)
}

fn deliver_with_html(
    text: &str,
    html_fragment: Option<&str>,
    target: Target,
    restore_clipboard: bool,
    ready: impl Fn() -> Result<(), DeliveryError>,
) -> Result<Delivery, DeliveryError> {
    let route = if html_fragment.is_some() {
        "clipboard_rich_html"
    } else {
        "clipboard_ctrl_v"
    };
    let mut telemetry = PasteFlightTelemetry {
        route,
        had_html: html_fragment.is_some(),
        restore_clipboard_enabled: restore_clipboard,
        failure_code: "none",
        ..Default::default()
    };
    let _tx_guard = TRANSACTION_LOCK.lock().unwrap();
    *LAST_SELF_RESTORE_SEQ.lock().unwrap() = None;
    let owner = match ensure_owner() {
        Some(owner) => owner,
        None => {
            telemetry.failure_code = "clipboard_helper_unavailable";
            record_paste_telemetry(telemetry);
            return Err(DeliveryError::NotSent(
                "Windows clipboard helper is unavailable. Your text is saved in Draftr.".into(),
            ));
        }
    };
    let privacy = match privacy_formats() {
        Some(privacy) => privacy,
        None => {
            telemetry.failure_code = "privacy_formats_unavailable";
            record_paste_telemetry(telemetry);
            return Err(DeliveryError::NotSent(
                "Windows clipboard privacy formats are unavailable. Your text is saved in Draftr."
                    .into(),
            ));
        }
    };

    if let Err(err) = ready() {
        telemetry.failure_code = "target_not_ready";
        record_paste_telemetry(telemetry);
        return Err(err);
    }
    let active = build_active_full(text, html_fragment, target, false);
    let has_html = html_fragment.is_some() && active.html.is_some();
    telemetry.had_html = has_html;

    // Phase 1: snapshot existing clipboard and publish delayed text formats + privacy markers.
    let (phase1, had_carried) = {
        let acquired = acquire_for_paste(
            || (unsafe { OpenClipboard(owner) } != 0).then(|| OpenClip),
            &ready,
            |ms| std::thread::sleep(Duration::from_millis(ms)),
        ).inspect_err(|_| {
            telemetry.failure_code = "target_not_ready";
            record_paste_telemetry(telemetry.clone());
        })?;
        let Some(clip) = acquired else {
            telemetry.failure_code = "clipboard_busy";
            record_paste_telemetry(telemetry);
            return Err(DeliveryError::NotSentKeepClipboard(
                "Clipboard is busy right now. Your text is saved in Draftr.".into(),
            ));
        };
        let carried = take_manual_restore_open(owner);
        let recovered_pending = {
            let mut pending_guard = PENDING.lock().unwrap();
            if carried.is_some() {
                *pending_guard = None;
                None
            } else {
                let current_owner = unsafe { GetClipboardOwner() };
                let current_seq = unsafe { GetClipboardSequenceNumber() };
                let active_seq = active_sequence();
                reconcile_pending_for_new_paste(
                    &mut pending_guard,
                    owner,
                    current_owner,
                    current_seq,
                    active_seq,
                )
            }
        };
        let carried_snapshot = carried.or(recovered_pending);
        let had_carried = carried_snapshot.is_some();
        let saved = match carried_snapshot {
            Some(prev) => Some(prev),
            None => {
                *ACTIVE.lock().unwrap() = None;
                match snapshot_open_clipboard(owner) {
                    Ok(snap) => Some(snap),
                    Err(SnapshotError::Unsupported(_)) if !restore_clipboard => None,
                    Err(SnapshotError::Protected) => {
                        telemetry.failure_code = "protected_clipboard";
                        record_paste_telemetry(telemetry);
                        return Err(DeliveryError::NotSentKeepClipboard(
                            "Draftr kept your current clipboard untouched. Copy your text from Draftr.".into(),
                        ));
                    }
                    Err(SnapshotError::Unsupported(_)) => {
                        telemetry.failure_code = "unsupported_clipboard";
                        record_paste_telemetry(telemetry);
                        // Keep the user's protected/exotic/large clipboard untouched; do not let copy_fallback overwrite it.
                        return Err(DeliveryError::NotSentKeepClipboard(
                            "Draftr kept your current clipboard untouched. Copy your text from Draftr.".into(),
                        ));
                    }
                }
            }
        };
        let res = if ready().is_err() {
            if had_carried {
                if let Some(ref prev) = saved {
                    match write_snapshot_open_clipboard(prev) {
                        Ok(()) => {
                            *ACTIVE.lock().unwrap() = None;
                        }
                        Err(err) => {
                            let seq_before_close = unsafe { GetClipboardSequenceNumber() };
                            if err.emptied {
                                *ACTIVE.lock().unwrap() = None;
                            }
                            drop(clip);
                            let (_, seq) = failed_restore_state(
                                err.emptied,
                                seq_before_close,
                                unsafe { GetClipboardSequenceNumber() },
                                unsafe { GetClipboardOwner() } == owner,
                            );
                            record_pending(saved, seq);
                            telemetry.failure_code = "lost_focus_restore_pending";
                            record_paste_telemetry(telemetry);
                            return Err(DeliveryError::NotSentKeepClipboard(
                                "The original destination lost focus. Resolve clipboard recovery in Draftr.".into(),
                            ));
                        }
                    }
                }
            }
            telemetry.failure_code = "lost_focus";
            Err(DeliveryError::NotSent(
                "The original destination lost focus. Your text was kept in Draftr.".into(),
            ))
        } else {
            let saved = if restore_clipboard { saved } else { None };
            if publish_delayed_clipboard_open(owner, privacy, active, &saved).is_err() {
                telemetry.failure_code = "stage_clipboard_failed";
                Err(DeliveryError::NotSentKeepClipboard(
                    "Draftr could not stage your dictation on the clipboard. It is saved in Draftr.".into(),
                ))
            } else {
                Ok(saved)
            }
        };
        (res, had_carried)
    }; // CloseClipboard drops here; because CF_UNICODETEXT/CF_TEXT/CF_OEMTEXT/CF_LOCALE are all set, seq stays stable.
    let saved = match phase1 {
        Ok(saved) => saved,
        Err(err) => {
            if had_carried && matches!(err, DeliveryError::NotSent(_)) {
                *LAST_SELF_RESTORE_SEQ.lock().unwrap() = Some(unsafe { GetClipboardSequenceNumber() });
            }
            record_paste_telemetry(telemetry);
            return Err(err);
        }
    };

    // Phase 2: re-check focus, mouse/paste keys, and clipboard ownership, then inject Ctrl+V once.
    let can_send = ![0x01, 0x02, 0x04, i32::from(VK_V)].iter().any(|&k| down(k))
        && ready().is_ok()
        && {
            let still_owner = unsafe { GetClipboardOwner() } == owner;
            let cur_seq = unsafe { GetClipboardSequenceNumber() };
            let (mut active_seq, mut pre_rendered) = {
                let guard = ACTIVE.lock().unwrap();
                guard
                    .as_ref()
                    .map_or((0, false), |d| (d.sequence, d.pre_paste_rendered))
            };
            if still_owner && cur_seq != active_seq && !pre_rendered {
                // Close any sub-microsecond window where WM_RENDERFORMAT just incremented the
                // sequence via SetClipboardData and is about to update ACTIVE.
                std::thread::sleep(Duration::from_millis(2));
                let guard = ACTIVE.lock().unwrap();
                if let Some(d) = guard.as_ref() {
                    active_seq = d.sequence;
                    pre_rendered = d.pre_paste_rendered;
                }
            }
            can_inject_paste_clipboard(still_owner, cur_seq, active_seq, pre_rendered)
        };

    let sent_count = if can_send {
        if let Some(d) = ACTIVE.lock().unwrap().as_mut() {
            d.sent_paste = true;
        }
        send_ctrl_v(target.window)
    } else {
        0
    };
    let paste_sent_at = Instant::now();

    if sent_count == 0 {
        let mut restored_clean = false;
        let mut recovery_seq: Option<u32> = None;
        let mut emptied_on_fail = false;
        // Nothing was injected. Restore the user's clipboard immediately if we still own it.
        if let Some(_clip) = OpenClip::acquire(owner) {
            let expected = active_sequence();
            let still_ours = unsafe { GetClipboardOwner() } == owner
                && unsafe { GetClipboardSequenceNumber() } == expected;
            if still_ours {
                if let Some(ref snap) = saved {
                    match write_snapshot_open_clipboard(snap) {
                        Ok(()) => {
                            *ACTIVE.lock().unwrap() = None;
                            restored_clean = true;
                        }
                        Err(err) => {
                            emptied_on_fail = err.emptied;
                            if err.emptied {
                                *ACTIVE.lock().unwrap() = None;
                                recovery_seq = Some(unsafe { GetClipboardSequenceNumber() });
                            } else {
                                recovery_seq = Some(expected);
                            }
                        }
                    }
                } else {
                    // Nothing to restore; clear our unpublished delayed formats cleanly.
                    let _ = unsafe { EmptyClipboard() };
                    *ACTIVE.lock().unwrap() = None;
                    restored_clean = true;
                }
            } else {
                // Another app already replaced the clipboard; never record its sequence as ours.
                *ACTIVE.lock().unwrap() = None;
            }
        } else {
            // Clipboard busy: keep ACTIVE alive so WM_RENDERFORMAT never serves NULL, and hold saved in PENDING.
            recovery_seq = Some(active_sequence());
        }
        if let Some(base_seq) = recovery_seq {
            let (_, seq) = failed_restore_state(
                emptied_on_fail,
                base_seq,
                unsafe { GetClipboardSequenceNumber() },
                unsafe { GetClipboardOwner() } == owner,
            );
            record_pending(saved, seq);
        }
        let reason = "Automatic paste could not fire because focus or keys changed. Your text is saved in Draftr.".to_owned();
        telemetry.sent_keys = 0;
        telemetry.clipboard_restored = restored_clean;
        telemetry.failure_code = if can_send {
            "send_input_blocked"
        } else {
            "focus_or_keys_changed"
        };
        record_paste_telemetry(telemetry);
        if restored_clean {
            *LAST_SELF_RESTORE_SEQ.lock().unwrap() = Some(unsafe { GetClipboardSequenceNumber() });
            return Err(DeliveryError::NotSent(reason));
        }
        return Err(DeliveryError::NotSentKeepClipboard(reason));
    }

    // Phase 3: wait for the target app to trigger WM_RENDERFORMAT and finish reading.
    let deadline = Instant::now() + RECEIPT_TIMEOUT;
    let settle = receipt_settle(&target.target_window_classes().0, has_html);
    let mut first_read_at: Option<Instant> = None;
    let mut pre_rendered_sent = false;
    let mut observed_null_reader = false;
    let mut observed_pre_rendered = false;
    let consumed = loop {
        let (read, null_read_at, error, pre_rendered) = {
            let guard = ACTIVE.lock().unwrap();
            guard.as_ref().map_or((false, None, true, false), |d| {
                (d.target_read, d.null_reader_read_at, d.render_error, d.pre_paste_rendered)
            })
        };
        observed_null_reader |= null_read_at.is_some();
        observed_pre_rendered |= pre_rendered;
        if error {
            break false;
        }
        if read && first_read_at.is_none() {
            first_read_at = Some(Instant::now());
        }
        if read && unsafe { GetOpenClipboardWindow() }.is_null() {
            // When the reader used OpenClipboard(NULL) (e.g., arboard/egui-winit), Windows reports
            // GetOpenClipboardWindow() == NULL even while the clipboard is open. Give a short settle
            // window so the receiver finishes reading and closes the clipboard before we restore.
            let null_settled = null_read_at.is_none_or(|t| t.elapsed() >= NULL_READER_SETTLE);
            let formats_settled = first_read_at.is_some_and(|t| t.elapsed() >= settle);
            if null_settled && formats_settled {
                break true;
            }
        }
        if !read
            && pre_rendered
            && sent_count == 4
            && paste_sent_at.elapsed() >= PRE_RENDERED_PASTE_SETTLE
            && unsafe { GetOpenClipboardWindow() }.is_null()
        {
            // A background listener rendered formats before Ctrl+V, so Windows won't emit another
            // WM_RENDERFORMAT when the target app pastes. Give the target a short settle window.
            pre_rendered_sent = true;
            break false;
        }
        let effective_deadline = first_read_at.map_or(deadline, |t| deadline.max(t + settle));
        if Instant::now() >= effective_deadline {
            break false;
        }
        std::thread::sleep(Duration::from_millis(3));
    };

    telemetry.sent_keys = sent_count;
    telemetry.target_read_clipboard = consumed;
    telemetry.null_window_reader = observed_null_reader;
    telemetry.pre_paste_rendered = observed_pre_rendered;
    telemetry.receipt_wait_ms = paste_sent_at.elapsed().as_millis().min(u32::MAX as u128) as u32;

    // Phase 4: restore previous clipboard or preserve pending recovery if unconfirmed.
    if sent_count == 4 && (consumed || pre_rendered_sent) {
        let success_delivery = if consumed {
            Delivery::Confirmed
        } else {
            Delivery::Sent
        };
        if restore_clipboard {
            if let Some(snap) = saved {
                let mut restored_ok = false;
                let mut keep_active = false;
                let mut emptied_on_fail = false;
                let mut recovery_seq = active_sequence();
                if let Some(_clip) = OpenClip::acquire(owner) {
                    // Sample ACTIVE.sequence AFTER acquiring the clipboard lock so a concurrent
                    // multi-format WM_RENDERFORMAT cannot race the sequence comparison.
                    let expected = active_sequence();
                    recovery_seq = expected;
                    let still_ours = unsafe { GetClipboardOwner() } == owner
                        && unsafe { GetClipboardSequenceNumber() } == expected;
                    if !still_ours {
                        // A newer user copy superseded ours; preserve it without touching clipboard.
                        restored_ok = true;
                    } else {
                        match write_snapshot_open_clipboard(&snap) {
                            Ok(()) => {
                                restored_ok = true;
                            }
                            Err(err) => {
                                if err.emptied {
                                    emptied_on_fail = true;
                                    recovery_seq = unsafe { GetClipboardSequenceNumber() };
                                } else {
                                    keep_active = true;
                                }
                            }
                        }
                    }
                } else {
                    keep_active = true;
                }
                if emptied_on_fail {
                    let (keep, seq) = failed_restore_state(
                        true,
                        recovery_seq,
                        unsafe { GetClipboardSequenceNumber() },
                        unsafe { GetClipboardOwner() } == owner,
                    );
                    keep_active = keep;
                    recovery_seq = seq;
                }
                if !keep_active {
                    *ACTIVE.lock().unwrap() = None;
                }
                if restored_ok || snap.is_empty() {
                    telemetry.clipboard_restored = restored_ok;
                    telemetry.failure_code = "none";
                    record_paste_telemetry(telemetry);
                    return Ok(success_delivery);
                }
                record_pending(Some(snap), recovery_seq);
                telemetry.clipboard_restored = false;
                telemetry.failure_code = "restore_pending";
                record_paste_telemetry(telemetry);
                return Err(DeliveryError::Uncertain(
                    "Text was pasted, but Draftr could not restore your previous clipboard yet. Resolve clipboard recovery in Draftr.".into(),
                ));
            }
            *ACTIVE.lock().unwrap() = None;
            telemetry.clipboard_restored = true;
            telemetry.failure_code = "none";
            record_paste_telemetry(telemetry);
            return Ok(success_delivery);
        } else {
            // restore_clipboard == false: materialize all formats so ACTIVE can be cleared safely.
            let mut cleared = false;
            if let Some(_clip) = OpenClip::acquire(owner) {
                if unsafe { GetClipboardOwner() } != owner {
                    cleared = true;
                } else if let Some(d) = ACTIVE.lock().unwrap().clone() {
                    cleared = materialize_if_owned(owner, &d).is_some();
                }
            }
            if cleared {
                *ACTIVE.lock().unwrap() = None;
            }
            telemetry.clipboard_restored = false;
            telemetry.failure_code = "none";
            record_paste_telemetry(telemetry);
            return Ok(success_delivery);
        }
    }

    // Unconfirmed paste (sent 4 without receipt, or partial 1..4): materialize our delayed text
    // ONLY while `owner` still owns the clipboard (never capturing a newer foreign item's sequence),
    // and hold the previous non-empty clipboard in RAM for explicit user recovery.
    let mut recovery_seq = active_sequence();
    let mut clear_active = false;
    if let Some(_clip) = OpenClip::acquire(owner) {
        recovery_seq = active_sequence();
        if unsafe { GetClipboardOwner() } != owner {
            // Another app already replaced the clipboard; keep our own `recovery_seq` so
            // `restore_pending` will see `current != recovery_seq` and never clobber the newer item.
            clear_active = true;
        } else if let Some(d) = ACTIVE.lock().unwrap().clone() {
            if let Some(materialized_seq) = materialize_if_owned(owner, &d) {
                recovery_seq = materialized_seq;
                clear_active = true;
            }
        }
    }
    if clear_active {
        *ACTIVE.lock().unwrap() = None;
    }
    if restore_clipboard {
        record_pending(saved, recovery_seq);
    }
    telemetry.clipboard_restored = false;
    telemetry.failure_code = if sent_count != 4 {
        "partial_send_input"
    } else {
        "receipt_timeout"
    };
    record_paste_telemetry(telemetry);
    let reason = if sent_count != 4 {
        "Windows only sent part of the paste shortcut. Check the original app before pasting again."
    } else {
        "Paste was sent, but the target app did not confirm reading the clipboard. Check the app before pasting again."
    };
    Err(DeliveryError::Uncertain(reason.into()))
}

pub(crate) fn has_pending() -> bool {
    let Ok(_tx_guard) = TRANSACTION_LOCK.try_lock() else {
        return PENDING.lock().unwrap().is_some();
    };
    check_and_clear_stale_pending_locked()
}

#[allow(clippy::too_many_arguments)]
fn snapshot_for_command_with<G, A, T, W, S, P, R, Q>(
    restore_clipboard: bool,
    manual_pending: bool,
    acquire: A,
    take_manual: T,
    write_snapshot: W,
    snapshot_clip: S,
    is_protected: P,
    record_pending_fn: R,
    current_seq: Q,
) -> Result<Option<CommandClipboardSnapshot>, String>
where
    A: FnOnce() -> Result<G, String>,
    T: FnOnce() -> Option<Snapshot>,
    W: FnOnce(&[(u32, Vec<u8>)]) -> Result<(), WriteSnapshotError>,
    S: FnOnce() -> Result<Snapshot, SnapshotError>,
    P: FnOnce() -> bool,
    R: FnOnce(Option<Snapshot>, u32),
    Q: Fn() -> u32,
{
    let clip = acquire()?;
    if manual_pending {
        if let Some(prev) = take_manual() {
            if let Err(err) = write_snapshot(&prev) {
                let seq_before_close = current_seq();
                drop(clip);
                if prev.is_empty() {
                    return Err("Could not restore staged clipboard.".into());
                }
                let seq = if err.emptied {
                    current_seq()
                } else {
                    seq_before_close
                };
                record_pending_fn(Some(prev), seq);
                return Err(
                    "Could not restore staged clipboard. Resolve clipboard recovery in Draftr.".into(),
                );
            }
            return if restore_clipboard {
                Ok(Some(CommandClipboardSnapshot { saved: prev }))
            } else {
                Ok(None)
            };
        }
    }
    if !restore_clipboard {
        if is_protected() {
            return Err(
                "Draftr kept your current clipboard untouched because it contains protected content."
                    .into(),
            );
        }
        return Ok(None);
    }
    match snapshot_clip() {
        Ok(saved) => Ok(Some(CommandClipboardSnapshot { saved })),
        Err(SnapshotError::Protected) => Err(
            "Draftr kept your current clipboard untouched because it contains protected content."
                .into(),
        ),
        Err(SnapshotError::Unsupported(_)) => Err(
            "Draftr kept your current clipboard untouched because it cannot be restored safely."
                .into(),
        ),
    }
}

/// Returns `true` when the currently open clipboard carries a foreign privacy marker.
pub(crate) fn is_foreign_private_clipboard_currently_open() -> bool {
    let owner = ensure_owner().unwrap_or(std::ptr::null_mut());
    is_foreign_private_clipboard_open(owner)
}

/// Snapshot the current Windows clipboard before Command Mode invokes `Ctrl+C`.
/// Refuses to proceed if a prior paste recovery is pending, if the clipboard carries a
/// foreign privacy marker, or if `restore_clipboard` is enabled and the clipboard contains
/// an unsnapshottable/oversized format.
pub(crate) fn snapshot_for_command(
    restore_clipboard: bool,
) -> Result<Option<CommandClipboardSnapshot>, String> {
    let _tx_guard = TRANSACTION_LOCK.lock().unwrap();
    *LAST_SELF_RESTORE_SEQ.lock().unwrap() = None;
    if check_and_clear_stale_pending_locked() {
        return Err(
            "Previous clipboard recovery is pending. Resolve it in Draftr before using Command Mode."
                .into(),
        );
    }
    let manual_pending = MANUAL_RESTORE.lock().unwrap().is_some();
    let owner_cell = std::cell::Cell::new(None);
    snapshot_for_command_with(
        restore_clipboard,
        manual_pending,
        || {
            let owner = ensure_owner().ok_or_else(|| {
                "Windows clipboard helper is unavailable for Command Mode.".to_owned()
            })?;
            let clip = OpenClip::acquire(owner)
                .ok_or_else(|| "Clipboard is busy right now. Try Command Mode again.".to_owned())?;
            owner_cell.set(Some(owner));
            Ok(clip)
        },
        || take_manual_restore_open(owner_cell.get().unwrap()),
        write_snapshot_open_clipboard,
        || snapshot_open_clipboard(owner_cell.get().unwrap()),
        || is_foreign_private_clipboard_open(owner_cell.get().unwrap()),
        record_pending,
        || unsafe { GetClipboardSequenceNumber() },
    )
}

pub(super) fn write_clipboard_if_unchanged(
    text: &str,
    html_fragment: Option<&str>,
    expected_start: Option<u32>,
) -> Option<u32> {
    if expected_start.is_none() || text.is_empty() || text.contains('\0') {
        return None;
    }
    let _tx_guard = TRANSACTION_LOCK.lock().unwrap();
    let owner = ensure_owner()?;
    let _clip = OpenClip::acquire(owner)?;
    let self_restore_seq = LAST_SELF_RESTORE_SEQ.lock().unwrap().take();
    let cur_seq = unsafe { GetClipboardSequenceNumber() };
    let unchanged = Some(cur_seq) == expected_start
        || self_restore_seq.is_some_and(|s| cur_seq == s);
    if !unchanged || is_foreign_private_clipboard_open(owner) {
        return None;
    }
    if unsafe { EmptyClipboard() } == 0 {
        return None;
    }
    let mut wide_bytes = Vec::with_capacity((text.len() + 1) * 2);
    for u in text.encode_utf16().chain(std::iter::once(0)) {
        wide_bytes.extend_from_slice(&u.to_le_bytes());
    }
    let mem = alloc_global(&wide_bytes)?;
    if unsafe { SetClipboardData(CF_UNICODETEXT, mem) }.is_null() {
        unsafe { GlobalFree(mem) };
        return None;
    }
    if let Some(frag) = html_fragment.filter(|f| !f.is_empty()) {
        if let Some(html_fmt) = cf_html_format() {
            let mut html_bytes = format_cf_html(frag).into_bytes();
            html_bytes.push(0);
            if let Some(html_mem) = alloc_global(&html_bytes) {
                if unsafe { SetClipboardData(html_fmt, html_mem) }.is_null() {
                    unsafe { GlobalFree(html_mem) };
                }
            }
        }
    }
    Some(unsafe { GetClipboardSequenceNumber() })
}

/// Reads plain `CF_UNICODETEXT` from the clipboard safely under `TRANSACTION_LOCK`
/// using Draftr's own owner HWND so delayed renders and `MANUAL_RESTORE` never misfire,
/// returning `None` when a foreign privacy marker protects the clipboard.
pub(super) fn read_clipboard_text_safely() -> Option<String> {
    let _tx_guard = TRANSACTION_LOCK.lock().unwrap();
    let owner = ensure_owner()?;
    let cur_owner = unsafe { GetClipboardOwner() };
    if cur_owner == owner {
        if let Some(mr) = MANUAL_RESTORE.lock().unwrap().as_ref() {
            return extract_utf16_text_from_snapshot(&mr.saved);
        }
        if let Some(pending) = PENDING.lock().unwrap().as_ref() {
            return extract_utf16_text_from_snapshot(&pending.saved);
        }
        if ACTIVE.lock().unwrap().is_some() {
            return None;
        }
    }
    let _clip = OpenClip::acquire(owner)?;
    if is_foreign_private_clipboard_open(owner) {
        return None;
    }
    let handle = unsafe { GetClipboardData(CF_UNICODETEXT) };
    if handle.is_null() {
        return None;
    }
    let size = unsafe { GlobalSize(handle) };
    if !(2..=MAX_SNAPSHOT_BYTES).contains(&size) {
        return None;
    }
    let ptr = unsafe { GlobalLock(handle) };
    if ptr.is_null() {
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), size) }.to_vec();
    unsafe { GlobalUnlock(handle) };
    extract_utf16_text_from_snapshot(&[(CF_UNICODETEXT, bytes)])
}

fn restore_after_command_with<A, G, W, S, O>(
    snapshot: Option<CommandClipboardSnapshot>,
    post_copy_seq: Option<u32>,
    acquire: A,
    write_snapshot: W,
    current_seq: S,
    owned_by_us: O,
) -> Result<(), String>
where
    A: FnOnce() -> Result<G, &'static str>,
    W: FnOnce(&[(u32, Vec<u8>)]) -> Result<(), WriteSnapshotError>,
    S: Fn() -> u32,
    O: FnOnce() -> bool,
{
    let Some(snapshot) = snapshot else {
        return Ok(());
    };
    let _tx_guard = TRANSACTION_LOCK.lock().unwrap();
    if PENDING.lock().unwrap().is_some() {
        return Err("Previous clipboard recovery is already pending.".into());
    }
    let _clip = match acquire() {
        Ok(guard) => guard,
        Err(reason) => {
            if snapshot.saved.is_empty() {
                return Err(format!("Could not restore previous clipboard ({reason})."));
            }
            let seq = post_copy_seq.unwrap_or_else(&current_seq);
            record_pending_with_owner(Some(snapshot.saved), seq, false);
            return Err(format!(
                "Could not restore previous clipboard ({reason}). Resolve clipboard recovery in Draftr."
            ));
        }
    };
    if let Some(expected) = post_copy_seq {
        if current_seq() != expected {
            return Ok(());
        }
    }
    match write_snapshot(&snapshot.saved) {
        Ok(()) => Ok(()),
        Err(err) => {
            let seq_before_close = current_seq();
            drop(_clip);
            if snapshot.saved.is_empty() {
                return Err(format!(
                    "Could not restore previous clipboard ({}).",
                    err.reason
                ));
            }
            if err.emptied {
                let seq = if owned_by_us() {
                    current_seq()
                } else {
                    seq_before_close
                };
                record_pending_with_owner(Some(snapshot.saved), seq, true);
            } else {
                record_pending_with_owner(Some(snapshot.saved), seq_before_close, false);
            }
            Err(format!(
                "Could not restore previous clipboard ({}). Resolve clipboard recovery in Draftr.",
                err.reason
            ))
        }
    }
}

/// Restore the user's clipboard immediately after Command Mode reads the copied selection,
/// only if no paste recovery is pending and the clipboard sequence still matches `post_copy_seq`.
/// If locking or writing the clipboard fails, persists the snapshot into `PENDING` recovery
/// so user clipboard data is never silently dropped.
pub(crate) fn restore_after_command(
    snapshot: Option<CommandClipboardSnapshot>,
    post_copy_seq: Option<u32>,
) -> Result<(), String> {
    restore_after_command_with(
        snapshot,
        post_copy_seq,
        || {
            let owner = ensure_owner().ok_or("Windows clipboard helper is unavailable")?;
            OpenClip::acquire(owner).ok_or("Clipboard is busy")
        },
        write_snapshot_open_clipboard,
        || unsafe { GetClipboardSequenceNumber() },
        || ensure_owner().is_some_and(|o| unsafe { GetClipboardOwner() } == o),
    )
}

pub(crate) fn restore_pending(confirmed: bool) -> serde_json::Value {
    let Ok(_tx_guard) = TRANSACTION_LOCK.try_lock() else {
        return serde_json::json!({
            "status": "uncertain",
            "message": "A paste is currently in progress. Wait a moment and try again."
        });
    };
    if !confirmed {
        return serde_json::json!({
            "status": "uncertain",
            "message": "Confirm no paste is still waiting before restoring your previous clipboard."
        });
    }
    let mut pending = PENDING.lock().unwrap();
    let Some(item) = pending.as_ref() else {
        return serde_json::json!({
            "status": "retained",
            "message": "No clipboard recovery is pending."
        });
    };
    let Some(owner) = ensure_owner() else {
        return serde_json::json!({
            "status": "uncertain",
            "message": "Clipboard helper is unavailable; previous clipboard remains in memory."
        });
    };
    let Some(_clip) = OpenClip::acquire(owner) else {
        return serde_json::json!({
            "status": "uncertain",
            "message": "Clipboard is busy; previous clipboard remains in memory."
        });
    };
    let current = unsafe { GetClipboardSequenceNumber() };
    let current_owner = unsafe { GetClipboardOwner() };
    let active_seq = active_sequence();
    if !is_pending_still_live(item, Some(owner), current_owner, current, active_seq) {
        return serde_json::json!({
            "status": "uncertain",
            "message": "A newer clipboard item is present; previous clipboard remains in memory."
        });
    }
    match write_snapshot_open_clipboard(&item.saved) {
        Ok(()) => {
            *pending = None;
            *ACTIVE.lock().unwrap() = None;
            serde_json::json!({
                "status": "restored",
                "message": "Previous clipboard restored."
            })
        }
        Err(err) => {
            if err.emptied {
                let seq_before_close = unsafe { GetClipboardSequenceNumber() };
                *ACTIVE.lock().unwrap() = None;
                drop(_clip);
                let (_, seq) = failed_restore_state(
                    true,
                    seq_before_close,
                    unsafe { GetClipboardSequenceNumber() },
                    unsafe { GetClipboardOwner() } == owner,
                );
                if let Some(item_mut) = pending.as_mut() {
                    item_mut.delivery_seq = seq;
                    item_mut.require_owner = true;
                }
            }
            serde_json::json!({
                "status": "uncertain",
                "message": "Clipboard restoration failed; previous clipboard remains in memory."
            })
        }
    }
}

pub(crate) fn discard_pending(confirmed: bool) -> serde_json::Value {
    let Ok(_tx_guard) = TRANSACTION_LOCK.try_lock() else {
        return serde_json::json!({
            "status": "uncertain",
            "message": "A paste is currently in progress. Wait a moment and try again."
        });
    };
    if !confirmed {
        return serde_json::json!({
            "status": "uncertain",
            "message": "Confirm before discarding the saved previous clipboard."
        });
    }
    // If our owner still holds delayed formats from a failed cleanup, materialize them before dropping ACTIVE.
    let active_copy = ACTIVE.lock().unwrap().clone();
    if let Some(d) = active_copy {
        if let Some(owner) = ensure_owner() {
            if let Some(_clip) = OpenClip::acquire(owner) {
                let _ = materialize_if_owned(owner, &d);
                *ACTIVE.lock().unwrap() = None;
            } else {
                return serde_json::json!({
                    "status": "uncertain",
                    "message": "Clipboard is busy; previous clipboard remains in memory."
                });
            }
        }
    }
    let mut pending = PENDING.lock().unwrap();
    if pending.take().is_some() {
        serde_json::json!({
            "status": "resolved",
            "message": "Current clipboard kept; saved previous clipboard discarded."
        })
    } else {
        serde_json::json!({
            "status": "retained",
            "message": "No clipboard recovery is pending."
        })
    }
}

pub(crate) fn prewarm_owner() {
    let _ = ensure_owner();
}

pub(crate) fn is_autolearn_denylisted_exe(exe_name: &str) -> bool {
    crate::winput::is_autolearn_denylisted_app_name(exe_name)
}

fn is_pid_autolearn_denylisted(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    if pid == 0 {
        return true;
    }
    unsafe {
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if proc.is_null() {
            return true;
        }
        let mut path = vec![0u16; 4096];
        let mut length = path.len() as u32;
        let ok = QueryFullProcessImageNameW(proc, 0, path.as_mut_ptr(), &mut length) != 0;
        CloseHandle(proc);
        if !ok || length == 0 {
            return true;
        }
        let Ok(p) = String::from_utf16(&path[..length as usize]) else {
            return true;
        };
        is_autolearn_denylisted_exe(&p)
    }
}

/// Fail-closed check: returns `true` if `pid` is elevated (admin) or cannot be inspected.
fn is_target_elevated_or_unreadable(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    if pid == 0 {
        return true;
    }
    unsafe {
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if proc.is_null() {
            return true;
        }
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(proc, TOKEN_QUERY, &mut token) == 0 || token.is_null() {
            CloseHandle(proc);
            return true;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 1 };
        let mut returned = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        );
        CloseHandle(token);
        CloseHandle(proc);
        ok == 0 || elevation.TokenIsElevated != 0
    }
}

fn is_foreground_still_target(target: Target) -> bool {
    if target.window == 0 {
        return false;
    }
    let hwnd = target.window as HWND;
    if unsafe { GetForegroundWindow() } != hwnd {
        return false;
    }
    let mut pid = 0u32;
    let thread = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    thread == target.thread && pid == target.pid
}

fn read_uia_runtime_id(
    elem: &windows::Win32::UI::Accessibility::IUIAutomationElement,
) -> Option<Vec<i32>> {
    use windows::Win32::System::Com::SAFEARRAY;

    #[link(name = "oleaut32")]
    extern "system" {
        fn SafeArrayGetLBound(psa: *mut SAFEARRAY, n_dim: u32, pl_lbound: *mut i32) -> i32;
        fn SafeArrayGetUBound(psa: *mut SAFEARRAY, n_dim: u32, pl_ubound: *mut i32) -> i32;
        fn SafeArrayAccessData(psa: *mut SAFEARRAY, ppv_data: *mut *mut c_void) -> i32;
        fn SafeArrayUnaccessData(psa: *mut SAFEARRAY) -> i32;
        fn SafeArrayDestroy(psa: *mut SAFEARRAY) -> i32;
    }

    struct SafeArrayGuard(*mut SAFEARRAY);
    impl Drop for SafeArrayGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = SafeArrayDestroy(self.0);
                }
            }
        }
    }

    struct SafeArrayAccessGuard(*mut SAFEARRAY);
    impl Drop for SafeArrayAccessGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = SafeArrayUnaccessData(self.0);
                }
            }
        }
    }

    let psa = unsafe { elem.GetRuntimeId() }.ok()?;
    if psa.is_null() {
        return None;
    }
    let _destroy_guard = SafeArrayGuard(psa);
    unsafe {
        if (*psa).cDims != 1 || (*psa).cbElements != std::mem::size_of::<i32>() as u32 {
            return None;
        }
        let mut lbound = 0i32;
        let mut ubound = -1i32;
        if SafeArrayGetLBound(psa, 1, &mut lbound) < 0
            || SafeArrayGetUBound(psa, 1, &mut ubound) < 0
        {
            return None;
        }
        let count = ubound.checked_sub(lbound).and_then(|d| d.checked_add(1))?;
        if count <= 0 || count > 1024 {
            return None;
        }
        let mut data: *mut c_void = null_mut();
        if SafeArrayAccessData(psa, &mut data) < 0 || data.is_null() {
            return None;
        }
        let _access_guard = SafeArrayAccessGuard(psa);
        let slice = std::slice::from_raw_parts(data.cast::<i32>(), count as usize);
        Some(slice.to_vec())
    }
}

enum UiaProbeResult {
    Text(String),
    Empty,
    Abort,
}

fn open_verified_focused_uia(
    target: Target,
) -> Option<(
    windows::Win32::UI::Accessibility::IUIAutomationElement,
    Vec<i32>,
)> {
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};

    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let _com = ComGuard(hr.is_ok());

    let uia: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let elem = unsafe { uia.GetFocusedElement() }.ok()?;

    // Strictly abort on password controls (or when password status cannot be verified).
    if unsafe { elem.CurrentIsPassword() }.map_or(true, |b| b.as_bool()) {
        return None;
    }

    // Fail closed if CurrentProcessId() errors, is <= 0, belongs to an unrelated process,
    // or belongs to a denylisted credential/password/remote process.
    let elem_pid = unsafe { elem.CurrentProcessId() }.ok()?;
    if elem_pid <= 0 {
        return None;
    }
    let elem_pid = elem_pid as u32;
    if elem_pid != target.pid && elem_pid != target.focus_pid {
        return None;
    }
    if is_pid_autolearn_denylisted(elem_pid) {
        return None;
    }

    let runtime_id = read_uia_runtime_id(&elem)?;
    Some((elem, runtime_id))
}

fn probe_focused_uia_runtime_id(target: Target) -> Option<Vec<i32>> {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let _com = ComGuard(hr.is_ok());
    open_verified_focused_uia(target).map(|(_, runtime_id)| runtime_id)
}

/// Read-only Windows UI Automation text probe on the currently focused element.
/// Fail-closed: returns `UiaProbeResult::Abort` if `CurrentIsPassword` is true or errors,
/// if `CurrentProcessId` fails / mismatches / is denylisted, or if `RuntimeId` mismatches
/// `expected_runtime_id`.
fn read_focused_uia_probe(target: Target, expected_runtime_id: &[i32]) -> UiaProbeResult {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    use windows::Win32::UI::Accessibility::{
        IUIAutomationTextPattern, IUIAutomationValuePattern, TextPatternRangeEndpoint_End,
        TextPatternRangeEndpoint_Start, TextUnit_Character, UIA_TextPatternId,
        UIA_ValuePatternId,
    };

    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let _com = ComGuard(hr.is_ok());

    let Some((elem, runtime_id)) = open_verified_focused_uia(target) else {
        return UiaProbeResult::Abort;
    };
    if runtime_id != expected_runtime_id {
        return UiaProbeResult::Abort;
    }

    const MAX_UIA_VALUE_UTF16: usize = 65_536;
    const MAX_UIA_TEXT_CHARS: usize = 16_384;
    const TEXT_PATTERN_CARET_CONTEXT_CHARS: i32 = 2048;

    // Anchor IUIAutomationTextPattern reads around GetSelection() rather than DocumentRange().
    if let Ok(txt_pat) =
        unsafe { elem.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) }
    {
        if let Ok(sel_arr) = unsafe { txt_pat.GetSelection() } {
            if let Ok(len) = unsafe { sel_arr.Length() } {
                if len > 0 {
                    if let Ok(sel) = unsafe { sel_arr.GetElement(0) } {
                        if let Ok(window_range) = unsafe { sel.Clone() } {
                            let _ = unsafe {
                                window_range.MoveEndpointByUnit(
                                    TextPatternRangeEndpoint_Start,
                                    TextUnit_Character,
                                    -TEXT_PATTERN_CARET_CONTEXT_CHARS,
                                )
                            };
                            let _ = unsafe {
                                window_range.MoveEndpointByUnit(
                                    TextPatternRangeEndpoint_End,
                                    TextUnit_Character,
                                    TEXT_PATTERN_CARET_CONTEXT_CHARS,
                                )
                            };
                            if let Ok(bstr) = unsafe { window_range.GetText(4096) } {
                                let s = bstr.to_string();
                                if !s.trim().is_empty() {
                                    return UiaProbeResult::Text(s);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Fall back cleanly to ValuePattern (respecting length & password guards).
    if let Ok(val_pat) =
        unsafe { elem.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId) }
    {
        if let Ok(bstr) = unsafe { val_pat.CurrentValue() } {
            if bstr.len() <= MAX_UIA_VALUE_UTF16 {
                let s = bstr.to_string();
                if !s.trim().is_empty() {
                    let bounded = if s.chars().count() > MAX_UIA_TEXT_CHARS {
                        let skip = s.chars().count() - MAX_UIA_TEXT_CHARS;
                        s.chars().skip(skip).collect()
                    } else {
                        s
                    };
                    return UiaProbeResult::Text(bounded);
                }
            }
        }
    }

    UiaProbeResult::Empty
}

/// Extracts a bounded slice from `field_text` aligned around `pasted` so post-paste
/// edit diffing works cleanly even inside multi-paragraph editors in `O(N)` time.
#[cfg(test)]
fn extract_relevant_edit_window(pasted: &str, field_text: &str) -> Option<String> {
    extract_relevant_edit_window_with(pasted, field_text, false)
}

fn extract_relevant_edit_window_with(
    pasted: &str,
    field_text: &str,
    exact_runtime_id: bool,
) -> Option<String> {
    use std::collections::{HashMap, HashSet};

    const MAX_PASTED_WORDS: usize = 160;
    const MAX_FIELD_WORDS: usize = 2_000;

    let pasted_trim = pasted.trim();
    let field_trim = field_text.trim();
    if pasted_trim.is_empty() || field_trim.is_empty() || pasted_trim == field_trim {
        return None;
    }

    let pasted_words: Vec<&str> = pasted_trim.split_whitespace().collect();
    if pasted_words.is_empty() || pasted_words.len() > MAX_PASTED_WORDS {
        return None;
    }
    let field_words: Vec<&str> = field_trim.split_whitespace().take(MAX_FIELD_WORDS).collect();
    if field_words.is_empty() {
        return None;
    }

    let normalize_word = |w: &str| -> String {
        w.trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase()
    };

    let pasted_lower: Vec<String> = pasted_words
        .iter()
        .map(|w| normalize_word(w))
        .filter(|w| !w.is_empty())
        .collect();
    if pasted_lower.is_empty() {
        return None;
    }
    let field_lower: Vec<String> = field_words.iter().map(|w| normalize_word(w)).collect();

    if pasted_lower.len() < 2 {
        if exact_runtime_id
            && field_trim.chars().count() <= 4_000
            && field_lower.len() <= 2
        {
            return Some(field_trim.to_owned());
        }
        return None;
    }

    let pasted_non_stop: HashSet<&str> = pasted_lower
        .iter()
        .map(String::as_str)
        .filter(|w| !crate::formatting::is_english_stopword(w))
        .collect();
    if pasted_non_stop.is_empty() {
        return None;
    }

    if field_trim.chars().count() <= 4_000
        && field_words.len() <= MAX_PASTED_WORDS
        && field_words.len() <= pasted_words.len().saturating_add(6)
    {
        let has_shared_non_stop = field_lower
            .iter()
            .any(|fw| !fw.is_empty() && pasted_non_stop.contains(fw.as_str()));
        return has_shared_non_stop.then(|| field_trim.to_owned());
    }

    // O(N) sliding-window multiset overlap to locate the best-matching span without O(N * M^2) scans.
    let mut target_counts: HashMap<&str, usize> = HashMap::with_capacity(pasted_lower.len());
    for w in &pasted_lower {
        *target_counts.entry(w.as_str()).or_insert(0) += 1;
    }

    let win_len = pasted_words.len().min(field_words.len());
    let mut win_counts: HashMap<&str, usize> = HashMap::with_capacity(win_len);
    let mut overlap = 0usize;
    for w in &field_lower[..win_len] {
        if let Some(&target_n) = target_counts.get(w.as_str()) {
            let entry = win_counts.entry(w.as_str()).or_insert(0);
            if *entry < target_n {
                overlap += 1;
            }
            *entry += 1;
        }
    }

    let mut best_overlap = overlap;
    let mut best_starts: Vec<usize> = if overlap > 0 { vec![0] } else { Vec::new() };

    let max_start = field_words.len().saturating_sub(win_len);
    for start in 1..=max_start {
        let out_w = field_lower[start - 1].as_str();
        if let Some(&target_n) = target_counts.get(out_w) {
            if let Some(entry) = win_counts.get_mut(out_w) {
                if *entry <= target_n {
                    overlap = overlap.saturating_sub(1);
                }
                *entry -= 1;
            }
        }
        let in_w = field_lower[start + win_len - 1].as_str();
        if let Some(&target_n) = target_counts.get(in_w) {
            let entry = win_counts.entry(in_w).or_insert(0);
            if *entry < target_n {
                overlap += 1;
            }
            *entry += 1;
        }
        if overlap > best_overlap {
            best_overlap = overlap;
            best_starts.clear();
            best_starts.push(start);
        } else if overlap == best_overlap && overlap > 0 && best_starts.len() < 16 {
            best_starts.push(start);
        }
    }

    // Require meaningful token overlap so we never diff unrelated paragraphs.
    let min_required = if pasted_lower.len() <= 2 {
        1
    } else {
        pasted_lower.len().div_ceil(2)
    };
    if best_overlap < min_required || best_starts.is_empty() {
        return None;
    }

    // Break ties among the small set of max-overlap starts using positional word alignment.
    let best_start = best_starts
        .into_iter()
        .max_by_key(|&start| {
            pasted_lower
                .iter()
                .enumerate()
                .filter(|(offset, pw)| field_lower.get(start + *offset) == Some(pw))
                .count()
        })
        .unwrap_or(0);

    let end_idx = (best_start + win_len).min(field_words.len());
    let has_shared_non_stop = field_lower[best_start..end_idx]
        .iter()
        .any(|fw| !fw.is_empty() && pasted_non_stop.contains(fw.as_str()));
    if !has_shared_non_stop {
        return None;
    }

    let slice = field_words[best_start..end_idx].join(" ");
    if slice.trim() == pasted_trim || slice.chars().count() > 4_000 {
        return None;
    }
    Some(slice)
}

/// Opt-in, strictly read-only Windows UI Automation post-paste edit observer.
///
/// After a confirmed paste into an external non-elevated, non-password window, captures
/// the focused element's `RuntimeId` at paste time and spawns a short-lived background thread
/// that probes the focused UIA element at `t + 6s` and `t + 12s`, aborts immediately if focus,
/// process, password state, or `RuntimeId` changes, and invokes `on_candidates` with any
/// `dictionary::extract_edit_candidates` matches.
pub fn spawn_post_paste_edit_observer<F>(
    target: Target,
    pasted_text: String,
    existing_entries: Vec<crate::dictionary::DictionaryEntry>,
    on_candidates: F,
) where
    F: FnOnce(Vec<(String, String)>) + Send + 'static,
{
    use std::sync::atomic::Ordering;

    if target.window == 0
        || target.is_ours()
        || pasted_text.trim().is_empty()
        || pasted_text.chars().count() > 4_000
    {
        return;
    }

    if !is_foreground_still_target(target)
        || is_target_elevated_or_unreadable(target.pid)
        || (target.focus_pid != 0
            && target.focus_pid != target.pid
            && is_target_elevated_or_unreadable(target.focus_pid))
        || is_pid_autolearn_denylisted(target.pid)
        || (target.focus_pid != 0
            && target.focus_pid != target.pid
            && is_pid_autolearn_denylisted(target.focus_pid))
    {
        return;
    }

    let Some(initial_runtime_id) = probe_focused_uia_runtime_id(target) else {
        return;
    };

    let my_gen = OBSERVER_GEN.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    let _ = std::thread::Builder::new()
        .name("uia-edit-observer".into())
        .spawn(move || {
            let wait_until = |deadline: Instant| -> bool {
                while Instant::now() < deadline {
                    if OBSERVER_GEN.load(Ordering::Acquire) != my_gen
                        || !is_foreground_still_target(target)
                    {
                        return false;
                    }
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    std::thread::sleep(remaining.min(Duration::from_millis(250)));
                }
                OBSERVER_GEN.load(Ordering::Acquire) == my_gen
                    && is_foreground_still_target(target)
            };

            let start = Instant::now();
            if !wait_until(start + Duration::from_secs(6)) {
                return;
            }
            let cands_6s = match read_focused_uia_probe(target, &initial_runtime_id) {
                UiaProbeResult::Abort => return,
                UiaProbeResult::Empty => Vec::new(),
                UiaProbeResult::Text(field) => {
                    extract_relevant_edit_window_with(&pasted_text, &field, true)
                        .map(|win| {
                            crate::dictionary::extract_edit_candidates(
                                &pasted_text,
                                &win,
                                &existing_entries,
                            )
                        })
                        .unwrap_or_default()
                }
            };

            if !wait_until(start + Duration::from_secs(12)) {
                if OBSERVER_GEN.load(Ordering::Acquire) == my_gen && !cands_6s.is_empty() {
                    on_candidates(cands_6s);
                }
                return;
            }
            let cands_12s = match read_focused_uia_probe(target, &initial_runtime_id) {
                UiaProbeResult::Abort => {
                    if OBSERVER_GEN.load(Ordering::Acquire) == my_gen && !cands_6s.is_empty() {
                        on_candidates(cands_6s);
                    }
                    return;
                }
                UiaProbeResult::Empty => Vec::new(),
                UiaProbeResult::Text(field) => {
                    extract_relevant_edit_window_with(&pasted_text, &field, true)
                        .map(|win| {
                            crate::dictionary::extract_edit_candidates(
                                &pasted_text,
                                &win,
                                &existing_entries,
                            )
                        })
                        .unwrap_or_default()
                }
            };

            let best = if !cands_12s.is_empty() {
                cands_12s
            } else {
                cands_6s
            };
            if !best.is_empty() {
                on_candidates(best);
            }
        });
}

pub(crate) fn shutdown() {
    {
        let _tx_guard = TRANSACTION_LOCK.lock().unwrap();
        let owner_hwnd = OWNER
            .lock()
            .unwrap()
            .as_ref()
            .map(|s| s.hwnd as HWND)
            .filter(|h| !h.is_null());
        if let Some(mr) = MANUAL_RESTORE.lock().unwrap().take() {
            clear_manual_active();
            if let Some(hwnd) = owner_hwnd {
                unsafe { KillTimer(hwnd, TIMER_MANUAL_RESTORE) };
                if let Some(_clip) = OpenClip::acquire(hwnd) {
                    if unsafe { GetClipboardOwner() } == hwnd
                        && unsafe { GetClipboardSequenceNumber() } == mr.sequence
                    {
                        let _ = write_snapshot_open_clipboard(&mr.saved);
                    }
                }
            }
        }
        if let Some(item) = PENDING.lock().unwrap().take() {
            if let Some(hwnd) = owner_hwnd {
                if let Some(_clip) = OpenClip::acquire(hwnd) {
                    let current_owner = unsafe { GetClipboardOwner() };
                    let current_seq = unsafe { GetClipboardSequenceNumber() };
                    let active_seq = active_sequence();
                    if is_pending_still_live(
                        &item,
                        Some(hwnd),
                        current_owner,
                        current_seq,
                        active_seq,
                    ) {
                        let _ = write_snapshot_open_clipboard(&item.saved);
                        *ACTIVE.lock().unwrap() = None;
                    }
                }
            }
        }
    }
    OWNER_HWND.store(0, std::sync::atomic::Ordering::Release);
    MANUAL_PRE_RENDERED.store(false, std::sync::atomic::Ordering::Release);
    let state = OWNER.lock().unwrap().take();
    if let Some(mut state) = state {
        if state.hwnd != 0 {
            unsafe { PostMessageW(state.hwnd as HWND, WM_CLOSE, 0, 0) };
        }
        if let Some(handle) = state.thread.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chromium_keeps_plain_and_rich_formats_available_after_first_read() {
        for html in [false, true] {
            assert!(receipt_settle("Chrome_WidgetWin_1", html) >= Duration::from_millis(120));
        }
        assert_eq!(receipt_settle("Notepad", false), Duration::ZERO);
        assert_eq!(receipt_settle("OpusApp", true), MULTI_FORMAT_SETTLE);
    }


    #[test]
    fn smart_paste_retries_only_before_staging_and_stops_on_focus_loss() {
        let mut attempts = 0;
        let mut waits = Vec::new();
        let acquired = acquire_for_paste(
            || { attempts += 1; (attempts == 10).then_some(()) },
            || Ok(()), |ms| waits.push(ms),
        ).unwrap();
        assert!(acquired.is_some());
        assert_eq!(attempts, 10);
        assert!(waits.iter().sum::<u64>() <= 250);
        let mut checks = 0;
        let mut attempts = 0;
        let lost = acquire_for_paste(
            || { attempts += 1; None::<()> },
            || { checks += 1; if checks == 2 { Err("Focus changed".into()) } else { Ok(()) } },
            |_| {},
        );
        assert!(lost.is_err());
        assert_eq!(attempts, 2);
        assert_eq!(acquire_for_paste(|| Some(1), || Ok(()), |_| panic!("fast path slept")).unwrap(), Some(1));
        assert_eq!(acquire_for_paste(|| None::<()>, || Ok(()), |_| {}).unwrap(), None);
    }

    #[test]
    fn reader_attribution_handles_arboard_electron_webview2_uwp_and_blocks_foreign_sniffers() {
        // Before Ctrl+V is injected, no reader is attributed as our paste receipt.
        assert!(!should_attribute_reader(false, true, 0, 0, 100, 100, 500));
        assert!(!should_attribute_reader(false, false, 100, 500, 100, 100, 500));
        // After Ctrl+V: arboard / egui-winit uses OpenClipboard(NULL).
        assert!(should_attribute_reader(true, true, 0, 0, 100, 100, 500));
        // Electron / Chromium / Antigravity / VS Code matches target PID.
        assert!(should_attribute_reader(true, false, 100, 999, 100, 100, 500));
        // WebView2 (msedgewebview2.exe) or UWP child opens clipboard from its own HWND_MESSAGE
        // window whose PID equals `focus_pid` (distinct from host `target_pid` and `target_window`).
        assert!(should_attribute_reader(true, false, 200, 777, 100, 200, 500));
        // Hosted child HWND under target root window matches root HWND.
        assert!(should_attribute_reader(true, false, 300, 500, 100, 200, 500));
        // Unrelated background clipboard manager HWND is rejected.
        assert!(!should_attribute_reader(true, false, 999, 888, 100, 200, 500));
    }

    #[test]
    fn snapshot_preserves_windows_privacy_markers_and_skips_ole_internals() {
        for privacy in [
            "CanIncludeInClipboardHistory",
            "CanUploadToCloudClipboard",
            "ExcludeClipboardContentFromMonitorProcessing",
        ] {
            assert!(
                !should_skip_registered_format(privacy),
                "Privacy marker {privacy} must be preserved on restore so password managers stay protected"
            );
        }
        assert!(should_skip_registered_format("Ole Private Data"));
        assert!(should_skip_registered_format("DataObject"));
        assert!(!should_skip_registered_format("HTML Format"));
        assert!(!should_skip_registered_format("Rich Text Format"));
    }

    #[test]
    fn active_payload_normalizes_line_endings_and_encodes_utf16_and_ansi() {
        let target = Target::fixture();
        let active = build_active("Line 1\nLine 2\r\nLine 3", target);
        let expected_units: Vec<u16> = "Line 1\r\nLine 2\r\nLine 3\0".encode_utf16().collect();
        let expected_bytes: Vec<u8> = expected_units.iter().flat_map(|u| u.to_le_bytes()).collect();
        assert_eq!(active.utf16, expected_bytes);
        assert_eq!(active.ansi.last(), Some(&0));
        assert_eq!(active.oem.last(), Some(&0));
    }

    #[test]
    fn safe_format_filter_excludes_gdi_bitmap_and_metafile_handles() {
        for safe in [CF_TEXT, CF_OEMTEXT, CF_DIB, CF_UNICODETEXT, CF_HDROP, CF_LOCALE, CF_DIBV5] {
            assert!(is_safe_standard_format(safe));
        }
        assert!(!is_safe_standard_format(CF_BITMAP));
        assert!(!is_safe_standard_format(3)); // CF_METAFILEPICT
        assert!(!is_safe_standard_format(14)); // CF_ENHMETAFILE
    }

    static TEST_PENDING_SERIAL: Mutex<()> = Mutex::new(());

    #[test]
    fn restore_after_command_preserves_snapshot_in_pending_on_acquire_or_write_failure() {
        let _serial = TEST_PENDING_SERIAL.lock().unwrap();
        struct PendingReset;
        impl Drop for PendingReset {
            fn drop(&mut self) {
                *PENDING.lock().unwrap() = None;
            }
        }
        let _reset = PendingReset;
        *PENDING.lock().unwrap() = None;

        let saved: Snapshot = vec![(CF_UNICODETEXT, vec![b'H', 0, b'i', 0, 0, 0])];

        // 1. OpenClip::acquire failure persists snapshot in PENDING and returns Err.
        let acquire_err = restore_after_command_with(
            Some(CommandClipboardSnapshot { saved: saved.clone() }),
            Some(42),
            || Err::<(), &'static str>("Clipboard is busy"),
            |_| panic!("write_snapshot must not run when acquire fails"),
            || 42,
            || true,
        );
        assert!(acquire_err.is_err());
        {
            let guard = PENDING.lock().unwrap();
            let pending = guard.as_ref().expect("snapshot must be saved in PENDING on acquire failure");
            assert_eq!(pending.saved, saved);
            assert_eq!(pending.delivery_seq, 42);
            assert!(!pending.require_owner);
        }
        *PENDING.lock().unwrap() = None;

        // 2. write_snapshot failure persists snapshot in PENDING with post-failure seq and returns Err.
        let write_err = restore_after_command_with(
            Some(CommandClipboardSnapshot { saved: saved.clone() }),
            Some(42),
            || Ok(()),
            |_| Err(WriteSnapshotError::after_empty("Cannot restore clipboard format.")),
            || 42,
            || true,
        );
        assert!(write_err.is_err());
        {
            let guard = PENDING.lock().unwrap();
            let pending = guard.as_ref().expect("snapshot must be saved in PENDING on write failure");
            assert_eq!(pending.saved, saved);
            assert_eq!(pending.delivery_seq, 42);
            assert!(pending.require_owner);
        }
        *PENDING.lock().unwrap() = None;

        // 3. When a newer clipboard item replaced the clipboard, skip write and keep PENDING clear.
        let superseded = restore_after_command_with(
            Some(CommandClipboardSnapshot { saved: saved.clone() }),
            Some(42),
            || Ok(()),
            |_| panic!("must not clobber newer clipboard item"),
            || 43,
            || true,
        );
        assert!(superseded.is_ok());
        assert!(PENDING.lock().unwrap().is_none());

        // 4. Successful restore leaves PENDING clear and returns Ok.
        let ok = restore_after_command_with(
            Some(CommandClipboardSnapshot { saved }),
            Some(42),
            || Ok(()),
            |_| Ok(()),
            || 42,
            || true,
        );
        assert!(ok.is_ok());
        assert!(PENDING.lock().unwrap().is_none());
    }

    #[test]
    fn restore_after_command_records_post_close_seq_and_skips_empty_snapshot_pending() {
        use std::sync::atomic::{AtomicU32, Ordering as AtomicOrdering};
        use std::sync::Arc;

        let _serial = TEST_PENDING_SERIAL.lock().unwrap();
        struct PendingReset;
        impl Drop for PendingReset {
            fn drop(&mut self) {
                *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
        }
        let _reset = PendingReset;
        *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = None;

        // Guard simulating CloseClipboard synthesizing CF_TEXT/CF_OEMTEXT or a foreign copy bumping seq on drop.
        struct CloseBumpGuard(Arc<AtomicU32>);
        impl Drop for CloseBumpGuard {
            fn drop(&mut self) {
                self.0.fetch_add(1, AtomicOrdering::SeqCst);
            }
        }

        let seq = Arc::new(AtomicU32::new(50));
        let saved: Snapshot = vec![(CF_UNICODETEXT, vec![b'A', 0, 0, 0])];
        let seq_for_guard = Arc::clone(&seq);
        let seq_for_read = Arc::clone(&seq);

        // 1. after_empty while still owned by Draftr records post-close seq with require_owner = true.
        let err = restore_after_command_with(
            Some(CommandClipboardSnapshot { saved: saved.clone() }),
            Some(50),
            move || Ok(CloseBumpGuard(seq_for_guard)),
            |_| Err(WriteSnapshotError::after_empty("Cannot restore clipboard format.")),
            move || seq_for_read.load(AtomicOrdering::SeqCst),
            || true,
        )
        .unwrap_err();
        assert!(err.contains("Resolve clipboard recovery in Draftr."));
        let (recorded_saved, recorded_seq, require_owner) = {
            let guard = PENDING.lock().unwrap();
            let pending = guard.as_ref().expect("non-empty snapshot must be recorded in PENDING");
            (pending.saved.clone(), pending.delivery_seq, pending.require_owner)
        };
        assert_eq!(recorded_saved, saved);
        assert_eq!(
            recorded_seq, 51,
            "delivery_seq must be sampled AFTER CloseClipboard drop bumps sequence when still owned"
        );
        assert!(require_owner);
        *PENDING.lock().unwrap() = None;

        // 2. before_empty with a foreign copy racing right after CloseClipboard records pre-drop seq (50),
        //    never adopting the foreign app's seq (51), so subsequent checks refuse to overwrite it.
        let seq_before = Arc::new(AtomicU32::new(50));
        let guard_seq_before = Arc::clone(&seq_before);
        let read_seq_before = Arc::clone(&seq_before);
        let err_before = restore_after_command_with(
            Some(CommandClipboardSnapshot { saved: saved.clone() }),
            Some(50),
            move || Ok(CloseBumpGuard(guard_seq_before)),
            |_| Err(WriteSnapshotError::before_empty("Cannot clear clipboard.")),
            move || read_seq_before.load(AtomicOrdering::SeqCst),
            || false,
        )
        .unwrap_err();
        assert!(err_before.contains("Resolve clipboard recovery in Draftr."));
        let mut pending_before = PENDING.lock().unwrap().take();
        let owner = 0x1234usize as HWND;
        let foreign_owner = 0x5678usize as HWND;
        assert_eq!(pending_before.as_ref().unwrap().delivery_seq, 50);
        assert!(!pending_before.as_ref().unwrap().require_owner);
        assert!(!is_pending_still_live(pending_before.as_ref().unwrap(), Some(owner), foreign_owner, 51, 0));
        assert_eq!(reconcile_pending_for_new_paste(&mut pending_before, owner, foreign_owner, 51, 0), None);

        // 3. after_empty where a foreign app steals ownership right after CloseClipboard records pre-drop seq
        //    with require_owner = true so neither Restore nor the next paste overwrites the foreign copy.
        let seq_stolen = Arc::new(AtomicU32::new(50));
        let guard_seq_stolen = Arc::clone(&seq_stolen);
        let read_seq_stolen = Arc::clone(&seq_stolen);
        let err_stolen = restore_after_command_with(
            Some(CommandClipboardSnapshot { saved }),
            Some(50),
            move || Ok(CloseBumpGuard(guard_seq_stolen)),
            |_| Err(WriteSnapshotError::after_empty("Cannot restore clipboard format.")),
            move || read_seq_stolen.load(AtomicOrdering::SeqCst),
            || false,
        )
        .unwrap_err();
        assert!(err_stolen.contains("Resolve clipboard recovery in Draftr."));
        let mut pending_stolen = PENDING.lock().unwrap().take();
        assert_eq!(pending_stolen.as_ref().unwrap().delivery_seq, 50);
        assert!(pending_stolen.as_ref().unwrap().require_owner);
        assert!(!is_pending_still_live(pending_stolen.as_ref().unwrap(), Some(owner), foreign_owner, 51, 51));
        assert_eq!(reconcile_pending_for_new_paste(&mut pending_stolen, owner, foreign_owner, 51, 51), None);

        // Empty snapshot on acquire failure must NOT populate PENDING or mention recovery.
        let empty_acq_err = restore_after_command_with(
            Some(CommandClipboardSnapshot { saved: Vec::new() }),
            Some(60),
            || Err::<(), &'static str>("Clipboard is busy"),
            |_| panic!("write_snapshot must not run"),
            || 60,
            || true,
        )
        .unwrap_err();
        assert_eq!(
            empty_acq_err,
            "Could not restore previous clipboard (Clipboard is busy)."
        );
        assert!(PENDING.lock().unwrap().is_none());

        // Empty snapshot on write failure must NOT populate PENDING or mention recovery.
        let empty_write_err = restore_after_command_with(
            Some(CommandClipboardSnapshot { saved: Vec::new() }),
            Some(60),
            || Ok(()),
            |_| Err(WriteSnapshotError::before_empty("Cannot clear clipboard.")),
            || 60,
            || true,
        )
        .unwrap_err();
        assert_eq!(
            empty_write_err,
            "Could not restore previous clipboard (Cannot clear clipboard.)."
        );
        assert!(PENDING.lock().unwrap().is_none());
    }

    #[test]
    fn manual_restore_trigger_guards_background_and_early_readers() {
        assert!(!should_trigger_manual_restore(false, 0, 100, true, true));
        assert!(!should_trigger_manual_restore(false, 200, 100, true, true));
        assert!(!should_trigger_manual_restore(true, 100, 100, true, true));
        // Passive foreground peeks or OpenClipboard(NULL) without a recent user paste gesture must NOT wipe staged text.
        assert!(!should_trigger_manual_restore(true, 0, 100, false, false));
        assert!(!should_trigger_manual_restore(true, 200, 100, true, false));
        // Background clipboard monitors (non-foreground PID) must not trigger even during a paste gesture.
        assert!(!should_trigger_manual_restore(true, 200, 100, false, true));
        // Real foreground reader or OpenClipboard(NULL) reader during a recent user paste gesture triggers restore.
        assert!(should_trigger_manual_restore(true, 0, 100, false, true));
        assert!(should_trigger_manual_restore(true, 200, 100, true, true));
    }

    #[test]
    fn is_recent_user_paste_requires_post_stage_gesture_within_window() {
        let staged = 1_000_000u64;
        assert!(!is_recent_user_paste(0, staged, staged + 500));
        assert!(!is_recent_user_paste(staged - 10, staged, staged + 500));
        assert!(!is_recent_user_paste(staged, staged, staged + 500));
        assert!(is_recent_user_paste(staged + 1, staged, staged + 500));
        assert!(is_recent_user_paste(
            staged + 100,
            staged,
            staged + 100 + USER_PASTE_GESTURE_WINDOW_US,
        ));
        assert!(!is_recent_user_paste(
            staged + 100,
            staged,
            staged + 100 + USER_PASTE_GESTURE_WINDOW_US + 1,
        ));
        // Clock monotonicity guard: now_us < last_paste_us must return false instead of panicking.
        assert!(!is_recent_user_paste(staged + 500, staged, staged + 400));
    }

    #[test]
    fn pre_rendered_manual_paste_arms_restore_on_subsequent_user_paste_gesture() {
        let _serial = TEST_PENDING_SERIAL.lock().unwrap();
        struct PreRenderReset;
        impl Drop for PreRenderReset {
            fn drop(&mut self) {
                *MANUAL_RESTORE.lock().unwrap_or_else(|e| e.into_inner()) = None;
                *ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = None;
                MANUAL_PRE_RENDERED.store(false, std::sync::atomic::Ordering::Release);
            }
        }
        let _reset = PreRenderReset;
        *MANUAL_RESTORE.lock().unwrap() = None;
        *ACTIVE.lock().unwrap() = None;
        MANUAL_PRE_RENDERED.store(false, std::sync::atomic::Ordering::Release);

        let staged_at_us = 1_000_000u64;
        let mut active = build_active_with_manual("staged text", Target::fixture(), true);
        active.staged_at_us = staged_at_us;
        *ACTIVE.lock().unwrap() = Some(active);
        *MANUAL_RESTORE.lock().unwrap() = Some(ManualRestore {
            saved: vec![(CF_UNICODETEXT, vec![b'O', 0, b'G', 0, 0, 0])],
            sequence: 55,
            rendered: false,
            retries: 3,
        });

        // 1. Not pre-rendered -> returns false.
        assert!(!arm_pre_rendered_manual_restore_if_ready(
            staged_at_us + 200,
            staged_at_us + 100
        ));

        // 2. Pre-rendered, but no post-stage user paste -> returns false and keeps flag armed.
        MANUAL_PRE_RENDERED.store(true, std::sync::atomic::Ordering::Release);
        assert!(!arm_pre_rendered_manual_restore_if_ready(
            staged_at_us + 200,
            staged_at_us
        ));
        assert!(MANUAL_PRE_RENDERED.load(std::sync::atomic::Ordering::Acquire));
        assert!(!MANUAL_RESTORE.lock().unwrap().as_ref().unwrap().rendered);

        // 3. Pre-rendered + recent post-stage user paste -> arms restore, resets retries, clears flag.
        assert!(arm_pre_rendered_manual_restore_if_ready(
            staged_at_us + 500,
            staged_at_us + 200
        ));
        assert!(!MANUAL_PRE_RENDERED.load(std::sync::atomic::Ordering::Acquire));
        {
            let mr_guard = MANUAL_RESTORE.lock().unwrap();
            let mr = mr_guard.as_ref().unwrap();
            assert!(mr.rendered);
            assert_eq!(mr.retries, 0);
        }

        // 4. Second call after already armed -> returns false.
        assert!(!arm_pre_rendered_manual_restore_if_ready(
            staged_at_us + 600,
            staged_at_us + 200
        ));
    }

    #[test]
    fn can_inject_paste_clipboard_allows_pre_paste_rendered_when_still_owner() {
        assert!(can_inject_paste_clipboard(true, 10, 10, false));
        assert!(can_inject_paste_clipboard(true, 11, 10, true));
        assert!(!can_inject_paste_clipboard(true, 11, 10, false));
        assert!(!can_inject_paste_clipboard(false, 10, 10, false));
        assert!(!can_inject_paste_clipboard(false, 11, 10, true));
    }

    #[test]
    fn stage_manual_paste_preserves_original_clipboard_and_handles_edge_cases() {
        let _serial = TEST_PENDING_SERIAL.lock().unwrap();
        struct ManualReset;
        impl Drop for ManualReset {
            fn drop(&mut self) {
                *MANUAL_RESTORE.lock().unwrap_or_else(|e| e.into_inner()) = None;
                *ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = None;
                *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = None;
                *LAST_SELF_RESTORE_SEQ.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
        }
        let _reset = ManualReset;
        *MANUAL_RESTORE.lock().unwrap() = None;
        *ACTIVE.lock().unwrap() = None;
        *PENDING.lock().unwrap() = None;
        *LAST_SELF_RESTORE_SEQ.lock().unwrap() = None;

        // 1. Disabled restore_clipboard refuses so caller can use plain copy.
        assert!(!stage_manual_paste_with(
            "hello",
            Some(10),
            false,
            || Some(()),
            || {},
            |_| false,
            || Ok(Vec::new()),
            || 10,
            |_, _| Ok(11),
        ));

        // 2. Changed sequence (user copied something new during dictation) refuses cleanly.
        assert!(!stage_manual_paste_with(
            "hello",
            Some(10),
            true,
            || Some(()),
            || {},
            |_| false,
            || panic!("must not snapshot when sequence changed"),
            || 11,
            |_, _| panic!("must not publish when sequence changed"),
        ));

        // 3. Exotic/unsnapshottable clipboard error refuses without publishing.
        assert!(!stage_manual_paste_with(
            "hello",
            Some(10),
            true,
            || Some(()),
            || {},
            |_| false,
            || Err(SnapshotError::Unsupported("Clipboard data exceeds restore limit.")),
            || 10,
            |_, _| panic!("must not publish when snapshot fails"),
        ));

        // 4. Self-restore sequence from aborted deliver() is accepted, stages text, and
        //    a second consecutive failed dictation carries forward the ORIGINAL snapshot.
        let original_snap: Snapshot = vec![(CF_UNICODETEXT, vec![b'O', 0, b'G', 0, 0, 0])];
        *LAST_SELF_RESTORE_SEQ.lock().unwrap() = Some(14);
        let snap_clone = original_snap.clone();
        assert!(stage_manual_paste_with(
            "first failed dictation",
            Some(10),
            true,
            || Some(()),
            || {},
            |_| false,
            move || Ok(snap_clone),
            || 14,
            |active, saved| {
                assert!(active.manual_restore);
                assert_eq!(saved.as_ref(), Some(&original_snap));
                *ACTIVE.lock().unwrap() = Some(active);
                Ok(20)
            },
        ));
        assert!(stage_manual_paste_with(
            "second failed dictation",
            Some(20),
            true,
            || Some(()),
            || {},
            |seq| seq == 20,
            || panic!("must carry forward original snapshot instead of re-snapshotting"),
            || 20,
            |active, saved| {
                assert!(active.manual_restore);
                assert_eq!(saved.as_ref(), Some(&original_snap));
                *ACTIVE.lock().unwrap() = Some(active);
                Ok(25)
            },
        ));

        // 5. After reader renders format, timer restores original snapshot cleanly,
        //    updates LAST_SELF_RESTORE_SEQ, and closes clipboard guard on drop.
        {
            let mut mr = MANUAL_RESTORE.lock().unwrap();
            mr.as_mut().unwrap().rendered = true;
        }
        let mut restored_bytes: Option<Snapshot> = None;
        let clip_closed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        struct TestClipGuard(std::sync::Arc<std::sync::atomic::AtomicBool>);
        impl Drop for TestClipGuard {
            fn drop(&mut self) {
                self.0.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        }
        let clip_closed_clone = std::sync::Arc::clone(&clip_closed);
        let action = finish_manual_restore_timer_with(
            |seq| seq == 25,
            || false,
            move || Some(TestClipGuard(clip_closed_clone)),
            |snap| {
                restored_bytes = Some(snap.to_vec());
                Ok(())
            },
            || {
                assert!(
                    clip_closed.load(std::sync::atomic::Ordering::SeqCst),
                    "clipboard must be closed before sampling seq_after_close"
                );
                26
            },
        );
        assert_eq!(action, 0);
        assert_eq!(restored_bytes.as_ref(), Some(&original_snap));
        assert!(MANUAL_RESTORE.lock().unwrap().is_none());
        assert!(ACTIVE.lock().unwrap().is_none());
        assert_eq!(*LAST_SELF_RESTORE_SEQ.lock().unwrap(), Some(26));

        // Overlapping dictation started at seq 20 (before WM_TIMER restored to 26) still stages cleanly.
        let snap_clone2 = original_snap.clone();
        assert!(stage_manual_paste_with(
            "overlapping dictation",
            Some(20),
            true,
            || Some(()),
            || {},
            |_| false,
            move || Ok(snap_clone2),
            || 26,
            |active, saved| {
                assert_eq!(saved.as_ref(), Some(&original_snap));
                *ACTIVE.lock().unwrap() = Some(active);
                Ok(27)
            },
        ));
        *MANUAL_RESTORE.lock().unwrap() = None;
        *ACTIVE.lock().unwrap() = None;

        // 5b. TOCTOU race: if ownership is lost after acquire(), clipboard guard still closes cleanly.
        *MANUAL_RESTORE.lock().unwrap() = Some(ManualRestore {
            saved: original_snap.clone(),
            sequence: 28,
            rendered: true,
            retries: 0,
        });
        let toctou_checks = std::cell::Cell::new(0u8);
        let toctou_closed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let toctou_closed_clone = std::sync::Arc::clone(&toctou_closed);
        let action = finish_manual_restore_timer_with(
            |_seq| {
                let n = toctou_checks.get();
                toctou_checks.set(n + 1);
                n == 0
            },
            || false,
            move || Some(TestClipGuard(toctou_closed_clone)),
            |_| panic!("must not write snapshot when ownership lost"),
            || panic!("seq_after_close must not be called when ownership lost"),
        );
        assert_eq!(action, 0);
        assert!(toctou_closed.load(std::sync::atomic::Ordering::SeqCst));
        assert!(MANUAL_RESTORE.lock().unwrap().is_none());
        assert!(ACTIVE.lock().unwrap().is_none());

        // 6. If user copied something else before timer fired, timer clears state without clobbering.
        *MANUAL_RESTORE.lock().unwrap() = Some(ManualRestore {
            saved: original_snap,
            sequence: 30,
            rendered: true,
            retries: 0,
        });
        let action = finish_manual_restore_timer_with(
            |_seq| false,
            || false,
            || -> Option<()> { panic!("must not open clipboard when no longer owner") },
            |_| panic!("must not overwrite newer clipboard"),
            || 31,
        );
        assert_eq!(action, 1);
        assert!(MANUAL_RESTORE.lock().unwrap().is_none());
    }

    #[test]
    fn snapshot_for_command_restores_staged_manual_clipboard_and_recovers_on_write_error() {
        use std::sync::atomic::{AtomicU32, Ordering as AtomicOrdering};
        use std::sync::Arc;

        let _serial = TEST_PENDING_SERIAL.lock().unwrap();
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                *MANUAL_RESTORE.lock().unwrap_or_else(|e| e.into_inner()) = None;
                *ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = None;
                *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = None;
                *LAST_SELF_RESTORE_SEQ.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
        }
        let _reset = Reset;
        *MANUAL_RESTORE.lock().unwrap() = None;
        *ACTIVE.lock().unwrap() = None;
        *PENDING.lock().unwrap() = None;
        *LAST_SELF_RESTORE_SEQ.lock().unwrap() = None;

        let prev: Snapshot = vec![(CF_UNICODETEXT, vec![b'P', 0, b'R', 0, 0, 0])];
        let dummy_target = Target { window: 0, pid: 0, focus_pid: 0, thread: 0, focus: 0 };

        // 1. restore_clipboard == true: restores `prev` onto the open clipboard before returning it.
        *ACTIVE.lock().unwrap() = Some(build_active_with_manual("staged", dummy_target, true));
        *MANUAL_RESTORE.lock().unwrap() = Some(ManualRestore {
            saved: prev.clone(),
            sequence: 40,
            rendered: false,
            retries: 0,
        });
        let mut wrote_prev = None;
        let res = snapshot_for_command_with(
            true,
            true,
            || Ok(()),
            || take_manual_restore_if_owned(|| {}, |s| s == 40),
            |snap| {
                wrote_prev = Some(snap.to_vec());
                Ok(())
            },
            || panic!("must not re-snapshot delayed formats"),
            || false,
            |_, _| panic!("must not record pending on success"),
            || 41,
        )
        .unwrap();
        assert_eq!(wrote_prev.as_ref(), Some(&prev));
        assert_eq!(res.map(|s| s.saved), Some(prev.clone()));
        assert!(MANUAL_RESTORE.lock().unwrap().is_none());
        assert!(ACTIVE.lock().unwrap().is_none());

        // 2. restore_clipboard == false with staged manual restore: still restores `prev` and returns Ok(None).
        *ACTIVE.lock().unwrap() = Some(build_active_with_manual("staged", dummy_target, true));
        *MANUAL_RESTORE.lock().unwrap() = Some(ManualRestore {
            saved: prev.clone(),
            sequence: 42,
            rendered: false,
            retries: 0,
        });
        let mut wrote_prev2 = None;
        let res2 = snapshot_for_command_with(
            false,
            true,
            || Ok(()),
            || take_manual_restore_if_owned(|| {}, |s| s == 42),
            |snap| {
                wrote_prev2 = Some(snap.to_vec());
                Ok(())
            },
            || panic!("must not snapshot when restore_clipboard == false"),
            || false,
            |_, _| panic!("must not record pending on success"),
            || 43,
        )
        .unwrap();
        assert_eq!(wrote_prev2.as_ref(), Some(&prev));
        assert!(res2.is_none());
        assert!(MANUAL_RESTORE.lock().unwrap().is_none());
        assert!(ACTIVE.lock().unwrap().is_none());

        // 3. If restoring `prev` fails, closes clipboard, records PENDING with post-close seq when emptied
        //    and pre-close seq when before_empty, and errors.
        struct CloseBump(Arc<AtomicU32>);
        impl Drop for CloseBump {
            fn drop(&mut self) {
                self.0.fetch_add(1, AtomicOrdering::SeqCst);
            }
        }
        let seq = Arc::new(AtomicU32::new(50));
        let seq_guard = Arc::clone(&seq);
        let seq_read = Arc::clone(&seq);
        *ACTIVE.lock().unwrap() = Some(build_active_with_manual("staged", dummy_target, true));
        *MANUAL_RESTORE.lock().unwrap() = Some(ManualRestore {
            saved: prev.clone(),
            sequence: 50,
            rendered: false,
            retries: 0,
        });
        let err = snapshot_for_command_with(
            true,
            true,
            move || Ok(CloseBump(seq_guard)),
            || take_manual_restore_if_owned(|| {}, |s| s == 50),
            |_| Err(WriteSnapshotError::after_empty("write failed")),
            || panic!("must not re-snapshot"),
            || false,
            record_pending,
            move || seq_read.load(AtomicOrdering::SeqCst),
        )
        .err()
        .unwrap();
        assert!(err.contains("Resolve clipboard recovery in Draftr."));
        {
            let pending = PENDING.lock().unwrap();
            let item = pending.as_ref().expect("prev must be preserved in PENDING");
            assert_eq!(item.saved, prev);
            assert_eq!(item.delivery_seq, 51);
        }
        *PENDING.lock().unwrap() = None;

        let seq_pre = Arc::new(AtomicU32::new(50));
        let seq_pre_guard = Arc::clone(&seq_pre);
        let seq_pre_read = Arc::clone(&seq_pre);
        *ACTIVE.lock().unwrap() = Some(build_active_with_manual("staged", dummy_target, true));
        *MANUAL_RESTORE.lock().unwrap() = Some(ManualRestore {
            saved: prev.clone(),
            sequence: 50,
            rendered: false,
            retries: 0,
        });
        let err_pre = snapshot_for_command_with(
            true,
            true,
            move || Ok(CloseBump(seq_pre_guard)),
            || take_manual_restore_if_owned(|| {}, |s| s == 50),
            |_| Err(WriteSnapshotError::before_empty("Cannot clear clipboard.")),
            || panic!("must not re-snapshot"),
            || false,
            record_pending,
            move || seq_pre_read.load(AtomicOrdering::SeqCst),
        )
        .err()
        .unwrap();
        assert!(err_pre.contains("Resolve clipboard recovery in Draftr."));
        let pending = PENDING.lock().unwrap();
        let item = pending.as_ref().expect("prev must be preserved in PENDING");
        assert_eq!(item.saved, prev);
        assert_eq!(item.delivery_seq, 50);
    }

    fn parse_cf_html_header(cf: &str) -> (usize, usize, usize, usize) {
        let mut start_html = None;
        let mut end_html = None;
        let mut start_frag = None;
        let mut end_frag = None;
        for line in cf.split("\r\n") {
            if let Some(v) = line.strip_prefix("StartHTML:") {
                start_html = v.parse().ok();
            } else if let Some(v) = line.strip_prefix("EndHTML:") {
                end_html = v.parse().ok();
            } else if let Some(v) = line.strip_prefix("StartFragment:") {
                start_frag = v.parse().ok();
            } else if let Some(v) = line.strip_prefix("EndFragment:") {
                end_frag = v.parse().ok();
            } else if line.starts_with("<html>") {
                break;
            }
        }
        (
            start_html.expect("StartHTML header"),
            end_html.expect("EndHTML header"),
            start_frag.expect("StartFragment header"),
            end_frag.expect("EndFragment header"),
        )
    }

    #[test]
    fn format_cf_html_computes_exact_utf8_byte_offsets_for_ascii_and_multibyte() {
        for fragment in [
            "",
            "<p>Hello <strong>world</strong>!</p>",
            "<p>Café résumé — 日本語テスト 🚀🎉 <a href=\"https://example.com\">link</a></p>",
            "<ul><li>Item 1 — naïve</li><li>Item 2 🧠</li></ul>",
        ] {
            let cf = format_cf_html(fragment);
            assert!(cf.starts_with("Version:0.9\r\n"));
            let (sh, eh, sf, ef) = parse_cf_html_header(&cf);
            let bytes = cf.as_bytes();
            assert_eq!(eh, bytes.len(), "EndHTML must equal total UTF-8 byte length");
            assert!(sh < sf && sf <= ef && ef < eh);
            let html_slice = std::str::from_utf8(&bytes[sh..eh]).unwrap();
            assert!(html_slice.starts_with("<html><body>\r\n<!--StartFragment-->"));
            assert!(html_slice.ends_with("<!--EndFragment-->\r\n</body></html>"));
            let frag_slice = std::str::from_utf8(&bytes[sf..ef]).unwrap();
            assert_eq!(frag_slice, fragment);
        }

        // Embedded NUL bytes are stripped while keeping offsets exact.
        let cleaned = format_cf_html("<p>hi\0there</p>");
        let (_, eh, sf, ef) = parse_cf_html_header(&cleaned);
        assert_eq!(eh, cleaned.len());
        assert_eq!(&cleaned[sf..ef], "<p>hithere</p>");
    }

    #[test]
    fn active_delivery_with_rich_html_serves_cf_html_alongside_unicode_text() {
        let target = Target::fixture();
        let active = build_active_full(
            "Bold text 🚀",
            Some("<p><strong>Bold</strong> text 🚀</p>"),
            target,
            false,
        );
        let (html_fmt, _) = active.html.as_ref().expect("CF_HTML format should be registered");
        assert!(*html_fmt >= 0xC000);
        let served = active.format_bytes(*html_fmt).expect("format_bytes serves CF_HTML");
        assert_eq!(served.last(), Some(&0), "CF_HTML clipboard payload must be NUL-terminated");
        let without_nul = std::str::from_utf8(&served[..served.len() - 1]).unwrap();
        let (_, eh, sf, ef) = parse_cf_html_header(without_nul);
        assert_eq!(eh, without_nul.len());
        assert_eq!(&without_nul[sf..ef], "<p><strong>Bold</strong> text 🚀</p>");
        assert!(active.format_bytes(CF_UNICODETEXT).is_some());
        assert!(active.format_bytes(CF_TEXT).is_some());
        assert!(active.format_bytes(CF_OEMTEXT).is_some());
    }

    #[test]
    fn post_paste_edit_window_aligns_inside_long_documents_and_feeds_dictionary_candidates() {
        // Unchanged text returns None.
        assert_eq!(extract_relevant_edit_window("hello world", "hello world"), None);

        // Short edited field returns the edited text and extracts proper-noun correction.
        let win = extract_relevant_edit_window(
            "I tried wispr today",
            "I tried Wispr today",
        )
        .expect("should detect edit");
        let cands = crate::dictionary::extract_edit_candidates("I tried wispr today", &win, &[]);
        assert_eq!(cands, vec![("wispr".to_owned(), "Wispr".to_owned())]);

        // Long multi-paragraph document locates only the pasted span.
        let mut long_doc = "Earlier paragraph with completely different context. ".repeat(40);
        long_doc.push_str("Please review the Parakeet model notes tomorrow. ");
        long_doc.push_str(&"Trailing signature text and footer details. ".repeat(30));
        let pasted = "Please review the parakeet model notes tomorrow.";
        let aligned = extract_relevant_edit_window(pasted, &long_doc)
            .expect("should locate aligned window inside long document");
        let cands = crate::dictionary::extract_edit_candidates(pasted, &aligned, &[]);
        assert_eq!(cands, vec![("parakeet".to_owned(), "Parakeet".to_owned())]);

        // Large 120-word dictation inside a 1,800-word editor aligns in O(N) without stalling.
        let filler_head = (0..800).map(|i| format!("head{i}")).collect::<Vec<_>>().join(" ");
        let filler_tail = (0..800).map(|i| format!("tail{i}")).collect::<Vec<_>>().join(" ");
        let body_orig: Vec<String> = (0..118)
            .map(|i| format!("word{i}"))
            .chain(std::iter::once("kubernetees".to_owned()))
            .chain(std::iter::once("deploy".to_owned()))
            .collect();
        let body_edit: Vec<String> = (0..118)
            .map(|i| format!("word{i}"))
            .chain(std::iter::once("Kubernetes".to_owned()))
            .chain(std::iter::once("deploy".to_owned()))
            .collect();
        let big_pasted = body_orig.join(" ");
        let big_doc = format!("{filler_head} {} {filler_tail}", body_edit.join(" "));
        let big_aligned = extract_relevant_edit_window(&big_pasted, &big_doc)
            .expect("should locate 120-word pasted span inside 1,800-word editor");
        let big_cands = crate::dictionary::extract_edit_candidates(&big_pasted, &big_aligned, &[]);
        assert_eq!(
            big_cands,
            vec![("kubernetees".to_owned(), "Kubernetes".to_owned())]
        );

        // Overlong pasted utterances (>160 words) bail out cleanly.
        let overlong_paste = "token ".repeat(200);
        assert_eq!(extract_relevant_edit_window(&overlong_paste, "edited token"), None);

        // Unrelated text returns None.
        assert_eq!(
            extract_relevant_edit_window(
                "ship the release tonight",
                "completely unrelated banana elephant giraffe"
            ),
            None
        );

        // Guardrails: own PID and empty text never spawn an observer or invoke callback.
        let called = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = std::sync::Arc::clone(&called);
        spawn_post_paste_edit_observer(Target::our_fixture(), "hello".into(), Vec::new(), move |_| {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        assert!(!called.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn reconcile_pending_for_new_paste_carries_untouched_and_clears_stale() {
        let owner = 0x1234usize as HWND;
        let foreign_owner = 0x5678usize as HWND;
        let original_snap: Snapshot = vec![(CF_UNICODETEXT, vec![b'O', 0, b'G', 0, 0, 0])];

        // 1. None stays None.
        let mut none_pending: Option<PendingRecovery> = None;
        assert_eq!(reconcile_pending_for_new_paste(&mut none_pending, owner, owner, 100, 0), None);
        assert!(none_pending.is_none());

        // 2. Stale sequence clears PENDING and returns None so new paste snapshots current clipboard.
        let mut stale_seq = Some(PendingRecovery {
            saved: original_snap.clone(),
            delivery_seq: 100,
            require_owner: true,
        });
        assert_eq!(reconcile_pending_for_new_paste(&mut stale_seq, owner, owner, 101, 0), None);
        assert!(stale_seq.is_none());

        // 3. Foreign owner with require_owner == true clears PENDING and returns None.
        let mut foreign = Some(PendingRecovery {
            saved: original_snap.clone(),
            delivery_seq: 100,
            require_owner: true,
        });
        assert_eq!(reconcile_pending_for_new_paste(&mut foreign, owner, foreign_owner, 100, 100), None);
        assert!(foreign.is_none());

        // 4. Unconfirmed still-owned dictation carries original snapshot forward and clears PENDING.
        let mut still_ours = Some(PendingRecovery {
            saved: original_snap.clone(),
            delivery_seq: 100,
            require_owner: true,
        });
        assert_eq!(
            reconcile_pending_for_new_paste(&mut still_ours, owner, owner, 100, 0),
            Some(original_snap.clone())
        );
        assert!(still_ours.is_none());

        // 5. Still-owned dictation where WM_RENDERFORMAT bumped active_seq carries forward.
        let mut bumped_ours = Some(PendingRecovery {
            saved: original_snap.clone(),
            delivery_seq: 100,
            require_owner: true,
        });
        assert_eq!(
            reconcile_pending_for_new_paste(&mut bumped_ours, owner, owner, 101, 101),
            Some(original_snap.clone())
        );
        assert!(bumped_ours.is_none());

        // 6. Command-mode recovery (require_owner == false) carries forward when seq matches delivery_seq,
        //    but does NOT match active_seq under a foreign owner.
        let mut cmd_live = Some(PendingRecovery {
            saved: original_snap.clone(),
            delivery_seq: 200,
            require_owner: false,
        });
        assert_eq!(
            reconcile_pending_for_new_paste(&mut cmd_live, owner, foreign_owner, 200, 0),
            Some(original_snap.clone())
        );
        assert!(cmd_live.is_none());

        let mut cmd_foreign_active = Some(PendingRecovery {
            saved: original_snap,
            delivery_seq: 200,
            require_owner: false,
        });
        assert_eq!(
            reconcile_pending_for_new_paste(&mut cmd_foreign_active, owner, foreign_owner, 201, 201),
            None
        );
        assert!(cmd_foreign_active.is_none());
    }

    #[test]
    fn should_defer_stale_clear_guards_active_and_open_owned_clipboard() {
        let owner = 0x1234usize as HWND;
        let foreign_owner = 0x5678usize as HWND;

        assert!(should_defer_stale_clear(Some(owner), owner, true, false));
        assert!(should_defer_stale_clear(Some(owner), owner, false, true));
        assert!(!should_defer_stale_clear(Some(owner), owner, false, false));
        assert!(!should_defer_stale_clear(Some(owner), foreign_owner, true, true));
        assert!(!should_defer_stale_clear(None, owner, true, true));
    }

    #[test]
    fn clear_stale_pending_locked_unblocks_stale_state_and_keeps_live_recovery() {
        let owner = 0x1234usize as HWND;
        let foreign_owner = 0x5678usize as HWND;
        let snap: Snapshot = vec![(CF_UNICODETEXT, vec![b'A', 0, 0, 0])];

        // 1. Live pending (matching delivery_seq and owner) is kept.
        let mut live = Some(PendingRecovery {
            saved: snap.clone(),
            delivery_seq: 50,
            require_owner: true,
        });
        assert!(clear_stale_pending_locked(&mut live, Some(owner), owner, 50, 0));
        assert!(live.is_some());

        // 2. Live pending where WM_RENDERFORMAT updated active_seq is kept.
        assert!(clear_stale_pending_locked(&mut live, Some(owner), owner, 51, 51));
        assert!(live.is_some());

        // 3. Stale pending (sequence changed beyond delivery_seq & active_seq) is cleared automatically.
        assert!(!clear_stale_pending_locked(&mut live, Some(owner), owner, 52, 51));
        assert!(live.is_none());

        // 4. Stale pending (foreign owner took clipboard) is cleared automatically.
        let mut foreign = Some(PendingRecovery {
            saved: snap,
            delivery_seq: 60,
            require_owner: true,
        });
        assert!(!clear_stale_pending_locked(&mut foreign, Some(owner), foreign_owner, 60, 60));
        assert!(foreign.is_none());

        // 5. Foreign clipboard sequence must never poison LAST_SELF_RESTORE_SEQ and get clobbered by stage_manual_paste_with.
        let _serial = TEST_PENDING_SERIAL.lock().unwrap();
        *LAST_SELF_RESTORE_SEQ.lock().unwrap() = None;
        let staged = stage_manual_paste_with(
            "dictated text",
            Some(10),
            true,
            || Some(()),
            || {},
            |_| false,
            || panic!("must not snapshot when foreign app changed clipboard sequence"),
            || 77, // Foreign app already bumped sequence from 10 -> 77
            |_, _| panic!("must not overwrite foreign clipboard when LAST_SELF_RESTORE_SEQ is None"),
        );
        assert!(!staged);
    }

    #[test]
    fn failed_restore_state_prevents_wedged_active_after_empty_clipboard() {
        let owner = 0x1234usize as HWND;
        let foreign_owner = 0x5678usize as HWND;
        let snap: Snapshot = vec![(CF_UNICODETEXT, vec![b'O', 0, b'K', 0, 0, 0])];

        // Post-EmptyClipboard write failure while still owned clears ACTIVE (keep_active = false)
        // and updates recovery_seq to post_close_seq (102), so Restore & next paste recover cleanly.
        let (keep_active, recovery_seq) = failed_restore_state(true, 100, 102, true);
        assert!(!keep_active);
        assert_eq!(recovery_seq, 102);
        assert!(!should_defer_stale_clear(Some(owner), owner, keep_active, false));

        let mut pending = Some(PendingRecovery {
            saved: snap.clone(),
            delivery_seq: recovery_seq,
            require_owner: true,
        });
        assert!(is_pending_still_live(pending.as_ref().unwrap(), Some(owner), owner, 102, 0));
        // Foreign copy afterwards clears recovery cleanly instead of staying wedged.
        assert!(!clear_stale_pending_locked(&mut pending, Some(owner), foreign_owner, 103, 0));
        assert!(pending.is_none());

        // Post-EmptyClipboard failure when a foreign app took ownership before close keeps pre-close seq.
        let (keep_active_stolen, seq_stolen) = failed_restore_state(true, 100, 103, false);
        assert!(!keep_active_stolen);
        assert_eq!(seq_stolen, 100);

        // Pre-EmptyClipboard failure (alloc failure / EmptyClipboard failed) keeps ACTIVE and expected_seq.
        let (keep_active_pre, seq_pre) = failed_restore_state(false, 100, 102, true);
        assert!(keep_active_pre);
        assert_eq!(seq_pre, 100);
        let item_pre = PendingRecovery {
            saved: snap,
            delivery_seq: seq_pre,
            require_owner: true,
        };
        assert!(is_pending_still_live(&item_pre, Some(owner), owner, 100, 100));
    }

    #[test]
    fn foreign_privacy_markers_fail_closed_and_allow_explicit_opt_in() {
        // Unconditional exclusion markers fail closed even on NULL/0-byte data handles.
        assert!(classify_privacy_format("ExcludeClipboardContentFromMonitorProcessing", None));
        assert!(classify_privacy_format("ExcludeClipboardContentFromMonitorProcessing", Some(&[])));
        assert!(classify_privacy_format("Clipboard Viewer Ignore", None));

        // History / cloud flags only opt in when DWORD == 1; 0 or short/missing data fails closed.
        let zero = 0u32.to_le_bytes();
        let one = 1u32.to_le_bytes();
        assert!(classify_privacy_format("CanIncludeInClipboardHistory", None));
        assert!(classify_privacy_format("CanIncludeInClipboardHistory", Some(&[1, 0])));
        assert!(classify_privacy_format("CanIncludeInClipboardHistory", Some(&zero)));
        assert!(!classify_privacy_format("CanIncludeInClipboardHistory", Some(&one)));

        assert!(classify_privacy_format("CanUploadToCloudClipboard", None));
        assert!(classify_privacy_format("CanUploadToCloudClipboard", Some(&zero)));
        assert!(!classify_privacy_format("CanUploadToCloudClipboard", Some(&one)));

        // Non-privacy formats never block reads.
        assert!(!classify_privacy_format("CF_UNICODETEXT", None));
    }

    #[test]
    fn extract_utf16_text_strips_disallowed_controls_and_unicode_line_seps() {
        let raw = "Hello\x01\x07\x1B\x7F\u{0085}\tWorld\r\nNext\u{2028}Line\u{2029}End\0";
        let bytes: Vec<u8> = raw
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        assert_eq!(
            extract_utf16_text_from_snapshot(&[(CF_UNICODETEXT, bytes)]).as_deref(),
            Some("Hello\tWorld\r\nNextLineEnd")
        );
    }

    #[test]
    fn private_clipboard_marker_check_is_case_insensitive() {
        let zero = 0u32.to_le_bytes();
        let one = 1u32.to_le_bytes();
        assert!(classify_privacy_format("excludeclipboardcontentfrommonitorprocessing", None));
        assert!(classify_privacy_format("CLIPBOARD VIEWER IGNORE", None));
        assert!(classify_privacy_format("canincludeinclipboardhistory", Some(&zero)));
        assert!(!classify_privacy_format("canincludeinclipboardhistory", Some(&one)));
        assert!(classify_privacy_format("CANUPLOADTOCLOUDCLIPBOARD", None));
        assert!(!classify_privacy_format("CANUPLOADTOCLOUDCLIPBOARD", Some(&one)));
        assert!(is_privacy_format_name("excludeclipboardcontentfrommonitorprocessing"));
        assert!(is_privacy_format_name("CLIPBOARD VIEWER IGNORE"));
        assert!(!is_privacy_format_name("HTML Format"));
    }

    #[test]
    fn autolearn_denylist_blocks_password_managers() {
        for blocked in [
            "1password.exe",
            r"C:\Program Files\1Password\app\8\1Password.exe",
            "Bitwarden.exe",
            "keepass.exe",
            "KeePassXC.exe",
            "dashlane.exe",
            "enpass.exe",
            "lastpass.exe",
            "nordpass.exe",
            "roboform.exe",
            "KeeperPasswordManager.exe",
            "keeper.exe",
            "ProtonPass.exe",
            "CredentialUIBroker.exe",
            "mstsc.exe",
            "1password",
            "keepassxc",
        ] {
            assert!(
                is_autolearn_denylisted_exe(blocked),
                "expected denylisted: {blocked}"
            );
        }
        for allowed in [
            "notepad.exe",
            r"C:\Users\dev\AppData\Local\Programs\Microsoft VS Code\Code.exe",
            "Slack.exe",
            "msedge.exe",
            "chrome.exe",
            "",
        ] {
            assert!(
                !is_autolearn_denylisted_exe(allowed),
                "unexpectedly denylisted: {allowed}"
            );
        }
        assert!(
            is_pid_autolearn_denylisted(0),
            "pid 0 must fail closed as unreadable/denylisted"
        );
        assert!(
            !is_pid_autolearn_denylisted(std::process::id()),
            "current non-denylisted process should not be denylisted"
        );
    }

    #[test]
    fn extract_relevant_edit_window_isolates_caret_window() {
        // Single-word paste is rejected without exact RuntimeId verification.
        assert_eq!(
            extract_relevant_edit_window("kubernetees", "Kubernetes"),
            None
        );
        // With verified RuntimeId match on a short field, single-word edit is accepted.
        assert_eq!(
            extract_relevant_edit_window_with("kubernetees", "Kubernetes", true).as_deref(),
            Some("Kubernetes")
        );

        // Stopword-only overlap is rejected even when pasted_lower.len() >= 2 and RuntimeId matches.
        assert_eq!(
            extract_relevant_edit_window_with("the and is", "the and was", true),
            None
        );
        assert_eq!(extract_relevant_edit_window("the cat", "the dog"), None);

        // Non-stopword shared token allows extracting the caret window.
        let win = extract_relevant_edit_window(
            "send the kubernetes draft",
            "the and of in to with for on. send the Kubernetes draft",
        )
        .expect("should isolate window sharing non-stopword tokens");
        assert!(win.contains("Kubernetes"));
    }

    #[test]
    fn stage_manual_paste_preserves_html() {
        let _serial = TEST_PENDING_SERIAL.lock().unwrap();
        struct ManualReset;
        impl Drop for ManualReset {
            fn drop(&mut self) {
                *MANUAL_RESTORE.lock().unwrap_or_else(|e| e.into_inner()) = None;
                *ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = None;
                *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = None;
                *LAST_SELF_RESTORE_SEQ.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
        }
        let _reset = ManualReset;
        *MANUAL_RESTORE.lock().unwrap() = None;
        *ACTIVE.lock().unwrap() = None;
        *PENDING.lock().unwrap() = None;
        *LAST_SELF_RESTORE_SEQ.lock().unwrap() = None;

        let original_snap: Snapshot = vec![(CF_UNICODETEXT, vec![b'O', 0, b'G', 0, 0, 0])];
        let snap_clone = original_snap.clone();
        assert!(stage_manual_paste_with_html_impl(
            "Bold text",
            Some("<p><strong>Bold</strong> text</p>"),
            Some(10),
            true,
            || Some(()),
            || {},
            |_| false,
            || None,
            move || Ok(snap_clone),
            || 10,
            |active, saved| {
                assert!(active.manual_restore);
                assert_eq!(saved.as_ref(), Some(&original_snap));
                let (html_fmt, _) = active
                    .html
                    .as_ref()
                    .expect("CF_HTML must be preserved on staged manual paste");
                let served = active.format_bytes(*html_fmt).expect("CF_HTML payload");
                assert_eq!(served.last(), Some(&0));
                let html_str = std::str::from_utf8(&served[..served.len() - 1]).unwrap();
                assert!(html_str.contains("<p><strong>Bold</strong> text</p>"));
                *ACTIVE.lock().unwrap() = Some(active);
                Ok(44)
            },
        ));
    }

    #[test]
    fn stage_manual_paste_reconciles_live_pending_and_carries_original_snapshot_forward() {
        let _serial = TEST_PENDING_SERIAL.lock().unwrap();
        struct ManualReset;
        impl Drop for ManualReset {
            fn drop(&mut self) {
                *MANUAL_RESTORE.lock().unwrap_or_else(|e| e.into_inner()) = None;
                *ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = None;
                *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = None;
                *LAST_SELF_RESTORE_SEQ.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
        }
        let _reset = ManualReset;
        *MANUAL_RESTORE.lock().unwrap() = None;
        *ACTIVE.lock().unwrap() = None;
        *LAST_SELF_RESTORE_SEQ.lock().unwrap() = None;

        let original_snap: Snapshot = vec![(CF_UNICODETEXT, vec![b'O', 0, b'G', 0, 0, 0])];
        *PENDING.lock().unwrap() = Some(PendingRecovery {
            saved: original_snap.clone(),
            delivery_seq: 42,
            require_owner: true,
        });

        let staged = stage_manual_paste_with(
            "fresh failed dictation",
            Some(42),
            true,
            || Some(()),
            || {},
            |_| false,
            || panic!("must carry forward live PENDING snapshot instead of re-snapshotting"),
            || 42,
            |active, saved| {
                assert!(active.manual_restore);
                assert_eq!(saved.as_ref(), Some(&original_snap));
                *ACTIVE.lock().unwrap() = Some(active);
                Ok(55)
            },
        );
        assert!(staged, "live PENDING recovery must reconcile and allow staging new dictation");
        assert!(PENDING.lock().unwrap().is_none());
        let mr = MANUAL_RESTORE.lock().unwrap();
        assert_eq!(mr.as_ref().map(|m| &m.saved), Some(&original_snap));
        assert_eq!(mr.as_ref().map(|m| m.sequence), Some(55));
    }
}
