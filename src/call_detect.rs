//! Pure-Rust read-only WASAPI active call detector.
//!
//! Enumerates active Windows audio session metadata (`IAudioSessionManager2` /
//! `IAudioSessionControl2`) across capture and render endpoints to detect live
//! conferencing calls in desktop apps or browser tabs without ever opening or
//! recording any audio stream.


use std::time::{Duration, Instant};

/// Default polling interval between WASAPI session inspections.
pub const POLL_INTERVAL: Duration = Duration::from_secs(5);

/// Duration for "Snooze 30m" call-detection prompt suppression.
pub const SNOOZE_DURATION: Duration = Duration::from_secs(30 * 60);

/// Metadata describing an active conferencing call detected via WASAPI sessions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedCall {
    pub app_name: String,
    pub process_name: String,
    pub pid: u32,
    pub window_title: Option<String>,
}

/// Returns the human-friendly conferencing app name if `process_name` (basename, any case)
/// matches a known desktop conferencing client.
pub fn match_conferencing_process(process_name: &str) -> Option<&'static str> {
    let lower = process_name.trim().to_ascii_lowercase();
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    match stem {
        "zoom" | "cpthost" => Some("Zoom"),
        "ms-teams" | "teams" => Some("Microsoft Teams"),
        "discord" | "discordptb" | "discordcanary" => Some("Discord"),
        "slack" => Some("Slack"),
        "ciscocollabhost" | "atmgr" | "ciscojabber" => Some("Webex"),
        _ if stem.contains("webex") => Some("Webex"),
        _ => None,
    }
}

/// Returns `true` when `process_name` is a known desktop web browser executable.
pub fn is_browser_process(process_name: &str) -> bool {
    let lower = process_name.trim().to_ascii_lowercase();
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    matches!(
        stem,
        "chrome"
            | "msedge"
            | "firefox"
            | "brave"
            | "opera"
            | "vivaldi"
            | "arc"
            | "chromium"
            | "waterfox"
            | "floorp"
            | "zen"
    )
}

/// WASAPI endpoint signal summary aggregated per process ID.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioSessionSignals {
    pub has_active_capture: bool,
    pub has_comm_render: bool,
    pub has_console_render: bool,
}

/// Candidate audio process inspected by the strict call detector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateAudioProcess {
    pub pid: u32,
    pub process_name: String,
    pub signals: AudioSessionSignals,
    pub window_titles: Vec<String>,
}

fn is_chat_hybrid_stem(stem: &str) -> bool {
    matches!(stem, "slack" | "discord" | "discordptb" | "discordcanary")
}

fn is_teams_stem(stem: &str) -> bool {
    matches!(stem, "ms-teams" | "teams")
}

fn is_idle_teams_title(lower: &str) -> bool {
    let trimmed = lower.trim();
    trimmed.starts_with("chat |")
        || trimmed.starts_with("activity |")
        || trimmed.starts_with("calendar |")
}

/// Matches a browser top-level window title against known web conferencing services.
pub fn match_conferencing_browser_title(title: &str) -> Option<&'static str> {
    let lower = title.to_ascii_lowercase();
    // A Google Meet tab is titled "Meet - abc-defg-hij" or "Meet - Weekly sync".
    if lower.contains("google meet")
        || lower.starts_with("meet - ")
        || lower.starts_with("meet \u{2013} ")
    {
        Some("Google Meet")
    } else if lower.contains("zoom meeting") {
        Some("Zoom")
    } else if lower.contains("microsoft teams") && !is_idle_teams_title(&lower) {
        Some("Microsoft Teams")
    } else if lower.contains("whereby.com")
        || lower.contains(" - whereby")
        || lower.contains("| whereby")
        || lower.contains("— whereby")
    {
        Some("Whereby")
    } else if lower.contains("slack") && lower.contains("huddle") {
        Some("Slack Huddle")
    } else {
        None
    }
}

/// Classifies an active WASAPI audio session using strict capture/communications endpoint signals.
pub fn classify_audio_session_with_signals(
    process_name: &str,
    window_titles: &[String],
    pid: u32,
    signals: AudioSessionSignals,
) -> Option<DetectedCall> {
    let normalized = process_name.trim().to_ascii_lowercase();
    if normalized.is_empty() {
        return None;
    }
    let stem = normalized.strip_suffix(".exe").unwrap_or(&normalized);
    if let Some(app_name) = match_conferencing_process(&normalized) {
        if is_chat_hybrid_stem(stem) {
            if !signals.has_active_capture {
                return None;
            }
        } else if !signals.has_active_capture && !signals.has_comm_render {
            return None;
        }
        if is_teams_stem(stem) && !signals.has_active_capture {
            let non_empty: Vec<&str> = window_titles
                .iter()
                .map(|t| t.trim())
                .filter(|t| !t.is_empty())
                .collect();
            if !non_empty.is_empty()
                && non_empty
                    .iter()
                    .all(|t| is_idle_teams_title(&t.to_ascii_lowercase()))
            {
                return None;
            }
        }
        let window_title = window_titles
            .iter()
            .find(|t| !t.trim().is_empty())
            .cloned();
        return Some(DetectedCall {
            app_name: app_name.to_owned(),
            process_name: normalized,
            pid,
            window_title,
        });
    }
    if is_browser_process(&normalized) {
        if !signals.has_active_capture {
            return None;
        }
        for title in window_titles {
            if let Some(app_name) = match_conferencing_browser_title(title) {
                return Some(DetectedCall {
                    app_name: app_name.to_owned(),
                    process_name: normalized,
                    pid,
                    window_title: Some(title.clone()),
                });
            }
        }
    }
    None
}

/// Resolve the strongest live conferencing call across aggregated candidate audio processes,
/// sharing visible top-level window titles across same-executable browser and Teams processes so
/// multi-process audio child PIDs match their main window title.
pub fn resolve_candidate_sessions(candidates: &[CandidateAudioProcess]) -> Option<DetectedCall> {
    let mut sibling_titles: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    for c in candidates {
        let norm = c.process_name.trim().to_ascii_lowercase();
        let stem = norm.strip_suffix(".exe").unwrap_or(&norm);
        if (is_browser_process(&norm) || is_teams_stem(stem)) && !c.window_titles.is_empty() {
            sibling_titles
                .entry(norm)
                .or_default()
                .extend(c.window_titles.iter().cloned());
        }
    }

    // Check active-capture sessions first (strongest signal), then comm-render sessions.
    for require_capture in [true, false] {
        for c in candidates {
            if require_capture && !c.signals.has_active_capture {
                continue;
            }
            if !require_capture && c.signals.has_active_capture {
                continue;
            }
            let norm = c.process_name.trim().to_ascii_lowercase();
            let stem = norm.strip_suffix(".exe").unwrap_or(&norm);
            let fallback_titles = if (is_browser_process(&norm) || is_teams_stem(stem))
                && c.window_titles.is_empty()
            {
                sibling_titles.get(&norm).map(Vec::as_slice).unwrap_or(&[])
            } else {
                c.window_titles.as_slice()
            };
            if let Some(call) =
                classify_audio_session_with_signals(&norm, fallback_titles, c.pid, c.signals)
            {
                return Some(call);
            }
        }
    }
    None
}

/// Classifies an active WASAPI audio session assuming active microphone capture.
#[cfg(test)]
pub fn classify_audio_session(
    process_name: &str,
    window_titles: &[String],
    pid: u32,
) -> Option<DetectedCall> {
    classify_audio_session_with_signals(
        process_name,
        window_titles,
        pid,
        AudioSessionSignals {
            has_active_capture: true,
            has_comm_render: false,
            has_console_render: false,
        },
    )
}

/// Stateful monitor managing the 5-second WASAPI poll cadence, 30-minute snooze,
/// and per-call dismissal state.
#[derive(Debug)]
pub struct CallDetectMonitor {
    poll_interval: Duration,
    last_poll: Option<Instant>,
    snoozed_until: Option<Instant>,
    dismissed_call_key: Option<(u32, String)>,
    active_call: Option<DetectedCall>,
}

impl Default for CallDetectMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl CallDetectMonitor {
    pub fn new() -> Self {
        Self {
            poll_interval: POLL_INTERVAL,
            last_poll: None,
            snoozed_until: None,
            dismissed_call_key: None,
            active_call: None,
        }
    }

    /// Suppresses call auto-detect prompts for 30 minutes.
    pub fn snooze_30m(&mut self) {
        self.snooze_for(Instant::now(), SNOOZE_DURATION);
    }

    /// Suppresses call auto-detect prompts for `duration` starting at `now`.
    pub fn snooze_for(&mut self, now: Instant, duration: Duration) {
        self.snoozed_until = Some(now + duration);
        self.active_call = None;
    }

    pub fn is_snoozed_at(&self, now: Instant) -> bool {
        self.snoozed_until.is_some_and(|until| now < until)
    }

    /// Dismisses the currently detected call so it will not re-trigger until the call ends.
    pub fn dismiss_current(&mut self) {
        if let Some(call) = self.active_call.take() {
            self.dismissed_call_key = Some((call.pid, call.app_name));
        }
    }

    /// Returns the currently visible detected call, if any.
    #[cfg(test)]
    pub fn active_call(&self) -> Option<&DetectedCall> {
        self.active_call.as_ref()
    }

    /// Polls WASAPI sessions if `poll_interval` has elapsed, `enabled` is true, no meeting
    /// is currently recording, and snooze is not active.
    pub fn poll_if_due(&mut self, enabled: bool, meeting_recording: bool) -> Option<&DetectedCall> {
        self.poll_if_due_with(Instant::now(), enabled, meeting_recording, poll_active_call)
    }

    /// Testable polling step with injectable clock and session probe.
    pub fn poll_if_due_with<F>(
        &mut self,
        now: Instant,
        enabled: bool,
        meeting_recording: bool,
        probe: F,
    ) -> Option<&DetectedCall>
    where
        F: FnOnce() -> Option<DetectedCall>,
    {
        if !enabled || meeting_recording || self.is_snoozed_at(now) {
            self.active_call = None;
            return None;
        }
        if self.snoozed_until.is_some_and(|until| now >= until) {
            self.snoozed_until = None;
        }
        if let Some(last) = self.last_poll {
            if now.saturating_duration_since(last) < self.poll_interval {
                return self.active_call.as_ref();
            }
        }
        self.last_poll = Some(now);
        match probe() {
            Some(call) => {
                let key = (call.pid, call.app_name.clone());
                if self.dismissed_call_key.as_ref() == Some(&key) {
                    self.active_call = None;
                } else {
                    self.dismissed_call_key = None;
                    self.active_call = Some(call);
                }
            }
            None => {
                self.dismissed_call_key = None;
                self.active_call = None;
            }
        }
        self.active_call.as_ref()
    }
}

/// Performs a single read-only WASAPI check for an active conferencing call.
///
/// Inspects active audio session process IDs across default capture and render endpoints
/// (`eCommunications` and `eConsole`) without opening or capturing any audio stream.
pub fn poll_active_call() -> Option<DetectedCall> {
    #[cfg(windows)]
    {
        win::poll_active_call_win()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
mod win {
    use super::{
        is_browser_process, is_teams_stem, resolve_candidate_sessions, AudioSessionSignals,
        CandidateAudioProcess, DetectedCall,
    };
    use std::collections::{HashMap, HashSet};
    use windows::core::Interface;
    use windows::Win32::Media::Audio::{
        eCapture, eCommunications, eConsole, eRender, AudioSessionStateActive,
        IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED,
    };
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
        IsWindowVisible,
    };

    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    fn process_image_basename(pid: u32) -> Option<String> {
        if pid == 0 {
            return None;
        }
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return None;
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(handle);
            if ok == 0 || len == 0 {
                return None;
            }
            let full = String::from_utf16_lossy(&buf[..len as usize]);
            std::path::Path::new(&full)
                .file_name()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
        }
    }

    fn visible_window_titles_by_pid() -> HashMap<u32, Vec<String>> {
        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
            let titles_by_pid = unsafe { &mut *(lparam as *mut HashMap<u32, Vec<String>>) };
            if unsafe { IsWindowVisible(hwnd) } == 0 {
                return 1;
            }
            let len = unsafe { GetWindowTextLengthW(hwnd) };
            if len <= 0 {
                return 1;
            }
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
            if pid == 0 {
                return 1;
            }
            let mut buf = [0u16; 256];
            let copied = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
            if copied > 0 {
                let title = String::from_utf16_lossy(&buf[..(copied as usize).min(buf.len())]);
                let trimmed = title.trim();
                if !trimmed.is_empty() {
                    titles_by_pid.entry(pid).or_default().push(trimmed.to_owned());
                }
            }
            1
        }

        let mut titles_by_pid: HashMap<u32, Vec<String>> = HashMap::new();
        unsafe {
            let _ = EnumWindows(
                Some(enum_proc),
                (&mut titles_by_pid as *mut HashMap<u32, Vec<String>>) as LPARAM,
            );
        }
        titles_by_pid
    }

    fn endpoint_id(
        enumerator: &IMMDeviceEnumerator,
        flow: windows::Win32::Media::Audio::EDataFlow,
        role: windows::Win32::Media::Audio::ERole,
    ) -> Option<String> {
        let device = unsafe { enumerator.GetDefaultAudioEndpoint(flow, role) }.ok()?;
        let raw_id = unsafe { device.GetId() }.ok()?;
        let text = unsafe { raw_id.to_string() }.ok();
        unsafe { CoTaskMemFree(Some(raw_id.0 as *const _)) };
        text
    }

    fn record_active_session_pids(
        enumerator: &IMMDeviceEnumerator,
        flow: windows::Win32::Media::Audio::EDataFlow,
        role: windows::Win32::Media::Audio::ERole,
        own_pid: u32,
        signals_by_pid: &mut HashMap<u32, AudioSessionSignals>,
        order: &mut Vec<u32>,
    ) {
        let Ok(device) = (unsafe { enumerator.GetDefaultAudioEndpoint(flow, role) }) else {
            return;
        };
        let Ok(manager) = (unsafe { device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) })
        else {
            return;
        };
        let Ok(sessions) = (unsafe { manager.GetSessionEnumerator() }) else {
            return;
        };
        let Ok(count) = (unsafe { sessions.GetCount() }) else {
            return;
        };
        for idx in 0..count {
            let Ok(control) = (unsafe { sessions.GetSession(idx) }) else {
                continue;
            };
            let Ok(state) = (unsafe { control.GetState() }) else {
                continue;
            };
            if state != AudioSessionStateActive {
                continue;
            }
            let Ok(control2) = control.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let Ok(pid) = (unsafe { control2.GetProcessId() }) else {
                continue;
            };
            if pid == 0 || pid == own_pid {
                continue;
            }
            let entry = signals_by_pid.entry(pid).or_insert_with(|| {
                order.push(pid);
                AudioSessionSignals::default()
            });
            if flow == eCapture {
                entry.has_active_capture = true;
            } else if role == eCommunications {
                entry.has_comm_render = true;
            } else {
                entry.has_console_render = true;
            }
        }
    }

    pub(super) fn poll_active_call_win() -> Option<DetectedCall> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let _com = ComGuard(hr.is_ok());

        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()?;

        let own_pid = std::process::id();
        let mut signals_by_pid: HashMap<u32, AudioSessionSignals> = HashMap::new();
        let mut pid_order: Vec<u32> = Vec::new();

        // Only treat `eRender / eCommunications` as a dedicated communications signal when it
        // resolves to a distinct audio endpoint from default playback (`eConsole`); when both
        // point to the same shared speaker/headset, every desktop chime or media stream appears
        // on `eCommunications` and would cause false call popups.
        let comm_render_distinct = match (
            endpoint_id(&enumerator, eRender, eCommunications),
            endpoint_id(&enumerator, eRender, eConsole),
        ) {
            (Some(comm_id), Some(console_id)) => comm_id != console_id,
            (Some(_), None) => true,
            _ => false,
        };

        let mut endpoints: Vec<(
            windows::Win32::Media::Audio::EDataFlow,
            windows::Win32::Media::Audio::ERole,
        )> = vec![(eCapture, eCommunications), (eCapture, eConsole), (eRender, eConsole)];
        if comm_render_distinct {
            endpoints.insert(2, (eRender, eCommunications));
        }
        for (flow, role) in endpoints {
            record_active_session_pids(
                &enumerator,
                flow,
                role,
                own_pid,
                &mut signals_by_pid,
                &mut pid_order,
            );
        }
        if pid_order.is_empty() {
            return None;
        }

        let mut proc_by_pid: HashMap<u32, String> = HashMap::new();
        let mut sibling_title_procs: HashSet<String> = HashSet::new();
        let mut needs_windows = false;

        for &pid in &pid_order {
            if let Some(proc_name) = process_image_basename(pid) {
                let sig = signals_by_pid.get(&pid).copied().unwrap_or_default();
                let stem = proc_name.strip_suffix(".exe").unwrap_or(&proc_name);
                if (is_browser_process(&proc_name) && sig.has_active_capture) || is_teams_stem(stem)
                {
                    sibling_title_procs.insert(proc_name.clone());
                    needs_windows = true;
                }
                proc_by_pid.insert(pid, proc_name);
            }
        }

        let mut titles_by_pid = if needs_windows {
            visible_window_titles_by_pid()
        } else {
            HashMap::new()
        };

        let mut candidates: Vec<CandidateAudioProcess> = Vec::with_capacity(pid_order.len());
        for pid in pid_order {
            let Some(proc_name) = proc_by_pid.get(&pid).cloned() else {
                continue;
            };
            let signals = signals_by_pid.get(&pid).copied().unwrap_or_default();
            let window_titles = titles_by_pid.remove(&pid).unwrap_or_default();
            candidates.push(CandidateAudioProcess {
                pid,
                process_name: proc_name,
                signals,
                window_titles,
            });
        }

        // Attach visible top-level windows from sibling processes for multi-process browsers
        // (Chromium/Firefox audio child PIDs) and Microsoft Teams (WebView2/Electron).
        if !sibling_title_procs.is_empty() {
            for (win_pid, titles) in titles_by_pid {
                if let Some(proc_name) = process_image_basename(win_pid) {
                    if sibling_title_procs.contains(&proc_name) {
                        candidates.push(CandidateAudioProcess {
                            pid: win_pid,
                            process_name: proc_name,
                            signals: AudioSessionSignals::default(),
                            window_titles: titles,
                        });
                    }
                }
            }
        }

        resolve_candidate_sessions(&candidates)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_known_conferencing_processes_case_insensitively() {
        assert_eq!(match_conferencing_process("Zoom.exe"), Some("Zoom"));
        assert_eq!(match_conferencing_process("ms-teams.exe"), Some("Microsoft Teams"));
        assert_eq!(match_conferencing_process("Teams.exe"), Some("Microsoft Teams"));
        assert_eq!(match_conferencing_process("Discord.exe"), Some("Discord"));
        assert_eq!(match_conferencing_process("slack.exe"), Some("Slack"));
        assert_eq!(match_conferencing_process("Webex.exe"), Some("Webex"));
        assert_eq!(match_conferencing_process("WebexHost.exe"), Some("Webex"));
        assert_eq!(match_conferencing_process("CiscoCollabHost.exe"), Some("Webex"));

        assert_eq!(match_conferencing_process("spotify.exe"), None);
        assert_eq!(match_conferencing_process("notepad.exe"), None);
        assert_eq!(match_conferencing_process("chrome.exe"), None);
    }

    #[test]
    fn matches_conferencing_browser_titles_and_ignores_unrelated_tabs() {
        let meet = classify_audio_session(
            "chrome.exe",
            &[
                "Inbox - Gmail - Google Chrome".into(),
                "Meet - abc-defg-hij - Google Meet - Google Chrome".into(),
            ],
            4200,
        )
        .expect("should detect Google Meet");
        assert_eq!(meet.app_name, "Google Meet");
        assert_eq!(meet.pid, 4200);

        // Meet tabs often carry only the short name.
        for title in ["Meet - abc-defg-hij - Google Chrome", "Meet \u{2013} Weekly sync - Google Chrome"] {
            let call = classify_audio_session("chrome.exe", &[title.into()], 4207);
            assert_eq!(call.map(|c| c.app_name).as_deref(), Some("Google Meet"), "{title}");
        }
        for title in ["Meet the team - Google Chrome", "Track Meet - Results - Google Chrome"] {
            assert_eq!(classify_audio_session("chrome.exe", &[title.into()], 4208), None, "{title}");
        }

        let zoom_web = classify_audio_session(
            "msedge.exe",
            &["Weekly Sync - Zoom Meeting - Microsoft Edge".into()],
            4201,
        )
        .expect("should detect Zoom web meeting");
        assert_eq!(zoom_web.app_name, "Zoom");

        let teams_web = classify_audio_session(
            "firefox.exe",
            &["Weekly Sync | Microsoft Teams — Mozilla Firefox".into()],
            4202,
        )
        .expect("should detect active Teams web call");
        assert_eq!(teams_web.app_name, "Microsoft Teams");

        let huddle = classify_audio_session(
            "brave.exe",
            &["#eng - Slack Huddle - Brave".into()],
            4203,
        )
        .expect("should detect Slack Huddle");
        assert_eq!(huddle.app_name, "Slack Huddle");

        let whereby = classify_audio_session(
            "chrome.exe",
            &["Team Room - Whereby - Google Chrome".into()],
            4204,
        )
        .expect("should detect Whereby");
        assert_eq!(whereby.app_name, "Whereby");

        assert_eq!(
            classify_audio_session(
                "chrome.exe",
                &["Lo-fi Hip Hop Radio - YouTube - Google Chrome".into()],
                4205,
            ),
            None
        );
        // Non-browser process with "Google Meet" title is not treated as browser unless process matches.
        assert_eq!(
            classify_audio_session("notepad.exe", &["Google Meet notes.txt".into()], 4206),
            None
        );
    }

    #[test]
    fn monitor_enforces_5s_poll_interval_snooze_30m_and_dismissal() {
        let mut monitor = CallDetectMonitor::new();
        let t0 = Instant::now();
        let zoom_call = DetectedCall {
            app_name: "Zoom".into(),
            process_name: "zoom.exe".into(),
            pid: 1001,
            window_title: None,
        };

        // Disabled or recording suppresses polling completely.
        let mut probe_calls = 0usize;
        assert!(monitor
            .poll_if_due_with(t0, false, false, || {
                probe_calls += 1;
                Some(zoom_call.clone())
            })
            .is_none());
        assert!(monitor
            .poll_if_due_with(t0, true, true, || {
                probe_calls += 1;
                Some(zoom_call.clone())
            })
            .is_none());
        assert_eq!(probe_calls, 0);

        // First enabled poll detects the active call.
        let detected = monitor
            .poll_if_due_with(t0, true, false, || {
                probe_calls += 1;
                Some(zoom_call.clone())
            })
            .cloned();
        assert_eq!(detected, Some(zoom_call.clone()));
        assert_eq!(probe_calls, 1);

        // Within 5s poll interval, cached result is returned without re-probing.
        let cached = monitor
            .poll_if_due_with(t0 + Duration::from_secs(3), true, false, || {
                probe_calls += 1;
                None
            })
            .cloned();
        assert_eq!(cached, Some(zoom_call.clone()));
        assert_eq!(probe_calls, 1);

        // Dismissing hides the same call across subsequent polls until the call ends.
        monitor.dismiss_current();
        assert!(monitor.active_call().is_none());
        assert!(monitor
            .poll_if_due_with(t0 + Duration::from_secs(6), true, false, || {
                probe_calls += 1;
                Some(zoom_call.clone())
            })
            .is_none());
        assert_eq!(probe_calls, 2);

        // Call ends -> clears dismissal; a fresh call is detected again.
        assert!(monitor
            .poll_if_due_with(t0 + Duration::from_secs(12), true, false, || None)
            .is_none());
        assert_eq!(
            monitor
                .poll_if_due_with(t0 + Duration::from_secs(18), true, false, || {
                    Some(zoom_call.clone())
                })
                .cloned(),
            Some(zoom_call.clone())
        );

        // Snooze 30m suppresses all detection until the 30-minute window expires.
        let snooze_start = t0 + Duration::from_secs(20);
        monitor.snooze_for(snooze_start, SNOOZE_DURATION);
        assert!(monitor.is_snoozed_at(snooze_start + Duration::from_secs(60)));
        assert!(monitor
            .poll_if_due_with(snooze_start + Duration::from_secs(29 * 60), true, false, || {
                panic!("must not probe while snoozed")
            })
            .is_none());
        assert!(!monitor.is_snoozed_at(snooze_start + SNOOZE_DURATION));
        assert_eq!(
            monitor
                .poll_if_due_with(snooze_start + SNOOZE_DURATION, true, false, || {
                    Some(zoom_call.clone())
                })
                .cloned(),
            Some(zoom_call)
        );
    }

    #[test]
    fn strict_signals_reject_render_only_pings_false_titles_and_support_browser_child_pids() {
        let console_only = AudioSessionSignals {
            has_active_capture: false,
            has_comm_render: false,
            has_console_render: true,
        };
        let comm_render_only = AudioSessionSignals {
            has_active_capture: false,
            has_comm_render: true,
            has_console_render: false,
        };
        let active_mic = AudioSessionSignals {
            has_active_capture: true,
            has_comm_render: false,
            has_console_render: true,
        };

        // Slack / Discord notification pings & video playback (render-only) must NOT fire!
        assert_eq!(
            classify_audio_session_with_signals("slack.exe", &[], 101, console_only),
            None
        );
        assert_eq!(
            classify_audio_session_with_signals("discord.exe", &[], 102, comm_render_only),
            None
        );
        assert_eq!(
            classify_audio_session_with_signals("slack.exe", &[], 101, active_mic)
                .map(|c| c.app_name),
            Some("Slack".into())
        );
        assert_eq!(
            classify_audio_session_with_signals("discord.exe", &[], 102, active_mic)
                .map(|c| c.app_name),
            Some("Discord".into())
        );

        // Dedicated hosts (Zoom) detect on active mic OR eCommunications (muted mic in live call),
        // but reject plain eConsole chimes.
        assert_eq!(
            classify_audio_session_with_signals("zoom.exe", &[], 201, console_only),
            None
        );
        assert_eq!(
            classify_audio_session_with_signals("zoom.exe", &[], 201, comm_render_only)
                .map(|c| c.app_name),
            Some("Zoom".into())
        );
        // Teams desktop idle Chat tab without active mic must NOT fire.
        assert_eq!(
            classify_audio_session_with_signals(
                "ms-teams.exe",
                &["Chat | Microsoft Teams".into()],
                202,
                comm_render_only,
            ),
            None
        );

        // Browser tabs with false-positive words ("whereby", "huddle") or render-only must NOT fire!
        assert_eq!(
            classify_audio_session_with_signals(
                "chrome.exe",
                &["A law whereby people prosper - YouTube - Google Chrome".into()],
                301,
                active_mic,
            ),
            None
        );
        assert_eq!(
            classify_audio_session_with_signals(
                "chrome.exe",
                &["Team huddle notes - Notion - Google Chrome".into()],
                302,
                active_mic,
            ),
            None
        );
        assert_eq!(
            classify_audio_session_with_signals(
                "chrome.exe",
                &["Meet - abc-defg-hij - Google Meet - Google Chrome".into()],
                303,
                console_only,
            ),
            None
        );
        assert_eq!(
            classify_audio_session_with_signals(
                "chrome.exe",
                &["Chat | Microsoft Teams - Google Chrome".into()],
                304,
                active_mic,
            ),
            None
        );
        // Browser child-PID mic capture resolves against visible top-level window of same browser exe!
        let resolved = resolve_candidate_sessions(&[
            CandidateAudioProcess {
                pid: 4001,
                process_name: "chrome.exe".into(),
                signals: active_mic,
                window_titles: vec![], // Chromium audio utility subprocess has no HWND
            },
            CandidateAudioProcess {
                pid: 4000,
                process_name: "chrome.exe".into(),
                signals: AudioSessionSignals::default(),
                window_titles: vec!["Meet - abc-defg-hij - Google Meet - Google Chrome".into()],
            },
        ]);
        let detected = resolved.expect("child-PID browser mic capture should match main browser HWND");
        assert_eq!(detected.app_name, "Google Meet");

        // Multi-process Teams: audio child PID with comm render + sibling main window "Chat | Microsoft Teams" must NOT fire!
        let idle_teams_multi = resolve_candidate_sessions(&[
            CandidateAudioProcess {
                pid: 5001,
                process_name: "ms-teams.exe".into(),
                signals: comm_render_only,
                window_titles: vec![],
            },
            CandidateAudioProcess {
                pid: 5000,
                process_name: "ms-teams.exe".into(),
                signals: AudioSessionSignals::default(),
                window_titles: vec!["Chat | Microsoft Teams".into()],
            },
        ]);
        assert_eq!(idle_teams_multi, None);

        // Multi-process Teams with real meeting sibling window + comm render DOES detect.
        let active_teams_multi = resolve_candidate_sessions(&[
            CandidateAudioProcess {
                pid: 5002,
                process_name: "ms-teams.exe".into(),
                signals: comm_render_only,
                window_titles: vec![],
            },
            CandidateAudioProcess {
                pid: 5000,
                process_name: "ms-teams.exe".into(),
                signals: AudioSessionSignals::default(),
                window_titles: vec!["Weekly Sync | Microsoft Teams".into()],
            },
        ]);
        assert_eq!(
            active_teams_multi.map(|c| c.app_name),
            Some("Microsoft Teams".into())
        );
    }
}
