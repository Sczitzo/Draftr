//! Owns the optional native composition used by a normal Draftr recording.

use crate::winput::{Delivery, DeliveryError, Target};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ShortcutRole {
    Plain = 0,
    Clean = 1,
}

#[cfg(windows)]
impl ShortcutRole {
    pub(crate) const ALL: [Self; 2] = [Self::Plain, Self::Clean];
}

#[cfg(windows)]
pub(crate) type Shortcut = (u32, u32);
#[cfg(windows)]
pub(crate) type Bindings = [Option<Shortcut>; 2];

#[cfg(not(windows))]
#[derive(Clone)]
pub(crate) struct EditorSession;

#[cfg(not(windows))]
impl EditorSession {
    pub(crate) fn preview(&self, _: &str) {}
    pub(crate) fn cancel(&self) {}
    pub(crate) fn finish(&self, _: &str) -> Result<Delivery, DeliveryError> {
        Err(DeliveryError::NotSent("Native live dictation is unavailable.".into()))
    }
}

#[cfg(not(windows))]
pub(crate) fn take_session(_: Option<Target>, _: ShortcutRole) -> Option<EditorSession> {
    None
}

#[cfg(windows)]
pub(crate) use installed::{
    note_physical_press, ready_target, request_setup, set_shortcuts, setup_status, take_session,
    EditorSession, SetupStatus,
};

#[cfg(windows)]
mod installed {
    use super::*;
    use crate::live_pipe::{self, Discovery, Focus, Op, Pipe, Reply, PIPE_TIMEOUT};
    use std::{
        os::windows::process::CommandExt,
        path::{Path, PathBuf},
        process::Command,
        sync::atomic::{AtomicU8, Ordering},
        sync::{Arc, Condvar, Mutex, OnceLock},
        thread,
        time::{Duration, Instant},
    };

    const INSTALLED_MARKER: &str = "live-input-installed.txt";
    const PIPE_CONFIG: &str = "live-input-production-pipe.txt";
    const SHORTCUT_READY: u8 = 3;
    const CLAIM_WAIT: Duration = Duration::from_millis(250);
    const UNCLAIMED_LIMIT: Duration = Duration::from_millis(900);

    struct Channel {
        target: live_pipe::Target,
        pipe: Pipe,
    }

    #[derive(Clone)]
    pub(crate) struct EditorSession(Arc<Mutex<Option<Channel>>>);

    impl EditorSession {
        fn send(&self, op: Op, text: &str, terminal: bool) -> Reply {
            let mut channel = self.0.lock().unwrap_or_else(|e| e.into_inner());
            let reply = channel.as_ref().map_or(Reply::Ended, |active| {
                active.pipe.send(&active.target, op, text)
            });
            if terminal || reply != Reply::Applied {
                *channel = None;
            }
            reply
        }

        pub(crate) fn preview(&self, text: &str) {
            let _ = self.send(Op::Update, text, false);
        }

        pub(crate) fn finish(&self, text: &str) -> Result<Delivery, DeliveryError> {
            match self.send(Op::Finalize, text, true) {
                Reply::Applied => Ok(Delivery::Confirmed),
                Reply::Rejected => Err(DeliveryError::NotSentKeepClipboard(
                    "The editor declined the final change. Your dictation is in History.".into(),
                )),
                Reply::Ended => Err(DeliveryError::Uncertain(
                    "Could not confirm the final edit. Your dictation is in History.".into(),
                )),
            }
        }

        pub(crate) fn cancel(&self) {
            let _ = self.send(Op::Cancel, "", true);
        }
    }

    struct Pending {
        target: Target,
        role: ShortcutRole,
        at: Instant,
        entry: EditorSession,
    }

    #[derive(Default)]
    struct State {
        bindings: Bindings,
        ready: Option<(Target, Bindings)>,
        physical_press: [Option<(Target, Instant)>; 2],
        pending: Option<Pending>,
    }

    struct Bridge {
        state: Mutex<State>,
        wake: Condvar,
    }

    impl Bridge {
        fn state(&self) -> std::sync::MutexGuard<'_, State> {
            self.state.lock().unwrap_or_else(|e| e.into_inner())
        }
    }

    static BRIDGE: OnceLock<Option<Arc<Bridge>>> = OnceLock::new();
    static SETUP_TASK: AtomicU8 = AtomicU8::new(0);
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    #[derive(Clone, Copy, PartialEq, Eq)]
    pub(crate) enum SetupStatus {
        Unavailable,
        Ready { installed: bool, failed: bool },
        Busy,
    }

    fn install_folder() -> Option<PathBuf> {
        std::env::current_exe().ok()?.parent().map(PathBuf::from)
    }

    pub(crate) fn setup_status() -> SetupStatus {
        let Some(folder) = install_folder().filter(|folder| crate::live_input_assets::setup_available(folder)) else {
            return SetupStatus::Unavailable;
        };
        match SETUP_TASK.load(Ordering::Acquire) {
            1 => SetupStatus::Busy,
            result => SetupStatus::Ready {
                installed: folder.join(INSTALLED_MARKER).is_file(),
                failed: result == 2,
            },
        }
    }

    pub(crate) fn request_setup(install: bool) -> bool {
        let Some(folder) = install_folder().filter(|folder| crate::live_input_assets::setup_available(folder)) else {
            return false;
        };
        if SETUP_TASK.swap(1, Ordering::AcqRel) == 1 {
            return false;
        }
        let request = if install { "request-install" } else { "request-uninstall" };
        if thread::Builder::new().name("codex-input-setup".into()).spawn(move || {
            let Ok(helper) = crate::live_input_assets::prepare_setup(&folder, install) else {
                SETUP_TASK.store(2, Ordering::Release);
                return;
            };
            let ok = Command::new(&helper).arg(request).creation_flags(CREATE_NO_WINDOW)
                .status().is_ok_and(|status| status.success());
            // Check from a fresh process so the result includes any registry
            // and keyboard profile changes made by the elevated worker.
            let expected = if install { "installed=true" } else { "installed=false" };
            let verified = ok && Command::new(helper).arg("installed-status").creation_flags(CREATE_NO_WINDOW)
                .output().is_ok_and(|result| {
                    result.status.success()
                        && String::from_utf8_lossy(&result.stdout).lines().any(|line| line == expected)
                });
            SETUP_TASK.store(if verified { 0 } else { 2 }, Ordering::Release);
        }).is_err() {
            SETUP_TASK.store(2, Ordering::Release);
            return false;
        }
        true
    }

    pub(crate) fn set_shortcuts(bindings: Bindings) {
        let Some(folder) = install_folder() else {
            return;
        };
        let installed = bindings.iter().any(Option::is_some) && folder.join(INSTALLED_MARKER).is_file();
        let bridge = if installed {
            BRIDGE.get_or_init(|| start(folder)).as_ref()
        } else {
            BRIDGE.get().and_then(Option::as_ref)
        };
        if let Some(bridge) = bridge {
            let mut state = bridge.state();
            let bindings = if installed { bindings } else { [None; 2] };
            if state.bindings != bindings {
                state.bindings = bindings;
                state.ready = None;
                state.physical_press = [None; 2];
                bridge.wake.notify_all();
            }
        }
    }

    pub(crate) fn ready_target(role: ShortcutRole, shortcut: Shortcut) -> Option<Target> {
        let bridge = BRIDGE.get()?.as_ref()?;
        let (target, registered) = bridge.state().ready?;
        (registered[role as usize] == Some(shortcut)).then_some(target)
    }

    pub(crate) fn note_physical_press(role: ShortcutRole, target: Target) {
        if let Some(bridge) = BRIDGE.get().and_then(Option::as_ref) {
            let mut state = bridge.state();
            if state.ready.is_some_and(|(ready, bindings)| {
                ready == target && bindings[role as usize].is_some()
            }) {
                state.physical_press[role as usize] = Some((target, Instant::now()));
            }
        }
    }

    pub(crate) fn take_session(target: Option<Target>, role: ShortcutRole) -> Option<EditorSession> {
        let target = target?;
        let bridge = BRIDGE.get()?.as_ref()?;
        let mut state = bridge.state();
        let (pressed, at) = state.physical_press[role as usize].take()?;
        if pressed != target || at.elapsed() >= UNCLAIMED_LIMIT {
            return None;
        }
        let (mut state, _) = bridge.wake.wait_timeout_while(state, CLAIM_WAIT, |state| {
            state.ready.is_some_and(|(ready, bindings)| {
                ready == target && bindings[role as usize].is_some()
            }) && state.pending.is_none()
        }).unwrap_or_else(|e| e.into_inner());
        let pending = state.pending.as_ref()?;
        if pending.target != target || pending.role != role
            || pending.at.elapsed() >= UNCLAIMED_LIMIT
            || pending.at.checked_duration_since(at)
                .or_else(|| at.checked_duration_since(pending.at))
                .is_some_and(|skew| skew > CLAIM_WAIT)
            || crate::winput::capture_target() != Some(target)
        {
            return None;
        }
        state.pending.take().map(|pending| pending.entry)
    }

    fn start(folder: PathBuf) -> Option<Arc<Bridge>> {
        let bridge = Arc::new(Bridge { state: Mutex::new(State::default()), wake: Condvar::new() });
        let process_bridge = bridge.clone();
        thread::Builder::new().name("native-live-input".into())
            .spawn(move || run(&process_bridge, &folder)).ok()?;
        Some(bridge)
    }

    fn run(bridge: &Bridge, folder: &Path) {
        let mut discovery: Option<(Bindings, Discovery)> = None;
        loop {
            let bindings = bridge.state().bindings;
            if discovery.as_ref().map(|(keys, _)| *keys) != Some(bindings) {
                discovery = None;
                if bindings.iter().any(Option::is_some) {
                    discovery = Discovery::for_app(folder.join(PIPE_CONFIG), bindings).ok()
                        .map(|file| (bindings, file));
                }
            }
            let current = crate::winput::capture_target();
            if let (Some((bindings, discovery)), Some(current)) = (&discovery, current) {
                if let Some(target) = Focus::current()
                    .and_then(live_pipe::Target::admitted_editor)
                    .filter(|candidate| candidate.matches_editor(current))
                {
                    arm(bridge, *bindings, discovery, current, target);
                    let mut state = bridge.state();
                    state.ready = None;
                    state.pending = None;
                    state.physical_press = [None; 2];
                    bridge.wake.notify_all();
                }
            }
            thread::sleep(Duration::from_millis(75));
        }
    }

    fn arm(
        bridge: &Bridge,
        bindings: Bindings,
        discovery: &Discovery,
        current: Target,
        target: live_pipe::Target,
    ) {
        let Ok(pipe) = Pipe::listen(&discovery.pipe_name()) else { return; };
        if !pipe.check_peer(&target)
            || !pipe.write(&[Op::Arm as u8, 0, 0, 0, 0])
            || pipe.read_byte(PIPE_TIMEOUT) != Some(SHORTCUT_READY)
        {
            return;
        }
        {
            let mut state = bridge.state();
            if state.bindings != bindings {
                return;
            }
            state.ready = Some((current, bindings));
        }
        let role = loop {
            if !target.still_focused() || bridge.state().bindings != bindings {
                return;
            }
            match pipe.reply_available() {
                Some(false) => thread::sleep(Duration::from_millis(10)),
                Some(true) => match pipe.read_byte(PIPE_TIMEOUT) {
                    Some(0) if bindings[ShortcutRole::Clean as usize].is_some() => break ShortcutRole::Clean,
                    Some(4) if bindings[ShortcutRole::Plain as usize].is_some() => break ShortcutRole::Plain,
                    _ => return,
                },
                _ => return,
            }
        };

        let session = EditorSession(Arc::new(Mutex::new(Some(Channel { target, pipe }))));
        let active = Arc::downgrade(&session.0);
        {
            let mut state = bridge.state();
            if state.bindings != bindings {
                return;
            }
            state.pending = Some(Pending { target: current, role, at: Instant::now(), entry: session });
            bridge.wake.notify_all();
        }
        loop {
            let state = bridge.state();
            if crate::winput::capture_target() != Some(current) || state.bindings != bindings {
                return;
            }
            if state.pending.as_ref().is_some_and(|pending| pending.at.elapsed() >= UNCLAIMED_LIMIT) {
                return;
            }
            drop(state);
            if !active.upgrade().is_some_and(|session| {
                session.lock().unwrap_or_else(|e| e.into_inner()).is_some()
            }) {
                return;
            }
            thread::sleep(Duration::from_millis(15));
        }
    }
}
