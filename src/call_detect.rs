//! Pure-Rust read-only WASAPI active call detector.
//!
//! Enumerates active Windows audio session metadata (`IAudioSessionManager2` /
//! `IAudioSessionControl2`) across capture and render endpoints to detect live
//! conferencing calls in desktop apps or browser tabs without ever opening or
//! recording any audio stream.

#![allow(dead_code)]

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

/// Matches a browser top-level window title against known web conferencing services.
pub fn match_conferencing_browser_title(title: &str) -> Option<&'static str> {
    let lower = title.to_ascii_lowercase();
    if lower.contains("google meet") {
        Some("Google Meet")
    } else if lower.contains("zoom meeting") {
        Some("Zoom")
    } else if lower.contains("microsoft teams") {
        Some("Microsoft Teams")
    } else if lower.contains("whereby") {
        Some("Whereby")
    } else if lower.contains("huddle") {
        Some("Slack Huddle")
    } else {
        None
    }
}

/// Classifies an active WASAPI audio session by executable name and (for browsers)
/// visible window titles.
pub fn classify_audio_session(
    process_name: &str,
    window_titles: &[String],
    pid: u32,
) -> Option<DetectedCall> {
    let normalized = process_name.trim().to_ascii_lowercase();
    if normalized.is_empty() {
        return None;
    }
    if let Some(app_name) = match_conferencing_process(&normalized) {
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

    pub fn with_poll_interval(poll_interval: Duration) -> Self {
        Self {
            poll_interval,
            ..Self::new()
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

    /// Clears any active snooze timer.
    pub fn clear_snooze(&mut self) {
        self.snoozed_until = None;
    }

    /// Returns `true` if call detection is currently snoozed.
    pub fn is_snoozed(&self) -> bool {
        self.is_snoozed_at(Instant::now())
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
    use super::{classify_audio_session, is_browser_process, DetectedCall};
    use std::collections::HashSet;
    use windows::core::Interface;
    use windows::Win32::Media::Audio::{
        eCapture, eCommunications, eConsole, eRender, AudioSessionStateActive,
        IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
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

    fn visible_window_titles_for_pid(target_pid: u32) -> Vec<String> {
        struct Context {
            target_pid: u32,
            titles: Vec<String>,
        }

        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
            let ctx = unsafe { &mut *(lparam as *mut Context) };
            if unsafe { IsWindowVisible(hwnd) } == 0 {
                return 1;
            }
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
            if pid != ctx.target_pid {
                return 1;
            }
            let len = unsafe { GetWindowTextLengthW(hwnd) };
            if len <= 0 {
                return 1;
            }
            let mut buf = [0u16; 256];
            let copied = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
            if copied > 0 {
                let title = String::from_utf16_lossy(&buf[..(copied as usize).min(buf.len())]);
                let trimmed = title.trim();
                if !trimmed.is_empty() {
                    ctx.titles.push(trimmed.to_owned());
                }
            }
            1
        }

        let mut ctx = Context {
            target_pid,
            titles: Vec::new(),
        };
        unsafe {
            let _ = EnumWindows(Some(enum_proc), (&mut ctx as *mut Context) as LPARAM);
        }
        ctx.titles
    }

    fn collect_active_session_pids(
        enumerator: &IMMDeviceEnumerator,
        flow: windows::Win32::Media::Audio::EDataFlow,
        role: windows::Win32::Media::Audio::ERole,
        own_pid: u32,
        seen: &mut HashSet<u32>,
        out: &mut Vec<u32>,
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
            if pid != 0 && pid != own_pid && seen.insert(pid) {
                out.push(pid);
            }
        }
    }

    pub(super) fn poll_active_call_win() -> Option<DetectedCall> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let _com = ComGuard(hr.is_ok());

        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()?;

        let own_pid = std::process::id();
        let mut seen = HashSet::new();
        let mut pids = Vec::new();

        // Check capture endpoints first (active mic stream is the strongest live-call signal),
        // then render endpoints (covers muted calls and browser conferencing tabs).
        for (flow, role) in [
            (eCapture, eCommunications),
            (eCapture, eConsole),
            (eRender, eCommunications),
            (eRender, eConsole),
        ] {
            collect_active_session_pids(&enumerator, flow, role, own_pid, &mut seen, &mut pids);
        }

        for pid in pids {
            let Some(proc_name) = process_image_basename(pid) else {
                continue;
            };
            let titles = if is_browser_process(&proc_name) {
                visible_window_titles_for_pid(pid)
            } else {
                Vec::new()
            };
            if let Some(call) = classify_audio_session(&proc_name, &titles, pid) {
                return Some(call);
            }
        }
        None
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

        let zoom_web = classify_audio_session(
            "msedge.exe",
            &["Weekly Sync - Zoom Meeting - Microsoft Edge".into()],
            4201,
        )
        .expect("should detect Zoom web meeting");
        assert_eq!(zoom_web.app_name, "Zoom");

        let teams_web = classify_audio_session(
            "firefox.exe",
            &["Chat | Microsoft Teams — Mozilla Firefox".into()],
            4202,
        )
        .expect("should detect Teams web");
        assert_eq!(teams_web.app_name, "Microsoft Teams");

        let huddle = classify_audio_session(
            "brave.exe",
            &["#eng-huddle - Huddle - Brave".into()],
            4203,
        )
        .expect("should detect Huddle");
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
}
