//! Private, bounded driver for verifying Windows text compositions in two real editors.
use crate::{
    audio::Recorder,
    formatting::{prepare_dictation, strip_vocal_fillers},
    live_pipe::{local_absolute, App, Discovery, Focus, Op, Pipe, Reply, Target},
    speech::{DllEngine, Speech},
};
#[cfg(test)]
use crate::live_pipe::{frame, wide, MAX_TEXT_BYTES, PIPE_PREFIX, PIPE_TIMEOUT};
use std::{
    ffi::{OsStr, OsString},
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    ptr::null_mut,
    sync::{atomic::{AtomicBool, AtomicU32, Ordering}, mpsc::{self, Receiver, SyncSender, TryRecvError}, Arc},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    System::SystemInformation::GetSystemDirectoryW,
    UI::{
        Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, VK_F8, VK_F9},
        WindowsAndMessaging::{PeekMessageW, MSG, PM_REMOVE, WM_HOTKEY, WM_QUIT},
    },
};

const EXE_NAME: &str = "Draftr Live Input Trial.exe";
const SAMPLE_RATE: usize = 16_000;
const MAX_CAPTURE: Duration = Duration::from_secs(20);
const MAX_TRIAL: Duration = Duration::from_secs(300);
const MAX_STARTUP_WAIT: Duration = Duration::from_secs(40);
const MAX_FINAL_WAIT: Duration = Duration::from_secs(12);
const PREVIEW_INTERVAL: Duration = Duration::from_millis(550);
const CODEX_SAMPLE_DURATION: Duration = Duration::from_secs(9);


fn cleaned(raw: &str) -> String {
    let prepared = prepare_dictation(raw, "");
    if prepared.discarded {
        return String::new();
    }
    let local = prepared.local_fallback().unwrap_or(&prepared.corrected);
    strip_vocal_fillers(local, "", false).0.trim().to_owned()
}

#[derive(Clone, Copy)]
enum Entry {
    StandardMic,
    Replay,
    CodexMic,
}

impl Entry {
    fn begin(self, app: App) -> Option<Op> {
        match (self, app) {
            (Self::Replay | Self::CodexMic, App::Codex) => Some(Op::BeginAtKey),
            (Self::Replay | Self::StandardMic, App::Notepad) => Some(Op::Begin),
            _ => None,
        }
    }
}

fn replay_fixture(mut send: impl FnMut(Op, &str) -> Reply) -> Reply {
    let raw = "Let's meet Thursday. Scratch that, let's meet Friday at two.";
    let update = send(Op::Update, raw);
    if update != Reply::Applied {
        let _ = send(Op::Cancel, "");
        return update;
    }
    send(Op::Finalize, &cleaned(raw))
}


struct TrialLog {
    file: File,
    started: Instant,
    profile: PathBuf,
    recoveries: u32,
}

impl TrialLog {
    fn status(&mut self, status: &'static str, app: Option<App>) {
        let app = app.map_or("none", App::name);
        let elapsed_ms = self.started.elapsed().as_millis();
        let _ = writeln!(
            self.file,
            "status={status} app={app} elapsed_ms={elapsed_ms}"
        );
    }

    fn recover(&mut self, text: &str, app: App) {
        if text.trim().is_empty() {
            return;
        }
        self.recoveries += 1;
        let path = self
            .profile
            .join(format!("recovered-{}.txt", self.recoveries));
        let saved = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(path)
            .and_then(|mut file| file.write_all(text.as_bytes()));
        self.status(
            if saved.is_ok() {
                "draft_recovered"
            } else {
                "recovery_failed"
            },
            Some(app),
        );
    }
}

enum Control {
    Toggle(Option<Focus>, Instant),
    Replay(Option<Focus>, Instant),
}

#[derive(Clone, Copy)]
enum DecodeKind {
    Preview,
    Final,
}

struct DecodeResult {
    kind: DecodeKind,
    text: Result<String, String>,
}

struct Decoder {
    requests: SyncSender<(DecodeKind, Vec<f32>)>,
    results: Receiver<DecodeResult>,
    startup: Receiver<bool>,
}

impl Decoder {
    fn spawn(runtime: PathBuf, model: PathBuf) -> Result<Self, String> {
        let (requests, receive) = mpsc::sync_channel::<(DecodeKind, Vec<f32>)>(1);
        let (send, results) = mpsc::sync_channel(1);
        let (started, startup) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("live-input-trial-speech".into())
            .spawn(move || {
                let speech = DllEngine::load(&runtime, &model, 4).map(Speech::Dll);
                if started.send(speech.is_ok()).is_err() {
                    return;
                }
                let Ok(mut speech) = speech else {
                    return;
                };
                while let Ok((kind, audio)) = receive.recv() {
                    let text = if audio.len() < SAMPLE_RATE / 4 {
                        Ok(String::new())
                    } else {
                        speech.transcribe(&audio, "")
                    };
                    if send.send(DecodeResult { kind, text }).is_err() {
                        break;
                    }
                }
            })
            .map_err(|_| "Could not start offline transcription.".to_owned())?;
        Ok(Self {
            requests,
            results,
            startup,
        })
    }
}

fn open_editor(
    focus: Option<Focus>,
    program_files: &Path,
    system: &Path,
    pipe_name: &[u16],
    log: &mut TrialLog,
    entry: Entry,
) -> Option<(Target, Pipe)> {
    let waiting = matches!(entry, Entry::CodexMic);
    let target = focus
        .and_then(|focus| Target::admitted(focus, program_files, system))
        .or_else(|| {
            if !waiting {
                log.status("target_rejected", None);
            }
            None
        })?;
    let app = Some(target.app);
    let begin = entry.begin(target.app)?;
    if !waiting {
        log.status("target_admitted", app);
    }
    let Ok(pipe) = Pipe::listen(pipe_name) else {
        if !waiting {
            log.status("no_input_service", app);
        }
        return None;
    };
    if matches!(entry, Entry::Replay) && matches!(begin, Op::BeginAtKey) {
        log.status("waiting_for_editor_key", app);
    }
    match pipe.send(&target, begin, "") {
        Reply::Applied => {}
        Reply::Rejected => {
            log.status("begin_rejected", app);
            return None;
        }
        Reply::Ended => {
            if !waiting {
                log.status("begin_ended", app);
            }
            return None;
        }
    }
    log.status("composition_started", app);
    if !pipe.check_peer(&target) {
        log.status("focus_ended", app);
        return None;
    }
    Some((target, pipe))
}

fn replay_in_editor(
    focus: Option<Focus>,
    program_files: &Path,
    system: &Path,
    pipe_name: &[u16],
    log: &mut TrialLog,
) {
    let Some((target, pipe)) =
        open_editor(focus, program_files, system, pipe_name, log, Entry::Replay)
    else {
        return;
    };
    let app = Some(target.app);
    if matches!(target.app, App::Codex) {
        // Hold the empty range as long as the first real words took in Notepad.
        thread::sleep(Duration::from_millis(2500));
    }
    let result = replay_fixture(|op, text| {
        let reply = pipe.send(&target, op, text);
        if matches!(op, Op::Update) && reply == Reply::Applied {
            log.status("replay_preview_applied", app);
            thread::sleep(Duration::from_millis(250));
        }
        reply
    });
    log.status(
        if result == Reply::Applied {
            "replay_cleanup_applied"
        } else {
            "replay_ended"
        },
        app,
    );
}

struct Session {
    target: Target,
    pipe: Option<Pipe>,
    started: Instant,
    stopped: Option<Instant>,
    final_audio: Option<Vec<f32>>,
    decoder_busy: bool,
    last_preview_at: Instant,
    preview_samples: usize,
    last_raw: String,
    last_sent: String,
}

impl Session {
    fn start(
        focus: Option<Focus>,
        program_files: &Path,
        system: &Path,
        pipe_name: &[u16],
        recorder: &Recorder,
        log: &mut TrialLog,
        entry: Entry,
        quit: &AtomicBool,
    ) -> Option<Self> {
        let (target, pipe) = open_editor(focus, program_files, system, pipe_name, log, entry)?;
        let app = Some(target.app);
        if quit.load(Ordering::Acquire) {
            let _ = pipe.send(&target, Op::Cancel, "");
            return None;
        }
        if recorder.start_with_options("", false).is_err() {
            let _ = pipe.send(&target, Op::Cancel, "");
            log.status("mic_start_failed", app);
            return None;
        }
        log.status("mic_started", app);
        let now = Instant::now();
        Some(Self {
            target,
            pipe: Some(pipe),
            started: now,
            stopped: None,
            final_audio: None,
            decoder_busy: false,
            last_preview_at: now,
            preview_samples: 0,
            last_raw: String::new(),
            last_sent: String::new(),
        })
    }

    fn stop_capture(&mut self, recorder: &Recorder, log: &mut TrialLog) {
        if self.stopped.is_some() {
            return;
        }
        self.stopped = Some(Instant::now());
        let mut recorded = recorder.stop().samples;
        recorded.truncate(SAMPLE_RATE * MAX_CAPTURE.as_secs() as usize);
        self.final_audio = Some(recorded);
        log.status("mic_stopped", Some(self.target.app));
    }

    fn cancel_now(&mut self, recorder: &Recorder, log: &mut TrialLog) {
        if self.stopped.is_none() {
            recorder.cancel();
            log.status("mic_canceled", Some(self.target.app));
        }
        if let Some(pipe) = self.pipe.take() {
            let _ = pipe.send(&self.target, Op::Cancel, "");
        }
        log.recover(&cleaned(&self.last_raw), self.target.app);
    }

    fn tick(&mut self, recorder: &Recorder, decoder: &Decoder, log: &mut TrialLog) -> bool {
        if self.pipe.is_some() && !self.target.still_focused() {
            self.pipe.take();
            log.status("focus_ended", Some(self.target.app));
            self.stop_capture(recorder, log);
        }
        if self.started.elapsed() >= MAX_CAPTURE {
            self.stop_capture(recorder, log);
        }
        if self
            .stopped
            .is_some_and(|stopped| stopped.elapsed() >= MAX_FINAL_WAIT)
        {
            log.status("final_transcription_timed_out", Some(self.target.app));
            self.finish(None, log);
            // End the entire trial. A stalled decoder's speech worker dies with this process.
            return false;
        }
        match decoder.results.try_recv() {
            Ok(result) => {
                self.decoder_busy = false;
                match result.kind {
                    DecodeKind::Preview => self.preview(result.text, recorder, log),
                    DecodeKind::Final => {
                        self.finish(Some(result.text), log);
                        return false;
                    }
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.stop_capture(recorder, log);
                self.finish(None, log);
                return false;
            }
        }
        if !self.decoder_busy {
            self.request_decode(recorder, decoder);
        }
        true
    }

    fn request_decode(&mut self, recorder: &Recorder, decoder: &Decoder) {
        let request = if let Some(audio) = self.final_audio.take() {
            (DecodeKind::Final, audio)
        } else if self.stopped.is_none() && self.last_preview_at.elapsed() >= PREVIEW_INTERVAL {
            let tap = recorder.tap();
            let len = tap
                .len_16k()
                .min(SAMPLE_RATE * MAX_CAPTURE.as_secs() as usize);
            if len.saturating_sub(self.preview_samples) < SAMPLE_RATE / 2 {
                return;
            }
            self.preview_samples = len;
            self.last_preview_at = Instant::now();
            (DecodeKind::Preview, tap.range_16k(0, len))
        } else {
            return;
        };
        self.decoder_busy = decoder.requests.try_send(request).is_ok();
    }

    fn preview(&mut self, text: Result<String, String>, recorder: &Recorder, log: &mut TrialLog) {
        let app = Some(self.target.app);
        let Ok(text) = text else {
            log.status("preview_transcription_failed", app);
            return;
        };
        let text = text.trim();
        if text.is_empty() || text == self.last_raw {
            return;
        }
        self.last_raw = text.to_owned();
        if self.stopped.is_some() {
            return;
        }
        if let Some(pipe) = &self.pipe {
            match pipe.send(&self.target, Op::Update, text) {
                Reply::Applied => {
                    self.last_sent = text.to_owned();
                    log.status("preview_applied", app);
                }
                Reply::Rejected | Reply::Ended => {
                    self.pipe.take();
                    log.status("preview_ended", app);
                    self.stop_capture(recorder, log);
                }
            }
        }
    }

    fn finish(&mut self, text: Option<Result<String, String>>, log: &mut TrialLog) {
        let app = Some(self.target.app);
        let raw = match text {
            Some(Ok(ref text)) if !text.trim().is_empty() => text.trim(),
            Some(Ok(_)) => self.last_raw.as_str(),
            Some(Err(_)) | None => {
                log.status("final_transcription_failed", app);
                self.last_raw.as_str()
            }
        };
        let result = cleaned(raw);
        let Some(pipe) = self.pipe.take() else {
            log.recover(&result, self.target.app);
            return;
        };
        if result.is_empty() {
            let status = match pipe.send(&self.target, Op::Cancel, "") {
                Reply::Applied => "composition_canceled",
                _ => "cancel_ended",
            };
            log.status(status, app);
            return;
        }
        if pipe.send(&self.target, Op::Finalize, &result) == Reply::Applied {
            log.status("final_applied", app);
            if result != raw {
                log.status("cleanup_changed", app);
            }
            if self.last_sent != result {
                log.status("in_box_text_changed", app);
            }
        } else {
            log.status("final_ended", app);
            log.recover(&result, self.target.app);
        }
    }
}

struct Hotkey(i32);

impl Hotkey {
    fn register(id: i32, modifiers: u32, key: u16) -> Result<Self, String> {
        // SAFETY: This registers thread-local hotkeys, with no callback or window ownership.
        if unsafe { RegisterHotKey(null_mut(), id, modifiers | MOD_NOREPEAT, u32::from(key)) } == 0
        {
            return Err("Could not register a live input trial shortcut.".to_owned());
        }
        Ok(Self(id))
    }
}

impl Drop for Hotkey {
    fn drop(&mut self) {
        // SAFETY: Only unregister the rootless hotkey registered by this thread.
        unsafe { UnregisterHotKey(null_mut(), self.0) };
    }
}

fn run_controller(
    events: Receiver<Control>,
    quit: Arc<AtomicBool>,
    decoder: Decoder,
    pipe_name: Vec<u16>,
    mut log: TrialLog,
    program_files: PathBuf,
    system: PathBuf,
    codex_mic: bool,
) -> Result<(), &'static str> {
    let loader_started = Instant::now();
    let ready_at = loop {
        if quit.load(Ordering::Acquire) {
            log.status("stopped", None);
            return Ok(());
        }
        match decoder.startup.recv_timeout(Duration::from_millis(25)) {
            Ok(true) => break Instant::now(),
            Ok(false) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                log.status("speech_load_failed", None);
                return Err("Could not load the offline speech runtime or model.");
            }
            Err(mpsc::RecvTimeoutError::Timeout)
                if loader_started.elapsed() >= MAX_STARTUP_WAIT =>
            {
                log.status("speech_load_timed_out", None);
                return Err("Loading the offline speech runtime took too long.");
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    };
    let recorder = Recorder::spawn(Arc::new(AtomicU32::new(0)));
    let mut session: Option<Session> = None;
    log.status("ready", None);
    if codex_mic {
        log.status("waiting_for_codex_shortcut", Some(App::Codex));
    }
    while !quit.load(Ordering::Acquire) {
        if codex_mic && session.is_none() {
            session = Session::start(
                Focus::current(),
                &program_files,
                &system,
                &pipe_name,
                &recorder,
                &mut log,
                Entry::CodexMic,
                &quit,
            );
        }
        match events.recv_timeout(Duration::from_millis(25)) {
            Ok(Control::Toggle(_, pressed) | Control::Replay(_, pressed)) if pressed < ready_at => {
                continue
            }
            Ok(Control::Replay(focus, _)) => {
                if !codex_mic && session.is_none() {
                    replay_in_editor(focus, &program_files, &system, &pipe_name, &mut log);
                }
            }
            Ok(Control::Toggle(focus, pressed)) => match session.as_mut() {
                Some(session) if pressed >= session.started => {
                    session.stop_capture(&recorder, &mut log);
                }
                None if !codex_mic => {
                    session = Session::start(
                        focus,
                        &program_files,
                        &system,
                        &pipe_name,
                        &recorder,
                        &mut log,
                        Entry::StandardMic,
                        &quit,
                    );
                }
                _ => {}
            },
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if let Some(active) = session.as_mut() {
            if codex_mic && active.started.elapsed() >= CODEX_SAMPLE_DURATION {
                active.stop_capture(&recorder, &mut log);
            }
            if !active.tick(&recorder, &decoder, &mut log) {
                if codex_mic || active.decoder_busy {
                    quit.store(true, Ordering::Release);
                }
                session.take();
            }
        }
    }
    if let Some(mut active) = session {
        active.cancel_now(&recorder, &mut log);
    }
    log.status("stopped", None);
    Ok(())
}

fn saved_cleanup_shortcut(profile: &Path) -> Result<(u32, u32), String> {
    #[derive(serde::Deserialize)]
    struct Config {
        clean_hotkey: Option<String>,
    }
    let data = fs::read(profile.join("Draftr").join("settings.json"))
        .map_err(|_| "The installed Draftr settings could not be read.".to_owned())?;
    let config: Config = serde_json::from_slice(&data)
        .map_err(|_| "The installed Draftr settings could not be parsed.".to_owned())?;
    config.clean_hotkey.as_deref()
        .and_then(crate::winput::registered_keyboard_shortcut)
        .ok_or_else(|| "The saved cleanup shortcut is not a Windows keyboard combination.".to_owned())
}

pub(crate) fn run() -> Result<(), String> {
    let args: Vec<PathBuf> = std::env::args_os().skip(2).map(PathBuf::from).collect();
    let (paths, codex_mic, use_saved) = match args.as_slice() {
        [profile, runtime, model] => ([profile, runtime, model], false, false),
        [profile, runtime, model, mode] if mode == Path::new("--codex-mic") => {
            ([profile, runtime, model], true, false)
        }
        [profile, runtime, model, mode] if mode == Path::new("--codex-saved-shortcut") => {
            ([profile, runtime, model], false, true)
        }
        _ => {
            return Err(
                "Expected a fresh profile, local speech runtime, and local speech model.".into(),
            );
        }
    };
    let [profile, runtime, model] = paths;
    if !paths.iter().all(|path| local_absolute(path)) {
        return Err("Trial paths must be absolute paths on a local drive.".into());
    }
    let shortcut = if use_saved {
        let app_data = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .ok_or("Could not find the installed Draftr settings.")?;
        let (key, modifiers) = saved_cleanup_shortcut(&app_data)?;
        // Check that the installed app or a different application does not
        // already own the key. Release it immediately for the Codex editor.
        let claim = Hotkey::register(4, modifiers, key as u16)
            .map_err(|_| "The saved cleanup shortcut is still in use.".to_owned())?;
        drop(claim);
        Some((key, modifiers))
    } else {
        None
    };
    // Isolate this process and its existing speech worker before either starts accessing Draftr.
    std::env::set_var("APPDATA", profile);
    std::env::set_var("LOCALAPPDATA", profile);
    fs::create_dir(profile).map_err(|_| "Could not create a fresh private trial profile.")?;
    let executable =
        std::env::current_exe().map_err(|_| "Could not locate the trial executable.")?;
    if executable.file_name() != Some(OsStr::new(EXE_NAME)) {
        return Err("The trial requires a separately named test executable.".into());
    }
    let parent = executable
        .parent()
        .ok_or("Could not locate the trial executable directory.")?;
    let discovery = Discovery::create(parent.join("live-input-pipe.txt"), shortcut)?;
    let mut log = TrialLog {
        file: File::create(profile.join("trial.log"))
            .map_err(|_| "Could not open the trial log.")?,
        started: Instant::now(),
        profile: profile.clone(),
        recoveries: 0,
    };
    let program_files = PathBuf::from(
        std::env::var_os("ProgramFiles").ok_or("Could not identify the Windows app directory.")?,
    );
    let system = {
        use std::os::windows::ffi::OsStringExt;
        let mut buffer = vec![0_u16; 32768];
        // SAFETY: The buffer is writable, and its actual capacity is supplied to Win32.
        let len = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
        if len == 0 || len >= buffer.len() {
            return Err("Could not identify the Windows system directory.".into());
        }
        PathBuf::from(OsString::from_wide(&buffer[..len]))
    };

    let _toggle_key = Hotkey::register(1, 0, VK_F9)?;
    let _quit_key = Hotkey::register(2, MOD_CONTROL | MOD_SHIFT, VK_F9)?;
    let _replay_key = if codex_mic {
        None
    } else {
        Some(Hotkey::register(3, MOD_CONTROL | MOD_SHIFT, VK_F8)?)
    };
    log.status("loading_speech", None);
    let decoder = Decoder::spawn(runtime.clone(), model.clone())?;
    let quit = Arc::new(AtomicBool::new(false));
    let controller_quit = Arc::clone(&quit);
    let (send, events) = mpsc::sync_channel(2);
    let pipe_name = discovery.pipe_name();
    let controller = thread::Builder::new()
        .name("live-input-trial-controller".into())
        .spawn(move || {
            run_controller(
                events,
                controller_quit,
                decoder,
                pipe_name,
                log,
                program_files,
                system,
                codex_mic,
            )
        })
        .map_err(|_| "Could not start the live input trial.")?;

    let deadline = Instant::now() + MAX_TRIAL;
    while Instant::now() < deadline && !quit.load(Ordering::Acquire) && !controller.is_finished() {
        // SAFETY: This consumes only messages destined for this thread.
        unsafe {
            let mut message: MSG = std::mem::zeroed();
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                match (message.message, message.wParam) {
                    (WM_HOTKEY, 1) => {
                        let _ = send.try_send(Control::Toggle(Focus::current(), Instant::now()));
                    }
                    (WM_HOTKEY, 2) | (WM_QUIT, _) => quit.store(true, Ordering::Release),
                    (WM_HOTKEY, 3) => {
                        let _ = send.try_send(Control::Replay(Focus::current(), Instant::now()));
                    }
                    _ => {}
                }
            }
        }
        thread::sleep(Duration::from_millis(12));
    }

    quit.store(true, Ordering::Release);
    drop(send);
    controller
        .join()
        .map_err(|_| "The live input trial stopped unexpectedly.".to_owned())?
        .map_err(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_mic_can_only_open_from_the_editors_own_shortcut() {
        assert!(matches!(Entry::CodexMic.begin(App::Codex), Some(Op::BeginAtKey)));
        assert!(Entry::CodexMic.begin(App::Notepad).is_none());
        assert!(Entry::StandardMic.begin(App::Codex).is_none());
        assert!(matches!(Entry::StandardMic.begin(App::Notepad), Some(Op::Begin)));
    }

    #[test]
    fn configured_editor_chord_uses_the_apps_existing_shortcut_parser() {
        let directory = std::env::temp_dir().join(format!(
            "draftr-configured-editor-test-{}",
            std::process::id()
        ));
        let profile = directory.join("Draftr");
        fs::create_dir_all(&profile).unwrap();
        let settings = profile.join("settings.json");
        fs::write(&settings, br#"{"clean_hotkey":"ctrl+arrow_down"}"#).unwrap();
        let clean = saved_cleanup_shortcut(&directory);
        fs::write(&settings, br#"{"clean_hotkey":"RightCtrl"}"#).unwrap();
        let legacy = saved_cleanup_shortcut(&directory);
        fs::remove_file(settings).unwrap();
        fs::remove_dir(profile).unwrap();
        fs::remove_dir(directory).unwrap();
        assert_eq!(clean, Ok((0x28, 2)));
        assert!(legacy.is_err());
    }

    #[test]
    fn replay_tests_live_replacement_and_cleanup_without_audio() {
        let mut writes = Vec::new();
        let reply = replay_fixture(|op, text| {
            writes.push((op as u8, text.to_owned()));
            Reply::Applied
        });
        assert_eq!(reply, Reply::Applied);
        assert_eq!(writes.len(), 2);
        assert_eq!(writes[0].0, b'U');
        assert!(writes[0].1.contains("Thursday"));
        assert_eq!(writes[1], (b'F', "Let's meet Friday at two.".into()));
    }

    #[test]
    fn replay_cancels_without_attempting_cleanup_after_a_lost_update() {
        let mut writes = Vec::new();
        let reply = replay_fixture(|op, text| {
            writes.push((op as u8, text.to_owned()));
            Reply::Ended
        });
        assert_eq!(reply, Reply::Ended);
        assert_eq!(writes.len(), 2);
        assert_eq!(writes[0].0, b'U');
        assert_eq!(writes[1], (b'C', String::new()));
    }

    #[test]
    fn frames_use_utf8_bytes_and_match_the_wire_contract() {
        assert_eq!(frame(Op::Begin, ""), Some(vec![b'B', 0, 0, 0, 0]));
        assert_eq!(frame(Op::Cancel, "x"), None);
        assert_eq!(
            frame(Op::Update, "é"),
            Some(vec![b'U', 2, 0, 0, 0, 0xc3, 0xa9])
        );
        assert!(frame(Op::Finalize, &"x".repeat(MAX_TEXT_BYTES)).is_some());
        assert!(frame(Op::Finalize, &"x".repeat(MAX_TEXT_BYTES + 1)).is_none());
    }

    fn should_retry_pipe_open(error: &std::io::Error) -> bool {
        error.kind() == std::io::ErrorKind::NotFound || error.raw_os_error() == Some(231)
    }

    #[test]
    fn pipe_client_retry_fails_fast_on_permission_denied() {
        let denied = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "access denied");
        let missing = std::io::Error::new(std::io::ErrorKind::NotFound, "not found yet");
        let busy = std::io::Error::from_raw_os_error(231);
        assert!(
            !should_retry_pipe_open(&denied),
            "D3: PermissionDenied under restricted tokens must fail fast instead of looping until PIPE_TIMEOUT"
        );
        assert!(should_retry_pipe_open(&missing));
        assert!(
            should_retry_pipe_open(&busy),
            "D3: transient ERROR_PIPE_BUSY (231) before ConnectNamedPipe must still retry"
        );
    }

    #[test]
    fn named_pipe_round_trip_with_a_same_user_client() {
        use std::io::Read;

        let name = format!("{PIPE_PREFIX}test.{}", std::process::id());
        let client_name = name.clone();
        let bytes = frame(Op::Update, "Two café tables.").unwrap();
        let expected = bytes.clone();
        let client = thread::spawn(move || {
            let deadline = Instant::now() + PIPE_TIMEOUT;
            let mut pipe = loop {
                match OpenOptions::new().read(true).write(true).open(&client_name) {
                    Ok(pipe) => break pipe,
                    Err(ref error) if should_retry_pipe_open(error) && Instant::now() < deadline => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(error) => panic!("could not open test pipe: {error}"),
                }
            };
            let mut received = vec![0; expected.len()];
            pipe.read_exact(&mut received).unwrap();
            assert_eq!(received, expected);
            pipe.write_all(&[0]).unwrap();
        });
        let pipe = Pipe::listen(&wide(OsStr::new(&name))).unwrap();
        assert_eq!(pipe.exchange_with_timeout(&bytes, PIPE_TIMEOUT), Reply::Applied);
        drop(pipe);
        client.join().unwrap();
    }

    #[test]
    fn target_allowlist_checks_the_full_packaged_path() {
        let program_files = Path::new(r"C:\Program Files");
        let system = Path::new(r"C:\Windows\System32");
        let app = |path: &str| App::from_image(Path::new(path), program_files, system);
        assert!(matches!(
            app(
                r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1201.5006.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe"
            ),
            Some(App::Codex),
        ));
        assert!(matches!(
            app(
                r"C:\Program Files\WindowsApps\Microsoft.WindowsNotepad_1.0.0.0_x64__8wekyb3d8bbwe\Notepad\Notepad.exe"
            ),
            Some(App::Notepad),
        ));
        assert!(matches!(
            app(r"C:\Windows\System32\notepad.exe"),
            Some(App::Notepad)
        ));
        assert!(app(r"C:\Users\test\Notepad.exe").is_none());
        assert!(app(
            r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1201.5006.0_x64__other\app\ChatGPT.exe"
        )
        .is_none());
        assert!(app(
            r"C:\Program Files\WindowsApps\Other.Package_1.0.0.0_x64__2p2nqsd0c76g0\app\codex.exe"
        )
        .is_none());
    }

    #[test]
    fn final_cleanup_changes_the_spoken_self_correction_in_place() {
        let raw = "Hi Alice. Send at 4 PM, scratch that, send at 5 PM.";
        assert_eq!(cleaned(raw), "Hi Alice. Send at 5 PM.");
        assert_eq!(cleaned("Send at 4 PM scratch that"), "");
    }
}
