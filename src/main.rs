#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Draftr — 100% pure-Rust native local dictation, Command Mode, and meeting notetaker for Windows
//! (original by Sczitzo, MIT License).

mod app;
mod app_tone;
mod audio;
mod automation;
mod call_detect;
mod cleanup;
mod cloud_tls;
mod command_mode;
mod controller;
mod dashboard_state;
mod deeplink;
mod diagnostics;
mod dictionary;
mod download;
mod engine;
mod file_import;
mod formatting;
mod gemini_live;
#[cfg(windows)]
mod history_icon;
mod insights;
mod intent_guard;
mod lantern;
#[cfg(all(windows, debug_assertions))]
mod live_input_trial;
mod live_editor;
#[cfg(windows)]
mod live_input_assets;
#[cfg(windows)]
mod live_pipe;
mod lantern_anim;
mod lantern_style;
mod look;
mod look_style;
mod local_llm;
#[cfg(all(test, windows))]
mod test_child;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod macos_speech;
mod mark;
mod matrix_polish;
mod mcp;
mod mechanics;
mod media_duck;
mod meeting;
mod meeting_qa;
mod models;
mod permissions;
mod project_context;
#[cfg(target_os = "macos")]
mod qwen3_asr;
mod release_notes;
mod runtime;
mod scratchpad;
mod screen_capture;
mod settings_bridge;
mod snippets;
mod speech;
mod speech_picks;
mod storage;
mod style_profile;
mod tasks;
mod theme;
mod toolbox;
mod tour;
mod transforms;
mod tray;
mod tts;
mod ui;
mod ui_wake;
mod update_manifest;
mod updater;
mod vibe_code;
mod voice_profile;
#[cfg(windows)]
mod windows_icon;
mod winput;
mod workspace;
mod xml_guard;
mod zonos;

use app::{DraftrApp, LaunchOptions, Page};
use eframe::egui;
use std::path::PathBuf;
use theme::{LayoutId, ThemeId};

fn sanitize_deeplink_uri(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    deeplink::parse_deeplink(trimmed).ok()?;
    Some(trimmed.to_owned())
}

fn apply_cold_start_deeplink(uri: &str, opts: &mut LaunchOptions) {
    let Ok(target) = deeplink::parse_deeplink(uri) else {
        return;
    };
    automation::set_pending_deeplink(Some(uri.to_owned()));
    match target {
        deeplink::DeepLinkTarget::Page(name) => {
            if let Some((page, insights_tab, dict_tab)) = Page::from_key_with_tabs(&name) {
                opts.page = Some(page);
                opts.insights_tab = insights_tab;
                opts.dictionary_tab = dict_tab;
            }
        }
        deeplink::DeepLinkTarget::Settings(section) => {
            opts.page = Some(Page::Settings);
            opts.settings_section = Some(section);
        }
        deeplink::DeepLinkTarget::Meeting(_) => {
            if let Some(page) = Page::from_key("meetings") {
                opts.page = Some(page);
            }
        }
        _ => {}
    }
}

const MAIN_USAGE: &str = "\
Draftr — pure-Rust local voice dictation, Prompt Lab & meeting notetaker

USAGE:
  Draftr.exe [OPTIONS]
  Draftr.exe mcp
  Draftr.exe --deeplink <draftr://...>

OPTIONS:
  -h, --help                 Show this help message
  -V, --version              Print Draftr version
  --check-updates            Check GitHub Releases for updates immediately on startup
  --deeplink <uri>           Open an allowlisted draftr:// link
  --page <name>              Open a specific page on launch
  --settings-section <name>  Open a specific Settings section
  --dictation-only           Start in Dictation Only mode";

fn new_lantern_preview_profile() -> std::io::Result<PathBuf> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let dir = std::env::temp_dir().join(format!("draftr-lantern-preview-{}-{now}", std::process::id()));
    std::fs::create_dir(&dir)?;
    Ok(dir)
}

fn main() -> eframe::Result<()> {
    let first_arg = std::env::args().nth(1);
    #[cfg(target_os = "macos")]
    if first_arg.as_deref() == Some(macos::permissions::LOOK_UP_KEYS) {
        std::process::exit(macos::permissions::answer_keys());
    }
    if first_arg.as_deref() == Some("--speech-worker") {
        diagnostics::install_worker_crash_report(&storage::data_dir());
        std::process::exit(speech::run_worker_main());
    }
    #[cfg(all(windows, debug_assertions))]
    if first_arg.as_deref() == Some("--live-input-trial") {
        match live_input_trial::run() {
            Ok(()) => return Ok(()),
            Err(error) => {
                eprintln!("Live input trial: {error}");
                std::process::exit(1);
            }
        }
    }
    if first_arg.as_deref() == Some("mcp") {
        std::process::exit(mcp::run_stdio_server());
    }
    let mut opts = LaunchOptions::default();
    let mut after_update_pid: Option<u32> = None;
    let mut deeplink_uri: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "-h" | "--help" => {
                println!("{MAIN_USAGE}");
                return Ok(());
            }
            "-V" | "--version" => {
                println!("Draftr {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--check-updates" => opts.check_updates_on_start = true,
            "--after-update" => {
                after_update_pid = args.next().and_then(|v| v.parse::<u32>().ok());
            }
            "--deeplink" => {
                if let Some(raw) = args.next() {
                    if let Some(clean) = sanitize_deeplink_uri(&raw) {
                        deeplink_uri = Some(clean);
                    }
                }
            }
            "--measure-mechanics" => {
                let result = args.next().ok_or_else(|| "--measure-mechanics needs a new output path".to_owned())
                    .and_then(|path| mechanics::write(std::path::Path::new(&path)));
                if let Err(error) = result {
                    eprintln!("{error}");
                    std::process::exit(1);
                }
                return Ok(());
            }
            #[cfg(all(windows, debug_assertions))]
            "--check-multiline" => {
                let Some(directory) = args.next() else { return Ok(()) };
                if let Err(error) = winput::check_multiline(std::path::Path::new(&directory)) {
                    eprintln!("Multiline test failed: {error}");
                    std::process::exit(1);
                }
                return Ok(());
            }
            "--hardware-trial" if cfg!(debug_assertions) => {
                let Some(directory) = args.next() else { return Ok(()) };
                let directory = PathBuf::from(directory);
                if std::env::var_os("APPDATA").map(PathBuf::from).as_ref() != Some(&directory)
                    || !directory.join("rust-test-isolated").is_file() {
                    eprintln!("The physical trial requires a fresh isolated profile");
                    return Ok(());
                }
                opts.hardware_trial = Some(directory);
            }
            "--ux-preview" => opts.lantern_preview = Some(new_lantern_preview_profile().unwrap_or_else(|error| {
                eprintln!("Could not create the isolated Lantern preview profile: {error}");
                std::process::exit(1);
            })),
            "--recovery-preview" => {
                opts.recovery_preview = true;
                opts.lantern_preview = Some(new_lantern_preview_profile().unwrap_or_else(|error| {
                    eprintln!("Could not create the isolated recovery preview profile: {error}");
                    std::process::exit(1);
                }));
            }
            "--theme-preview" => opts.theme_preview = Some(new_lantern_preview_profile().unwrap_or_else(|error| {
                eprintln!("Could not create the isolated theme preview profile: {error}");
                std::process::exit(1);
            })),
            "--dashboard-check" | "--ui-check" => {
                let Some(directory) = args.next() else { return Ok(()) };
                opts.ui_check = Some(PathBuf::from(directory));
            }
            "--screenshot" => {
                let Some(path) = args.next() else {
                    eprintln!("--screenshot needs an output path");
                    return Ok(());
                };
                opts.screenshot = Some(PathBuf::from(path));
            }
            "--screenshot-lantern" => {
                let Some(path) = args.next() else {
                    eprintln!("--screenshot-lantern needs an output path");
                    return Ok(());
                };
                opts.screenshot = Some(PathBuf::from(path));
                opts.demo_lantern = true;
            }
            "--theme" => opts.theme = args.next().and_then(|v| ThemeId::from_key(&v)),
            "--lantern-style" => {
                opts.lantern_style = args
                    .next()
                    .and_then(|v| crate::lantern_style::LanternStyle::from_id(&v));
            }
            "--look" => opts.look = args.next().and_then(|v| look_style::Look::from_key(&v)),
            "--shade" => opts.look_shade = args.next().and_then(|v| look_style::LookShade::from_key(&v)),
            "--pages" => opts.look_pages = args.next().and_then(|v| look_style::LookPages::from_key(&v)),
            "--layout" => opts.layout = args.next().and_then(|v| LayoutId::from_key(&v)),
            "--page" => {
                if let Some(v) = args.next() {
                    if let Some((page, insights_tab, dict_tab)) = Page::from_key_with_tabs(&v) {
                        opts.page = Some(page);
                        opts.insights_tab = insights_tab;
                        opts.dictionary_tab = dict_tab;
                    }
                }
            }
            "--settings-section" => opts.settings_section = args.next(),
            "--dictation-only" => opts.dictation_only = Some(true),
            "--demo-recording" => opts.demo_recording = true,
            "--demo-polishing" => opts.demo_polishing = true,
            "--demo-score-tooltip" => opts.demo_score_tooltip = true,
            "--demo-permissions" => opts.demo_permissions = args.next().and_then(|v| permissions::demo(&v)),
            other => {
                if let Some(clean) = sanitize_deeplink_uri(other) {
                    if deeplink_uri.is_none() {
                        deeplink_uri = Some(clean);
                    }
                } else if other.starts_with('-') {
                    eprintln!("Unknown option '{other}'. Run 'Draftr.exe --help' for usage.");
                    std::process::exit(2);
                }
            }
        }
    }
    let preview = opts.is_preview();
    if !preview {
        #[cfg(target_os = "macos")]
        winput::sweep_orphaned_children();
        // When deep links are disabled and Draftr is already running, exit silently
        // before calling `single_instance()` so a disabled deep link cannot even pop
        // a tray-minimized window to the foreground.
        if deeplink_uri.is_some()
            && after_update_pid.is_none()
            && storage::is_gui_single_instance_running()
            && !storage::load_settings().deeplink_registered
        {
            return Ok(());
        }
        updater::wait_for_previous_instance(after_update_pid);
        let acquired = if after_update_pid.is_some() {
            let mut ok = false;
            for _ in 0..50 {
                if winput::single_instance() {
                    ok = true;
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            ok
        } else {
            winput::single_instance()
        };
        if !acquired {
            if let Some(ref uri) = deeplink_uri {
                if storage::load_settings().deeplink_registered {
                    let _ = deeplink::send_deeplink_to_running_instance(uri);
                }
            }
            return Ok(());
        }
        // Only remove leftover .old / stale .new files AFTER confirming sole instance ownership.
        updater::cleanup_update_files();
    }
    opts.after_update = after_update_pid.is_some();
    let report_profile = opts.preview_profile().unwrap_or_else(storage::data_dir);
    diagnostics::install_crash_report(&report_profile);
    if !preview {
        opts.launch_target = winput::capture_target();
    }
    let (mut settings, is_fresh_install) = if preview {
        (storage::Settings::default(), false)
    } else {
        storage::load_settings_with_freshness()
    };
    let effective_deeplink = deeplink_uri
        .filter(|_| preview || settings.deeplink_registered);
    if let Some(ref uri) = effective_deeplink {
        apply_cold_start_deeplink(uri, &mut opts);
    }
    opts.opened_by_deeplink = effective_deeplink.is_some();
    opts.is_fresh_install = is_fresh_install;
    if let Some(v) = opts.dictation_only {
        settings.dictation_only = v;
    }
    if opts.ui_check.is_some() {
        settings.microphone = "Disconnected sample microphone".into();
        settings.live_preview = true;
        settings.floating_card = true;
    }
    let layout = if opts.screenshot.is_some() || opts.theme_preview.is_some() {
        opts.layout.unwrap_or(LayoutId::Sidebar)
    } else if preview {
        opts.layout.unwrap_or(LayoutId::Desk)
    } else {
        opts.layout.unwrap_or(settings.layout)
    };
    let look = opts.look.unwrap_or_else(|| settings.effective_look());
    let saved_effective_theme = settings.effective_theme();
    let size = if opts.lantern_preview.is_some() {
        [620.0, 740.0]
    } else if opts.theme_preview.is_some() && layout != LayoutId::Compact {
        [1080.0, 760.0]
    } else if opts.demo_lantern && look != look_style::Look::Original {
        let size = lantern::companion_bar_size(look);
        [size.x, size.y]
    } else if opts.demo_lantern {
        if opts.demo_polishing {
            if opts.theme.unwrap_or(saved_effective_theme).is_textured() {
                [lantern::WIDTH + 64.0, 276.0]
            } else {
                [lantern::WIDTH, 236.0]
            }
        } else if opts.theme.unwrap_or(saved_effective_theme).is_textured() {
            [lantern::RECORDING_CARD_WIDTH + 64.0, lantern::RECORDING_CARD_HEIGHT + 64.0]
        } else {
            [lantern::RECORDING_CARD_WIDTH, lantern::RECORDING_CARD_HEIGHT]
        }
    } else if opts.screenshot.is_some() && layout != LayoutId::Compact {
        [1140.0, 760.0]
    } else if preview && layout != LayoutId::Compact {
        [920.0, 760.0]
    } else {
        layout.default_inner_size()
    };
    let min_size = if opts.lantern_preview.is_some() {
        [460.0, 500.0]
    } else if settings.dictation_only {
        [480.0, 560.0]
    } else {
        layout.min_inner_size()
    };

    let effective_theme = opts.theme.unwrap_or_else(|| {
        if opts.theme_preview.is_some() {
            ThemeId::MidnightBeacon
        } else {
            saved_effective_theme
        }
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(if opts.recovery_preview {
            "Draftr - Paste Recovery Preview"
        } else if opts.lantern_preview.is_some() {
            "Draftr - Lantern Comparison"
        } else if opts.theme_preview.is_some() {
            "Draftr - Signature Themes & Matrix Clean Preview"
        } else if opts.hardware_trial.is_some() {
            "Draftr Trial"
        } else {
            "Draftr"
        })
        .with_app_id(if opts.lantern_preview.is_some() {
            "draftr-lantern-preview"
        } else if opts.theme_preview.is_some() {
            "draftr-theme-preview"
        } else {
            "draftr"
        })
        .with_inner_size(size)
        .with_min_inner_size(min_size)
        .with_icon(mark::window_icon({
            if look == look_style::Look::Original {
                mark::theme_accent(effective_theme)
            } else {
                look::icon_accent(&storage::Settings { look, high_contrast: false, ..settings.clone() })
            }
        }));
    #[cfg(target_os = "macos")]
    {
        // Enable an alpha-capable GL pixel format on the shared display config so secondary
        // transparent viewports (the Lantern overlay) composite with crisp rounded corners.
        viewport = viewport.with_transparent(true);
    }
    let start_minimized = !preview
        && opts.hardware_trial.is_none()
        && !is_fresh_install
        && after_update_pid.is_none()
        && settings.start_minimized_to_tray
        && effective_deeplink.is_none();
    if opts.hardware_trial.is_some() || start_minimized {
        viewport = viewport.with_active(false);
    }
    let interactive_preview = opts.lantern_preview.is_some() || opts.theme_preview.is_some();
    if preview && !interactive_preview {
        viewport = viewport.with_active(false);
        if opts.demo_lantern {
            viewport = viewport.with_decorations(false).with_resizable(false)
                .with_transparent(true).with_min_inner_size([1.0, 1.0]);
        }
        #[cfg(windows)]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    let native = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    #[cfg(target_os = "macos")]
    let _macos_runloop_guard =
        (!preview || interactive_preview).then(file_import::enter_macos_gui_runloop);
    let result = eframe::run_native(
        "Draftr",
        native,
        Box::new(move |cc| Ok(Box::new(DraftrApp::new(cc, settings, opts)))),
    );
    if let Err(ref err) = result {
        diagnostics::record_event_at(
            &report_profile,
            "window",
            &format!("Desktop window error: {err}"),
        );
        diagnostics::error_at(
            &report_profile,
            &format!("Draftr could not start or run the desktop window: {err}"),
        );
    }
    if interactive_preview && result.is_ok() {
        // A crash report, if any, stays in the isolated directory.
        let _ = std::fs::remove_dir(&report_profile);
    }
    result
}

#[cfg(test)]
mod main_cli_tests {
    use super::*;

    #[test]
    fn deeplink_sanitization_and_cold_start_routing() {
        assert_eq!(
            sanitize_deeplink_uri("  draftr://page/meetings  ").as_deref(),
            Some("draftr://page/meetings")
        );
        assert!(sanitize_deeplink_uri("https://example.com").is_none());
        assert!(sanitize_deeplink_uri("draftr://page/bad\nline").is_none());
        assert!(sanitize_deeplink_uri("draftr://page/../../etc").is_none());
        assert!(sanitize_deeplink_uri("draftr://unknown/host").is_none());
        assert!(sanitize_deeplink_uri(&format!("draftr://{}", "a".repeat(600))).is_none());

        let mut opts = LaunchOptions::default();
        apply_cold_start_deeplink("draftr://settings/integrations", &mut opts);
        assert_eq!(opts.page, Some(Page::Settings));
        assert_eq!(opts.settings_section.as_deref(), Some("integrations"));
        assert_eq!(
            automation::take_pending_deeplink().as_deref(),
            Some("draftr://settings/integrations")
        );
        assert!(automation::take_pending_deeplink().is_none());

        let mut opts = LaunchOptions::default();
        apply_cold_start_deeplink("draftr://page/style", &mut opts);
        assert_eq!(opts.page, Some(Page::Style));
        assert_eq!(
            automation::take_pending_deeplink().as_deref(),
            Some("draftr://page/style")
        );
    }
}
