use crate::engine::{Cmd, Core, Phase};
use crate::storage::{self, Hotkey, Settings, SpeechChoice};
use crate::{models, speech};
#[cfg(test)]
use std::sync::atomic::Ordering;

const PARAKEET: &str = models::PARAKEET_ID;
pub(crate) const MAX_VOCAB: usize = crate::storage::MAX_VOCAB_BYTES;
const MAX_APP_TONE_RULES: usize = 100;

#[cfg(test)]
pub use crate::storage::validate_claude_model;
#[allow(unused_imports)]
pub use crate::gemini_live::{
    validate_live_model, validate_live_voice, validate_live_voice_with_lookup,
    LiveVoiceVerification, ValidatedLiveVoice,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HotkeySlot {
    PlainDictation,
    CleanDictation,
    CommandMode,
    ScreenAssistant,
}

fn normalized_hotkey_id(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    if let Some(hk) = parse_hotkey(&trimmed) {
        hotkey_id(hk).to_owned()
    } else {
        trimmed
    }
}

pub fn hotkey_conflict_role(
    candidate: &str,
    settings: &Settings,
    editing_slot: HotkeySlot,
) -> Option<&'static str> {
    let cand = normalized_hotkey_id(candidate);
    if cand.is_empty() {
        return None;
    }
    if editing_slot != HotkeySlot::PlainDictation
        && normalized_hotkey_id(&settings.primary_hotkey_id()) == cand
    {
        return Some("Dictate & Paste");
    }
    // Retired clean_hotkey is preserved in settings.json for downgrade safety but ignored at runtime.
    if editing_slot != HotkeySlot::CommandMode {
        if let Some(cmd) = settings.command_hotkey {
            if hotkey_id(cmd) == cand {
                return Some("Command Mode");
            }
        }
    }
    if editing_slot != HotkeySlot::ScreenAssistant {
        if let Some(asst) = settings.assistant_hotkey {
            if hotkey_id(asst) == cand {
                return Some("Screen Assistant");
            }
        }
    }
    None
}

fn validate_optional_hotkey_against(
    candidate: Option<Hotkey>,
    settings: &Settings,
    editing_slot: HotkeySlot,
    self_label: &str,
) -> Result<Option<Hotkey>, String> {
    let Some(key) = candidate else {
        return Ok(None);
    };
    let id = hotkey_id(key);
    if let Some(conflict_role) = hotkey_conflict_role(id, settings, editing_slot) {
        return Err(format!("{self_label} hotkey cannot match the {conflict_role} hotkey."));
    }
    Ok(Some(key))
}

#[cfg(test)]
fn validate_secondary_hotkey(hotkey: &str, dict_hotkey: &str, role_label: &str) -> Result<String, String> {
    let trimmed = hotkey.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let Some(key) = parse_hotkey(trimmed) else {
        return Err(format!("Choose a supported {role_label} hotkey."));
    };
    let dict_trimmed = dict_hotkey.trim();
    if trimmed.eq_ignore_ascii_case(dict_trimmed) || parse_hotkey(dict_trimmed) == Some(key) {
        return Err(format!("{role_label} hotkey cannot match the dictation hotkey."));
    }
    Ok(hotkey_id(key).to_owned())
}

#[cfg(test)]
pub fn validate_command_hotkey(hotkey: &str, dict_hotkey: &str) -> Result<String, String> {
    validate_secondary_hotkey(hotkey, dict_hotkey, "Command Mode")
}

pub fn validate_command_hotkey_choice(
    command_hotkey: Option<Hotkey>,
    settings: &Settings,
) -> Result<Option<Hotkey>, String> {
    validate_optional_hotkey_against(
        command_hotkey,
        settings,
        HotkeySlot::CommandMode,
        "Command Mode",
    )
}

pub fn validate_assistant_hotkey_choice(
    assistant_hotkey: Option<Hotkey>,
    settings: &Settings,
) -> Result<Option<Hotkey>, String> {
    validate_optional_hotkey_against(
        assistant_hotkey,
        settings,
        HotkeySlot::ScreenAssistant,
        "Screen Assistant",
    )
}

pub(crate) fn hotkey_id(hotkey: Hotkey) -> &'static str {
    hotkey.id()
}

pub(crate) fn parse_hotkey(id: &str) -> Option<Hotkey> {
    [
        Hotkey::RightCtrl,
        Hotkey::RightShift,
        Hotkey::RightAlt,
        Hotkey::Pause,
        Hotkey::ScrollLock,
        Hotkey::RightCommand,
        Hotkey::FnKey,
        Hotkey::LeftCtrl,
    ]
    .into_iter()
    .find(|key| hotkey_id(*key) == id)
}

fn speech_id(settings: &Settings) -> String {
    models::active_speech_id(settings)
}

fn update(core: &Core, change: impl Fn(&mut Settings) -> bool) -> bool {
    let mut updated = core.settings.lock().unwrap().clone();
    if !change(&mut updated) {
        return false;
    }
    if !core.preview && !core.settings_read_only.load(std::sync::atomic::Ordering::Acquire) {
        let mut applied = false;
        let res = storage::mutate_settings_locked(|disk| {
            applied = change(disk);
        });
        match res {
            Ok(persisted) if applied => {
                *core.settings.lock().unwrap() = persisted;
                return true;
            }
            _ => return false,
        }
    }
    *core.settings.lock().unwrap() = updated;
    true
}

use std::path::Path;

pub(crate) fn apply_transcribe_speech_selection(
    s: &mut Settings,
    id: &str,
    managed_path: Option<&Path>,
) -> bool {
    if id == PARAKEET {
        s.speech_engine = SpeechChoice::Transcribe;
        if models::is_managed_transcribe_gguf_path(&s.speech_model) {
            s.speech_model.clear();
        }
        return true;
    }
    if id.starts_with("transcribe:") {
        let Some(path) = managed_path else {
            return false;
        };
        s.speech_engine = SpeechChoice::Transcribe;
        s.speech_model = path.to_string_lossy().into_owned();
        return true;
    }
    false
}

fn is_valid_speech_model(settings: &Settings, preview: bool, id: &str) -> bool {
    if preview {
        return id == PARAKEET;
    }
    if id == PARAKEET {
        let probe_parakeet = Settings {
            speech_engine: SpeechChoice::Transcribe,
            speech_model: models::parakeet_path(settings).to_string_lossy().into_owned(),
            ..settings.clone()
        };
        return speech::probe(&probe_parakeet).is_ok();
    }
    #[cfg(not(target_os = "macos"))]
    if id.starts_with("transcribe:") {
        return storage::transcribe_v060_installed(settings)
            && models::installed_transcribe_models()
                .into_iter()
                .any(|entry| entry.id == id);
    }
    #[cfg(target_os = "macos")]
    {
        if id == models::APPLE_SPEECH_ID {
            return models::apple_speech_installed();
        }
        if id == models::QWEN3_ASR_ID {
            return models::qwen3_asr_installed();
        }
    }
    if models::find_whisper_cli(settings).is_none()
        && !(cfg!(target_os = "macos") && models::find_whisper_pipe_worker().is_some())
    {
        return false;
    }
    if id == "whisper-cpp" {
        let custom = Settings {
            speech_engine: SpeechChoice::WhisperCli,
            ..settings.clone()
        };
        return speech_id(settings) == "whisper-cpp" && speech::probe(&custom).is_ok();
    }
    if id.starts_with("whisper:") {
        return models::installed_managed_whisper_models(&models::speech_models_dir())
            .into_iter()
            .any(|entry| entry.id == id);
    }
    false
}

pub fn set_speech_model(core: &Core, id: &str) -> bool {
    if core.phase() != Phase::Idle || !core.can_reload_engine() {
        return false;
    }
    let settings = core.settings.lock().unwrap().clone();
    if !is_valid_speech_model(&settings, core.preview, id) {
        return false;
    }
    // Finding a good copy can take a few seconds, so it happens before the settings are locked.
    let parakeet = (id == PARAKEET).then(|| models::parakeet_to_save(&settings)).flatten();
    let saved = update(core, |s| match id {
        PARAKEET => {
            let done = apply_transcribe_speech_selection(s, PARAKEET, None);
            // Remember where it is, so another copy of Draftr with another model still finds it.
            if let Some(file) = &parakeet {
                s.speech_model = file.to_string_lossy().into_owned();
            }
            done
        }
        id if id.starts_with("transcribe:") => {
            #[cfg(target_os = "macos")]
            {
                let _ = (s, id);
                false
            }
            #[cfg(not(target_os = "macos"))]
            {
                let Some(entry) = models::find_speech_entry(id) else {
                    return false;
                };
                let Some(model_path) = models::installed_transcribe_model_path(entry) else {
                    return false;
                };
                if !storage::transcribe_v060_installed(s) {
                    return false;
                }
                apply_transcribe_speech_selection(s, id, Some(&model_path))
            }
        }
        id if id == models::APPLE_SPEECH_ID => {
            #[cfg(target_os = "macos")]
            {
                if !models::apple_speech_installed() {
                    return false;
                }
                s.speech_engine = SpeechChoice::AppleSpeech;
                true
            }
            #[cfg(not(target_os = "macos"))]
            {
                false
            }
        }
        id if id == models::QWEN3_ASR_ID => {
            #[cfg(target_os = "macos")]
            {
                if !models::qwen3_asr_installed() {
                    return false;
                }
                s.speech_engine = SpeechChoice::Qwen3Asr;
                true
            }
            #[cfg(not(target_os = "macos"))]
            {
                false
            }
        }
        "whisper-cpp" => {
            s.speech_engine = SpeechChoice::WhisperCli;
            true
        }
        id if id.starts_with("whisper:") => {
            let Some(entry) = models::find_speech_entry(id) else {
                return false;
            };
            let Some(model_path) = models::managed_whisper_model_path(entry) else {
                return false;
            };
            if !model_path.is_file() {
                return false;
            }
            if let Some(cli) = models::find_whisper_cli(s) {
                if !cli.is_file() {
                    return false;
                }
                s.whisper_cli = cli.to_string_lossy().into_owned();
            } else if !(cfg!(target_os = "macos") && models::find_whisper_pipe_worker().is_some()) {
                return false;
            }
            s.speech_engine = SpeechChoice::WhisperCli;
            s.whisper_model = model_path.to_string_lossy().into_owned();
            true
        }
        _ => false,
    });
    if saved && !core.preview {
        core.send(Cmd::ReloadEngine);
    }
    saved
}

pub(crate) fn validate_vocab_word(word: &str) -> Result<&str, String> {
    let trimmed = word.trim();
    if trimmed.is_empty() {
        return Err("Vocabulary term cannot be empty.".into());
    }
    if trimmed.len() > 100 {
        return Err("Vocabulary term is too long (maximum 100 bytes).".into());
    }
    if trimmed.contains([',', ';', '\n', '\r', '\0']) {
        return Err(
            "Vocabulary term cannot contain commas, semicolons, line breaks, or NUL bytes.".into(),
        );
    }
    Ok(trimmed)
}

pub(crate) fn dismiss_vocab_word(settings: &mut Settings, word: &str) -> Result<bool, String> {
    let word = validate_vocab_word(word)?;
    let lower = word.to_lowercase();
    if settings
        .vocab_dismissed
        .iter()
        .any(|entry| entry.to_lowercase() == lower)
    {
        return Ok(false);
    }
    settings.vocab_dismissed.push(word.to_owned());
    Ok(true)
}

pub(crate) fn clear_log_files(dir: &std::path::Path) -> Result<(), String> {
    let _log = crate::storage::DIAGNOSTIC_LOG_IO.lock().unwrap_or_else(|e| e.into_inner());
    let mut first_error = None;
    for name in [
        "last-error.txt",
        "last-crash.txt",
        "diagnostics-log.txt",
        "last-crash-seen.txt",
        crate::diagnostics::FLIGHT_RECORDER_FILE,
    ] {
        if let Err(error) = std::fs::remove_file(dir.join(name)) {
            if error.kind() != std::io::ErrorKind::NotFound && first_error.is_none() {
                first_error = Some(format!("Could not remove {name}: {error}"));
            }
        }
    }
    match first_error {
        Some(err) => Err(err),
        None => Ok(()),
    }
}

pub(crate) fn upsert_app_tone_rule(
    rules: &mut Vec<crate::app_tone::AppToneRule>,
    app: &str,
    tone: crate::app_tone::TonePreset,
) -> Result<(), String> {
    let rule = crate::app_tone::validate_rule(app, tone)?;
    if let Some(existing) = rules
        .iter_mut()
        .find(|item| crate::app_tone::same_app_rule(&item.app, &rule.app))
    {
        *existing = rule;
        return Ok(());
    }
    if rules.len() >= MAX_APP_TONE_RULES {
        return Err(format!(
            "You can save up to {MAX_APP_TONE_RULES} app tone rules."
        ));
    }
    rules.push(rule);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_hotkey_ids_round_trip() {
        for hk in [
            Hotkey::RightCtrl,
            Hotkey::RightShift,
            Hotkey::RightAlt,
            Hotkey::Pause,
            Hotkey::ScrollLock,
            Hotkey::RightCommand,
            Hotkey::FnKey,
            Hotkey::LeftCtrl,
        ] {
            assert_eq!(parse_hotkey(hotkey_id(hk)), Some(hk));
        }
    }

    #[test]
    fn clear_log_files_removes_known_logs_and_ignores_missing() {
        let dir = std::env::temp_dir().join(format!("draftr-logs-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let err_log = dir.join("last-error.txt");
        let crash_log = dir.join("last-crash.txt");
        let ring_log = dir.join("diagnostics-log.txt");
        let seen_log = dir.join("last-crash-seen.txt");
        let flight_log = dir.join("flight-recorder.jsonl");
        let keep = dir.join("settings.json");
        std::fs::write(&err_log, b"err").unwrap();
        std::fs::write(&crash_log, b"crash").unwrap();
        std::fs::write(&ring_log, b"ring").unwrap();
        std::fs::write(&seen_log, b"123").unwrap();
        std::fs::write(&flight_log, b"{}\n").unwrap();
        std::fs::write(&keep, b"{}").unwrap();
        assert!(clear_log_files(&dir).is_ok());
        assert!(!err_log.exists());
        assert!(!crash_log.exists());
        assert!(!ring_log.exists());
        assert!(!seen_log.exists());
        assert!(!flight_log.exists());
        assert!(keep.exists());
        // Calling a second time when all log files are missing still succeeds.
        assert!(clear_log_files(&dir).is_ok());
        let _ = std::fs::remove_file(&keep);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn vocab_validation_and_dismiss_word_enforce_invariants() {
        assert_eq!(validate_vocab_word("  Parakeet  ").unwrap(), "Parakeet");
        assert!(validate_vocab_word("").is_err());
        assert!(validate_vocab_word("   ").is_err());
        assert!(validate_vocab_word("A, B").is_err());
        assert!(validate_vocab_word("Foo; Bar").is_err());
        assert!(validate_vocab_word("Foo\nBar").is_err());
        assert!(validate_vocab_word("Foo\0Bar").is_err());
        assert!(validate_vocab_word(&"x".repeat(101)).is_err());

        let mut s = Settings::default();
        assert!(dismiss_vocab_word(&mut s, "Café").unwrap());
        assert!(!dismiss_vocab_word(&mut s, "café").unwrap());
        assert_eq!(s.vocab_dismissed, vec!["Café".to_string()]);
        assert!(dismiss_vocab_word(&mut s, "bad;word").is_err());
    }

    #[test]
    fn speech_model_change_blocked_while_benchmark_or_meeting_active_and_allowed_once_cleared() {
        let (core, _) = Core::new(Settings::default(), true);

        // Baseline: switching speech_model to PARAKEET succeeds in preview mode when idle.
        assert!(set_speech_model(&core, PARAKEET));

        // Blocked while benchmark_active is true.
        core.benchmark_active.store(true, Ordering::Relaxed);
        assert!(!set_speech_model(&core, PARAKEET));
        let err = core.resummarize_meeting(1).unwrap_err();
        assert!(err.to_ascii_lowercase().contains("benchmark"));

        // Allowed again once benchmark_active is cleared.
        core.benchmark_active.store(false, Ordering::Relaxed);
        assert!(set_speech_model(&core, PARAKEET));

        // Blocked while a meeting is active (recording) or transcribing/summarizing.
        core.meeting.lock().unwrap().active = true;
        assert!(!set_speech_model(&core, PARAKEET));
        {
            let mut m = core.meeting.lock().unwrap();
            m.active = false;
            m.transcribing = true;
        }
        assert!(!set_speech_model(&core, PARAKEET));
        core.meeting.lock().unwrap().transcribing = false;
        assert!(set_speech_model(&core, PARAKEET));
    }

    #[test]
    fn app_tone_rule_dedup_validation_and_max_cap() {
        let mut direct: Vec<crate::app_tone::AppToneRule> = (0..MAX_APP_TONE_RULES)
            .map(|i| crate::app_tone::AppToneRule {
                app: if i == 0 { "Discord".into() } else { format!("Rule{i}") },
                tone: crate::app_tone::TonePreset::Default,
            })
            .collect();
        assert!(upsert_app_tone_rule(&mut direct, ".exe", crate::app_tone::TonePreset::Casual).is_err());
        assert!(upsert_app_tone_rule(&mut direct, "  .EXE ", crate::app_tone::TonePreset::Polished).is_err());
        assert!(upsert_app_tone_rule(&mut direct, "Discord.exe", crate::app_tone::TonePreset::Polished).is_ok());
        assert_eq!(direct.len(), MAX_APP_TONE_RULES);
        assert_eq!(direct[0].app, "Discord.exe");
        assert_eq!(direct[0].tone, crate::app_tone::TonePreset::Polished);
        assert!(upsert_app_tone_rule(&mut direct, "NewApp101", crate::app_tone::TonePreset::Technical).is_err());
        assert_eq!(direct.len(), MAX_APP_TONE_RULES);
    }

    #[test]
    fn shared_claude_model_and_command_hotkey_validators_enforce_invariants() {
        // claude_model validation
        assert_eq!(validate_claude_model("  claude-haiku-5-5  ").unwrap(), "claude-haiku-5-5");
        assert_eq!(validate_claude_model("claude-sonnet-4-5").unwrap(), "claude-sonnet-4-5");
        assert!(validate_claude_model("").is_err());
        assert!(validate_claude_model("   ").is_err());
        assert!(validate_claude_model("gpt-5").is_err());
        assert!(validate_claude_model("claude-").is_err());
        assert!(validate_claude_model("claude-haiku bad").is_err());
        assert!(validate_claude_model("claude-haiku\n5").is_err());
        assert!(validate_claude_model(&format!("claude-{}", "a".repeat(125))).is_err());

        // command_hotkey validation & parse_hotkey
        assert_eq!(parse_hotkey("pause"), Some(Hotkey::Pause));
        assert_eq!(parse_hotkey("ctrl+alt+d"), None);
        assert_eq!(validate_command_hotkey("", "ctrl_r").unwrap(), "");
        assert_eq!(validate_command_hotkey("  shift_r ", "ctrl_r").unwrap(), "shift_r");
        assert!(validate_command_hotkey("ctrl_r", "ctrl_r").is_err());
        assert!(validate_command_hotkey("invalid", "ctrl_r").is_err());

        // Registered custom dictation hotkey frees legacy primary hotkey for Command Mode,
        // while conflicting with the matching registered key id.
        let custom_dict = Settings {
            hotkey: Hotkey::RightCtrl,
            registered_hotkey: Some("ctrl+alt+d".into()),
            ..Default::default()
        };
        assert_eq!(
            validate_command_hotkey_choice(Some(Hotkey::RightCtrl), &custom_dict).unwrap(),
            Some(Hotkey::RightCtrl)
        );
        let default_dict = Settings::default();
        assert!(validate_command_hotkey_choice(Some(default_dict.hotkey), &default_dict).is_err());
        assert_eq!(
            validate_command_hotkey_choice(Some(Hotkey::Pause), &default_dict).unwrap(),
            Some(Hotkey::Pause)
        );
        assert_eq!(
            validate_command_hotkey_choice(None, &default_dict).unwrap(),
            None
        );

        // Screen Assistant and Command Mode hotkeys must stay mutually exclusive.
        let with_asst = Settings {
            assistant_hotkey: Some(Hotkey::ScrollLock),
            ..Default::default()
        };
        assert!(validate_command_hotkey_choice(Some(Hotkey::ScrollLock), &with_asst).is_err());
        assert!(validate_assistant_hotkey_choice(Some(with_asst.hotkey), &with_asst).is_err());
        assert_eq!(
            validate_assistant_hotkey_choice(Some(Hotkey::Pause), &with_asst).unwrap(),
            Some(Hotkey::Pause)
        );
        let with_cmd = Settings {
            command_hotkey: Some(Hotkey::Pause),
            ..Default::default()
        };
        assert!(validate_assistant_hotkey_choice(Some(Hotkey::Pause), &with_cmd).is_err());

        // Retired clean_hotkey is safely ignored by conflict checks and never blocks primary/secondary slots.
        let with_clean = Settings {
            hotkey: Hotkey::RightCtrl,
            clean_hotkey: Some("ctrl+shift+f8".into()),
            command_hotkey: Some(Hotkey::Pause),
            assistant_hotkey: Some(Hotkey::ScrollLock),
            ..Default::default()
        };
        assert_eq!(
            hotkey_conflict_role("ctrl_r", &with_clean, HotkeySlot::CleanDictation),
            Some("Dictate & Paste")
        );
        assert_eq!(
            hotkey_conflict_role("pause", &with_clean, HotkeySlot::CleanDictation),
            Some("Command Mode")
        );
        assert_eq!(
            hotkey_conflict_role("scroll_lock", &with_clean, HotkeySlot::CleanDictation),
            Some("Screen Assistant")
        );
        assert_eq!(
            hotkey_conflict_role("ctrl+shift+f8", &with_clean, HotkeySlot::PlainDictation),
            None
        );

        let with_legacy_clean = Settings {
            clean_hotkey: Some("shift_r".into()),
            ..Default::default()
        };
        assert_eq!(
            validate_command_hotkey_choice(Some(Hotkey::RightShift), &with_legacy_clean).unwrap(),
            Some(Hotkey::RightShift)
        );
        assert_eq!(
            validate_assistant_hotkey_choice(Some(Hotkey::RightShift), &with_legacy_clean).unwrap(),
            Some(Hotkey::RightShift)
        );
        assert_eq!(
            validate_command_hotkey_choice(Some(Hotkey::Pause), &with_legacy_clean).unwrap(),
            Some(Hotkey::Pause)
        );
    }

    #[test]
    fn settings_bridge_live_voice_validation_and_settings_roundtrip() {
        use std::io::{Read as _, Write as _};
        use std::net::TcpListener;
        use std::time::Duration;

        assert_eq!(validate_live_model("gemini-4-live").unwrap(), "gemini-4-live");
        assert_eq!(validate_live_model("gemini-3.8-live").unwrap(), "gemini-3.8-live");

        // All 30 built-in voices validate as BuiltIn.
        assert_eq!(crate::gemini_live::GEMINI_LIVE_VOICES.len(), 30);
        for &(id, _) in &crate::gemini_live::GEMINI_LIVE_VOICES {
            let res = validate_live_voice_with_lookup(id, None, None).unwrap();
            assert_eq!(res.id, id);
            assert_eq!(res.verification, LiveVoiceVerification::BuiltIn);
        }

        // Unknown valid voice IDs are allowed offline as Unverified without blocking save.
        let offline = validate_live_voice_with_lookup("voice_custom_offline", None, None).unwrap();
        assert_eq!(
            offline,
            ValidatedLiveVoice {
                id: "voice_custom_offline".into(),
                verification: LiveVoiceVerification::Unverified,
            }
        );
        assert_eq!(
            validate_live_voice("voice_custom_offline").unwrap(),
            "voice_custom_offline"
        );

        // Invalid syntax is still rejected.
        for bad in ["../bad", "bad voice", ".hidden", "voice/slash"] {
            assert!(validate_live_voice(bad).is_err(), "expected err for {bad}");
            assert!(
                validate_live_voice_with_lookup(bad, None, None).is_err(),
                "expected lookup err for {bad}"
            );
        }

        // Mock GET /v1beta/voices verifies an external voice ID when reachable.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            assert!(req.starts_with("GET "));
            assert!(req.to_ascii_lowercase().contains("x-goog-api-key: key-123"));
            let body = r#"{"voices":[{"id":"voice_ext_42","displayName":"External Studio"}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(resp.as_bytes()).unwrap();
        });
        let url = format!("http://{addr}/v1beta/voices");
        let verified =
            validate_live_voice_with_lookup("voice_ext_42", Some(&url), Some("key-123")).unwrap();
        assert_eq!(
            verified,
            ValidatedLiveVoice {
                id: "voice_ext_42".into(),
                verification: LiveVoiceVerification::VerifiedOnline,
            }
        );
        let _ = server.join();

        // Serialization roundtrip preserves custom assistant_live_model & assistant_live_voice.
        let s = Settings {
            assistant_live_model: "gemini-custom-live-exp".into(),
            assistant_live_voice: "voice_ext_42".into(),
            ..Default::default()
        };
        let json = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.assistant_live_model, "gemini-custom-live-exp");
        assert_eq!(back.assistant_live_voice, "voice_ext_42");
    }

    // These models are not offered on a Mac.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn selecting_parakeet_clears_managed_transcribe_gguf_path_but_preserves_custom_parakeet() {
        let mut s = Settings::default();
        let cohere_path = Path::new(r"C:\Users\test\AppData\Roaming\Draftr\models\speech\cohere-transcribe-2.0-nano-Q8_0.gguf");
        assert!(apply_transcribe_speech_selection(&mut s, models::COHERE_NANO_ID, Some(cohere_path)));
        assert_eq!(s.speech_engine, SpeechChoice::Transcribe);
        assert_eq!(s.speech_model, cohere_path.to_string_lossy());

        // Switching back to Parakeet clears the managed Cohere GGUF path.
        assert!(apply_transcribe_speech_selection(&mut s, PARAKEET, None));
        assert_eq!(s.speech_engine, SpeechChoice::Transcribe);
        assert!(s.speech_model.is_empty());

        // Switching to Qwen3-ASR 1.7B and back to Parakeet also restores default Parakeet.
        let qwen_path = Path::new(r"C:\Users\test\AppData\Roaming\Draftr\models\speech\Qwen3-ASR-1.7B-Q5_K_M.gguf");
        assert!(apply_transcribe_speech_selection(&mut s, models::QWEN3_ASR_1_7B_ID, Some(qwen_path)));
        assert_eq!(s.speech_model, qwen_path.to_string_lossy());
        assert!(apply_transcribe_speech_selection(&mut s, PARAKEET, None));
        assert!(s.speech_model.is_empty());

        // A user's custom non-catalog Parakeet file path is preserved when selecting Parakeet.
        s.speech_model = r"D:\custom\my-parakeet.gguf".into();
        assert!(apply_transcribe_speech_selection(&mut s, PARAKEET, None));
        assert_eq!(s.speech_model, r"D:\custom\my-parakeet.gguf");
    }
}
