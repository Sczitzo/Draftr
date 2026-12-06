//! Pure-Rust native egui Help, Guided Tour & Feature Jump Directory screen.
//!
//! Zero Unicode tofu (all icons painted with `widgets::Icon` and `egui::Painter`),
//! responsive across Desk, Sidebar, and `480×760` Compact layouts, and strictly using
//! WCAG-AA `Palette` tokens.

use crate::theme::{blend, Palette};
use crate::tour::CHECKLIST_MILESTONES;
use crate::ui::widgets::{self, Icon};
use crate::ui::{HelpUiState, SettingsSection, UiAction, UiView};
use eframe::egui::{
    self, vec2, Align, CornerRadius, FontFamily, FontId, Frame, Layout, Margin, RichText, Sense,
    Stroke, Ui,
};

const HELP_TWO_COL_MIN_W: f32 = 620.0;

/// Interactive quick-jump item that navigates to a screen and spotlights its target control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeatureJumpItem {
    pub group: &'static str,
    pub title: &'static str,
    pub body: &'static str,
    pub anchor_id: &'static str,
    pub icon: Icon,
}

/// Complete directory of major Draftr capabilities mapped to canonical `TourRegistry` anchors.
pub const FEATURE_JUMP_DIRECTORY: &[FeatureJumpItem] = &[
    FeatureJumpItem {
        group: "Core Workflow",
        title: "Home Dictation",
        body: "Hold your hotkey anywhere — or tap the puck — for fast local CPU transcription (0 MB VRAM) pasted straight into your active app.",
        anchor_id: "dictate.puck",
        icon: Icon::Mic,
    },
    FeatureJumpItem {
        group: "Core Workflow",
        title: "Prompt Lab",
        body: "Open Writing → Prompt Lab to draft, annotate, check readiness, and refine a prompt.",
        anchor_id: "writing.tabs",
        icon: Icon::Lab,
    },
    FeatureJumpItem {
        group: "Core Workflow",
        title: "Bot-Free Meetings",
        body: "Record mic + system audio locally with automatic speaker clustering, summary templates, post-meeting skills, and cited Q&A.",
        anchor_id: "meetings.record",
        icon: Icon::Meetings,
    },
    FeatureJumpItem {
        group: "Workspace & Insights",
        title: "Scratchpad & Tasks",
        body: "Keep voice notes organized in folders and track every meeting action item, Markdown checklist, and manual todo together.",
        anchor_id: "scratchpad.editor",
        icon: Icon::Scratchpad,
    },
    FeatureJumpItem {
        group: "Workspace & Insights",
        title: "Insights & Voice Profile",
        body: "Explore dictated words, typing time saved, streaks, 16-week activity heatmap, Voice Profile archetype, and searchable History.",
        anchor_id: "nav.insights",
        icon: Icon::Insights,
    },
    FeatureJumpItem {
        group: "Personalization & Power Tools",
        title: "Rewrite text",
        body: "Open Writing → Rewrite text, select a passage, and use a recipe or dictate an editing instruction.",
        anchor_id: "transforms.grid",
        icon: Icon::Transforms,
    },
    FeatureJumpItem {
        group: "Personalization & Power Tools",
        title: "Writing preferences",
        body: "In Voice & AI, pick a context, choose a tone level, preview changes or compare all five with AI, and set Fine-tune switches, app exceptions, and writing samples.",
        anchor_id: "settings.writing_preferences",
        icon: Icon::Style,
    },
    FeatureJumpItem {
        group: "Personalization & Power Tools",
        title: "Dictionary & Snippets",
        body: "Fix recurring names or jargon deterministically, approve auto-learned edit suggestions, and expand dynamic or rich HTML snippets.",
        anchor_id: "dictionary.add",
        icon: Icon::Dictionary,
    },
    FeatureJumpItem {
        group: "Personalization & Power Tools",
        title: "Zero-Setup Built-in AI",
        body: "Install Apache-2.0 Qwen GGUF models with llama-server.exe (MIT) — auto-unloads to 0 MB VRAM when idle or launching games.",
        anchor_id: "settings.local_ai",
        icon: Icon::Sparkle,
    },
    FeatureJumpItem {
        group: "Personalization & Power Tools",
        title: "Local MCP & CLI",
        body: "Connect Claude Desktop, Cursor, Antigravity, or VS Code via local stdio MCP, script with draftr-cli, and enable Vibe Coding.",
        anchor_id: "settings.integrations",
        icon: Icon::Plug,
    },
];

/// Render the Help, Guided Tour & Feature Jump Directory screen.
#[allow(dead_code)]
pub fn render_help(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut HelpUiState,
    actions: &mut Vec<UiAction>,
) {
    let avail_w = ui.available_width().max(220.0);

    // Header + search filter
    if avail_w >= 520.0 {
        ui.horizontal(|ui| {
            widgets::page_title(ui, p, "Help & Tour");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                widgets::search_box(
                    ui,
                    p,
                    &mut state.search,
                    "Search features or shortcuts…",
                    None,
                    "Clear search",
                    Some(260.0),
                );
            });
        });
    } else {
        if view.settings.layout != crate::theme::LayoutId::Compact {
            widgets::page_title(ui, p, "Help & Tour");
            ui.add_space(6.0);
        }
        widgets::search_box(
            ui,
            p,
            &mut state.search,
            "Search features or shortcuts…",
            None,
            "Clear search",
            Some(avail_w),
        );
    }

    ui.add_space(10.0);

    // 1. Quick-Start Interactive Actions Hero Card
    render_quick_start_hero(ui, p, view, state, actions);
    ui.add_space(12.0);

    // 2. Interactive Deep-Link Feature Jump Directory
    let query = state.search.trim().to_ascii_lowercase();
    render_feature_jump_directory(ui, p, avail_w, &query, state, actions);
    ui.add_space(12.0);

    // 3. Keyboard & Mouse Shortcuts Reference Table + 4. Privacy & Local Architecture Card
    if avail_w >= HELP_TWO_COL_MIN_W {
        let gap = 14.0_f32;
        let left_w = ((avail_w - gap) * 0.56).max(280.0);
        let right_w = (avail_w - gap - left_w).max(240.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(left_w);
                render_shortcuts_reference(ui, p, view, &query);
            });
            ui.allocate_ui_with_layout(vec2(right_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(right_w);
                render_privacy_architecture_card(ui, p, actions);
                ui.add_space(12.0);
                render_feedback_card(ui, p, actions);
            });
        });
    } else {
        render_shortcuts_reference(ui, p, view, &query);
        ui.add_space(12.0);
        render_privacy_architecture_card(ui, p, actions);
        ui.add_space(12.0);
        render_feedback_card(ui, p, actions);
    }

    ui.add_space(16.0);
}

fn render_quick_start_hero(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut HelpUiState,
    actions: &mut Vec<UiAction>,
) {
    let done = view.checklist.completed_count();
    let total = view.checklist.total_count();
    let checklist_badge = format!("{done}/{total} setup steps");
    let show_inline_checklist = view.settings.layout != crate::theme::LayoutId::Sidebar;

    widgets::machined_bezel_frame(ui, p, false, false, Margin::symmetric(16, 14), |ui| {
        ui.horizontal_wrapped(|ui| {
            let (ic_r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
            widgets::draw_icon(ui.painter(), ic_r, Icon::Sparkle, p.accent);
            ui.label(
                RichText::new("Quick-start walkthrough & calibration")
                    .font(FontId::new(16.0, FontFamily::Name("humanist".into())))
                    .color(p.fg),
            );
            widgets::help_tip_icon(
                ui,
                p,
                "Take a live 2-minute Spotlight tour of every workspace, calibrate your microphone for quiet rooms, or restore dismissed tips and setup steps.",
            );
            let badge_tint = if done == total && total > 0 {
                Some(p.green)
            } else {
                Some(p.accent)
            };
            if show_inline_checklist {
                if widgets::clickable_badge(ui, p, &checklist_badge, badge_tint)
                    .on_hover_text("Show or hide the 5 setup steps")
                    .clicked()
                {
                    state.checklist_open = !state.checklist_open;
                }
            } else {
                widgets::badge(ui, p, &checklist_badge, badge_tint);
            }
        });
        ui.add_space(10.0);

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            if widgets::primary_btn(ui, p, "Start 2-minute spotlight tour", true).clicked() {
                actions.push(UiAction::TourStart);
            }
            if widgets::secondary_btn(ui, p, "Run mic & quiet-room quiz", true).clicked() {
                actions.push(UiAction::MicQuizOpen);
            }
            if widgets::secondary_btn(ui, p, "Restore info cards", true).clicked() {
                actions.push(UiAction::RestoreAllInfoBanners);
            }
            if widgets::secondary_btn(ui, p, "Reset setup checklist", true)
                .on_hover_text("Re-open the 5-step onboarding checklist from scratch")
                .clicked()
            {
                actions.push(UiAction::ChecklistReset);
                if show_inline_checklist {
                    state.checklist_open = true;
                }
            }
        });

        if show_inline_checklist {
            ui.add_space(8.0);
            if widgets::ghost_btn(
                ui,
                p,
                if state.checklist_open {
                    "Hide setup checklist"
                } else {
                    "Show setup checklist"
                },
                true,
            )
            .clicked()
            {
                state.checklist_open = !state.checklist_open;
            }
            if state.checklist_open {
                ui.add_space(6.0);
                for m in CHECKLIST_MILESTONES {
                    let st = view.checklist.status(m.id);
                    Frame::default()
                        .fill(p.bg)
                        .stroke(Stroke::new(1.0_f32, p.line_soft()))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                                let (st_label, st_tint) = match st {
                                    crate::tour::MilestoneStatus::Done => ("Done", Some(p.green)),
                                    crate::tour::MilestoneStatus::Skipped => ("Skipped", None),
                                    crate::tour::MilestoneStatus::Pending => ("To do", Some(p.accent)),
                                };
                                widgets::badge(ui, p, st_label, st_tint);
                                ui.label(RichText::new(m.title).size(12.5).strong().color(p.fg));
                                if widgets::ghost_btn(ui, p, "Open", true).clicked() {
                                    actions.push(UiAction::ChecklistOpenItem(m.id.to_owned()));
                                }
                                if st == crate::tour::MilestoneStatus::Pending {
                                    if widgets::ghost_btn(ui, p, "Skip", true).clicked() {
                                        actions.push(UiAction::ChecklistSkip(m.id.to_owned()));
                                    }
                                } else if widgets::ghost_btn(ui, p, "Undo", true).clicked() {
                                    actions.push(UiAction::ChecklistUndo(m.id.to_owned()));
                                }
                            });
                        });
                    ui.add_space(4.0);
                }
            }
        }

        if let Some(res) = &state.mcp_test_result {
            ui.add_space(8.0);
            match res {
                Ok(msg) => {
                    ui.horizontal(|ui| {
                        let (ck_r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                        widgets::draw_icon(ui.painter(), ck_r, Icon::Check, p.green);
                        widgets::badge(ui, p, msg, Some(p.green));
                    });
                }
                Err(err) => {
                    widgets::badge(ui, p, err, Some(p.rec));
                }
            }
        }
    });
}

fn feature_matches(item: &FeatureJumpItem, query_lower: &str) -> bool {
    if query_lower.is_empty() {
        return true;
    }
    let hay = format!(
        "{} {} {} {}",
        item.group, item.title, item.body, item.anchor_id
    )
    .to_ascii_lowercase();
    query_lower.split_whitespace().all(|tok| hay.contains(tok))
}

fn render_feature_jump_directory(
    ui: &mut Ui,
    p: &Palette,
    avail_w: f32,
    query_lower: &str,
    state: &mut HelpUiState,
    actions: &mut Vec<UiAction>,
) {
    let matches: Vec<&FeatureJumpItem> = FEATURE_JUMP_DIRECTORY
        .iter()
        .filter(|item| feature_matches(item, query_lower))
        .collect();
    let count_badge = format!("{} features", matches.len());

    widgets::frame_titled_help(
        ui,
        p,
        "Interactive feature directory",
        Some(&count_badge),
        Some("Click \"Show me\" on any feature to jump straight to that screen and spotlight the exact control."),
        false,
        |ui| {
            if matches.is_empty() {
                ui.label(
                    RichText::new("No features matched your search. Clear the filter to view all capabilities.")
                        .size(12.5)
                        .color(p.muted),
                );
                return;
            }

            let inner_w = ui.available_width();
            let two_col = avail_w >= HELP_TWO_COL_MIN_W && inner_w >= 540.0;
            let gap = 10.0_f32;
            let groups = [
                "Core Workflow",
                "Workspace & Insights",
                "Personalization & Power Tools",
            ];

            let mut first_group = true;
            for group in groups {
                let group_items: Vec<&FeatureJumpItem> = matches
                    .iter()
                    .copied()
                    .filter(|item| item.group == group)
                    .collect();
                if group_items.is_empty() {
                    continue;
                }
                if !first_group {
                    ui.add_space(10.0);
                }
                first_group = false;

                ui.label(RichText::new(group).size(11.5).strong().color(p.muted));
                ui.add_space(6.0);

                if two_col {
                    let card_w = ((inner_w - gap) * 0.5).floor().max(220.0);
                    for (r_idx, row) in group_items.chunks(2).enumerate() {
                        if r_idx > 0 {
                            ui.add_space(gap);
                        }
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for &item in row {
                                render_feature_card(ui, p, item, card_w, state, actions);
                            }
                        });
                    }
                } else {
                    for (idx, item) in group_items.iter().enumerate() {
                        if idx > 0 {
                            ui.add_space(8.0);
                        }
                        render_feature_card(ui, p, item, inner_w, state, actions);
                    }
                }
            }
        },
    );
}

fn render_feature_card(
    ui: &mut Ui,
    p: &Palette,
    item: &FeatureJumpItem,
    width: f32,
    state: &mut HelpUiState,
    actions: &mut Vec<UiAction>,
) {
    let is_active = state.active_topic == item.anchor_id;
    let border = if is_active { p.accent } else { p.line_soft() };
    widgets::vframe(
        ui,
        Frame::default()
            .fill(p.bg)
            .stroke(Stroke::new(1.0_f32, border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(12, 10)),
        |ui| {
            let inner_w = (width - 26.0).max(160.0);
            ui.set_width(inner_w);
            let title_w = (inner_w - 114.0).max(80.0);
            ui.horizontal_top(|ui| {
                let (icon_r, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                ui.painter().rect_filled(
                    icon_r,
                    CornerRadius::same(6),
                    blend(p.bg, p.accent, if p.dark { 0.18 } else { 0.13 }),
                );
                widgets::draw_icon(ui.painter(), icon_r.shrink(4.0), item.icon, p.accent);
                ui.add_space(4.0);
                ui.allocate_ui_with_layout(
                    vec2(title_w, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(title_w);
                        ui.add_space(3.0);
                        ui.add(
                            egui::Label::new(RichText::new(item.title).size(13.5).strong().color(p.fg))
                                .wrap(),
                        );
                    },
                );
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if widgets::secondary_btn(ui, p, "Show me", true)
                        .on_hover_text(format!("Navigate and spotlight {}", item.title))
                        .clicked()
                    {
                        state.active_topic = item.anchor_id.to_owned();
                        actions.push(UiAction::TourSpotlight(item.anchor_id.to_owned()));
                    }
                });
            });
            ui.add_space(6.0);
            ui.add(egui::Label::new(RichText::new(item.body).size(12.0).color(p.muted)).wrap());
        },
    );
}

fn render_shortcuts_reference(ui: &mut Ui, p: &Palette, view: &UiView<'_>, query_lower: &str) {
    let dictation_key = if view.hotkey_display.is_empty() {
        "Right Ctrl".to_owned()
    } else {
        view.hotkey_display.to_owned()
    };
    let hands_free_key = format!("Tap {dictation_key}");
    let cmd_key = view
        .settings
        .command_hotkey
        .map_or("Off (Settings)".to_owned(), |hk| hk.label().to_owned());
    let asst_key = view
        .settings
        .assistant_hotkey
        .map_or("Off (Settings)".to_owned(), |hk| hk.label().to_owned());

    let rows: Vec<(String, &'static str, &'static str)> = vec![
        (
            dictation_key,
            "Push-to-Talk",
            "Hold to dictate anywhere; release to transcribe and paste.",
        ),
        (
            hands_free_key,
            "Hands-Free",
            "Quick tap locks hands-free dictation; tap again to finish.",
        ),
        (
            "Mouse Back / Forward / Middle".into(),
            "Mouse Side Buttons",
            "Non-consuming ergonomic trigger (bind in Settings -> Hotkey).",
        ),
        (
            "Xbox / XInput Button".into(),
            "Xbox Controller",
            "Bind any gamepad button for hands-off desk or couch dictation.",
        ),
        (
            cmd_key,
            "Command Mode",
            "Highlight text in any app, press hotkey, and speak an edit.",
        ),
        (
            asst_key,
            "Screen Assistant",
            "Captures once on press (never watches) and answers out loud.",
        ),
        (
            "Ctrl+B".into(),
            "Collapse Sidebar",
            "Switch between expanded navigation rail and compact icon rail.",
        ),
        (
            "Ctrl+K".into(),
            "Command Palette",
            "Jump to any page, theme, favorite prompt, or quick action.",
        ),
        (
            "Ctrl+F".into(),
            "Search",
            "Focus search in Insights History or Meetings.",
        ),
        (
            "Ctrl+Enter / Ctrl+Shift+Enter".into(),
            "Paste / Refine Draft",
            "Refine or paste the active Prompt Lab draft directly.",
        ),
        (
            "Esc".into(),
            "Cancel",
            "Cancel recording, stop spoken reply, or close overlays & tour.",
        ),
    ];

    let filtered: Vec<&(String, &'static str, &'static str)> = rows
        .iter()
        .filter(|(k, name, desc)| {
            if query_lower.is_empty() {
                return true;
            }
            let hay = format!("{k} {name} {desc}").to_ascii_lowercase();
            query_lower.split_whitespace().all(|tok| hay.contains(tok))
        })
        .collect();

    widgets::frame_titled(
        ui,
        p,
        "Keyboard & Mouse Shortcuts",
        Some(&format!("{} shortcuts", filtered.len())),
        false,
        |ui| {
            if filtered.is_empty() {
                ui.label(
                    RichText::new("No shortcuts match the current search filter.")
                        .size(12.5)
                        .color(p.muted),
                );
                return;
            }
            for (idx, (key_lbl, name, desc)) in filtered.iter().enumerate() {
                if idx > 0 {
                    ui.add_space(6.0);
                    widgets::hline_soft(ui, p);
                    ui.add_space(6.0);
                }
                widgets::shortcut_row(ui, p, key_lbl, 0.54, |ui| {
                    widgets::label_with_help(ui, p, name, 13.0, true, Some(desc));
                });
            }
        },
    );
}

fn render_privacy_architecture_card(ui: &mut Ui, p: &Palette, actions: &mut Vec<UiAction>) {
    widgets::frame_titled_badge(
        ui,
        p,
        "Privacy & Local Architecture",
        "100% Local-First",
        Some(p.green),
        false,
        |ui| {
            let items: [(&str, &str); 3] = [
                (
                    "Plain local storage (%APPDATA%\\Draftr)",
                    "Dictation history, meetings, Scratchpad notes, tasks, and custom dictionaries stay in transparent JSON/JSONL files on your PC. Cloud API keys are read strictly from environment variables and never saved to disk or logs.",
                ),
                (
                    "0 MB VRAM idle guarantee",
                    "Local speech recognition runs on CPU. Optional built-in AI (llama-server.exe) runs in an isolated child process and automatically terminates to 0 MB VRAM after idle timeout or immediately when a fullscreen 3D game starts.",
                ),
                (
                    "Pure Rust + MIT / Apache-2.0 open source",
                    "Zero WebView2, Electron, or Node.js overhead. Built exclusively with permissive MIT, Apache-2.0, and BSD libraries plus verified Apache-2.0 Qwen GGUF models.",
                ),
            ];

            for (idx, (heading, detail)) in items.iter().enumerate() {
                if idx > 0 {
                    ui.add_space(7.0);
                    widgets::hline_soft(ui, p);
                    ui.add_space(7.0);
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (ck_r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    widgets::draw_icon(ui.painter(), ck_r, Icon::Check, p.green);
                    widgets::label_with_help(ui, p, heading, 13.0, true, Some(detail));
                });
            }

            ui.add_space(12.0);
            widgets::hline_soft(ui, p);
            ui.add_space(10.0);

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if widgets::secondary_btn(ui, p, "Configure Built-in AI", true).clicked() {
                    actions.push(UiAction::OpenSettingsSection(SettingsSection::VoiceAi));
                }
                if widgets::secondary_btn(ui, p, "Open MCP & CLI Settings", true).clicked() {
                    actions.push(UiAction::OpenSettingsSection(SettingsSection::Integrations));
                }
            });
        },
    );
}

fn render_feedback_card(ui: &mut Ui, p: &Palette, actions: &mut Vec<UiAction>) {
    widgets::frame_titled_badge_help(
        ui,
        p,
        "Feedback & Bug Reports",
        "Zero Telemetry",
        Some(p.accent),
        Some("Nothing is sent automatically. Clicking Report a bug copies a redacted system summary (no transcripts, history, or API keys) and opens GitHub so you can review every line before posting."),
        false,
        |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if widgets::primary_btn(ui, p, "Report a bug", true).clicked() {
                    actions.push(UiAction::OpenBugReport);
                }
                if widgets::secondary_btn(ui, p, "Share feedback", true).clicked() {
                    actions.push(UiAction::OpenFeatureFeedback);
                }
                if widgets::ghost_btn(ui, p, "Copy diagnostics", true).clicked() {
                    actions.push(UiAction::CopyDiagnosticsReport);
                }
            });
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Page;
    use crate::deeplink::{parse_deeplink, DeepLinkTarget};
    use crate::storage::Settings;
    use crate::theme::ThemeId;
    use crate::tour::TourState;
    use crate::ui::ModelStatusSnapshot;
    use eframe::egui::{pos2, vec2, Event, Modifiers};

    fn test_egui_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "serif"] {
            fonts
                .families
                .insert(FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts);
        ctx
    }

    #[test]
    fn help_quick_jump_anchors_resolve_in_tour_and_deeplink_parser() {
        assert_eq!(FEATURE_JUMP_DIRECTORY.len(), 10);
        for item in FEATURE_JUMP_DIRECTORY {
            // Every anchor must pass the strict draftr://tour/spotlight/<id> allowlist parser
            let uri = format!("draftr://tour/spotlight/{}", item.anchor_id);
            assert_eq!(
                parse_deeplink(&uri),
                Ok(DeepLinkTarget::TourSpotlight(item.anchor_id.to_owned())),
                "quick-jump anchor {} must be a valid draftr:// spotlight URI",
                item.anchor_id
            );

            // Every anchor must resolve to a concrete destination page + reveal target in TourState
            let mut tour = TourState::default();
            let nav = tour.spotlight_target(item.anchor_id);
            assert!(
                nav.page.is_some(),
                "quick-jump anchor {} must navigate to a concrete Page",
                item.anchor_id
            );
            assert_eq!(
                nav.reveal_target,
                Some(item.anchor_id),
                "quick-jump anchor {} must preserve canonical reveal target",
                item.anchor_id
            );
            let card = tour.active_card().expect("spotlight must activate card");
            assert_eq!(card.target_id, item.anchor_id);
        }
    }

    #[test]
    fn help_screen_renders_cleanly_at_desk_and_compact_and_emits_spotlight_action() {
        let ctx = test_egui_ctx();
        let p = ThemeId::ClassicBlueprint.palette();
        crate::theme::apply(&ctx, &p, 1.0);

        let settings = Settings::default();
        let snap = crate::app::Snap {
            phase: crate::engine::Phase::Idle,
            started: None,
            generation: 0,
            anchor: 0,
            engine: crate::engine::EngineState::Ready("Parakeet".into()),
            status: String::new(),
            live_text: String::new(),
            live_note: String::new(),
            recording_error: String::new(),
            outcome: None,
        };
        let levels = std::collections::VecDeque::new();
        let history_stats = crate::ui::HistoryStatsView::default();
        let model_status = ModelStatusSnapshot::default();
        let update_status = crate::updater::UpdateSnapshot::default();
        let file_import = crate::engine::FileImportSnapshot::default();
        let stores = crate::ui::test_stores();
        let view = UiView {
            page: Page::Help,
            settings: &settings,
            snap: &snap,
            levels: &levels,
            history: &[],
            history_stats: &history_stats,
            favorites: &[],
            vocab_suggestions: &[],
            models: &[],
            ollama_available: false,
            mics: &[],
            model_status: &model_status,
            update_status: &update_status,
            api_keys_present: (false, false, false),
            elevenlabs_key_present: false,
            hotkey_display: "Right Ctrl",
            hotkey_parts: &[],
            demo_recording: false,
            demo_score_tooltip: false,
            retained: &[],
            clipboard_recovery: false,
            assistant_reply: None,
            assistant_speaking: false,
            meeting_active: false,
            file_import: &file_import,
            toast: None,
            time_secs: 0.0,
            dictionary: &stores.dictionary,
            folders: &stores.folders,
            scratchpad: &stores.scratchpad,
            tasks_store: &stores.tasks_store,
            unified_tasks: &stores.unified_tasks,
            transforms: &stores.transforms,
            transform_run: &stores.transform_run,
            style_profile: &stores.style_profile,
            insights_report: &stores.insights_report,
            voice_profile: &stores.voice_profile,
            voice_profile_cache: &stores.voice_profile_cache,
            meeting_templates: &stores.meeting_templates,
            meeting_skills: &stores.meeting_skills,
            meeting_qa: &stores.meeting_qa,
            local_llm_status: &stores.local_llm_status,
            installed_local_llm_ids: &stores.installed_local_llm_ids,
            vibe_stats: &stores.vibe_stats,
            active_call: None,
            tour_registry: &stores.tour_registry,
            checklist: &stores.checklist,
            mic_quiz: &stores.mic_quiz,
            stacked_in_flight: 0,
            deeplink_os_registered: false,
        };

        fn collect_texts(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push((
                    t.galley.text().to_owned(),
                    egui::Rect::from_min_size(t.pos, t.galley.size()),
                )),
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect_texts(s, out)),
                _ => {}
            }
        }

        let mut help_ui = HelpUiState::default();
        let mut first_show_me = None;
        let mut report_bug_rect = None;
        for (w, h) in [(480.0, 3400.0), (900.0, 2200.0)] {
            let mut actions = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_help(ui, &p, &view, &mut help_ui, &mut actions);
                        });
                    });
                },
            );
            let mut texts = Vec::new();
            for c in &out.shapes {
                collect_texts(&c.shape, &mut texts);
            }
            let joined: String = texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
            assert!(joined.contains("Start 2-minute spotlight tour"));
            assert!(joined.contains("Run mic & quiet-room quiz"));
            assert!(joined.contains("Interactive feature directory"));
            assert!(joined.contains("Keyboard & Mouse Shortcuts"));
            assert!(joined.contains("Privacy & Local Architecture"));
            assert!(joined.contains("Feedback & Bug Reports"));
            assert!(joined.contains("Report a bug"));
            assert!(joined.contains("Share feedback"));
            assert!(joined.contains("Copy diagnostics"));
            assert!(joined.contains("0 MB VRAM"));
            if w == 900.0 {
                first_show_me = texts
                    .iter()
                    .find(|(t, _)| t == "Show me")
                    .map(|(_, r)| *r);
                report_bug_rect = texts
                    .iter()
                    .find(|(t, _)| t == "Report a bug")
                    .map(|(_, r)| *r);
            }
        }

        let btn_rect = first_show_me.expect("Show me button should render");
        let click_pos = btn_rect.center();
        let mut actions = Vec::new();
        for events in [
            vec![
                Event::PointerMoved(click_pos),
                Event::PointerButton {
                    pos: click_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            vec![
                Event::PointerMoved(click_pos),
                Event::PointerButton {
                    pos: click_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
        ] {
            actions.clear();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 2200.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_help(ui, &p, &view, &mut help_ui, &mut actions);
                        });
                    });
                },
            );
        }
        assert!(
            actions.iter().any(|a| matches!(a, UiAction::TourSpotlight(id) if id == "dictate.puck")),
            "Clicking first Show me button should emit UiAction::TourSpotlight(\"dictate.puck\"), got {actions:?}"
        );

        let report_btn = report_bug_rect.expect("Report a bug button should render");
        let report_pos = report_btn.center();
        for events in [
            vec![
                Event::PointerMoved(report_pos),
                Event::PointerButton {
                    pos: report_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            vec![
                Event::PointerMoved(report_pos),
                Event::PointerButton {
                    pos: report_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
        ] {
            actions.clear();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 2200.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_help(ui, &p, &view, &mut help_ui, &mut actions);
                        });
                    });
                },
            );
        }
        assert!(
            actions.iter().any(|a| matches!(a, UiAction::OpenBugReport)),
            "Clicking Report a bug should emit UiAction::OpenBugReport, got {actions:?}"
        );
    }
}
