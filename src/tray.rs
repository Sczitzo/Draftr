//! Notification-area (tray) icon and menu, as in the original (dictate.py ~3120–3140, 2400).
//!
//! Original menu: "Open Draftr" (default, also on click), favourites submenu ("(none saved yet)"
//! disabled when empty, each item "{name}  ({uses})" copies the text), and Quit. The icon shows
//! the themed Draftr mark with a status dot; the tooltip reads "Draftr: <status>".
//! Quit closes the app through the same save check as the window's close button.

use crate::mark;
use crate::storage::Favorite;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Debug, Clone, PartialEq)]
pub enum TrayAction {
    Open,
    PromptLab,
    CopyLastDictation,
    QuickSnippets,
    ReportProblem,
    ToggleMeeting,
    ToggleQuietMode,
    UnloadLocalAi,
    ToggleExcludeFromCapture,
    Settings,
    CopyFavorite(usize),
    Quit,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrayState {
    Loading,
    Idle,
    Recording,
    Working,
}

impl TrayState {
    fn badge(self) -> Option<[u8; 3]> {
        match self {
            TrayState::Loading => Some([0x8E, 0x88, 0x80]),
            TrayState::Idle => None,
            TrayState::Recording => Some([0xE5, 0x48, 0x4D]),
            TrayState::Working => Some([0xF5, 0xA5, 0x24]),
        }
    }
}

pub struct Tray {
    icon: TrayIcon,
    icon_key: (TrayState, [u8; 3]),
    tooltip: String,
    /// Names and use counts the menu was last built from, to rebuild only on change.
    fav_key: Vec<(String, u32)>,
    has_last_dictation: bool,
    meeting_active: bool,
    meeting_summarizing: bool,
    quiet_mode: bool,
    local_ai_loaded: bool,
    exclude_from_capture: bool,
    dictation_only: bool,
    rx: Receiver<TrayAction>,
}

fn make_icon(state: TrayState, accent: [u8; 3]) -> Option<Icon> {
    let size = 32;
    Icon::from_rgba(mark::rgba(size, accent, state.badge()), size, size).ok()
}

fn fav_label(f: &Favorite) -> String {
    // Same label as the original: two spaces, then the use count in brackets.
    let name: String = f.name.chars().take(60).collect();
    format!("{name}  ({})", f.uses)
}

pub(crate) fn report_problem_menu_label(has_last_dictation: bool) -> &'static str {
    if has_last_dictation {
        "Report problem with last paste…"
    } else {
        "Report a problem…"
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TrayMenuItemSpec {
    id: Option<String>,
    label: String,
    enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TrayMenuEntry {
    Item(TrayMenuItemSpec),
    Submenu {
        label: String,
        items: Vec<TrayMenuItemSpec>,
    },
    Separator,
}

#[allow(clippy::too_many_arguments)]
fn build_menu_spec(
    favs: &[Favorite],
    has_last_dictation: bool,
    meeting_active: bool,
    meeting_summarizing: bool,
    quiet_mode: bool,
    local_ai_loaded: bool,
    exclude_from_capture: bool,
    dictation_only: bool,
) -> Vec<TrayMenuEntry> {
    let item = |id: &str, label: &str, enabled: bool| {
        TrayMenuEntry::Item(TrayMenuItemSpec {
            id: Some(id.to_owned()),
            label: label.to_owned(),
            enabled,
        })
    };
    let mut entries = vec![item("open", "Open Draftr", true)];
    if !dictation_only {
        entries.push(item("lab", "Prompt Lab", true));
    }
    entries.push(item("copy_last", "Copy last dictation", has_last_dictation));
    entries.push(item("quick_snippets", "Quick Snippets…", true));
    entries.push(item(
        "report_problem",
        report_problem_menu_label(has_last_dictation),
        true,
    ));
    if !dictation_only {
        let (meeting_label, meeting_enabled) = if meeting_active {
            ("Stop & summarize meeting", true)
        } else if meeting_summarizing {
            ("Summarizing meeting…", false)
        } else {
            ("Start meeting notes", true)
        };
        entries.push(item("toggle_meeting", meeting_label, meeting_enabled));
    }
    entries.push(TrayMenuEntry::Separator);
    let quiet_label = if quiet_mode {
        "Quiet mode: On"
    } else {
        "Quiet mode: Off"
    };
    entries.push(item("toggle_quiet", quiet_label, true));
    entries.push(item(
        "unload_local_ai",
        "Unload local AI (free VRAM)",
        local_ai_loaded,
    ));
    let hide_label = if exclude_from_capture {
        "Hide from screen share: On"
    } else {
        "Hide from screen share: Off"
    };
    entries.push(item("toggle_capture_exclude", hide_label, true));
    entries.push(TrayMenuEntry::Separator);
    if !dictation_only {
        let items = if favs.is_empty() {
            vec![TrayMenuItemSpec {
                id: None,
                label: "(none saved yet)".to_owned(),
                enabled: false,
            }]
        } else {
            favs.iter()
                .enumerate()
                .map(|(i, f)| TrayMenuItemSpec {
                    id: Some(format!("fav:{i}")),
                    label: fav_label(f),
                    enabled: true,
                })
                .collect()
        };
        entries.push(TrayMenuEntry::Submenu {
            label: "Copy favorite".to_owned(),
            items,
        });
    }
    entries.push(item("settings", "Settings", true));
    entries.push(TrayMenuEntry::Separator);
    entries.push(item("quit", "Quit", true));
    entries
}

fn make_muda_item(spec: TrayMenuItemSpec) -> MenuItem {
    match spec.id {
        Some(id) => MenuItem::with_id(id, spec.label, spec.enabled, None),
        None => MenuItem::new(spec.label, spec.enabled, None),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_menu(
    favs: &[Favorite],
    has_last_dictation: bool,
    meeting_active: bool,
    meeting_summarizing: bool,
    quiet_mode: bool,
    local_ai_loaded: bool,
    exclude_from_capture: bool,
    dictation_only: bool,
) -> Menu {
    let menu = Menu::new();
    for entry in build_menu_spec(
        favs,
        has_last_dictation,
        meeting_active,
        meeting_summarizing,
        quiet_mode,
        local_ai_loaded,
        exclude_from_capture,
        dictation_only,
    ) {
        match entry {
            TrayMenuEntry::Item(spec) => {
                let _ = menu.append(&make_muda_item(spec));
            }
            TrayMenuEntry::Submenu { label, items } => {
                let sub = Submenu::new(label, true);
                for spec in items {
                    let _ = sub.append(&make_muda_item(spec));
                }
                let _ = menu.append(&sub);
            }
            TrayMenuEntry::Separator => {
                let _ = menu.append(&PredefinedMenuItem::separator());
            }
        }
    }
    menu
}

impl Tray {
    /// Queue the action before waking the app. The tray callback must return without changing windows.
    pub fn new(favs: &[Favorite], accent: [u8; 3], wake: impl Fn() + Send + Sync + 'static) -> Result<Tray, String> {
        let (tx, rx) = channel::<TrayAction>();
        let wake = std::sync::Arc::new(wake);
        {
            let tx = tx.clone();
            let wake = wake.clone();
            MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
                let id = e.id().0.as_str();
                let action = match id {
                    "open" => Some(TrayAction::Open),
                    "lab" => Some(TrayAction::PromptLab),
                    "copy_last" => Some(TrayAction::CopyLastDictation),
                    "quick_snippets" => Some(TrayAction::QuickSnippets),
                    "report_problem" => Some(TrayAction::ReportProblem),
                    "toggle_meeting" => Some(TrayAction::ToggleMeeting),
                    "toggle_quiet" => Some(TrayAction::ToggleQuietMode),
                    "unload_local_ai" => Some(TrayAction::UnloadLocalAi),
                    "toggle_capture_exclude" => Some(TrayAction::ToggleExcludeFromCapture),
                    "settings" => Some(TrayAction::Settings),
                    "quit" => Some(TrayAction::Quit),
                    s => s.strip_prefix("fav:").and_then(|n| n.parse().ok()).map(TrayAction::CopyFavorite),
                };
                if let Some(a) = action {
                    if tx.send(a).is_ok() {
                        wake();
                    }
                }
            })));
        }
        {
            let wake = wake.clone();
            TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
                // "Open Draftr" is the default item: a left click (or double click) opens the window.
                let open = match e {
                    TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } => true,
                    TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } => true,
                    _ => false,
                };
                if open && tx.send(TrayAction::Open).is_ok() {
                    wake();
                }
            }));
        }
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(build_menu(favs, false, false, false, false, false, false, false)))
            .with_menu_on_left_click(false)
            .with_tooltip("Draftr: loading")
            .with_icon(make_icon(TrayState::Loading, accent).ok_or("icon")?)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Tray {
            icon,
            icon_key: (TrayState::Loading, accent),
            tooltip: "Draftr: loading".into(),
            fav_key: favs.iter().map(|f| (f.name.clone(), f.uses)).collect(),
            has_last_dictation: false,
            meeting_active: false,
            meeting_summarizing: false,
            quiet_mode: false,
            local_ai_loaded: false,
            exclude_from_capture: false,
            dictation_only: false,
            rx,
        })
    }

    /// Reuse native tray commands, including the clipboard recovery checks.
    #[cfg(windows)]
    #[allow(dead_code)]
    pub fn show_quick_menu(&self, hwnd: isize) {
        use tray_icon::menu::ContextMenu;
        if hwnd == 0 {
            return;
        }
        let menu = Menu::new();
        for entry in build_menu_spec(
            &[], self.has_last_dictation, false, false, self.quiet_mode,
            false, false, self.dictation_only,
        ) {
            if let TrayMenuEntry::Item(item) = entry {
                if matches!(
                    item.id.as_deref(),
                    Some("open" | "lab" | "copy_last" | "quick_snippets" | "toggle_quiet" | "settings")
                ) {
                    let _ = menu.append(&make_muda_item(item));
                }
            }
        }
        // SAFETY: drain_events runs on the owner thread of the live root HWND.
        // None requests the cursor position. Escape dismisses without an action.
        unsafe { menu.show_context_menu_for_hwnd(hwnd, None) };
    }

    pub fn poll(&self) -> Vec<TrayAction> {
        self.rx.try_iter().collect()
    }

    /// Recolour the icon, retitle the tooltip and rebuild the favourites menu only when they change.
    #[allow(clippy::too_many_arguments)]
    pub fn sync(
        &mut self,
        state: TrayState,
        accent: [u8; 3],
        status: &str,
        favs: &[Favorite],
        has_last_dictation: bool,
        meeting_active: bool,
        meeting_summarizing: bool,
        quiet_mode: bool,
        local_ai_loaded: bool,
        exclude_from_capture: bool,
        dictation_only: bool,
    ) {
        if self.icon_key != (state, accent) {
            if let Some(icon) = make_icon(state, accent) {
                if self.icon.set_icon(Some(icon)).is_ok() {
                    self.icon_key = (state, accent);
                }
            }
        }
        // Windows limits tooltips to 127 characters.
        let tip: String = format!("Draftr: {status}").chars().take(120).collect();
        if tip != self.tooltip {
            let _ = self.icon.set_tooltip(Some(&tip));
            self.tooltip = tip;
        }
        let key: Vec<(String, u32)> = favs.iter().map(|f| (f.name.clone(), f.uses)).collect();
        if key != self.fav_key
            || has_last_dictation != self.has_last_dictation
            || meeting_active != self.meeting_active
            || meeting_summarizing != self.meeting_summarizing
            || quiet_mode != self.quiet_mode
            || local_ai_loaded != self.local_ai_loaded
            || exclude_from_capture != self.exclude_from_capture
            || dictation_only != self.dictation_only
        {
            self.icon.set_menu(Some(Box::new(build_menu(
                favs,
                has_last_dictation,
                meeting_active,
                meeting_summarizing,
                quiet_mode,
                local_ai_loaded,
                exclude_from_capture,
                dictation_only,
            ))));
            self.fav_key = key;
            self.has_last_dictation = has_last_dictation;
            self.meeting_active = meeting_active;
            self.meeting_summarizing = meeting_summarizing;
            self.quiet_mode = quiet_mode;
            self.local_ai_loaded = local_ai_loaded;
            self.exclude_from_capture = exclude_from_capture;
            self.dictation_only = dictation_only;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_menu_omits_workspace_items_in_dictation_only_mode() {
        let favs = vec![Favorite {
            name: "Standup".into(),
            text: "Standup prompt".into(),
            when: "2026-12-02".into(),
            uses: 2,
        }];

        let full = build_menu_spec(&favs, true, false, false, false, false, false, false);
        let full_ids: Vec<&str> = full
            .iter()
            .filter_map(|entry| match entry {
                TrayMenuEntry::Item(spec) => spec.id.as_deref(),
                _ => None,
            })
            .collect();
        assert_eq!(
            full_ids,
            vec![
                "open",
                "lab",
                "copy_last",
                "quick_snippets",
                "report_problem",
                "toggle_meeting",
                "toggle_quiet",
                "unload_local_ai",
                "toggle_capture_exclude",
                "settings",
                "quit",
            ]
        );
        assert!(full.iter().any(|entry| matches!(entry, TrayMenuEntry::Submenu { .. })));

        let dict = build_menu_spec(&favs, true, false, false, false, false, false, true);
        let dict_ids: Vec<&str> = dict
            .iter()
            .filter_map(|entry| match entry {
                TrayMenuEntry::Item(spec) => spec.id.as_deref(),
                _ => None,
            })
            .collect();
        assert_eq!(
            dict_ids,
            vec![
                "open",
                "copy_last",
                "quick_snippets",
                "report_problem",
                "toggle_quiet",
                "unload_local_ai",
                "toggle_capture_exclude",
                "settings",
                "quit",
            ]
        );
        assert!(!dict.iter().any(|entry| matches!(entry, TrayMenuEntry::Submenu { .. })));
    }

    #[test]
    fn tray_menu_exposes_report_problem_item_and_updates_label_with_last_dictation() {
        assert_eq!(
            report_problem_menu_label(true),
            "Report problem with last paste…"
        );
        assert_eq!(report_problem_menu_label(false), "Report a problem…");

        let with_last = build_menu_spec(&[], true, false, false, false, false, false, false);
        let report_with = with_last.into_iter().find_map(|entry| match entry {
            TrayMenuEntry::Item(spec) if spec.id.as_deref() == Some("report_problem") => {
                Some((spec.label, spec.enabled))
            }
            _ => None,
        });
        assert_eq!(
            report_with,
            Some(("Report problem with last paste…".to_owned(), true))
        );

        let without_last = build_menu_spec(&[], false, false, false, false, false, false, true);
        let report_without = without_last.into_iter().find_map(|entry| match entry {
            TrayMenuEntry::Item(spec) if spec.id.as_deref() == Some("report_problem") => {
                Some((spec.label, spec.enabled))
            }
            _ => None,
        });
        assert_eq!(
            report_without,
            Some(("Report a problem…".to_owned(), true))
        );
    }
}
