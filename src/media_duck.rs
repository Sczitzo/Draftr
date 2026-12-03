//! Background media pause/auto-resume using Windows SMTC (`GlobalSystemMediaTransportControlsSessionManager`).
//!
//! All WinRT/COM calls run on a single long-lived MTA worker thread with bounded ~250 ms
//! timeouts so push-to-talk microphone startup and teardown never block.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
#[cfg(any(windows, test))]
use std::time::Duration;

#[cfg(windows)]
const ASYNC_TIMEOUT: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlaybackState {
    Playing,
    Paused,
    Other,
}

#[derive(Debug)]
enum DuckCmd {
    Pause { gen: u64 },
    Resume { gen: u64, auto_resume: bool },
    Shutdown,
}

pub(crate) trait MediaSession: Clone + Send + 'static {
    fn status(&self) -> Option<PlaybackState>;
    fn try_pause(&self) -> bool;
    fn try_play(&self) -> bool;
}

pub(crate) trait MediaBackend: Send + 'static {
    type Session: MediaSession;
    fn sessions(&self) -> Vec<Self::Session>;
}

pub struct MediaDuck {
    active_gen: Arc<AtomicU64>,
    tx: Mutex<Option<Sender<DuckCmd>>>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl MediaDuck {
    /// No-op instance used in preview/UI-check/unit-test contexts so real OS media is untouched.
    pub fn disabled() -> Self {
        Self {
            active_gen: Arc::new(AtomicU64::new(0)),
            tx: Mutex::new(None),
            worker: Mutex::new(None),
        }
    }

    /// Spawn the single long-lived MTA SMTC worker thread.
    pub fn spawn() -> Self {
        #[cfg(windows)]
        {
            Self::spawn_with_backend(|| {
                let com = winrt::ComGuard::init_mta().ok()?;
                Some((com, winrt::WinRtBackend))
            })
        }
        #[cfg(not(windows))]
        {
            Self::disabled()
        }
    }

    pub(crate) fn spawn_with_backend<G, B, F>(init_backend: F) -> Self
    where
        G: Send + 'static,
        B: MediaBackend,
        F: FnOnce() -> Option<(G, B)> + Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        let active_gen = Arc::new(AtomicU64::new(0));
        let worker_gen = active_gen.clone();
        let handle = std::thread::Builder::new()
            .name("media-duck".into())
            .spawn(move || run_worker(rx, worker_gen, init_backend))
            .ok();
        if handle.is_none() {
            return Self::disabled();
        }
        Self {
            active_gen,
            tx: Mutex::new(Some(tx)),
            worker: Mutex::new(handle),
        }
    }

    /// Non-blocking request to pause currently playing SMTC sessions for recording `gen`.
    pub fn pause(&self, gen: u64) {
        if gen == 0 {
            return;
        }
        let guard = self.tx.lock().unwrap();
        let Some(tx) = guard.as_ref() else {
            return;
        };
        self.active_gen.store(gen, Ordering::Release);
        let _ = tx.send(DuckCmd::Pause { gen });
    }

    /// Non-blocking request to clear fencing and optionally auto-resume sessions paused for `gen`.
    pub fn resume(&self, gen: u64, auto_resume: bool) {
        if gen == 0 {
            return;
        }
        if self
            .active_gen
            .compare_exchange(gen, 0, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        if let Some(tx) = self.tx.lock().unwrap().as_ref() {
            let _ = tx.send(DuckCmd::Resume { gen, auto_resume });
        }
    }

    /// Settle/clear cleanly and join the worker thread (idempotent).
    pub fn shutdown(&self) {
        self.active_gen.store(0, Ordering::Release);
        if let Some(tx) = self.tx.lock().unwrap().take() {
            let _ = tx.send(DuckCmd::Shutdown);
        }
        if let Some(handle) = self.worker.lock().unwrap().take() {
            let _ = handle.join();
        }
    }
}

impl Drop for MediaDuck {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub(crate) struct DuckWorkerState<S: MediaSession> {
    active_gen: Arc<AtomicU64>,
    paused_gen: u64,
    paused_sessions: Vec<S>,
}

impl<S: MediaSession> DuckWorkerState<S> {
    pub(crate) fn new(active_gen: Arc<AtomicU64>) -> Self {
        Self {
            active_gen,
            paused_gen: 0,
            paused_sessions: Vec::new(),
        }
    }

    fn is_current(&self, gen: u64) -> bool {
        gen != 0 && self.active_gen.load(Ordering::Acquire) == gen
    }

    pub(crate) fn handle_pause<B: MediaBackend<Session = S>>(&mut self, backend: &B, gen: u64) {
        if !self.is_current(gen) {
            return;
        }
        let sessions = backend.sessions();
        if !self.is_current(gen) {
            return;
        }
        self.paused_sessions.clear();
        self.paused_gen = gen;

        for session in sessions {
            if !self.is_current(gen) {
                break;
            }
            if session.status() != Some(PlaybackState::Playing) {
                continue;
            }
            if !self.is_current(gen) {
                break;
            }
            if session.try_pause() {
                if !self.is_current(gen) {
                    // Recording ended/canceled while TryPauseAsync was in flight: undo immediately
                    // so media never gets stuck paused after a rapid tap-release.
                    let _ = session.try_play();
                    break;
                }
                self.paused_sessions.push(session);
            }
        }

        if self.paused_sessions.is_empty() {
            self.paused_gen = 0;
        }
    }

    pub(crate) fn handle_resume<B: MediaBackend<Session = S>>(
        &mut self,
        _backend: &B,
        gen: u64,
        auto_resume: bool,
    ) {
        if self.paused_gen != gen || gen == 0 {
            return;
        }
        if auto_resume {
            for session in self.paused_sessions.drain(..) {
                if session.status() == Some(PlaybackState::Paused) {
                    let _ = session.try_play();
                }
            }
        } else {
            self.paused_sessions.clear();
        }
        self.paused_gen = 0;
    }

    pub(crate) fn clear(&mut self) {
        self.paused_sessions.clear();
        self.paused_gen = 0;
    }
}

fn run_worker<G, B, F>(rx: Receiver<DuckCmd>, active_gen: Arc<AtomicU64>, init_backend: F)
where
    G: Send + 'static,
    B: MediaBackend,
    F: FnOnce() -> Option<(G, B)>,
{
    let Some((com_guard, backend)) = init_backend() else {
        while let Ok(cmd) = rx.recv() {
            if matches!(cmd, DuckCmd::Shutdown) {
                break;
            }
        }
        return;
    };

    let mut state = DuckWorkerState::<B::Session>::new(active_gen);
    for cmd in rx {
        match cmd {
            DuckCmd::Pause { gen } => state.handle_pause(&backend, gen),
            DuckCmd::Resume { gen, auto_resume } => state.handle_resume(&backend, gen, auto_resume),
            DuckCmd::Shutdown => break,
        }
    }

    // Explicit COM/WinRT teardown order: release all session interfaces before CoUninitialize().
    state.clear();
    drop(backend);
    drop(com_guard);
}

#[cfg(windows)]
mod winrt {
    use super::{MediaBackend, MediaSession, PlaybackState, ASYNC_TIMEOUT};
    use std::time::Duration;
    use windows::Foundation::{AsyncOperationCompletedHandler, AsyncStatus, IAsyncOperation};
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };
    use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    pub(super) struct ComGuard(bool);

    impl ComGuard {
        pub(super) fn init_mta() -> Result<Self, ()> {
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if hr.is_ok() {
                Ok(Self(true))
            } else if hr == RPC_E_CHANGED_MODE {
                Ok(Self(false))
            } else {
                Err(())
            }
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    #[derive(Clone)]
    pub(super) struct WinRtSession(GlobalSystemMediaTransportControlsSession);

    impl MediaSession for WinRtSession {
        fn status(&self) -> Option<PlaybackState> {
            let info = self.0.GetPlaybackInfo().ok()?;
            let status = info.PlaybackStatus().ok()?;
            if status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing {
                Some(PlaybackState::Playing)
            } else if status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused {
                Some(PlaybackState::Paused)
            } else {
                Some(PlaybackState::Other)
            }
        }

        fn try_pause(&self) -> bool {
            let Ok(op) = self.0.TryPauseAsync() else {
                return false;
            };
            await_async_op(op, ASYNC_TIMEOUT).unwrap_or(false)
        }

        fn try_play(&self) -> bool {
            let Ok(op) = self.0.TryPlayAsync() else {
                return false;
            };
            await_async_op(op, ASYNC_TIMEOUT).unwrap_or(false)
        }
    }

    pub(super) struct WinRtBackend;

    impl MediaBackend for WinRtBackend {
        type Session = WinRtSession;

        fn sessions(&self) -> Vec<Self::Session> {
            let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() else {
                return Vec::new();
            };
            let Some(mgr) = await_async_op(op, ASYNC_TIMEOUT) else {
                return Vec::new();
            };
            let Ok(list) = mgr.GetSessions() else {
                return Vec::new();
            };
            let count = list.Size().unwrap_or(0);
            let mut out = Vec::with_capacity(count as usize);
            for idx in 0..count {
                if let Ok(session) = list.GetAt(idx) {
                    out.push(WinRtSession(session));
                }
            }
            out
        }
    }

    fn await_async_op<T>(op: IAsyncOperation<T>, timeout: Duration) -> Option<T>
    where
        T: windows::core::RuntimeType + 'static,
    {
        if let Ok(status) = op.Status() {
            if status == AsyncStatus::Completed {
                return op.GetResults().ok();
            }
            if status == AsyncStatus::Error || status == AsyncStatus::Canceled {
                return None;
            }
        }

        let (tx, rx) = mpsc_signal();
        let handler = AsyncOperationCompletedHandler::new(move |_, _| {
            let _ = tx.try_send(());
            Ok(())
        });
        if op.SetCompleted(&handler).is_err() {
            return None;
        }

        if let Ok(status) = op.Status() {
            if status == AsyncStatus::Completed {
                return op.GetResults().ok();
            }
            if status == AsyncStatus::Error || status == AsyncStatus::Canceled {
                return None;
            }
        }

        match rx.recv_timeout(timeout) {
            Ok(()) => {
                if op.Status().ok() == Some(AsyncStatus::Completed) {
                    op.GetResults().ok()
                } else {
                    None
                }
            }
            Err(_) => {
                let _ = op.Cancel();
                None
            }
        }
    }

    fn mpsc_signal() -> (
        std::sync::mpsc::SyncSender<()>,
        std::sync::mpsc::Receiver<()>,
    ) {
        std::sync::mpsc::sync_channel(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[derive(Clone)]
    struct MockSession {
        state: Arc<Mutex<MockSessionState>>,
    }

    struct MockSessionState {
        status: PlaybackState,
        pause_result: bool,
        play_result: bool,
        pause_calls: usize,
        play_calls: usize,
        pause_hook: Option<Box<dyn FnMut() + Send>>,
    }

    impl MockSession {
        fn new(status: PlaybackState, pause_result: bool, play_result: bool) -> Self {
            Self {
                state: Arc::new(Mutex::new(MockSessionState {
                    status,
                    pause_result,
                    play_result,
                    pause_calls: 0,
                    play_calls: 0,
                    pause_hook: None,
                })),
            }
        }

        fn with_pause_hook(
            status: PlaybackState,
            pause_result: bool,
            hook: impl FnMut() + Send + 'static,
        ) -> Self {
            Self {
                state: Arc::new(Mutex::new(MockSessionState {
                    status,
                    pause_result,
                    play_result: true,
                    pause_calls: 0,
                    play_calls: 0,
                    pause_hook: Some(Box::new(hook)),
                })),
            }
        }

        fn status_val(&self) -> PlaybackState {
            self.state.lock().unwrap().status
        }

        fn pause_calls(&self) -> usize {
            self.state.lock().unwrap().pause_calls
        }

        fn play_calls(&self) -> usize {
            self.state.lock().unwrap().play_calls
        }

        fn set_status(&self, status: PlaybackState) {
            self.state.lock().unwrap().status = status;
        }
    }

    impl MediaSession for MockSession {
        fn status(&self) -> Option<PlaybackState> {
            Some(self.state.lock().unwrap().status)
        }

        fn try_pause(&self) -> bool {
            let hook = {
                let mut st = self.state.lock().unwrap();
                st.pause_calls += 1;
                st.pause_hook.take()
            };
            if let Some(mut f) = hook {
                f();
            }
            let mut st = self.state.lock().unwrap();
            if st.pause_result {
                st.status = PlaybackState::Paused;
            }
            st.pause_result
        }

        fn try_play(&self) -> bool {
            let mut st = self.state.lock().unwrap();
            st.play_calls += 1;
            if st.play_result {
                st.status = PlaybackState::Playing;
            }
            st.play_result
        }
    }

    struct MockBackend {
        sessions: Arc<Mutex<Vec<MockSession>>>,
    }

    impl MediaBackend for MockBackend {
        type Session = MockSession;

        fn sessions(&self) -> Vec<Self::Session> {
            self.sessions.lock().unwrap().clone()
        }
    }

    #[test]
    fn pause_and_resume_respect_playing_status_and_auto_resume_flag() {
        let playing_ok = MockSession::new(PlaybackState::Playing, true, true);
        let playing_fail = MockSession::new(PlaybackState::Playing, false, true);
        let already_paused = MockSession::new(PlaybackState::Paused, true, true);
        let stopped = MockSession::new(PlaybackState::Other, true, true);
        let playing_user_closed = MockSession::new(PlaybackState::Playing, true, true);

        let backend = MockBackend {
            sessions: Arc::new(Mutex::new(vec![
                playing_ok.clone(),
                playing_fail.clone(),
                already_paused.clone(),
                stopped.clone(),
                playing_user_closed.clone(),
            ])),
        };

        let active_gen = Arc::new(AtomicU64::new(1));
        let mut worker = DuckWorkerState::new(active_gen.clone());

        // Pause gen 1: only Playing sessions receive try_pause; only pause_result==true are stored.
        worker.handle_pause(&backend, 1);
        assert_eq!(playing_ok.pause_calls(), 1);
        assert_eq!(playing_fail.pause_calls(), 1);
        assert_eq!(already_paused.pause_calls(), 0);
        assert_eq!(stopped.pause_calls(), 0);
        assert_eq!(playing_user_closed.pause_calls(), 1);
        assert_eq!(worker.paused_gen, 1);
        assert_eq!(worker.paused_sessions.len(), 2);

        // If user manually unpaused/closed one session before Resume, Resume skips it.
        playing_user_closed.set_status(PlaybackState::Playing);
        // Mismatched gen must NOT resume or clear gen 1 sessions.
        worker.handle_resume(&backend, 99, true);
        assert_eq!(playing_ok.play_calls(), 0);
        assert_eq!(worker.paused_sessions.len(), 2);

        // Resume gen 1 with auto_resume = true resumes only stored session still Paused, then clears.
        active_gen.store(0, Ordering::Release);
        worker.handle_resume(&backend, 1, true);
        assert_eq!(playing_ok.play_calls(), 1);
        assert_eq!(playing_ok.status_val(), PlaybackState::Playing);
        assert_eq!(playing_fail.play_calls(), 0);
        assert_eq!(already_paused.play_calls(), 0);
        assert_eq!(playing_user_closed.play_calls(), 0);
        assert!(worker.paused_sessions.is_empty());
        assert_eq!(worker.paused_gen, 0);

        // Second cycle with auto_resume = false leaves media paused and clears stored sessions.
        playing_ok.set_status(PlaybackState::Playing);
        active_gen.store(2, Ordering::Release);
        worker.handle_pause(&backend, 2);
        assert_eq!(playing_ok.pause_calls(), 2);
        assert_eq!(playing_ok.status_val(), PlaybackState::Paused);
        active_gen.store(0, Ordering::Release);
        worker.handle_resume(&backend, 2, false);
        assert_eq!(playing_ok.play_calls(), 1, "auto_resume=false must not call try_play");
        assert_eq!(playing_ok.status_val(), PlaybackState::Paused);
        assert!(worker.paused_sessions.is_empty());
        assert_eq!(worker.paused_gen, 0);
    }

    #[test]
    fn active_gen_fencing_skips_stale_pause_and_undoes_late_in_flight_pause() {
        // 1. Stale Pause where recording already ended before worker runs is skipped completely.
        let idle_session = MockSession::new(PlaybackState::Playing, true, true);
        let backend_stale = MockBackend {
            sessions: Arc::new(Mutex::new(vec![idle_session.clone()])),
        };
        let active_gen = Arc::new(AtomicU64::new(0));
        let mut worker = DuckWorkerState::new(active_gen.clone());
        worker.handle_pause(&backend_stale, 5);
        assert_eq!(idle_session.pause_calls(), 0);
        assert_eq!(idle_session.status_val(), PlaybackState::Playing);

        // 2. Rapid tap-release while TryPauseAsync is in flight: worker immediately undoes it
        //    so media never gets stuck paused, even across full MediaDuck worker thread + Shutdown.
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let racing_session = MockSession::with_pause_hook(PlaybackState::Playing, true, move || {
            let _ = entered_tx.send(());
            let _ = release_rx.recv();
        });
        let sessions = Arc::new(Mutex::new(vec![racing_session.clone()]));
        let duck = MediaDuck::spawn_with_backend({
            let sessions = sessions.clone();
            move || Some(((), MockBackend { sessions }))
        });

        duck.pause(7);
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        // Recording ends/cancels before TryPauseAsync finishes!
        duck.resume(7, true);
        release_tx.send(()).unwrap();
        duck.shutdown();

        assert_eq!(racing_session.pause_calls(), 1);
        assert_eq!(
            racing_session.play_calls(),
            1,
            "late in-flight TryPauseAsync must be immediately undone"
        );
        assert_eq!(racing_session.status_val(), PlaybackState::Playing);
    }

    #[test]
    fn media_duck_channel_and_shutdown_are_idempotent_and_non_blocking() {
        let (paused_tx, paused_rx) = mpsc::channel();
        let session = MockSession::with_pause_hook(PlaybackState::Playing, true, move || {
            let _ = paused_tx.send(());
        });
        let sessions = Arc::new(Mutex::new(vec![session.clone()]));
        let duck = MediaDuck::spawn_with_backend(move || Some(((), MockBackend { sessions })));

        duck.pause(1);
        paused_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        duck.resume(1, true);
        duck.resume(1, true); // duplicate resume for same gen is a safe no-op
        duck.shutdown();
        duck.shutdown(); // idempotent
        duck.pause(2); // safe no-op after shutdown

        assert_eq!(session.pause_calls(), 1);
        assert_eq!(session.play_calls(), 1);
        assert_eq!(session.status_val(), PlaybackState::Playing);

        // Immediate pause+resume before worker runs fences out the pause completely.
        let instant_session = MockSession::new(PlaybackState::Playing, true, true);
        let instant_sessions = Arc::new(Mutex::new(vec![instant_session.clone()]));
        let duck2 = MediaDuck::spawn_with_backend(move || {
            Some(((), MockBackend { sessions: instant_sessions }))
        });
        duck2.pause(1);
        duck2.resume(1, true);
        duck2.shutdown();
        assert_eq!(instant_session.pause_calls(), 0);
        assert_eq!(instant_session.play_calls(), 0);
        assert_eq!(instant_session.status_val(), PlaybackState::Playing);
    }
}
